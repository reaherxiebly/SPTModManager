//! AI 设置：服务、模型、默认选择。存在 `<data>/ai.json`，与主配置分开，不会进问题报告。
//! 不预置任何厂商：名称、地址、Key 和模型全部由用户填写。

use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{load_json, now_iso, uid, write_json_atomic};
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use tokio::sync::Mutex;

static LOCK: Lazy<Mutex<()>> = Lazy::new(|| Mutex::new(()));

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// OpenAI 兼容（/chat/completions），中转和本地模型大多是这种
    #[default]
    Openai,
    /// OpenAI Responses（/responses）
    Responses,
    /// Claude（/v1/messages）
    Claude,
    /// Gemini（:streamGenerateContent）
    Gemini,
}

/// 一个已接入的模型。接口没提供的信息留空，由用户决定，不替用户猜。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Model {
    pub id: String,
    pub name: String,
    /// 上下文长度（token）
    pub context: Option<u64>,
    /// 单次最大输出（token）
    pub max_output: Option<u64>,
    /// 最大输出是用户自己填的：只有这时才对所有格式都发送，避免中转按上限预扣费或本地服务拒绝
    pub max_output_set: bool,
    /// text / image / audio / video / pdf
    pub input: Vec<String>,
    pub output: Vec<String>,
    /// 能否调用工具；空表示接口没说，按能处理
    pub tools: Option<bool>,
    /// 默认思考强度："" = 模型默认，none / minimal / low / medium / high / xhigh / max
    pub effort: String,
    /// 思考预算（token）。只有按预算思考的旧模型需要
    pub budget: Option<u64>,
    /// 接口声明支持的思考强度
    pub efforts: Vec<String>,
    /// 接口声明支持的思考方式（Claude：adaptive / enabled / disabled / between_tools）
    pub thinking: Vec<String>,
    /// 附加到请求里的参数，原样合并
    pub extra: Option<Map<String, Value>>,
}

