//! Claude 格式：`/v1/messages`。

use super::types::*;
use serde_json::{json, Value};

fn part(p: &Part) -> Value {
    match p {
        Part::Text { text, .. } => json!({ "type": "text", "text": text }),
        Part::Media { kind, mime, data, .. } => json!({
            "type": if kind == "image" { "image" } else { "document" },
            "source": { "type": "base64", "media_type": mime, "data": data },
        }),
    }
}

/// 换过模型的对话里，工具调用的编号是别家起的：可能带着 Claude 不认的字符，也可能每次都从 0 开始。
/// 一律换成按位置算出来的，整段对话里不会重复。返回（原编号，新编号）。
fn new_ids(calls: &[Call], place: usize) -> Vec<(String, String)> {
    let id = |k: usize, old: &str| format!("toolu_{}", &crate::util::sha256_hex(format!("{place}:{k}:{old}").as_bytes())[..24]);
    calls.iter().enumerate().map(|(k, c)| (c.id.clone(), id(k, &c.id))).collect()
}

/// 一次请求最多让模型搜索几次
const MAX_SEARCHES: u32 = 6;

/// 按预算思考的旧模型：把思考强度换算成 token。
pub fn budget_of(effort: &str) -> u64 {
    match effort {
        "minimal" | "low" => 4_000,
        "medium" => 10_000,
        "high" => 20_000,
        "xhigh" => 32_000,
        _ => 48_000,
    }
}

pub fn build(req: &Req) -> Value {
    let mut messages: Vec<Value> = Vec::new();
    // 同一方连续的内容要合成一条消息
    let mut push = |role: &str, blocks: Vec<Value>| {
        if blocks.is_empty() {
            return;
        }
        match messages.last_mut().filter(|m| m["role"] == role).and_then(|m| m["content"].as_array_mut()) {
            Some(list) => list.extend(blocks),
            None => messages.push(json!({ "role": role, "content": blocks })),
        }
    };
    // 最近一条重建的消息里改过的编号，后面的结果要跟着改；原样回放的不能动
    let mut renamed: Vec<(String, String)> = Vec::new();
    for (index, msg) in req.messages.iter().enumerate() {
        match msg {
            Msg::User { parts } => {
                push("user", parts.iter().filter(|p| !matches!(p, Part::Text { text, .. } if text.trim().is_empty())).map(part).collect())
            }
            Msg::Assistant { raw: Some(raw), .. } if raw.tag == req.tag => {
                renamed.clear();
                push("assistant", raw.items.as_array().cloned().unwrap_or_default())
            }
            Msg::Assistant { text, calls, .. } => {
                let mut blocks = Vec::new();
                if !text.trim().is_empty() {
                    blocks.push(json!({ "type": "text", "text": text }));
                }
                renamed = new_ids(calls, index);
                blocks.extend(calls.iter().zip(&renamed).map(|(c, (_, id))| json!({ "type": "tool_use", "id": id, "name": c.name, "input": c.args })));
                push("assistant", blocks);
            }
            Msg::Tool { results } => push(
                "user",
                results
                    .iter()
                    .map(|r| json!({ "type": "tool_result", "tool_use_id": renamed.iter().position(|(old, _)| *old == r.id).map_or(r.id.clone(), |i| renamed.remove(i).1), "content": r.content, "is_error": r.error }))
                    .collect(),
            ),
        }
    }
    let cache = json!({ "type": "ephemeral" });
    // 每一步都要重发前面的全部内容，缓存能省下大部分费用。思考块上不能加缓存标记
    // 接着做没做完的搜索时，最后一条是模型自己的，要原样发回去
    if let Some(block) = messages.last_mut().filter(|m| m["role"] == "user").and_then(|m| m["content"].as_array_mut()).and_then(|l| l.last_mut()) {
        if block["type"] != "thinking" && block["type"] != "redacted_thinking" {
            block["cache_control"] = cache.clone();
        }
    }
    let model = req.model;
    let cap = if model.max_output_set { u64::MAX } else { 32_000 };
    let mut max_tokens = model.max_output.unwrap_or(16_000).min(cap);
    let mut body = json!({ "model": model.id, "messages": messages, "stream": true });
    if !req.system.is_empty() {
        body["system"] = json!([{ "type": "text", "text": req.system, "cache_control": cache }]);
    }
    if !req.tools.is_empty() {
        body["tools"] = req
            .tools
            .iter()
            .map(|t| json!({ "name": t.name, "description": t.description, "input_schema": t.schema() }))
            .collect();
    }
    if req.web {
        // 这个版本的搜索工具所有型号都认
        let search = json!({ "type": "web_search_20250305", "name": "web_search", "max_uses": MAX_SEARCHES });
        match body["tools"].as_array_mut() {
            Some(list) => list.push(search),
            None => body["tools"] = json!([search]),
        }
    }
    let supports = |kind: &str| model.thinking.iter().any(|t| t == kind);
    let listed = supports("adaptive") || supports("enabled") || supports("disabled");
    let budget = |max_tokens: &mut u64| {
        let wanted = model.budget.unwrap_or_else(|| budget_of(req.effort)).max(1024);
        *max_tokens = (*max_tokens).max(wanted + 8_000).min(model.max_output.unwrap_or(u64::MAX).max(2_048));
        json!({ "type": "enabled", "budget_tokens": wanted.min(*max_tokens - 1_000) })
    };
    match req.effort {
        // 没选强度但填了预算：按预算思考
        "" if model.budget.is_some() => body["thinking"] = budget(&mut max_tokens),
        "" => {}
        "none" => {
            if !listed || supports("disabled") {
                body["thinking"] = json!({ "type": "disabled" });
            }
        }
        _ if model.budget.is_some() || (listed && !supports("adaptive") && supports("enabled")) => {
            body["thinking"] = budget(&mut max_tokens);
        }
        effort => {
            body["output_config"] = json!({ "effort": if effort == "minimal" { "low" } else { effort } });
            if !listed || supports("adaptive") {
                body["thinking"] = json!({ "type": "adaptive", "display": "summarized" });
            }
        }
    }
    body["max_tokens"] = json!(max_tokens);
    body
}

