//! 升级模组时的两个判断：新文件写到哪里（已停用的模组写到停用目录），哪些旧文件可以清理。
//!
//! 清单始终记录「启用时」的相对路径（见 `mods.rs`），停用只是把模组项搬到停用目录，
//! 所以读写清单里的路径前都要先换算成实际位置。

use crate::archive::{strip_archive_ext, useful_hint};
use crate::config::{load_config, project_from_config, Project};
use crate::detect::{
    protected_patchers, protected_plugins, server_disabled_rels, server_mods_rel, PATCHERS_DISABLED_REL,
    PATCHERS_REL, PLUGINS_DISABLED_REL, PLUGINS_REL, SERVER_BASES,
};
use crate::error::{AppError, AppResult};
use crate::install_tx::mtime_ms;
use crate::library::{link_of, mod_keys, record_of, Library};
use crate::mods::manifest_matches_project;
use crate::paths::Paths;
use crate::source::Source;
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

    /// 路径属于哪个模组项（所在目录的序号，小写名称），不在模组目录里时为 None。
    fn item(&self, rel: &str) -> Option<(usize, String)> {
        self.split(rel).map(|entry| entry.key())
    }

    /// 文件全部被跳过、一个都没有写入的模组项，不再算作这次安装的组件。
    pub fn drop_skipped_keys(
        &self,
        skipped: &[String],
        written: &[String],
        server: &mut Vec<String>,
        client: &mut Vec<String>,
        patcher: &mut Vec<String>,
    ) {
        let kept: HashSet<_> = written.iter().filter_map(|rel| self.item(rel)).collect();
        for (dir, name) in skipped.iter().filter_map(|rel| self.item(rel)).filter(|item| !kept.contains(item)) {
            let keys = match self.dirs[dir].rel.as_str() {
                PLUGINS_REL => &mut *client,
                PATCHERS_REL => &mut *patcher,
                _ => &mut *server,
            };
            keys.retain(|key| key.to_lowercase() != name);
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
    /// 清单文件。手动装的模组没有清单，`manifest` 是按现场文件合成的，这里为空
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

pub async fn read_dir_manifests(dir: &Path) -> AppResult<Vec<(PathBuf, Value)>> {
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

/// 本次安装涉及哪一侧，决定能取代哪些旧清单。
#[derive(Clone, Copy)]
pub enum Scope<'a> {
    /// 压缩包两侧都有
    Both,
    /// 压缩包本身只有这一侧。另一侧单独装的清单是分开发布的另一半，不是旧版本
    Archive(&'a str),
    /// 用户只装这一侧，压缩包里可能还有另一侧
    Selected(&'a str),
}

impl Scope<'_> {
    fn replaces(self, manifest: &Value) -> bool {
        match self {
            Scope::Both => true,
            Scope::Archive(side) => {
                only_side(manifest, side) || !only_side(manifest, if side == "server" { "client" } else { "server" })
            }
            Scope::Selected(side) => only_side(manifest, side),
        }
    }
}

/// 同一来源的模组装在同一目录的清单。
#[derive(Default)]
pub struct Installed {
    /// 将被本次安装取代
    pub old: Vec<OldVersion>,
    /// 分开发布的另一侧，保持不动
    pub other_half: bool,
}

pub async fn old_versions(
    paths: &Paths,
    project: &Project,
    source: Option<&Source>,
    scope: Scope<'_>,
) -> AppResult<Installed> {
    let mut out = Installed::default();
    let Some(source) = source else { return Ok(out) };
    let mut manifests = read_dir_manifests(&paths.manifest_dir(&project.id)).await?;
    manifests.retain(|(_, m)| manifest_matches_project(m, Path::new(&project.path)));
    identify_by_download(paths, manifests.iter_mut().map(|(_, m)| m)).await;
    let managed: HashSet<String> = manifests.iter().flat_map(|(_, m)| mod_keys(m)).collect();
    let unmanaged = crate::links::unmanaged_versions(paths, project, source, &managed).await;
    manifests.extend(unmanaged.into_iter().map(|m| (PathBuf::new(), m)));
    for (file, manifest) in manifests {
        if Source::of_manifest(&manifest).as_ref() != Some(source) {
            continue;
        }
        if scope.replaces(&manifest) {
            out.old.push(OldVersion { file, manifest });
        } else if matches!(scope, Scope::Archive(_)) {
            out.other_half = true;
        }
    }
    Ok(out)
}

/// v2.16.0 及更早从压缩包列表安装时没有记下来源，按下载记录补认。
/// 只改读进内存的清单，安装成功后它们会被新清单取代，失败则保持原样。
/// 要求：装的时候下载记录已经存在、压缩包至今没变过、清单里的模组项都来自这个压缩包。
pub async fn identify_by_download(paths: &Paths, manifests: impl Iterator<Item = &mut Value>) {
    // 用户取消过关联的不再自动认回来
    let unlinked = |m: &Value| m.get("forgeUnlinked").and_then(Value::as_bool) == Some(true);
    let mut unknown: Vec<&mut Value> = manifests.filter(|m| !is_confirmed(m) && !unlinked(m)).collect();
    if unknown.is_empty() {
        return;
    }
    let library = Library::new(paths);
    let downloads = library.downloads(&load_config(paths).await.archive_dir).await;
    for manifest in &mut unknown {
        let text = |value: &Value, field: &str| value.get(field).and_then(Value::as_str).unwrap_or("").to_string();
        let Some(record) = record_of(&downloads, &text(manifest, "archive")) else { continue };
        let time = |value: &str| chrono::DateTime::parse_from_rfc3339(value).ok();
        let (Some(downloaded), Some(installed)) =
            (time(&text(record, "completedAt")), time(&text(manifest, "installedAt")))
        else {
            continue;
        };
        let Some(link) = link_of(record) else { continue };
        let keys = mod_keys(manifest);
        if downloaded > installed || keys.is_empty() {
            continue;
        }
        let from_archive = library
            .archive_keys(Path::new(&text(record, "path")))
            .await
            .is_some_and(|known| keys.is_subset(&known));
        if from_archive {
            match link.id {
                // 下载记录里没有 Forge 上的模组名，清单里已有的留着
                Source::Forge(id) => {
                    manifest["forgeId"] = Value::from(id);
                    manifest["forgeVersion"] = Value::from(link.version);
                }
                Source::GitHub(_) => link.write(manifest),
            }
        }
    }
}

/// 版本字段只在从 Forge / GitHub 下载安装或用户手动关联时写入；
/// 只有 `forgeId` 的清单来自按名称匹配，可能匹配到别的模组。
pub fn is_confirmed(manifest: &Value) -> bool {
    ["forgeVersion", "githubVersion"]
        .iter()
        .any(|field| manifest.get(field).and_then(Value::as_str).is_some_and(|v| !v.is_empty()))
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
    pub source: Option<&'a Source>,
    /// 本次安装的来源是否可靠（从 Forge 或 GitHub 下载，或用户手动关联）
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

pub fn real_key(path: &Path) -> String {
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
        } else if crate::detect::core_owner_of_rel(item.rel).is_some()
            || entry.as_ref().is_some_and(|e| {
                let top = e.top.to_lowercase();
                layout.dirs[e.dir].protected.iter().any(|p| *p == top)
            })
        {
            Some(("SPT 自带文件", true))
        } else if is_user_config(item.rel) {
            Some(("用户配置", true))
        } else if entry.is_none() {
            Some(("不在模组目录里，可能是游戏或其他工具的文件", true))
        } else if !is_code(item.rel) && item.installed_at.is_none() {
            Some(("没有安装记录，无法确认有没有改动过", true))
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
    owners_of(input.paths, input.project, input.old, input.source, candidates).await
}

/// 用压缩包文件名，或名称加组件认出同一个模组。没有来源编号的包（本地压缩包）重装时只能靠它们，
/// 否则会把自己上一次安装的文件当成「别的模组」的。
#[derive(Debug, Clone, Default)]
pub struct ModId {
    source: Option<Source>,
    name: Option<String>,
    archive: Option<String>,
    /// 压缩包改过名时，原来的文件名
    origin: Option<String>,
    keys: HashSet<String>,
}

impl ModId {
    /// `keys` 是 [`mod_keys`] 的结果
    pub fn new(source: Option<Source>, name: &str, archive: &str, keys: HashSet<String>) -> Self {
        // `release.zip` 这类通用名不能说明是同一个模组
        let key = |text: String| useful_hint(&Some(text)).map(|t| t.to_lowercase());
        Self { source, name: key(name.to_string()), archive: key(strip_archive_ext(archive)), origin: None, keys }
    }

    fn of(manifest: &Value) -> Self {
        let text = |field: &str| manifest.get(field).and_then(Value::as_str).unwrap_or("");
        let id = Self::new(Source::of_manifest(manifest), text("name"), text("archive"), mod_keys(manifest));
        let origin = Self::new(None, "", text("archiveOrigin"), HashSet::new()).archive;
        Self { origin, ..id }
    }

    pub fn same(&self, other: &Self) -> bool {
        (self.source.is_some() && self.source == other.source)
            // 没有元数据的包，名称取自第一个组件，可能只是大家都附带的公共库，所以还要求组件完全一致
            || (self.name.is_some() && self.name == other.name && self.keys == other.keys)
            || [&self.archive, &self.origin].into_iter().flatten().any(|a| [&other.archive, &other.origin].into_iter().flatten().any(|b| a == b))
    }
}

/// 哪些文件（按实际位置）还记在别的模组清单里：实际位置 → 那个模组的名字。
/// `old` 是这次要被取代的旧清单，不算「别的模组」；其他端里同一来源的模组也不算。
pub async fn owners_of<'a>(
    paths: &Paths,
    project: &Project,
    old: &[OldVersion],
    source: Option<&Source>,
    candidates: impl Iterator<Item = &'a str>,
) -> AppResult<HashMap<String, String>> {
    let all = all_owners(paths, project, old, source, None, candidates).await?;
    Ok(all.into_iter().filter_map(|(key, names)| Some((key, names.into_iter().next()?))).collect())
}

/// 同 [`owners_of`]，但列出每个文件的全部所属模组。给出 `me` 时，看起来就是同一个模组的清单也不算。
pub async fn all_owners<'a>(
    paths: &Paths,
    project: &Project,
    old: &[OldVersion],
    source: Option<&Source>,
    me: Option<&ModId>,
    candidates: impl Iterator<Item = &'a str>,
) -> AppResult<HashMap<String, Vec<String>>> {
    let names: HashSet<String> = candidates
        .filter_map(|rel| Path::new(rel).file_name().map(|n| n.to_string_lossy().to_lowercase()))
        .collect();
    let replaced: HashSet<&PathBuf> = old.iter().map(|o| &o.file).collect();
    let config = load_config(paths).await;
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    let mut projects = vec![project.id.clone()];
    if let Ok(mut entries) = tokio::fs::read_dir(&paths.manifest_root).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let id = entry.file_name().to_string_lossy().to_string();
            if id != project.id && entry.path().is_dir() {
                projects.push(id);
            }
        }
    }
    for id in projects {
        let current = id == project.id;
        let default_root = if current {
            Some(project.path.clone())
        } else {
            project_from_config(&config, &id).map(|p| p.path)
        };
        for (file, manifest) in read_dir_manifests(&paths.manifest_dir(&id)).await? {
            let same_mod = source.is_some() && Source::of_manifest(&manifest).as_ref() == source;
            if replaced.contains(&file) || (!current && same_mod) {
                continue;
            }
            if me.is_some_and(|me| me.same(&ModId::of(&manifest))) {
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
                    let owners = out.entry(real_key(&normalize_path(&layout.physical(rel)))).or_default();
                    if !owners.iter().any(|known| known == name) {
                        owners.push(name.to_string());
                    }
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
