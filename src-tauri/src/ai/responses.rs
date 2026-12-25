//! OpenAI Responses 格式：`/responses`。不在对方服务器上保存对话（store: false），
//! 推理内容以加密形式带回去，工具调用前后的思考才接得上。

use super::types::*;
use serde_json::{json, Value};

fn part(p: &Part) -> Value {
    match p {
        Part::Text { text, .. } => json!({ "type": "input_text", "text": text }),
        Part::Media { kind, mime, name, data } => {
            let url = format!("data:{mime};base64,{data}");
            match kind.as_str() {
                "audio" => json!({ "type": "input_audio", "input_audio": { "data": data, "format": if mime.contains("wav") { "wav" } else { "mp3" } } }),
                "image" => json!({ "type": "input_image", "image_url": url }),
                _ => json!({ "type": "input_file", "filename": name, "file_data": url }),
            }
        }
    }
}

/// 原样带回之前的输出。对方没有保存对话，所以去掉指向服务器记录的 id；
/// 没有加密内容的推理项带回去会报「找不到」，去掉。
fn replay(items: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for item in items.as_array().into_iter().flatten() {
        let mut item = item.clone();
        let reasoning = item["type"] == "reasoning";
        if reasoning && item["encrypted_content"].as_str().unwrap_or("").is_empty() {
            continue;
        }
        if let Some(map) = item.as_object_mut() {
            map.remove("status");
            if !reasoning {
                map.remove("id");
            }
        }
        out.push(item);
    }
    out
}

pub fn build(req: &Req) -> Value {
    let mut input = Vec::new();
    for msg in req.messages {
        match msg {
            Msg::User { parts } => {
                input.push(json!({ "type": "message", "role": "user", "content": parts.iter().map(part).collect::<Vec<_>>() }))
            }
            Msg::Assistant { raw: Some(raw), .. } if raw.tag == req.tag => input.extend(replay(&raw.items)),
            Msg::Assistant { text, calls, .. } => {
                if !text.is_empty() {
                    input.push(json!({ "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": text }] }));
                }
                for c in calls {
                    input.push(json!({ "type": "function_call", "call_id": c.id, "name": c.name, "arguments": c.args.to_string() }));
                }
            }
            Msg::Tool { results } => {
                for r in results {
                    input.push(json!({ "type": "function_call_output", "call_id": r.id, "output": r.content }));
                }
            }
        }
    }
    let mut body = json!({
        "model": req.model.id,
        "input": input,
        "stream": true,
        "store": false,
        "include": ["reasoning.encrypted_content"],
    });
    if !req.system.is_empty() {
        body["instructions"] = json!(req.system);
    }
    if !req.tools.is_empty() {
        body["tools"] = req
            .tools
            .iter()
            .map(|t| json!({ "type": "function", "name": t.name, "description": t.description, "parameters": t.schema(), "strict": false }))
            .collect();
    }
    if req.web {
        let search = json!({ "type": "web_search" });
        match body["tools"].as_array_mut() {
            Some(list) => list.push(search),
            None => body["tools"] = json!([search]),
        }
        body["include"] = json!(["reasoning.encrypted_content", "web_search_call.action.sources"]);
    }
    if !req.effort.is_empty() {
        body["reasoning"] = json!({ "effort": req.effort });
        if req.effort != "none" {
            body["reasoning"]["summary"] = json!("auto");
        }
    }
    if let (true, Some(max)) = (req.model.max_output_set, req.model.max_output) {
        body["max_output_tokens"] = json!(max);
    }
    body
}

#[derive(Default)]
pub struct ResponsesReader {
    text: String,
    thinking: String,
    items: Vec<Value>,
    images: Vec<Image>,
    usage: Option<Usage>,
    stop: String,
    ended: bool,
}

impl ResponsesReader {
    fn done(&mut self, response: &Value) {
        self.ended = true;
        if let Some(u) = response.get("usage").filter(|u| u.is_object()) {
            let n = |path: &str| u.pointer(path).and_then(Value::as_u64).unwrap_or(0);
            self.usage = Some(Usage {
                input: n("/input_tokens"),
                output: n("/output_tokens"),
                cached: n("/input_tokens_details/cached_tokens"),
                reasoning: n("/output_tokens_details/reasoning_tokens"),
            });
        }
        if let Some(reason) = response.pointer("/incomplete_details/reason").and_then(Value::as_str) {
            self.stop = if reason == "content_filter" { "refusal" } else { "length" }.into();
        }
        // 没有逐项事件（对方忽略了 stream，或中转只转发最后一条）时，用完整结果
        if self.items.is_empty() {
            self.items = response.get("output").and_then(Value::as_array).cloned().unwrap_or_default();
        }
    }
}

