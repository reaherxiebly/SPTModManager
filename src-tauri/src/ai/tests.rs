//! 用本机模拟服务器把四种格式完整跑一遍：地址和认证回退、参数调整、工具调用往返、取消。

use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};

struct Got {
    line: String,
    headers: String,
    body: Value,
}

impl Got {
    fn path(&self) -> &str {
        self.line.split(' ').nth(1).unwrap_or("")
    }
}

type Log = Arc<Mutex<Vec<Got>>>;

fn read_request(stream: &TcpStream) -> Option<Got> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok().filter(|n| *n > 0)?;
    let (mut headers, mut length) = (String::new(), 0usize);
    loop {
        let mut h = String::new();
        reader.read_line(&mut h).ok()?;
        if h.trim().is_empty() {
            break;
        }
        let lower = h.to_lowercase();
        if let Some(n) = lower.strip_prefix("content-length:") {
            length = n.trim().parse().unwrap_or(0);
        }
        // 认证头的值要保留大小写
        headers.push_str(&h);
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Got { line: line.trim().into(), headers, body: serde_json::from_slice(&body).unwrap_or(Value::Null) })
}

/// 启动模拟服务器；`reply` 返回（状态行附加头，正文），正文以 `HANG` 结尾表示不断开。
fn serve(reply: impl Fn(&Got) -> (u16, String) + Send + 'static) -> (String, Log) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let log: Log = Default::default();
    let seen = log.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let Some(got) = read_request(&stream) else { continue };
            let (status, body) = reply(&got);
            lock(&seen).push(got);
            let mut stream = stream;
            let kind = if body.starts_with("data:") || body.starts_with("event:") { "text/event-stream" } else { "application/json" };
            if let Some(place) = body.strip_prefix("LOCATION ") {
                let _ = write!(stream, "HTTP/1.1 {status} X\r\nlocation: {place}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                continue;
            }
            let hang = body.ends_with("HANG");
            let body = body.trim_end_matches("HANG");
            let _ = write!(stream, "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\nconnection: close\r\n\r\n{body}");
            let _ = stream.flush();
            if hang {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(20));
                    drop(stream);
                });
            }
        }
    });
    (base, log)
}

fn sse(events: &[Value]) -> String {
    events.iter().map(|e| format!("data: {e}\n\n")).collect()
}

fn tools() -> Vec<Tool> {
    serde_json::from_value(json!([
        { "name": "find", "description": "找模组", "parameters": { "type": "object", "properties": { "q": { "type": "string" } }, "required": ["q"] } },
        { "name": "state", "description": "看状态" },
    ]))
    .unwrap()
}

fn messages(value: Value) -> Vec<Msg> {
    serde_json::from_value(value).unwrap()
}

/// 跑两步：第一步要求调用工具，第二步带上结果得到回答。返回两步的结果和过程。
async fn two_steps(format: Format, base: &str, model: Model, effort: &str) -> (Turn, Turn, Vec<Event>) {
    let endpoint = Endpoint::new(&NetSettings::default(), format, base, "sk-secret-KEY-0001".into()).unwrap();
    let tag = format!("{format:?}:{base}");
    let mut events = Vec::new();
    let ask = json!({ "role": "user", "parts": [{ "type": "text", "text": "找 SAIN" }, { "type": "media", "kind": "image", "mime": "image/png", "name": "a.png", "data": "QUJD" }] });
    let first_messages = messages(json!([ask]));
    let tools = tools();
    let mut req = Req { model: &model, effort, system: "规则", messages: &first_messages, tools: &tools, web: false, tag: &tag, memo: &tag };
    let first = run_turn(&endpoint, &req, &mut |e| events.push(e)).await.unwrap();
    assert_eq!(first.stop, "tools");
    let call = &first.calls[0];
    let second_messages = messages(json!([
        ask,
        { "role": "assistant", "text": first.text, "calls": first.calls, "raw": first.raw },
        { "role": "tool", "results": [{ "id": call.id, "name": call.name, "content": "找到 1 个" }] },
    ]));
    req.messages = &second_messages;
    let second = run_turn(&endpoint, &req, &mut |e| events.push(e)).await.unwrap();
    assert_eq!((second.text.as_str(), second.stop.as_str()), ("好了", "end"));
    (first, second, events)
}

