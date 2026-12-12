//! 语言文件（JSON）预览、应用、备份与恢复（替代 localization.js）。

use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{no_links, sha256_hex, token32};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

static ALLOWED: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^(SPT_Runtime|SPT)[\\/]SPT_Data[\\/]database[\\/]locales[\\/].+\.json$|^(SPT_Runtime|SPT)[\\/]user[\\/]mods[\\/].+\.json$|^BepInEx[\\/](plugins|config)[\\/].+\.json$").unwrap()
});
static LANG_FILE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)(?:local[ei]|languages?|translations?|(?:^|[\\/])(?:ch|zh[-_]?(?:cn|tw)?|en)\.json$)").unwrap()
});
static PLACEHOLDER: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\{[^{}]+\}|%\d*\$?[sdif]").unwrap());

#[derive(Debug, Clone)]
pub struct Plan {
    pub token: String,
    pub root: String,
    pub relative_path: String,
    pub source: String,
    pub before: String,
    pub after: String,
    pub before_hash: String,
    pub created_at: i64,
}

pub struct Localization {
    pub dir: PathBuf,
    pub plans: Mutex<HashMap<String, Plan>>,
    pub busy: Mutex<bool>,
}

impl Localization {
    pub fn new(paths: &Paths) -> Arc<Self> {
        Arc::new(Self {
            dir: paths.data_dir.join("translations"),
            plans: Mutex::new(HashMap::new()),
            busy: Mutex::new(false),
        })
    }

    fn resolve(&self, root: &str, rel: &str) -> AppResult<PathBuf> {
        if root.is_empty() || rel.is_empty() || !ALLOWED.is_match(rel) {
            return Err(AppError::new(
                "请选择 SPT 语言库或模组目录中的 JSON 语言文件",
            ));
        }
        let dest = Path::new(root).join(rel);
        if !crate::util::contains(Path::new(root), &dest) {
            return Err(AppError::new("语言文件路径越界"));
        }
        Ok(dest)
    }

    pub async fn scan(&self, root: &str) -> AppResult<Value> {
        if root.is_empty() {
            return Ok(json!({ "files": [] }));
        }
        let mut files: Vec<String> = Vec::new();
        for rel in [
            "SPT_Runtime/SPT_Data/database/locales",
            "SPT/SPT_Data/database/locales",
            "SPT_Runtime/user/mods",
            "SPT/user/mods",
            "BepInEx/plugins",
            "BepInEx/config",
        ] {
            let base = Path::new(root).join(rel);
            self.walk(root, &base, 7, &mut files).await;
        }
        files.sort();
        let limited = files.len() >= 300;
        Ok(json!({ "files": files, "limited": limited }))
    }

    async fn walk(&self, root: &str, at: &Path, depth: i32, files: &mut Vec<String>) {
        if depth == 0 || files.len() >= 300 {
            return;
        }
        let Ok(mut entries) = tokio::fs::read_dir(at).await else { return };
        let mut dirs = Vec::new();
        while let Ok(Some(entry)) = entries.next_entry().await {
            let Ok(kind) = entry.file_type().await else { continue };
            if kind.is_symlink() {
                continue;
            }
            let full = entry.path();
            if kind.is_dir() {
                dirs.push(full);
            } else if kind.is_file() {
                let rel = crate::util::relative_string(Path::new(root), &full);
                if ALLOWED.is_match(&rel) && LANG_FILE.is_match(&rel) {
                    files.push(rel.replace('\\', "/"));
                }
            }
        }
        drop(entries);
        for dir in dirs {
            Box::pin(self.walk(root, &dir, depth - 1, files)).await;
        }
    }

