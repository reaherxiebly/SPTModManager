//! 稳健下载引擎（Forge 模组与 SPT 发布包共用）。
//!
//! 实测 Forge 版本的 `link`（sp-mod.com/mod/download/…）会 307 跳到真实文件主机，约 94%
//! 在 GitHub：github.com → release-assets.githubusercontent.com（带时效签名）。部分网络下
//! github.com 这一跳经常连不上，而文件主机本身可达。旧实现只发一次长超时请求，任何一跳
//! 卡住就整体失败，也不能续传。这里的做法：
//! - 共享客户端：跟随系统代理 / 自定义 HTTP 代理 / 强制直连；连接超时 10s，读空闲超时 45s；
//! - 手动逐跳跟随重定向；每一跳“对冲”请求：2.5s 内没有响应就追加一条新连接，先到先用；
//! - 429/503 遵循 Retry-After；整体最多 6 轮，指数退避；可选 GitHub 加速镜像（第 2 轮起）；
//! - `.part` 断点续传（Range / If-Range），签名链接过期时从源地址重新解析后继续；
//! - 按文件头识别 zip / 7z / rar / gz，识别网页与 exe；单个 DLL 自动打包成 zip；
//! - Google Drive / Dropbox / Pixeldrain / MediaFire 链接规范化，MEGA 提示手动下载；
//! - 进度、速度、重试轮次写入任务表，前端轮询显示，可取消、可续传重试。

use crate::config::Config;
use crate::error::{AppError, AppResult};
use crate::forge::is_private_host;
use crate::util::{read_json_safe, sanitize_name, uid, write_json};
use futures_util::stream::FuturesUnordered;
use futures_util::StreamExt;
use once_cell::sync::Lazy;
use regex::Regex;
use reqwest::header::{
    HeaderMap, ACCEPT, CONTENT_DISPOSITION, CONTENT_RANGE, CONTENT_TYPE, ETAG, IF_RANGE, LOCATION,
    RANGE, RETRY_AFTER, USER_AGENT,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const APP_UA: &str = concat!("SPTModManager/", env!("CARGO_PKG_VERSION"));
const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub const MAX_ROUNDS: u32 = 6;
const MAX_HOPS: usize = 10;
const HEDGE_AFTER: Duration = Duration::from_millis(2500);
const HEDGE_MAX: usize = 3;

// ---------------------------------------------------------------- 设置

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetSettings {
    /// "" = 跟随系统代理；"direct" = 强制直连；其余为 HTTP 代理地址。
    pub proxy: String,
    /// GitHub 加速镜像前缀（可选），仅在直连 GitHub 失败后的重试轮次使用。
    pub github_mirror: String,
}

pub fn settings_from_config(config: &Config) -> NetSettings {
    NetSettings {
        proxy: config.download_proxy.clone(),
        github_mirror: config.github_mirror.clone(),
    }
}

/// 规范化代理设置：空 = 系统代理，direct = 直连，`127.0.0.1:7897` 自动补全为 http://。
pub fn normalize_proxy(value: &str) -> AppResult<String> {
    let v = value.trim();
    if v.is_empty() || v.eq_ignore_ascii_case("system") {
        return Ok(String::new());
    }
    if v.eq_ignore_ascii_case("direct") || v.eq_ignore_ascii_case("none") {
        return Ok("direct".to_string());
    }
    let with_scheme = if v.contains("://") { v.to_string() } else { format!("http://{v}") };
    let bad = || AppError::new("代理地址格式不正确，例如 127.0.0.1:7897 或 http://127.0.0.1:7897");
    let url = reqwest::Url::parse(&with_scheme).map_err(|_| bad())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::new("仅支持 HTTP 代理（Clash / v2rayN 等的 HTTP 或混合端口）"));
    }
    if url.host_str().unwrap_or("").is_empty() || url.port().is_none() {
        return Err(bad());
    }
    Ok(with_scheme.trim_end_matches('/').to_string())
}

/// 规范化 GitHub 镜像前缀（必须 https，结尾补 /）。
pub fn normalize_mirror(value: &str) -> AppResult<String> {
    let v = value.trim();
    if v.is_empty() {
        return Ok(String::new());
    }
    let url = reqwest::Url::parse(v)
        .map_err(|_| AppError::new("镜像地址格式不正确，应为 https://镜像域名/ 形式"))?;
    if url.scheme() != "https" || url.host_str().unwrap_or("").is_empty() {
        return Err(AppError::new("镜像地址必须是 https 网址"));
    }
    Ok(if v.ends_with('/') { v.to_string() } else { format!("{v}/") })
}

fn build_clients(settings: &NetSettings) -> (reqwest::Client, reqwest::Client) {
    let make = |follow: bool| {
        let mut builder = reqwest::Client::builder()
            .user_agent(APP_UA)
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(45))
            .pool_idle_timeout(Duration::from_secs(90))
            .tcp_keepalive(Duration::from_secs(30))
            .redirect(if follow {
                reqwest::redirect::Policy::limited(10)
            } else {
                reqwest::redirect::Policy::none()
            });
        if settings.proxy == "direct" {
            builder = builder.no_proxy();
        } else if !settings.proxy.is_empty() {
            if let Ok(proxy) = reqwest::Proxy::all(&settings.proxy) {
                builder = builder.proxy(proxy);
            }
        }
        builder.build().unwrap_or_default()
    };
    (make(true), make(false))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------- 任务表

#[derive(Clone)]
struct Task {
    label: String,
    status: &'static str,
    stage: String,
    received: u64,
    total: u64,
    speed: f64,
    attempt: u32,
    host: String,
    error: String,
    file: String,
    page_url: String,
    started_at: String,
    started: Instant,
    finished: Option<Instant>,
    cancel: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DownloadMode {
    /// 模组压缩包或插件 DLL（默认；拒绝 .exe 与网页，单个 DLL 自动打包成 zip）。
    #[default]
    ArchiveOrDll,
    /// 官方安装器或运行库（允许 .exe，拒绝网页）。
    Executable,
    /// 汉化文本 / 压缩包 / DLL（允许 .json / .jsonc / 压缩包 / DLL，拒绝网页与 .exe）。
    LocalizationOrMod,
}

pub struct DownloadRequest<'a> {
    /// 稳定的任务键（同一键同时只允许一个下载，续传文件也按它命名）。
    pub key: String,
    pub label: String,
    pub url: String,
    /// 供前端“浏览器下载”使用的地址。
    pub page_url: String,
    pub dest_dir: PathBuf,
    /// 服务器没给出可用文件名时使用的名字（不含扩展名）。
    pub fallback_name: String,
    /// 指定最终文件名（如 SPT 发布包），会覆盖同名文件。
    pub exact_name: Option<String>,
    pub mode: DownloadMode,
    pub log: Option<&'a (dyn Fn(String) + Send + Sync)>,
}

pub struct Net {
    settings: RwLock<NetSettings>,
    api: RwLock<reqwest::Client>,
    raw: RwLock<reqwest::Client>,
    tasks: Mutex<HashMap<String, Task>>,
    /// 访问 api.github.com 用的令牌和剩余次数
    pub github: crate::gh_token::Access,
}

