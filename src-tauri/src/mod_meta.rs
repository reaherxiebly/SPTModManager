//! 模组标签与说明译文：都是用户自己的整理结果，和模组文件无关，卸载或升级模组后仍然保留。
//!
//! 标签存在 `<data>/library/mod-meta.json`。每条记录对应一个模组，带一组识别键：
//! `f:<Forge ID>`（来源可靠的才有）、`k:<归一化后的组件名>`、`a:<小写的压缩包文件名>`。
//! 哪个模组对应哪条记录由界面判断（public/tags.js 的 `tagEntries`），操作时用记录编号指明，
//! 这里只在没有编号时按 Forge ID 或完全相同的组件兜底，不会把几个模组的记录混在一起。
//! 译文存在 `<data>/translations/`：索引里是简介和说明的原文指纹，说明正文单独成文件。

use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{load_json, norm_key, now_iso, read_json_safe, uid, write_json_atomic};
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use tokio::sync::Mutex;

/// 读改写要排队，避免两个操作同时进行时丢掉其中一个。
static LOCK: Lazy<Mutex<()>> = Lazy::new(|| Mutex::new(()));

/// 与界面的 `tc-*` 样式一一对应
const COLORS: [&str; 8] = ["g", "b", "v", "r", "o", "y", "t", "s"];
const MAX_NAME: usize = 24;
const MAX_KEYS: usize = 400;
const MAX_TITLE: usize = 120;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tag {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: String,
    pub keys: Vec<String>,
    pub name: String,
    pub tags: Vec<String>,
    /// 用户（或 AI）给它起的名称，只用来显示
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
}

/// 界面传来的一个模组。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Item {
    /// 界面认出来的记录编号；没有就是还没打过标签
    #[serde(rename = "ref")]
    pub entry: String,
    pub keys: Vec<String>,
    pub name: String,
    /// 改名时的新名称，空的表示恢复原名
    pub title: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    pub tags: Vec<Tag>,
    pub mods: Vec<Entry>,
}

fn clean_name(name: &str) -> AppResult<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(AppError::new("标签名不能为空"));
    }
    if name == "核心" {
        return Err(AppError::new("「核心」为系统强制标签，不能手动创建或修改"));
    }
    if name.chars().count() > MAX_NAME {
        return Err(AppError::new(format!("标签名最多 {MAX_NAME} 个字")));
    }
    Ok(name)
}

/// 归一化后什么都不剩的名字（只有俄文、假名、韩文）退回用小写原名。
fn plain_key(name: &str) -> Option<String> {
    let key = norm_key(name);
    if !key.is_empty() {
        return Some(key);
    }
    let name = name.trim().to_lowercase();
    name.chars().any(char::is_alphanumeric).then_some(name)
}

fn clean_keys(keys: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for key in keys {
        let key = match key.split_once(':') {
            Some(("f", id)) if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) => Some(key.clone()),
            Some(("k", name)) => plain_key(name).map(|name| format!("k:{name}")),
            // 压缩包名不归一化：只有俄文、假名的名字归一化后只剩扩展名，会全部撞在一起
            Some(("a", name)) => Some(name.trim().to_lowercase()).filter(|n| n.chars().any(char::is_alphanumeric)).map(|n| format!("a:{n}")),
            _ => None,
        };
        if let Some(key) = key.filter(|k| !out.contains(k)) {
            out.push(key);
        }
    }
    // 组件特别多时先保住来源编号和压缩包名
    out.sort_by_key(|k| k.starts_with("k:"));
    out.truncate(MAX_KEYS);
    out
}

fn forge_key(keys: &[String]) -> Option<&String> {
    keys.iter().find(|k| k.starts_with("f:"))
}

fn part_keys(keys: &[String]) -> std::collections::BTreeSet<&String> {
    keys.iter().filter(|k| k.starts_with("k:")).collect()
}

impl Meta {
    fn find_tag(&self, id: &str) -> AppResult<usize> {
        self.tags.iter().position(|t| t.id == id).ok_or_else(|| AppError::new("这个标签已经不存在"))
    }

    fn name_taken(&self, name: &str, except: &str) -> Option<&Tag> {
        self.tags.iter().find(|t| t.id != except && t.name.to_lowercase() == name.to_lowercase())
    }

