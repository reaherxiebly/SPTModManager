//! Windows 进程识别与控制（替代 scripts/process-control.ps1）。
//! 只操作已核验身份（PID + 可执行文件路径 + 创建时间）的进程句柄。

use crate::error::{AppError, AppResult};
use crate::util::win_key;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, BOOL, ERROR_INVALID_PARAMETER, FILETIME, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, Thread32First, Thread32Next,
    PROCESSENTRY32W, TH32CS_SNAPPROCESS, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, OpenThread, QueryFullProcessImageNameW, TerminateProcess,
    WaitForSingleObject, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE, THREAD_QUERY_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindow, GetWindowThreadProcessId, PostMessageW, GW_OWNER, WM_CLOSE,
};

// ntdll 未在 windows crate 中导出挂起/恢复与线程信息查询，这里直接声明。
#[link(name = "ntdll")]
extern "system" {
    fn NtSuspendProcess(process_handle: HANDLE) -> i32;
    fn NtResumeProcess(process_handle: HANDLE) -> i32;
    fn NtQueryInformationThread(
        thread_handle: HANDLE,
        thread_information_class: i32,
        thread_information: *mut core::ffi::c_void,
        thread_information_length: u32,
        return_length: *mut u32,
    ) -> i32;
}

const SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;

/// .NET DateTime ticks 基准（1601-01-01 → 0001-01-01 的 100ns 数）。
const DOTNET_TICKS_BASE: u64 = 504_911_232_000_000_000;
/// ThreadSuspendCount 信息类。
const THREAD_SUSPEND_COUNT: i32 = 35;

pub const WATCHED_EXES: [&str; 4] = [
    "SPT.Server.exe",
    "SPT.Launcher.exe",
    "EscapeFromTarkov.exe",
    "FikaHeadlessManager.exe",
];

pub const LABELS: [(&str, &str); 7] = [
    ("game", "主端游戏"),
    ("server", "当前服务端"),
    ("inactiveServer", "非当前端服务端"),
    ("launcher", "主端启动器"),
    ("headless", "Headless"),
    ("session", "游戏及服务组件"),
    ("all", "全部组件"),
];

#[derive(Debug, Clone, Serialize)]
pub struct ProcRow {
    pub pid: u32,
    #[serde(rename = "parentPid")]
    pub parent_pid: u32,
    pub exe: String,
    #[serde(rename = "startTicks")]
    pub start_ticks: String,
    pub suspended: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Classified {
    pub pid: u32,
    pub exe: String,
    #[serde(rename = "startTicks")]
    pub start_ticks: String,
    pub suspended: bool,
    pub kind: String,
    pub side: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Summary {
    pub count: usize,
    #[serde(rename = "pausedCount")]
    pub paused_count: usize,
    pub running: bool,
    pub status: String,
    pub processes: Vec<Value2>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Value2 {
    pub pid: u32,
    pub kind: String,
    pub side: String,
    pub suspended: bool,
}

fn filetime_ticks(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64) + DOTNET_TICKS_BASE
}

fn process_times(handle: HANDLE) -> Option<u64> {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).ok()? };
    Some(filetime_ticks(creation))
}

fn process_image(handle: HANDLE) -> Option<String> {
    let mut buffer = vec![0u16; 32768];
    let mut size = buffer.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            handle,
            windows::Win32::System::Threading::PROCESS_NAME_WIN32,
            windows::core::PWSTR(buffer.as_mut_ptr()),
            &mut size,
        )
        .ok()?;
    }
    Some(String::from_utf16_lossy(&buffer[..size as usize]))
}