enum Failure {
    /// 可重试（网络抖动、限流、连接断开），可选等待时长。
    Retry(String, Option<Duration>),
    Fatal(AppError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sniff {
    Zip,
    SevenZip,
    Rar,
    Gzip,
    Dll,
    Exe,
    Json,
    Html,
    Unknown,
}

struct Tracker<'a> {
    net: &'a Net,
    key: String,
    cancel: Arc<AtomicBool>,
    log: Option<&'a (dyn Fn(String) + Send + Sync)>,
}

impl Tracker<'_> {
    fn update(&self, f: impl FnOnce(&mut Task)) {
        if let Some(task) = lock(&self.net.tasks).get_mut(&self.key) {
            f(task);
        }
    }

    fn stage(&self, text: impl Into<String>) {
        let text = text.into();
        if let Some(log) = self.log {
            log(text.clone());
        }
        self.update(|t| t.stage = text);
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

impl Net {
    pub fn new() -> Arc<Self> {
        let settings = NetSettings::default();
        let (api, raw) = build_clients(&settings);
        Arc::new(Self {
            settings: RwLock::new(settings),
            api: RwLock::new(api),
            raw: RwLock::new(raw),
            tasks: Mutex::new(HashMap::new()),
            github: Default::default(),
        })
    }

    /// 应用网络设置（变化时重建客户端）。
    pub fn apply(&self, settings: NetSettings) {
        if *self.settings.read().unwrap_or_else(|e| e.into_inner()) == settings {
            return;
        }
        let (api, raw) = build_clients(&settings);
        *self.api.write().unwrap_or_else(|e| e.into_inner()) = api;
        *self.raw.write().unwrap_or_else(|e| e.into_inner()) = raw;
        *self.settings.write().unwrap_or_else(|e| e.into_inner()) = settings;
        self.github.forget();
    }

    pub fn settings(&self) -> NetSettings {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// 普通 API / 图片请求用的客户端（自动跟随重定向）。
    pub fn api_client(&self) -> reqwest::Client {
        self.api.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn raw_client(&self) -> reqwest::Client {
        self.raw.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// 任务列表（最新在前；结束 30 分钟后自动清理）。
    pub fn tasks_json(&self) -> Vec<Value> {
        let mut map = lock(&self.tasks);
        map.retain(|_, t| t.finished.map(|f| f.elapsed() < Duration::from_secs(1800)).unwrap_or(true));
        let mut list: Vec<(&String, &Task)> = map.iter().collect();
        list.sort_by_key(|item| std::cmp::Reverse(item.1.started));
        list.into_iter()
            .map(|(key, t)| {
                json!({
                    "key": key,
                    "label": t.label,
                    "status": t.status,
                    "stage": t.stage,
                    "received": t.received,
                    "total": t.total,
                    "speed": t.speed.round(),
                    "attempt": t.attempt,
                    "maxAttempts": MAX_ROUNDS,
                    "host": t.host,
                    "error": t.error,
                    "file": t.file,
                    "pageUrl": t.page_url,
                    "startedAt": t.started_at,
                    "elapsedMs": t.finished.unwrap_or_else(Instant::now).duration_since(t.started).as_millis() as u64,
                })
            })
            .collect()
    }

    pub fn is_running(&self, key: &str) -> bool {
        lock(&self.tasks).get(key).map(|t| t.status == "running").unwrap_or(false)
    }

    pub fn cancel(&self, key: &str) -> bool {
        match lock(&self.tasks).get(key) {
            Some(t) if t.status == "running" => {
                t.cancel.store(true, Ordering::SeqCst);
                true
            }
            _ => false,
        }
    }

    pub fn dismiss(&self, key: &str) {
        let mut map = lock(&self.tasks);
        if map.get(key).map(|t| t.status != "running").unwrap_or(false) {
            map.remove(key);
        }
    }

    fn register(&self, req: &DownloadRequest<'_>) -> AppResult<Arc<AtomicBool>> {
        let mut map = lock(&self.tasks);
        if map.get(&req.key).map(|t| t.status == "running").unwrap_or(false) {
            return Err(AppError::new(format!("「{}」正在下载中，请等待完成", req.label)));
        }
        let cancel = Arc::new(AtomicBool::new(false));
        map.insert(
            req.key.clone(),
            Task {
                label: req.label.clone(),
                status: "running",
                stage: "准备下载…".to_string(),
                received: 0,
                total: 0,
                speed: 0.0,
                attempt: 1,
                host: String::new(),
                error: String::new(),
                file: String::new(),
                page_url: req.page_url.clone(),
                started_at: crate::util::now_iso(),
                started: Instant::now(),
                finished: None,
                cancel: cancel.clone(),
            },
        );
        Ok(cancel)
    }

    /// 下载到 `dest_dir`，返回最终文件路径。失败时保留 `.part` 供下次续传。
    pub async fn download(&self, req: DownloadRequest<'_>) -> AppResult<PathBuf> {
        let cancel = self.register(&req)?;
        let tracker = Tracker { net: self, key: req.key.clone(), cancel: cancel.clone(), log: req.log };
        crate::applog::info("download", format!("[{}] 开始下载: {}", req.key, req.url));
        let result = self.run(&req, &tracker).await;
        let cancelled = cancel.load(Ordering::Relaxed) && result.is_err();
        tracker.update(|t| {
            t.finished = Some(Instant::now());
            t.speed = 0.0;
            match &result {
                Ok(path) => {
                    t.status = "done";
                    t.stage = "下载完成".to_string();
                    t.file = file_name_of(path);
                    crate::applog::info("download", format!("[{}] 下载完成: {}", req.key, t.file));
                }
                Err(_) if cancelled => {
                    t.status = "cancelled";
                    t.stage = "已取消（已下载部分会保留，重试时从断点继续）".to_string();
                    crate::applog::warn("download", format!("[{}] 下载已取消", req.key));
                }
                Err(err) => {
                    t.status = "error";
                    t.stage = "下载失败".to_string();
                    t.error = err.error.clone();
                    crate::applog::error("download", format!("[{}] 下载失败: {}", req.key, err.error));
                }
            }
        });
        if cancelled {
            return Err(AppError::new("下载已取消"));
        }
        result
    }

    async fn run(&self, req: &DownloadRequest<'_>, t: &Tracker<'_>) -> AppResult<PathBuf> {
        let work = req.dest_dir.join(".downloading");
        tokio::fs::create_dir_all(&work)
            .await
            .map_err(|e| AppError::new(format!("无法创建下载目录 {}: {e}", work.display())))?;
        let stem: String = sanitize_name(&req.key).replace(' ', "_").chars().take(120).collect();
        let part = work.join(format!("{stem}.part"));
        let meta_file = work.join(format!("{stem}.json"));
        let mut meta = read_json_safe(&meta_file).await.unwrap_or_else(|| json!({}));
        let part_len = file_len(&part).await;
        if meta.get("url").and_then(|v| v.as_str()) != Some(req.url.as_str()) {
            if part_len > 0 {
                let _ = tokio::fs::remove_file(&part).await;
            }
            meta = json!({ "url": req.url });
        } else if part_len > 0 {
            t.stage(format!("发现未完成的下载（{}），将从断点继续", fmt_bytes(part_len)));
        }

        let mut last = "下载失败".to_string();
        for round in 1..=MAX_ROUNDS {
            if t.cancelled() {
                return Err(AppError::new("下载已取消"));
            }
            t.update(|task| task.attempt = round);
            match self.round(req, t, round, &part, &meta_file, &mut meta).await {
                Ok(name) => return self.finalize(req, t, &part, &meta_file, &name).await,
                Err(Failure::Fatal(err)) => return Err(err),
                Err(Failure::Retry(message, wait)) => {
                    last = message;
                    if round == MAX_ROUNDS {
                        break;
                    }
                    let delay = wait.unwrap_or_else(|| backoff(round));
                    crate::applog::warn(
                        "download",
                        format!("[{}] 第 {round}/{MAX_ROUNDS} 次失败，{} 秒后重试: {last}", req.key, delay.as_secs().max(1)),
                    );
                    t.stage(format!(
                        "{last}；{} 秒后进行第 {}/{} 次尝试…",
                        delay.as_secs().max(1),
                        round + 1,
                        MAX_ROUNDS
                    ));
                    let until = Instant::now() + delay;
                    while Instant::now() < until {
                        if t.cancelled() {
                            return Err(AppError::new("下载已取消"));
                        }
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                }
            }
        }
        let kept = file_len(&part).await;
        let mut message = format!("{last}（已自动尝试 {MAX_ROUNDS} 次）");
        if kept > 0 {
            message.push_str(&format!("。已下载的 {} 已保留，点“重试”会从断点继续", fmt_bytes(kept)));
        }
        message.push_str("。若持续失败：在「设置 → 网络与下载」中填写代理地址或 GitHub 加速镜像，或用浏览器下载后拖进管理器窗口（任意页面）。");
        Err(AppError::new(message))
    }

    /// 一轮完整尝试：从源地址逐跳解析，然后流式写入 `.part`。返回服务器给出的文件名。
    async fn round(
        &self,
        req: &DownloadRequest<'_>,
        t: &Tracker<'_>,
        round: u32,
        part: &Path,
        meta_file: &Path,
        meta: &mut Value,
    ) -> Result<String, Failure> {
        let client = self.raw_client();
        let mirror = if round >= 2 { self.settings().github_mirror } else { String::new() };
        let offset = file_len(part).await;
        let etag = meta
            .get("etag")
            .and_then(|v| v.as_str())
            .filter(|s| !s.starts_with("W/"))
            .map(|s| s.to_string());
        let mut url = normalize_url(&req.url).map_err(Failure::Fatal)?;
        let mut hops = 0usize;

        let (response, host) = loop {
            hops += 1;
            if hops > MAX_HOPS {
                return Err(Failure::Retry("重定向次数过多".to_string(), None));
            }
            let parsed = reqwest::Url::parse(&url)
                .map_err(|_| Failure::Fatal(AppError::new(format!("无效的下载地址: {url}"))))?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(Failure::Fatal(AppError::new(format!("不支持的下载地址: {url}"))));
            }
            let host = parsed.host_str().unwrap_or("").to_lowercase();
            if host.is_empty() || is_private_host(&host) {
                return Err(Failure::Fatal(AppError::new("下载地址指向本地或内网主机，已拦截")));
            }
            let via_mirror = !mirror.is_empty()
                && (host == "github.com" || host == "raw.githubusercontent.com");
            let target = if via_mirror { format!("{mirror}{url}") } else { url.clone() };
            let base = reqwest::Url::parse(&target).unwrap_or_else(|_| parsed.clone());
            t.update(|task| task.host = host.clone());
            t.stage(if via_mirror {
                format!("通过镜像连接 {host}…")
            } else {
                format!("连接 {host}…")
            });

            let range = (offset > 0).then(|| format!("bytes={offset}-"));
            let make = || {
                let mut builder = client
                    .get(&target)
                    .header(USER_AGENT, BROWSER_UA)
                    .header(ACCEPT, "*/*");
                if let Some(range) = &range {
                    builder = builder.header(RANGE, range.as_str());
                    if let Some(tag) = &etag {
                        builder = builder.header(IF_RANGE, tag.as_str());
                    }
                }
                builder
            };
            let resp = match send_hedged(make, &t.cancel).await {
                Ok(resp) => resp,
                Err(None) => return Err(Failure::Fatal(AppError::new("下载已取消"))),
                Err(Some(err)) => return Err(Failure::Retry(describe_error(&err, &host), None)),
            };
            let status = resp.status();
            let code = status.as_u16();
            if status.is_redirection() {
                let Some(location) = resp.headers().get(LOCATION).and_then(|v| v.to_str().ok()) else {
                    return Err(Failure::Retry(format!("{host} 返回了重定向但没有目标地址"), None));
                };
                let next = base
                    .join(location)
                    .map_err(|_| Failure::Retry(format!("{host} 返回了无效的重定向地址"), None))?;
                url = normalize_url(next.as_str()).map_err(Failure::Fatal)?;
                continue;
            }
            if code == 429 || code == 503 {
                let wait = retry_after(resp.headers())
                    .unwrap_or_else(|| backoff(round))
                    .min(Duration::from_secs(30));
                return Err(Failure::Retry(format!("{host} 限流或繁忙（HTTP {code}）"), Some(wait)));
            }
            if code == 416 && offset > 0 {
                let total = meta.get("total").and_then(|v| v.as_u64()).unwrap_or(0);
                if total > 0 && total == offset {
                    return Ok(meta.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string());
                }
                let _ = tokio::fs::remove_file(part).await;
                return Err(Failure::Retry("续传位置失效，将重新下载".to_string(), Some(Duration::from_secs(1))));
            }
            if status.is_server_error() || code == 408 || code == 425 {
                return Err(Failure::Retry(format!("{host} 暂时不可用（HTTP {code}）"), None));
            }
            if code == 403 && (host.ends_with("githubusercontent.com") || host.contains("amazonaws.com")) {
                return Err(Failure::Retry(
                    format!("{host} 拒绝访问（签名链接可能已过期），重新获取下载地址"),
                    Some(Duration::from_secs(1)),
                ));
            }
            if !status.is_success() {
                let hint = match code {
                    404 | 410 => "：文件不存在，作者可能已删除或更换了下载地址",
                    401 | 403 => "：需要登录或没有访问权限，请用浏览器下载",
                    _ => "",
                };
                return Err(Failure::Fatal(AppError::new(format!(
                    "下载失败：{host} 返回 HTTP {code}{hint}"
                ))));
            }
            if is_html(resp.headers()) {
                let body = read_limited(resp, 2 * 1024 * 1024).await;
                if let Some(next) = scrape_download_link(&base, &body) {
                    url = normalize_url(&next).map_err(Failure::Fatal)?;
                    continue;
                }
                return Err(Failure::Fatal(AppError::new(format!(
                    "下载地址（{host}）返回的是网页而不是文件，可能需要在网页上手动点击下载。请点“浏览器下载”，下载完成后把压缩包拖进管理器窗口（任意页面），或在版本列表中使用“关联本地包”。"
                ))));
            }
            break (resp, host);
        };

        let headers = response.headers().clone();
        let name = disposition_name(&headers)
            .or_else(|| url_file_name(response.url()))
            .unwrap_or_default();
        let mut start = 0u64;
        let mut total = response.content_length();
        if response.status().as_u16() == 206 {
            match parse_content_range(&headers) {
                Some((first, full)) if first == offset => {
                    start = offset;
                    total = full.or(total.map(|len| len + offset));
                }
                _ => {
                    let _ = tokio::fs::remove_file(part).await;
                    return Err(Failure::Retry(
                        "服务器返回的续传范围不匹配，将重新下载".to_string(),
                        Some(Duration::from_secs(1)),
                    ));
                }
            }
        }
        if start > 0 {
            if let (Some(prev), Some(now)) = (meta.get("total").and_then(|v| v.as_u64()), total) {
                if prev != now {
                    let _ = tokio::fs::remove_file(part).await;
                    return Err(Failure::Retry(
                        "远程文件已变化，将重新下载".to_string(),
                        Some(Duration::from_secs(1)),
                    ));
                }
            }
        }
        meta["total"] = json!(total);
        meta["name"] = json!(name);
        meta["etag"] = headers
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(|s| json!(s))
            .unwrap_or(Value::Null);
        let _ = write_json(meta_file, meta).await;

        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(start > 0)
            .truncate(start == 0)
            .open(part)
            .await
            .map_err(|e| Failure::Fatal(AppError::new(format!("无法写入下载文件 {}: {e}", part.display()))))?;
        let mut received = start;
        t.update(|task| {
            task.received = received;
            task.total = total.unwrap_or(0);
        });
        t.stage(if start > 0 {
            format!("从 {} 处继续下载（{host}）…", fmt_bytes(start))
        } else {
            format!("正在下载（{host}）…")
        });

        let mut stream = response.bytes_stream();
        let mut sample_at = Instant::now();
        let mut sample_bytes = 0u64;
        let mut speed = 0f64;
        let mut reported = Instant::now();
        let mut logged = Instant::now();
        let outcome: Result<(), Failure> = loop {
            let next = tokio::select! {
                next = stream.next() => next,
                _ = wait_cancel(&t.cancel) => break Err(Failure::Fatal(AppError::new("下载已取消"))),
            };
            let Some(chunk) = next else { break Ok(()) };
            let chunk = match chunk {
                Ok(chunk) => chunk,
                Err(err) => break Err(Failure::Retry(describe_error(&err, &host), None)),
            };
            if let Err(err) = file.write_all(&chunk).await {
                break Err(Failure::Fatal(AppError::new(format!(
                    "写入下载文件失败：{err}（磁盘空间不足或被安全软件拦截？）"
                ))));
            }
            received += chunk.len() as u64;
            sample_bytes += chunk.len() as u64;
            let elapsed = sample_at.elapsed();
            if elapsed >= Duration::from_millis(500) {
                let now_speed = sample_bytes as f64 / elapsed.as_secs_f64();
                speed = if speed == 0.0 { now_speed } else { speed * 0.6 + now_speed * 0.4 };
                sample_at = Instant::now();
                sample_bytes = 0;
            }
            if reported.elapsed() >= Duration::from_millis(250) {
                reported = Instant::now();
                t.update(|task| {
                    task.received = received;
                    task.speed = speed;
                });
                if let Some(log) = t.log {
                    if logged.elapsed() >= Duration::from_secs(2) {
                        logged = Instant::now();
                        log(progress_line(received, total, speed));
                    }
                }
            }
        };
        let _ = file.flush().await;
        drop(file);
        t.update(|task| {
            task.received = received;
            task.speed = 0.0;
        });
        outcome?;
        if let Some(total) = total {
            if received < total {
                return Err(Failure::Retry(
                    format!("连接提前断开（{} / {}）", fmt_bytes(received), fmt_bytes(total)),
                    None,
                ));
            }
            if received > total {
                let _ = tokio::fs::remove_file(part).await;
                return Err(Failure::Retry("下载大小超出预期，将重新下载".to_string(), None));
            }
        }
        if received == 0 {
            return Err(Failure::Fatal(AppError::new("下载的文件为空，请稍后重试或用浏览器下载")));
        }
        Ok(name)
    }

    async fn finalize(
        &self,
        req: &DownloadRequest<'_>,
        t: &Tracker<'_>,
        part: &Path,
        meta_file: &Path,
        name: &str,
    ) -> AppResult<PathBuf> {
        t.stage("校验文件格式…");
        let head = read_head(part, 4096).await?;
        let kind = sniff(&head);
        let ext = match req.mode {
            DownloadMode::Executable => match kind {
                Sniff::Exe => "exe",
                Sniff::Html | Sniff::Json => {
                    discard(part, meta_file).await;
                    return Err(AppError::new(
                        "下载到的是网页而不是安装程序（.exe），请重试或检查代理设置",
                    ));
                }
                _ => {
                    discard(part, meta_file).await;
                    return Err(AppError::new("下载到的文件不是有效的 Windows 可执行程序（.exe）"));
                }
            },
            DownloadMode::LocalizationOrMod => match kind {
                Sniff::Zip => "zip",
                Sniff::SevenZip => "7z",
                Sniff::Rar => "rar",
                Sniff::Gzip => "tgz",
                Sniff::Dll => "dll",
                Sniff::Json => {
                    if name.to_ascii_lowercase().ends_with(".jsonc") {
                        "jsonc"
                    } else {
                        "json"
                    }
                }
                Sniff::Exe => {
                    discard(part, meta_file).await;
                    return Err(AppError::new(
                        "下载到的是可执行程序（.exe），不能当作汉化或模组安装",
                    ));
                }
                Sniff::Html => {
                    discard(part, meta_file).await;
                    return Err(AppError::new(
                        "下载到的是网页而不是汉化文件或压缩包（该页面可能需要登录或手动点击下载）",
                    ));
                }
                Sniff::Unknown => match localization_or_archive_ext(name) {
                    Some(ext) => ext,
                    None => {
                        discard(part, meta_file).await;
                        let sig: Vec<String> = head.iter().take(4).map(|b| format!("{b:02X}")).collect();
                        return Err(AppError::new(format!(
                            "无法识别下载文件的格式（文件头 {}），请确认链接指向 ZIP / 7Z / RAR / DLL / JSON / JSONC 文件",
                            sig.join(" ")
                        )));
                    }
                },
            },
            DownloadMode::ArchiveOrDll => match kind {
                Sniff::Zip => "zip",
                Sniff::SevenZip => "7z",
                Sniff::Rar => "rar",
                Sniff::Gzip => "tgz",
                Sniff::Dll => "dll",
                Sniff::Exe => {
                    discard(part, meta_file).await;
                    return Err(AppError::new(
                        "下载到的是可执行程序（.exe）而不是模组压缩包。该模组可能是独立工具，请用浏览器下载并按作者说明使用",
                    ));
                }
                Sniff::Html | Sniff::Json => {
                    discard(part, meta_file).await;
                    return Err(AppError::new(
                        "下载到的是网页而不是压缩包（下载站可能要求手动点击）。请点“浏览器下载”，完成后拖进管理器窗口（任意页面）",
                    ));
                }
                Sniff::Unknown => match archive_ext(name) {
                    Some(ext) => ext,
                    None => {
                        discard(part, meta_file).await;
                        let sig: Vec<String> = head.iter().take(4).map(|b| format!("{b:02X}")).collect();
                        return Err(AppError::new(format!(
                            "无法识别下载文件的格式（文件头 {}），它可能不是模组压缩包",
                            sig.join(" ")
                        )));
                    }
                },
            },
        };
        tokio::fs::create_dir_all(&req.dest_dir).await?;
        let stem = file_stem_for(name, &req.fallback_name);
        let dest = match &req.exact_name {
            Some(exact) => req.dest_dir.join(exact),
            None if kind == Sniff::Dll => unique_path(&req.dest_dir, &format!("{stem}.zip")).await,
            None => unique_path(&req.dest_dir, &format!("{stem}.{ext}")).await,
        };
        if kind == Sniff::Dll && req.exact_name.is_none() {
            let dll_name = {
                let raw = sanitize_name(Path::new(name).file_name().and_then(|n| n.to_str()).unwrap_or(""));
                if raw.to_ascii_lowercase().ends_with(".dll") { raw } else { format!("{stem}.dll") }
            };
            wrap_in_zip(part, &dest, &dll_name).await?;
            let _ = tokio::fs::remove_file(part).await;
            t.stage(format!("下载的是单个 DLL，已自动打包为 {}", file_name_of(&dest)));
        } else {
            if req.exact_name.is_some() && dest.exists() {
                let _ = tokio::fs::remove_file(&dest).await;
            }
            tokio::fs::rename(part, &dest)
                .await
                .map_err(|e| AppError::new(format!("保存下载文件失败：{e}")))?;
        }
        let _ = tokio::fs::remove_file(meta_file).await;
        if let Some(dir) = part.parent() {
            let _ = tokio::fs::remove_dir(dir).await; // 仅在目录已空时成功
        }
        Ok(dest)
    }

    /// 拉取 JSON API（如 GitHub Releases / Microsoft .NET 元数据），复用代理设置。
    pub async fn fetch_json(&self, url: &str) -> AppResult<Value> {
        let parsed = reqwest::Url::parse(url)
            .map_err(|_| AppError::new(format!("无效的地址: {url}")))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(AppError::new("仅支持 http/https 地址"));
        }
        let host = parsed.host_str().unwrap_or("").to_lowercase();
        if host.is_empty() || is_private_host(&host) {
            return Err(AppError::new("地址指向本地或内网主机，已拦截"));
        }
        let client = self.api_client();
        let github = host == "api.github.com";
        // 冒烟脚本把 GitHub 换成本机的假接口时，这里也跟着换，不然会真的连出去
        let url = &match std::env::var("SPT_MM_GITHUB_BASE") {
            Ok(base) if github => url.replacen("https://api.github.com", &base, 1),
            _ => url.to_string(),
        };
        // 还在限制中，再问也是一样，恢复之前不问了
        let until = if github { self.github.limited_until() } else { 0 };
        if until > 0 {
            return Err(AppError::new(self.github.limit_text(until)));
        }
        let mut last_err = String::new();
        let mut attempt = 0;
        while attempt < 2 {
            let mut req = client
                .get(url)
                .header(USER_AGENT, APP_UA)
                .header(ACCEPT, "application/vnd.github+json, application/json;q=0.9, */*;q=0.8")
                .timeout(Duration::from_secs(20));
            let mut used = String::new();
            if github {
                (req, used) = self.github.attach(req.header("X-GitHub-Api-Version", "2022-11-28"));
            }
            match req.send().await {
                Ok(resp) => {
                    let status = resp.status();
                    // 令牌失效了：不带令牌再查一次，不算在重试里
                    if github && self.github.note(status.as_u16(), resp.headers(), &used) {
                        continue;
                    }
                    if status.is_success() {
                        return resp
                            .json::<Value>()
                            .await
                            .map_err(|e| AppError::new(format!("解析响应失败（{host}）：{e}")));
                    }
                    let code = status.as_u16();
                    last_err = match crate::gh_token::limited_by(code, resp.headers()).filter(|_| github) {
                        Some(until) => self.github.limit_text(until),
                        None => format!("{host} 返回 HTTP {code}"),
                    };
                    if code < 500 && code != 429 {
                        break;
                    }
                }
                Err(err) => {
                    last_err = describe_error(&err, &host);
                }
            }
            if attempt == 0 {
                tokio::time::sleep(Duration::from_millis(800)).await;
            }
            attempt += 1;
        }
        Err(AppError::new(last_err))
    }

    /// 拉取文本/原始文件字节（支持 GitHub raw 镜像回退）。
    pub async fn fetch_bytes(&self, url: &str, max_bytes: usize) -> AppResult<Vec<u8>> {
        let parsed = reqwest::Url::parse(url)
            .map_err(|_| AppError::new(format!("无效的地址: {url}")))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(AppError::new("仅支持 http/https 地址"));
        }
        let host = parsed.host_str().unwrap_or("").to_lowercase();
        if host.is_empty() || is_private_host(&host) {
            return Err(AppError::new("地址指向本地或内网主机，已拦截"));
        }
        let mirror = self.settings().github_mirror;
        let client = self.api_client();
        let mut urls = vec![url.to_string()];
        if !mirror.is_empty() && (host == "github.com" || host == "raw.githubusercontent.com") {
            urls.push(format!("{mirror}{url}"));
        }
        let mut last_err = String::new();
        for target in urls {
            match client
                .get(&target)
                .header(USER_AGENT, BROWSER_UA)
                .header(ACCEPT, "*/*")
                .timeout(Duration::from_secs(30))
                .send()
                .await
            {
                Ok(resp) => {
                    if !resp.status().is_success() {
                        last_err = format!("{host} 返回 HTTP {}", resp.status().as_u16());
                        continue;
                    }
                    let mut out = Vec::new();
                    let mut stream = resp.bytes_stream();
                    let mut failed = false;
                    while let Some(chunk) = stream.next().await {
                        match chunk {
                            Ok(bytes) => {
                                if out.len() + bytes.len() > max_bytes {
                                    return Err(AppError::new("远程文件超过大小限制"));
                                }
                                out.extend_from_slice(&bytes);
                            }
                            Err(err) => {
                                last_err = describe_error(&err, &host);
                                failed = true;
                                break;
                            }
                        }
                    }
                    if !failed && !out.is_empty() {
                        return Ok(out);
                    }
                }
                Err(err) => {
                    last_err = describe_error(&err, &host);
                }
            }
        }
        Err(AppError::new(if last_err.is_empty() {
            format!("获取 {host} 内容失败")
        } else {
            last_err
        }))
    }

    /// 网络诊断：并发探测 Forge 与 GitHub 相关主机的连通性。
    pub async fn diagnose(&self) -> Vec<Value> {
        let targets = [
            ("Forge 模组库", "https://sp-mod.com/"),
            ("GitHub（下载跳转）", "https://github.com/"),
            ("GitHub 文件服务器", "https://release-assets.githubusercontent.com/"),
        ];
        let client = self.raw_client();
        let mirror = self.settings().github_mirror;
        let mut checks: Vec<(String, String)> =
            targets.iter().map(|(n, u)| (n.to_string(), u.to_string())).collect();
        if !mirror.is_empty() {
            checks.push(("GitHub 加速镜像".to_string(), mirror));
        }
        let futures = checks.into_iter().map(|(name, url)| {
            let client = client.clone();
            async move {
                let host = reqwest::Url::parse(&url)
                    .ok()
                    .and_then(|u| u.host_str().map(|h| h.to_string()))
                    .unwrap_or_default();
                let started = Instant::now();
                let result = client
                    .get(&url)
                    .header(USER_AGENT, BROWSER_UA)
                    .timeout(Duration::from_secs(12))
                    .send()
                    .await;
                let ms = started.elapsed().as_millis() as u64;
                match result {
                    Ok(resp) => json!({ "name": name, "host": host, "ok": true, "ms": ms, "status": resp.status().as_u16() }),
                    Err(err) => json!({ "name": name, "host": host, "ok": false, "ms": ms, "error": describe_error(&err, &host) }),
                }
            }
        });
        futures_util::future::join_all(futures).await
    }
}

// ---------------------------------------------------------------- 网络辅助

type SendFuture = Pin<Box<dyn Future<Output = Result<reqwest::Response, reqwest::Error>> + Send>>;

/// 对冲请求：首个请求 2.5s 内没有响应就再发一条，最多 3 条并行，先到先用。
/// 返回 `Err(None)` 表示已取消。
async fn send_hedged<F>(make: F, cancel: &AtomicBool) -> Result<reqwest::Response, Option<reqwest::Error>>
where
    F: Fn() -> reqwest::RequestBuilder,
{
    let mut pending: FuturesUnordered<SendFuture> = FuturesUnordered::new();
    pending.push(Box::pin(make().send()));
    let mut launched = 1usize;
    loop {
        tokio::select! {
            next = pending.next(), if !pending.is_empty() => match next {
                Some(Ok(resp)) => return Ok(resp),
                Some(Err(err)) => {
                    if pending.is_empty() {
                        if launched >= HEDGE_MAX {
                            return Err(Some(err));
                        }
                        pending.push(Box::pin(make().send()));
                        launched += 1;
                    }
                }
                None => {
                    if launched >= HEDGE_MAX {
                        return Err(None);
                    }
                    pending.push(Box::pin(make().send()));
                    launched += 1;
                }
            },
            _ = tokio::time::sleep(HEDGE_AFTER), if launched < HEDGE_MAX => {
                pending.push(Box::pin(make().send()));
                launched += 1;
            }
            _ = wait_cancel(cancel) => return Err(None),
        }
    }
}

async fn wait_cancel(flag: &AtomicBool) {
    loop {
        if flag.load(Ordering::Relaxed) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

fn backoff(round: u32) -> Duration {
    Duration::from_secs(match round {
        0 | 1 => 2,
        2 => 4,
        3 => 8,
        4 => 15,
        _ => 20,
    })
}

fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    headers
        .get(RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
        .map(Duration::from_secs)
}

fn is_html(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|ct| {
            let ct = ct.to_ascii_lowercase();
            ct.contains("text/html") || ct.contains("application/xhtml")
        })
        .unwrap_or(false)
}

async fn read_limited(resp: reqwest::Response, limit: usize) -> String {
    let mut out: Vec<u8> = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(Ok(chunk)) = stream.next().await {
        out.extend_from_slice(&chunk);
        if out.len() >= limit {
            break;
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn error_chain(err: &dyn std::error::Error) -> String {
    let mut text = err.to_string();
    let mut source = err.source();
    while let Some(inner) = source {
        text.push_str(" | ");
        text.push_str(&inner.to_string());
        source = inner.source();
    }
    text
}

/// 核对来源给出的 SHA-256，对不上就删掉文件。`source_name` 是来源上的文件名：
/// 单个 DLL 下载后会打包成 zip，已经不是原来的文件，没法核对。
pub async fn check_sha256(saved: &Path, source_name: &str, expected: &str) -> AppResult<()> {
    if expected.is_empty() || source_name.to_ascii_lowercase().ends_with(".dll") {
        return Ok(());
    }
    let actual = crate::util::sha256_hex_file(saved).await.unwrap_or_default();
    if actual.eq_ignore_ascii_case(expected) {
        return Ok(());
    }
    let _ = tokio::fs::remove_file(saved).await;
    Err(AppError::new("下载文件 SHA-256 校验失败，已删除，请重试"))
}

/// 把 reqwest 错误翻译成用户能看懂的中文。
pub fn describe_error(err: &reqwest::Error, host: &str) -> String {
    let chain = error_chain(err).to_lowercase();
    let hint = if host == "github.com" || host.ends_with(".github.com") {
        "（GitHub 在部分网络环境下连接不稳定）"
    } else {
        ""
    };
    if chain.contains("proxy") || chain.contains("tunnel") {
        return format!("代理连接失败（{host}），请检查代理软件是否运行、端口是否正确");
    }
    if err.is_timeout() || chain.contains("timed out") || chain.contains("10060") {
        return format!("连接 {host} 超时{hint}");
    }
    if chain.contains("dns") || chain.contains("lookup") || chain.contains("no such host") || chain.contains("11001") {
        return format!("无法解析域名 {host}（DNS 失败）");
    }
    if chain.contains("certificate") || chain.contains("tls") || chain.contains("handshake") {
        return format!("与 {host} 建立加密连接失败{hint}");
    }
    if err.is_connect() {
        return format!("无法连接 {host}{hint}");
    }
    if err.is_body() || err.is_decode() || chain.contains("reset") || chain.contains("closed") || chain.contains("10054") {
        return format!("与 {host} 的传输中断");
    }
    let text: String = err.to_string().chars().take(160).collect();
    format!("网络错误（{host}）：{text}")
}

/// 下载站链接规范化（网盘分享页 → 直链）。
pub fn normalize_url(raw: &str) -> AppResult<String> {
    let mut url = reqwest::Url::parse(raw.trim())
        .map_err(|_| AppError::new(format!("无效的下载地址: {raw}")))?;
    let host = url.host_str().unwrap_or("").to_lowercase();
    let is = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
    if is("mega.nz") || is("mega.co.nz") || is("mega.io") {
        return Err(AppError::new(
            "该版本托管在 MEGA 网盘（端到端加密），无法自动下载。请点“浏览器下载”，完成后拖进管理器窗口（任意页面），或在版本列表中使用“关联本地包”。",
        ));
    }
    if host == "drive.google.com" || host == "docs.google.com" {
        if let Some(id) = google_drive_id(&url) {
            return Ok(format!(
                "https://drive.usercontent.google.com/download?id={id}&export=download&confirm=t"
            ));
        }
    }
    if is("dropbox.com") {
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .filter(|(k, _)| k != "dl" && k != "raw")
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        url.query_pairs_mut().clear().extend_pairs(pairs).append_pair("dl", "1");
        return Ok(url.to_string());
    }
    if is("pixeldrain.com") {
        if let Some(id) = url.path().strip_prefix("/u/").map(|s| s.trim_end_matches('/').to_string()) {
            if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()) {
                return Ok(format!("https://pixeldrain.com/api/file/{id}?download"));
            }
        }
    }
    if host == "github.com" && url.path().contains("/blob/") {
        let path = url.path().replacen("/blob/", "/raw/", 1);
        url.set_path(&path);
        return Ok(url.to_string());
    }
    Ok(url.to_string())
}

fn google_drive_id(url: &reqwest::Url) -> Option<String> {
    let valid = |id: &str| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if let Some(segments) = url.path_segments() {
        let segments: Vec<&str> = segments.collect();
        if let Some(pos) = segments.iter().position(|s| *s == "d") {
            if let Some(id) = segments.get(pos + 1) {
                if valid(id) {
                    return Some(id.to_string());
                }
            }
        }
    }
    url.query_pairs()
        .find(|(k, _)| k == "id")
        .map(|(_, v)| v.into_owned())
        .filter(|v| valid(v))
}

fn html_unescape(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&#x3D;", "=")
        .replace("&#61;", "=")
}

/// 从网盘中转页里找出真正的下载地址（MediaFire 按钮、Google Drive 病毒扫描确认页、meta refresh）。
fn scrape_download_link(base: &reqwest::Url, html: &str) -> Option<String> {
    let host = base.host_str().unwrap_or("").to_lowercase();
    if host.ends_with("mediafire.com") {
        static MEDIAFIRE: Lazy<Regex> = Lazy::new(|| {
            Regex::new(r#"href="(https?://download[0-9a-z-]*\.mediafire\.com/[^"]+)""#).unwrap()
        });
        if let Some(c) = MEDIAFIRE.captures(html) {
            return Some(html_unescape(&c[1]));
        }
    }
    if host.contains("google.com") || host.contains("googleusercontent.com") {
        static FORM: Lazy<Regex> =
            Lazy::new(|| Regex::new(r#"(?is)(<form[^>]*download-form[^>]*>)(.*?)</form>"#).unwrap());
        static ACTION: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?i)action="([^"]+)""#).unwrap());
        static INPUT: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?i)<input[^>]*>"#).unwrap());
        static NAME: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?i)\bname="([^"]+)""#).unwrap());
        static VALUE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?i)\bvalue="([^"]*)""#).unwrap());
        if let Some(form) = FORM.captures(html) {
            let action = ACTION.captures(&form[1]).map(|c| html_unescape(&c[1]))?;
            let mut target = base.join(&action).ok()?;
            {
                let mut query = target.query_pairs_mut();
                for input in INPUT.find_iter(&form[2]) {
                    let tag = input.as_str();
                    if let (Some(n), Some(v)) = (NAME.captures(tag), VALUE.captures(tag)) {
                        query.append_pair(&n[1], &html_unescape(&v[1]));
                    }
                }
            }
            return Some(target.to_string());
        }
    }
    static REFRESH: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?i)<meta[^>]+http-equiv=["']?refresh["']?[^>]+content=["'][^"']*url=([^"'>\s]+)"#).unwrap()
    });
    if let Some(c) = REFRESH.captures(html) {
        return base.join(&html_unescape(&c[1])).ok().map(|u| u.to_string());
    }
    None
}

