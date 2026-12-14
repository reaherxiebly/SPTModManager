//! 升级模组时的两个判断：新文件写到哪里（已停用的模组写到停用目录），哪些旧文件可以清理。
//!
//! 清单始终记录「启用时」的相对路径（见 `mods.rs`），停用只是把模组项搬到停用目录，
//! 所以读写清单里的路径前都要先换算成实际位置。

use crate::config::{load_config, project_from_config, Project};
use crate::detect::{
    protected_patchers, protected_plugins, server_disabled_rels, server_mods_rel, PATCHERS_DISABLED_REL,
    PATCHERS_REL, PLUGINS_DISABLED_REL, PLUGINS_REL, SERVER_BASES,
};
use crate::error::{AppError, AppResult};
use crate::install_tx::mtime_ms;
use crate::mods::manifest_matches_project;
use crate::paths::Paths;
use crate::util::{assert_inside, is_link, normalize_path, read_json_safe, real_path, win_key};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------- 目录布局

struct ModDir {
    rel: String,
    disabled: Vec<String>,
    protected: &'static [&'static str],
}

/// 直接存放模组项的目录。`SPT_Runtime`（4.1 / 5.0）和 `SPT`（4.0）都列出：
/// 原地升级过 SPT 的目录，旧清单可能记录着另一种布局。
pub struct ModLayout {
    root: PathBuf,
    dirs: Vec<ModDir>,
}

/// 模组项：所在目录的序号、名称，以及文件在模组项内的路径（模组项本身是单个文件时为 None）。
struct Entry {
    dir: usize,
    top: String,
    rest: Option<PathBuf>,
}

impl Entry {
    fn key(&self) -> (usize, String) {
        (self.dir, self.top.to_lowercase())
    }
}

/// 本次安装的写入位置。
#[derive(Default)]
pub struct Placement {
    /// 模组项 → 停用目录
    redirect: HashMap<(usize, String), String>,
    /// 保持停用的模组项
    pub kept_disabled: Vec<String>,
    /// 启用目录与停用目录里同时存在的模组项：只更新启用的那份
    pub duplicates: Vec<String>,
}

impl ModLayout {
    pub fn new(root: &Path) -> Self {
        let mut dirs = vec![
            ModDir {
                rel: PLUGINS_REL.into(),
                disabled: vec![PLUGINS_DISABLED_REL.into()],
                protected: protected_plugins(),
            },
            ModDir {
                rel: PATCHERS_REL.into(),
                disabled: vec![PATCHERS_DISABLED_REL.into()],
                protected: protected_patchers(),
            },
        ];
        for base in SERVER_BASES {
            dirs.push(ModDir { rel: server_mods_rel(base), disabled: server_disabled_rels(base), protected: &[] });
            // 4.1 起服务端另有 user\patchers，一个模组一个文件夹，没有对应的停用目录
            dirs.push(ModDir { rel: format!("{base}\\user\\patchers"), disabled: Vec::new(), protected: &[] });
        }
        Self { root: normalize_path(root), dirs }
    }

    fn split(&self, rel: &str) -> Option<Entry> {
        let key = win_key(rel);
        let (dir, found) = self
            .dirs
            .iter()
            .enumerate()
            .find(|(_, d)| key.starts_with(&format!("{}\\", win_key(&d.rel))))?;
        let mut rest = Path::new(rel).components().skip(Path::new(&found.rel).components().count());
        let top = rest.next()?.as_os_str().to_string_lossy().to_string();
        let rest: PathBuf = rest.collect();
        Some(Entry { dir, top, rest: (!rest.as_os_str().is_empty()).then_some(rest) })
    }

    fn enabled_exists(&self, entry: &Entry) -> bool {
        self.root.join(&self.dirs[entry.dir].rel).join(&entry.top).exists()
    }

    fn disabled_in(&self, entry: &Entry) -> Option<&String> {
        self.dirs[entry.dir].disabled.iter().find(|rel| self.root.join(rel).join(&entry.top).exists())
    }

    fn join(&self, dir_rel: &str, entry: &Entry) -> PathBuf {
        let path = self.root.join(dir_rel).join(&entry.top);
        match &entry.rest {
            Some(rest) => path.join(rest),
            None => path,
        }
    }

    /// 清单路径对应的实际位置：模组项只存在于停用目录时指向那里。
    pub fn physical(&self, rel: &str) -> PathBuf {
        if let Some(entry) = self.split(rel) {
            if !self.enabled_exists(&entry) {
                if let Some(dir) = self.disabled_in(&entry) {
                    return self.join(dir, &entry);
                }
            }
        }
        self.root.join(rel)
    }

