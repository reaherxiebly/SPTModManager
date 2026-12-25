//! 界面与四种接口格式之间的统一消息。

use super::config::Model;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Msg {
    User { parts: Vec<Part> },
    Assistant {
        #[serde(default)]
        text: String,
        #[serde(default)]
        calls: Vec<Call>,
        /// 服务商返回的原始内容。同一个模型继续对话时原样带回去：
        /// 思考签名、加密的推理内容少了或改了，很多模型会直接拒绝。
        #[serde(default)]
        raw: Option<Raw>,
    },
    Tool { results: Vec<ToolResult> },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Part {
    /// `hidden` 是界面自动补充的环境说明，不显示给用户
    Text { text: String, #[serde(default)] hidden: bool },
    /// `data` 是 base64；没有数据的（从历史里打开的旧附件）只留一句说明
    Media { kind: String, mime: String, #[serde(default)] name: String, #[serde(default)] data: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Call {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub args: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Raw {
    /// `格式:服务:模型`，对不上就不能原样带回去
    pub tag: String,
    pub items: Value,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ToolResult {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub content: String,
    #[serde(default)]
    pub error: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    pub description: String,
    /// JSON Schema，只用 type / properties / required / enum / items / description
    #[serde(default)]
    pub parameters: Value,
}

impl Tool {
    pub fn schema(&self) -> Value {
        match &self.parameters {
            Value::Object(map) if !map.is_empty() => self.parameters.clone(),
            _ => json!({ "type": "object", "properties": {} }),
        }
    }
}

pub struct Req<'a> {
    pub model: &'a Model,
    pub effort: &'a str,
    pub system: &'a str,
    pub messages: &'a [Msg],
    pub tools: &'a [Tool],
    /// 让模型自己上网搜索。只有服务商自带搜索的格式才有，OpenAI 兼容格式没有
    pub web: bool,
    /// 原样回放的标记，见 `Raw::tag`
    pub tag: &'a str,
    /// 参数调整的记忆键
    pub memo: &'a str,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub reasoning: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Image {
    pub mime: String,
    pub data: String,
}

/// 模型上网搜索时看到的一个网页。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WebSource {
    pub url: String,
    pub title: String,
}

/// 记下一个网页，同一个地址只记一次。
pub fn add_source(list: &mut Vec<WebSource>, url: &str, title: &str) {
    let ok = url.starts_with("https://") || url.starts_with("http://");
    match list.iter_mut().find(|s| s.url == url) {
        Some(old) if old.title.is_empty() => old.title = title.into(),
        Some(_) => {}
        None if ok => list.push(WebSource { url: url.into(), title: title.into() }),
        None => {}
    }
}

/// 一次请求的完整结果。
#[derive(Debug, Clone, Default, Serialize)]
pub struct Turn {
    pub text: String,
    pub thinking: String,
    pub calls: Vec<Call>,
    pub images: Vec<Image>,
    pub raw: Option<Raw>,
    pub usage: Option<Usage>,
    /// end / tools / length / refusal / cancel / pause（搜索太久先停下，原样发回去就会接着做）
    pub stop: String,
    /// 没等到结束标记连接就断了，内容可能不完整
    pub cut: bool,
    /// 上网搜索时看到的网页
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<WebSource>,
    /// 真的搜索了几次。0 表示模型没有搜，不能当成「搜过了，没有」
    #[serde(skip_serializing_if = "is_zero")]
    pub searches: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// 服务商返回的图片。内容会直接显示在界面里，不像图片的一律不收。
pub fn image(mime: &str, data: &str) -> Option<Image> {
    let kind = mime.strip_prefix("image/")?;
    let plain = |s: &str, more: &[u8]| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || more.contains(&b));
    (plain(kind, b"+.-") && plain(data, b"+/=")).then(|| Image { mime: mime.into(), data: data.into() })
}

/// 服务商在流里返回的错误。
#[derive(Debug)]
pub struct Refusal {
    pub status: u16,
    pub message: String,
}

/// 流式过程中发给界面的内容。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Event {
    Text { d: String },
    Think { d: String },
    /// 模型开始写某个工具调用
    Tool { name: String },
    /// 换了参数重试、等一会儿再试等说明
    Note { d: String },
}

pub type Emit<'a> = &'a mut (dyn FnMut(Event) + Send);

/// 各格式的流式读取器。
pub trait Reader: Send {
    /// 处理一条数据；`Err` 是服务商在流里返回的错误。
    fn feed(&mut self, data: &Value, emit: Emit) -> Result<(), Refusal>;
    /// 见过结束标记没有（finish_reason、message_stop 之类）
    fn ended(&self) -> bool;
    fn finish(self: Box<Self>, tag: &str, emit: Emit) -> Turn;
}

/// 工具参数：正常是 JSON 对象；模型写坏了就把原文交给界面去报错，让模型自己改。
pub fn parse_args(text: &str) -> Value {
    if text.trim().is_empty() {
        return json!({});
    }
    match serde_json::from_str(text) {
        Ok(Value::Object(map)) => Value::Object(map),
        // 没有参数的工具，有的模型会写 null
        Ok(Value::Null) => json!({}),
        _ => json!({ "__invalid": text }),
    }
}

/// 分离正文开头的 `<think>…</think>`：一些本地模型和中转把思考过程混在正文里。
#[derive(Default)]
pub struct ThinkSplit {
    state: u8,
    buf: String,
}

impl ThinkSplit {
    /// 返回（思考，正文）
    pub fn feed(&mut self, piece: &str) -> (String, String) {
        const OPEN: &str = "<think>";
        const CLOSE: &str = "</think>";
        if self.state == 2 {
            return (String::new(), piece.to_string());
        }
        self.buf.push_str(piece);
        if self.state == 0 {
            let head = self.buf.trim_start();
            if let Some(rest) = head.strip_prefix(OPEN) {
                self.buf = rest.to_string();
                self.state = 1;
            } else if OPEN.starts_with(head) {
                return Default::default(); // 可能是标签的前半截，再等等
            } else {
                self.state = 2;
                return (String::new(), std::mem::take(&mut self.buf));
            }
        }
        if let Some(end) = self.buf.find(CLOSE) {
            let think = self.buf[..end].to_string();
            let text = self.buf[end + CLOSE.len()..].trim_start().to_string();
            self.buf.clear();
            self.state = 2;
            return (think, text);
        }
        // 留住可能是 </think> 前半截的尾巴
        let keep = (1..CLOSE.len()).rev().find(|n| self.buf.ends_with(&CLOSE[..*n])).unwrap_or(0);
        let tail = self.buf.split_off(self.buf.len() - keep);
        (std::mem::replace(&mut self.buf, tail), String::new())
    }

    pub fn finish(&mut self) -> (String, String) {
        let rest = std::mem::take(&mut self.buf);
        if self.state == 1 { (rest, String::new()) } else { (String::new(), rest) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn think_tags_are_split_even_across_chunks() {
        let run = |pieces: &[&str]| {
            let mut split = ThinkSplit::default();
            let mut out = (String::new(), String::new());
            let parts = pieces.iter().map(|p| split.feed(p)).collect::<Vec<_>>();
            for (a, b) in parts.into_iter().chain([split.finish()]) {
                out.0.push_str(&a);
                out.1.push_str(&b);
            }
            out
        };
        assert_eq!(run(&["\n<th", "ink>想一", "想</thi", "nk>\n\n答案"]), ("想一想".into(), "答案".into()));
        assert_eq!(run(&["没有标签 <think>x"]), ("".into(), "没有标签 <think>x".into()));
        assert_eq!(run(&["<think>没写完</"]), ("没写完</".into(), "".into()));
        assert_eq!(run(&["<t"]), ("".into(), "<t".into()));
    }

    #[test]
    fn broken_arguments_are_kept_for_the_model_to_see() {
        assert_eq!(parse_args(" "), json!({}));
        assert_eq!(parse_args("{\"a\":1}"), json!({ "a": 1 }));
        assert_eq!(parse_args("{\"a\":"), json!({ "__invalid": "{\"a\":" }));
        assert_eq!(parse_args("null"), json!({}));
        assert_eq!(parse_args("[1]"), json!({ "__invalid": "[1]" }), "不是对象的也不能原样发给别家");
    }

    #[test]
    fn only_real_images_are_accepted() {
        assert!(image("image/png", "iVBORw0KGgo=").is_some());
        assert!(image("image/png", "\"><img src=x onerror=alert(1)>").is_none());
        assert!(image("image/png\" onerror=\"x", "AAAA").is_none());
        assert!(image("text/html", "AAAA").is_none() && image("image/png", "").is_none());
    }
}
