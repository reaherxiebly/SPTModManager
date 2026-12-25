//! 问题诊断文件扫描、脱敏打包与按需上传 / 本地导出。
//!
//! 交互原则：平时不主动收集或上传任何数据；仅在用户打开日志面板并点击上传提交时，
//! 按用户勾选的 `selectedIds` 重新扫描本地白名单路径并脱敏打包。

use crate::applog::{self, redact_sensitive};
use crate::config::Config;
use crate::detect::{detect_project, scan_client_mods, scan_server_mods, server_exe_base, Detected};
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::APP_VERSION;
use base64::Engine as _;
use once_cell::sync::Lazy;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const MAX_EXTRA_PICKED: usize = 32;
static EXTRA_PICKED: Lazy<Mutex<HashMap<String, PathBuf>>> = Lazy::new(|| Mutex::new(HashMap::new()));

const ALLOWED_EXTRA_EXTS: &[&str] = &["log", "txt", "json", "jsonc", "ini", "cfg", "xml", "md"];

fn is_forbidden_extra_path(path: &Path) -> bool {
    let lower = path.to_string_lossy().to_ascii_lowercase().replace('/', "\\");
    if lower.contains("\\user\\profiles\\")
        || lower.contains("\\user\\credentials\\")
        || lower.contains("\\user\\certs\\")
    {
        return true;
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name == "headlessconfig.json"
        || name.starts_with(".env")
        || name.ends_with(".pem")
        || name.ends_with(".pfx")
        || name.ends_with(".key")
    {
        return true;
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    !ALLOWED_EXTRA_EXTS.contains(&ext.as_str())
}

/// 将用户通过系统文件对话框选择的额外日志文件注册到后端白名单，并返回前端视图与被跳过的敏感/非法文件列表。
pub fn register_extra_files(paths: Vec<PathBuf>) -> (Vec<CandidateView>, Vec<String>) {
    let mut views = Vec::new();
    let mut skipped = Vec::new();
    let mut map = EXTRA_PICKED.lock().unwrap_or_else(|e| e.into_inner());
    for path in paths {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string_lossy().to_string());
        if is_forbidden_extra_path(&path) {
            skipped.push(format!("{name}（已出于安全原因排除）"));
            continue;
        }
        let Some(size) = file_size(&path) else {
            skipped.push(format!("{name}（无法读取）"));
            continue;
        };
        if size == 0 {
            skipped.push(format!("{name}（空文件）"));
            continue;
        }
        if map.len() >= MAX_EXTRA_PICKED {
            map.clear();
        }
        let id = format!("extra:{}", crate::util::uid());
        let safe_name = crate::util::sanitize_name(&name);
        let capped_size = size.min(MAX_NORMAL_BYTES);
        let note = if size > MAX_NORMAL_BYTES {
            format!("手动添加 · 超过 {}，仅上传尾部", fmt_kb(MAX_NORMAL_BYTES))
        } else {
            "手动添加的日志文件".to_string()
        };
        map.insert(id.clone(), path.clone());
        views.push(CandidateView {
            id,
            group: "extra".to_string(),
            label: name,
            zip_path: format!("extra/{safe_name}"),
            size,
            capped_size,
            mtime: fmt_mtime(&path),
            default_checked: true,
            note,
        });
    }
    (views, skipped)
}

fn lookup_extra_items(wanted: &HashSet<&str>) -> Vec<CandidateItem> {
    let map = EXTRA_PICKED.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::new();
    for id in wanted {
        if !id.starts_with("extra:") {
            continue;
        }
        let Some(path) = map.get(*id) else { continue };
        if is_forbidden_extra_path(path) {
            continue;
        }
        let Some(size) = file_size(path) else { continue };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "extra.log".to_string());
        let safe_name = crate::util::sanitize_name(&name);
        out.push(CandidateItem {
            view: CandidateView {
                id: (*id).to_string(),
                group: "extra".to_string(),
                label: name,
                zip_path: format!("extra/{safe_name}"),
                size,
                capped_size: size.min(MAX_NORMAL_BYTES),
                mtime: fmt_mtime(path),
                default_checked: true,
                note: "手动添加的日志文件".to_string(),
            },
            kind: CandidateKind::File(path.clone()),
            cap_bytes: MAX_NORMAL_BYTES,
        });
    }
    out
}

pub const DEFAULT_REPORT_ENDPOINT: &str = "https://spt-report.reaherxiebly.com/api/v1/reports";
pub const DEFAULT_UPLOAD_KEY: &str = "a391f35563fa3c89e07b3d0cbcf90c16b629304fc3c571ab";

const MAX_NORMAL_BYTES: u64 = 1024 * 1024; // 1 MiB
const MAX_LARGE_BYTES: u64 = 512 * 1024; // 512 KiB
const MAX_ZIP_BYTES: usize = 7_500_000; // 7.5 MiB（预留余量低于 Worker 8 MiB 上限）
const MAX_UI_LOG_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone)]
pub enum CandidateKind {
    File(PathBuf),
    UiSession,
    Environment,
    SanitizedConfig,
}

#[derive(Debug, Clone, Serialize)]
pub struct CandidateView {
    pub id: String,
    pub group: String,
    pub label: String,
    #[serde(rename = "zipPath")]
    pub zip_path: String,
    pub size: u64,
    #[serde(rename = "cappedSize")]
    pub capped_size: u64,
    pub mtime: String,
    #[serde(rename = "defaultChecked")]
    pub default_checked: bool,
    pub note: String,
}

