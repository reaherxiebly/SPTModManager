//! 社区汉化包安装：目录映射、逐文件备份、应用与撤销（替代 community-localization.js）。

use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{no_links, sha256_hex, token32};
use base64::Engine;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

static PERMITTED: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^(?:BepInEx[\\/](?:plugins|config|plugins_disabled)[\\/]|(?:SPT_Runtime|SPT)[\\/]user[\\/]mods[\\/]|(?:SPT_Runtime|SPT)[\\/]SPT_Data[\\/]database[\\/]locales[\\/])").unwrap()
});
static INVALID_CHARS: Lazy<Regex> = Lazy::new(|| Regex::new(r#"[:*?"<>|\x00-\x1f]"#).unwrap());
static TRAILING: Lazy<Regex> = Lazy::new(|| Regex::new(r"[. ]$").unwrap());
static CONFIG_MANAGER: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)ConfigurationManager.*zh.*\.dll$").unwrap());
static SIMPLE_TRANSLATOR: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)simple[-_ ]?translator").unwrap());
static IGNORED: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\.(txt|md|png|jpe?g|gif)$").unwrap());
static TEXT_ONLY: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\.(json|jsonc)$").unwrap());
static HAS_STRUCTURE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(?:^|/)(?:BepInEx|SPT_Runtime|SPT|user)/").unwrap());
static MOD_REL: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)^(?:SPT_Runtime|SPT)/user/mods/[^/]+").unwrap());

#[derive(Debug, Clone)]
pub struct FilePlan {
    pub relative_path: String,
    pub before: Option<String>,
    pub before_hash: Option<String>,
    /// 没有就是删掉这个文件
    pub after: Option<String>,
    pub after_hash: Option<String>,
}

/// 模组汉化要改的一个文件：相对游戏目录的路径和新内容，没有内容就是删除。
#[derive(Debug, Clone)]
pub struct FileChange {
    pub path: String,
    pub after: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub token: String,
    pub root: String,
    pub source: String,
    /// 空的是社区汉化包；`mods` 装模组汉化，`mods-remove` 卸载模组汉化；
    /// 带程序文件的：`patch` 装汉化插件，`patch-remove` 卸载它，`swap` 用汉化版替换模组本体
    pub kind: String,
    pub files: Vec<FilePlan>,
    pub created_at: i64,
}

pub struct CommunityLocalization {
    pub history_dir: PathBuf,
    pub plans: Mutex<HashMap<String, Plan>>,
    pub busy: Mutex<bool>,
    pub paths: Paths,
}

fn safe_relative(rel: &str) -> AppResult<String> {
    let normalized = rel.replace('\\', "/");
    if normalized.is_empty() {
        return Err(AppError::new("汉化路径越界或包含无效字符"));
    }
    for part in normalized.split('/') {
        if part.is_empty()
            || part == "."
            || part == ".."
            || INVALID_CHARS.is_match(part)
            || TRAILING.is_match(part)
        {
            return Err(AppError::new("汉化路径越界或包含无效字符"));
        }
    }
    Ok(normalized)
}

impl CommunityLocalization {
    pub fn new(paths: &Paths) -> Arc<Self> {
        Arc::new(Self {
            history_dir: paths.data_dir.join("community-translations"),
            plans: Mutex::new(HashMap::new()),
            busy: Mutex::new(false),
            paths: paths.clone(),
        })
    }

    fn resolve(&self, root: &str, rel: &str) -> AppResult<PathBuf> {
        let rel = safe_relative(rel)?;
        if !PERMITTED.is_match(&rel) {
            return Err(AppError::new("目标必须是已安装的模组或 SPT 语言目录"));
        }
        let dest = Path::new(root).join(&rel);
        if !crate::util::contains(Path::new(root), &dest) {
            return Err(AppError::new("汉化路径越界"));
        }
        Ok(dest)
    }