#[tokio::test]
async fn openai_compatible_full_round() {
    let (base, log) = serve(|got| {
        if got.path().starts_with("/v1/") {
            return (404, "{\"detail\":\"Not Found\"}".into());
        }
        if got.body.get("stream_options").is_some() {
            return (400, json!({ "error": { "message": "Unrecognized request argument supplied: stream_options" } }).to_string());
        }
        if got.body["reasoning_effort"] == "max" {
            return (400, json!({ "error": { "message": "reasoning_effort must be one of 'low', 'medium', 'high'" } }).to_string());
        }
        if got.body["messages"].as_array().unwrap().len() > 2 {
            return (200, sse(&[json!({ "choices": [{ "delta": { "content": "好" } }] }), json!({ "choices": [{ "delta": { "content": "了" }, "finish_reason": "stop" }] })]) + "data: [DONE]\n\n");
        }
        (200, sse(&[
            json!({ "choices": [{ "delta": { "role": "assistant", "content": "", "reasoning_content": "先找" } }] }),
            json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "id": "c1", "type": "function", "function": { "name": "find", "arguments": "{\"q\":" }, "extra_content": { "sig": 1 } }] } }] }),
            json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "function": { "arguments": "\"SAIN\"}" } }] } }] }),
            json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "id": "c2", "function": { "name": "state", "arguments": "" } }] } }] }),
            json!({ "choices": [{ "delta": {}, "finish_reason": "tool_calls" }] }),
            json!({ "choices": [], "usage": { "prompt_tokens": 10, "completion_tokens": 5, "prompt_tokens_details": { "cached_tokens": 4 } } }),
        ]))
    });
    let model = Model { id: "m".into(), input: vec!["text".into(), "image".into()], ..Default::default() };
    let (first, _, events) = two_steps(Format::Openai, &base, model, "max").await;
    assert_eq!(first.calls[0].args, json!({ "q": "SAIN" }));
    assert_eq!((first.calls.len(), first.calls[1].name.as_str(), &first.calls[1].args), (2, "state", &json!({})), "没有正确编号的第二个调用也要认出来");
    assert_eq!(first.thinking, "先找");
    assert_eq!(first.usage, Some(types::Usage { input: 10, output: 5, cached: 4, reasoning: 0 }));
    assert!(events.contains(&Event::Tool { name: "find".into() }));
    assert_eq!(events.iter().filter(|e| matches!(e, Event::Note { .. })).count(), 1, "只有影响效果的调整才告诉用户");

    let log = lock(&log);
    let last = log.last().unwrap();
    assert_eq!(last.path(), "/chat/completions", "没有 /v1 时换到原地址，并记住");
    assert!(last.headers.contains("Bearer sk-secret-KEY-0001"));
    assert_eq!(last.body["reasoning_effort"], "high");
    let sent = last.body["messages"].as_array().unwrap();
    assert_eq!(sent[1]["content"][1]["image_url"]["url"], "data:image/png;base64,QUJD");
    assert_eq!(sent[2]["reasoning_content"], "先找", "调用工具时要带回思考内容");
    assert_eq!(sent[2]["tool_calls"][0]["extra_content"]["sig"], 1, "不认识的字段原样带回");
    assert_eq!(sent[2]["tool_calls"][0]["function"]["arguments"], "{\"q\":\"SAIN\"}");
    assert_eq!(sent[3], json!({ "role": "tool", "tool_call_id": "c1", "content": "找到 1 个" }));
    // 第二步直接用摸清的参数，不再碰壁：404、去掉 stream_options、换强度、成功，再加一次
    assert_eq!(log.len(), 5);
}

#[tokio::test]
async fn responses_full_round() {
    let (base, log) = serve(|got| {
        if got.body["input"].as_array().unwrap().len() > 1 {
            return (200, sse(&[
                json!({ "type": "response.output_text.delta", "delta": "好了" }),
                json!({ "type": "response.output_item.done", "item": { "type": "message", "id": "msg_2", "content": [{ "type": "output_text", "text": "好了" }] } }),
                json!({ "type": "response.completed", "response": { "usage": { "input_tokens": 9, "output_tokens": 3, "output_tokens_details": { "reasoning_tokens": 1 } } } }),
            ]));
        }
        (200, sse(&[
            json!({ "type": "response.reasoning_summary_text.delta", "delta": "想" }),
            json!({ "type": "response.output_item.done", "item": { "type": "reasoning", "id": "rs_1", "encrypted_content": "ENC", "summary": [] } }),
            json!({ "type": "response.output_item.done", "item": { "type": "reasoning", "id": "rs_2", "summary": [] } }),
            json!({ "type": "response.output_item.added", "item": { "type": "function_call", "name": "find" } }),
            json!({ "type": "response.output_item.done", "item": { "type": "function_call", "id": "fc_1", "call_id": "c1", "name": "find", "arguments": "{\"q\":\"SAIN\"}", "status": "completed" } }),
            json!({ "type": "response.completed", "response": { "usage": { "input_tokens": 1, "output_tokens": 1 }, "output": [] } }),
        ]))
    });
    let model = Model { id: "m".into(), input: vec!["text".into(), "image".into()], ..Default::default() };
    let (first, second, _) = two_steps(Format::Responses, &format!("{base}/v1"), model, "high").await;
    assert_eq!(first.thinking, "想");
    assert_eq!(second.usage.unwrap().reasoning, 1);
    let log = lock(&log);
    let sent = &log[1].body;
    assert_eq!((log[1].path(), &sent["store"], &sent["instructions"]), ("/v1/responses", &json!(false), &json!("规则")));
    assert_eq!(sent["reasoning"], json!({ "effort": "high", "summary": "auto" }));
    let input = sent["input"].as_array().unwrap();
    assert_eq!(input[1]["encrypted_content"], "ENC");
    assert_eq!(input[2], json!({ "type": "function_call", "call_id": "c1", "name": "find", "arguments": "{\"q\":\"SAIN\"}" }), "没有加密内容的推理项和服务器端 id 都不带");
    assert_eq!(input[3], json!({ "type": "function_call_output", "call_id": "c1", "output": "找到 1 个" }));
}

