//! 持久化本地应用日志、崩溃捕获与敏感信息脱敏。
//!
//! 平时仅写入本地 `<data_dir>/logs/`，不会主动向任何服务器发送数据。

use once_cell::sync::{Lazy, OnceCell};
use regex::Regex;
use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
const KEEP_APP_LOGS: usize = 10;
const KEEP_CRASH_LOGS: usize = 10;

struct LoggerInner {
    log_root: PathBuf,
    date_tag: String,
    file: Option<File>,
    written: u64,
}

impl LoggerInner {
    fn new(log_root: PathBuf) -> Self {
        let _ = fs::create_dir_all(&log_root);
        prune_logs(&log_root, "app-", KEEP_APP_LOGS);
        prune_logs(&log_root, "crash-", KEEP_CRASH_LOGS);
        Self { log_root, date_tag: String::new(), file: None, written: 0 }
    }

    fn ensure_file(&mut self, date_tag: &str) -> Option<&mut File> {
        let need_rotate = self.file.is_some() && (self.date_tag != date_tag || self.written >= MAX_LOG_BYTES);
        if need_rotate {
            self.file = None;
            if self.date_tag == date_tag && self.written >= MAX_LOG_BYTES {
                let current = self.log_root.join(format!("app-{date_tag}.log"));
                if current.exists() {
                    let suffix = chrono::Local::now().format("%H%M%S");
                    let rotated = self.log_root.join(format!("app-{date_tag}.{suffix}.log"));
                    let _ = fs::rename(&current, &rotated);
                }
                prune_logs(&self.log_root, "app-", KEEP_APP_LOGS);
            }
        }
        if self.file.is_none() {
            let _ = fs::create_dir_all(&self.log_root);
            let path = self.log_root.join(format!("app-{date_tag}.log"));
            let written = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if let Ok(file) = OpenOptions::new().create(true).append(true).open(&path) {
                self.date_tag = date_tag.to_string();
                self.written = written;
                self.file = Some(file);
            }
        }
        self.file.as_mut()
    }

    fn write_line(&mut self, level: &str, source: &str, message: &str) {
        let now = chrono::Local::now();
        let date_tag = now.format("%Y-%m-%d").to_string();
        let stamp = now.format("%Y-%m-%d %H:%M:%S%.3f");
        let clean = redact_sensitive(&message.replace(['\r', '\n'], " | "));
        let line = format!("[{stamp}] [{level}] [{source}] {clean}\n");
        if let Some(file) = self.ensure_file(&date_tag) {
            if file.write_all(line.as_bytes()).is_ok() {
                let _ = file.flush();
                self.written = self.written.saturating_add(line.len() as u64);
            }
        }
    }
}

static LOGGER: OnceCell<Mutex<LoggerInner>> = OnceCell::new();
/// 这次启动的时间，写法和日志里的一样
static STARTED: OnceCell<String> = OnceCell::new();

pub fn init(log_root: PathBuf) {
    let _ = STARTED.set(chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string());
    let _ = LOGGER.set(Mutex::new(LoggerInner::new(log_root)));
}

pub fn log_level(level: &str, source: &str, message: impl AsRef<str>) {
    let norm = match level.to_ascii_lowercase().as_str() {
        "err" | "error" | "fatal" => "ERROR",
        "warn" | "warning" => "WARN",
        "debug" => "DEBUG",
        // 界面里的「完成」，以后翻看时还认得出来
        "ok" => "OK",
        _ => "INFO",
    };
    if let Some(mutex) = LOGGER.get() {
        if let Ok(mut inner) = mutex.lock() {
            inner.write_line(norm, source, message.as_ref());
        }
    }
}

pub fn info(source: &str, message: impl AsRef<str>) {
    log_level("INFO", source, message);
}

pub fn warn(source: &str, message: impl AsRef<str>) {
    log_level("WARN", source, message);
}

pub fn error(source: &str, message: impl AsRef<str>) {
    log_level("ERROR", source, message);
}