    /// 新建标签；已有同名标签时直接返回它。
    pub fn create(&mut self, name: &str, color: &str) -> AppResult<String> {
        let name = clean_name(name)?;
        if let Some(tag) = self.name_taken(&name, "") {
            return Ok(tag.id.clone());
        }
        // 没指定颜色时挑一个用得最少的，新标签之间容易区分
        let color = if COLORS.contains(&color) {
            color
        } else {
            COLORS.iter().min_by_key(|c| self.tags.iter().filter(|t| t.color == **c).count()).unwrap_or(&"g")
        };
        let id = uid();
        self.tags.push(Tag { id: id.clone(), name, color: color.to_string() });
        Ok(id)
    }

    pub fn update(&mut self, id: &str, name: Option<&str>, color: Option<&str>) -> AppResult<()> {
        let index = self.find_tag(id)?;
        if let Some(name) = name {
            let name = clean_name(name)?;
            if self.name_taken(&name, id).is_some() {
                return Err(AppError::new(format!("已经有「{name}」这个标签了")));
            }
            self.tags[index].name = name;
        }
        if let Some(color) = color.filter(|c| COLORS.contains(c)) {
            self.tags[index].color = color.to_string();
        }
        Ok(())
    }

    pub fn delete(&mut self, id: &str) -> AppResult<()> {
        let index = self.find_tag(id)?;
        self.tags.remove(index);
        for entry in &mut self.mods {
            entry.tags.retain(|t| t != id);
        }
        self.mods.retain(|e| !e.tags.is_empty() || !e.title.is_empty());
        Ok(())
    }

    /// 撤销删除：标签放回原来的位置，再给原来的模组加回去。
    pub fn restore(&mut self, tag: Tag, index: usize, items: &[Item]) -> AppResult<()> {
        if self.tags.iter().any(|t| t.id == tag.id) || self.name_taken(&tag.name, "").is_some() {
            return Err(AppError::new(format!("已经有「{}」这个标签了", tag.name)));
        }
        let name = clean_name(&tag.name)?;
        let id = tag.id.clone();
        self.tags.insert(index.min(self.tags.len()), Tag { name, ..tag });
        self.assign(items, std::slice::from_ref(&id), &[])
    }

    /// 这个模组对应哪条记录。
    fn find_entry(&self, item: &Item, keys: &[String]) -> Option<usize> {
        let by = |test: &dyn Fn(&Entry) -> bool| self.mods.iter().position(test);
        if let Some(index) = by(&|e| !item.entry.is_empty() && e.id == item.entry) {
            return Some(index);
        }
        let forge = forge_key(keys);
        if let Some(index) = forge.and_then(|f| by(&|e| forge_key(&e.keys) == Some(f))) {
            return Some(index);
        }
        let parts = part_keys(keys);
        by(&|e| {
            let clash = matches!((forge, forge_key(&e.keys)), (Some(a), Some(b)) if a != b);
            !clash && !parts.is_empty() && part_keys(&e.keys) == parts
        })
    }

    /// 给一批模组加上 / 去掉标签。
    pub fn assign(&mut self, items: &[Item], add: &[String], remove: &[String]) -> AppResult<()> {
        for id in add {
            self.find_tag(id)?;
        }
        let order: Vec<String> = self.tags.iter().map(|t| t.id.clone()).collect();
        self.edit(items, "打不了标签", |_, entry| {
            let mut tags = std::mem::take(&mut entry.tags);
            tags.extend(add.iter().cloned());
            tags.retain(|t| !remove.contains(t));
            // 按标签列表的顺序存，界面上每个模组的标签顺序一致
            entry.tags = order.iter().filter(|t| tags.contains(t)).cloned().collect();
        })
    }

    /// 改显示的名称；空的表示恢复原名。
    pub fn retitle(&mut self, items: &[Item]) -> AppResult<()> {
        let clean = |i: &Item| i.title.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some(item) = items.iter().find(|i| clean(i).chars().count() > MAX_TITLE) {
            return Err(AppError::new(format!("「{}」的新名称太长，最多 {MAX_TITLE} 个字", item.name)));
        }
        self.edit(items, "改不了名", |item, entry| entry.title = clean(item))
    }