#[derive(Default)]
pub struct ClaudeReader {
    text: String,
    thinking: String,
    blocks: Vec<Value>,
    /// 正在拼的工具参数
    partial: Vec<String>,
    usage: Usage,
    stop: String,
    ended: bool,
}

impl ClaudeReader {
    fn usage(&mut self, u: &Value) {
        let n = |name: &str| u.get(name).and_then(Value::as_u64);
        if let Some(input) = n("input_tokens") {
            self.usage.cached = n("cache_read_input_tokens").unwrap_or(0);
            self.usage.input = input + self.usage.cached + n("cache_creation_input_tokens").unwrap_or(0);
        }
        self.usage.output = n("output_tokens").unwrap_or(self.usage.output);
    }

    fn append(&mut self, index: usize, field: &str, piece: &str) {
        if let Some(block) = self.blocks.get_mut(index) {
            block[field] = json!(format!("{}{piece}", block[field].as_str().unwrap_or("")));
        }
    }
}

impl Reader for ClaudeReader {
    fn ended(&self) -> bool {
        self.ended || !self.stop.is_empty()
    }

    fn feed(&mut self, data: &Value, emit: Emit) -> Result<(), Refusal> {
        let index = data.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        match data.get("type").and_then(Value::as_str).unwrap_or("") {
            "message_start" => self.usage(&data["message"]["usage"]),
            "content_block_start" => {
                while self.blocks.len() <= index {
                    self.blocks.push(Value::Null);
                    self.partial.push(String::new());
                }
                let block = data["content_block"].clone();
                if block["type"] == "tool_use" {
                    emit(Event::Tool { name: block["name"].as_str().unwrap_or("").into() });
                }
                let text = block["text"].as_str().unwrap_or("").to_string();
                self.blocks[index] = block;
                if !text.is_empty() {
                    self.text.push_str(&text);
                    emit(Event::Text { d: text });
                }
            }
            "content_block_delta" => {
                let delta = &data["delta"];
                let get = |name: &str| delta.get(name).and_then(Value::as_str).unwrap_or("");
                match get("type") {
                    "text_delta" => {
                        self.append(index, "text", get("text"));
                        self.text.push_str(get("text"));
                        emit(Event::Text { d: get("text").into() });
                    }
                    "thinking_delta" => {
                        self.append(index, "thinking", get("thinking"));
                        self.thinking.push_str(get("thinking"));
                        emit(Event::Think { d: get("thinking").into() });
                    }
                    "signature_delta" => self.append(index, "signature", get("signature")),
                    // 引用也是原文的一部分，接着做的时候要原样带回去
                    "citations_delta" => {
                        if let Some(block) = self.blocks.get_mut(index) {
                            match block["citations"].as_array_mut() {
                                Some(list) => list.push(delta["citation"].clone()),
                                None => block["citations"] = json!([delta["citation"]]),
                            }
                        }
                    }
                    "input_json_delta" => {
                        if let Some(partial) = self.partial.get_mut(index) {
                            partial.push_str(get("partial_json"));
                        }
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                self.usage(&data["usage"]);
                self.stop = data["delta"]["stop_reason"].as_str().unwrap_or("").into();
            }
            "message" => {
                // 对方忽略 stream，直接返回完整消息
                self.usage(&data["usage"]);
                self.stop = data["stop_reason"].as_str().unwrap_or("").into();
                for block in data["content"].as_array().into_iter().flatten() {
                    if let Some(text) = block["text"].as_str() {
                        self.text.push_str(text);
                        emit(Event::Text { d: text.into() });
                    }
                    self.blocks.push(block.clone());
                    self.partial.push(String::new());
                }
            }
            "message_stop" => self.ended = true,
            "ping" | "content_block_stop" => {}
            _ => {
                if let Some(refusal) = super::http::refusal(data) {
                    return Err(refusal);
                }
            }
        }
        Ok(())
    }

    fn finish(mut self: Box<Self>, tag: &str, _emit: Emit) -> Turn {
        let mut calls = Vec::new();
        let (mut sources, mut searches) = (Vec::new(), 0);
        for (block, partial) in self.blocks.iter_mut().zip(&self.partial) {
            match block["type"].as_str().unwrap_or("") {
                "server_tool_use" if !partial.is_empty() => block["input"] = parse_args(partial),
                // 搜索失败时这里是一个写着原因的对象，不是列表，不算搜过
                "web_search_tool_result" => {
                    if let Some(list) = block["content"].as_array() {
                        searches += 1;
                        for page in list {
                            add_source(&mut sources, page["url"].as_str().unwrap_or(""), page["title"].as_str().unwrap_or(""));
                        }
                    }
                }
                _ => {}
            }
            if block["type"] == "tool_use" {
                if !partial.is_empty() {
                    block["input"] = parse_args(partial);
                }
                calls.push(Call {
                    id: block["id"].as_str().unwrap_or("").into(),
                    name: block["name"].as_str().unwrap_or("").into(),
                    args: block["input"].clone(),
                });
            }
        }
        // 空的文字块带回去会被拒绝
        self.blocks.retain(|b| !b.is_null() && !(b["type"] == "text" && b["text"].as_str().unwrap_or("").trim().is_empty()));
        let stop = match self.stop.as_str() {
            _ if !calls.is_empty() => "tools",
            "max_tokens" | "model_context_window_exceeded" => "length",
            "refusal" => "refusal",
            "pause_turn" => "pause",
            _ => "end",
        };
        Turn {
            text: self.text,
            thinking: self.thinking,
            calls,
            images: Vec::new(),
            raw: Some(Raw { tag: tag.into(), items: json!(self.blocks) }),
            usage: Some(self.usage).filter(|u| u.input + u.output > 0),
            stop: stop.into(),
            cut: false,
            sources,
            searches,
        }
    }
}