    pub async fn folders(&self, root: &str) -> AppResult<Value> {
        let mut targets: Vec<Value> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut add = |rel: String, label: &str| {
            if seen.insert(rel.to_lowercase()) {
                targets.push(json!({ "path": rel, "label": label }));
            }
        };
        if let Ok(dest) = self.resolve(root, "BepInEx/plugins/zh-cn") {
            if tokio::fs::metadata(&dest).await.map(|m| m.is_dir()).unwrap_or(false) {
                add("BepInEx/plugins/zh-cn".to_string(), "F12 / CNupdate 汉化文本");
            }
        }
        // 只读扫描：plugins / user/mods 及其子目录可以是用户用于共享的链接，跟随即可（深度有限）。
        let plugins_root = Path::new(root).join("BepInEx").join("plugins");
        let mut stack = vec![(plugins_root.clone(), 4i32)];
        while let Some((dir, depth)) = stack.pop() {
            if depth == 0 {
                continue;
            }
            let Ok(mut entries) = tokio::fs::read_dir(&dir).await else { continue };
            while let Ok(Some(entry)) = entries.next_entry().await {
                let Some(kind) = crate::util::entry_type(&entry).await else { continue };
                if kind.is_dir() {
                    stack.push((entry.path(), depth - 1));
                } else if kind.is_file() && CONFIG_MANAGER.is_match(&entry.file_name().to_string_lossy()) {
                    let rel = crate::util::relative_string(Path::new(root), &dir).replace('\\', "/");
                    if !rel.is_empty() {
                        add(rel, "ConfigurationManager.zh-cn 插件同目录");
                    }
                }
            }
        }
        // 只列服务端实际加载的那个目录（含 SPT.Server.exe 的 SPT_Runtime 或 SPT），装错位置的模组不会生效
        let bases: Vec<&str> = match crate::detect::server_exe_base(Path::new(root)) {
            Some(base) => vec![base],
            None => crate::detect::SERVER_BASES.to_vec(),
        };
        for base in bases {
            let mods = Path::new(root).join(base).join("user").join("mods");
            let Ok(mut entries) = tokio::fs::read_dir(&mods).await else { continue };
            while let Ok(Some(entry)) = entries.next_entry().await {
                let Some(kind) = crate::util::entry_type(&entry).await else { continue };
                let name = entry.file_name().to_string_lossy().to_string();
                if kind.is_dir() && SIMPLE_TRANSLATOR.is_match(&name) {
                    add(
                        format!("{base}/user/mods/{name}/db/locales/ch"),
                        "Simple Translator：物品 / 任务 / 商人",
                    );
                }
            }
        }
        Ok(json!({ "targets": targets }))
    }

    /// 占住「正在安装」的位置，两次写入不会交错
    async fn occupy(&self) -> AppResult<()> {
        let mut busy = self.busy.lock().await;
        if *busy {
            return Err(AppError::new("正在安装或恢复另一个汉化包"));
        }
        *busy = true;
        Ok(())
    }

    /// 直接写入一组文件：先备份原内容并记进安装记录，写到一半失败会还原。返回记录编号。
    pub async fn change(&self, root: &str, source: &str, kind: &str, changes: Vec<FileChange>) -> AppResult<String> {
        self.occupy().await?;
        let result = async {
            let mut files: Vec<FilePlan> = Vec::new();
            for change in changes {
                let relative_path = safe_relative(&change.path)?;
                let before = Self::read_current(&self.resolve(root, &relative_path)?).await?;
                if before == change.after {
                    continue;
                }
                files.push(FilePlan {
                    relative_path,
                    before_hash: before.as_ref().map(|b| sha256_hex(b)),
                    before: before.map(|b| base64::engine::general_purpose::STANDARD.encode(b)),
                    after_hash: change.after.as_ref().map(|b| sha256_hex(b)),
                    after: change.after.map(|b| base64::engine::general_purpose::STANDARD.encode(b)),
                });
            }
            if files.is_empty() {
                return Ok(String::new());
            }
            let mut plan = Plan {
                token: token32(),
                root: crate::util::normalize_path(Path::new(root)).to_string_lossy().to_string(),
                source: source.to_string(),
                kind: kind.to_string(),
                files,
                created_at: chrono::Utc::now().timestamp_millis(),
            };
            self.commit(&mut plan, false).await?;
            Ok(plan.token)
        }
        .await;
        *self.busy.lock().await = false;
        result
    }