/// 注册全局 panic hook，只使用同步文件 I/O，不触碰 tokio 或应用锁。
pub fn install_panic_hook(log_root: PathBuf) {
    let _ = fs::create_dir_all(&log_root);
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let now = chrono::Local::now();
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "unknown panic payload".to_string()
        };
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        let backtrace = std::backtrace::Backtrace::force_capture();
        let content = format!(
            "time: {}\nlocation: {}\nmessage: {}\n\nbacktrace:\n{}\n",
            now.format("%Y-%m-%d %H:%M:%S%.3f"),
            redact_sensitive(&location),
            redact_sensitive(&payload),
            redact_sensitive(&backtrace.to_string()),
        );
        let _ = fs::create_dir_all(&log_root);
        let crash_path = log_root.join(format!("crash-{}.log", now.format("%Y%m%d-%H%M%S")));
        let _ = fs::write(&crash_path, content.as_bytes());
        let app_path = log_root.join(format!("app-{}.log", now.format("%Y-%m-%d")));
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&app_path) {
            let line = format!(
                "[{}] [ERROR] [panic] {} @ {} (saved: {})\n",
                now.format("%Y-%m-%d %H:%M:%S%.3f"),
                redact_sensitive(&payload.replace(['\r', '\n'], " ")),
                redact_sensitive(&location),
                crash_path.file_name().unwrap_or_default().to_string_lossy()
            );
            let _ = f.write_all(line.as_bytes());
        }
        default_hook(info);
    }));
}

fn sorted_matching_files(log_root: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(log_root) else { return Vec::new() };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with(prefix) || !name.ends_with(".log") {
                return None;
            }
            let meta = entry.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            Some((mtime, entry.path()))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    files.into_iter().map(|(_, p)| p).collect()
}

fn prune_logs(log_root: &Path, prefix: &str, keep: usize) {
    for old in sorted_matching_files(log_root, prefix).into_iter().skip(keep) {
        let _ = fs::remove_file(old);
    }
}

/// 翻看时最多给这么多行，从最后往前数
const READ_LINES: usize = 3000;

fn valid_day(day: &str) -> bool {
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok_and(|d| d.format("%Y-%m-%d").to_string() == day)
}

/// 这一天的日志文件，从早到晚。写满后改名的（带时分秒）排在前面。
fn files_of(log_root: &Path, day: &str) -> Vec<PathBuf> {
    let mut files = sorted_matching_files(log_root, &format!("app-{day}."));
    files.sort();
    files
}

/// 有日志的日子，新的在前。今天的只算这次启动之前的。
pub fn days(log_root: &Path) -> Vec<String> {
    days_before(log_root, STARTED.get().map_or("", String::as_str))
}

fn days_before(log_root: &Path, started: &str) -> Vec<String> {
    let mut days: Vec<String> = sorted_matching_files(log_root, "app-")
        .iter()
        .filter_map(|p| Some(p.file_name()?.to_str()?.get(4..14)?.to_string()))
        .filter(|day| valid_day(day))
        .collect();
    days.sort();
    days.dedup();
    days.retain(|day| !started.starts_with(day.as_str()) || !read_before(log_root, day, started, 1).0.is_empty());
    days.reverse();
    days
}

/// 一行日志 → 时间、级别、来源、内容
fn parse_line(line: &str) -> Option<(&str, &str, &str, &str)> {
    let (time, rest) = line.strip_prefix('[')?.split_once("] [")?;
    let (level, rest) = rest.split_once("] [")?;
    let (source, text) = rest.split_once("] ")?;
    Some((time, level, source, text))
}

/// 某一天的记录，只要界面里显示过的、崩溃和启动，以及是不是有更早的没给出来。
pub fn read_day(log_root: &Path, day: &str) -> Option<(Vec<Value>, bool)> {
    valid_day(day).then(|| read_before(log_root, day, STARTED.get().map_or("", String::as_str), READ_LINES))
}

fn read_before(log_root: &Path, day: &str, started: &str, most: usize) -> (Vec<Value>, bool) {
    let mut lines = Vec::new();
    for file in files_of(log_root, day).iter().rev() {
        let Ok(bytes) = fs::read(file) else { continue };
        for line in String::from_utf8_lossy(&bytes).lines().rev() {
            let Some((time, level, source, text)) = parse_line(line) else { continue };
            if !matches!(source, "ui" | "panic" | "app") || (!started.is_empty() && time >= started) {
                continue;
            }
            if lines.len() == most {
                lines.reverse();
                return (lines, true);
            }
            let kind = match level {
                "ERROR" => "err",
                "WARN" => "warn",
                "OK" => "ok",
                _ => "info",
            };
            lines.push(json!({ "t": time.get(11..19).unwrap_or(""), "k": kind, "m": text }));
        }
    }
    lines.reverse();
    (lines, false)
}

/// 返回最新的应用日志和崩溃日志（新的在前）。
pub fn recent_log_files(log_root: &Path, max_app: usize, max_crash: usize) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut app = sorted_matching_files(log_root, "app-");
    app.truncate(max_app);
    let mut crash = sorted_matching_files(log_root, "crash-");
    crash.truncate(max_crash);
    (app, crash)
}

