//! 模型列表：把各家 `/models` 返回的五花八门的字段整理成统一的能力信息。
//! 只取接口明确给出的内容，没给的留空，界面上让用户自己填。

use super::config::Model;
use serde_json::Value;

/// 按路径取值，例如 `top_provider.context_length`。
fn at<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(value, |v, key| v.get(key)).filter(|v| !v.is_null())
}

fn number(value: &Value, paths: &[&str]) -> Option<u64> {
    paths.iter().find_map(|path| {
        let v = at(value, path)?;
        let n = v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)).or_else(|| v.as_str()?.trim().parse().ok())?;
        (n > 0).then_some(n)
    })
}

fn truthy(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Object(map) => map.get("supported").and_then(Value::as_bool),
        _ => None,
    }
}

fn flag(value: &Value, paths: &[&str]) -> Option<bool> {
    paths.iter().find_map(|path| truthy(at(value, path)?))
}

fn words(value: &Value, path: &str) -> Vec<String> {
    match at(value, path) {
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).map(str::to_lowercase).collect(),
        // text+image->text 或 text,image
        Some(Value::String(text)) => text.split(['+', ',', '|']).map(|s| s.trim().to_lowercase()).collect(),
        _ => Vec::new(),
    }
}

fn add_kind(list: &mut Vec<String>, word: &str) {
    let kind = match word {
        "text" => "text",
        "image" | "images" | "vision" | "image_url" => "image",
        "audio" | "speech" => "audio",
        "video" | "videos" => "video",
        "pdf" | "file" | "files" | "document" | "documents" => "pdf",
        _ => return,
    };
    if !list.iter().any(|v| v == kind) {
        list.push(kind.to_string());
    }
}

