//! OpenAI 兼容格式：`/chat/completions`。中转、国内厂商和本地模型大多用它，字段差异也最多。

use super::types::*;
use crate::util::uid;
use serde_json::{json, Map, Value};

fn part(p: &Part) -> Value {
    match p {
        Part::Text { text, .. } => json!({ "type": "text", "text": text }),
        Part::Media { kind, mime, name, data } => {
            let url = format!("data:{mime};base64,{data}");
            match kind.as_str() {
                "audio" => json!({ "type": "input_audio", "input_audio": { "data": data, "format": if mime.contains("wav") { "wav" } else { "mp3" } } }),
                "video" => json!({ "type": "video_url", "video_url": { "url": url } }),
                "pdf" => json!({ "type": "file", "file": { "filename": name, "file_data": url } }),
                _ => json!({ "type": "image_url", "image_url": { "url": url } }),
            }
        }
    }
}

/// 用户消息：只有文字时用字符串，很多兼容接口不认数组。
/// 连续两条合成一条（出错后没重试、又发了一句），有的聊天模板要求一人一句轮着来。
fn push_user(messages: &mut Vec<Value>, parts: &[Part]) {
    let text = |list: &[Value]| -> Option<String> {
        list.iter().map(|p| p.get("text").and_then(Value::as_str)).collect::<Option<Vec<_>>>().map(|l| l.join("\n"))
    };
    let mut content: Vec<Value> = parts.iter().map(part).collect();
    if messages.last().is_some_and(|m| m["role"] == "user") {
        let last = messages.pop().map(|m| m["content"].clone()).unwrap_or(Value::Null);
        let mut before = match last {
            Value::Array(list) => list,
            Value::String(text) => vec![json!({ "type": "text", "text": text })],
            _ => Vec::new(),
        };
        before.append(&mut content);
        content = before;
    }
    let content = text(&content).map(Value::String).unwrap_or(Value::Array(content));
    messages.push(json!({ "role": "user", "content": content }));
}

