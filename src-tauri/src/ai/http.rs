//! 请求发送：地址识别、认证、代理、错误说明和 SSE 解码。

use super::config::Format;
use super::types::Refusal;
use crate::download::{NetSettings, APP_UA};
use crate::error::{AppError, AppResult};
use crate::forge::is_private_host;
use once_cell::sync::Lazy;
use regex::Regex;
use reqwest::{Response, Url};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// 整理用户填的地址：补协议、去掉末尾斜杠和误贴进来的接口路径。
pub fn clean_base(text: &str, format: Format) -> AppResult<String> {
    static TAIL: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)/(chat/completions|completions|responses|messages|models(/[^/]*:\w+)?)/*$").unwrap()
    });
    let text = text.trim();
    if text.is_empty() {
        return Err(AppError::new("请填写接口地址"));
    }
    let host_of = |t: &str| {
        let host = t.split(['/', '?']).next().unwrap_or("");
        match host.find(']') {
            Some(end) => host[..=end].to_string(),
            None => host.split(':').next().unwrap_or("").to_string(),
        }
    };
    let full = if text.contains("://") {
        text.to_string()
    } else {
        // 本机和局域网服务基本没有证书
        format!("{}://{text}", if is_private_host(&host_of(text)) { "http" } else { "https" })
    };
    let bad = || AppError::new("接口地址格式不正确，应为 https://… 或 http://… 开头的网址");
    let url = Url::parse(&full).map_err(|_| bad())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().unwrap_or("").is_empty() {
        return Err(bad());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(AppError::new("地址里不要带用户名和密码，密钥请填在 API Key 一栏"));
    }
    let base = full.split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
    let base = TAIL.replace(base, "");
    let base = base.trim_end_matches('/');
    // Gemini 地址后面接 /openai 的是它的 OpenAI 兼容入口
    if format == Format::Gemini && base.to_lowercase().ends_with("/openai") {
        return Err(AppError::new("这是 Gemini 的 OpenAI 兼容地址。请把格式改成「OpenAI 兼容」，或去掉末尾的 /openai"));
    }
    Ok(base.to_string())
}

/// 依次尝试的地址。已经写了版本号（/v1、/v1beta、/api/paas/v4）就照用，没写的先补上。
pub fn candidates(base: &str, format: Format) -> Vec<String> {
    static VERSION: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)/v\d+[a-z0-9]*(/|$)").unwrap());
    let path = base.split_once("://").map_or(base, |(_, rest)| rest);
    if VERSION.is_match(path) {
        return vec![base.to_string()];
    }
    match format {
        Format::Gemini => vec![format!("{base}/v1beta"), format!("{base}/v1"), base.to_string()],
        _ => vec![format!("{base}/v1"), base.to_string()],
    }
}

/// 从各种错误结构里取出说明文字；不是错误时返回 None。
pub fn error_text(value: &Value) -> Option<String> {
    let value = value.as_array().and_then(|l| l.first()).unwrap_or(value);
    let error = value.get("error").filter(|e| !e.is_null());
    let from = |v: &Value| match v {
        Value::String(text) => Some(text.clone()),
        Value::Object(map) => {
            let message = ["message", "msg", "detail"].iter().find_map(|k| map.get(*k)?.as_str());
            // 中转会把上游的真正原因放在 metadata.raw 里
            let upstream = v.pointer("/metadata/raw").and_then(Value::as_str).unwrap_or("");
            match (message, upstream) {
                (Some(m), "") => Some(m.to_string()),
                (Some(m), raw) => Some(format!("{m}: {raw}")),
                (None, "") => ["code", "type"].iter().find_map(|k| map.get(*k)?.as_str()).map(str::to_string),
                (None, raw) => Some(raw.to_string()),
            }
        }
        _ => None,
    };
    if let Some(error) = error {
        return Some(from(error).unwrap_or_else(|| error.to_string()));
    }
    if value.get("type").and_then(Value::as_str) == Some("error") || value.get("choices").is_none() && value.get("success") == Some(&Value::Bool(false)) {
        return from(value);
    }
    None
}

/// 流里返回的错误，连同它相当于哪个状态码：临时过载、限流的可以重试，不能都当成请求有错。
pub fn refusal(value: &Value) -> Option<Refusal> {
    let message = error_text(value)?;
    let value = value.as_array().and_then(|l| l.first()).unwrap_or(value);
    let error = value.get("error").filter(|e| e.is_object()).unwrap_or(value);
    let number = ["code", "status"].iter().find_map(|k| {
        let v = error.get(*k)?;
        v.as_u64().or_else(|| v.as_str()?.parse().ok()).filter(|n| (400..600).contains(n))
    });
    let named = ["type", "code", "status"].iter().filter_map(|k| error.get(*k)?.as_str()).find_map(|name| match name.to_lowercase().as_str() {
        "overloaded_error" | "overloaded" | "unavailable" => Some(529),
        "rate_limit_error" | "rate_limit_exceeded" | "resource_exhausted" => Some(429),
        "api_error" | "server_error" | "internal" | "internal_error" => Some(500),
        _ => None,
    });
    Some(Refusal { status: number.map(|n| n as u16).or(named).unwrap_or(400), message })
}

#[derive(Debug)]
pub struct Failure {
    /// 0 表示没连上
    pub status: u16,
    /// 对方返回的原文，用来判断怎么调整
    pub detail: String,
    /// 给用户看的说明
    pub shown: String,
    pub retry_after: Option<u64>,
}

impl Failure {
    pub fn new(status: u16, detail: String, retry_after: Option<u64>) -> Self {
        let hint = match status {
            0 => "",
            400 | 422 => "服务商拒绝了这次请求",
            401 | 403 => "API Key 不对，或没有使用这个模型的权限",
            402 => "账户余额不足",
            404 => "地址或模型不存在",
            408 | 504 => "服务商响应超时",
            413 => "内容太长，超过了服务商的限制",
            429 => "请求太频繁，或额度已用完",
            500.. => "服务商那边出错了",
            _ => "请求失败",
        };
        let detail_shown: String = detail.chars().take(400).collect();
        let shown = match (hint, detail_shown.is_empty()) {
            ("", _) => detail_shown,
            (_, true) => format!("{hint}（HTTP {status}）"),
            _ => format!("{hint}（HTTP {status}）: {detail_shown}"),
        };
        Self { status, detail, shown, retry_after }
    }

    /// 等一会儿再试可能就好了
    pub fn transient(&self) -> bool {
        matches!(self.status, 0 | 408 | 429 | 500 | 502 | 503 | 504 | 529)
            && !["insufficient_quota", "quota exceeded", "billing", "余额"].iter().any(|w| self.detail.to_lowercase().contains(w))
    }
}

impl From<Failure> for AppError {
    fn from(f: Failure) -> Self {
        AppError { status: Some(f.status).filter(|s| *s > 0), ..AppError::new(f.shown) }
    }
}

/// 一个可以发请求的服务。
#[derive(Clone)]
pub struct Endpoint {
    pub format: Format,
    pub base: String,
    pub key: String,
    client: reqwest::Client,
}

/// 哪个候选地址能用、Claude/Gemini 中转是否要用 Bearer，记住后不用每次重试
static KNOWN: Lazy<Mutex<HashMap<String, (usize, bool)>>> = Lazy::new(Default::default);
type Cached = Option<(NetSettings, bool, reqwest::Client)>;
static CLIENT: Lazy<Mutex<Cached>> = Lazy::new(Default::default);

fn client(settings: &NetSettings, private: bool) -> AppResult<reqwest::Client> {
    let mut cached = lock(&CLIENT);
    if let Some((s, p, client)) = cached.as_ref() {
        if s == settings && *p == private {
            return Ok(client.clone());
        }
    }
    let mut builder = reqwest::Client::builder()
        .user_agent(APP_UA)
        .connect_timeout(Duration::from_secs(15))
        // 思考时间长的模型可能好几分钟不出字
        .read_timeout(Duration::from_secs(300))
        .tcp_keepalive(Duration::from_secs(30))
        // 只在同一个主机内跳转，Key 不会被带到别的网站
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let same = attempt.previous().last().is_some_and(|p| p.host_str() == attempt.url().host_str() && p.scheme() == attempt.url().scheme());
            if same && attempt.previous().len() < 5 { attempt.follow() } else { attempt.stop() }
        }));
    if private || settings.proxy == "direct" {
        builder = builder.no_proxy();
    } else if !settings.proxy.is_empty() {
        builder = builder.proxy(reqwest::Proxy::all(&settings.proxy)?);
    }
    let client = builder.build()?;
    *cached = Some((settings.clone(), private, client.clone()));
    Ok(client)
}

impl Endpoint {
    pub fn new(settings: &NetSettings, format: Format, base: &str, key: String) -> AppResult<Self> {
        let base = clean_base(base, format)?;
        let host = Url::parse(&base).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
        if !key.is_empty() && reqwest::header::HeaderValue::from_str(&key).is_err() {
            return Err(AppError::new("API Key 里有不能使用的字符，请检查有没有多复制了内容"));
        }
        Ok(Self { format, client: client(settings, is_private_host(&host))?, base, key })
    }

    pub fn is_local(&self) -> bool {
        Url::parse(&self.base).ok().and_then(|u| u.host_str().map(is_private_host)).unwrap_or(false)
    }

    /// 报错和日志里不能出现 Key。
    pub fn mask(&self, text: &str) -> String {
        if self.key.len() < 6 { text.to_string() } else { text.replace(&self.key, "***") }
    }

    fn request(&self, url: &str, body: Option<&Value>, bearer: bool) -> reqwest::RequestBuilder {
        let mut request = match body {
            Some(body) => self.client.post(url).json(body),
            None => self.client.get(url).timeout(Duration::from_secs(30)),
        };
        if self.format == Format::Claude {
            request = request.header("anthropic-version", "2023-06-01");
        }
        if self.key.is_empty() {
            return request;
        }
        match self.format {
            Format::Claude if !bearer => request.header("x-api-key", &self.key),
            Format::Gemini if !bearer => request.header("x-goog-api-key", &self.key),
            _ => request.bearer_auth(&self.key),
        }
    }

    fn unreachable(&self, err: &reqwest::Error) -> Failure {
        let mut cause = err.to_string();
        let mut source = std::error::Error::source(err);
        while let Some(inner) = source {
            cause = inner.to_string();
            source = inner.source();
        }
        let host = Url::parse(&self.base).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
        let shown = if err.is_timeout() {
            format!("连接 {host} 超时。如果需要代理，请在「设置 › 网络与下载」里填写")
        } else if err.is_connect() {
            format!("连不上 {host}，请检查地址、网络或代理: {cause}")
        } else {
            format!("和 {host} 的连接中断: {cause}")
        };
        Failure { status: 0, detail: self.mask(&cause), shown: self.mask(&shown), retry_after: None }
    }

    /// 发送请求。`path` 以 / 开头；`body` 为空时是 GET。
    /// 地址对不上时换候选地址，Claude / Gemini 中转不认专用认证头时换成 Bearer。
    pub async fn open(&self, path: &str, body: Option<&Value>) -> Result<Response, Failure> {
        let list = candidates(&self.base, self.format);
        let known = format!("{:?} {}", self.format, self.base);
        let (first, mut bearer) = lock(&KNOWN).get(&known).copied().unwrap_or((0, false));
        let mut index = first.min(list.len() - 1);
        let mut tried = vec![index];
        let mut missing: Option<Failure> = None;
        let mut denied: Option<Failure> = None;
        loop {
            let url = format!("{}{path}", list[index]);
            let resp = self.request(&url, body, bearer).send().await.map_err(|e| self.unreachable(&e))?;
            let status = resp.status().as_u16();
            let head = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
            let html = head("content-type").contains("text/html");
            if resp.status().is_success() && !html {
                lock(&KNOWN).insert(known, (index, bearer));
                return Ok(resp);
            }
            let retry_after = head("retry-after").parse().ok();
            let location = head("location");
            let text = resp.text().await.unwrap_or_default();
            let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            let detail = error_text(&parsed)
                .or_else(|| ["message", "detail"].iter().find_map(|k| parsed.get(*k)?.as_str().map(str::to_string)))
                .unwrap_or_else(|| if html || parsed.is_null() && text.contains('<') { String::new() } else { text });
            let detail = self.mask(detail.trim());
            if matches!(status, 401 | 403) && !bearer && !self.key.is_empty() && matches!(self.format, Format::Claude | Format::Gemini) {
                denied = Some(Failure::new(status, detail, retry_after));
                bearer = true;
                continue;
            }
            // 换了认证方式仍然不行：第一次说的才是真正的原因
            if let (401 | 403, Some(first)) = (status, denied.take()) {
                return Err(first);
            }
            // 说的是模型不存在，就不是地址的问题
            let wrong_path = (matches!(status, 404 | 405) || status < 300 && html) && !detail.to_lowercase().contains("model");
            // 嫌参数不对，说明地址是对的，调整参数后不用再从头找
            if matches!(status, 400 | 422) {
                lock(&KNOWN).insert(known.clone(), (index, bearer));
            }
            let failure = if (300..400).contains(&status) {
                Failure::new(status, format!("对方要跳转到另一个网站，已停止，免得把 Key 发给它: {location}"), None)
            } else if status < 300 {
                Failure::new(404, "返回的是网页，不是接口".into(), None)
            } else {
                Failure::new(status, detail, retry_after)
            };
            if wrong_path {
                if let Some(next) = (0..list.len()).find(|i| !tried.contains(i)) {
                    missing.get_or_insert(failure);
                    tried.push(next);
                    index = next;
                    continue;
                }
                return Err(missing.unwrap_or(failure));
            }
            return Err(failure);
        }
    }

    /// 取 JSON（模型列表等）。
    pub async fn json(&self, path: &str) -> Result<Value, Failure> {
        let resp = self.open(path, None).await?;
        let text = resp.text().await.map_err(|e| self.unreachable(&e))?;
        let value: Value = serde_json::from_str(&text).map_err(|_| Failure::new(404, "返回的不是 JSON".into(), None))?;
        match error_text(&value) {
            Some(message) => Err(Failure::new(400, self.mask(&message), None)),
            None => Ok(value),
        }
    }

    /// 访问本地服务自己的接口（Ollama、LM Studio），不在版本路径下。
    pub async fn local(&self, path: &str, body: Option<&Value>) -> Option<Value> {
        let mut url = Url::parse(&self.base).ok()?;
        url.set_path(path);
        let resp = self.request(url.as_str(), body, true).timeout(Duration::from_secs(5)).send().await.ok()?;
        if resp.status().is_success() { resp.json().await.ok() } else { None }
    }

    /// 读流：逐条交出 JSON。对方不支持流式、直接返回整段 JSON 时也能处理。
    /// 返回值表示有没有正常收尾（见到 `[DONE]`，或本来就是一整段 JSON）。
    pub async fn read(&self, mut resp: Response, mut each: impl FnMut(&Value) -> Result<(), Refusal>) -> Result<bool, Failure> {
        let refused = |r: Refusal| Failure::new(r.status, self.mask(&r.message), None);
        let mut sse = Sse::default();
        let mut any = false;
        while let Some(chunk) = resp.chunk().await.map_err(|e| self.unreachable(&e))? {
            for data in sse.feed(&chunk) {
                if data == "[DONE]" {
                    return Ok(true);
                }
                if let Ok(value) = serde_json::from_str::<Value>(&data) {
                    any = true;
                    each(&value).map_err(refused)?;
                }
            }
        }
        let whole = !sse.plain.trim().is_empty();
        for data in sse.finish() {
            if data == "[DONE]" {
                return Ok(true);
            }
            if let Ok(value) = serde_json::from_str::<Value>(&data) {
                any = true;
                each(&value).map_err(refused)?;
            }
        }
        if any { Ok(whole) } else { Err(Failure::new(502, "没有返回能识别的内容".into(), None)) }
    }
}

/// SSE 解码。按字节分行，汉字被拆在两块数据里也不会坏。
#[derive(Default)]
pub struct Sse {
    buf: Vec<u8>,
    data: Vec<String>,
    /// 不是 SSE 的内容（整段 JSON）
    plain: String,
}

impl Sse {
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some(end) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=end).collect();
            self.line(String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']), &mut out);
        }
        out
    }

    fn line(&mut self, line: &str, out: &mut Vec<String>) {
        if let Some(data) = line.strip_prefix("data:") {
            let data = data.strip_prefix(' ').unwrap_or(data);
            // 有的中转省略了事件之间的空行：前一条已经是完整 JSON 就先交出去
            if !self.data.is_empty() && serde_json::from_str::<serde::de::IgnoredAny>(&self.data.join("\n")).is_ok() {
                out.push(std::mem::take(&mut self.data).join("\n"));
            }
            self.data.push(data.to_string());
        } else if line.is_empty() {
            if !self.data.is_empty() {
                out.push(std::mem::take(&mut self.data).join("\n"));
            }
        } else if !line.starts_with(':') && !["event:", "id:", "retry:"].iter().any(|p| line.starts_with(p)) {
            self.plain.push_str(line);
            self.plain.push('\n');
        }
    }

    pub fn finish(mut self) -> Vec<String> {
        let mut out = Vec::new();
        let rest = std::mem::take(&mut self.buf);
        if !rest.is_empty() {
            self.line(String::from_utf8_lossy(&rest).trim_end_matches('\r'), &mut out);
        }
        self.line("", &mut out);
        let plain = self.plain.trim();
        if !plain.is_empty() {
            // Gemini 不带 alt=sse 时返回的是数组
            match serde_json::from_str::<Value>(plain) {
                Ok(Value::Array(list)) => out.extend(list.iter().map(Value::to_string)),
                _ => out.push(plain.to_string()),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn addresses_are_cleaned_up() {
        let ok = |t: &str| clean_base(t, Format::Openai).unwrap();
        assert_eq!(ok(" https://a.com/v1/chat/completions/ "), "https://a.com/v1");
        assert_eq!(ok("https://a.com/v1/models?x=1"), "https://a.com/v1");
        assert_eq!(ok("a.com/v1/responses"), "https://a.com/v1");
        assert_eq!(ok("localhost:11434"), "http://localhost:11434");
        assert_eq!(ok("192.168.1.5:8080/v1/"), "http://192.168.1.5:8080/v1");
        assert_eq!(ok("192.168.1.5/v1"), "http://192.168.1.5/v1");
        assert_eq!(ok("localhost/v1"), "http://localhost/v1");
        assert_eq!(ok("[::1]:8080/v1"), "http://[::1]:8080/v1");
        assert_eq!(ok("nas.local:8080"), "http://nas.local:8080");
        assert_eq!(clean_base("https://g.com/v1beta/models/x:generateContent", Format::Gemini).unwrap(), "https://g.com/v1beta");
        assert!(clean_base("", Format::Openai).is_err());
        assert!(clean_base("ftp://a.com", Format::Openai).is_err());
        assert!(clean_base("https://u:p@a.com", Format::Openai).is_err());
        assert!(clean_base("https://g.com/v1beta/openai/", Format::Gemini).is_err());
    }

    #[test]
    fn version_is_only_added_when_missing() {
        assert_eq!(candidates("https://a.com", Format::Openai), ["https://a.com/v1", "https://a.com"]);
        assert_eq!(candidates("https://a.com/api/paas/v4", Format::Openai), ["https://a.com/api/paas/v4"]);
        assert_eq!(candidates("https://g.com/v1beta/openai", Format::Openai), ["https://g.com/v1beta/openai"]);
        assert_eq!(candidates("https://a.com", Format::Gemini)[0], "https://a.com/v1beta");
        assert_eq!(candidates("https://v1.example.com", Format::Claude).len(), 2, "域名里的 v1 不算");
    }

    #[test]
    fn errors_are_found_in_every_shape() {
        assert_eq!(error_text(&json!({ "error": { "message": "坏了" } })).as_deref(), Some("坏了"));
        assert_eq!(error_text(&json!({ "error": "坏了" })).as_deref(), Some("坏了"));
        assert_eq!(error_text(&json!([{ "error": { "code": 400, "message": "x" } }])).as_deref(), Some("x"));
        assert_eq!(error_text(&json!({ "type": "error", "message": "y" })).as_deref(), Some("y"));
        assert_eq!(error_text(&json!({ "error": { "message": "上游", "metadata": { "raw": "原因" } } })).as_deref(), Some("上游: 原因"));
        assert_eq!(error_text(&json!({ "error": null, "choices": [] })), None);
        let status = |v: Value| refusal(&v).unwrap().status;
        assert_eq!(status(json!({ "type": "error", "error": { "type": "overloaded_error", "message": "Overloaded" } })), 529);
        assert_eq!(status(json!({ "error": { "code": 502, "message": "upstream" } })), 502);
        assert_eq!(status(json!({ "error": { "code": "server_error", "message": "x" } })), 500);
        assert_eq!(status(json!({ "error": { "message": "bad" } })), 400);
        assert!(Failure::new(429, "slow down".into(), None).transient());
        assert!(!Failure::new(429, "You exceeded your current quota: insufficient_quota".into(), None).transient());
        assert!(!Failure::new(401, String::new(), None).transient());
    }

    #[test]
    fn sse_survives_any_chunking() {
        let whole = ": 心跳\r\nevent: x\r\ndata: {\"a\":\"汉字\"}\r\n\r\ndata: {\"b\":1}\ndata: {\"c\":2}\n\ndata: [DONE]\n\n".as_bytes();
        for size in [1, 2, 3, 7, whole.len()] {
            let mut sse = Sse::default();
            let mut out: Vec<String> = whole.chunks(size).flat_map(|c| sse.feed(c)).collect();
            out.extend(sse.finish());
            assert_eq!(out, ["{\"a\":\"汉字\"}", "{\"b\":1}", "{\"c\":2}", "[DONE]"], "每块 {size} 字节");
        }
        let mut sse = Sse::default();
        assert!(sse.feed(b"{\n \"x\": 1\n}").is_empty());
        assert_eq!(serde_json::from_str::<Value>(&sse.finish()[0]).unwrap(), json!({ "x": 1 }));
        let mut last = Sse::default();
        last.feed(b"data: {}");
        assert_eq!(last.finish(), ["{}"], "结尾没有空行也不丢");
    }
}