fn percent_decode(value: &str) -> String {
    percent_encoding::percent_decode_str(value).decode_utf8_lossy().to_string()
}

/// 解析 Content-Disposition 文件名（支持 RFC 5987 的 filename*=UTF-8''…）。
fn disposition_name(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(CONTENT_DISPOSITION)?;
    let text = String::from_utf8_lossy(raw.as_bytes()).to_string();
    static STAR: Lazy<Regex> =
        Lazy::new(|| Regex::new(r#"(?i)filename\*\s*=\s*([\w-]*)'[^']*'([^;]+)"#).unwrap());
    static PLAIN: Lazy<Regex> =
        Lazy::new(|| Regex::new(r#"(?i)filename\s*=\s*(?:"([^"]*)"|([^;]+))"#).unwrap());
    let pick = |value: String| -> Option<String> {
        let value = value.replace('\\', "/");
        let name = value.rsplit('/').next().unwrap_or("").trim().to_string();
        (!name.is_empty()).then_some(name)
    };
    if let Some(c) = STAR.captures(&text) {
        if let Some(name) = pick(percent_decode(c[2].trim().trim_matches('"'))) {
            return Some(name);
        }
    }
    if let Some(c) = PLAIN.captures(&text) {
        let value = c.get(1).or_else(|| c.get(2)).map(|m| m.as_str().trim().to_string())?;
        return pick(percent_decode(&value));
    }
    None
}

fn url_file_name(url: &reqwest::Url) -> Option<String> {
    let segment = url.path_segments()?.rfind(|s| !s.is_empty())?;
    let name = percent_decode(segment);
    (!name.is_empty()).then_some(name)
}

fn parse_content_range(headers: &HeaderMap) -> Option<(u64, Option<u64>)> {
    let value = headers.get(CONTENT_RANGE)?.to_str().ok()?;
    let rest = value.trim().strip_prefix("bytes")?.trim();
    let (range, total) = rest.split_once('/')?;
    let (first, _) = range.split_once('-')?;
    Some((first.trim().parse().ok()?, total.trim().parse().ok()))
}

// ---------------------------------------------------------------- 文件辅助

async fn discard(part: &Path, meta_file: &Path) {
    let _ = tokio::fs::remove_file(part).await;
    let _ = tokio::fs::remove_file(meta_file).await;
}

async fn file_len(path: &Path) -> u64 {
    tokio::fs::metadata(path).await.map(|m| m.len()).unwrap_or(0)
}

async fn read_head(path: &Path, limit: usize) -> AppResult<Vec<u8>> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut buf = vec![0u8; limit];
    let mut filled = 0usize;
    while filled < limit {
        let n = file.read(&mut buf[filled..]).await?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    buf.truncate(filled);
    Ok(buf)
}

fn sniff(head: &[u8]) -> Sniff {
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") || head.starts_with(b"PK\x07\x08") {
        return Sniff::Zip;
    }
    if head.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        return Sniff::SevenZip;
    }
    if head.starts_with(b"Rar!\x1A\x07") {
        return Sniff::Rar;
    }
    if head.starts_with(&[0x1F, 0x8B]) {
        return Sniff::Gzip;
    }
    if head.starts_with(b"MZ") {
        return if pe_is_dll(head) { Sniff::Dll } else { Sniff::Exe };
    }
    let text: Vec<u8> = head
        .iter()
        .skip_while(|b| b.is_ascii_whitespace() || **b == 0xEF || **b == 0xBB || **b == 0xBF)
        .take(16)
        .map(|b| b.to_ascii_lowercase())
        .collect();
    if text.starts_with(b"<!doctype") || text.starts_with(b"<html") || text.starts_with(b"<head") || text.starts_with(b"<?xml") {
        return Sniff::Html;
    }
    if text.starts_with(b"{") || text.starts_with(b"[") || text.starts_with(b"//") || text.starts_with(b"/*") {
        return Sniff::Json;
    }
    Sniff::Unknown
}

/// PE 文件头的 IMAGE_FILE_DLL 标志；读不到完整头时按 DLL 处理（模组几乎都是 DLL）。
fn pe_is_dll(head: &[u8]) -> bool {
    if head.len() < 0x40 {
        return true;
    }
    let offset = u32::from_le_bytes([head[0x3C], head[0x3D], head[0x3E], head[0x3F]]) as usize;
    if offset + 24 > head.len() || &head[offset..offset + 4] != b"PE\0\0" {
        return true;
    }
    let characteristics = u16::from_le_bytes([head[offset + 22], head[offset + 23]]);
    characteristics & 0x2000 != 0
}

fn archive_ext(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        Some("zip")
    } else if lower.ends_with(".7z") {
        Some("7z")
    } else if lower.ends_with(".rar") {
        Some("rar")
    } else {
        None
    }
}

fn localization_or_archive_ext(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".jsonc") {
        Some("jsonc")
    } else if lower.ends_with(".json") {
        Some("json")
    } else {
        archive_ext(name)
    }
}