    pub async fn preview(
        &self,
        root: &str,
        relative_path: &str,
        translations: &Value,
        source: &str,
    ) -> AppResult<Value> {
        let dest = self.resolve(root, relative_path)?;
        no_links(&dest).await?;
        let before = tokio::fs::read_to_string(&dest).await?;
        if before.len() > 20 * 1024 * 1024 {
            return Err(AppError::new("语言文件超过 20 MB"));
        }
        let original: Value = serde_json::from_str(before.trim_start_matches('\u{feff}'))?;
        if !original.is_object() || !translations.is_object() {
            return Err(AppError::new("语言包必须是 JSON 对象"));
        }
        let mut result = original.clone();
        let mut changes: Vec<Value> = Vec::new();
        let mut skipped = 0usize;
        merge(&mut result, translations, "", &mut changes, &mut skipped)?;
        if changes.is_empty() {
            return Err(AppError::new("没有可更新的文本；只合并目标文件已有的字符串键"));
        }
        let token = token32();
        let plan = Plan {
            token: token.clone(),
            root: crate::util::normalize_path(Path::new(root)).to_string_lossy().to_string(),
            relative_path: relative_path.to_string(),
            source: source.chars().take(200).collect(),
            before: before.clone(),
            after: serde_json::to_string_pretty(&result)?,
            before_hash: sha256_hex(before.as_bytes()),
            created_at: chrono::Utc::now().timestamp_millis(),
        };
        let mut plans = self.plans.lock().await;
        if plans.len() > 10 {
            if let Some(first) = plans.keys().next().cloned() {
                plans.remove(&first);
            }
        }
        plans.insert(token.clone(), plan);
        drop(plans);
        let shown: Vec<Value> = changes.into_iter().take(100).collect();
        Ok(json!({
            "token": token,
            "relativePath": relative_path,
            "changed": shown.len(),
            "skipped": skipped,
            "changes": shown,
            "source": source,
        }))
    }

    pub async fn apply(&self, token: &str, root: &str) -> AppResult<Value> {
        let plan = {
            let plans = self.plans.lock().await;
            plans.get(token).cloned()
        };
        let Some(plan) = plan else {
            return Err(AppError::new("预览已失效，请重新预览"));
        };
        if plan.root != crate::util::normalize_path(Path::new(root)).to_string_lossy() {
            return Err(AppError::new("预览已失效，请重新预览"));
        }
        if chrono::Utc::now().timestamp_millis() - plan.created_at > 1_800_000 {
            return Err(AppError::new("预览已失效，请重新预览"));
        }
        {
            let mut busy = self.busy.lock().await;
            if *busy {
                return Err(AppError::new("正在处理另一个语言包"));
            }
            *busy = true;
        }
        let result = async {
            let dest = self.resolve(root, &plan.relative_path)?;
            let current = tokio::fs::read_to_string(&dest).await?;
            if sha256_hex(current.as_bytes()) != plan.before_hash {
                return Err(AppError::new("目标语言文件已变化，请重新预览"));
            }
            tokio::fs::create_dir_all(&self.dir).await?;
            let record_file = self.dir.join(format!("{token}.json"));
            let mut record = json!({
                "token": plan.token,
                "root": plan.root,
                "relativePath": plan.relative_path,
                "source": plan.source,
                "before": plan.before,
                "after": plan.after,
                "beforeHash": plan.before_hash,
                "afterHash": sha256_hex(plan.after.as_bytes()),
                "createdAt": plan.created_at,
                "appliedAt": Value::Null,
            });
            // 备份必须先成功
            tokio::fs::write(&record_file, serde_json::to_string(&record)?).await?;
            let temp = dest.with_extension(format!("translation-{token}"));
            let write_result = async {
                tokio::fs::write(&temp, &plan.after).await?;
                tokio::fs::rename(&temp, &dest).await
            }
            .await;
            let _ = tokio::fs::remove_file(&temp).await;
            write_result?;
            record["appliedAt"] = json!(crate::util::now_iso());
            tokio::fs::write(&record_file, serde_json::to_string(&record)?).await?;
            Ok(json!({ "ok": true, "id": token }))
        }
        .await;
        *self.busy.lock().await = false;
        if result.is_ok() {
            self.plans.lock().await.remove(token);
        }
        result
    }