#[tokio::test]
async fn claude_full_round() {
    let (base, log) = serve(|got| {
        if !got.headers.contains("Bearer ") {
            return (401, json!({ "type": "error", "error": { "type": "authentication_error", "message": "missing token" } }).to_string());
        }
        if got.body["messages"].as_array().unwrap().len() > 1 {
            return (200, json!({ "type": "message", "content": [{ "type": "text", "text": "好了" }], "stop_reason": "end_turn", "usage": { "input_tokens": 2, "output_tokens": 1 } }).to_string());
        }
        (200, sse(&[
            json!({ "type": "message_start", "message": { "usage": { "input_tokens": 5, "cache_read_input_tokens": 100, "output_tokens": 1 } } }),
            json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "thinking", "thinking": "", "signature": "" } }),
            json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "thinking_delta", "thinking": "想" } }),
            json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "signature_delta", "signature": "SIG" } }),
            json!({ "type": "content_block_stop", "index": 0 }),
            json!({ "type": "content_block_start", "index": 1, "content_block": { "type": "tool_use", "id": "t1", "name": "find", "input": {} } }),
            json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "input_json_delta", "partial_json": "{\"q\":\"SA" } }),
            json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "input_json_delta", "partial_json": "IN\"}" } }),
            json!({ "type": "message_delta", "delta": { "stop_reason": "tool_use" }, "usage": { "output_tokens": 20 } }),
            json!({ "type": "message_stop" }),
        ]))
    });
    let model = Model { id: "c".into(), max_output: Some(64_000), input: vec!["text".into(), "image".into()], ..Default::default() };
    let (first, _, _) = two_steps(Format::Claude, &base, model, "high").await;
    let usage = first.usage.unwrap();
    assert_eq!((usage.input, usage.cached, usage.output), (105, 100, 20));
    let log = lock(&log);
    assert!(log[0].headers.to_lowercase().contains("x-api-key: sk-secret") && log[0].headers.contains("2023-06-01"));
    assert_eq!(log.len(), 3, "换成 Bearer 之后就一直用");
    let sent = &log[2].body;
    assert_eq!(sent["thinking"]["type"], "adaptive");
    assert_eq!(sent["output_config"]["effort"], "high");
    assert_eq!(sent["max_tokens"], 32_000, "不是用户自己填的上限，不直接用到顶");
    let list = sent["messages"].as_array().unwrap();
    assert_eq!(list[1]["content"][0], json!({ "type": "thinking", "thinking": "想", "signature": "SIG" }), "思考块原样带回");
    assert_eq!(list[1]["content"][1]["input"], json!({ "q": "SAIN" }));
    assert_eq!(list[2]["content"][0]["tool_use_id"], "t1");
    assert_eq!(list[0]["content"][1]["source"]["media_type"], "image/png");
}

