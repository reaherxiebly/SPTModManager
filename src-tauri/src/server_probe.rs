//! 服务端日志解析、就绪探测与启动（替代 server.js 中的启动相关逻辑）。

use crate::config::{project_from_config, Config, Project};
use crate::detect::{find_newest_file, server_base_name};
use crate::error::{AppError, AppResult};
use crate::util::{path_exists, read_tail, strip_json_comments};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Debug, Clone, Default)]
pub struct ServerSession {
    pub pid: u32,
    pub started_at: i64,
    pub baseline: HashMap<String, u64>,
}

pub type Sessions = Arc<Mutex<HashMap<String, ServerSession>>>;

pub fn new_sessions() -> Sessions {
    Arc::new(Mutex::new(HashMap::new()))
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LogFile {
    pub path: String,
    pub mtime: i64,
    pub size: u64,
}

pub async fn server_log_files(root: &Path) -> Vec<LogFile> {
    let base = server_base_name(root).await;
    let mut files = Vec::new();
    collect(&root.join(&base).join("user").join("logs"), 3, &mut files).await;
    files.sort_by_key(|f| std::cmp::Reverse(f.mtime));
    files
}

async fn collect(dir: &Path, depth: i32, out: &mut Vec<LogFile>) {
    if depth < 0 {
        return;
    }
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else { return };
    let mut dirs = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let Ok(kind) = entry.file_type().await else { continue };
        let name = entry.file_name().to_string_lossy().to_string();
        if kind.is_dir() {
            dirs.push(entry.path());
        } else if name.to_lowercase().ends_with(".log") && !name.to_lowercase().contains("launcher") {
            if let Ok(meta) = entry.metadata().await {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                out.push(LogFile { path: entry.path().to_string_lossy().to_string(), mtime, size: meta.len() });
            }
        }
    }
    drop(entries);
    for sub in dirs {
        Box::pin(collect(&sub, depth - 1, out)).await;
    }
}