#[derive(Debug, Clone)]
pub struct CandidateItem {
    pub view: CandidateView,
    pub kind: CandidateKind,
    pub cap_bytes: u64,
}

pub struct BuiltBundle {
    pub zip_bytes: Vec<u8>,
    pub file_count: usize,
    pub meta_header_b64: String,
    pub report_summary: Value,
}

#[derive(Debug, Clone)]
pub struct ReportForm {
    pub category: String,
    pub title: String,
    pub description: String,
    pub contact: String,
    pub selected_ids: Vec<String>,
    pub ui_log: String,
}

pub fn report_endpoint() -> String {
    std::env::var("SPTMM_REPORT_ENDPOINT")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_REPORT_ENDPOINT.to_string())
}

pub fn report_upload_key() -> String {
    std::env::var("SPTMM_REPORT_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_UPLOAD_KEY.to_string())
}

fn fmt_mtime(path: &Path) -> String {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .map(|t| {
            let dt: chrono::DateTime<chrono::Local> = t.into();
            dt.format("%Y-%m-%d %H:%M").to_string()
        })
        .unwrap_or_default()
}

fn file_size(path: &Path) -> Option<u64> {
    let meta = std::fs::metadata(path).ok()?;
    meta.is_file().then_some(meta.len())
}

#[allow(clippy::too_many_arguments)]
fn push_file(
    out: &mut Vec<CandidateItem>,
    id: impl Into<String>,
    group: &str,
    label: impl Into<String>,
    zip_path: impl Into<String>,
    path: PathBuf,
    cap_bytes: u64,
    default_checked: bool,
    extra_note: &str,
) {
    let Some(size) = file_size(&path) else { return };
    if size == 0 && !extra_note.contains("空") {
        return;
    }
    let capped_size = size.min(cap_bytes);
    let mut notes = Vec::new();
    if !extra_note.is_empty() {
        notes.push(extra_note.to_string());
    }
    if size > cap_bytes {
        notes.push(format!("超过 {}，仅上传尾部", fmt_kb(cap_bytes)));
    }
    out.push(CandidateItem {
        view: CandidateView {
            id: id.into(),
            group: group.to_string(),
            label: label.into(),
            zip_path: zip_path.into(),
            size,
            capped_size,
            mtime: fmt_mtime(&path),
            default_checked,
            note: notes.join(" · "),
        },
        kind: CandidateKind::File(path),
        cap_bytes,
    });
}

fn fmt_kb(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} KB", (bytes / 1024).max(1))
    }
}

fn sorted_files_in_dir(dir: &Path, ext: &str, limit: usize) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let ext_lower = ext.to_ascii_lowercase();
    let mut list: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|entry| {
            let p = entry.path();
            if !p.is_file() {
                return None;
            }
            let name = p.file_name()?.to_string_lossy().to_ascii_lowercase();
            if !ext_lower.is_empty() && !name.ends_with(&ext_lower) {
                return None;
            }
            let mtime = entry.metadata().ok()?.modified().unwrap_or(std::time::UNIX_EPOCH);
            Some((mtime, p))
        })
        .collect();
    list.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    list.into_iter().take(limit).map(|(_, p)| p).collect()
}

fn newest_subdir(dir: &Path, prefix: &str) -> Option<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return None };
    let prefix_lower = prefix.to_ascii_lowercase();
    let mut dirs: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|entry| {
            let p = entry.path();
            if !p.is_dir() {
                return None;
            }
            let name = p.file_name()?.to_string_lossy().to_ascii_lowercase();
            if !name.starts_with(&prefix_lower) {
                return None;
            }
            let mtime = entry.metadata().ok()?.modified().unwrap_or(std::time::UNIX_EPOCH);
            Some((mtime, p))
        })
        .collect();
    dirs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    dirs.into_iter().next().map(|(_, p)| p)
}