/// 服务商自带的联网搜索：搜索过程不算工具调用，几段文字接在一起；不支持时去掉搜索再试，只记在带搜索的请求上。
#[tokio::test]
async fn web_search_runs_on_the_provider_and_steps_down_when_refused() {
    let (base, log) = serve(|got| {
        if got.body["model"] == "old" && got.body.get("tools").is_some() {
            return (400, json!({ "type": "error", "error": { "type": "invalid_request_error", "message": "'old' does not support web search" } }).to_string());
        }
        (200, sse(&[
            json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
            json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": "先查一下。" } }),
            json!({ "type": "content_block_start", "index": 1, "content_block": { "type": "server_tool_use", "id": "s1", "name": "web_search", "input": {} } }),
            json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "input_json_delta", "partial_json": "{\"query\":\"SAIN\"}" } }),
            json!({ "type": "content_block_start", "index": 2, "content_block": { "type": "web_search_tool_result", "tool_use_id": "s1", "content": { "type": "web_search_tool_result_error", "error_code": "unavailable" } } }),
            json!({ "type": "content_block_start", "index": 3, "content_block": { "type": "text", "text": "" } }),
            json!({ "type": "content_block_delta", "index": 3, "delta": { "type": "text_delta", "text": "{\"zh\":" } }),
            json!({ "type": "content_block_start", "index": 4, "content_block": { "type": "text", "text": "" } }),
            json!({ "type": "content_block_delta", "index": 4, "delta": { "type": "text_delta", "text": "\"AI 战斗\"}" } }),
            json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": 20 } }),
            json!({ "type": "message_stop" }),
        ]))
    });
    let endpoint = Endpoint::new(&NetSettings::default(), Format::Claude, &base, "sk-secret-KEY-0001".into()).unwrap();
    let list = messages(json!([{ "role": "user", "parts": [{ "type": "text", "text": "起名" }] }]));
    for (id, sent, note) in [("new", 1, false), ("old", 2, true)] {
        let model = Model { id: id.into(), ..Default::default() };
        let memo = format!("{base}:{id}|web");
        let req = Req { model: &model, effort: "", system: "", messages: &list, tools: &[], web: true, tag: &base, memo: &memo };
        let mut notes = 0;
        let turn = run_turn(&endpoint, &req, &mut |e| notes += matches!(e, Event::Note { .. }) as usize).await.unwrap();
        assert_eq!((turn.text.as_str(), turn.calls.len(), turn.stop.as_str()), ("先查一下。{\"zh\":\"AI 战斗\"}", 0, "end"));
        assert_eq!(notes > 0, note);
        let log = lock(&log);
        let mine: Vec<&Got> = log.iter().filter(|g| g.body["model"] == id).collect();
        assert_eq!(mine.len(), sent);
        assert_eq!(mine[0].body["tools"][0]["type"], "web_search_20250305");
        assert_eq!(mine[sent - 1].body.get("tools").is_some(), !note);
    }
}

#[tokio::test]
async fn gemini_full_round() {
    let (base, log) = serve(|got| {
        if got.body["contents"].as_array().unwrap().len() > 1 {
            return (200, sse(&[json!({ "candidates": [{ "content": { "parts": [{ "text": "好了" }] }, "finishReason": "STOP" }] })]));
        }
        (200, sse(&[
            json!({ "candidates": [{ "content": { "role": "model", "parts": [{ "text": "想", "thought": true }] } }] }),
            json!({ "candidates": [{ "content": { "parts": [{ "functionCall": { "name": "find", "args": { "q": "SAIN" } }, "thoughtSignature": "SIG" }] }, "finishReason": "STOP" }],
                    "usageMetadata": { "promptTokenCount": 7, "candidatesTokenCount": 2, "thoughtsTokenCount": 3 } }),
        ]))
    });
    let model = Model { id: "gemini-9".into(), input: vec!["text".into(), "image".into()], ..Default::default() };
    let (first, _, _) = two_steps(Format::Gemini, &base, model, "low").await;
    assert_eq!((first.thinking.as_str(), first.usage.unwrap().output), ("想", 5));
    let log = lock(&log);
    assert_eq!(log[0].path(), "/v1beta/models/gemini-9:streamGenerateContent?alt=sse");
    assert!(!log[0].line.contains("sk-secret") && log[0].headers.to_lowercase().contains("x-goog-api-key"), "Key 不放在网址里");
    let sent = &log[1].body;
    assert_eq!(sent["generationConfig"]["thinkingConfig"]["thinkingLevel"], "low");
    assert!(sent["tools"][0]["functionDeclarations"][1].get("parameters").is_none(), "没有参数的工具不写空 schema");
    let contents = sent["contents"].as_array().unwrap();
    assert_eq!(contents[1]["parts"], json!([{ "functionCall": { "name": "find", "args": { "q": "SAIN" } }, "thoughtSignature": "SIG" }]));
    assert_eq!(contents[2]["parts"][0]["functionResponse"], json!({ "name": "find", "response": { "result": "找到 1 个" } }));
}