/// 由服务器文件名得到本地文件名主干；无意义的名字（download / uc / 纯数字）改用备用名。
fn file_stem_for(name: &str, fallback: &str) -> String {
    let fallback_stem = || sanitize_name(fallback).chars().take(120).collect::<String>();
    let raw = Path::new(name).file_name().and_then(|n| n.to_str()).unwrap_or("").trim().to_string();
    if raw.is_empty() {
        return fallback_stem();
    }
    let base = sanitize_name(&raw);
    let lower = base.to_ascii_lowercase();
    let mut stem = base.clone();
    for ext in [".tar.gz", ".tgz", ".zip", ".7z", ".rar", ".dll", ".gz", ".exe", ".jsonc", ".json"] {
        if lower.ends_with(ext) {
            stem = base[..base.len() - ext.len()].to_string();
            break;
        }
    }
    let stem = stem.trim().trim_matches('.').to_string();
    let letters = stem.chars().filter(|c| c.is_alphabetic()).count();
    let generic = ["download", "uc", "file", "view", "mod", "release"].contains(&stem.to_lowercase().as_str());
    if letters < 2 || generic {
        return fallback_stem();
    }
    stem.chars().take(120).collect()
}

async fn unique_path(dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dir.join(file_name);
    if tokio::fs::metadata(&candidate).await.is_err() {
        return candidate;
    }
    let (stem, ext) = match file_name.rfind('.') {
        Some(index) if index > 0 => (&file_name[..index], &file_name[index..]),
        _ => (file_name, ""),
    };
    let id = uid();
    dir.join(format!("{stem}-{}{ext}", &id[..6]))
}