    /// 改名一组文件（停用、启用汉化）。目标位置已经有同名文件时先把它存到记录目录，不直接覆盖。
    pub async fn rename_all(&self, moves: &[(PathBuf, PathBuf)]) -> AppResult<()> {
        self.occupy().await?;
        let result = async {
            let mut done: Vec<&(PathBuf, PathBuf)> = Vec::new();
            for pair in moves {
                let (from, to) = pair;
                let step = async {
                    if let Some(old) = Self::read_current(to).await? {
                        let dir = self.history_dir.join("replaced");
                        tokio::fs::create_dir_all(&dir).await?;
                        let name = to.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        tokio::fs::write(dir.join(format!("{}-{name}", token32())), old).await?;
                    }
                    tokio::fs::rename(from, to).await?;
                    AppResult::Ok(())
                }
                .await;
                if let Err(err) = step {
                    for (from, to) in done.into_iter().rev() {
                        let _ = tokio::fs::rename(to, from).await;
                    }
                    return Err(err);
                }
                done.push(pair);
            }
            Ok(())
        }
        .await;
        *self.busy.lock().await = false;
        result
    }

    /// 这条记录是不是只有译文文件的模组汉化，游戏开着也能撤销。带程序文件的不算。
    pub async fn is_mods(&self, id: &str) -> bool {
        id.len() == 32
            && id.chars().all(|c| c.is_ascii_hexdigit())
            && crate::util::read_json_safe(self.history_dir.join(format!("{id}.json")))
                .await
                .and_then(|r| r.get("kind").and_then(|k| k.as_str()).map(|k| k == "mods" || k == "mods-remove"))
                .unwrap_or(false)
    }