#[tokio::test]
async fn model_lists_are_paged_and_local_servers_enriched() {
    let root = std::env::temp_dir().join(format!("spt-ai-models-{}", crate::util::uid()));
    let paths = Paths::new(root.clone(), root.join("data"));
    let net = NetSettings::default();
    let (claude, _) = serve(|got| {
        let page = if got.path().contains("after_id=a") {
            json!({ "data": [{ "id": "b", "max_input_tokens": 200000 }], "has_more": false, "last_id": "b" })
        } else {
            json!({ "data": [{ "id": "a" }], "has_more": true, "last_id": "a" })
        };
        (200, page.to_string())
    });
    let list = models(&paths, &net, &json!({ "format": "claude", "baseUrl": claude })).await.unwrap();
    assert_eq!((list["models"].as_array().unwrap().len(), &list["models"][1]["context"]), (2, &json!(200000)));

    let (ollama, _) = serve(|got| match got.path() {
        "/v1/models" => (200, json!({ "object": "list", "data": [{ "id": "qwen" }] }).to_string()),
        "/api/version" => (200, "{\"version\":\"1\"}".into()),
        "/api/show" => (200, json!({ "capabilities": ["completion", "tools"], "model_info": { "q.context_length": 32768 } }).to_string()),
        _ => (404, "{}".into()),
    });
    let list = models(&paths, &net, &json!({ "format": "openai", "baseUrl": ollama })).await.unwrap();
    assert_eq!((&list["models"][0]["context"], &list["models"][0]["tools"]), (&json!(32768), &json!(true)));

    // 测试连接：不支持工具时仍算通过，但要说明
    let (plain, _) = serve(|got| {
        if got.body.get("tools").is_some() {
            return (400, json!({ "error": "this model does not support tools" }).to_string());
        }
        (200, json!({ "choices": [{ "message": { "content": "<think>x</think>OK" }, "finish_reason": "stop" }] }).to_string())
    });
    let ok = test(&paths, &net, &json!({ "format": "openai", "baseUrl": plain, "model": { "id": "m" } })).await.unwrap();
    assert_eq!((&ok["reply"], &ok["tools"]), (&json!("OK"), &json!(false)));
}

#[tokio::test]
async fn failures_never_leak_the_key_and_never_follow_other_hosts() {
    let key = "sk-secret-KEY-0001";
    let model = Model { id: "m".into(), ..Default::default() };
    let list = messages(json!([{ "role": "user", "parts": [{ "type": "text", "text": "hi" }] }]));
    let run = |base: String| {
        let (model, list) = (&model, &list);
        async move {
            let endpoint = Endpoint::new(&NetSettings::default(), Format::Openai, &base, key.into()).unwrap();
            let req = Req { model, effort: "", system: "", messages: list, tools: &[], web: false, tag: &base, memo: &base };
            run_turn(&endpoint, &req, &mut |_| {}).await.unwrap_err()
        }
    };
    let (bad, _) = serve(move |_| (401, json!({ "error": { "message": format!("Incorrect API key provided: {key}") } }).to_string()));
    let failure = run(format!("{bad}/v1")).await;
    assert!(failure.shown.contains("API Key 不对") && failure.shown.contains("***") && !failure.shown.contains(key), "{}", failure.shown);

    let (away, _) = serve(|_| (307, "LOCATION http://localhost:9/v1/chat/completions".into()));
    let failure = run(format!("{away}/v1")).await;
    assert!(failure.shown.contains("另一个网站"), "{}", failure.shown);

    // 流里返回的错误也要报出来
    let (broken, _) = serve(|_| (200, sse(&[json!({ "error": { "message": "model overloaded, bad input" } })])));
    assert!(run(format!("{broken}/v1")).await.shown.contains("bad input"));
}

#[tokio::test]
async fn chat_needs_to_be_enabled_and_can_be_stopped() {
    let root = std::env::temp_dir().join(format!("spt-ai-chat-{}", crate::util::uid()));
    let paths = Paths::new(root.clone(), root.join("data"));
    let net = NetSettings::default();
    let (base, log) = serve(|_| (200, sse(&[json!({ "choices": [{ "delta": { "content": "说到一半" } }] })]) + "HANG"));
    let saved = config::save_provider(&paths, &json!({ "name": "本地", "format": "openai", "baseUrl": base, "models": [{ "id": "m", "input": ["text"] }] })).await.unwrap();
    let body = || serde_json::from_value::<ChatBody>(json!({
        "runId": "r1", "provider": saved["saved"], "model": "m", "system": "s",
        "messages": [
            { "role": "user", "parts": [{ "type": "text", "text": "看 C:\\Users\\Someone\\a.log" }, { "type": "media", "kind": "image", "mime": "image/png", "name": "图.png", "data": "QUJD" }] },
        ],
    })).unwrap();
    let off = chat(&paths, &net, body(), &mut |_| {}).await.unwrap_err();
    assert!(off.error.contains("没有启用"));
    config::save(&paths, &json!({ "enabled": true })).await.unwrap();
    let turn = tokio::time::timeout(Duration::from_secs(10), chat(&paths, &net, body(), &mut |event| {
        if matches!(event, Event::Text { .. }) {
            cancel("r1");
        }
    }))
    .await
    .expect("取消后要马上返回")
    .unwrap();
    assert_eq!((turn.stop.as_str(), turn.text.as_str()), ("cancel", "说到一半"));
    assert!(!lock(&RUNS).contains_key("r1"));
    let sent = lock(&log).last().unwrap().body.to_string();
    assert!(!sent.contains("Someone") && sent.contains("<USER>"), "Windows 用户名不发出去");
    assert!(sent.contains("图.png：当前模型不能接收") && !sent.contains("QUJD"));
    std::fs::remove_dir_all(&root).unwrap();
}