impl Reader for ResponsesReader {
    fn ended(&self) -> bool {
        self.ended
    }

    fn feed(&mut self, data: &Value, emit: Emit) -> Result<(), Refusal> {
        let unknown = || Refusal { status: 400, message: "服务商没有说明原因".into() };
        let kind = data.get("type").and_then(Value::as_str).unwrap_or("");
        let delta = || data.get("delta").and_then(Value::as_str).unwrap_or("").to_string();
        match kind {
            "response.output_text.delta" | "response.refusal.delta" => {
                let d = delta();
                self.text.push_str(&d);
                if kind == "response.refusal.delta" {
                    self.stop = "refusal".into();
                }
                emit(Event::Text { d });
            }
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                let d = delta();
                self.thinking.push_str(&d);
                emit(Event::Think { d });
            }
            "response.reasoning_summary_part.added" if !self.thinking.is_empty() => {
                self.thinking.push_str("\n\n");
                emit(Event::Think { d: "\n\n".into() });
            }
            "response.output_item.added" if data["item"]["type"] == "function_call" => {
                emit(Event::Tool { name: data["item"]["name"].as_str().unwrap_or("").into() });
            }
            "response.output_item.done" => self.items.push(data["item"].clone()),
            "response.completed" | "response.incomplete" => self.done(&data["response"]),
            "response.failed" => {
                return Err(super::http::refusal(&data["response"]).unwrap_or_else(unknown))
            }
            "error" => return Err(super::http::refusal(data).unwrap_or_else(unknown)),
            "" => {
                if let Some(refusal) = super::http::refusal(data) {
                    return Err(refusal);
                }
                if data.get("output").is_some() {
                    self.done(data);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn finish(mut self: Box<Self>, tag: &str, emit: Emit) -> Turn {
        let mut calls = Vec::new();
        let mut text = String::new();
        let (mut sources, mut searches) = (Vec::new(), 0);
        for item in &self.items {
            let get = |name: &str| item.get(name).and_then(Value::as_str).unwrap_or("");
            match get("type") {
                "function_call" => calls.push(Call {
                    id: if get("call_id").is_empty() { get("id") } else { get("call_id") }.into(),
                    name: get("name").into(),
                    args: parse_args(get("arguments")),
                }),
                "message" => {
                    for part in item.get("content").and_then(Value::as_array).into_iter().flatten() {
                        let piece = part.get("text").or_else(|| part.get("refusal")).and_then(Value::as_str);
                        text.push_str(piece.unwrap_or(""));
                        for note in part.get("annotations").and_then(Value::as_array).into_iter().flatten() {
                            add_source(&mut sources, note["url"].as_str().unwrap_or(""), note["title"].as_str().unwrap_or(""));
                        }
                    }
                }
                "web_search_call" => {
                    searches += u32::from(get("status") != "failed");
                    for page in item.pointer("/action/sources").and_then(Value::as_array).into_iter().flatten() {
                        add_source(&mut sources, page["url"].as_str().unwrap_or(""), page["title"].as_str().unwrap_or(""));
                    }
                    add_source(&mut sources, item.pointer("/action/url").and_then(Value::as_str).unwrap_or(""), "");
                }
                "image_generation_call" => self.images.extend(image("image/png", get("result"))),
                _ => {}
            }
        }
        if self.text.is_empty() && !text.is_empty() {
            emit(Event::Text { d: text.clone() });
            self.text = text;
        }
        // 只有增量、没有完整项目的中转：至少把正文带回去
        if self.items.is_empty() && !self.text.is_empty() {
            self.items.push(json!({ "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": self.text }] }));
        }
        let stop = if !calls.is_empty() {
            "tools".into()
        } else if self.stop.is_empty() {
            "end".into()
        } else {
            self.stop
        };
        Turn {
            text: self.text,
            thinking: self.thinking,
            calls,
            images: self.images,
            raw: Some(Raw { tag: tag.into(), items: json!(self.items) }),
            usage: self.usage,
            stop,
            cut: false,
            sources,
            searches,
        }
    }
}
