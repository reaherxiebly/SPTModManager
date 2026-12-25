//! 参数兼容：同一种格式，各家支持的参数并不一样，也没有可靠的办法事先知道。
//! 所以先按标准发，对方明确说不认识哪个参数时去掉或换掉它再试，并记住结果。

use super::claude::budget_of;
use super::config::Format;
use regex::Regex;
use once_cell::sync::Lazy;
use serde_json::{json, Map, Value};

#[derive(Debug, Clone, PartialEq)]
pub enum Fix {
    Remove(&'static str),
    Rename(&'static str, &'static str),
    MaxTokens(&'static str, u64),
    Effort(&'static str, String),
    /// Claude：自适应思考换成按预算思考
    Budget(u64),
    /// Claude：按预算思考换成自适应
    Adaptive,
    /// 工具调用消息缺少 reasoning_content 时补空的
    FillReasoning,
    StripReasoning,
    /// Gemini：换过模型的对话里没有思考签名，用官方约定的占位值
    DummySignature,
    NoTools,
    /// 服务商自带的联网搜索用不了，只去掉它，不影响其他工具
    NoWeb,
    NoCache,
    /// 不支持系统提示的模型：并进第一条用户消息
    SystemAsUser,
    /// OpenAI 兼容：默认就会思考的模型，要明确关掉思考才能用工具
    EffortOff,
    /// Mistral：工具调用编号必须是 9 位字母或数字
    ShortIds,
    /// Claude：思考块和之前的对话绑定，对话被裁剪或改过就作废。
    /// 先只去掉以前各轮的，这一轮刚产生的还有效，去掉反而可能被拒；仍不行再全部去掉（true）
    DropThinking(bool),
    /// Responses：加密的推理内容换了账户就解不开，全部去掉
    DropReasoning,
}

impl Fix {
    /// 只和这一段对话有关，不能记到模型上，否则以后的对话都会丢掉思考内容。
    pub fn once(&self) -> bool {
        matches!(self, Fix::DropThinking(_) | Fix::DropReasoning)
    }
}

/// Claude 基础版联网搜索的类型名
pub const CLAUDE_SEARCH: &str = "web_search_20250305";
/// OpenAI Responses：搜索时看到的网页要点名才会返回
pub const SEARCH_SOURCES: &str = "web_search_call.action.sources";
const NO_WEB: &str = "这个模型或服务不能上网搜索，已改用模组库和 GitHub 的资料";

pub fn add_tool(body: &mut Value, tool: Value) {
    match body.get_mut("tools").and_then(Value::as_array_mut) {
        Some(list) => list.push(tool),
        None => body["tools"] = json!([tool]),
    }
}

/// 是不是我们加的联网搜索工具。
fn is_search(tool: &Value) -> bool {
    tool["type"] == CLAUDE_SEARCH || tool["type"] == "web_search" || tool.get("google_search").is_some()
}

const LEVELS: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];
const DUMMY_SIGNATURE: &str = "skip_thought_signature_validator";
const NO_BOTH: &str = "这个模型在 OpenAI 兼容格式下不能一边思考一边用工具，已关掉思考。想保留思考，请把接口格式改成 OpenAI Responses";

fn effort_path(format: Format) -> (&'static str, &'static str) {
    match format {
        Format::Openai => ("/reasoning_effort", "/reasoning_effort"),
        Format::Responses => ("/reasoning/effort", "/reasoning"),
        Format::Claude => ("/output_config/effort", "/output_config"),
        Format::Gemini => ("/generationConfig/thinkingConfig/thinkingLevel", "/generationConfig/thinkingConfig"),
    }
}

/// 从报错里找出支持的强度，挑一个最接近想要的（同样近时取低的）。
fn nearest(message: &str, current: &str) -> Option<String> {
    static WORD: Lazy<Regex> = Lazy::new(|| Regex::new(r#"['"`‘“]([a-z]+)['"`’”]"#).unwrap());
    let place = |v: &str| LEVELS.iter().position(|l| *l == v).map(|i| i as i32);
    let want = place(current)?;
    WORD.captures_iter(message)
        .filter_map(|c| place(&c[1]))
        .filter(|n| *n != want)
        .min_by_key(|n| ((n - want).abs(), *n))
        .map(|n| LEVELS[n as usize].to_string())
}

fn is_thinking(block: &Value) -> bool {
    block["type"] == "thinking" || block["type"] == "redacted_thinking"
}

/// 最近一条用户自己发的消息（不是工具结果）在哪里。
fn last_turn(messages: &[Value]) -> usize {
    let said = |m: &Value| m["role"] == "user" && m["content"].as_array().is_some_and(|b| b.iter().any(|b| b["type"] != "tool_result"));
    messages.iter().rposition(said).unwrap_or(0)
}

fn smaller_number(message: &str, current: u64) -> Option<u64> {
    static NUMBER: Lazy<Regex> = Lazy::new(|| Regex::new(r"\d[\d,]*").unwrap());
    NUMBER
        .find_iter(message)
        .filter_map(|m| m.as_str().replace(',', "").parse::<u64>().ok())
        .filter(|n| (256..current).contains(n))
        .max()
}

/// 看报错能不能通过调整参数解决。`extra` 是用户自己加的参数，不擅自去掉。
/// 返回调整方法，以及需要告诉用户的说明。
pub fn next_fix(format: Format, body: &Value, error: &str, extra: Option<&Map<String, Value>>) -> Option<(Fix, &'static str)> {
    let text = error.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|w| text.contains(w));
    // 用户在这个路径（或它下面）自己写了东西，才算是用户加的
    let extra = extra.map(|e| Value::Object(e.clone())).unwrap_or(Value::Null);
    let has = |path: &str| body.pointer(path).is_some() && extra.pointer(path).is_none();
    let assistants_with_calls = || {
        body["messages"].as_array().into_iter().flatten().filter(|m| m.get("tool_calls").is_some())
    };

    let searching = has("/tools") && body["tools"].as_array().is_some_and(|l| l.iter().any(is_search));
    // 只是不认「返回看到的网页」这一项，搜索还能用
    if searching && has("/include") && says(&[SEARCH_SOURCES, "'include'", "\"include\"", "include["]) {
        return Some((Fix::Remove("/include"), ""));
    }
    // 起名这类带搜索的请求没有别的工具，说到工具或搜索就是它的问题
    if searching && says(&["tool", "search", "grounding", "工具", "搜索", "联网"]) {
        return Some((Fix::NoWeb, NO_WEB));
    }

    if format == Format::Openai && says(&["reasoning_content"]) {
        if assistants_with_calls().any(|m| m.get("reasoning_content").is_none()) {
            return Some((Fix::FillReasoning, ""));
        }
        if assistants_with_calls().next().is_some() {
            return Some((Fix::StripReasoning, ""));
        }
    }
    if format == Format::Gemini && says(&["thought_signature", "thoughtsignature", "thought signature"]) {
        return Some((Fix::DummySignature, ""));
    }
    if has("/stream_options") && says(&["stream_options", "include_usage"]) {
        return Some((Fix::Remove("/stream_options"), ""));
    }
    if format == Format::Claude && says(&["cache_control"]) {
        return Some((Fix::NoCache, ""));
    }
    if format == Format::Claude && (says(&["bound to a different conversation"]) || says(&["signature"]) && says(&["thinking"])) {
        let blocks = |list: &[Value]| list.iter().filter_map(|m| m["content"].as_array()).flatten().any(is_thinking);
        let messages = body["messages"].as_array().map(Vec::as_slice).unwrap_or_default();
        if blocks(&messages[..last_turn(messages)]) {
            return Some((Fix::DropThinking(false), ""));
        }
        return blocks(messages).then_some((Fix::DropThinking(true), ""));
    }
    if format == Format::Responses && (says(&["invalid_encrypted_content"]) || says(&["encrypted"]) && says(&["could not be verified", "could not be decrypted"])) {
        return Some((Fix::DropReasoning, ""));
    }
    if format == Format::Openai && says(&["tool call id"]) && says(&["length of 9"]) {
        return Some((Fix::ShortIds, ""));
    }
    if has("/include") && says(&["encrypted_content", "encrypted content", "'include'", "\"include\"", "include[", "include."]) {
        return Some((Fix::Remove("/include"), ""));
    }
    if has("/reasoning/summary") && says(&["summary"]) {
        return Some((Fix::Remove("/reasoning/summary"), ""));
    }
    if has("/modalities") && says(&["modalities"]) {
        return Some((Fix::Remove("/modalities"), ""));
    }
    if has("/store") && says(&["'store'", "\"store\"", "`store`", "parameter: store"]) {
        return Some((Fix::Remove("/store"), ""));
    }

    if format == Format::Claude && has("/thinking") && says(&["thinking", "adaptive", "budget"]) {
        let current = body["thinking"]["type"].as_str().unwrap_or("");
        if has("/thinking/display") && says(&["display"]) {
            return Some((Fix::Remove("/thinking/display"), ""));
        }
        return Some(match current {
            "adaptive" => (Fix::Budget(budget_of(body["output_config"]["effort"].as_str().unwrap_or("high"))), ""),
            "enabled" if says(&["adaptive"]) => (Fix::Adaptive, ""),
            "disabled" => (Fix::Remove("/thinking"), "这个模型不能关闭思考，已按默认方式回答"),
            _ => (Fix::Remove("/thinking"), "这个模型不接受现在的思考设置，已按默认方式回答"),
        });
    }

    // 「提高 max_tokens」这类说的是长度；同一句里可能也提到 reasoning，所以先判断长度
    for path in ["/max_tokens", "/max_completion_tokens", "/max_output_tokens", "/generationConfig/maxOutputTokens"] {
        let name = path.rsplit('/').next().unwrap_or("").to_lowercase();
        let Some(current) = body.pointer(path).and_then(Value::as_u64).filter(|_| has(path)) else { continue };
        if path == "/max_tokens" && format == Format::Openai && says(&["max_completion_tokens"]) {
            return Some((Fix::Rename("/max_tokens", "max_completion_tokens"), ""));
        }
        if says(&[&name, "max tokens", "completion tokens", "output tokens", "maximum context length"]) {
            if let Some(n) = smaller_number(&text, current) {
                return Some((Fix::MaxTokens(path, n), "填写的最大输出超过了这个模型的上限，已按上限发送"));
            }
            if format != Format::Claude {
                return Some((Fix::Remove(path), ""));
            }
        }
    }

    let (level, whole) = effort_path(format);
    if says(&["effort", "reasoning", "thinking", "output_config"]) {
        if let Some(current) = body.pointer(level).and_then(Value::as_str).filter(|_| has(level)) {
            if let Some(level_name) = nearest(&text, current) {
                let with_tools = format == Format::Openai && level_name == "none" && says(&["tool"]);
                let note = if with_tools {
                    NO_BOTH
                } else {
                    "这个模型不支持所选的思考强度，已换成最接近的一档"
                };
                return Some((Fix::Effort(level, level_name), note));
            }
        }
        if let Some(path) = [whole, level].into_iter().find(|p| has(p)) {
            return Some((Fix::Remove(path), "这个模型不接受思考强度设置，已按默认方式回答"));
        }
        // 没设强度也被嫌思考和工具不能同时用：这种模型默认就在思考，不是不支持工具
        if format == Format::Openai && says(&["reasoning_effort"]) && says(&["tool"]) && has("/tools") && body.get("reasoning_effort").is_none() {
            return Some((Fix::EffortOff, NO_BOTH));
        }
    }

    let refused = says(&["not support", "unsupported", "n't support", "not enabled", "not allowed", "no endpoints found", "不支持"]);
    if has("/tools") && refused && says(&["tool", "function call", "function_call", "工具"]) {
        return Some((Fix::NoTools, "这个模型不支持调用工具，只能聊天，不能替你操作"));
    }
    if refused && says(&["system role", "system message", "developer instruction", "system instruction", "role 'system'", "role \"system\""]) {
        return Some((Fix::SystemAsUser, ""));
    }
    // 有的中转只说「请求无效」：先去掉不是哪里都有的搜索再试
    let other = says(&["api key", "api_key", "quota", "credit", "balance", "does not exist", "not found"]);
    (searching && !other).then_some((Fix::NoWeb, NO_WEB))
}

fn remove(body: &mut Value, path: &str) {
    if let Some((parent, name)) = path.rsplit_once('/') {
        if let Some(map) = body.pointer_mut(parent).and_then(Value::as_object_mut) {
            map.remove(name);
        }
    }
}

pub fn apply(body: &mut Value, fix: &Fix) {
    match fix {
        Fix::Remove(path) => remove(body, path),
        Fix::Rename(path, name) => {
            if let Some(value) = body.pointer(path).cloned() {
                remove(body, path);
                body[*name] = value;
            }
        }
        Fix::MaxTokens(path, n) => {
            if let Some(slot) = body.pointer_mut(path) {
                *slot = json!(n);
            }
            // 思考预算必须小于最大输出
            if let Some(budget) = body.pointer_mut("/thinking/budget_tokens") {
                *budget = json!(budget.as_u64().unwrap_or(0).min(n.saturating_sub(1_000)).max(1_024));
            }
        }
        Fix::Effort(path, level) => {
            if let Some(slot) = body.pointer_mut(path) {
                *slot = json!(level);
            }
        }
        Fix::Budget(budget) => {
            let max = body["max_tokens"].as_u64().unwrap_or(0).max(budget + 4_000);
            body["max_tokens"] = json!(max);
            body["thinking"] = json!({ "type": "enabled", "budget_tokens": budget });
            remove(body, "/output_config");
        }
        Fix::Adaptive => body["thinking"] = json!({ "type": "adaptive" }),
        Fix::FillReasoning | Fix::StripReasoning => {
            for m in body["messages"].as_array_mut().into_iter().flatten() {
                if let Some(map) = m.as_object_mut().filter(|m| m.contains_key("tool_calls")) {
                    if *fix == Fix::StripReasoning {
                        map.remove("reasoning_content");
                    } else {
                        map.entry("reasoning_content").or_insert_with(|| json!(""));
                    }
                }
            }
        }
        Fix::DummySignature => {
            for content in body["contents"].as_array_mut().into_iter().flatten() {
                // 并行调用只有第一个需要签名
                let first = content["parts"].as_array_mut().into_iter().flatten().find(|p| p.get("functionCall").is_some());
                if let Some(part) = first.filter(|p| p.get("thoughtSignature").is_none()) {
                    part["thoughtSignature"] = json!(DUMMY_SIGNATURE);
                }
            }
        }
        Fix::EffortOff => body["reasoning_effort"] = json!("none"),
        Fix::ShortIds => {
            let short = |v: &mut Value| {
                if let Some(id) = v.as_str().filter(|id| id.len() != 9 || !id.bytes().all(|b| b.is_ascii_alphanumeric())) {
                    *v = json!(crate::util::sha256_hex(id.as_bytes())[..9]);
                }
            };
            for m in body["messages"].as_array_mut().into_iter().flatten() {
                if let Some(id) = m.get_mut("tool_call_id") {
                    short(id);
                }
                for call in m.get_mut("tool_calls").and_then(Value::as_array_mut).into_iter().flatten() {
                    short(&mut call["id"]);
                }
            }
        }
        Fix::DropThinking(all) => {
            if let Some(messages) = body["messages"].as_array_mut() {
                let end = if *all { messages.len() } else { last_turn(messages) };
                for blocks in messages[..end].iter_mut().filter_map(|m| m["content"].as_array_mut()) {
                    blocks.retain(|b| !is_thinking(b));
                }
                messages.retain(|m| m["content"].as_array().is_none_or(|b| !b.is_empty()));
            }
        }
        Fix::DropReasoning => {
            if let Some(input) = body["input"].as_array_mut() {
                input.retain(|i| i["type"] != "reasoning");
            }
        }
        Fix::NoTools => {
            remove(body, "/tools");
            remove(body, "/tool_choice");
        }
        Fix::NoWeb => {
            let empty = body.get_mut("tools").and_then(Value::as_array_mut).is_some_and(|list| {
                list.retain(|t| !is_search(t));
                list.is_empty()
            });
            if empty {
                remove(body, "/tools");
            }
            if let Some(list) = body.get_mut("include").and_then(Value::as_array_mut) {
                list.retain(|name| name != SEARCH_SOURCES);
            }
        }
        Fix::NoCache => {
            fn strip(value: &mut Value) {
                match value {
                    Value::Object(map) => {
                        map.remove("cache_control");
                        map.values_mut().for_each(strip);
                    }
                    Value::Array(list) => list.iter_mut().for_each(strip),
                    _ => {}
                }
            }
            ["system", "messages"].iter().for_each(|k| {
                if let Some(value) = body.get_mut(k) {
                    strip(value);
                }
            });
        }
        Fix::SystemAsUser => {
            let system = body
                .get("systemInstruction")
                .and_then(|s| s.pointer("/parts/0/text"))
                .or_else(|| body["messages"].get(0).filter(|m| m["role"] == "system").and_then(|m| m.get("content")))
                .and_then(Value::as_str)
                .map(str::to_string);
            let Some(system) = system else { return };
            remove(body, "/systemInstruction");
            if let Some(list) = body.get_mut("messages").and_then(Value::as_array_mut) {
                list.remove(0);
                if let Some(first) = list.first_mut() {
                    match &mut first["content"] {
                        Value::String(text) => *text = format!("{system}\n\n{text}"),
                        Value::Array(parts) => parts.insert(0, json!({ "type": "text", "text": system })),
                        _ => {}
                    }
                }
            } else if let Some(parts) = body.pointer_mut("/contents/0/parts").and_then(Value::as_array_mut) {
                parts.insert(0, json!({ "text": system }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fix(format: Format, body: Value, error: &str) -> Option<Fix> {
        next_fix(format, &body, error, None).map(|(f, _)| f)
    }

    #[test]
    fn refused_parameters_are_dropped_or_swapped() {
        let chat = json!({ "max_tokens": 200000, "reasoning_effort": "xhigh", "stream_options": {}, "tools": [1] });
        let f = |e: &str| fix(Format::Openai, chat.clone(), e);
        assert_eq!(f("Unsupported parameter: 'max_tokens' is not supported with this model. Use 'max_completion_tokens' instead."), Some(Fix::Rename("/max_tokens", "max_completion_tokens")));
        assert_eq!(f("max_tokens is too large: 200000. This model supports at most 16,384 completion tokens"), Some(Fix::MaxTokens("/max_tokens", 16_384)));
        assert_eq!(f("Unsupported value: 'xhigh'. Supported values are: 'low', 'medium', and 'high'. (reasoning_effort)"), Some(Fix::Effort("/reasoning_effort", "high".into())));
        assert_eq!(f("Function tools with reasoning_effort are not supported in /v1/chat/completions. Set reasoning_effort to 'none'."), Some(Fix::Effort("/reasoning_effort", "none".into())));
        assert_eq!(f("Unknown argument: reasoning_effort"), Some(Fix::Remove("/reasoning_effort")));
        assert_eq!(f("Extra inputs are not permitted: stream_options"), Some(Fix::Remove("/stream_options")));
        assert_eq!(f("registry.ollama.ai/library/gemma does not support tools"), Some(Fix::NoTools));
        assert_eq!(f("No endpoints found that support tool use"), Some(Fix::NoTools));
        assert_eq!(f("Invalid API key"), None);
        assert_eq!(f("The model `x` does not exist"), None);
        // 用户自己加的参数不擅自去掉
        let extra = json!({ "reasoning_effort": "xhigh" });
        assert_eq!(next_fix(Format::Openai, &chat, "Unknown argument: reasoning_effort", extra.as_object()), None);
        // 只在同一个对象里写了别的参数，不算自己加了思考强度
        let gemini = json!({ "generationConfig": { "temperature": 0.3, "thinkingConfig": { "thinkingLevel": "max" } } });
        let extra = json!({ "generationConfig": { "temperature": 0.3 } });
        let fix = next_fix(Format::Gemini, &gemini, "Thinking level is not supported for this model", extra.as_object());
        assert_eq!(fix.map(|f| f.0), Some(Fix::Remove("/generationConfig/thinkingConfig")));
        // 没设强度时，「思考和工具不能同时用」不能误当成不支持工具
        let both = "Function tools with reasoning_effort are not supported in /v1/chat/completions. Set reasoning_effort to 'none'.";
        let mut plain = json!({ "tools": [1] });
        assert_eq!(super::next_fix(Format::Openai, &plain, both, None).map(|f| f.0), Some(Fix::EffortOff));
        apply(&mut plain, &Fix::EffortOff);
        assert_eq!(plain, json!({ "tools": [1], "reasoning_effort": "none" }));
    }

    #[test]
    fn web_search_is_dropped_without_touching_other_tools() {
        let claude = json!({ "tools": [{ "name": "find" }, { "type": CLAUDE_SEARCH, "name": "web_search" }] });
        for error in ["tools.1: Input tag 'web_search_20250305' found using 'type' does not match any of the expected tags", "Web search is not enabled for this organization", "bad request"] {
            assert_eq!(fix(Format::Claude, claude.clone(), error), Some(Fix::NoWeb), "{error}");
        }
        let mut body = claude;
        apply(&mut body, &Fix::NoWeb);
        assert_eq!(body, json!({ "tools": [{ "name": "find" }] }));
        assert_eq!(fix(Format::Claude, body, "bad request"), None);
        assert_eq!(fix(Format::Gemini, json!({ "tools": [{ "google_search": {} }] }), "API key not valid"), None);
        let mut gemini = json!({ "tools": [{ "google_search": {} }] });
        assert_eq!(fix(Format::Gemini, gemini.clone(), "Search Grounding is not supported."), Some(Fix::NoWeb));
        apply(&mut gemini, &Fix::NoWeb);
        assert_eq!(gemini, json!({}));
        let mut responses = json!({ "tools": [{ "type": "web_search" }], "reasoning": { "effort": "minimal" } });
        assert_eq!(fix(Format::Responses, responses.clone(), "The following tools cannot be used with reasoning.effort 'minimal': web_search."), Some(Fix::NoWeb));
        apply(&mut responses, &Fix::NoWeb);
        assert!(responses.get("tools").is_none());
        let mut listed = json!({ "tools": [{ "type": "web_search" }], "include": ["reasoning.encrypted_content", SEARCH_SOURCES] });
        let error = format!("Invalid value: '{SEARCH_SOURCES}'. Supported values are: 'reasoning.encrypted_content'");
        assert_eq!(fix(Format::Responses, listed.clone(), &error), Some(Fix::Remove("/include")), "搜索还能用，只是看不到网页");
        apply(&mut listed, &Fix::NoWeb);
        assert_eq!(listed, json!({ "include": ["reasoning.encrypted_content"] }));
        // 没开搜索的请求不受影响
        assert_eq!(fix(Format::Responses, json!({ "tools": [{ "type": "function" }] }), "tools are not supported"), Some(Fix::NoTools));
    }

    #[test]
    fn stale_thinking_is_dropped_only_for_this_conversation() {
        let mut claude = json!({ "thinking": { "type": "adaptive" }, "output_config": { "effort": "high" }, "messages": [
            { "role": "user", "content": [{ "type": "text", "text": "a" }] },
            { "role": "assistant", "content": [{ "type": "thinking", "signature": "S" }, { "type": "tool_use", "id": "t" }] },
            { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "t" }] },
            { "role": "assistant", "content": [{ "type": "redacted_thinking", "data": "x" }] },
            { "role": "user", "content": [{ "type": "text", "text": "b" }] },
            { "role": "assistant", "content": [{ "type": "thinking", "signature": "NEW" }, { "type": "tool_use", "id": "u" }] },
            { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "u" }] },
        ] });
        let error = "messages.1.content.0: Invalid `signature` in `thinking` block. The block is bound to a different conversation";
        let step = fix(Format::Claude, claude.clone(), error).unwrap();
        assert!(step == Fix::DropThinking(false) && step.once());
        apply(&mut claude, &step);
        assert_eq!(claude["messages"].as_array().unwrap().len(), 6, "只剩思考的消息整条去掉");
        assert_eq!(claude["messages"][1]["content"], json!([{ "type": "tool_use", "id": "t" }]));
        assert_eq!(claude["messages"][4]["content"][0]["signature"], "NEW", "这一轮刚产生的先留着");
        let step = fix(Format::Claude, claude.clone(), error).unwrap();
        assert_eq!(step, Fix::DropThinking(true));
        apply(&mut claude, &step);
        assert!(!claude["messages"].to_string().contains("signature"));
        assert_eq!(fix(Format::Claude, claude.clone(), error), None, "没有可去的就不再试");
        assert_eq!(claude["thinking"]["type"], "adaptive", "思考设置本身没有问题，不动");

        let mut responses = json!({ "include": ["reasoning.encrypted_content"], "input": [{ "type": "reasoning" }, { "type": "function_call" }] });
        let step = fix(Format::Responses, responses.clone(), "The encrypted content gAAA could not be verified. Reason: organization_id did not match").unwrap();
        assert!(step == Fix::DropReasoning && step.once());
        apply(&mut responses, &step);
        assert_eq!(responses["input"], json!([{ "type": "function_call" }]));
        assert_eq!(fix(Format::Responses, responses, "Encrypted content is not supported with this model."), Some(Fix::Remove("/include")));

        let mut mistral = json!({ "messages": [{ "tool_calls": [{ "id": "call_abc" }] }, { "tool_call_id": "call_abc" }] });
        assert_eq!(fix(Format::Openai, mistral.clone(), "Tool call id was call_abc but must be a-z, A-Z, 0-9, with a length of 9."), Some(Fix::ShortIds));
        apply(&mut mistral, &Fix::ShortIds);
        let id = mistral["messages"][1]["tool_call_id"].as_str().unwrap();
        assert!(id.len() == 9 && mistral["messages"][0]["tool_calls"][0]["id"] == id);
    }

    #[test]
    fn claude_and_gemini_thinking_settings_step_down() {
        let adaptive = json!({ "max_tokens": 32000, "thinking": { "type": "adaptive", "display": "summarized" }, "output_config": { "effort": "high" } });
        let error = "adaptive thinking is not supported on this model";
        let step = fix(Format::Claude, adaptive.clone(), error).unwrap();
        assert_eq!(step, Fix::Budget(20_000));
        let mut body = adaptive.clone();
        apply(&mut body, &step);
        assert_eq!(body["thinking"], json!({ "type": "enabled", "budget_tokens": 20000 }));
        assert!(body.get("output_config").is_none() && body["max_tokens"] == 32000);
        assert_eq!(fix(Format::Claude, body, "\"thinking.type.enabled\" is not supported for this model. Use \"thinking.type.adaptive\""), Some(Fix::Adaptive));
        assert_eq!(fix(Format::Claude, json!({ "thinking": { "type": "disabled" } }), "thinking.type.disabled is not supported"), Some(Fix::Remove("/thinking")));
        assert_eq!(fix(Format::Claude, adaptive, "max_tokens: 32000 > 8192, which is the maximum allowed number of output tokens"), Some(Fix::MaxTokens("/max_tokens", 8192)));

        let gemini = json!({ "generationConfig": { "thinkingConfig": { "thinkingLevel": "max" } }, "contents": [] });
        assert_eq!(fix(Format::Gemini, gemini.clone(), "Thinking level is not supported for this model."), Some(Fix::Remove("/generationConfig/thinkingConfig")));
        assert_eq!(fix(Format::Gemini, gemini, "Function call is missing a thought_signature in functionCall parts"), Some(Fix::DummySignature));
    }

    #[test]
    fn message_level_fixes_rewrite_only_what_is_needed() {
        let mut chat = json!({ "messages": [
            { "role": "system", "content": "规则" }, { "role": "user", "content": "你好" },
            { "role": "assistant", "tool_calls": [1] }, { "role": "assistant", "content": "x" },
        ] });
        assert_eq!(fix(Format::Openai, chat.clone(), "The `reasoning_content` in the thinking mode must be passed back"), Some(Fix::FillReasoning));
        apply(&mut chat, &Fix::FillReasoning);
        assert_eq!(chat["messages"][2]["reasoning_content"], "");
        assert!(chat["messages"][3].get("reasoning_content").is_none());
        assert_eq!(fix(Format::Openai, chat.clone(), "unexpected field reasoning_content"), Some(Fix::StripReasoning));
        apply(&mut chat, &Fix::SystemAsUser);
        assert_eq!(chat["messages"][0], json!({ "role": "user", "content": "规则\n\n你好" }));

        let mut gemini = json!({ "systemInstruction": { "parts": [{ "text": "规则" }] }, "contents": [
            { "role": "user", "parts": [{ "text": "a" }] },
            { "role": "model", "parts": [{ "functionCall": {} }, { "functionCall": {} }] },
        ] });
        apply(&mut gemini, &Fix::DummySignature);
        apply(&mut gemini, &Fix::SystemAsUser);
        assert_eq!(gemini["contents"][1]["parts"][0]["thoughtSignature"], DUMMY_SIGNATURE);
        assert!(gemini["contents"][1]["parts"][1].get("thoughtSignature").is_none());
        assert_eq!(gemini["contents"][0]["parts"][0]["text"], "规则");

        let mut claude = json!({ "system": [{ "text": "x", "cache_control": {} }], "messages": [{ "content": [{ "cache_control": {} }] }] });
        apply(&mut claude, &Fix::NoCache);
        assert!(!claude.to_string().contains("cache_control"));
    }
}