/// 扫描某个 SPT 游戏目录（main 或 headless）下允许收集的日志和配置文件。
/// 硬性排除 user\profiles、user\credentials、user\certs、HeadlessConfig.json、存档及二进制文件。
fn scan_spt_side(out: &mut Vec<CandidateItem>, side: &str, root: &Path) {
    if !root.is_dir() {
        return;
    }
    let prefix = format!("{side}:");
    let dir_prefix = side.to_string();

    // BepInEx 日志
    push_file(
        out,
        format!("{prefix}bepinex-log"),
        side,
        "BepInEx\\LogOutput.log",
        format!("{dir_prefix}/BepInEx/LogOutput.log"),
        root.join("BepInEx").join("LogOutput.log"),
        MAX_NORMAL_BYTES,
        true,
        "客户端插件运行日志",
    );
    push_file(
        out,
        format!("{prefix}bepinex-full"),
        side,
        "BepInEx\\FullLogOutput.log",
        format!("{dir_prefix}/BepInEx/FullLogOutput.log"),
        root.join("BepInEx").join("FullLogOutput.log"),
        MAX_NORMAL_BYTES,
        true,
        "BepInEx 完整输出日志",
    );
    push_file(
        out,
        format!("{prefix}bepinex-err"),
        side,
        "BepInEx\\ErrorLog.log",
        format!("{dir_prefix}/BepInEx/ErrorLog.log"),
        root.join("BepInEx").join("ErrorLog.log"),
        MAX_NORMAL_BYTES,
        true,
        "BepInEx 错误日志",
    );
    push_file(
        out,
        format!("{prefix}bepinex-prev"),
        side,
        "BepInEx\\LogOutput_prev.log",
        format!("{dir_prefix}/BepInEx/LogOutput_prev.log"),
        root.join("BepInEx").join("LogOutput_prev.log"),
        MAX_NORMAL_BYTES,
        false,
        "上一次运行日志",
    );
    push_file(
        out,
        format!("{prefix}doorstop"),
        side,
        "doorstop_config.ini",
        format!("{dir_prefix}/doorstop_config.ini"),
        root.join("doorstop_config.ini"),
        MAX_NORMAL_BYTES,
        true,
        "注入引导配置",
    );
    // SPT 5.x 引导日志
    push_file(
        out,
        format!("{prefix}tushonka"),
        side,
        "tushonka.log",
        format!("{dir_prefix}/tushonka.log"),
        root.join("tushonka.log"),
        MAX_NORMAL_BYTES,
        true,
        "SPT 5.x 引导日志",
    );

    // 服务端日志：按 SPT_Runtime / SPT / 旧版根目录 探测
    let mut server_logs_roots: Vec<(String, PathBuf)> = Vec::new();
    if let Some(base) = server_exe_base(root) {
        server_logs_roots.push((base.to_string(), root.join(base).join("user").join("logs")));
    } else {
        for base in ["SPT_Runtime", "SPT"] {
            let p = root.join(base).join("user").join("logs");
            if p.is_dir() {
                server_logs_roots.push((base.to_string(), p));
                break;
            }
        }
        let legacy = root.join("user").join("logs");
        if server_logs_roots.is_empty() && legacy.is_dir() {
            server_logs_roots.push(("root".to_string(), legacy));
        }
    }

    for (base_label, logs_root) in server_logs_roots {
        let spt_dir = logs_root.join("spt");
        let spt_files = if spt_dir.is_dir() {
            sorted_files_in_dir(&spt_dir, ".log", 2)
        } else {
            sorted_files_in_dir(&logs_root, ".log", 2)
                .into_iter()
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|s| !s.eq_ignore_ascii_case("Launcher.log"))
                        .unwrap_or(false)
                })
                .collect()
        };
        for (idx, p) in spt_files.into_iter().enumerate() {
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            let rel_show = if spt_dir.is_dir() {
                format!("{base_label}\\user\\logs\\spt\\{name}")
            } else {
                format!("{base_label}\\user\\logs\\{name}")
            };
            push_file(
                out,
                format!("{prefix}server-spt-{idx}"),
                side,
                rel_show,
                format!("{dir_prefix}/server/spt/{name}"),
                p,
                MAX_NORMAL_BYTES,
                idx == 0,
                if idx == 0 { "最新服务端日志" } else { "次新服务端日志" },
            );
        }

        push_file(
            out,
            format!("{prefix}launcher-log"),
            side,
            format!("{base_label}\\user\\logs\\Launcher.log"),
            format!("{dir_prefix}/server/Launcher.log"),
            logs_root.join("Launcher.log"),
            MAX_NORMAL_BYTES,
            true,
            "SPT 启动器日志",
        );

        // SPT 5.x kestrel / requests 日志
        for (sub, default_check, note) in [
            ("kestrel", true, "SPT 5.x Kestrel 监听日志"),
            ("requests", false, "SPT 5.x 请求日志（可能较大）"),
        ] {
            let sub_dir = logs_root.join(sub);
            if let Some(newest) = sorted_files_in_dir(&sub_dir, ".log", 1).into_iter().next() {
                let name = newest.file_name().unwrap_or_default().to_string_lossy().to_string();
                push_file(
                    out,
                    format!("{prefix}server-{sub}-0"),
                    side,
                    format!("{base_label}\\user\\logs\\{sub}\\{name}"),
                    format!("{dir_prefix}/server/{sub}/{name}"),
                    newest,
                    MAX_NORMAL_BYTES,
                    default_check,
                    note,
                );
            }
        }
    }

    // 游戏 NLog 最新一轮日志目录
    if let Some(latest_nlog) = newest_subdir(&root.join("Logs"), "log_") {
        let folder_name = latest_nlog.file_name().unwrap_or_default().to_string_lossy().to_string();
        let files = sorted_files_in_dir(&latest_nlog, ".log", 20);
        for p in files {
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            let (slot, default_check, cap, note) = if lower.ends_with("errors.log") {
                ("errors", true, MAX_NORMAL_BYTES, "游戏客户端错误日志")
            } else if lower.ends_with("application.log") {
                ("application", true, MAX_NORMAL_BYTES, "游戏主日志")
            } else if lower.ends_with("_backend.log") {
                ("backend", false, MAX_NORMAL_BYTES, "游戏后端通信日志")
            } else if lower.ends_with("traces.log") {
                ("traces", false, MAX_LARGE_BYTES, "详细跟踪日志（仅截尾）")
            } else {
                continue;
            };
            push_file(
                out,
                format!("{prefix}nlog-{slot}"),
                side,
                format!("Logs\\{folder_name}\\{name}"),
                format!("{dir_prefix}/Logs/{folder_name}/{name}"),
                p,
                cap,
                default_check,
                note,
            );
        }
    }

    // 根目录常见辅助工具日志（默认不选）
    for (id_suffix, file_name, note) in [
        ("fika-installer", "fika-installer.log", "Fika 安装器日志"),
        ("reshade", "ReShade.log", "ReShade 渲染插件日志"),
    ] {
        push_file(
            out,
            format!("{prefix}{id_suffix}"),
            side,
            file_name,
            format!("{dir_prefix}/{file_name}"),
            root.join(file_name),
            MAX_NORMAL_BYTES,
            false,
            note,
        );
    }
}