/// 单个模型。字段来自 OpenAI、OpenRouter、vLLM、LM Studio、Ollama、Mistral、Moonshot、Claude、Gemini 等。
pub fn parse_model(value: &Value) -> Option<Model> {
    if let Some(id) = value.as_str() {
        return Some(Model { id: id.into(), name: id.into(), ..Default::default() });
    }
    let text = |keys: &[&str]| keys.iter().find_map(|k| value.get(*k)?.as_str()).unwrap_or("").trim().to_string();
    let gemini = value.get("supportedGenerationMethods").and_then(Value::as_array);
    if gemini.is_some_and(|list| !list.iter().any(|m| m == "generateContent")) {
        return None;
    }
    let raw = text(&["id", "model", "name", "key"]);
    let id = raw.strip_prefix("models/").unwrap_or(&raw).to_string();
    if id.is_empty() {
        return None;
    }
    let mut name = text(&["display_name", "displayName", "name"]);
    if name.is_empty() || name == raw {
        name = id.clone();
    }

    let mut input = Vec::new();
    let mut output = Vec::new();
    for path in ["architecture.input_modalities", "input_modalities", "modalities.input", "supported_input_modalities", "modalities"] {
        words(value, path).iter().for_each(|w| add_kind(&mut input, w));
    }
    for path in ["architecture.output_modalities", "output_modalities", "modalities.output", "supported_output_modalities"] {
        words(value, path).iter().for_each(|w| add_kind(&mut output, w));
    }
    if let (true, Some((from, to))) = (input.is_empty(), at(value, "architecture.modality").and_then(Value::as_str).and_then(|m| m.split_once("->"))) {
        from.split('+').for_each(|w| add_kind(&mut input, w));
        to.split('+').for_each(|w| add_kind(&mut output, w));
    }
    // 能力写成列表的：["completion","vision","tools","thinking"]
    let mut features = Vec::new();
    for path in ["capabilities", "features", "supported_features", "supported_parameters"] {
        features.extend(words(value, path));
    }
    let has = |names: &[&str]| features.iter().any(|f| names.contains(&f.as_str()));
    // 能力写成开关的；明确说了不支持也算有信息
    let kinds: [(&str, &[&str]); 4] = [
        ("image", &["capabilities.image_input", "capabilities.vision", "capabilities.supports_vision", "capabilities.image", "supports_image_in", "supports_vision", "vision", "model_spec.capabilities.supportsVision"]),
        ("video", &["capabilities.video", "capabilities.video_input", "supports_video_in", "model_spec.capabilities.supportsVideoInput"]),
        ("audio", &["capabilities.audio", "capabilities.audio_input", "supports_audio_in", "model_spec.capabilities.supportsAudioInput"]),
        ("pdf", &["capabilities.pdf_input", "capabilities.document", "supports_pdf"]),
    ];
    let mut known = has(&["vision", "image"]) || value.get("type").and_then(Value::as_str) == Some("vlm");
    if known {
        add_kind(&mut input, "image");
    }
    for (kind, paths) in kinds {
        if let Some(yes) = flag(value, paths) {
            known = true;
            if yes {
                add_kind(&mut input, kind);
            }
        }
    }
    if (known || !input.is_empty()) && !input.iter().any(|v| v == "text") {
        input.insert(0, "text".into());
    }

    let tools = flag(value, &[
        "capabilities.function_calling", "capabilities.tool_calling", "capabilities.tool_use", "capabilities.tools",
        "capabilities.trained_for_tool_use", "supports_tools", "supports_function_calling", "supports_tool_calling",
        "model_spec.capabilities.supportsFunctionCalling",
    ])
    .or_else(|| has(&["tools", "tool_use", "tool_calling", "function_calling", "function-calling"]).then_some(true))
    // 列了支持的参数却没有 tools，才能说明不支持
    .or_else(|| (value.get("supported_parameters").and_then(Value::as_array).is_some_and(|l| !l.is_empty())).then_some(false));

    let mut efforts = Vec::new();
    for level in ["none", "minimal", "low", "medium", "high", "xhigh", "max"] {
        let named = ["capabilities.effort", "capabilities.reasoning_effort"].iter().any(|p| flag(value, &[&format!("{p}.{level}")]) == Some(true));
        let listed = ["reasoning.supported_efforts", "supported_reasoning_efforts", "reasoning_efforts", "supported_reasoning_levels"]
            .iter()
            .any(|p| words(value, p).iter().any(|w| w == level));
        if named || listed {
            efforts.push(level.to_string());
        }
    }
    let mut thinking: Vec<String> = ["adaptive", "enabled", "disabled", "between_tools"]
        .iter()
        .filter(|t| flag(value, &[&format!("capabilities.thinking.types.{t}")]) == Some(true))
        .map(|t| t.to_string())
        .collect();
    let thinks = flag(value, &["thinking", "supports_reasoning", "supports_thinking", "capabilities.reasoning", "capabilities.thinking", "model_spec.capabilities.supportsReasoning"])
        .or_else(|| has(&["thinking", "reasoning"]).then_some(true));
    if thinking.is_empty() && thinks == Some(true) {
        thinking.push("yes".into());
    }

    Some(Model {
        id,
        name,
        context: number(value, &[
            "context_length", "contextLength", "context_window", "contextWindow", "max_context_length", "max_context_tokens",
            "context_size", "max_model_len", "max_input_tokens", "inputTokenLimit", "input_token_limit", "context_tokens",
            "top_provider.context_length", "limits.context", "limits.max_context_tokens", "limits.max_input_tokens", "limit.context",
            "model_spec.availableContextTokens", "meta.n_ctx", "meta.n_ctx_train", "n_ctx",
        ]),
        max_output: number(value, &[
            "max_output_tokens", "maxOutputTokens", "max_completion_tokens", "outputTokenLimit", "output_token_limit", "max_output_length",
            "top_provider.max_completion_tokens", "limits.output", "limits.max_output_tokens", "limit.output",
            "model_spec.maxCompletionTokens", "max_tokens",
        ]),
        input,
        output,
        tools,
        efforts,
        thinking,
        ..Default::default()
    })
}

/// 一页模型列表。各家分别放在 `data`、`models` 里，或者直接就是数组。
pub fn parse_list(value: &Value) -> Vec<Model> {
    let list = ["data", "models", "result"].iter().find_map(|k| value.get(*k)?.as_array()).or_else(|| value.as_array());
    let mut out: Vec<Model> = Vec::new();
    for model in list.into_iter().flatten().filter_map(parse_model) {
        if !out.iter().any(|m| m.id == model.id) {
            out.push(model);
        }
    }
    out
}

/// 用另一份信息补上缺的字段（本地服务的详细接口），已有的不动。
pub fn fill(model: &mut Model, more: Model) {
    model.context = model.context.or(more.context);
    model.max_output = model.max_output.or(more.max_output);
    model.tools = model.tools.or(more.tools);
    if model.input.is_empty() {
        model.input = more.input;
    }
    if model.output.is_empty() {
        model.output = more.output;
    }
    if model.thinking.is_empty() {
        model.thinking = more.thinking;
    }
}