pub fn normalize_host(host: &str) -> String {
    let trimmed = host.trim_matches(|c| c == '[' || c == ']');
    let value = if trimmed.is_empty() { "127.0.0.1" } else { trimmed };
    match value {
        "0.0.0.0" => "127.0.0.1".to_string(),
        "::" | "*" | "+" => "::1".to_string(),
        other => other.to_string(),
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ServerLogInfo {
    pub found: bool,
    pub address: Option<Value>,
    pub started: bool,
    pub file: String,
    pub fatal: String,
    pub warnings: Vec<String>,
}

pub async fn server_log_info(sessions: &Sessions, root: &Path) -> ServerLogInfo {
    let files = server_log_files(root).await;
    let key = crate::util::normalize_path(root).to_string_lossy().to_lowercase();
    let session = sessions.lock().await.get(&key).cloned();
    let mut info = ServerLogInfo::default();
    for candidate in files.iter().take(5) {
        if let Some(session) = session.as_ref() {
            if candidate.mtime < session.started_at - 1000 {
                continue;
            }
        }
        let baseline = session
            .as_ref()
            .and_then(|s| s.baseline.get(&candidate.path).copied())
            .unwrap_or(0);
        let bytes = if session.is_some() && candidate.size >= baseline {
            candidate.size - baseline
        } else {
            candidate.size
        };
        if bytes == 0 {
            continue;
        }
        let text = read_tail(Path::new(&candidate.path), bytes.min(2 * 1024 * 1024) as usize).await;
        if text.is_empty() {
            continue;
        }
        info.found = true;
        if info.file.is_empty() {
            info.file = candidate.path.clone();
        }
        static STARTED: Lazy<Regex> = Lazy::new(|| {
            Regex::new(r"(?i)webserver|now listening on|server.*(?:started|listening)|服务器.*(?:启动|监听)").unwrap()
        });
        static ADDRESS: Lazy<Regex> = Lazy::new(|| {
            Regex::new(r"(?i)(https?)://(\[[^\]]+\]|[\w.*+\-]+)(?::(\d+))?").unwrap()
        });
        static HAPPY: Lazy<Regex> = Lazy::new(|| {
            Regex::new(r"(?i)happy playing|application started|服务器启动完成|服务端启动完成").unwrap()
        });
        static ERROR_LINE: Lazy<Regex> =
            Lazy::new(|| Regex::new(r"(?i)\[(?:Error|Critical|Fatal)\]").unwrap());
        static FATAL: Lazy<Regex> = Lazy::new(|| {
            Regex::new(r"(?i)server has unexpectedly stopped|Unhandled exception|Address already in use|地址已在使用").unwrap()
        });
        static HANDLE: Lazy<Regex> =
            Lazy::new(|| Regex::new(r"(?i)ConsolePal\.set_Title|句柄无效").unwrap());
        for line in text.lines() {
            if STARTED.is_match(line) {
                if let Some(caps) = ADDRESS.captures(line) {
                    let port: u32 = caps
                        .get(3)
                        .and_then(|m| m.as_str().parse().ok())
                        .unwrap_or(6969);
                    if info.address.is_none() {
                        info.address = Some(json!({
                            "host": normalize_host(caps.get(2).map(|m| m.as_str()).unwrap_or("127.0.0.1")),
                            "port": port,
                            "proto": caps.get(1).map(|m| m.as_str()).unwrap_or("http"),
                        }));
                    }
                    info.started = true;
                }
            }
            if HAPPY.is_match(line) {
                info.started = true;
            }
            if ERROR_LINE.is_match(line) {
                info.warnings.push(line.chars().take(700).collect());
            }
        }
        if session.is_some() && FATAL.is_match(&text) {
            info.fatal = if HANDLE.is_match(&text) {
                "服务端因控制台句柄无效退出 (Console.Title)。请重新启动服务端。".to_string()
            } else {
                info.warnings
                    .last()
                    .cloned()
                    .unwrap_or_else(|| "服务端异常退出，请查看日志".to_string())
            };
        }
    }
    info.warnings = info
        .warnings
        .iter()
        .rev()
        .take(4)
        .rev()
        .cloned()
        .collect();
    info
}

#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub ip: String,
    pub port: u32,
    pub source: String,
}

pub async fn server_address_candidates(
    sessions: &Sessions,
    root: &Path,
) -> (Vec<Candidate>, ServerLogInfo) {
    let mut out: Vec<Candidate> = Vec::new();
    let base = server_base_name(root).await;
    let log = server_log_info(sessions, root).await;
    fn add(out: &mut Vec<Candidate>, ip: &str, port: i64, source: &str) {
        if port > 0 && port <= 65535 {
            let ip = normalize_host(ip);
            if !out.iter().any(|c| c.ip == ip && c.port == port as u32) {
                out.push(Candidate { ip, port: port as u32, source: source.to_string() });
            }
        }
    }
    if let Some(address) = log.address.as_ref() {
        add(
            &mut out,
            address.get("host").and_then(|v| v.as_str()).unwrap_or("127.0.0.1"),
            address.get("port").and_then(|v| v.as_i64()).unwrap_or(6969),
            "日志",
        );
    }
    for dir in ["user\\configs", "SPT_Data\\configs", "Aki_Data\\configs"] {
        for file in ["http.json", "http.jsonc"] {
            let path = root.join(&base).join(dir).join(file);
            let Ok(text) = tokio::fs::read_to_string(&path).await else { continue };
            let cleaned = strip_json_comments(&text);
            let Ok(value) = serde_json::from_str::<Value>(&cleaned) else { continue };
            add(
                &mut out,
                value.get("ip").and_then(|v| v.as_str()).unwrap_or("127.0.0.1"),
                value.get("port").and_then(|v| v.as_i64()).unwrap_or(0),
                &format!("{dir}/{file}"),
            );
            if let Some(backend) = value.get("backendPort").and_then(|v| v.as_i64()) {
                add(
                    &mut out,
                    value
                        .get("backendIp")
                        .or_else(|| value.get("ip"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("127.0.0.1"),
                    backend,
                    "backend 配置",
                );
            }
        }
    }
    if out.is_empty() {
        add(&mut out, "127.0.0.1", 6969, "默认");
        add(&mut out, "::1", 6969, "默认 IPv6");
    }
    (out, log)
}

/// TCP 探测。
pub async fn probe_tcp(host: &str, port: u32, timeout_ms: u64) -> bool {
    let target = if host == "::1" { format!("[::1]:{port}") } else { format!("{host}:{port}") };
    matches!(
        tokio::time::timeout(
            std::time::Duration::from_millis(timeout_ms),
            tokio::net::TcpStream::connect(&target),
        )
        .await,
        Ok(Ok(_))
    )
}

pub async fn server_ready(sessions: &Sessions, root: &Path) -> Value {
    let (candidates, log) = server_address_candidates(sessions, root).await;
    let mut probes = Vec::new();
    for candidate in &candidates {
        let listening = probe_tcp(&candidate.ip, candidate.port, 1500).await;
        probes.push(json!({
            "ip": candidate.ip,
            "port": candidate.port,
            "source": candidate.source,
            "listening": listening,
        }));
    }
    let active = probes
        .iter()
        .find(|p| p.get("listening").and_then(|v| v.as_bool()) == Some(true));
    let key = crate::util::normalize_path(root).to_string_lossy().to_lowercase();
    let session = sessions.lock().await.get(&key).cloned();
    let running = session.as_ref().map(|s| crate::procs::pid_running(s.pid));
    let failed = session.is_some() && (running == Some(false) || !log.fatal.is_empty());
    let status = if failed {
        "failed"
    } else if active.is_some() {
        "ready"
    } else {
        "waiting"
    };
    json!({
        "ready": active.is_some() && !failed,
        "listening": active.is_some(),
        "address": active.map(|a| format!(
            "{}:{} ({})",
            a.get("ip").and_then(|v| v.as_str()).unwrap_or(""),
            a.get("port").and_then(|v| v.as_u64()).unwrap_or(0),
            a.get("source").and_then(|v| v.as_str()).unwrap_or(""),
        )),
        "logFound": log.found,
        "logStarted": log.started,
        "logFile": log.file,
        "running": running,
        "failed": failed,
        "error": if failed {
            Some(if log.fatal.is_empty() {
                let last = log.warnings.last().cloned().unwrap_or_default();
                format!("服务器进程已经退出。{last}请检查服务端日志。")
            } else {
                log.fatal.clone()
            })
        } else { None },
        "warnings": log.warnings,
        "candidates": probes,
        "status": status,
    })
}

/// 服务端选择：设置了独立 Fika 端且其中启用了 Fika 服务端模组时用 Fika 端，否则用主端。
///
/// 不使用 Fika / Headless 的用户、以及把 Fika 直接装在主端目录（单目录）的用户，
/// 都直接启动主端服务端，不要求另设 Fika 目录。
///
/// 连别的电脑上的服务端时（`remote` 是它的地址），本机的只用来看存档和日志，缺服务端也不算出错。
pub async fn resolve_server_target(config: &Config, detected: &HashMap<String, crate::detect::Detected>) -> Value {
    let main = detected.get("main");
    let fika = detected.get("headless");
    let main_fika = main.map(|d| d.is_fika).unwrap_or(false);
    let head_fika = fika.map(|d| d.is_fika).unwrap_or(false);
    let use_head = !config.headless_path.is_empty()
        && head_fika
        && !crate::util::same_location(Path::new(&config.headless_path), Path::new(&config.main_path));
    let uses_fika = if use_head { true } else { main_fika };
    let which = if use_head { "headless" } else { "main" };
    let root = if use_head { config.headless_path.clone() } else { config.main_path.clone() };
    let detected_target = if use_head { fika } else { main };
    let label = if config.server_only { "服务端" } else if use_head { "Fika 端服务端" } else { "主端服务端" };
    let mut error = String::new();
    if root.is_empty() {
        error = "未设置主端目录".to_string();
    } else if config.remote().is_empty() && !detected_target.map(|d| d.has_server_exe).unwrap_or(false) {
        error = format!("{label}目录缺少 SPT.Server.exe");
    }
    let base = detected_target
        .and_then(|d| d.server_base.clone())
        .unwrap_or_else(|| "SPT_Runtime".to_string());
    let exe = if root.is_empty() {
        String::new()
    } else {
        Path::new(&root).join(&base).join("SPT.Server.exe").to_string_lossy().to_string()
    };
    json!({
        "which": which,
        "path": root,
        "label": label,
        "isFika": uses_fika,
        "error": error,
        "exe": exe,
        "remote": config.remote(),
    })
}

pub fn server_state_error(target: &Value, groups: &Value) -> String {
    let error = target.get("error").and_then(|v| v.as_str()).unwrap_or("");
    if !error.is_empty() {
        return error.to_string();
    }
    let inactive = groups
        .get("inactiveServer")
        .and_then(|g| g.get("count"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    if inactive > 0 {
        return format!(
            "非当前端服务端仍在运行，请先停止该服务端，再启动{}。",
            target.get("label").and_then(|v| v.as_str()).unwrap_or("")
        );
    }
    let paused = groups
        .get("server")
        .and_then(|g| g.get("pausedCount"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    if paused > 0 {
        return format!(
            "{}已暂停，请先停止后重新启动。",
            target.get("label").and_then(|v| v.as_str()).unwrap_or("")
        );
    }
    String::new()
}

/// 解析启动目标。
pub async fn resolve_launch_spec(
    config: &Config,
    server_target: &Value,
    target: &str,
) -> AppResult<Value> {
    match target {
        "server" => {
            let error = server_target.get("error").and_then(|v| v.as_str()).unwrap_or("");
            if !error.is_empty() {
                return Err(AppError::new(error));
            }
            if !config.remote().is_empty() {
                return Err(AppError::new(format!("现在连的是 {} 的服务端，不在这台电脑上启动。要改回来，到「联机」页选「这台电脑」。", config.remote())));
            }
            Ok(json!({
                "exe": server_target.get("exe"),
                "root": server_target.get("path"),
                "serverTarget": server_target,
            }))
        }
        "launcher" => {
            if config.server_only {
                return Err(AppError::new("这台电脑只当服务器，不启动游戏"));
            }
            let project = project_from_config(config, "main")
                .ok_or_else(|| AppError::new("未设置主端目录"))?;
            let base = server_base_name(Path::new(&project.path)).await;
            let exe = Path::new(&project.path)
                .join(&base)
                .join("SPT.Launcher.exe")
                .to_string_lossy()
                .to_string();
            if !path_exists(Path::new(&exe)) {
                return Err(AppError::new(format!("找不到可执行文件: {exe}")));
            }
            Ok(json!({ "exe": exe }))
        }
        "headless" => {
            if !config.headless_enabled {
                return Err(AppError::new("未启用 Headless 客户端"));
            }
            let project = crate::config::headless_host(config)?;
            let exe = Path::new(&project.path)
                .join("FikaHeadlessManager.exe")
                .to_string_lossy()
                .to_string();
            if !path_exists(Path::new(&exe)) {
                return Err(AppError::new(format!("找不到可执行文件: {exe}")));
            }
            Ok(json!({ "exe": exe }))
        }
        other => Err(AppError::new(format!("未知启动目标: {other}"))),
    }
}

/// 用独立隐藏控制台启动服务端（SPT 的 Console.Title 需要真实控制台）。
pub fn spawn_hidden_console(exe: &str, cwd: &Path) -> AppResult<u32> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        CreateProcessW, CREATE_NEW_CONSOLE, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION,
        STARTF_USESHOWWINDOW, STARTUPINFOW,
    };
    let mut command_line: Vec<u16> = format!("\"{exe}\"")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let cwd: Vec<u16> = cwd
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESHOWWINDOW,
        wShowWindow: 0, // SW_HIDE
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(
            PCWSTR::null(),
            windows::core::PWSTR(command_line.as_mut_ptr()),
            None,
            None,
            false,
            CREATE_NEW_CONSOLE | CREATE_UNICODE_ENVIRONMENT,
            None,
            PCWSTR(cwd.as_ptr()),
            &startup,
            &mut info,
        )
        .map_err(|e| AppError::new(format!("启动服务端失败: {e}")))?;
        let _ = CloseHandle(info.hProcess);
        let _ = CloseHandle(info.hThread);
    }
    Ok(info.dwProcessId)
}

/// 普通分离进程启动（启动器 / Headless）。
pub fn spawn_detached(exe: &str, cwd: &Path) -> AppResult<()> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let mut command = std::process::Command::new(exe);
    command
        .current_dir(cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    command
        .spawn()
        .map_err(|e| AppError::new(format!("启动失败: {e}")))?;
    Ok(())
}

/// 只读取当前客户端日志，跳过轮转的 LogOutput_prev.log 和旧启动留下的错误。
pub async fn headless_log_files(project: &Project) -> Vec<(String, PathBuf)> {
    let mut logs = Vec::new();
    let root = Path::new(&project.path);
    let bep = root.join("BepInEx/LogOutput.log");
    let mut candidates = vec![bep.clone(), root.join("Headless.log")];
    let base = server_base_name(root).await;
    static ERRORS: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)errors?\.log$").unwrap());
    for dir in [root.join("Logs"), root.join(base).join("user/logs")] {
        if let Some(file) = find_newest_file(&dir, &ERRORS, 3).await {
            candidates.push(file);
        }
    }
    // Manager 每次启动会轮换 BepInEx 日志。文件创建时间只作下界，不按最后写入
    // 时间截断长时间运行的客户端。
    let start = tokio::fs::metadata(bep).await.ok().and_then(|m| m.created().ok());
    for file in candidates {
        let Ok(meta) = tokio::fs::metadata(&file).await else { continue };
        if let (Some(start), Ok(time)) = (start, meta.modified()) {
            if start.duration_since(time).is_ok_and(|age| age.as_secs() > 10) {
                continue;
            }
        }
        let name = file.strip_prefix(root).unwrap_or(&file).to_string_lossy().replace('\\', "/");
        logs.push((name, file));
    }
    logs
}

#[cfg(test)]
mod target_tests {
    use super::*;
    use crate::detect::Detected;

    fn det(is_fika: bool) -> Detected {
        Detected { valid: true, is_fika, has_server_exe: true, server_base: Some("SPT".into()), ..Default::default() }
    }

    #[tokio::test]
    async fn server_target_without_separate_fika_dir_uses_main() {
        let mut config = Config { main_path: r"C:\NoSuch\SPT".into(), ..Default::default() };
        // 纯 SPT 用户
        let mut detected = HashMap::new();
        detected.insert("main".to_string(), det(false));
        let t = resolve_server_target(&config, &detected).await;
        assert_eq!((t["which"].as_str(), t["error"].as_str(), t["isFika"].as_bool()), (Some("main"), Some(""), Some(false)));
        // Fika 直接装在主端、未设置 Fika 端
        detected.insert("main".to_string(), det(true));
        let t = resolve_server_target(&config, &detected).await;
        assert_eq!((t["which"].as_str(), t["error"].as_str(), t["isFika"].as_bool()), (Some("main"), Some(""), Some(true)));
        // 独立 Fika 端已装 Fika 服务端：优先 Fika 端
        config.headless_path = r"C:\NoSuch\Fika".into();
        detected.insert("headless".to_string(), det(true));
        let t = resolve_server_target(&config, &detected).await;
        assert_eq!((t["which"].as_str(), t["error"].as_str()), (Some("headless"), Some("")));
        // 第二目录只是 Headless 客户端（没有 Fika 服务端模组）：回到主端
        detected.insert("headless".to_string(), det(false));
        let t = resolve_server_target(&config, &detected).await;
        assert_eq!((t["which"].as_str(), t["error"].as_str()), (Some("main"), Some("")));
    }

    #[tokio::test]
    async fn joining_a_remote_server_needs_no_local_one() {
        let mut config = Config { main_path: r"C:\NoSuch\SPT".into(), remote_address: "192.168.1.20:6969".into(), ..Default::default() };
        // 只装了客户端的目录
        let detected = HashMap::from([("main".to_string(), Detected { valid: true, ..Default::default() })]);
        let t = resolve_server_target(&config, &detected).await;
        assert_eq!((t["remote"].as_str(), t["error"].as_str()), (Some(""), Some("主端服务端目录缺少 SPT.Server.exe")));
        config.remote_server = true;
        let t = resolve_server_target(&config, &detected).await;
        assert_eq!((t["remote"].as_str(), t["error"].as_str()), (Some("192.168.1.20:6969"), Some("")));
        assert!(resolve_launch_spec(&config, &t, "server").await.unwrap_err().error.contains("192.168.1.20:6969"));
    }

    #[tokio::test]
    async fn a_server_only_computer_starts_headless_from_the_same_directory() {
        let base = std::env::temp_dir().join(format!("spt-target-{}", crate::util::uid()));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("FikaHeadlessManager.exe"), b"").unwrap();
        let config = Config { main_path: base.to_string_lossy().to_string(), server_only: true, headless_enabled: true, ..Default::default() };
        let detected = HashMap::from([("main".to_string(), det(true))]);
        let t = resolve_server_target(&config, &detected).await;
        assert_eq!((t["which"].as_str(), t["label"].as_str()), (Some("main"), Some("服务端")));
        assert!(resolve_launch_spec(&config, &t, "headless").await.unwrap()["exe"].as_str().unwrap().starts_with(&config.main_path));
        assert!(resolve_launch_spec(&config, &t, "launcher").await.is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