/// 扫描全部可上传的诊断候选文件。前端只收到 `CandidateView`，不暴露任意文件路径写入权限。
pub fn scan_candidates(paths: &Paths, config: &Config, ui_log_len: usize) -> Vec<CandidateItem> {
    let mut out = Vec::new();

    // 管理器本身
    out.push(CandidateItem {
        view: CandidateView {
            id: "manager:ui-session".to_string(),
            group: "manager".to_string(),
            label: "当前界面会话日志".to_string(),
            zip_path: "manager/session-ui.log".to_string(),
            size: ui_log_len as u64,
            capped_size: (ui_log_len as u64).min(MAX_UI_LOG_BYTES as u64),
            mtime: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
            default_checked: true,
            note: "当前打开窗口的日志面板内容".to_string(),
        },
        kind: CandidateKind::UiSession,
        cap_bytes: MAX_UI_LOG_BYTES as u64,
    });
    out.push(CandidateItem {
        view: CandidateView {
            id: "manager:environment".to_string(),
            group: "manager".to_string(),
            label: "运行环境与模组清单快照".to_string(),
            zip_path: "manager/environment.json".to_string(),
            size: 0,
            capped_size: 0,
            mtime: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
            default_checked: true,
            note: "版本、SPT 探测结果、模组清单（不含存档/密钥）".to_string(),
        },
        kind: CandidateKind::Environment,
        cap_bytes: MAX_NORMAL_BYTES,
    });
    out.push(CandidateItem {
        view: CandidateView {
            id: "manager:config".to_string(),
            group: "manager".to_string(),
            label: "管理器配置（已脱敏）".to_string(),
            zip_path: "manager/config-sanitized.json".to_string(),
            size: 0,
            capped_size: 0,
            mtime: fmt_mtime(&paths.config_path),
            default_checked: true,
            note: "已屏蔽代理密码与用户路径".to_string(),
        },
        kind: CandidateKind::SanitizedConfig,
        cap_bytes: MAX_NORMAL_BYTES,
    });

    let (app_logs, crash_logs) = applog::recent_log_files(&paths.log_root, 2, 2);
    for (idx, p) in app_logs.into_iter().enumerate() {
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        push_file(
            &mut out,
            format!("manager:app-log-{idx}"),
            "manager",
            format!("logs\\{name}"),
            format!("manager/logs/{name}"),
            p,
            MAX_NORMAL_BYTES,
            true,
            if idx == 0 { "最新管理器运行日志" } else { "近期管理器运行日志" },
        );
    }
    for (idx, p) in crash_logs.into_iter().enumerate() {
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        push_file(
            &mut out,
            format!("manager:crash-{idx}"),
            "manager",
            format!("logs\\{name}"),
            format!("manager/logs/{name}"),
            p,
            MAX_NORMAL_BYTES,
            true,
            "崩溃堆栈记录",
        );
    }
    push_file(
        &mut out,
        "manager:process-state",
        "manager",
        "process-state.json",
        "manager/process-state.json",
        paths.data_dir.join("process-state.json"),
        MAX_NORMAL_BYTES,
        true,
        "进程监控状态",
    );

    // 主端 & Fika 端
    if !config.main_path.trim().is_empty() {
        scan_spt_side(&mut out, "main", Path::new(&config.main_path));
    }
    if !config.headless_path.trim().is_empty() {
        scan_spt_side(&mut out, "headless", Path::new(&config.headless_path));
    }

    // Unity Player.log（通常非常大，默认不选，且截尾 512 KiB）
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let local_low = PathBuf::from(profile)
            .join("AppData")
            .join("LocalLow")
            .join("Battlestate Games")
            .join("EscapeFromTarkov");
        push_file(
            &mut out,
            "unity:player-log",
            "unity",
            "Player.log（Unity 引擎）",
            "unity/Player.log",
            local_low.join("Player.log"),
            MAX_LARGE_BYTES,
            false,
            "体积较大，可选附带",
        );
        push_file(
            &mut out,
            "unity:player-prev",
            "unity",
            "Player-prev.log（Unity 上次运行）",
            "unity/Player-prev.log",
            local_low.join("Player-prev.log"),
            MAX_LARGE_BYTES,
            false,
            "上一次 Unity 引擎日志",
        );
    }

    out
}