/// 对日志、配置和报告文本做敏感信息脱敏。
pub fn redact_sensitive(text: &str) -> String {
    static WIN_USER: Lazy<Regex> =
        // JSON 文字里反斜杠是双写的，也要认；排除引号，路径以用户名结尾时不会吞掉后面的内容
        Lazy::new(|| Regex::new(r#"(?i)([A-Z]:\\{1,2}Users\\{1,2})([^\\/:*?"<>|\r\n]+)"#).unwrap());
    static WIN_USER_FWD: Lazy<Regex> =
        Lazy::new(|| Regex::new(r#"(?i)([A-Z]:/Users/)([^\\/:*?"<>|\r\n]+)"#).unwrap());
    static URL_CREDS: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?i)(https?|socks5h?)://([^:@\s/]+):([^@\s/]+)@").unwrap());
    static BEARER: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?i)(Authorization\s*:\s*Bearer\s+)[^\s,;\]}]+").unwrap());
    static HEADER_SECRET: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)((?:X-Report-Key|X-Api-Key|Api-Key|Cookie|Set-Cookie)\s*:\s*)[^\s,;\]}\r\n]+").unwrap()
    });
    static QUERY_SECRET: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)([?&](?:token|api_?key|key|access_token|secret|password|sig|signature|PHPSESSID)=)[^&\s\r\n]+")
            .unwrap()
    });
    static JSON_SECRET: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?i)("(?:password|token|apiKey|api_key|secret|adminToken|uploadKey|downloadProxy)"\s*:\s*")([^"]*)(")"#)
            .unwrap()
    });

    static GITHUB_TOKEN: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"\b(?:github_pat_|gh[pousr]_)[A-Za-z0-9_]{16,}").unwrap());

    let mut out = GITHUB_TOKEN.replace_all(text, "<REDACTED>").into_owned();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let trimmed = profile.trim();
        if trimmed.len() > 3 {
            let escaped = trimmed.replace('\\', "/");
            out = out.replace(&trimmed.replace('\\', r"\\"), r"C:\\Users\\<USER>");
            out = out.replace(trimmed, r"C:\Users\<USER>");
            out = out.replace(&escaped, "C:/Users/<USER>");
        }
    }
    out = WIN_USER.replace_all(&out, "${1}<USER>").into_owned();
    out = WIN_USER_FWD.replace_all(&out, "${1}<USER>").into_owned();
    out = URL_CREDS.replace_all(&out, "${1}://<REDACTED>@").into_owned();
    out = BEARER.replace_all(&out, "${1}<REDACTED>").into_owned();
    out = HEADER_SECRET.replace_all(&out, "${1}<REDACTED>").into_owned();
    out = QUERY_SECRET.replace_all(&out, "${1}<REDACTED>").into_owned();
    out = JSON_SECRET
        .replace_all(&out, |caps: &regex::Captures<'_>| {
            let key = &caps[1];
            let val = &caps[2];
            if val.is_empty() || val == "direct" {
                format!("{key}{val}{}", &caps[3])
            } else if key.to_ascii_lowercase().contains("downloadproxy") {
                format!("{key}{}{}", URL_CREDS.replace_all(val, "${1}://<REDACTED>@"), &caps[3])
            } else {
                format!("{key}<REDACTED>{}", &caps[3])
            }
        })
        .into_owned();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_paths_credentials_and_tokens() {
        let raw = r#"user=C:\Users\Alice\AppData\LocalLow\Player.log proxy=http://bob:s3cr3t@127.0.0.1:7890 Authorization: Bearer abc.def.ghi X-Report-Key: secret123 https://example.com/a?token=xyz999&ok=1 {"apiKey":"mykey","downloadProxy":"http://u:p@127.0.0.1:8080"}"#;
        let out = redact_sensitive(raw);
        assert!(!out.contains("Alice"), "should redact Windows user: {out}");
        assert!(!out.contains("s3cr3t"), "should redact proxy password: {out}");
        assert!(!out.contains("abc.def.ghi"), "should redact Bearer token: {out}");
        assert!(!out.contains("secret123"), "should redact X-Report-Key: {out}");
        assert!(!out.contains("xyz999"), "should redact query token: {out}");
        assert!(!out.contains("mykey"), "should redact json apiKey: {out}");
        assert!(!out.contains("u:p@"), "should redact proxy creds in json: {out}");
        assert!(out.contains("ok=1"), "should keep harmless query param: {out}");
        assert!(out.contains("127.0.0.1:8080"), "should keep proxy host:port: {out}");
    }

    /// 交给 AI 的查询结果是 JSON 文字，反斜杠是双写的
    #[test]
    fn redacts_paths_inside_json_text() {
        let raw = serde_json::json!({ "dir": r"C:\Users\Alice", "file": r"D:\Users\张 三\downloads\a.zip", "n": 1 }).to_string();
        let out = redact_sensitive(&raw);
        assert!(!out.contains("Alice") && !out.contains("张 三"), "{out}");
        let back: serde_json::Value = serde_json::from_str(&out).expect("脱敏后仍是合法的 JSON");
        assert_eq!(back["dir"], r"C:\Users\<USER>");
        assert_eq!(back["file"], r"D:\Users\<USER>\downloads\a.zip");
        if let Ok(home) = std::env::var("USERPROFILE") {
            let out = redact_sensitive(&serde_json::json!([format!(r"{home}\x")]).to_string());
            assert_eq!(out, r#"["C:\\Users\\<USER>\\x"]"#);
        }
    }

    #[test]
    fn github_tokens_never_reach_the_log() {
        let out = redact_sensitive("保存 github_pat_11ABCDEFG0123456789_abcdef 和 ghp_0123456789abcdefABCDEF0123456789abcd 失败");
        assert_eq!(out, "保存 <REDACTED> 和 <REDACTED> 失败");
        assert_eq!(redact_sensitive("名为 github_pat 的文件"), "名为 github_pat 的文件");
    }

    #[test]
    fn earlier_days_read_back_in_order() {
        let dir = std::env::temp_dir().join(format!("spt-applog-{}", crate::util::uid()));
        fs::create_dir_all(&dir).unwrap();
        let line = |t: &str, level: &str, source: &str, text: &str| format!("[2026-12-30 {t}.000] [{level}] [{source}] {text}\n");
        fs::write(dir.join("app-2026-12-30.101500.log"), line("10:00:00", "OK", "ui", "先写满的")).unwrap();
        fs::write(
            dir.join("app-2026-12-30.log"),
            [line("10:20:00", "WARN", "ui", "带 [方括号] 的"), line("10:21:00", "INFO", "mods", "内部的"), line("10:22:00", "ERROR", "panic", "崩溃"), "半行".into()].concat(),
        )
        .unwrap();
        fs::write(dir.join("app-2026-12-29.log"), "").unwrap();
        fs::write(dir.join("app-notes.log"), "x").unwrap();
        fs::write(dir.join("crash-20261230-000000.log"), "x").unwrap();

        assert_eq!(days_before(&dir, "2027-01-01 08:00:00.000"), ["2026-12-30", "2026-12-29"]);
        let (lines, cut) = read_before(&dir, "2026-12-30", "", 10);
        let got: Vec<_> = lines.iter().map(|l| (l["t"].as_str().unwrap(), l["k"].as_str().unwrap(), l["m"].as_str().unwrap())).collect();
        assert_eq!(got, [("10:00:00", "ok", "先写满的"), ("10:20:00", "warn", "带 [方括号] 的"), ("10:22:00", "err", "崩溃")]);
        assert!(!cut);
        let (last, cut) = read_before(&dir, "2026-12-30", "", 1);
        assert!(cut && last.len() == 1 && last[0]["m"] == "崩溃");
        // 今天的只给这次启动之前的；之前没有就不列今天
        assert_eq!(read_before(&dir, "2026-12-30", "2026-12-30 10:10:00.000", 10).0.len(), 1);
        assert_eq!(days_before(&dir, "2026-12-30 09:00:00.000"), ["2026-12-29"]);
        // 只认日期，不能借它读别的文件
        for bad in ["..", "2026-12-30.log", "2026-13-01", "2026-1-1", "../x"] {
            assert!(read_day(&dir, bad).is_none(), "{bad}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn writes_and_rotates_logs() {
        let dir = std::env::temp_dir().join(format!("spt-applog-{}", crate::util::uid()));
        let mut inner = LoggerInner::new(dir.clone());
        inner.write_line("INFO", "test", "hello world");
        inner.written = MAX_LOG_BYTES;
        inner.write_line("ERROR", "test", "after rotate");
        let (app, _crash) = recent_log_files(&dir, 10, 10);
        assert!(app.len() >= 2, "expected rotated log file, got {app:?}");
        let joined: String = app
            .iter()
            .filter_map(|p| fs::read_to_string(p).ok())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("hello world"));
        assert!(joined.contains("after rotate"));
        let _ = fs::remove_dir_all(&dir);
    }
}