    /// 决定每个模组项写到启用目录还是停用目录：
    /// 已有的按现状；新版才出现的，跟随旧版同类组件的状态，没有同类时跟随整个模组。
    pub fn placement<'a>(
        &self,
        new_rels: impl Iterator<Item = &'a str>,
        old_rels: impl Iterator<Item = &'a str>,
    ) -> Placement {
        let mut old: HashMap<(usize, String), (bool, Option<String>)> = HashMap::new();
        for entry in old_rels.filter_map(|rel| self.split(rel)) {
            old.entry(entry.key())
                .or_insert_with(|| (self.enabled_exists(&entry), self.disabled_in(&entry).cloned()));
        }
        // 有旧组件留存，且全部处于停用状态时，返回其中一个停用目录
        let all_disabled = |same_dir: Option<usize>| -> Option<(usize, String)> {
            let mut found = None;
            for ((dir, _), (enabled, disabled)) in &old {
                if same_dir.is_some_and(|d| d != *dir) {
                    continue;
                }
                if *enabled {
                    return None;
                }
                if let Some(rel) = disabled {
                    found = Some((*dir, rel.clone()));
                }
            }
            found
        };
        let has_old = |dir: usize| old.iter().any(|((d, _), (en, dis))| *d == dir && (*en || dis.is_some()));

        let mut out = Placement::default();
        let mut seen = HashSet::new();
        for entry in new_rels.filter_map(|rel| self.split(rel)) {
            if !seen.insert(entry.key()) {
                continue;
            }
            let disabled = self.disabled_in(&entry).cloned();
            if self.enabled_exists(&entry) {
                if disabled.is_some() {
                    out.duplicates.push(entry.top.clone());
                }
                continue;
            }
            let target = disabled.or_else(|| {
                let dir = entry.dir;
                if has_old(dir) {
                    all_disabled(Some(dir)).map(|(_, rel)| rel)
                } else {
                    all_disabled(None).and_then(|_| self.dirs[dir].disabled.first().cloned())
                }
            });
            if let Some(rel) = target {
                out.kept_disabled.push(entry.top.clone());
                out.redirect.insert(entry.key(), rel);
            }
        }
        out
    }

    /// 新文件的写入位置。
    pub fn target(&self, placement: &Placement, rel: &str) -> PathBuf {
        if let Some(entry) = self.split(rel) {
            if let Some(dir) = placement.redirect.get(&entry.key()) {
                return self.join(dir, &entry);
            }
        }
        self.root.join(rel)
    }
}

/// 路径在游戏目录内经过的最外层链接（不含游戏目录本身，也不含文件自己）。
fn link_above(root: &Path, path: &Path) -> Option<PathBuf> {
    let mut found = None;
    let mut cur = path.parent();
    while let Some(dir) = cur {
        if dir == root || !crate::util::is_under(root, dir) {
            break;
        }
        if is_link(dir) {
            found = Some(dir.to_path_buf());
        }
        cur = dir.parent();
    }
    found
}

// ---------------------------------------------------------------- 旧版本清单

/// 将被本次安装取代的旧清单。
pub struct OldVersion {
    pub file: PathBuf,
    pub manifest: Value,
}

fn strings<'a>(manifest: &'a Value, field: &str) -> impl Iterator<Item = &'a str> {
    manifest.get(field).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str)
}

impl OldVersion {
    pub fn files(&self) -> impl Iterator<Item = &str> {
        strings(&self.manifest, "files")
    }

    /// 来源可靠时，旧版本自己的文件（不含更早版本留下的），用来判断它是启用还是停用。
    pub fn own_files(&self) -> Vec<&str> {
        if !is_confirmed(&self.manifest) {
            return Vec::new();
        }
        let leftover: HashSet<String> = strings(&self.manifest, "retainedFiles").map(win_key).collect();
        self.files().filter(|rel| !leftover.contains(&win_key(rel))).collect()
    }
}

fn is_server_rel(rel: &str) -> bool {
    let key = win_key(rel);
    key.starts_with("user\\") || SERVER_BASES.iter().any(|b| key.starts_with(&format!("{}\\", win_key(b))))
}

/// 清单是否只含某一侧的内容。只安装单侧时，只能取代同一侧的旧清单，不能动另一侧的记录。
fn only_side(manifest: &Value, side: &str) -> bool {
    let server = side == "server";
    let other: &[&str] = if server { &["clientKeys", "patcherKeys"] } else { &["serverKeys"] };
    other.iter().all(|field| strings(manifest, field).next().is_none())
        && strings(manifest, "files").all(|rel| is_server_rel(rel) == server)
}