/// Ollama `/api/show`：能力是字符串列表，上下文长度在 `model_info["<架构>.context_length"]`。
pub fn parse_ollama_show(value: &Value) -> Model {
    let caps = words(value, "capabilities");
    let has = |name: &str| caps.iter().any(|c| c == name);
    let context = value.get("model_info").and_then(Value::as_object).and_then(|info| {
        info.iter().find(|(k, _)| k.ends_with(".context_length")).and_then(|(_, v)| v.as_u64())
    });
    let mut model = Model { context, ..Default::default() };
    if !caps.is_empty() {
        model.input = vec!["text".into()];
        if has("vision") {
            model.input.push("image".into());
        }
        if has("audio") {
            model.input.push("audio".into());
        }
        model.tools = Some(has("tools"));
        if has("thinking") {
            model.thinking = vec!["yes".into()];
        }
    }
    model
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn one(value: Value) -> Model {
        parse_model(&value).expect("应能解析")
    }

    #[test]
    fn reads_capabilities_from_every_vendor_shape() {
        let claude = one(json!({
            "id": "claude-x", "display_name": "Claude X", "type": "model", "max_input_tokens": 1000000, "max_tokens": 128000,
            "capabilities": {
                "image_input": { "supported": true }, "pdf_input": { "supported": true },
                "effort": { "supported": true, "low": { "supported": true }, "high": { "supported": true }, "xhigh": null, "max": { "supported": false } },
                "thinking": { "supported": true, "types": { "adaptive": { "supported": true }, "enabled": { "supported": false }, "disabled": { "supported": false } } },
            },
        }));
        assert_eq!((claude.name.as_str(), claude.context, claude.max_output), ("Claude X", Some(1_000_000), Some(128_000)));
        assert_eq!(claude.input, ["text", "image", "pdf"]);
        assert_eq!(claude.efforts, ["low", "high"]);
        assert_eq!(claude.thinking, ["adaptive"]);

        let gemini = one(json!({
            "name": "models/gemini-x", "displayName": "Gemini X", "inputTokenLimit": 1048576, "outputTokenLimit": 65536,
            "supportedGenerationMethods": ["generateContent", "countTokens"], "thinking": true,
        }));
        assert_eq!((gemini.id.as_str(), gemini.context, gemini.max_output), ("gemini-x", Some(1_048_576), Some(65_536)));
        assert!(gemini.input.is_empty(), "接口没给模态就留空，不猜");
        assert_eq!(gemini.thinking, ["yes"]);
        assert!(parse_model(&json!({ "name": "models/embed", "supportedGenerationMethods": ["embedContent"] })).is_none());

        let router = one(json!({
            "id": "a/b", "name": "B", "context_length": 200000,
            "architecture": { "input_modalities": ["text", "image", "file"], "output_modalities": ["text"] },
            "top_provider": { "max_completion_tokens": 32000 }, "supported_parameters": ["tools", "reasoning"],
        }));
        assert_eq!(router.input, ["text", "image", "pdf"]);
        assert_eq!((router.tools, router.max_output), (Some(true), Some(32_000)));
        assert_eq!(one(json!({ "id": "x", "supported_parameters": ["temperature"] })).tools, Some(false));

        // vLLM、Moonshot、Mistral、LM Studio
        assert_eq!(one(json!({ "id": "q", "max_model_len": "32768" })).context, Some(32_768));
        let kimi = one(json!({ "id": "k", "context_length": 262144, "supports_image_in": true, "supports_video_in": false, "supports_reasoning": true }));
        assert_eq!((kimi.input, kimi.thinking), (vec!["text".to_string(), "image".into()], vec!["yes".to_string()]));
        let mistral = one(json!({ "id": "m", "max_context_length": 131072, "capabilities": { "function_calling": true, "vision": false } }));
        assert_eq!((mistral.tools, mistral.input), (Some(true), vec!["text".to_string()]));
        let lm = one(json!({ "id": "l", "type": "vlm", "max_context_length": 8192, "capabilities": ["tool_use"] }));
        assert_eq!((lm.tools, lm.input.len()), (Some(true), 2));

        // OpenAI 官方只给 ID
        let plain = one(json!({ "id": "gpt", "object": "model", "owned_by": "x" }));
        assert_eq!(plain, Model { id: "gpt".into(), name: "gpt".into(), ..Default::default() });
    }

    #[test]
    fn lists_come_in_three_wrappers_and_drop_duplicates() {
        assert_eq!(parse_list(&json!({ "data": [{ "id": "a" }, { "id": "a" }, {}] })).len(), 1);
        assert_eq!(parse_list(&json!({ "models": [{ "name": "models/b" }] }))[0].id, "b");
        assert_eq!(parse_list(&json!(["c", { "id": "d" }])).len(), 2);
        assert!(parse_list(&json!({ "error": "x" })).is_empty());
    }

    #[test]
    fn ollama_details_fill_the_gaps() {
        let show = parse_ollama_show(&json!({
            "capabilities": ["completion", "vision", "tools"], "model_info": { "general.architecture": "qwen", "qwen.context_length": 40960 },
        }));
        let mut model = Model { id: "q".into(), max_output: Some(5), ..Default::default() };
        fill(&mut model, show);
        assert_eq!((model.context, model.max_output, model.tools), (Some(40_960), Some(5), Some(true)));
        assert_eq!(model.input, ["text", "image"]);
    }
}