    /// 找到（或新建）每个模组的记录再修改。标签和名称都没有的记录不留。
    fn edit(&mut self, items: &[Item], what: &str, change: impl Fn(&Item, &mut Entry)) -> AppResult<()> {
        let items: Vec<(&Item, Vec<String>)> = items.iter().map(|i| (i, clean_keys(&i.keys))).collect();
        if let Some((item, _)) = items.iter().find(|(_, keys)| keys.is_empty()) {
            return Err(AppError::new(format!("「{}」没有可以识别的名称，{what}", item.name)));
        }
        for (item, mut keys) in items {
            let found = self.find_entry(item, &keys);
            let mut entry = found.map(|i| self.mods.remove(i)).unwrap_or_else(|| Entry { id: uid(), ..Default::default() });
            // 组件名以现在的为准；以前的来源编号和压缩包名留着，旧压缩包还在目录里时也认得出
            let known = !part_keys(&keys).is_empty();
            for key in std::mem::take(&mut entry.keys) {
                let keep = if key.starts_with("f:") { forge_key(&keys).is_none() } else { key.starts_with("a:") || !known };
                if keep && !keys.contains(&key) && keys.len() < MAX_KEYS {
                    keys.push(key);
                }
            }
            change(item, &mut entry);
            if !entry.tags.is_empty() || !entry.title.is_empty() {
                self.mods.push(Entry { keys, name: item.name.clone(), ..entry });
            }
        }
        Ok(())
    }

    /// 执行一次界面操作，返回新建标签的 ID（没有新建则为空）。
    pub fn apply(&mut self, body: &Value) -> AppResult<String> {
        let text = |name: &str| body.get(name).and_then(Value::as_str);
        let list = |name: &str| -> Vec<String> {
            body.get(name)
                .and_then(Value::as_array)
                .map(|l| l.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default()
        };
        let items = || -> AppResult<Vec<Item>> {
            Ok(serde_json::from_value(body.get("items").cloned().unwrap_or_else(|| json!([])))?)
        };
        let id = text("id").unwrap_or("");
        match text("op").unwrap_or("") {
            "create" => {
                let id = self.create(text("name").unwrap_or(""), text("color").unwrap_or(""))?;
                self.assign(&items()?, std::slice::from_ref(&id), &[])?;
                return Ok(id);
            }
            "update" => self.update(id, text("name"), text("color"))?,
            "delete" => self.delete(id)?,
            "restore" => {
                let tag: Tag = serde_json::from_value(body.get("tag").cloned().unwrap_or(Value::Null))?;
                let index = body.get("index").and_then(Value::as_u64).unwrap_or(u64::MAX) as usize;
                self.restore(tag, index, &items()?)?;
            }
            "title" => self.retitle(&items()?)?,
            "assign" => self.assign(&items()?, &list("add"), &list("remove"))?,
            _ => return Err(AppError::new("未知的标签操作")),
        }
        Ok(String::new())
    }
}

fn meta_file(paths: &Paths) -> PathBuf {
    paths.data_dir.join("library").join("mod-meta.json")
}

async fn load_meta(paths: &Paths) -> AppResult<Meta> {
    load_json(&meta_file(paths), "标签").await
}

pub async fn tags(paths: &Paths) -> AppResult<Value> {
    let _guard = LOCK.lock().await;
    Ok(serde_json::to_value(load_meta(paths).await?)?)
}

pub async fn tags_apply(paths: &Paths, body: &Value) -> AppResult<Value> {
    let _guard = LOCK.lock().await;
    let mut meta = load_meta(paths).await?;
    let created = meta.apply(body)?;
    let mut value = serde_json::to_value(&meta)?;
    write_json_atomic(meta_file(paths), &value).await?;
    if !created.is_empty() {
        value["created"] = json!(created);
    }
    Ok(value)
}

/// 压缩包改了文件名：按文件名认的记录跟着改。
pub async fn rename_archive(paths: &Paths, from: &str, to: &str) -> AppResult<()> {
    let _guard = LOCK.lock().await;
    let mut meta = load_meta(paths).await?;
    let key = |name: &str| clean_keys(&[format!("a:{name}")]).pop();
    let (Some(old), Some(new)) = (key(from), key(to)) else { return Ok(()) };
    let mut changed = false;
    for keys in meta.mods.iter_mut().map(|e| &mut e.keys).filter(|k| k.contains(&old)) {
        keys.retain(|k| *k != old && *k != new);
        keys.push(new.clone());
        changed = true;
    }
    if changed {
        write_json_atomic(meta_file(paths), &serde_json::to_value(&meta)?).await?;
    }
    Ok(())
}

// ---------------------------------------------------------------- 译文

fn translation_dir(paths: &Paths) -> PathBuf {
    paths.data_dir.join("translations")
}

fn valid_id(id: &str) -> AppResult<&str> {
    if id.is_empty() || id.len() > 12 || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::new("无效的模组 ID"));
    }
    Ok(id)
}