fn history() -> Vec<Msg> {
    messages(json!([
        { "role": "user", "parts": [{ "type": "text", "text": "第一句" }] },
        { "role": "user", "parts": [{ "type": "text", "text": "第二句" }, { "type": "text", "text": "（附件 a.png：内容没有保留）" }] },
        { "role": "assistant", "text": "好", "calls": [{ "id": "functions.find:0", "name": "find", "args": { "q": "x" } }], "raw": { "tag": "别家", "items": {} } },
        { "role": "tool", "results": [{ "id": "functions.find:0", "name": "find", "content": "1 个" }] },
        { "role": "assistant", "text": "", "calls": [{ "id": "functions.find:0", "name": "find", "args": {} }] },
        { "role": "tool", "results": [{ "id": "functions.find:0", "name": "find", "content": "2 个" }] },
    ]))
}

/// 换了模型以后，别家的调用编号、连着的两条用户消息都要改写成新格式能接受的样子
#[test]
fn history_from_another_model_is_rewritten() {
    let (model, list, tools) = (Model { id: "m".into(), ..Default::default() }, history(), tools());
    let req = Req { model: &model, effort: "", system: "", messages: &list, tools: &tools, web: false, tag: "t", memo: "t" };

    let claude = build(Format::Claude, &req, &[]);
    let sent = claude["messages"].as_array().unwrap();
    let ids: Vec<&str> = [1, 3].iter().map(|i| sent[*i]["content"].as_array().unwrap().last().unwrap()["id"].as_str().unwrap()).collect();
    assert!(ids.iter().all(|id| id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')), "{ids:?}");
    assert_ne!(ids[0], ids[1], "别家重复使用的编号要分开");
    assert_eq!([&sent[2]["content"][0]["tool_use_id"], &sent[4]["content"][0]["tool_use_id"]], [ids[0], ids[1]], "结果要和调用对得上");

    let chat = build(Format::Openai, &req, &[]);
    assert_eq!(chat["messages"][0], json!({ "role": "user", "content": "第一句\n第二句\n（附件 a.png：内容没有保留）" }), "连着的用户消息合成一条，只有文字时用字符串");
    assert_eq!(chat["messages"][1]["role"], "assistant");

    let gemini = build(Format::Gemini, &req, &[]);
    assert!(!gemini.to_string().contains("functions.find:0"), "调用没带编号，结果也不能带");
}

#[tokio::test]
async fn broken_arguments_and_dropped_connections_do_not_poison_the_chat() {
    let (base, log) = serve(|got| {
        if got.body["messages"].as_array().unwrap().len() > 1 {
            return (200, sse(&[json!({ "choices": [{ "delta": { "content": "说到一" } }] })])); // 没有结束标记就断开
        }
        (200, sse(&[json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "id": "c1", "function": { "name": "find", "arguments": "{\"q\":" } }] }, "finish_reason": "length" }] })]))
    });
    let base = format!("{base}/v1");
    let endpoint = Endpoint::new(&NetSettings::default(), Format::Openai, &base, String::new()).unwrap();
    let model = Model { id: "m".into(), ..Default::default() };
    let tools = tools();
    let ask = json!({ "role": "user", "parts": [{ "type": "text", "text": "找" }] });
    let list = messages(json!([ask]));
    let mut req = Req { model: &model, effort: "", system: "", messages: &list, tools: &tools, web: false, tag: &base, memo: &base };
    let first = run_turn(&endpoint, &req, &mut |_| {}).await.unwrap();
    assert_eq!(first.calls[0].args, json!({ "__invalid": "{\"q\":" }));
    let list = messages(json!([ask, { "role": "assistant", "calls": first.calls, "raw": first.raw }, { "role": "tool", "results": [{ "id": "c1", "name": "find", "content": "参数不对" }] }]));
    req.messages = &list;
    let second = run_turn(&endpoint, &req, &mut |_| {}).await.unwrap();
    assert!(second.cut && second.text == "说到一", "连接提前断开要标出来");
    let sent = lock(&log).last().unwrap().body["messages"][1]["tool_calls"][0]["function"]["arguments"].as_str().unwrap().to_string();
    assert!(serde_json::from_str::<Value>(&sent).unwrap().is_object(), "带回去的参数必须是合法的 JSON: {sent}");
}