pub fn build(req: &Req) -> Value {
    let mut messages = Vec::new();
    if !req.system.is_empty() {
        messages.push(json!({ "role": "system", "content": req.system }));
    }
    for msg in req.messages {
        match msg {
            Msg::User { parts } => push_user(&mut messages, parts),
            Msg::Assistant { raw: Some(raw), .. } if raw.tag == req.tag => messages.push(raw.items.clone()),
            Msg::Assistant { text, calls, .. } => {
                let mut m = json!({ "role": "assistant", "content": text });
                if !calls.is_empty() {
                    m["tool_calls"] = calls
                        .iter()
                        .map(|c| json!({ "id": c.id, "type": "function", "function": { "name": c.name, "arguments": c.args.to_string() } }))
                        .collect();
                }
                messages.push(m);
            }
            Msg::Tool { results } => {
                for r in results {
                    messages.push(json!({ "role": "tool", "tool_call_id": r.id, "content": r.content }));
                }
            }
        }
    }
    let mut body = json!({
        "model": req.model.id,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    if !req.tools.is_empty() {
        body["tools"] = req
            .tools
            .iter()
            .map(|t| json!({ "type": "function", "function": { "name": t.name, "description": t.description, "parameters": t.schema() } }))
            .collect();
    }
    if !req.effort.is_empty() {
        body["reasoning_effort"] = json!(req.effort);
    }
    if let (true, Some(max)) = (req.model.max_output_set, req.model.max_output) {
        body["max_tokens"] = json!(max);
    }
    if req.model.output.iter().any(|o| o == "image") {
        body["modalities"] = json!(["image", "text"]);
    }
    body
}

#[derive(Default)]
pub struct ChatReader {
    content: String,
    text: String,
    thinking: String,
    /// 原样记下的思考字段名（reasoning_content / reasoning），工具调用后要带回去
    reasoning: Option<(String, String)>,
    details: Vec<Value>,
    calls: Vec<Map<String, Value>>,
    /// 流里的 index → calls 下标
    slots: Vec<(u64, usize)>,
    images: Vec<Image>,
    split: ThinkSplit,
    usage: Option<Usage>,
    stop: String,
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

impl ChatReader {
    fn emit(&mut self, (think, text): (String, String), emit: Emit) {
        if !think.is_empty() {
            self.thinking.push_str(&think);
            emit(Event::Think { d: think });
        }
        if !text.is_empty() {
            self.text.push_str(&text);
            emit(Event::Text { d: text });
        }
    }

    fn call(&mut self, delta: &Value, position: usize, emit: Emit) {
        let id = str_of(delta, "id");
        let function = delta.get("function").cloned().unwrap_or(Value::Null);
        let name = str_of(&function, "name");
        let index = delta.get("index").and_then(Value::as_u64).unwrap_or(position as u64);
        // 同一个 index 却换了 id 和名称的，是没有正确编号的另一个调用（部分本地服务都写 0）
        let slot = self.slots.iter().rev().find(|(i, _)| *i == index).map(|(_, s)| *s).filter(|s| {
            let old = self.calls[*s].get("id").and_then(Value::as_str).unwrap_or("");
            id.is_empty() || name.is_empty() || old.is_empty() || old == id
        });
        let slot = slot.unwrap_or_else(|| {
            let call = json!({ "id": "", "type": "function", "function": { "name": "", "arguments": "" } });
            self.calls.push(call.as_object().cloned().unwrap_or_default());
            self.slots.push((index, self.calls.len() - 1));
            self.calls.len() - 1
        });
        let call = &mut self.calls[slot];
        if !id.is_empty() {
            call.insert("id".into(), json!(id));
        }
        if let Some(target) = call.get_mut("function") {
            if !name.is_empty() && str_of(target, "name").is_empty() {
                target["name"] = json!(name);
                emit(Event::Tool { name: name.to_string() });
            }
            match function.get("arguments") {
                Some(Value::String(piece)) => {
                    let whole = format!("{}{piece}", str_of(target, "arguments"));
                    target["arguments"] = json!(whole);
                }
                Some(Value::Object(map)) => target["arguments"] = json!(Value::Object(map.clone()).to_string()),
                _ => {}
            }
        }
        // 不认识的字段一起留着（例如 Gemini 兼容接口的思考签名 extra_content）
        for (key, value) in delta.as_object().into_iter().flatten() {
            if !["index", "id", "type", "function"].contains(&key.as_str()) && !value.is_null() {
                call.insert(key.clone(), value.clone());
            }
        }
    }

    /// reasoning_details 分段到达，同一段的文字要接起来，签名等字段以最后一次为准。
    fn detail(&mut self, piece: &Value) {
        let key = |v: &Value| (v.get("index").cloned(), v.get("type").cloned());
        if let Some(last) = self.details.last_mut().filter(|last| key(last) == key(piece)) {
            for (name, value) in piece.as_object().into_iter().flatten() {
                match (name.as_str(), last.get(name).and_then(Value::as_str), value.as_str()) {
                    ("text" | "summary" | "data", Some(old), Some(new)) => last[name] = json!(format!("{old}{new}")),
                    _ if value.is_null() => {}
                    _ => last[name] = value.clone(),
                }
            }
        } else {
            self.details.push(piece.clone());
        }
    }
}

impl Reader for ChatReader {
    fn ended(&self) -> bool {
        !self.stop.is_empty()
    }

    fn feed(&mut self, data: &Value, emit: Emit) -> Result<(), Refusal> {
        if let Some(refusal) = super::http::refusal(data) {
            return Err(refusal);
        }
        if let Some(u) = data.get("usage").filter(|u| u.is_object()) {
            let n = |path: &str| u.pointer(path).and_then(Value::as_u64).unwrap_or(0);
            self.usage = Some(Usage {
                input: n("/prompt_tokens"),
                output: n("/completion_tokens"),
                cached: n("/prompt_tokens_details/cached_tokens").max(n("/prompt_cache_hit_tokens")),
                reasoning: n("/completion_tokens_details/reasoning_tokens"),
            });
        }
        let Some(choice) = data.pointer("/choices/0") else { return Ok(()) };
        // 有的服务忽略 stream 参数，直接返回完整的 message
        let delta = choice.get("delta").or_else(|| choice.get("message")).cloned().unwrap_or(Value::Null);
        for name in ["reasoning_content", "reasoning"] {
            let piece = str_of(&delta, name);
            if !piece.is_empty() {
                let slot = self.reasoning.get_or_insert_with(|| (name.to_string(), String::new()));
                if slot.0 == name {
                    slot.1.push_str(piece);
                    self.emit((piece.to_string(), String::new()), emit);
                }
            }
        }
        for piece in delta.get("reasoning_details").and_then(Value::as_array).into_iter().flatten() {
            self.detail(piece);
        }
        let content = match delta.get("content") {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Array(list)) => list.iter().map(|p| str_of(p, "text")).collect(),
            _ => str_of(&delta, "refusal").to_string(),
        };
        if !content.is_empty() {
            self.content.push_str(&content);
            let parts = self.split.feed(&content);
            self.emit(parts, emit);
        }
        for item in delta.get("images").and_then(Value::as_array).into_iter().flatten() {
            let url = item.pointer("/image_url/url").and_then(Value::as_str).unwrap_or("");
            self.images.extend(url.strip_prefix("data:").and_then(|u| u.split_once(";base64,")).and_then(|(mime, data)| image(mime, data)));
        }
        for (position, call) in delta.get("tool_calls").and_then(Value::as_array).into_iter().flatten().enumerate() {
            self.call(call, position, emit);
        }
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            self.stop = reason.to_string();
        }
        Ok(())
    }

    fn finish(mut self: Box<Self>, tag: &str, emit: Emit) -> Turn {
        let rest = self.split.finish();
        self.emit(rest, emit);
        self.calls.retain(|c| c.get("function").is_some_and(|f| !str_of(f, "name").is_empty()));
        for call in &mut self.calls {
            if call.get("id").and_then(Value::as_str).unwrap_or("").is_empty() {
                call.insert("id".into(), json!(format!("call_{}", uid())));
            }
            if let Some(function) = call.get_mut("function") {
                // 写坏的参数换成合法的 JSON 再带回去：有的服务会解析历史里的参数，解析不了就一直拒绝
                let text = str_of(function, "arguments");
                if !matches!(serde_json::from_str(text), Ok(Value::Object(_))) {
                    function["arguments"] = json!(parse_args(text).to_string());
                }
            }
        }
        let calls: Vec<Call> = self
            .calls
            .iter()
            .map(|c| {
                let function = c.get("function").cloned().unwrap_or(Value::Null);
                Call {
                    id: c.get("id").and_then(Value::as_str).unwrap_or("").into(),
                    name: str_of(&function, "name").into(),
                    args: parse_args(str_of(&function, "arguments")),
                }
            })
            .collect();
        // 思考内容只在后面还要接工具结果时带回去：不调用工具时多数接口不需要，有的还会拒绝
        let mut raw = json!({ "role": "assistant", "content": if calls.is_empty() { &self.text } else { &self.content } });
        if !calls.is_empty() {
            raw["tool_calls"] = json!(self.calls);
            if let Some((name, text)) = &self.reasoning {
                raw[name] = json!(text);
            }
        }
        if !self.details.is_empty() {
            raw["reasoning_details"] = json!(self.details);
        }
        let stop = match self.stop.as_str() {
            _ if !calls.is_empty() => "tools",
            "length" => "length",
            "content_filter" => "refusal",
            _ => "end",
        };
        Turn {
            text: self.text,
            thinking: self.thinking,
            calls,
            images: self.images,
            raw: Some(Raw { tag: tag.into(), items: raw }),
            usage: self.usage,
            stop: stop.into(),
            ..Default::default()
        }
    }
}
