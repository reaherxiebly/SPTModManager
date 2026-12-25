//! Gemini 格式：`/v1beta/models/<模型>:streamGenerateContent`。

use super::types::*;
use crate::util::uid;
use serde_json::{json, Map, Value};

fn part(p: &Part) -> Value {
    match p {
        Part::Text { text, .. } => json!({ "text": text }),
        Part::Media { mime, data, .. } => json!({ "inlineData": { "mimeType": mime, "data": data } }),
    }
}

/// 只留 Gemini 认识的 schema 字段；空对象不能写 properties。
fn schema(value: &Value) -> Value {
    let Some(map) = value.as_object() else { return value.clone() };
    let mut out = Map::new();
    for (key, v) in map {
        match key.as_str() {
            "properties" => {
                let props: Map<String, Value> = v.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), schema(v))).collect();
                if !props.is_empty() {
                    out.insert(key.clone(), Value::Object(props));
                }
            }
            "items" => {
                out.insert(key.clone(), schema(v));
            }
            "type" | "description" | "enum" | "required" | "nullable" | "format" | "minimum" | "maximum" | "minItems" | "maxItems" => {
                out.insert(key.clone(), v.clone());
            }
            _ => {}
        }
    }
    Value::Object(out)
}

pub fn build(req: &Req) -> Value {
    let mut contents: Vec<Value> = Vec::new();
    let mut push = |role: &str, parts: Vec<Value>| {
        if parts.is_empty() {
            return;
        }
        match contents.last_mut().filter(|m| m["role"] == role).and_then(|m| m["parts"].as_array_mut()) {
            Some(list) => list.extend(parts),
            None => contents.push(json!({ "role": role, "parts": parts })),
        }
    };
    // 只有原样回放的调用才带着 Gemini 自己的编号；别家的编号发过去和调用对不上
    let mut native = false;
    for msg in req.messages {
        match msg {
            Msg::User { parts } => push("user", parts.iter().map(part).collect()),
            Msg::Assistant { raw: Some(raw), .. } if raw.tag == req.tag => {
                // 从历史里打开的对话没有保存图片内容，带着空图片会被拒绝
                let whole = |p: &&Value| p.get("inlineData").is_none_or(|d| d.get("data").is_some());
                native = true;
                push("model", raw.items.as_array().into_iter().flatten().filter(whole).cloned().collect())
            }
            Msg::Assistant { text, calls, .. } => {
                let mut parts = Vec::new();
                if !text.is_empty() {
                    parts.push(json!({ "text": text }));
                }
                parts.extend(calls.iter().map(|c| json!({ "functionCall": { "name": c.name, "args": c.args } })));
                native = false;
                push("model", parts);
            }
            Msg::Tool { results } => push(
                "user",
                results
                    .iter()
                    .map(|r| {
                        let key = if r.error { "error" } else { "result" };
                        let mut response = json!({ "name": r.name, "response": { key: r.content } });
                        // 自己编的 id（见 finish）对方不认识，不带
                        if native && !r.id.is_empty() && !r.id.starts_with("local_") {
                            response["id"] = json!(r.id);
                        }
                        json!({ "functionResponse": response })
                    })
                    .collect(),
            ),
        }
    }
    let mut body = json!({ "contents": contents });
    if !req.system.is_empty() {
        body["systemInstruction"] = json!({ "parts": [{ "text": req.system }] });
    }
    if !req.tools.is_empty() {
        let list: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                let mut tool = json!({ "name": t.name, "description": t.description });
                let parameters = schema(&t.parameters);
                if parameters.get("properties").is_some() {
                    tool["parameters"] = parameters;
                }
                tool
            })
            .collect();
        body["tools"] = json!([{ "functionDeclarations": list }]);
    }
    if req.web {
        // 旧型号不能同时带函数和搜索；要搜索的请求本来就不带函数
        match body["tools"].as_array_mut() {
            Some(list) => list.push(json!({ "google_search": {} })),
            None => body["tools"] = json!([{ "google_search": {} }]),
        }
    }
    let mut generation = Map::new();
    if let (true, Some(max)) = (req.model.max_output_set, req.model.max_output) {
        generation.insert("maxOutputTokens".into(), json!(max));
    }
    if req.model.output.iter().any(|o| o == "image") {
        generation.insert("responseModalities".into(), json!(["TEXT", "IMAGE"]));
    }
    // 2.x 按预算思考，之后的按档位
    let by_budget = req.model.budget.is_some() || req.model.id.contains("gemini-2");
    let thinking = match req.effort {
        "" => req.model.budget.map(|n| json!({ "thinkingBudget": n, "includeThoughts": true })),
        "none" if by_budget => Some(json!({ "thinkingBudget": 0 })),
        "none" => Some(json!({ "thinkingLevel": "minimal" })),
        effort if by_budget => {
            let budget = req.model.budget.unwrap_or(match effort {
                "minimal" | "low" => 1_024,
                "medium" => 8_192,
                _ => 24_576,
            });
            Some(json!({ "thinkingBudget": budget, "includeThoughts": true }))
        }
        effort => Some(json!({ "thinkingLevel": effort, "includeThoughts": true })),
    };
    if let Some(thinking) = thinking {
        generation.insert("thinkingConfig".into(), thinking);
    }
    if !generation.is_empty() {
        body["generationConfig"] = Value::Object(generation);
    }
    body
}