pub fn read_tail_redacted(path: &Path, cap_bytes: u64) -> AppResult<(String, bool)> {
    let mut file = std::fs::File::open(path)
        .map_err(|e| AppError::new(format!("读取 {} 失败: {e}", path.display())))?;
    let total = file.metadata().map(|m| m.len()).unwrap_or(0);
    let truncated = total > cap_bytes;
    let mut buf = Vec::new();
    if truncated {
        file.seek(SeekFrom::Start(total - cap_bytes))
            .map_err(|e| AppError::new(format!("定位 {} 失败: {e}", path.display())))?;
    }
    file.read_to_end(&mut buf)
        .map_err(|e| AppError::new(format!("读取 {} 失败: {e}", path.display())))?;
    let mut text = String::from_utf8_lossy(&buf).into_owned();
    if truncated {
        // 丢弃可能被从中间截断的第一行
        if let Some(pos) = text.find('\n') {
            text = text[pos + 1..].to_string();
        }
        let header = format!(
            "[NOTE] 原文件共 {} bytes，仅截取尾部约 {} bytes，并已脱敏。\n\n",
            total, cap_bytes
        );
        text = format!("{header}{text}");
    }
    Ok((redact_sensitive(&text), truncated))
}

fn detect_os_version() -> String {
    #[cfg(windows)]
    {
        if let Ok(hk) = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
            .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        {
            let product: String = hk.get_value("ProductName").unwrap_or_default();
            let display: String = hk.get_value("DisplayVersion").unwrap_or_default();
            let build: String = hk.get_value("CurrentBuildNumber").unwrap_or_default();
            if !product.is_empty() {
                return format!("{product} {display} (Build {build})").trim().to_string();
            }
        }
        "Windows".to_string()
    }
    #[cfg(not(windows))]
    {
        std::env::consts::OS.to_string()
    }
}

fn sanitized_config_value(config: &Config) -> Value {
    let raw = serde_json::to_value(config).unwrap_or_else(|_| json!({}));
    let text = serde_json::to_string_pretty(&raw).unwrap_or_else(|_| "{}".to_string());
    serde_json::from_str(&redact_sensitive(&text)).unwrap_or(raw)
}

async fn build_environment_json(
    paths: &Paths,
    config: &Config,
    events: Vec<Value>,
) -> (Value, Detected, Detected) {
    let main_det = if config.main_path.trim().is_empty() {
        Detected::default()
    } else {
        detect_project(&config.main_path).await
    };
    let headless_det = if config.headless_path.trim().is_empty() {
        Detected::default()
    } else {
        detect_project(&config.headless_path).await
    };

    let build_side = |id: &str, name: &str, root_str: &str, det: &Detected| {
        let paths = paths.clone();
        let id = id.to_string();
        let name = name.to_string();
        let root_str = root_str.to_string();
        let spt_version = det.spt_version.clone();
        async move {
            if root_str.trim().is_empty() {
                return Value::Null;
            }
            let root = Path::new(&root_str);
            let mut rows = scan_server_mods(&root_str).await;
            rows.extend(scan_client_mods(&root_str).await);
            let manifests: Vec<Value> = crate::mods::read_manifests(&paths, &id)
                .await
                .into_iter()
                .filter(|m| crate::mods::manifest_matches_project(m, root))
                .collect();
            crate::modlist::build(&name, &spt_version, APP_VERSION, &crate::util::now_iso(), &manifests, &rows)
        }
    };

    let main_mods = build_side("main", if config.server_only { "服务器" } else { "主端" }, &config.main_path, &main_det).await;
    let headless_mods = build_side("headless", "Fika 端", &config.headless_path, &headless_det).await;

    let env = json!({
        "appVersion": APP_VERSION,
        "portableMode": paths.app_dir.join("data").is_dir(),
        "osVersion": detect_os_version(),
        "serverOnly": config.server_only,
        "remoteServer": !config.remote().is_empty(),
        "main": {
            "configured": !config.main_path.trim().is_empty(),
            "valid": main_det.valid,
            "sptVersion": main_det.spt_version,
            "buildType": main_det.build_type,
            "isFika": main_det.is_fika,
            "isHeadless": main_det.is_headless,
            "serverBase": main_det.server_base,
            "hints": main_det.hints,
            "modList": main_mods,
        },
        "headless": {
            "configured": !config.headless_path.trim().is_empty(),
            "enabled": config.headless_enabled,
            "valid": headless_det.valid,
            "sptVersion": headless_det.spt_version,
            "buildType": headless_det.build_type,
            "isFika": headless_det.is_fika,
            "isHeadless": headless_det.is_headless,
            "serverBase": headless_det.server_base,
            "hints": headless_det.hints,
            "modList": headless_mods,
        },
        "recentMonitorEvents": events,
    });
    let env_text = serde_json::to_string_pretty(&env).unwrap_or_else(|_| "{}".to_string());
    let redacted = serde_json::from_str(&redact_sensitive(&env_text)).unwrap_or(env);
    (redacted, main_det, headless_det)
}