#[tokio::test]
async fn the_first_refusal_is_the_one_shown() {
    let (base, _) = serve(|got| {
        if got.headers.contains("Bearer ") {
            return (401, json!({ "error": { "message": "Expected OAuth 2 access token" } }).to_string());
        }
        (403, json!({ "error": { "message": "API has not been used in project" } }).to_string())
    });
    let endpoint = Endpoint::new(&NetSettings::default(), Format::Gemini, &base, "key-0123456789".into()).unwrap();
    let failure = endpoint.json("/models").await.unwrap_err();
    assert!(failure.status == 403 && failure.shown.contains("has not been used"), "{}", failure.shown);
}

#[tokio::test]
async fn a_stop_that_arrives_first_still_counts() {
    let root = std::env::temp_dir().join(format!("spt-ai-stop-{}", crate::util::uid()));
    let paths = Paths::new(root.clone(), root.join("data"));
    let (base, log) = serve(|_| (200, sse(&[json!({ "choices": [{ "delta": { "content": "很长" } }] })]) + "HANG"));
    let saved = config::save_provider(&paths, &json!({ "name": "本地", "format": "openai", "baseUrl": base, "models": [{ "id": "m" }] })).await.unwrap();
    config::save(&paths, &json!({ "enabled": true })).await.unwrap();
    let body = serde_json::from_value(json!({ "runId": "early", "provider": saved["saved"], "model": "m", "messages": [{ "role": "user", "parts": [{ "type": "text", "text": "x" }] }] })).unwrap();
    cancel("early");
    let turn = tokio::time::timeout(Duration::from_secs(5), chat(&paths, &NetSettings::default(), body, &mut |_| {})).await.expect("先到的停止不能丢").unwrap();
    assert_eq!((turn.stop.as_str(), turn.text.as_str()), ("cancel", ""));
    assert!(!lock(&RUNS).contains_key("early") && lock(&log).len() <= 1);
    std::fs::remove_dir_all(&root).unwrap();
}

/// 建一个启用了 AI 的数据目录，返回服务编号。
async fn ready(tag: &str, format: &str, base: &str) -> (std::path::PathBuf, Paths, String) {
    let root = std::env::temp_dir().join(format!("spt-ai-{tag}-{}", crate::util::uid()));
    let paths = Paths::new(root.clone(), root.join("data"));
    let body = json!({ "name": "测试", "format": format, "baseUrl": base, "models": [{ "id": "m", "input": ["text"] }] });
    let saved = config::save_provider(&paths, &body).await.unwrap();
    config::save(&paths, &json!({ "enabled": true })).await.unwrap();
    (root, paths, saved["saved"].as_str().unwrap().to_string())
}

async fn search(paths: &Paths, provider: &str) -> AppResult<Answer> {
    let question = Ask { run_id: "find", provider, model: "m", system: "s", text: "有没有汉化".into(), web: true };
    ask(paths, &NetSettings::default(), question).await
}

#[tokio::test]
async fn claude_search_resumes_after_a_pause() {
    let (base, log) = serve(|got| {
        if got.body["messages"].as_array().unwrap().len() > 1 {
            return (200, sse(&[
                json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
                json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": "有一份" } }),
                json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" } }),
                json!({ "type": "message_stop" }),
            ]));
        }
        (200, sse(&[
            json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "server_tool_use", "id": "s1", "name": "web_search", "input": {} } }),
            json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "input_json_delta", "partial_json": "{\"query\":\"SAIN 汉化\"}" } }),
            json!({ "type": "content_block_start", "index": 1, "content_block": { "type": "web_search_tool_result", "tool_use_id": "s1", "content": [
                { "type": "web_search_result", "url": "https://sns.oddba.cn/1", "title": "SAIN 汉化", "encrypted_content": "ENC" },
                { "type": "web_search_result", "url": "javascript:alert(1)", "title": "坏地址" },
            ] } }),
            json!({ "type": "content_block_start", "index": 2, "content_block": { "type": "web_search_tool_result", "tool_use_id": "s2", "content": { "type": "web_search_tool_result_error", "error_code": "unavailable" } } }),
            json!({ "type": "message_delta", "delta": { "stop_reason": "pause_turn" } }),
            json!({ "type": "message_stop" }),
        ]))
    });
    let (root, paths, id) = ready("claude", "claude", &base).await;
    let answer = search(&paths, &id).await.unwrap();
    assert_eq!((answer.text.as_str(), answer.searches), ("有一份", 1), "失败的那次不算搜过");
    assert_eq!(answer.sources, vec![WebSource { url: "https://sns.oddba.cn/1".into(), title: "SAIN 汉化".into() }]);
    let log = lock(&log);
    assert_eq!(log[0].body["tools"][0]["type"], "web_search_20250305");
    let again = log.last().unwrap().body["messages"].as_array().unwrap().clone();
    assert_eq!(again.len(), 2, "接着做时不另加用户消息");
    assert_eq!(again[1]["content"][0]["input"], json!({ "query": "SAIN 汉化" }), "搜索词要拼好带回去");
    assert_eq!(again[1]["content"][1]["content"][0]["encrypted_content"], "ENC");
    assert!(!again[1].to_string().contains("cache_control"), "模型自己的内容不能改动");
    std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test]