    async fn read_current(dest: &Path) -> AppResult<Option<Vec<u8>>> {
        match tokio::fs::read(dest).await {
            Ok(bytes) => Ok(Some(bytes)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(AppError::new(err.to_string())),
        }
    }

    pub async fn preview(&self, root: &str, body: &Value) -> AppResult<Value> {
        let source_path = body.get("sourcePath").and_then(|v| v.as_str()).unwrap_or("");
        if source_path.is_empty() {
            return Err(AppError::new("请选择下载好的汉化文件、压缩包或文件夹"));
        }
        let source = crate::util::normalize_path(Path::new(source_path));
        no_links(&source).await?;
        let source_meta = tokio::fs::metadata(&source).await?;
        let mode = body.get("mode").and_then(|v| v.as_str()).unwrap_or("structured");
        if !["structured", "folder"].contains(&mode) {
            return Err(AppError::new("无效的汉化安装方式"));
        }
        let target_folder = if mode == "folder" {
            safe_relative(body.get("targetFolder").and_then(|v| v.as_str()).unwrap_or(""))?
        } else {
            String::new()
        };
        if !target_folder.is_empty() {
            let dir = self.resolve(root, &target_folder)?;
            if !tokio::fs::metadata(&dir).await.map(|m| m.is_dir()).unwrap_or(false) {
                return Err(AppError::new("请先安装汉化前置，再选择其汉化目录"));
            }
        }

        let mut temp: Option<PathBuf> = None;
        let input = if source_meta.is_file() {
            let lower = source.to_string_lossy().to_lowercase();
            if lower.ends_with(".zip") || lower.ends_with(".7z") || lower.ends_with(".rar") {
                let dir = self.paths.temp_root.join(format!("language-{}", token32()));
                no_links(&dir).await?;
                tokio::fs::create_dir_all(&dir).await?;
                crate::archive::tar_extract(&self.paths, &source, &dir).await?;
                temp = Some(dir.clone());
                dir
            } else {
                source.clone()
            }
        } else {
            source.clone()
        };

        let result = async {
            let mut entries: Vec<(PathBuf, String, u64)> = Vec::new();
            let mut stack = vec![(input.clone(), String::new(), 0u32)];
            while let Some((at, prefix, depth)) = stack.pop() {
                if depth > 16 || entries.len() > 500 {
                    return Err(AppError::new("汉化包文件或目录层级过多"));
                }
                no_links(&at).await?;
                let meta = tokio::fs::symlink_metadata(&at).await?;
                if meta.is_dir() {
                    let mut read = tokio::fs::read_dir(&at).await?;
                    while let Some(entry) = read.next_entry().await? {
                        let name = entry.file_name().to_string_lossy().to_string();
                        let child_prefix = if prefix.is_empty() {
                            name
                        } else {
                            format!("{prefix}/{name}")
                        };
                        stack.push((entry.path(), child_prefix, depth + 1));
                    }
                } else if meta.is_file() {
                    let rel = if prefix.is_empty() {
                        at.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                    } else {
                        prefix
                    };
                    entries.push((at, safe_relative(&rel)?, meta.len()));
                }
            }

            // 与 detect::server_base_name 一致：以含 SPT.Server.exe 的目录为准
            let base = crate::detect::server_exe_base(Path::new(root)).unwrap_or("").to_string();

            let mut files: Vec<FilePlan> = Vec::new();
            let mut ignored: Vec<String> = Vec::new();
            let mut destinations: HashSet<String> = HashSet::new();
            let mut total: u64 = 0;
            for (file, rel, bytes) in entries {
                if IGNORED.is_match(&rel) {
                    ignored.push(rel);
                    continue;
                }
                if !TEXT_ONLY.is_match(&rel) {
                    return Err(AppError::new(format!(
                        "包含非文本组件 {rel}；完整模组或汉化前置请使用“安装汉化模组压缩包”"
                    )));
                }
                total += bytes;
                if bytes > 25 * 1024 * 1024 || total > 60 * 1024 * 1024 || files.len() >= 300 {
                    return Err(AppError::new("汉化包超过限制：单文件 25 MB、总计 60 MB、300 个文件"));
                }
                let mut final_rel = if mode == "folder" {
                    if HAS_STRUCTURE.is_match(&rel) {
                        return Err(AppError::new("该包自带游戏目录结构，请切换为“按压缩包目录安装”"));
                    }
                    format!("{target_folder}/{rel}")
                } else {
                    let parts: Vec<&str> = rel.split('/').collect();
                    let start = parts
                        .iter()
                        .position(|p| ["BepInEx", "SPT_Runtime", "SPT", "user"].iter().any(|k| k.eq_ignore_ascii_case(p)));
                    let Some(start) = start else {
                        return Err(AppError::new(
                            "汉化包没有游戏目录结构，请选择“导入指定汉化文件夹”并指定前置目录",
                        ));
                    };
                    let mut joined = parts[start..].join("/");
                    let joined_lower = joined.to_lowercase();
                    if joined_lower.starts_with("spt_runtime/user/mods/")
                        || joined_lower.starts_with("spt/user/mods/")
                        || joined_lower.starts_with("spt_runtime/spt_data/database/locales/")
                        || joined_lower.starts_with("spt/spt_data/database/locales/")
                    {
                        if !base.is_empty() {
                            joined = format!("{base}{}", &joined[joined.find('/').unwrap_or(0)..]);
                        }
                    } else if joined_lower.starts_with("user/mods/") {
                        if base.is_empty() {
                            return Err(AppError::new("未找到目标 SPT 服务端目录"));
                        }
                        joined = format!("{base}/{joined}");
                    }
                    joined
                };
                final_rel = final_rel.replace('\\', "/");
                let low = final_rel.to_lowercase();
                if low.starts_with("bepinex/plugins_disabled/") && !low.starts_with("bepinex/plugins_disabled/zh-cn/") {
                    return Err(AppError::new("目标必须是已安装的模组或 SPT 语言目录"));
                }
                let dest = self.resolve(root, &final_rel)?;
                if let Some(caps) = MOD_REL.captures(&final_rel) {
                    let mod_root = caps.get(0).unwrap().as_str().to_string();
                    let mod_path = self.resolve(root, &mod_root)?;
                    if !mod_path.exists() {
                        return Err(AppError::new(format!("缺少目标模组或汉化前置：{mod_root}")));
                    }
                }
                if final_rel.to_lowercase().starts_with("bepinex/") {
                    let parent = dest.parent().map(|p| p.to_path_buf());
                    if let Some(parent) = parent {
                        if !parent.exists() {
                            return Err(AppError::new(format!(
                                "汉化目标目录不存在，请先安装对应模组或前置：{}",
                                parent.display()
                            )));
                        }
                    }
                }
                let key = dest.to_string_lossy().to_lowercase();
                if !destinations.insert(key) {
                    return Err(AppError::new(format!("汉化包包含重复目标：{final_rel}")));
                }
                let after = tokio::fs::read(&file).await?;
                let before = Self::read_current(&dest).await?;
                if let Some(existing) = before.as_ref() {
                    if existing == &after {
                        continue;
                    }
                }
                files.push(FilePlan {
                    relative_path: final_rel,
                    before_hash: before.as_ref().map(|b| sha256_hex(b)),
                    before: before.map(|b| base64::engine::general_purpose::STANDARD.encode(b)),
                    after_hash: Some(sha256_hex(&after)),
                    after: Some(base64::engine::general_purpose::STANDARD.encode(after)),
                });
            }
            if files.is_empty() {
                return Err(AppError::new("没有需要安装的汉化文本，文件可能已是相同内容"));
            }
            let source_label = body
                .get("sourceLabel")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    source
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default()
                });
            let token = token32();
            let plan = Plan {
                token: token.clone(),
                root: crate::util::normalize_path(Path::new(root)).to_string_lossy().to_string(),
                source: source_label.clone(),
                kind: String::new(),
                files: files.clone(),
                created_at: chrono::Utc::now().timestamp_millis(),
            };
            let mut plans = self.plans.lock().await;
            if plans.len() >= 10 {
                if let Some(first) = plans.keys().next().cloned() {
                    plans.remove(&first);
                }
            }
            plans.insert(token.clone(), plan);
            drop(plans);
            let listed: Vec<Value> = files
                .iter()
                .map(|f| {
                    json!({
                        "relativePath": f.relative_path,
                        "action": if f.before.is_none() { "新增" } else { "备份并替换" },
                    })
                })
                .collect();
            Ok(json!({
                "token": token,
                "source": source_label,
                "files": listed,
                "ignored": ignored,
            }))
        }
        .await;
        if let Some(dir) = temp {
            crate::util::rmrf(dir).await;
        }
        result
    }

    async fn verify(&self, root: &str, files: &[FilePlan], side: &str) -> AppResult<()> {
        for file in files {
            let dest = self.resolve(root, &file.relative_path)?;
            let current = Self::read_current(&dest).await?;
            let hash = current.as_ref().map(|c| sha256_hex(c));
            let expected = if side == "before" { file.before_hash.clone() } else { file.after_hash.clone() };
            if hash != expected {
                return Err(AppError::new(format!(
                    "目标文件已被修改，请重新预览或先撤销较新的汉化：{}",
                    file.relative_path
                )));
            }
        }
        Ok(())
    }

    async fn write(&self, root: &str, file: &FilePlan, side: &str) -> AppResult<()> {
        let dest = self.resolve(root, &file.relative_path)?;
        let payload = if side == "before" { file.before.clone() } else { file.after.clone() };
        match payload {
            None => {
                match tokio::fs::remove_file(&dest).await {
                    Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
                    _ => Ok(()),
                }
            }
            Some(encoded) => {
                if let Some(parent) = dest.parent() {
                    tokio::fs::create_dir_all(parent).await?;
                }
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(encoded)
                    .map_err(|e| AppError::new(format!("汉化内容解码失败: {e}")))?;
                let temp = dest.with_extension(format!("language-{}", token32()));
                let result = async {
                    tokio::fs::write(&temp, &bytes).await?;
                    tokio::fs::rename(&temp, &dest).await
                }
                .await;
                let _ = tokio::fs::remove_file(&temp).await;
                result?;
                Ok(())
            }
        }
    }

    async fn commit(&self, record: &mut Plan, restoring: bool) -> AppResult<Value> {
        let from = if restoring { "after" } else { "before" };
        let to = if restoring { "before" } else { "after" };
        self.verify(&record.root, &record.files, from).await?;
        no_links(&self.history_dir).await?;
        tokio::fs::create_dir_all(&self.history_dir).await?;
        let record_file = self.history_dir.join(format!("{}.json", record.token));
        if !restoring {
            let payload = json!({
                "token": record.token,
                "root": record.root,
                "source": record.source,
                "kind": record.kind,
                "createdAt": record.created_at,
                "files": record.files.iter().map(|f| json!({
                    "relativePath": f.relative_path,
                    "before": f.before,
                    "beforeHash": f.before_hash,
                    "after": f.after,
                    "afterHash": f.after_hash,
                })).collect::<Vec<_>>(),
            });
            tokio::fs::write(&record_file, serde_json::to_string(&payload)?).await?;
        }
        let mut changed: Vec<FilePlan> = Vec::new();
        for file in &record.files {
            self.verify(&record.root, std::slice::from_ref(file), from).await?;
            match self.write(&record.root, file, to).await {
                Ok(()) => changed.push(file.clone()),
                Err(err) => {
                    for done in changed.iter().rev() {
                        let _ = self.verify(&record.root, std::slice::from_ref(done), to).await;
                        let _ = self.write(&record.root, done, from).await;
                    }
                    return Err(err);
                }
            }
        }
        let mut payload = crate::util::read_json_safe(&record_file).await.unwrap_or_else(|| json!({}));
        payload[if restoring { "restoredAt" } else { "appliedAt" }] = json!(crate::util::now_iso());
        let temp = self.history_dir.join(format!("{}.tmp-{}", record.token, token32()));
        tokio::fs::write(&temp, serde_json::to_string(&payload)?).await?;
        tokio::fs::rename(&temp, &record_file).await?;
        Ok(json!({ "ok": true, "id": record.token, "files": record.files.len() }))
    }

    /// 检查刚应用的社区汉化记录：若覆盖了 SPT 核心文件，同步登记到核心替换状态。
    pub async fn sync_core_replacements(
        &self,
        paths: &Paths,
        project: &crate::config::Project,
        token: &str,
    ) {
        if token.is_empty() {
            return;
        }
        let Some(record) = crate::util::read_json_safe(self.history_dir.join(format!("{token}.json"))).await else {
            return;
        };
        let source = record.get("source").and_then(Value::as_str).unwrap_or("社区汉化");
        let label = format!("社区汉化（{source}）");
        let Some(files) = record.get("files").and_then(Value::as_array) else {
            return;
        };
        for file in files {
            let Some(rel) = file.get("relativePath").and_then(Value::as_str) else {
                continue;
            };
            if crate::detect::core_owner_of_rel(rel).is_none() {
                continue;
            }
            let (Some(before_b64), Some(after_b64)) = (
                file.get("before").and_then(Value::as_str),
                file.get("after").and_then(Value::as_str),
            ) else {
                continue;
            };
            let (Ok(before), Ok(after)) = (
                base64::engine::general_purpose::STANDARD.decode(before_b64),
                base64::engine::general_purpose::STANDARD.decode(after_b64),
            ) else {
                continue;
            };
            let _ = crate::core_replace::record_external(
                paths,
                project,
                rel,
                &before,
                &after,
                &label,
                source,
            )
            .await;
        }
    }

    pub async fn apply(&self, root: &str, token: &str) -> AppResult<Value> {
        let plan = {
            let plans = self.plans.lock().await;
            plans.get(token).cloned()
        };
        let Some(mut plan) = plan else {
            return Err(AppError::new("汉化预览已失效，请重新预览"));
        };
        if plan.root != crate::util::normalize_path(Path::new(root)).to_string_lossy() {
            return Err(AppError::new("汉化预览已失效，请重新预览"));
        }
        if chrono::Utc::now().timestamp_millis() - plan.created_at > 1_800_000 {
            return Err(AppError::new("汉化预览已失效，请重新预览"));
        }
        self.occupy().await?;
        let result = self.commit(&mut plan, false).await;
        *self.busy.lock().await = false;
        self.plans.lock().await.remove(token);
        result
    }

    pub async fn history(&self, root: &str) -> AppResult<Value> {
        let mut records = Vec::new();
        no_links(&self.history_dir).await?;
        let root_norm = crate::util::normalize_path(Path::new(root)).to_string_lossy().to_string();
        let Ok(mut entries) = tokio::fs::read_dir(&self.history_dir).await else {
            return Ok(json!({ "records": records }));
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.len() != 37 {
                continue;
            }
            let Some(record) = crate::util::read_json_safe(entry.path()).await else { continue };
            if record.get("root").and_then(|v| v.as_str()) != Some(&root_norm) {
                continue;
            }
            if record.get("appliedAt").map(|v| v.is_null()).unwrap_or(true) {
                continue;
            }
            records.push(json!({
                "id": record.get("token"),
                "source": record.get("source"),
                "kind": record.get("kind").and_then(|v| v.as_str()).unwrap_or(""),
                "files": record.get("files").and_then(|v| v.as_array()).map(|f| f.len()).unwrap_or(0),
                "appliedAt": record.get("appliedAt"),
                "restoredAt": record.get("restoredAt").cloned().unwrap_or(Value::Null),
            }));
        }
        records.sort_by(|a, b| {
            b.get("appliedAt")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .cmp(a.get("appliedAt").and_then(|v| v.as_str()).unwrap_or(""))
        });
        Ok(json!({ "records": records }))
    }

    /// 读出一条安装记录。`undone` 表示要已经撤销过的。
    async fn recorded(&self, root: &str, id: &str, undone: bool) -> AppResult<Plan> {
        if id.len() != 32 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(AppError::new("无效汉化记录"));
        }
        no_links(&self.history_dir).await?;
        let record = crate::util::read_json_safe(self.history_dir.join(format!("{id}.json")))
            .await
            .ok_or_else(|| AppError::new("汉化记录不存在"))?;
        let root_norm = crate::util::normalize_path(Path::new(root)).to_string_lossy().to_string();
        let text = |value: &Value, field: &str| value.get(field).and_then(|v| v.as_str()).map(|s| s.to_string());
        if text(&record, "root").as_ref() != Some(&root_norm)
            || record.get("appliedAt").map(|v| v.is_null()).unwrap_or(true)
            || record.get("restoredAt").map(|v| v.is_null()).unwrap_or(true) == undone
        {
            return Err(AppError::new("记录不属于当前目标或已恢复"));
        }
        let files = record.get("files").and_then(|v| v.as_array()).map(Vec::as_slice).unwrap_or_default();
        Ok(Plan {
            token: id.to_string(),
            root: root_norm,
            source: text(&record, "source").unwrap_or_default(),
            kind: text(&record, "kind").unwrap_or_default(),
            files: files
                .iter()
                .map(|f| FilePlan {
                    relative_path: text(f, "relativePath").unwrap_or_default(),
                    before: text(f, "before"),
                    before_hash: text(f, "beforeHash"),
                    after: text(f, "after"),
                    after_hash: text(f, "afterHash"),
                })
                .collect(),
            created_at: chrono::Utc::now().timestamp_millis(),
        })
    }

    pub async fn restore(&self, root: &str, id: &str) -> AppResult<Value> {
        self.occupy().await?;
        let result = async {
            let mut plan = self.recorded(root, id, false).await?;
            let done = self.commit(&mut plan, true).await?;
            if plan.kind == "patch" {
                // 汉化插件自己的文件夹，撤销后不留空的
                for file in plan.files.iter().filter(|f| f.before.is_none()) {
                    crate::util::remove_empty_parents_up_to(&Path::new(root).join(&file.relative_path), Path::new(root)).await;
                }
            }
            Ok(done)
        }
        .await;
        *self.busy.lock().await = false;
        result
    }

    /// 撤销过的记录重新装上：撤销「换回原版」时用。文件和当时撤销后的不一样就不动。
    pub async fn redo(&self, root: &str, id: &str) -> AppResult<Value> {
        self.occupy().await?;
        let result = async {
            let mut plan = self.recorded(root, id, true).await?;
            self.commit(&mut plan, false).await
        }
        .await;
        *self.busy.lock().await = false;
        result
    }
}