/// 按 `form.selected_ids` 重新扫描并打包脱敏 ZIP。
pub async fn build_bundle_zip(
    paths: &Paths,
    config: &Config,
    events: Vec<Value>,
    form: &ReportForm,
) -> AppResult<BuiltBundle> {
    let title = form.title.trim();
    if title.is_empty() {
        return Err(AppError::new("请填写问题简述"));
    }
    let mut candidates = scan_candidates(paths, config, form.ui_log.len());
    let wanted: HashSet<&str> = form.selected_ids.iter().map(|s| s.as_str()).collect();
    if wanted.is_empty() {
        return Err(AppError::new("请至少勾选一个诊断文件"));
    }
    candidates.extend(lookup_extra_items(&wanted));

    let (env_json, main_det, headless_det) = build_environment_json(paths, config, events).await;
    let os_version = detect_os_version();
    let cfg_json = sanitized_config_value(config);

    let mut buffer = Cursor::new(Vec::<u8>::new());
    let mut included = Vec::<Value>::new();
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    {
        let mut zip = ZipWriter::new(&mut buffer);
        let mut used_paths = HashSet::<String>::new();

        for item in &candidates {
            if !wanted.contains(item.view.id.as_str()) {
                continue;
            }
            let content_opt: Option<(String, bool)> = match &item.kind {
                CandidateKind::UiSession => {
                    let raw = if form.ui_log.len() > MAX_UI_LOG_BYTES {
                        let start = form.ui_log.len() - MAX_UI_LOG_BYTES;
                        let sliced = &form.ui_log[start..];
                        let next_nl = sliced.find('\n').map(|i| i + 1).unwrap_or(0);
                        format!("[NOTE] 会话日志已截尾至 {} bytes\n\n{}", MAX_UI_LOG_BYTES, &sliced[next_nl..])
                    } else {
                        form.ui_log.clone()
                    };
                    Some((redact_sensitive(&raw), form.ui_log.len() > MAX_UI_LOG_BYTES))
                }
                CandidateKind::Environment => {
                    Some((serde_json::to_string_pretty(&env_json).unwrap_or_default(), false))
                }
                CandidateKind::SanitizedConfig => {
                    Some((serde_json::to_string_pretty(&cfg_json).unwrap_or_default(), false))
                }
                CandidateKind::File(path) => match read_tail_redacted(path, item.cap_bytes) {
                    Ok(pair) => Some(pair),
                    Err(err) => {
                        crate::applog::warn("diagnostics", format!("跳过 {}: {}", path.display(), err.error));
                        None
                    }
                },
            };

            let Some((content, truncated)) = content_opt else { continue };
            let zip_path = if used_paths.insert(item.view.zip_path.clone()) {
                item.view.zip_path.clone()
            } else if item.view.group == "extra" {
                let dedup = format!(
                    "extra/{}-{}",
                    item.view.id.strip_prefix("extra:").unwrap_or("file"),
                    item.view.zip_path.strip_prefix("extra/").unwrap_or(&item.view.zip_path)
                );
                used_paths.insert(dedup.clone());
                dedup
            } else {
                continue;
            };
            zip.start_file(&zip_path, opts)
                .map_err(|e| AppError::new(format!("写入诊断包条目失败 ({zip_path}): {e}")))?;
            zip.write_all(content.as_bytes())
                .map_err(|e| AppError::new(format!("写入诊断包内容失败 ({zip_path}): {e}")))?;
            included.push(json!({
                "id": item.view.id,
                "group": item.view.group,
                "zipPath": zip_path,
                "size": content.len(),
                "truncated": truncated,
            }));
        }

        if included.is_empty() {
            return Err(AppError::new("所选文件均不存在或无法读取，请刷新后重试"));
        }

        let report_json = json!({
            "schemaVersion": 1,
            "createdAt": crate::util::now_iso(),
            "category": form.category.trim(),
            "title": redact_sensitive(title),
            "description": redact_sensitive(form.description.trim()),
            "contact": redact_sensitive(form.contact.trim()),
            "appVersion": APP_VERSION,
            "osVersion": os_version,
            "sptMainVersion": main_det.spt_version,
            "sptHeadlessVersion": headless_det.spt_version,
            "includedFiles": included,
            "redacted": true,
        });
        zip.start_file("report.json", opts)
            .map_err(|e| AppError::new(format!("写入 report.json 失败: {e}")))?;
        zip.write_all(serde_json::to_string_pretty(&report_json).unwrap_or_default().as_bytes())
            .map_err(|e| AppError::new(format!("写入 report.json 内容失败: {e}")))?;

        zip.finish().map_err(|e| AppError::new(format!("封包诊断 ZIP 失败: {e}")))?;
    }

    let zip_bytes = buffer.into_inner();
    if zip_bytes.len() > MAX_ZIP_BYTES {
        return Err(AppError::new(format!(
            "诊断包体积（{}）超过上限 7.5 MB，请取消勾选部分较大的日志（如 Player.log、traces.log）后重试。",
            fmt_kb(zip_bytes.len() as u64)
        )));
    }

    let spt_ver = match (main_det.spt_version.as_str(), headless_det.spt_version.as_str()) {
        ("", "") => String::new(),
        (m, "") => m.to_string(),
        ("", h) => format!("headless:{h}"),
        (m, h) => format!("{m} / headless:{h}"),
    };
    let file_count = included.len() + 1;
    let meta_json = json!({
        "title": redact_sensitive(title).chars().take(100).collect::<String>(),
        "category": form.category.trim().chars().take(32).collect::<String>(),
        "appVersion": APP_VERSION,
        "sptVersion": spt_ver.chars().take(60).collect::<String>(),
        "osVersion": os_version.chars().take(60).collect::<String>(),
        "fileCount": file_count,
    });
    let meta_header_b64 = base64::engine::general_purpose::STANDARD
        .encode(serde_json::to_vec(&meta_json).unwrap_or_default());

    Ok(BuiltBundle {
        zip_bytes,
        file_count,
        meta_header_b64,
        report_summary: json!({
            "fileCount": file_count,
            "included": included,
        }),
    })
}

