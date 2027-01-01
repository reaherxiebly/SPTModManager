//! AI 接入：默认关闭，由用户在设置里填服务名称、地址和 Key，支持四种接口格式。
//! 这里只负责和模型通信；AI 能做哪些操作、要不要先问用户，由界面（public/ai.js）决定，
//! 操作本身走的还是和手动点按钮一样的命令。

mod catalog;
mod chat;
pub mod chats;
mod claude;
pub mod config;
mod fix;
mod gemini;
mod http;
pub mod logs;
mod responses;
pub(crate) mod secret;
mod trim;
mod types;

use crate::applog::redact_sensitive;
use crate::download::NetSettings;
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use config::{Format, Model, Provider};
use fix::Fix;
use http::{Endpoint, Failure};
use once_cell::sync::Lazy;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use types::{Emit, Event, Msg, Part, Reader, Req, Tool, Turn};
pub use types::WebSource;

const MAX_FIXES: usize = 8;
const MAX_RETRIES: u32 = 2;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// 每个模型已经摸清的参数调整，本次运行内有效；改了模型设置就重新来过。
static FIXES: Lazy<Mutex<HashMap<String, Vec<Fix>>>> = Lazy::new(Default::default);
static RUNS: Lazy<Mutex<HashMap<String, Arc<Notify>>>> = Lazy::new(Default::default);

fn reader(format: Format) -> Box<dyn Reader> {
    match format {
        Format::Openai => Box::<chat::ChatReader>::default(),
        Format::Responses => Box::<responses::ResponsesReader>::default(),
        Format::Claude => Box::<claude::ClaudeReader>::default(),
        Format::Gemini => Box::<gemini::GeminiReader>::default(),
    }
}

fn path_of(format: Format, model: &str) -> String {
    match format {
        Format::Openai => "/chat/completions".into(),
        Format::Responses => "/responses".into(),
        Format::Claude => "/messages".into(),
        Format::Gemini => {
            let full = if model.contains('/') { model.to_string() } else { format!("models/{model}") };
            format!("/{full}:streamGenerateContent?alt=sse")
        }
    }
}

/// 把用户填的附加参数并进请求：对象逐层合并，值为 null 表示去掉这个参数。
fn merge(body: &mut Value, extra: &Value) {
    let (Some(target), Some(source)) = (body.as_object_mut(), extra.as_object()) else {
        *body = extra.clone();
        return;
    };
    for (key, value) in source {
        if value.is_null() {
            target.remove(key);
        } else {
            merge(target.entry(key.clone()).or_insert(Value::Null), value);
        }
    }
}

fn build(format: Format, req: &Req, fixes: &[Fix]) -> Value {
    let mut body = match format {
        Format::Openai => chat::build(req),
        Format::Responses => responses::build(req),
        Format::Claude => claude::build(req),
        Format::Gemini => gemini::build(req),
    };
    if let Some(extra) = &req.model.extra {
        merge(&mut body, &Value::Object(extra.clone()));
    }
    fixes.iter().for_each(|f| fix::apply(&mut body, f));
    body
}

/// 发一次请求并读完整个流，遇到可以自己解决的问题（参数不支持、临时出错）就调整后重试。
async fn run_turn(endpoint: &Endpoint, req: &Req<'_>, emit: Emit<'_>) -> Result<Turn, Failure> {
    let format = endpoint.format;
    let path = path_of(format, &req.model.id);
    let mut fixes = lock(&FIXES).get(req.memo).cloned().unwrap_or_default();
    let mut retries = 0;
    loop {
        let body = build(format, req, &fixes);
        let mut reader = reader(format);
        let mut started = false;
        let result = match endpoint.open(&path, Some(&body)).await {
            Ok(resp) => {
                endpoint
                    .read(resp, |value| {
                        reader.feed(value, &mut |event| {
                            started = true;
                            emit(event);
                        })
                    })
                    .await
            }
            Err(failure) => Err(failure),
        };
        let failure = match result {
            Ok(whole) => {
                // 为这段对话去掉过旧内容时，同一次里的其他调整也可能是它引起的，都不记到模型上
                if !fixes.iter().any(Fix::once) {
                    lock(&FIXES).insert(req.memo.to_string(), fixes);
                }
                let cut = !whole && !reader.ended();
                let turn = reader.finish(req.tag, emit);
                return Ok(Turn { cut: cut && turn.calls.is_empty(), ..turn });
            }
            // 已经输出了一部分，重来会重复，直接报给用户
            Err(failure) if started => return Err(failure),
            Err(failure) => failure,
        };
        // 账户没有开通搜索时，有的服务会回 403
        let fixable = !matches!(failure.status, 401 | 402 | 403 | 429) || (failure.status == 403 && req.web);
        if (400..500).contains(&failure.status) && fixable && fixes.len() < MAX_FIXES {
            if let Some((fix, note)) = fix::next_fix(format, &body, &failure.detail, req.model.extra.as_ref()) {
                if !fixes.contains(&fix) {
                    crate::applog::info("ai", format!("{} 不接受现在的参数，调整后重试: {fix:?}", req.model.id));
                    if !note.is_empty() {
                        emit(Event::Note { d: note.into() });
                    }
                    fixes.push(fix);
                    continue;
                }
            }
        }
        if failure.transient() && retries < MAX_RETRIES {
            let wait = failure.retry_after.unwrap_or(2 << (retries * 2)).min(30);
            retries += 1;
            emit(Event::Note { d: format!("{}，{wait} 秒后重试", failure.shown.trim_end_matches('。')) });
            tokio::time::sleep(Duration::from_secs(wait)).await;
            continue;
        }
        return Err(failure);
    }
}