async fn read_dir_manifests(dir: &Path) -> AppResult<Vec<(PathBuf, Value)>> {
    use std::io::ErrorKind;
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(entries) => entries,
        Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => return Ok(Vec::new()),
        Err(err) => return Err(AppError::new(format!("无法读取安装清单 {}: {err}", dir.display()))),
    };
    let mut out = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "json") {
            if let Some(value) = read_json_safe(&path).await {
                out.push((path, value));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// 同一 Forge 模组装在同一目录的旧清单。
pub async fn old_versions(
    paths: &Paths,
    project: &Project,
    forge_id: Option<u64>,
    side: Option<&str>,
) -> AppResult<Vec<OldVersion>> {
    let Some(forge_id) = forge_id else { return Ok(Vec::new()) };
    Ok(read_dir_manifests(&paths.manifest_dir(&project.id))
        .await?
        .into_iter()
        .filter(|(_, m)| {
            m.get("forgeId").and_then(Value::as_u64) == Some(forge_id)
                && manifest_matches_project(m, Path::new(&project.path))
                && side.is_none_or(|s| only_side(m, s))
        })
        .map(|(file, manifest)| OldVersion { file, manifest })
        .collect())
}

/// `forgeVersion` 只在从 Forge 下载安装或用户手动关联时写入；
/// 只有 `forgeId` 的清单来自按名称匹配，可能匹配到别的模组。
fn is_confirmed(manifest: &Value) -> bool {
    manifest.get("forgeVersion").and_then(Value::as_str).is_some_and(|v| !v.is_empty())
}

// ---------------------------------------------------------------- 旧文件

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RetainedFile {
    pub path: String,
    pub reason: String,
}

#[derive(Default)]
pub struct StalePlan {
    /// 可以删除的旧文件（清单路径，实际位置）
    pub remove: Vec<(String, PathBuf)>,
    /// 这次决定保留、需要告诉用户的旧文件
    pub retained: Vec<RetainedFile>,
    /// 仍归本模组、要写进新清单 `files` 的旧文件（卸载时一并删除）
    pub keep_in_manifest: Vec<String>,
    /// 已经决定保留的文件，以后升级不再重新判断（写进新清单 `retainedFiles`）
    pub settled: Vec<String>,
    /// 旧版独有的模组文件夹
    pub prune: Vec<PathBuf>,
}

pub struct StaleInput<'a> {
    pub paths: &'a Paths,
    pub project: &'a Project,
    pub layout: &'a ModLayout,
    pub old: &'a [OldVersion],
    pub forge_id: Option<u64>,
    /// 本次安装的来源是否可靠（从 Forge 下载，或用户手动关联）
    pub confirmed: bool,
    /// 新版本的文件（清单路径）与写入位置
    pub new_rels: &'a [String],
    pub new_targets: &'a [PathBuf],
}

fn extension(rel: &str) -> String {
    Path::new(rel).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// 程序文件：旧版留着会和新版一起被加载，也不会是用户配置。
fn is_code(rel: &str) -> bool {
    matches!(extension(rel).as_str(), "dll" | "exe" | "pdb")
}

/// 是否像用户配置：`BepInEx\config`、模组目录里的 config 等文件夹，或配置类文件名。
pub fn is_user_config(rel: &str) -> bool {
    if is_code(rel) {
        return false;
    }
    let key = win_key(rel);
    if key.starts_with("bepinex\\config\\") {
        return true;
    }
    const DIRS: &[&str] = &[
        "config", "configs", "cfg", "configuration", "settings", "preset", "presets", "profile", "profiles",
        "userdata", "user_data", "save", "saves",
    ];
    let parts: Vec<&str> = key.split('\\').collect();
    let (name, dirs) = parts.split_last().unwrap_or((&"", &[]));
    if dirs.iter().any(|d| DIRS.contains(d)) {
        return true;
    }
    let ext = extension(rel);
    if matches!(ext.as_str(), "cfg" | "ini" | "conf" | "config" | "toml" | "properties") {
        return true;
    }
    matches!(ext.as_str(), "json" | "jsonc" | "json5" | "xml" | "yaml" | "yml" | "txt")
        && ["config", "setting", "preset", "preference"].iter().any(|word| name.contains(word))
}

fn real_key(path: &Path) -> String {
    // 只解析上级目录：文件自己是符号链接时，要比较的是链接所在的位置
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => win_key(&real_path(parent).join(name).to_string_lossy()),
        _ => win_key(&path.to_string_lossy()),
    }
}

/// 判断旧版本的每个文件该删除还是保留。拿不准的一律保留并说明原因。
pub async fn plan_stale(input: StaleInput<'_>) -> AppResult<StalePlan> {
    let mut out = StalePlan::default();
    let layout = input.layout;
    let root = &layout.root;
    let new_keys: HashSet<String> = input.new_rels.iter().map(|r| win_key(r)).collect();

    struct Candidate<'a> {
        rel: &'a str,
        installed_at: Option<i64>,
        confirmed: bool,
        settled: bool,
    }
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for old in input.old {
        let installed_at = old
            .manifest
            .get("installedAt")
            .and_then(Value::as_str)
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
            .map(|t| t.timestamp_millis());
        let settled: HashSet<String> = strings(&old.manifest, "retainedFiles").map(win_key).collect();
        let confirmed = is_confirmed(&old.manifest);
        for rel in old.files() {
            let key = win_key(rel);
            if new_keys.contains(&key) {
                continue;
            }
            match index.get(&key) {
                Some(&at) => {
                    let known: &mut Candidate = &mut candidates[at];
                    known.installed_at = known.installed_at.max(installed_at);
                    known.confirmed &= confirmed;
                    known.settled |= settled.contains(&key);
                }
                None => {
                    index.insert(key.clone(), candidates.len());
                    candidates.push(Candidate { rel, installed_at, confirmed, settled: settled.contains(&key) });
                }
            }
        }
    }
    if candidates.is_empty() {
        return Ok(out);
    }

    // 旧版有 DLL 而新包一个都没有：多半是只含配置或资源的补丁包，不是完整的新版本
    let has_dll = |rel: &str| extension(rel) == "dll";
    let patch_only =
        !input.new_rels.iter().any(|r| has_dll(r)) && input.old.iter().flat_map(|o| o.files()).any(has_dll);
    let new_real: HashSet<String> = input.new_targets.iter().map(|p| real_key(p)).collect();
    let owners = other_owners(&input, candidates.iter().map(|c| c.rel)).await?;
    for item in &candidates {
        let rel = item.rel.to_string();
        let physical = normalize_path(&layout.physical(item.rel));
        if assert_inside(root, &physical).is_err() {
            continue; // 清单被改坏了，记录的路径不在游戏目录里
        }
        let Ok(meta) = std::fs::symlink_metadata(&physical) else { continue };
        let is_dir = std::fs::metadata(&physical).map(|m| m.is_dir()).unwrap_or(false);
        // 经由链接，旧路径与新路径可能是同一个文件（例如 SPT 指向 SPT_Runtime）
        if is_dir || new_real.contains(&real_key(&physical)) {
            continue;
        }
        if let Some(owner) = owners.get(&real_key(&physical)) {
            // 归另一个模组所有：从本模组的清单里去掉，卸载本模组时才不会误删
            out.retained.push(RetainedFile { path: rel, reason: format!("仍被「{owner}」使用") });
            continue;
        }
        if item.settled {
            out.keep_in_manifest.push(rel.clone());
            out.settled.push(rel);
            continue;
        }
        let entry = layout.split(item.rel);
        let modified = || {
            // 安装时间读不到就无法确认，按改动过处理
            item.installed_at.is_none_or(|at| mtime_ms(&meta) > at + 2_000)
        };
        // 第二项：以后升级时是否还需要重新判断
        let verdict = if !(input.confirmed && item.confirmed) {
            Some(("按名称匹配的来源，无法确认是同一个模组", true))
        } else if entry.as_ref().is_some_and(|e| {
            let top = e.top.to_lowercase();
            layout.dirs[e.dir].protected.iter().any(|p| *p == top)
        }) {
            Some(("SPT 自带文件", true))
        } else if is_user_config(item.rel) {
            Some(("用户配置", true))
        } else if entry.is_none() {
            Some(("不在模组目录里，可能是游戏或其他工具的文件", true))
        } else if !is_code(item.rel) && modified() {
            Some(("安装后改动过", true))
        } else if link_above(root, &physical).is_some() {
            Some(("所在目录是链接，可能与另一端共享", false))
        } else if patch_only {
            Some(("新版压缩包里没有程序文件，可能只是补丁包", false))
        } else {
            None
        };
        match verdict {
            Some((reason, settled)) => {
                out.retained.push(RetainedFile { path: rel.clone(), reason: reason.to_string() });
                out.keep_in_manifest.push(rel.clone());
                if settled {
                    out.settled.push(rel);
                }
            }
            None => out.remove.push((rel, physical)),
        }
    }

    // 旧版独有的模组文件夹：文件清掉后把空目录一并删除
    let new_tops: HashSet<(usize, String)> =
        input.new_rels.iter().filter_map(|r| layout.split(r)).map(|e| e.key()).collect();
    let mut seen = HashSet::new();
    for (rel, _) in &out.remove {
        let Some(entry) = layout.split(rel).filter(|e| e.rest.is_some()) else { continue };
        if new_tops.contains(&entry.key()) || !seen.insert(entry.key()) {
            continue;
        }
        let top = Entry { rest: None, ..entry };
        let dir = match (layout.enabled_exists(&top), layout.disabled_in(&top)) {
            (false, Some(disabled)) => layout.join(disabled, &top),
            _ => layout.join(&layout.dirs[top.dir].rel, &top),
        };
        if !is_link(&dir) && link_above(root, &dir).is_none() {
            out.prune.push(dir);
        }
    }
    Ok(out)
}