/// 将诊断 ZIP 上传到 Cloudflare Worker 专线。
pub async fn upload_bundle(client: reqwest::Client, bundle: &BuiltBundle) -> AppResult<Value> {
    let endpoint = report_endpoint();
    let key = report_upload_key();
    let resp = client
        .post(&endpoint)
        .timeout(Duration::from_secs(30))
        .header("Content-Type", "application/zip")
        .header("X-Report-Key", key)
        .header("X-App-Version", APP_VERSION)
        .header("X-Report-Meta", &bundle.meta_header_b64)
        .body(bundle.zip_bytes.clone())
        .send()
        .await
        .map_err(|e| AppError::new(format!("上传日志失败（请检查网络或代理设置）: {e}")))?;

    let status = resp.status();
    let body_text = resp.text().await.unwrap_or_default();
    let parsed: Value = serde_json::from_str(&body_text).unwrap_or(Value::Null);
    if !status.is_success() {
        let code = parsed.get("error").and_then(Value::as_str).unwrap_or("");
        let msg = match (status.as_u16(), code) {
            (403, _) => "服务器拒绝上传凭证（请检查客户端版本是否为最新）".to_string(),
            (413, _) => "诊断包体积超过服务器限制，请减少勾选的大文件后重试".to_string(),
            (429, _) => "提交过于频繁，请 10 分钟后再试".to_string(),
            _ => format!("上传失败（HTTP {}）{}", status.as_u16(), if code.is_empty() { "" } else { code }),
        };
        crate::applog::error("diagnostics", format!("上传被拒: HTTP {} {}", status.as_u16(), body_text));
        return Err(AppError::new(msg));
    }

    let report_id = parsed.get("reportId").and_then(Value::as_str).unwrap_or("").to_string();
    crate::applog::info(
        "diagnostics",
        format!("问题日志已上传: reportId={report_id}, size={} bytes", bundle.zip_bytes.len()),
    );
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn make_fake_spt(dir: &Path) {
        std::fs::create_dir_all(dir.join(r"BepInEx\plugins")).unwrap();
        std::fs::create_dir_all(dir.join(r"SPT_Runtime\user\logs\spt")).unwrap();
        std::fs::create_dir_all(dir.join(r"SPT_Runtime\user\logs\kestrel")).unwrap();
        std::fs::create_dir_all(dir.join(r"SPT_Runtime\user\logs\requests")).unwrap();
        std::fs::create_dir_all(dir.join(r"SPT_Runtime\user\profiles")).unwrap();
        std::fs::create_dir_all(dir.join(r"SPT_Runtime\user\credentials")).unwrap();
        std::fs::create_dir_all(dir.join(r"SPT_Runtime\user\certs")).unwrap();
        std::fs::create_dir_all(dir.join(r"Logs\log_2026.12.14_07-12-48")).unwrap();

        std::fs::write(dir.join("EscapeFromTarkov.exe"), b"").unwrap();
        std::fs::write(dir.join(r"SPT_Runtime\SPT.Server.exe"), b"").unwrap();
        std::fs::write(
            dir.join(r"BepInEx\LogOutput.log"),
            b"[Error] path=C:\\Users\\SecretName\\Desktop\\mod.dll\n",
        )
        .unwrap();
        std::fs::write(dir.join("tushonka.log"), b"tushonka ok\n").unwrap();
        std::fs::write(dir.join("doorstop_config.ini"), b"[General]\nenabled=true\n").unwrap();
        std::fs::write(
            dir.join(r"SPT_Runtime\user\logs\spt\spt20261214.log"),
            "line\n".repeat(300_000),
        )
        .unwrap();
        std::fs::write(dir.join(r"SPT_Runtime\user\logs\Launcher.log"), b"launcher log\n").unwrap();
        std::fs::write(dir.join(r"SPT_Runtime\user\logs\kestrel\kestrel20261214.log"), b"kestrel ok\n").unwrap();
        std::fs::write(
            dir.join(r"Logs\log_2026.12.14_07-12-48\errors.log"),
            b"ERR sample\n",
        )
        .unwrap();

        // 严格禁止收集的敏感文件
        std::fs::write(dir.join(r"SPT_Runtime\user\profiles\abc.json"), b"{\"secretProfile\":true}").unwrap();
        std::fs::write(dir.join(r"SPT_Runtime\user\credentials\cred.json"), b"{\"pwd\":1}").unwrap();
        std::fs::write(dir.join(r"SPT_Runtime\user\certs\cert.pem"), b"PRIVATE KEY").unwrap();
        std::fs::write(dir.join("HeadlessConfig.json"), b"{\"token\":\"abc\"}").unwrap();
    }

    #[tokio::test]
    async fn scans_allowed_files_excludes_sensitive_and_packs_redacted_zip() {
        let base = std::env::temp_dir().join(format!("spt-diag-{}", crate::util::uid()));
        let game = base.join("game");
        make_fake_spt(&game);
        let paths = Paths::new(base.clone(), base.join("data"));
        let config = Config {
            main_path: game.to_string_lossy().to_string(),
            download_proxy: "http://bob:hunter2@127.0.0.1:7890".to_string(),
            ..Default::default()
        };

        let items = scan_candidates(&paths, &config, 128);
        let labels: HashSet<&str> = items.iter().map(|i| i.view.zip_path.as_str()).collect();
        assert!(labels.contains("main/BepInEx/LogOutput.log"));
        assert!(labels.contains("main/tushonka.log"));
        assert!(labels.contains("main/server/spt/spt20261214.log"));
        assert!(labels.contains("main/server/kestrel/kestrel20261214.log"));
        assert!(labels.contains("main/Logs/log_2026.12.14_07-12-48/errors.log"));

        for item in &items {
            let p = item.view.zip_path.to_ascii_lowercase();
            assert!(!p.contains("profiles"), "must exclude profiles: {p}");
            assert!(!p.contains("credentials"), "must exclude credentials: {p}");
            assert!(!p.contains("certs"), "must exclude certs: {p}");
            assert!(!p.contains("headlessconfig"), "must exclude HeadlessConfig: {p}");
        }

        let selected: Vec<String> = items
            .iter()
            .filter(|i| i.view.default_checked)
            .map(|i| i.view.id.clone())
            .collect();
        let bundle = build_bundle_zip(
            &paths,
            &config,
            vec![json!({"id":"1","message":"evt","type":"info"})],
            &ReportForm {
                category: "startup".to_string(),
                title: "启动报错".to_string(),
                description: "测试复现".to_string(),
                contact: String::new(),
                selected_ids: selected,
                ui_log: "[10:00:00] hello C:\\Users\\Bob\\x".to_string(),
            },
        )
        .await
        .unwrap();

        assert_eq!(&bundle.zip_bytes[0..4], b"PK\x03\x04");
        let mut archive = zip::ZipArchive::new(Cursor::new(&bundle.zip_bytes)).unwrap();
        let mut names = HashSet::new();
        let mut spt_log_content = String::new();
        let mut bep_content = String::new();
        let mut cfg_content = String::new();
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).unwrap();
            let entry_name = f.name().unwrap().into_owned();
            names.insert(entry_name.clone());
            let mut s = String::new();
            let _ = f.read_to_string(&mut s);
            if entry_name == "main/server/spt/spt20261214.log" {
                spt_log_content = s;
            } else if entry_name == "main/BepInEx/LogOutput.log" {
                bep_content = s;
            } else if entry_name == "manager/config-sanitized.json" {
                cfg_content = s;
            }
        }
        assert!(names.contains("report.json"));
        assert!(spt_log_content.starts_with("[NOTE] 原文件共"), "large server log should be tail-truncated");
        assert!(!bep_content.contains("SecretName"), "BepInEx log should redact Windows username");
        assert!(!cfg_content.contains("hunter2"), "config should redact proxy password");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn ignores_unknown_or_arbitrary_selected_ids() {
        let base = std::env::temp_dir().join(format!("spt-diag-sec-{}", crate::util::uid()));
        let paths = Paths::new(base.clone(), base.join("data"));
        let res = build_bundle_zip(
            &paths,
            &Config::default(),
            vec![],
            &ReportForm {
                category: "other".to_string(),
                title: "越权测试".to_string(),
                description: String::new(),
                contact: String::new(),
                selected_ids: vec![r"C:\Windows\win.ini".to_string()],
                ui_log: String::new(),
            },
        )
        .await;
        assert!(res.is_err(), "unknown id must not be read from disk");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn extra_picked_files_allow_logs_and_block_sensitive() {
        let base = std::env::temp_dir().join(format!("spt-diag-extra-{}", crate::util::uid()));
        std::fs::create_dir_all(base.join(r"SPT_Runtime\user\profiles")).unwrap();
        let ok_log = base.join("custom-mod.log");
        let bad_profile = base.join(r"SPT_Runtime\user\profiles\p1.json");
        let bad_headless = base.join("HeadlessConfig.json");
        std::fs::write(&ok_log, b"[ERR] custom log C:\\Users\\HiddenUser\\foo").unwrap();
        std::fs::write(&bad_profile, b"{}").unwrap();
        std::fs::write(&bad_headless, b"{}").unwrap();

        let (views, skipped) = register_extra_files(vec![ok_log, bad_profile, bad_headless]);
        assert_eq!(views.len(), 1);
        assert_eq!(skipped.len(), 2);

        let paths = Paths::new(base.clone(), base.join("data"));
        let bundle = build_bundle_zip(
            &paths,
            &Config::default(),
            vec![],
            &ReportForm {
                category: "mods".to_string(),
                title: "附带自定义日志".to_string(),
                description: String::new(),
                contact: String::new(),
                selected_ids: vec![views[0].id.clone()],
                ui_log: String::new(),
            },
        )
        .await
        .unwrap();

        let mut archive = zip::ZipArchive::new(Cursor::new(&bundle.zip_bytes)).unwrap();
        let mut found_extra = String::new();
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).unwrap();
            let name = f.name().unwrap().into_owned();
            if name == "extra/custom-mod.log" {
                let _ = f.read_to_string(&mut found_extra);
            }
        }
        assert!(found_extra.contains("[ERR] custom log"));
        assert!(!found_extra.contains("HiddenUser"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