#[derive(Default)]
pub struct GeminiReader {
    text: String,
    thinking: String,
    parts: Vec<Value>,
    images: Vec<Image>,
    usage: Option<Usage>,
    stop: String,
    sources: Vec<WebSource>,
    searches: u32,
}

fn signature(part: &Value) -> Option<&Value> {
    part.get("thoughtSignature").or_else(|| part.get("thought_signature"))
}

impl Reader for GeminiReader {
    fn ended(&self) -> bool {
        !self.stop.is_empty()
    }

    fn feed(&mut self, data: &Value, emit: Emit) -> Result<(), Refusal> {
        if let Some(refusal) = super::http::refusal(data) {
            return Err(refusal);
        }
        if let Some(u) = data.get("usageMetadata") {
            let n = |name: &str| u.get(name).and_then(Value::as_u64).unwrap_or(0);
            self.usage = Some(Usage {
                input: n("promptTokenCount"),
                output: n("candidatesTokenCount") + n("thoughtsTokenCount"),
                cached: n("cachedContentTokenCount"),
                reasoning: n("thoughtsTokenCount"),
            });
        }
        if let Some(reason) = data.pointer("/promptFeedback/blockReason").and_then(Value::as_str) {
            self.stop = reason.into();
        }
        let Some(candidate) = data.pointer("/candidates/0") else { return Ok(()) };
        for part in candidate.pointer("/content/parts").and_then(Value::as_array).into_iter().flatten() {
            let thought = part.get("thought").and_then(Value::as_bool).unwrap_or(false);
            if let Some(d) = part.get("text").and_then(Value::as_str) {
                if thought {
                    self.thinking.push_str(d);
                    emit(Event::Think { d: d.into() });
                } else {
                    self.text.push_str(d);
                    emit(Event::Text { d: d.into() });
                }
            }
            if thought && signature(part).is_none() {
                continue; // 思考摘要不用带回去
            }
            if let Some(call) = part.get("functionCall") {
                emit(Event::Tool { name: call["name"].as_str().unwrap_or("").into() });
            }
            if let Some(inline) = part.get("inlineData") {
                let get = |name: &str| inline.get(name).and_then(Value::as_str).unwrap_or("");
                self.images.extend(image(get("mimeType"), get("data")));
            }
            // 连续的普通文字接成一段；带签名的单独保留
            let plain = |p: &Value| p.as_object().is_some_and(|m| m.len() == 1 && m.contains_key("text"));
            match self.parts.last_mut().filter(|last| plain(last) && plain(part)) {
                Some(last) => last["text"] = json!(format!("{}{}", last["text"].as_str().unwrap_or(""), part["text"].as_str().unwrap_or(""))),
                None => self.parts.push(part.clone()),
            }
        }
        if let Some(ground) = candidate.get("groundingMetadata") {
            let list = |name: &str| ground.get(name).and_then(Value::as_array).cloned().unwrap_or_default();
            // 每一段可能都带着到目前为止的全部搜索词
            self.searches = self.searches.max(list("webSearchQueries").len() as u32);
            for chunk in list("groundingChunks") {
                add_source(&mut self.sources, chunk["web"]["uri"].as_str().unwrap_or(""), chunk["web"]["title"].as_str().unwrap_or(""));
            }
        }
        if let Some(reason) = candidate.get("finishReason").and_then(Value::as_str) {
            self.stop = reason.into();
        }
        Ok(())
    }

    fn finish(mut self: Box<Self>, tag: &str, _emit: Emit) -> Turn {
        let calls: Vec<Call> = self
            .parts
            .iter()
            .filter_map(|p| p.get("functionCall"))
            .map(|c| Call {
                id: c.get("id").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("local_{}", uid())),
                name: c["name"].as_str().unwrap_or("").into(),
                args: c.get("args").filter(|a| a.is_object()).cloned().unwrap_or_else(|| json!({})),
            })
            .collect();
        self.parts.retain(|p| !(p.get("text").and_then(Value::as_str) == Some("") && signature(p).is_none()));
        let stop = match self.stop.as_str() {
            _ if !calls.is_empty() => "tools",
            "MAX_TOKENS" => "length",
            "" | "STOP" | "FINISH_REASON_UNSPECIFIED" | "MALFORMED_FUNCTION_CALL" | "UNEXPECTED_TOOL_CALL" => "end",
            _ => "refusal",
        };
        Turn {
            text: self.text,
            thinking: self.thinking,
            calls,
            images: self.images,
            raw: Some(Raw { tag: tag.into(), items: json!(self.parts) }),
            usage: self.usage,
            stop: stop.into(),
            cut: false,
            sources: self.sources,
            searches: self.searches,
        }
    }
}