/// 线程挂起计数 > 0 视为已挂起。
fn is_suspended(pid: u32) -> bool {
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else { return false };
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut found = false;
        let mut all_suspended = true;
        if Thread32First(snapshot, &mut entry).is_ok() {
            loop {
                if entry.th32OwnerProcessID == pid {
                    found = true;
                    let Ok(thread) = OpenThread(THREAD_QUERY_INFORMATION, false, entry.th32ThreadID) else {
                        all_suspended = false;
                        if Thread32Next(snapshot, &mut entry).is_err() {
                            break;
                        }
                        continue;
                    };
                    let mut count: u32 = 0;
                    let status = NtQueryInformationThread(
                        thread,
                        THREAD_SUSPEND_COUNT,
                        &mut count as *mut u32 as *mut core::ffi::c_void,
                        std::mem::size_of::<u32>() as u32,
                        std::ptr::null_mut(),
                    );
                    let _ = CloseHandle(thread);
                    if status < 0 || count == 0 {
                        all_suspended = false;
                    }
                }
                if Thread32Next(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        found && all_suspended
    }
}

/// 一次进程扫描的结果。
#[derive(Debug, Default)]
pub struct Scan {
    pub rows: Vec<ProcRow>,
    /// 正在运行、但读不到完整路径的受管理进程名（例如由其他用户启动、没有权限查询）
    pub unreadable: Vec<String>,
}

/// 列出受管理的进程；读不到路径的进程不在其中。
pub fn list_processes() -> AppResult<Vec<ProcRow>> {
    Ok(scan_processes()?.rows)
}

/// 扫描受管理的进程，读不到路径的单独列出，供必须确认“确实没在运行”的操作使用。
pub fn scan_processes() -> AppResult<Scan> {
    let mut rows = Vec::new();
    let mut unreadable = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
            .map_err(|e| AppError::new(format!("进程枚举失败: {e}")))?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let name = String::from_utf16_lossy(
                    &entry.szExeFile[..entry
                        .szExeFile
                        .iter()
                        .position(|c| *c == 0)
                        .unwrap_or(entry.szExeFile.len())],
                );
                if WATCHED_EXES.iter().any(|watched| watched.eq_ignore_ascii_case(&name)) {
                    let pid = entry.th32ProcessID;
                    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
                    match handle {
                        Ok(handle) => {
                            if let (Some(exe), Some(ticks)) = (process_image(handle), process_times(handle)) {
                                rows.push(ProcRow {
                                    pid,
                                    parent_pid: entry.th32ParentProcessID,
                                    exe,
                                    start_ticks: ticks.to_string(),
                                    suspended: is_suspended(pid),
                                });
                            } else {
                                unreadable.push(name);
                            }
                            let _ = CloseHandle(handle);
                        }
                        // 扫描期间已经退出的进程不算
                        Err(err) if err.code() == ERROR_INVALID_PARAMETER.to_hresult() => {}
                        Err(_) => unreadable.push(name),
                    }
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    Ok(Scan { rows, unreadable })
}

/// 按配置目录归类进程；只保留可核验（PID/路径/创建时间齐全）的项。
/// `server_only`：这台电脑只当服务器，`main_path` 里的客户端是 Headless，不是玩家的游戏。
pub fn classify(
    rows: &[ProcRow],
    main_path: &str,
    headless_path: &str,
    server_target_path: &str,
    server_only: bool,
) -> AppResult<Vec<Classified>> {
    let main = win_key(main_path);
    let head = win_key(headless_path);
    let active = if server_target_path.is_empty() {
        main.clone()
    } else {
        win_key(server_target_path)
    };
    if !main.is_empty()
        && !head.is_empty()
        && crate::util::same_location(Path::new(main_path), Path::new(headless_path))
    {
        return Err(AppError::new(
            "主端与 Headless 目录相同，无法安全区分进程，请先修正目录设置",
        ));
    }
    // 目录经过符号链接/交接点时，Windows 报告的进程映像路径是解析后的真实路径，
    // 因此同时登记“配置路径”和“真实路径”两种写法。
    let real_key = |root: &str| -> String {
        if root.is_empty() {
            String::new()
        } else {
            win_key(&crate::util::real_path(Path::new(root)).to_string_lossy())
        }
    };
    let main_real = real_key(main_path);
    let head_real = real_key(headless_path);
    let mut allowed: HashMap<String, &'static str> = HashMap::new();
    let mut add = |root: &str, rel: &str, kind: &'static str| {
        if !root.is_empty() {
            allowed.insert(win_key(&format!("{root}\\{rel}")), kind);
            let real = if root == main { &main_real } else { &head_real };
            if !real.is_empty() && real != root {
                allowed.entry(win_key(&format!("{real}\\{rel}"))).or_insert(kind);
            }
        }
    };
    add(&main, "EscapeFromTarkov.exe", if server_only { "headlessClient" } else { "game" });
    if server_only {
        add(&main, "FikaHeadlessManager.exe", "headlessManager");
    }
    for sub in ["SPT_Runtime", "SPT"] {
        let main_server = if main == active { "server" } else { "inactiveServer" };
        let head_server = if head == active { "server" } else { "inactiveServer" };
        add(&main, &format!("{sub}\\SPT.Server.exe"), main_server);
        add(&main, &format!("{sub}\\SPT.Launcher.exe"), "launcher");
        add(&head, &format!("{sub}\\SPT.Server.exe"), head_server);
        add(&head, &format!("{sub}\\SPT.Launcher.exe"), "headlessLauncher");
    }
    add(&head, "EscapeFromTarkov.exe", "headlessClient");
    add(&head, "FikaHeadlessManager.exe", "headlessManager");

    let mut out = Vec::new();
    for row in rows {
        let key = win_key(&row.exe);
        let Some(kind) = allowed.get(&key) else { continue };
        if row.pid == 0 {
            continue;
        }
        out.push(Classified {
            pid: row.pid,
            exe: row.exe.clone(),
            start_ticks: row.start_ticks.clone(),
            suspended: row.suspended,
            kind: kind.to_string(),
            side: if !head.is_empty()
                && (key.starts_with(&(head.clone() + "\\"))
                    || (!head_real.is_empty() && key.starts_with(&(head_real.clone() + "\\"))))
            {
                "headless".to_string()
            } else {
                "main".to_string()
            },
        });
    }
    Ok(out)
}

pub fn select(rows: &[Classified], target: &str) -> AppResult<Vec<Classified>> {
    if !LABELS.iter().any(|(name, _)| *name == target) {
        return Err(AppError::new("未知进程目标"));
    }
    Ok(rows
        .iter()
        .filter(|p| {
            target == "all"
                || (target == "session" && !["launcher", "inactiveServer"].contains(&p.kind.as_str()))
                || (target == "headless" && p.kind.starts_with("headless"))
                || p.kind == target
        })
        .cloned()
        .collect())
}

pub fn summary(rows: &[Classified]) -> Summary {
    let paused_count = rows.iter().filter(|p| p.suspended).count();
    let status = if rows.is_empty() {
        "stopped"
    } else if paused_count == rows.len() {
        "paused"
    } else if paused_count > 0 {
        "mixed"
    } else {
        "running"
    };
    Summary {
        count: rows.len(),
        paused_count,
        running: !rows.is_empty(),
        status: status.to_string(),
        processes: rows
            .iter()
            .map(|p| Value2 {
                pid: p.pid,
                kind: p.kind.clone(),
                side: p.side.clone(),
                suspended: p.suspended,
            })
            .collect(),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ActionResult {
    pub pid: u32,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

struct WindowSearch {
    pid: u32,
    found: HWND,
}

unsafe extern "system" fn enum_windows_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let search = &mut *(lparam.0 as *mut WindowSearch);
    let mut window_pid: u32 = 0;
    let _ = GetWindowThreadProcessId(hwnd, Some(&mut window_pid));
    if window_pid == search.pid {
        // .NET 语义：无属主窗口的顶层窗口才视为"主窗口"。
        let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
        if owner.0.is_null() {
            search.found = hwnd;
            return BOOL(0);
        }
    }
    BOOL(1)
}

fn request_close(pid: u32) -> bool {
    let mut search = WindowSearch { pid, found: HWND(std::ptr::null_mut()) };
    unsafe {
        let _ = EnumWindows(
            Some(enum_windows_callback),
            LPARAM(&mut search as *mut WindowSearch as isize),
        );
    }
    if search.found.0.is_null() {
        return false;
    }
    unsafe { PostMessageW(search.found, WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok() }
}

/// 对单个进程执行 pause / resume / stop，并核验身份。
pub fn apply(pid: u32, expected_exe: &str, expected_start: &str, action: &str) -> AppResult<String> {
    let access = PROCESS_QUERY_LIMITED_INFORMATION.0
        | SYNCHRONIZE_ACCESS
        | PROCESS_SUSPEND_RESUME.0
        | if action == "stop" { PROCESS_TERMINATE.0 } else { 0 };
    let handle = unsafe { OpenProcess(PROCESS_ACCESS_RIGHTS(access), false, pid) };
    let handle = match handle {
        Ok(handle) => handle,
        Err(err) => {
            let code = unsafe { GetLastError().0 };
            if code == 87 {
                return Ok("exited".to_string());
            }
            return Err(AppError::new(format!("无法打开进程 {pid}: {err}")));
        }
    };
    let outcome = (|| -> AppResult<String> {
        if unsafe { WaitForSingleObject(handle, 0) } == WAIT_OBJECT_0 {
            return Ok("exited".to_string());
        }
        let image = process_image(handle)
            .ok_or_else(|| AppError::new("无法读取进程映像路径"))?;
        let ticks = process_times(handle).ok_or_else(|| AppError::new("无法读取进程创建时间"))?;
        if !image.eq_ignore_ascii_case(expected_exe) || ticks.to_string() != expected_start {
            return Err(AppError::new("进程身份已变化，操作被拒绝"));
        }
        let paused = is_suspended(pid);
        match action {
            "pause" => {
                if !paused {
                    let status = unsafe { NtSuspendProcess(handle) };
                    if status < 0 {
                        return Err(AppError::new(format!("挂起失败: NTSTATUS 0x{:08X}", status)));
                    }
                    Ok("paused".to_string())
                } else {
                    Ok("unchanged".to_string())
                }
            }
            "resume" => {
                if paused {
                    let status = unsafe { NtResumeProcess(handle) };
                    if status < 0 {
                        return Err(AppError::new(format!("恢复失败: NTSTATUS 0x{:08X}", status)));
                    }
                    Ok("resumed".to_string())
                } else {
                    Ok("unchanged".to_string())
                }
            }
            "stop" => {
                if paused {
                    let _ = unsafe { NtResumeProcess(handle) };
                }
                let requested = request_close(pid);
                if requested && unsafe { WaitForSingleObject(handle, 5000) } == WAIT_OBJECT_0 {
                    return Ok("closed".to_string());
                }
                if unsafe { WaitForSingleObject(handle, 0) } == WAIT_OBJECT_0 {
                    return Ok("exited".to_string());
                }
                unsafe { TerminateProcess(handle, 0) }
                    .map_err(|e| AppError::new(format!("结束进程失败: {e}")))?;
                if unsafe { WaitForSingleObject(handle, 5000) } != WAIT_OBJECT_0 {
                    return Err(AppError::new("进程未在超时内退出"));
                }
                Ok("terminated".to_string())
            }
            other => Err(AppError::new(format!("未知操作: {other}"))),
        }
    })();
    unsafe { let _ = CloseHandle(handle); }
    outcome
}

/// 批量执行操作，返回每个 PID 的结果。
pub fn apply_all(action: &str, items: &[(u32, String, String)]) -> Vec<ActionResult> {
    items
        .iter()
        .map(|(pid, exe, ticks)| match apply(*pid, exe, ticks, action) {
            Ok(result) => ActionResult { pid: *pid, ok: true, result: Some(result), error: None },
            Err(err) => ActionResult { pid: *pid, ok: false, result: None, error: Some(err.error) },
        })
        .collect()
}

/// 目标进程是否仍在运行（用于服务端会话跟踪）。
pub fn pid_running(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(handle) => {
                let alive = WaitForSingleObject(handle, 0) != WAIT_OBJECT_0;
                let _ = CloseHandle(handle);
                alive
            }
            Err(_) => false,
        }
    }
}

pub fn identity(row: &Classified) -> String {
    format!("{}:{}:{}", row.pid, row.start_ticks, win_key(&row.exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(rows: &[&str], main: &str, head: &str, target: &str, server_only: bool) -> Vec<String> {
        let rows: Vec<ProcRow> = rows
            .iter()
            .enumerate()
            .map(|(i, exe)| ProcRow { pid: i as u32 + 1, parent_pid: 0, exe: exe.to_string(), start_ticks: "1".into(), suspended: false })
            .collect();
        classify(&rows, main, head, target, server_only).unwrap().into_iter().map(|p| p.kind).collect()
    }

    #[test]
    fn a_server_only_directory_runs_headless_not_the_game() {
        let exes = [r"D:\NoSuch\SPT_Runtime\SPT.Server.exe", r"D:\NoSuch\FikaHeadlessManager.exe", r"D:\NoSuch\EscapeFromTarkov.exe"];
        let dir = r"D:\NoSuch";
        assert_eq!(kinds(&exes, dir, "", dir, true), ["server", "headlessManager", "headlessClient"]);
        // 平时同一个目录里的客户端是玩家的游戏
        assert_eq!(kinds(&exes, dir, "", dir, false), ["server", "game"]);
        assert_eq!(kinds(&exes, r"D:\Play", dir, dir, false), ["server", "headlessManager", "headlessClient"]);
    }
}