/// 候选旧文件里，还被其他安装清单引用的：实际位置 → 模组名。
/// 另一端的清单也要看（两端可能经链接共用同一个目录），但另一端的同一个模组不算「其他模组」。
async fn other_owners<'a>(
    input: &StaleInput<'_>,
    candidates: impl Iterator<Item = &'a str>,
) -> AppResult<HashMap<String, String>> {
    let names: HashSet<String> = candidates
        .filter_map(|rel| Path::new(rel).file_name().map(|n| n.to_string_lossy().to_lowercase()))
        .collect();
    let replaced: HashSet<&PathBuf> = input.old.iter().map(|o| &o.file).collect();
    let config = load_config(input.paths).await;
    let mut out = HashMap::new();
    let mut projects = vec![input.project.id.clone()];
    if let Ok(mut entries) = tokio::fs::read_dir(&input.paths.manifest_root).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let id = entry.file_name().to_string_lossy().to_string();
            if id != input.project.id && entry.path().is_dir() {
                projects.push(id);
            }
        }
    }
    for id in projects {
        let current = id == input.project.id;
        let default_root = if current {
            Some(input.project.path.clone())
        } else {
            project_from_config(&config, &id).map(|p| p.path)
        };
        for (file, manifest) in read_dir_manifests(&input.paths.manifest_dir(&id)).await? {
            let same_mod = input.forge_id.is_some() && manifest.get("forgeId").and_then(Value::as_u64) == input.forge_id;
            if replaced.contains(&file) || (!current && same_mod) {
                continue;
            }
            let saved = manifest.get("projectPath").and_then(Value::as_str).filter(|p| !p.is_empty());
            let Some(root) = saved.map(str::to_string).or_else(|| default_root.clone()) else { continue };
            let layout = ModLayout::new(Path::new(&root));
            let name = ["name", "archive"]
                .iter()
                .find_map(|f| manifest.get(*f).and_then(Value::as_str).filter(|s| !s.is_empty()))
                .unwrap_or("未命名模组");
            for rel in strings(&manifest, "files") {
                let hit = Path::new(rel)
                    .file_name()
                    .is_some_and(|n| names.contains(&n.to_string_lossy().to_lowercase()));
                if hit {
                    out.entry(real_key(&normalize_path(&layout.physical(rel)))).or_insert_with(|| name.to_string());
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_config_is_recognised() {
        for rel in [
            r"BepInEx\config\com.foo.cfg",
            r"SPT_Runtime\user\mods\Foo\config\anything.json",
            r"SPT\user\mods\Foo\Config\deep\a.json",
            r"SPT\user\mods\Foo\config.json",
            r"BepInEx\plugins\Foo\foo-settings.jsonc",
            r"BepInEx\plugins\Foo\Presets\hard.json",
            r"BepInEx\plugins\Foo\foo.ini",
        ] {
            assert!(is_user_config(rel), "{rel}");
        }
        for rel in [
            r"BepInEx\plugins\Foo\Foo.dll",
            r"BepInEx\plugins\Foo\config\Foo.Config.dll",
            r"SPT\user\mods\Foo\db\items.json",
            r"SPT\user\mods\Foo\package.json",
            r"BepInEx\plugins\Foo\foo.bundle",
        ] {
            assert!(!is_user_config(rel), "{rel}");
        }
    }

    #[test]
    fn single_sided_manifests_are_told_apart() {
        let client = serde_json::json!({ "clientKeys": ["A"], "serverKeys": [], "files": [r"BepInEx\plugins\A\a.dll"] });
        let both = serde_json::json!({
            "clientKeys": ["A"], "serverKeys": ["A"],
            "files": [r"BepInEx\plugins\A\a.dll", r"SPT\user\mods\A\a.dll"],
        });
        assert!(only_side(&client, "client") && !only_side(&client, "server"));
        assert!(!only_side(&both, "client") && !only_side(&both, "server"));
    }
}