/// 去掉模型接收不了的附件，并统一脱敏：日志、路径里的 Windows 用户名和代理密码不发出去。
fn prepare(messages: &mut [Msg], model: &Model) {
    for msg in messages {
        match msg {
            Msg::User { parts } => {
                for part in parts.iter_mut() {
                    match part {
                        Part::Text { text, .. } => *text = redact_sensitive(text),
                        Part::Media { kind, name, data, .. } if data.is_empty() || !model.accepts(kind) => {
                            let why = if data.is_empty() { "内容没有保留" } else { "当前模型不能接收" };
                            *part = Part::Text { text: format!("（附件 {name}：{why}）"), hidden: false };
                        }
                        _ => {}
                    }
                }
            }
            Msg::Tool { results } => results.iter_mut().for_each(|r| r.content = redact_sensitive(&r.content)),
            Msg::Assistant { .. } => {}
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatBody {
    run_id: String,
    provider: String,
    model: String,
    #[serde(default)]
    system: String,
    messages: Vec<Msg>,
    #[serde(default)]
    tools: Vec<Tool>,
    /// 这次用的思考强度，不传则用模型设置里的
    #[serde(default)]
    effort: Option<String>,
    /// 让模型自己上网搜索，见 `Req::web`
    #[serde(default)]
    web: bool,
}

/// 一次请求的停止信号。点「停止」可能比请求登记得早（附件大时解析要一会儿），所以谁先来都行。
struct Run {
    id: String,
    stop: Arc<Notify>,
}

impl Run {
    fn new(id: &str) -> Self {
        Self { id: id.into(), stop: lock(&RUNS).entry(id.to_string()).or_default().clone() }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        lock(&RUNS).remove(&self.id);
    }
}

fn endpoint_of(net: &NetSettings, provider: &Provider) -> AppResult<Endpoint> {
    Endpoint::new(net, provider.format, &provider.base_url, secret::open(&provider.key_enc)?)
}

/// 对话的一步：发出消息，流式返回，直到模型说完或要求调用工具。
pub async fn chat(paths: &Paths, net: &NetSettings, body: ChatBody, emit: Emit<'_>) -> AppResult<Turn> {
    let run = Run::new(&body.run_id);
    let config = config::load(paths).await?;
    if !config.enabled {
        return Err(AppError::new("AI 功能没有启用，可以在「设置 › AI」里打开"));
    }
    let provider = config.provider(&body.provider)?;
    let model = provider
        .models
        .iter()
        .find(|m| m.id == body.model)
        .ok_or_else(|| AppError::new(format!("「{}」里没有模型 {}，请重新选择", provider.name, body.model)))?;
    let endpoint = endpoint_of(net, provider)?;
    let effort = body.effort.as_deref().unwrap_or(&model.effort);
    let tag = format!("{:?}:{}:{}", provider.format, provider.id, model.id).to_lowercase();
    // 设置变了，之前摸清的参数调整可能不再合适，所以键里带上设置的指纹
    let settings = format!("{}|{}", provider.base_url, serde_json::to_string(model)?);
    // 上网搜索的单独记：中转不支持搜索时会去掉工具，不能影响平常的对话
    let web = body.web && provider.format != Format::Openai;
    let memo = format!("{tag}|{effort}|{}{}", if web { "web|" } else { "" }, crate::util::sha256_hex(settings.as_bytes()));

    let mut messages = body.messages;
    prepare(&mut messages, model);
    let system = redact_sensitive(&body.system);
    let tools: &[Tool] = if model.tools == Some(false) { &[] } else { &body.tools };
    if let Some(context) = model.context {
        let fixed = trim::estimate(&system) + trim::estimate(&serde_json::to_string(tools)?);
        let reserve = model.max_output.unwrap_or(8_000).min(context / 4);
        let note = trim::last_note(&messages);
        let dropped = trim::fit(&mut messages, context.saturating_sub(fixed + reserve));
        trim::keep_note(&mut messages, note);
        if dropped > 0 {
            emit(Event::Note { d: "对话太长，较早的内容没有发给模型".into() });
        }
    }

    let started = Instant::now();
    let mut partial = Turn { stop: "cancel".into(), ..Default::default() };
    let req = Req { model, effort, system: &system, messages: &messages, tools, web, tag: &tag, memo: &memo };
    let result = {
        let mut relay = |event: Event| {
            match &event {
                Event::Text { d } => partial.text.push_str(d),
                Event::Think { d } => partial.thinking.push_str(d),
                _ => {}
            }
            emit(event);
        };
        tokio::select! {
            result = run_turn(&endpoint, &req, &mut relay) => Some(result),
            _ = run.stop.notified() => None,
        }
    };
    let turn = match result {
        None => partial,
        Some(Ok(turn)) => turn,
        Some(Err(failure)) => {
            crate::applog::warn("ai", format!("{} / {} 请求失败: {}", provider.name, model.id, failure.shown));
            return Err(failure.into());
        }
    };
    let usage = turn.usage.clone().unwrap_or_default();
    crate::applog::info(
        "ai",
        format!(
            "{} / {} 用时 {:.1} 秒，输入 {} 输出 {} token，{} 个工具调用，结束: {}",
            provider.name, model.id, started.elapsed().as_secs_f32(), usage.input, usage.output, turn.calls.len(), turn.stop
        ),
    );
    Ok(turn)
}

/// 后端自己要问模型的一次提问，不进对话记录。
pub struct Ask<'a> {
    pub run_id: &'a str,
    pub provider: &'a str,
    pub model: &'a str,
    pub system: &'a str,
    pub text: String,
    /// 让模型上网搜索，见 `searches`
    pub web: bool,
}

#[derive(Debug, Default)]
pub struct Answer {
    pub text: String,
    pub sources: Vec<WebSource>,
    /// 真的搜索了几次。0 表示没有搜，不能当成「搜过了，没有」
    pub searches: u32,
    pub cancelled: bool,
}

/// 搜索太久时服务商会先停下，最多接着做几次
const MAX_PAUSES: usize = 4;

/// 问一次，等模型说完。
pub async fn ask(paths: &Paths, net: &NetSettings, ask: Ask<'_>) -> AppResult<Answer> {
    let mut out = Answer::default();
    let mut messages = vec![Msg::User { parts: vec![Part::Text { text: ask.text, hidden: false }] }];
    for step in 0..=MAX_PAUSES {
        let body = ChatBody {
            run_id: ask.run_id.into(),
            provider: ask.provider.into(),
            model: ask.model.into(),
            system: ask.system.into(),
            messages: messages.clone(),
            tools: Vec::new(),
            effort: None,
            web: ask.web,
        };
        let turn = chat(paths, net, body, &mut |_| {}).await?;
        out.text.push_str(&turn.text);
        out.searches += turn.searches;
        for page in &turn.sources {
            types::add_source(&mut out.sources, &page.url, &page.title);
        }
        match turn.stop.as_str() {
            "cancel" => out.cancelled = true,
            "pause" if step < MAX_PAUSES => {
                messages.push(Msg::Assistant { text: turn.text, calls: Vec::new(), raw: turn.raw });
                continue;
            }
            "pause" => return Err(AppError::new("搜索花的时间太长，已经停下")),
            "refusal" => return Err(AppError::new("模型拒绝了这次查找")),
            "length" => return Err(AppError::new("回答超过了模型的最大输出")),
            _ if turn.cut => return Err(AppError::new("连接提前结束，结果不完整")),
            _ => {}
        }
        break;
    }
    Ok(out)
}

/// 这个服务的接口格式有没有自带的上网搜索；服务不存在或 AI 没有启用时返回 `None`。
pub async fn can_search(paths: &Paths, provider: &str) -> Option<bool> {
    let config = config::load(paths).await.ok().filter(|c| c.enabled)?;
    config.provider(provider).ok().map(|p| p.format != Format::Openai)
}

pub fn cancel(run_id: &str) {
    let mut runs = lock(&RUNS);
    // 请求已经结束才到的停止会留下空条目，攒多了清一次
    if runs.len() > 50 {
        runs.retain(|_, stop| Arc::strong_count(stop) > 1);
    }
    runs.entry(run_id.to_string()).or_default().notify_one();
}

/// 弹窗里还没保存的设置也要能读模型、能测试：Key 没重新填时用已保存的。
async fn draft_endpoint(paths: &Paths, net: &NetSettings, body: &Value) -> AppResult<Endpoint> {
    let text = |name: &str| body.get(name).and_then(Value::as_str).unwrap_or("").trim();
    let format: Format = serde_json::from_value(body.get("format").cloned().unwrap_or(Value::Null))
        .map_err(|_| AppError::new("请选择接口格式"))?;
    let key = match body.get("key").and_then(Value::as_str) {
        Some(key) => key.trim().to_string(),
        None if text("id").is_empty() => String::new(),
        None => {
            let config = config::load(paths).await?;
            let saved = config.provider(text("id"))?;
            saved.check_host(&http::clean_base(text("baseUrl"), format)?)?;
            secret::open(&saved.key_enc)?
        }
    };
    Endpoint::new(net, format, text("baseUrl"), key)
}

/// 读取模型列表，连同上下文、输出长度、模态和思考等信息。
pub async fn models(paths: &Paths, net: &NetSettings, body: &Value) -> AppResult<Value> {
    let endpoint = draft_endpoint(paths, net, body).await?;
    let mut list: Vec<Model> = Vec::new();
    let mut cursor = String::new();
    for _ in 0..20 {
        let path = match endpoint.format {
            Format::Claude => format!("/models?limit=1000{}", if cursor.is_empty() { String::new() } else { format!("&after_id={cursor}") }),
            Format::Gemini => format!("/models?pageSize=1000{}", if cursor.is_empty() { String::new() } else { format!("&pageToken={cursor}") }),
            _ => "/models".into(),
        };
        let page = endpoint.json(&path).await?;
        let before = list.len();
        for model in catalog::parse_list(&page) {
            if !list.iter().any(|m| m.id == model.id) {
                list.push(model);
            }
        }
        let next = match endpoint.format {
            Format::Claude if page["has_more"] == true => page["last_id"].as_str(),
            Format::Gemini => page["nextPageToken"].as_str(),
            _ => None,
        };
        match next.filter(|n| !n.is_empty() && list.len() > before) {
            Some(next) => cursor = crate::forge::urlencode(next),
            None => break,
        }
    }
    if endpoint.is_local() {
        enrich_local(&endpoint, &mut list).await;
    }
    crate::applog::info("ai", format!("读取到 {} 个模型 ({:?})", list.len(), endpoint.format));
    Ok(json!({ "models": list }))
}

/// 本地服务的 `/v1/models` 只有名字，详细信息要从它们自己的接口取。
async fn enrich_local(endpoint: &Endpoint, list: &mut [Model]) {
    if list.iter().all(|m| m.context.is_some() && !m.input.is_empty()) {
        return;
    }
    // LM Studio
    if let Some(value) = endpoint.local("/api/v0/models", None).await {
        for more in catalog::parse_list(&value) {
            if let Some(model) = list.iter_mut().find(|m| m.id == more.id) {
                catalog::fill(model, more);
            }
        }
        return;
    }
    // Ollama
    if endpoint.local("/api/version", None).await.is_none() {
        return;
    }
    for model in list.iter_mut().take(60) {
        if let Some(value) = endpoint.local("/api/show", Some(&json!({ "model": model.id }))).await {
            catalog::fill(model, catalog::parse_ollama_show(&value));
        }
    }
}

/// 测试连接：真的发一条短消息，顺便看工具调用能不能用。
pub async fn test(paths: &Paths, net: &NetSettings, body: &Value) -> AppResult<Value> {
    let endpoint = draft_endpoint(paths, net, body).await?;
    let model: Model = serde_json::from_value(body.get("model").cloned().unwrap_or(Value::Null))
        .map_err(|_| AppError::new("请先选择要测试的模型"))?;
    if model.id.is_empty() {
        return Err(AppError::new("请先选择要测试的模型"));
    }
    let messages: Vec<Msg> = serde_json::from_value(json!([
        { "role": "user", "parts": [{ "type": "text", "text": "Reply with the single word OK." }] }
    ]))?;
    let tool = Tool {
        name: "ping".into(),
        description: "Connection check. Do not call it.".into(),
        parameters: json!({ "type": "object", "properties": { "note": { "type": "string" } } }),
    };
    let tools = if model.tools == Some(false) { vec![] } else { vec![tool] };
    let tag = format!("test:{}", crate::util::uid());
    let req = Req { model: &model, effort: &model.effort, system: "", messages: &messages, tools: &tools, web: false, tag: &tag, memo: &tag };
    let mut notes: Vec<String> = Vec::new();
    let started = Instant::now();
    let result = run_turn(&endpoint, &req, &mut |event| {
        if let Event::Note { d } = event {
            notes.push(d);
        }
    })
    .await;
    let fixes = lock(&FIXES).remove(&tag).unwrap_or_default();
    let turn = result?;
    Ok(json!({
        "ok": true,
        "ms": started.elapsed().as_millis() as u64,
        "reply": turn.text.trim().chars().take(80).collect::<String>(),
        "tools": !tools.is_empty() && !fixes.contains(&Fix::NoTools),
        "notes": notes,
    }))
}

#[cfg(test)]
mod tests;