    pub async fn history(&self, root: &str) -> Vec<Value> {
        let mut out = Vec::new();
        let Ok(mut entries) = tokio::fs::read_dir(&self.dir).await else { return out };
        let root_norm = crate::util::normalize_path(Path::new(root)).to_string_lossy().to_string();
        while let Ok(Some(entry)) = entries.next_entry().await {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.len() != 37 || !name.ends_with(".json") {
                continue;
            }
            let Some(record) = crate::util::read_json_safe(entry.path()).await else { continue };
            if record.get("appliedAt").map(|v| v.is_null()).unwrap_or(true) {
                continue;
            }
            if record.get("root").and_then(|v| v.as_str()) != Some(&root_norm) {
                continue;
            }
            out.push(json!({
                "id": record.get("token"),
                "relativePath": record.get("relativePath"),
                "source": record.get("source"),
                "appliedAt": record.get("appliedAt"),
                "restoredAt": record.get("restoredAt").cloned().unwrap_or(Value::Null),
            }));
        }
        out.sort_by(|a, b| {
            b.get("appliedAt")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .cmp(a.get("appliedAt").and_then(|v| v.as_str()).unwrap_or(""))
        });
        out
    }

    pub async fn restore(&self, root: &str, id: &str) -> AppResult<Value> {
        if id.len() != 32 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(AppError::new("无效记录"));
        }
        {
            let mut busy = self.busy.lock().await;
            if *busy {
                return Err(AppError::new("正在处理另一个语言包"));
            }
            *busy = true;
        }
        let result = async {
            let record_file = self.dir.join(format!("{id}.json"));
            let mut record = crate::util::read_json_safe(&record_file)
                .await
                .ok_or_else(|| AppError::new("记录不存在"))?;
            let root_norm = crate::util::normalize_path(Path::new(root)).to_string_lossy().to_string();
            if record.get("root").and_then(|v| v.as_str()) != Some(&root_norm)
                || !record.get("restoredAt").map(|v| v.is_null()).unwrap_or(false)
            {
                return Err(AppError::new("记录不属于当前目标或已恢复"));
            }
            let rel = record
                .get("relativePath")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let dest = self.resolve(root, &rel)?;
            let current = tokio::fs::read_to_string(&dest).await?;
            let after_hash = record.get("afterHash").and_then(|v| v.as_str()).unwrap_or("");
            if sha256_hex(current.as_bytes()) != after_hash {
                return Err(AppError::new("文件已被后续修改，无法自动恢复；请先撤销较新的语言包"));
            }
            let before = record.get("before").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let temp = dest.with_extension(format!("restore-{id}"));
            let write_result = async {
                tokio::fs::write(&temp, &before).await?;
                tokio::fs::rename(&temp, &dest).await
            }
            .await;
            let _ = tokio::fs::remove_file(&temp).await;
            write_result?;
            record["restoredAt"] = json!(crate::util::now_iso());
            tokio::fs::write(&record_file, serde_json::to_string(&record)?).await?;
            Ok(json!({ "ok": true }))
        }
        .await;
        *self.busy.lock().await = false;
        result
    }
}

fn merge(
    target: &mut Value,
    source: &Value,
    prefix: &str,
    changes: &mut Vec<Value>,
    skipped: &mut usize,
) -> AppResult<()> {
    let Some(source_map) = source.as_object() else { return Ok(()) };
    for (key, value) in source_map {
        if ["__proto__", "prototype", "constructor"].contains(&key.as_str()) {
            *skipped += 1;
            continue;
        }
        let full = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        let Some(target_map) = target.as_object_mut() else { return Ok(()) };
        if !target_map.contains_key(key) {
            *skipped += 1;
            continue;
        }
        let existing = target_map.get(key).cloned().unwrap_or(Value::Null);
        if value.is_object() && existing.is_object() {
            let mut nested = existing;
            merge(&mut nested, value, &full, changes, skipped)?;
            target_map.insert(key.clone(), nested);
        } else if let (Some(after), Some(before)) = (value.as_str(), existing.as_str()) {
            let tokens = |text: &str| {
                let mut list: Vec<String> = PLACEHOLDER
                    .find_iter(text)
                    .map(|m| m.as_str().to_string())
                    .collect();
                list.sort();
                list.join("|")
            };
            if tokens(after) != tokens(before) {
                return Err(AppError::new(format!("占位符不匹配: {full}")));
            }
            if after != before {
                changes.push(json!({ "key": full, "before": before, "after": after }));
                target_map.insert(key.clone(), json!(after));
            }
        } else {
            *skipped += 1;
        }
    }
    Ok(())
}

pub fn empty_map() -> Map<String, Value> {
    Map::new()
}