async fn responses_and_gemini_report_what_they_searched() {
    let (base, log) = serve(|_| (200, sse(&[
        json!({ "type": "response.output_item.done", "item": { "type": "web_search_call", "status": "completed", "action": { "type": "search", "query": "x", "sources": [{ "type": "url", "url": "https://a.example/1" }] } } }),
        json!({ "type": "response.output_item.done", "item": { "type": "message", "content": [{ "type": "output_text", "text": "好", "annotations": [{ "type": "url_citation", "url": "https://a.example/1", "title": "标题" }] }] } }),
        json!({ "type": "response.completed", "response": {} }),
    ])));
    let (root, paths, id) = ready("responses", "responses", &base).await;
    let answer = search(&paths, &id).await.unwrap();
    assert_eq!((answer.text.as_str(), answer.searches), ("好", 1));
    assert_eq!(answer.sources, vec![WebSource { url: "https://a.example/1".into(), title: "标题".into() }]);
    let sent = lock(&log)[0].body.clone();
    assert_eq!(sent["tools"], json!([{ "type": "web_search" }]));
    assert!(sent["include"].to_string().contains("web_search_call.action.sources"));
    std::fs::remove_dir_all(&root).unwrap();

    let (base, log) = serve(|_| (200, sse(&[
        json!({ "candidates": [{ "content": { "parts": [{ "text": "好" }] }, "finishReason": "STOP", "groundingMetadata": {
            "webSearchQueries": ["a", "b"], "groundingChunks": [{ "web": { "uri": "https://vertexaisearch.example/r/1", "title": "oddba.cn" } }] } }] }),
    ])));
    let (root, paths, id) = ready("gemini", "gemini", &base).await;
    let answer = search(&paths, &id).await.unwrap();
    assert_eq!((answer.searches, answer.sources[0].title.as_str()), (2, "oddba.cn"));
    assert_eq!(lock(&log)[0].body["tools"], json!([{ "google_search": {} }]));
    std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test]
async fn formats_without_search_never_claim_to_have_searched() {
    let (base, log) = serve(|_| (200, sse(&[json!({ "choices": [{ "delta": { "content": "没有" }, "finish_reason": "stop" }] })])));
    let (root, paths, id) = ready("plain", "openai", &base).await;
    assert_eq!(can_search(&paths, &id).await, Some(false));
    assert_eq!(search(&paths, &id).await.unwrap().searches, 0);
    assert!(lock(&log)[0].body.get("tools").is_none());
    std::fs::remove_dir_all(&root).unwrap();

    // 中转不支持搜索工具：去掉再问，但不能影响这个模型平常用工具
    let (base, _) = serve(|got| match got.body.get("tools") {
        Some(_) => (400, json!({ "error": { "message": "tool type web_search is not supported" } }).to_string()),
        None => (200, sse(&[json!({ "type": "response.output_text.delta", "delta": "不知道" }), json!({ "type": "response.completed", "response": {} })])),
    });
    let (root, paths, id) = ready("relay", "responses", &base).await;
    let answer = search(&paths, &id).await.unwrap();
    assert_eq!((answer.text.as_str(), answer.searches), ("不知道", 0));
    let kept = lock(&FIXES).iter().any(|(key, fixes)| key.contains(&id) && !key.contains("|web|") && fixes.contains(&Fix::NoTools));
    assert!(!kept, "平常的对话还要能用工具");
    config::save(&paths, &json!({ "enabled": false })).await.unwrap();
    assert_eq!(can_search(&paths, &id).await, None);
    std::fs::remove_dir_all(&root).unwrap();
}