async fn load_index(paths: &Paths) -> AppResult<Map<String, Value>> {
    load_json(&translation_dir(paths).join("index.json"), "译文").await
}

/// 译文索引：`{ <forgeId>: { teaser: {h, text, model, at}, description: {h, model, at} } }`。
/// `h` 是界面算出来的原文指纹，原文更新后对不上就提示重新翻译。
pub async fn translations(paths: &Paths) -> AppResult<Value> {
    let _guard = LOCK.lock().await;
    Ok(Value::Object(load_index(paths).await?))
}

/// 某个模组说明的译文正文。
pub async fn translation_text(paths: &Paths, id: &str) -> AppResult<Value> {
    let file = translation_dir(paths).join(format!("{}.json", valid_id(id)?));
    Ok(read_json_safe(file).await.unwrap_or(Value::Null))
}

/// 保存一批译文：`{ model, items: [{ id, teaser?: {h, text}, description?: {h, text} }] }`。
pub async fn save_translations(paths: &Paths, body: &Value) -> AppResult<Value> {
    let _guard = LOCK.lock().await;
    let mut index = load_index(paths).await?;
    let model = body.get("model").and_then(Value::as_str).unwrap_or("");
    let at = now_iso();
    for item in body.get("items").and_then(Value::as_array).into_iter().flatten() {
        let id = valid_id(item.get("id").and_then(Value::as_str).unwrap_or(""))?;
        let part = |name: &str| {
            let part = item.get(name)?;
            let text = part.get("text")?.as_str().filter(|t| !t.trim().is_empty())?;
            Some((part.get("h").and_then(Value::as_str).unwrap_or("").to_string(), text.to_string()))
        };
        let entry = index.entry(id.to_string()).or_insert_with(|| json!({}));
        if let Some((h, text)) = part("teaser") {
            entry["teaser"] = json!({ "h": h, "text": text, "model": model, "at": at });
        }
        if let Some((h, text)) = part("description") {
            let file = translation_dir(paths).join(format!("{id}.json"));
            write_json_atomic(file, &json!({ "h": h, "text": text })).await?;
            entry["description"] = json!({ "h": h, "model": model, "at": at });
        }
    }
    let value = Value::Object(index);
    write_json_atomic(translation_dir(paths).join("index.json"), &value).await?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(keys: &[&str]) -> Item {
        Item { keys: keys.iter().map(|k| k.to_string()).collect(), name: keys.join("+"), ..Default::default() }
    }

    fn tags_of(meta: &Meta, keys: &[&str]) -> Vec<String> {
        let item = item(keys);
        let index = meta.find_entry(&item, &clean_keys(&item.keys));
        let ids = index.map(|i| meta.mods[i].tags.clone()).unwrap_or_default();
        ids.iter().filter_map(|id| meta.tags.iter().find(|t| &t.id == id)).map(|t| t.name.clone()).collect()
    }

    #[test]
    fn tags_follow_a_mod_after_it_is_linked_or_renamed() {
        let mut meta = Meta::default();
        let combat = meta.create("战斗", "r").unwrap();
        let ai = meta.create(" AI  行为 ", "").unwrap();
        assert_eq!(meta.tags[1].name, "AI 行为");
        assert_ne!(meta.tags[1].color, "r", "没指定颜色时避开已用过的");
        // 先按文件名打标签，后来关联到模组库（多了 Forge ID），还是同一条
        meta.assign(&[item(&["k:SAIN.dll"])], std::slice::from_ref(&ai), &[]).unwrap();
        meta.assign(&[item(&["f:791", "k:sain"])], std::slice::from_ref(&combat), &[]).unwrap();
        assert_eq!(meta.mods.len(), 1);
        assert_eq!(tags_of(&meta, &["f:791"]), ["战斗", "AI 行为"], "按标签列表的顺序");
        // 升级后文件夹改名，仍能凭 Forge ID 认出来
        assert_eq!(tags_of(&meta, &["f:791", "k:sain-next"]).len(), 2);
        // 同名文件夹但来源不同，不是同一个模组
        assert!(tags_of(&meta, &["f:999", "k:sain"]).is_empty());
        // 还没分析的压缩包只有文件名；界面认出记录后按编号更新，组件名补进来，文件名留着
        meta.assign(&[item(&["a:WTT-Armory-1.2.3.zip"])], std::slice::from_ref(&ai), &[]).unwrap();
        let entry = meta.mods.last().unwrap().id.clone();
        let known = Item { entry: entry.clone(), ..item(&["a:WTT-Armory-1.2.3.zip", "k:wttarmory"]) };
        meta.assign(&[known], std::slice::from_ref(&combat), &[]).unwrap();
        assert_eq!(tags_of(&meta, &["k:wttarmory"]).len(), 2);
        assert_eq!((meta.mods.len(), &meta.mods[1].id), (2, &entry));
    }

    #[test]
    fn titles_live_next_to_tags() {
        let mut meta = Meta::default();
        let named = |title: &str, keys: &[&str]| Item { title: title.into(), ..item(keys) };
        meta.apply(&json!({ "op": "title", "items": [{ "keys": ["k:sain"], "name": "SAIN", "title": " AI 战斗系统-SAIN\n" }] })).unwrap();
        assert_eq!((meta.mods.len(), meta.mods[0].title.as_str()), (1, "AI 战斗系统-SAIN"));
        // 打标签、删标签都不影响名称；关联来源后还是同一条
        let tag = meta.create("AI", "").unwrap();
        meta.assign(&[item(&["f:791", "k:sain"])], std::slice::from_ref(&tag), &[]).unwrap();
        meta.delete(&tag).unwrap();
        assert_eq!((meta.mods.len(), meta.mods[0].title.as_str()), (1, "AI 战斗系统-SAIN"));
        assert!(meta.mods[0].keys.contains(&"f:791".to_string()));
        // 恢复原名后没有标签也没有名称，不留空记录
        meta.retitle(&[named("  ", &["f:791"])]).unwrap();
        assert!(meta.mods.is_empty());
        assert!(meta.retitle(&[named(&"长".repeat(MAX_TITLE + 1), &["k:x"])]).is_err());
        assert!(meta.retitle(&[named("名称", &["k:--"])]).is_err());
        assert!(!serde_json::to_string(&Entry::default()).unwrap().contains("title"), "没改过名的记录和以前一样");
    }

    #[test]
    fn a_bundle_does_not_mix_up_the_tags_of_its_parts() {
        let mut meta = Meta::default();
        let ids: Vec<String> = ["AI", "界面", "战斗", "整合"].iter().map(|n| meta.create(n, "").unwrap()).collect();
        for (key, id) in ["k:sain", "k:uifixes", "k:realism"].iter().zip(&ids) {
            meta.assign(&[item(&[key])], std::slice::from_ref(id), &[]).unwrap();
        }
        let bundle = ["k:sain", "k:uifixes", "k:realism"];
        meta.assign(&[item(&bundle)], &ids[3..], &[]).unwrap();
        assert_eq!(meta.mods.len(), 4);
        assert_eq!(tags_of(&meta, &["k:sain"]), ["AI"]);
        assert_eq!(tags_of(&meta, &bundle), ["整合"]);
        meta.assign(&[item(&bundle)], &[], &ids[3..]).unwrap();
        assert_eq!((meta.mods.len(), tags_of(&meta, &["k:realism"])), (3, vec!["战斗".to_string()]));
    }

    #[test]
    fn deleting_a_tag_can_be_undone() {
        let mut meta = Meta::default();
        let a = meta.create("画面", "b").unwrap();
        let b = meta.create("音效", "t").unwrap();
        meta.assign(&[item(&["k:one"]), item(&["k:two"])], std::slice::from_ref(&a), &[]).unwrap();
        meta.assign(&[item(&["k:two"])], std::slice::from_ref(&b), &[]).unwrap();
        let before = meta.clone();
        meta.delete(&a).unwrap();
        assert_eq!(meta.mods.len(), 1, "没有标签的模组不留空记录");
        meta.restore(before.tags[0].clone(), 0, &[item(&["k:one"]), item(&["k:two"])]).unwrap();
        assert_eq!(meta.tags, before.tags);
        assert_eq!(tags_of(&meta, &["k:one"]), ["画面"]);
        assert_eq!(tags_of(&meta, &["k:two"]), ["画面", "音效"]);
    }

    #[test]
    fn names_are_unique_and_bad_input_is_refused() {
        let mut meta = Meta::default();
        let id = meta.apply(&json!({ "op": "create", "name": "Loot", "items": [{ "keys": ["k:x"] }] })).unwrap();
        assert_eq!(meta.create("loot", "").unwrap(), id, "同名不重复建");
        assert_eq!(tags_of(&meta, &["k:x"]), ["Loot"]);
        let other = meta.create("别的", "").unwrap();
        assert!(meta.update(&other, Some("LOOT"), None).is_err());
        assert!(meta.create("  ", "").is_err());
        assert!(meta.create("核心", "").is_err(), "核心标签为系统保留");
        assert!(meta.update(&other, Some("核心"), None).is_err(), "不能把自定义标签改成核心");
        assert!(meta.create(&"长".repeat(MAX_NAME + 1), "").is_err());
        assert!(meta.assign(&[item(&["k:x"])], &["不存在".into()], &[]).is_err());
        assert!(meta.apply(&json!({ "op": "?" })).is_err());
        assert!(clean_keys(&item(&["f:12a", "k:--", "x:1", "f:"]).keys).is_empty());
        assert!(meta.assign(&[item(&["k:--"])], std::slice::from_ref(&other), &[]).is_err(), "认不出的要说明，不能假装成功");
        assert_eq!(clean_keys(&item(&["k:x", "a:Оружие.ZIP", "a:Броня.zip"]).keys), ["a:оружие.zip", "a:броня.zip", "k:x"]);
        meta.assign(&[item(&["k:Русификатор"])], std::slice::from_ref(&other), &[]).unwrap();
        assert_eq!(tags_of(&meta, &["k:русификатор"]), ["别的"]);
    }

    #[tokio::test]
    async fn translations_keep_teaser_and_description_apart() {
        let root = std::env::temp_dir().join(format!("spt-tr-{}", uid()));
        let paths = Paths::new(root.clone(), root.join("data"));
        save_translations(&paths, &json!({ "model": "m1", "items": [
            { "id": "12", "teaser": { "h": "a", "text": "简介" } },
            { "id": "12", "description": { "h": "b", "text": "<p>说明</p>" } },
            { "id": "13", "teaser": { "h": "c", "text": "  " } },
        ] })).await.unwrap();
        let index = translations(&paths).await.unwrap();
        assert_eq!(index["12"]["teaser"]["text"], "简介");
        assert_eq!(index["12"]["description"]["h"], "b");
        assert!(index["12"]["description"].get("text").is_none(), "正文不进索引");
        assert!(index["13"].get("teaser").is_none(), "空译文不保存");
        assert_eq!(translation_text(&paths, "12").await.unwrap()["text"], "<p>说明</p>");
        assert!(translation_text(&paths, "..\\x").await.is_err());
        // 标签写进磁盘再读回来
        let made = tags_apply(&paths, &json!({ "op": "create", "name": "任务" })).await.unwrap();
        assert_eq!(made["created"], made["tags"][0]["id"]);
        assert_eq!(tags(&paths).await.unwrap()["tags"], made["tags"]);
        // 文件损坏时另存一份再继续
        std::fs::write(meta_file(&paths), "[").unwrap();
        assert_eq!(tags(&paths).await.unwrap()["tags"], json!([]));
        assert!(root.join("data/library/mod-meta.bad.json").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