impl Model {
    pub fn accepts(&self, kind: &str) -> bool {
        self.input.iter().any(|v| v == kind)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub format: Format,
    pub base_url: String,
    /// 用当前 Windows 账户加密后的 Key（见 secret.rs）
    pub key_enc: String,
    /// Key 的末尾几位，只用来让用户认出填的是哪个
    pub key_tail: String,
    pub models: Vec<Model>,
}

impl Provider {
    /// 换了主机就不能沿用已保存的 Key，否则会把它发给另一家。
    pub fn check_host(&self, base_url: &str) -> AppResult<()> {
        let host = |base: &str| reqwest::Url::parse(base).ok().and_then(|u| u.host_str().map(str::to_string));
        if !self.key_enc.is_empty() && host(&self.base_url) != host(base_url) {
            return Err(AppError::new("接口地址换了主机，请重新填写 API Key"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelRef {
    pub provider: String,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AiConfig {
    pub enabled: bool,
    pub providers: Vec<Provider>,
    pub chat: Option<ModelRef>,
    /// 空 = 和对话一样
    pub translate: Option<ModelRef>,
    /// always = 每次都问，change = 改动前问，danger = 只问删除
    pub confirm: String,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self { enabled: false, providers: Vec::new(), chat: None, translate: None, confirm: "change".into() }
    }
}

impl AiConfig {
    pub fn provider(&self, id: &str) -> AppResult<&Provider> {
        self.providers.iter().find(|p| p.id == id).ok_or_else(|| AppError::new("这个 AI 服务已经不存在"))
    }

    fn has(&self, r: &ModelRef) -> bool {
        self.providers.iter().any(|p| p.id == r.provider && p.models.iter().any(|m| m.id == r.model))
    }

    /// 去掉指向已删除模型的选择；没有对话模型时用第一个，用户接入后马上能用。
    fn settle(&mut self) {
        if self.chat.as_ref().is_some_and(|r| !self.has(r)) {
            self.chat = None;
        }
        if self.translate.as_ref().is_some_and(|r| !self.has(r)) {
            self.translate = None;
        }
        if self.chat.is_none() {
            self.chat = self.providers.iter().find_map(|p| {
                p.models.first().map(|m| ModelRef { provider: p.id.clone(), model: m.id.clone() })
            });
        }
    }

    /// 给界面用的内容：不含 Key 本身，加密后的也不给。
    pub fn view(&self) -> Value {
        let mut value = serde_json::to_value(self).unwrap_or_else(|_| json!({}));
        for provider in value["providers"].as_array_mut().into_iter().flatten() {
            if let Some(map) = provider.as_object_mut() {
                let saved = map.remove("keyEnc");
                map.insert("hasKey".into(), json!(saved.and_then(|v| v.as_str().map(|s| !s.is_empty())).unwrap_or(false)));
            }
        }
        value
    }
}

fn file(paths: &Paths) -> PathBuf {
    paths.data_dir.join("ai.json")
}

pub async fn load(paths: &Paths) -> AppResult<AiConfig> {
    load_json(&file(paths), "AI 设置").await
}

async fn change(paths: &Paths, edit: impl FnOnce(&mut AiConfig) -> AppResult<()>) -> AppResult<Value> {
    let _guard = LOCK.lock().await;
    let mut config = load(paths).await?;
    edit(&mut config)?;
    config.settle();
    write_json_atomic(file(paths), &serde_json::to_value(&config)?).await?;
    Ok(config.view())
}

/// 保存开关、默认模型和确认方式，只改传进来的字段。
pub async fn save(paths: &Paths, body: &Value) -> AppResult<Value> {
    let pick = |name: &str| -> AppResult<Option<Option<ModelRef>>> {
        body.get(name).map(|v| serde_json::from_value(v.clone()).map_err(AppError::from)).transpose()
    };
    let (chat, translate) = (pick("chat")?, pick("translate")?);
    let value = change(paths, |config| {
        if let Some(enabled) = body.get("enabled").and_then(Value::as_bool) {
            config.enabled = enabled;
        }
        if let Some(confirm) = body.get("confirm").and_then(Value::as_str) {
            if !["always", "change", "danger"].contains(&confirm) {
                return Err(AppError::new("无效的确认方式"));
            }
            config.confirm = confirm.to_string();
        }
        if let Some(chat) = chat {
            config.chat = chat;
        }
        if let Some(translate) = translate {
            config.translate = translate;
        }
        Ok(())
    })
    .await?;
    crate::applog::info("ai", format!("已保存 AI 设置: enabled={} confirm={}", value["enabled"], value["confirm"]));
    Ok(value)
}

fn clean_models(models: Vec<Model>) -> Vec<Model> {
    let mut out: Vec<Model> = Vec::new();
    for mut model in models {
        model.id = model.id.trim().to_string();
        if model.id.is_empty() || out.iter().any(|m| m.id == model.id) {
            continue;
        }
        model.name = model.name.trim().to_string();
        if model.name.is_empty() {
            model.name = model.id.clone();
        }
        model.context = model.context.filter(|n| *n > 0);
        model.max_output = model.max_output.filter(|n| *n > 0);
        model.budget = model.budget.filter(|n| *n > 0);
        model.extra = model.extra.filter(|m| !m.is_empty());
        out.push(model);
    }
    out
}

/// 新增或修改一个服务。`key` 不传表示不改，传空字符串表示清除。
pub async fn save_provider(paths: &Paths, body: &Value) -> AppResult<Value> {
    let text = |name: &str| body.get(name).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let format: Format = serde_json::from_value(body.get("format").cloned().unwrap_or(Value::Null))
        .map_err(|_| AppError::new("请选择接口格式"))?;
    let base_url = super::http::clean_base(&text("baseUrl"), format)?;
    let models = clean_models(serde_json::from_value(body.get("models").cloned().unwrap_or_else(|| json!([])))?);
    let name = match text("name") {
        name if name.is_empty() => return Err(AppError::new("请填写服务名称")),
        name => name.chars().take(40).collect::<String>(),
    };
    let key = body.get("key").and_then(Value::as_str).map(str::trim);
    let sealed = match key {
        Some(key) if !key.is_empty() => Some((super::secret::seal(key)?, super::secret::tail(key))),
        Some(_) => Some(Default::default()),
        None => None,
    };
    let id = match text("id") {
        id if id.is_empty() => uid(),
        id => id,
    };
    let log = format!("已保存 AI 服务: {name} ({format:?}) 模型 {} 个", models.len());
    let mut value = change(paths, |config| {
        let index = config.providers.iter().position(|p| p.id == id);
        let old = index.map(|i| config.providers[i].clone()).unwrap_or_default();
        if sealed.is_none() {
            old.check_host(&base_url)?;
        }
        let (key_enc, key_tail) = sealed.unwrap_or((old.key_enc, old.key_tail));
        let provider = Provider { id: id.clone(), name, format, base_url, key_enc, key_tail, models };
        match index {
            Some(i) => config.providers[i] = provider,
            None => config.providers.push(provider),
        }
        Ok(())
    })
    .await?;
    value["saved"] = json!(id);
    crate::applog::info("ai", format!("{log} @ {}", now_iso()));
    Ok(value)
}

pub async fn delete_provider(paths: &Paths, id: &str) -> AppResult<Value> {
    let value = change(paths, |config| {
        config.provider(id)?;
        config.providers.retain(|p| p.id != id);
        Ok(())
    })
    .await?;
    crate::applog::info("ai", "已删除一个 AI 服务");
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn settings_start_empty_and_never_expose_the_key() {
        let root = std::env::temp_dir().join(format!("spt-ai-{}", uid()));
        let paths = Paths::new(root.clone(), root.join("data"));
        let fresh = load(&paths).await.unwrap();
        assert!(!fresh.enabled && fresh.providers.is_empty(), "默认关闭，也不预置任何厂商");

        let key = "sk-test-0123456789-WXYZ";
        let saved = save_provider(&paths, &json!({
            "name": " 我的中转 ", "format": "openai", "baseUrl": "https://api.example.com/v1/chat/completions", "key": key,
            "models": [{ "id": "a", "context": 128000 }, { "id": "a" }, { "id": " " }, { "id": "b", "name": "乙", "extra": {} }],
        })).await.unwrap();
        let provider = &saved["providers"][0];
        assert_eq!(provider["name"], "我的中转");
        assert_eq!(provider["baseUrl"], "https://api.example.com/v1");
        assert_eq!(provider["keyTail"], "WXYZ");
        assert_eq!(provider["hasKey"], true);
        assert_eq!(provider["models"].as_array().unwrap().len(), 2);
        assert_eq!(saved["chat"]["model"], "a", "接入后自动选第一个模型");
        let disk = std::fs::read_to_string(file(&paths)).unwrap();
        assert!(!disk.contains(key) && !saved.to_string().contains(key) && provider.get("keyEnc").is_none());

        // 不传 key 时保留原来的；删掉选中的模型后，选择跟着更新
        let id = saved["saved"].as_str().unwrap();
        let again = save_provider(&paths, &json!({
            "id": id, "name": "改名", "format": "claude", "baseUrl": "https://api.example.com", "models": [{ "id": "b" }],
        })).await.unwrap();
        assert_eq!(again["providers"].as_array().unwrap().len(), 1);
        assert_eq!(again["chat"]["model"], "b");
        let config = load(&paths).await.unwrap();
        assert_eq!(super::super::secret::open(&config.providers[0].key_enc).unwrap(), key);

        // 换到别的主机时必须重新填 Key，不能把旧的发过去
        let mut moved = json!({ "id": id, "name": "改名", "format": "claude", "baseUrl": "https://other.example.net", "models": [{ "id": "b" }] });
        assert!(save_provider(&paths, &moved).await.is_err());
        moved["key"] = json!("");
        assert_eq!(save_provider(&paths, &moved).await.unwrap()["providers"][0]["hasKey"], false);

        assert!(save(&paths, &json!({ "confirm": "never" })).await.is_err());
        let on = save(&paths, &json!({ "enabled": true, "confirm": "danger" })).await.unwrap();
        assert_eq!((&on["enabled"], &on["confirm"]), (&json!(true), &json!("danger")));
        let gone = delete_provider(&paths, id).await.unwrap();
        assert!(gone["chat"].is_null() && gone["providers"].as_array().unwrap().is_empty());

        // 内容损坏时留一份原样的；读不了时不能当成空的，否则下一次保存会清空全部服务
        std::fs::write(file(&paths), "{坏").unwrap();
        assert!(load(&paths).await.unwrap().providers.is_empty());
        assert_eq!(std::fs::read_to_string(root.join("data/ai.bad.json")).unwrap(), "{坏");
        std::fs::remove_file(file(&paths)).unwrap();
        std::fs::create_dir(file(&paths)).unwrap();
        assert!(load(&paths).await.is_err());
        assert!(save(&paths, &json!({ "enabled": true })).await.is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