async fn wrap_in_zip(src: &Path, dest: &Path, entry: &str) -> AppResult<()> {
    let (src, dest, entry) = (src.to_path_buf(), dest.to_path_buf(), entry.to_string());
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let mut input = std::fs::File::open(&src)?;
        let output = std::fs::File::create(&dest)?;
        let mut writer = zip::ZipWriter::new(output);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        writer.start_file(entry, options)?;
        std::io::copy(&mut input, &mut writer)?;
        writer.finish()?;
        Ok(())
    })
    .await
    .map_err(|e| AppError::new(e.to_string()))?
}

fn file_name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

pub fn fmt_bytes(n: u64) -> String {
    let n = n as f64;
    if n >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} GB", n / 1024.0 / 1024.0 / 1024.0)
    } else if n >= 1024.0 * 1024.0 {
        format!("{:.1} MB", n / 1024.0 / 1024.0)
    } else if n >= 1024.0 {
        format!("{:.0} KB", n / 1024.0)
    } else {
        format!("{n:.0} B")
    }
}

fn progress_line(received: u64, total: Option<u64>, speed: f64) -> String {
    let speed_text = if speed > 0.0 { format!("，{}/s", fmt_bytes(speed as u64)) } else { String::new() };
    match total {
        Some(total) if total > 0 => format!(
            "已下载 {} / {}（{:.0}%{speed_text}）",
            fmt_bytes(received),
            fmt_bytes(total),
            received as f64 * 100.0 / total as f64
        ),
        _ => format!("已下载 {}{speed_text}", fmt_bytes(received)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniff_signatures() {
        assert_eq!(sniff(b"PK\x03\x04rest"), Sniff::Zip);
        assert_eq!(sniff(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C, 0, 4]), Sniff::SevenZip);
        assert_eq!(sniff(b"Rar!\x1A\x07\x01\x00"), Sniff::Rar);
        assert_eq!(sniff(b"  <!DOCTYPE html><html>"), Sniff::Html);
        assert_eq!(sniff(b"\x00\x01\x02\x03"), Sniff::Unknown);
    }

    #[test]
    fn pe_dll_flag() {
        let mut head = vec![0u8; 512];
        head[0] = b'M';
        head[1] = b'Z';
        head[0x3C] = 0x80;
        head[0x80..0x84].copy_from_slice(b"PE\0\0");
        head[0x80 + 22] = 0x02;
        head[0x80 + 23] = 0x20; // characteristics 0x2002 → DLL
        assert_eq!(sniff(&head), Sniff::Dll);
        head[0x80 + 23] = 0x00; // 0x0002 → EXE
        assert_eq!(sniff(&head), Sniff::Exe);
    }

    #[test]
    fn normalize_known_hosts() {
        assert_eq!(
            normalize_url("https://drive.google.com/file/d/1AbC-d_E/view?usp=sharing").unwrap(),
            "https://drive.usercontent.google.com/download?id=1AbC-d_E&export=download&confirm=t"
        );
        assert_eq!(
            normalize_url("https://www.dropbox.com/s/abc/mod.zip?dl=0").unwrap(),
            "https://www.dropbox.com/s/abc/mod.zip?dl=1"
        );
        assert_eq!(
            normalize_url("https://pixeldrain.com/u/AbCd12").unwrap(),
            "https://pixeldrain.com/api/file/AbCd12?download"
        );
        assert!(normalize_url("https://mega.nz/file/xyz#key").is_err());
        let plain = "https://github.com/a/b/releases/download/v1/x.zip";
        assert_eq!(normalize_url(plain).unwrap(), plain);
    }

    #[test]
    fn content_disposition_names() {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_DISPOSITION, "attachment; filename=SAIN-4.1.0.zip".parse().unwrap());
        assert_eq!(disposition_name(&headers).as_deref(), Some("SAIN-4.1.0.zip"));
        headers.insert(
            CONTENT_DISPOSITION,
            "attachment; filename=\"x.zip\"; filename*=UTF-8''%E6%B1%89%E5%8C%96.7z".parse().unwrap(),
        );
        assert_eq!(disposition_name(&headers).as_deref(), Some("汉化.7z"));
    }

    #[test]
    fn content_range_parse() {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_RANGE, "bytes 100-199/1000".parse().unwrap());
        assert_eq!(parse_content_range(&headers), Some((100, Some(1000))));
        headers.insert(CONTENT_RANGE, "bytes 5-9/*".parse().unwrap());
        assert_eq!(parse_content_range(&headers), Some((5, None)));
    }

    #[test]
    fn stems_and_proxy() {
        assert_eq!(file_stem_for("SAIN-4.1.0.zip", "fb"), "SAIN-4.1.0");
        assert_eq!(file_stem_for("download", "Mod-1.0"), "Mod-1.0");
        assert_eq!(file_stem_for("", "Mod-1.0"), "Mod-1.0");
        assert_eq!(normalize_proxy("127.0.0.1:7897").unwrap(), "http://127.0.0.1:7897");
        assert_eq!(normalize_proxy("").unwrap(), "");
        assert_eq!(normalize_proxy("DIRECT").unwrap(), "direct");
        assert!(normalize_proxy("socks5://127.0.0.1:1080").is_err());
        assert_eq!(normalize_mirror("https://ghfast.top").unwrap(), "https://ghfast.top/");
        assert!(normalize_mirror("http://x.y/").is_err());
    }

    #[tokio::test]
    async fn downloads_are_checked_against_the_published_hash() {
        let file = std::env::temp_dir().join(format!("spt-sha-{}.zip", crate::util::uid()));
        std::fs::write(&file, b"abc").unwrap();
        let good = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        assert!(check_sha256(&file, "Foo.zip", good).await.is_ok());
        assert!(check_sha256(&file, "Foo.zip", "").await.is_ok(), "来源没给校验值");
        // 单个 DLL 已经打包成 zip，校验值是原文件的，对不上是正常的
        assert!(check_sha256(&file, "Foo.DLL", "00").await.is_ok());
        assert!(check_sha256(&file, "Foo.zip", "00").await.is_err());
        assert!(!file.exists(), "对不上的文件不留着");
    }

    #[test]
    fn scrape_google_confirm_form() {
        let base = reqwest::Url::parse("https://drive.usercontent.google.com/download?id=abc").unwrap();
        let html = r#"<form id="download-form" action="https://drive.usercontent.google.com/download" method="get"><input type="hidden" name="id" value="abc"><input type="hidden" name="export" value="download"><input type="hidden" name="confirm" value="t"><input type="hidden" name="uuid" value="u-1"></form>"#;
        assert_eq!(
            scrape_download_link(&base, html).as_deref(),
            Some("https://drive.usercontent.google.com/download?id=abc&export=download&confirm=t&uuid=u-1")
        );
    }
}
