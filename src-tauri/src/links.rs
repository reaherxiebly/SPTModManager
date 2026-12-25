//! 已安装的模组来自哪里（Forge 上的模组，或 GitHub 项目，见 `source.rs`）、装的是哪个版本。
//!
//! - 有安装清单的模组：关联就写在清单里，和直接从那里安装的一样；
//! - 没有清单的模组（手动拷进去的）：记在 `<数据目录>\library\mod-links.json`，更新之后就有清单了，这里的记录随之删掉；
//! - 自动更新按来源编号记，也在这个文件里：清单每次升级都会换新的，记在清单里会丢。

use crate::config::{list_projects, Config, Project};
use crate::detect::{
    scan_client_mods, scan_server_mods, server_base_name, server_mods_rel, ModRow, PATCHERS_REL, PLUGINS_REL,
};
use crate::error::{AppError, AppResult};
use crate::library::mod_keys;
use crate::mods::manifest_matches_project;
use crate::paths::Paths;
use crate::source::{self, Link, Source};
use crate::upgrade::{identify_by_download, is_confirmed, read_dir_manifests, ModLayout};
use crate::util::{normalize_path, now_iso, read_json_safe, win_key, write_json_atomic};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use tokio::sync::Mutex;

/// 用户说不清装的是哪个版本：按旧版本处理，只要有适配的版本就能更新
pub const UNKNOWN_VERSION: &str = "?";

/// 读改写关联文件时用，避免两次操作互相覆盖
static STORE_LOCK: Mutex<()> = Mutex::const_new(());

/// 一个模组项（一端的服务端 / 客户端 / 预补丁）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    pub project: String,
    pub project_path: String,
    pub component: String,
    pub key: String,
    /// Forge 编号；来源是 GitHub 时为 0
    pub forge_id: u64,
    pub forge_name: String,
    /// GitHub 来源的编号、项目名和文件样子；来源是 Forge 时为空
    #[serde(skip_serializing_if = "String::is_empty")]
    pub github_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub github_repo: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub github_file: String,
    pub version: String,
    /// 关联时从模组文件或日志里识别到的版本。以后识别到的不一样了，说明用户自己换过文件
    pub scanned: String,
    pub linked_at: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Store {
    mods: Vec<Entry>,
    /// 自动更新的 Forge 模组
    auto: BTreeSet<u64>,
    /// 自动更新的 GitHub 来源
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    auto_github: BTreeSet<String>,
}

fn store_file(paths: &Paths) -> PathBuf {
    paths.data_dir.join("library").join("mod-links.json")
}

async fn load(paths: &Paths) -> Store {
    read_json_safe(store_file(paths)).await.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

async fn edit<T>(paths: &Paths, change: impl FnOnce(&mut Store) -> T) -> AppResult<T> {
    let _guard = STORE_LOCK.lock().await;
    let mut store = load(paths).await;
    let out = change(&mut store);
    write_json_atomic(store_file(paths), &serde_json::to_value(&store)?).await?;
    Ok(out)
}

/// 与 `library::mod_keys` 相同的写法，两边可以直接比较
pub fn item_key(component: &str, key: &str) -> String {
    format!("{component}Keys:{}", key.to_lowercase())
}

impl Entry {
    fn belongs_to(&self, project: &Project) -> bool {
        self.project == project.id
            && win_key(&self.project_path) == win_key(&normalize_path(Path::new(&project.path)).to_string_lossy())
    }

    fn is(&self, component: &str, key: &str) -> bool {
        self.component == component && self.key.to_lowercase() == key.to_lowercase()
    }

    fn source(&self) -> Option<Source> {
        if self.github_id.is_empty() { Some(self.forge_id).filter(|id| *id > 0).map(Source::Forge) } else { Source::parse(&self.github_id) }
    }

    fn link(&self) -> Option<Link> {
        let (name, file) = if self.github_id.is_empty() { (&self.forge_name, "") } else { (&self.github_repo, self.github_file.as_str()) };
        Some(Link { id: self.source()?, name: name.clone(), version: self.version.clone(), file: file.to_string() })
    }

    fn set_link(&mut self, link: &Link) {
        self.version = link.version.clone();
        match &link.id {
            Source::Forge(id) => (self.forge_id, self.forge_name) = (*id, link.name.clone()),
            Source::GitHub(id) => {
                (self.github_id, self.github_repo, self.github_file) = (id.clone(), link.name.clone(), link.file.clone())
            }
        }
    }
}

/// 一端全部模组项的关联。
pub struct EndLinks {
    manifests: Vec<(PathBuf, Value)>,
    /// 模组项 → 最近一次安装它的清单。同一个模组项可能留有多份清单，以最近一次为准
    newest: HashMap<String, usize>,
    entries: Vec<Entry>,
}

impl EndLinks {
    fn new(mut manifests: Vec<(PathBuf, Value)>, entries: Vec<Entry>) -> Self {
        let time = |m: &Value| m.get("installedAt").and_then(Value::as_str).unwrap_or("").to_string();
        manifests.sort_by_key(|(_, m)| time(m));
        let mut newest = HashMap::new();
        for (index, (_, manifest)) in manifests.iter().enumerate() {
            for key in mod_keys(manifest) {
                newest.insert(key, index);
            }
        }
        Self { manifests, newest, entries }
    }

    fn manifest_of(&self, component: &str, key: &str) -> Option<&(PathBuf, Value)> {
        self.newest.get(&item_key(component, key)).map(|index| &self.manifests[*index])
    }

    /// 有没有哪份记录提到这个来源，包括只按名称匹配到的。
    pub fn mentions(&self, id: &Source) -> bool {
        self.entries.iter().any(|e| e.source().as_ref() == Some(id))
            || self.manifests.iter().any(|(_, m)| Source::of_manifest(m).as_ref() == Some(id))
    }

    /// 没有清单、单独记录的关联。
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// `scanned` 为现在识别到的版本，识别不到时传空字符串。
    pub fn find(&self, component: &str, key: &str, scanned: &str) -> Option<Link> {
        if let Some((_, manifest)) = self.manifest_of(component, key) {
            return is_confirmed(manifest).then(|| Link::of_manifest(manifest)).flatten();
        }
        let entry = self.entries.iter().find(|e| e.is(component, key))?;
        let replaced = !scanned.is_empty() && scanned != entry.scanned;
        let mut link = entry.link()?;
        if replaced {
            link.version = scanned.to_string();
        }
        Some(link)
    }
}

/// 读取一端的关联。
pub async fn read_end(paths: &Paths, project: &Project) -> AppResult<EndLinks> {
    let mut manifests = read_dir_manifests(&paths.manifest_dir(&project.id)).await?;
    manifests.retain(|(_, m)| manifest_matches_project(m, Path::new(&project.path)));
    identify_by_download(paths, manifests.iter_mut().map(|(_, m)| m)).await;
    let entries = load(paths).await.mods.into_iter().filter(|e| e.belongs_to(project)).collect();
    Ok(EndLinks::new(manifests, entries))
}

/// 一个目录换了端（见 `role.rs`）：没有清单的关联跟着改名。
pub async fn change_end(paths: &Paths, from: &str, to: &str, root: &Path) -> AppResult<()> {
    let root = win_key(&normalize_path(root).to_string_lossy());
    let here = |e: &Entry, end: &str| e.project == end && win_key(&e.project_path) == root;
    if !load(paths).await.mods.iter().any(|e| here(e, from)) {
        return Ok(());
    }
    edit(paths, |store| {
        // 那一端以前就管过这个目录时，留下的旧记录作废
        store.mods.retain(|e| !here(e, to));
        store.mods.iter_mut().filter(|e| here(e, from)).for_each(|e| e.project = to.to_string());
    })
    .await
}

/// 扫描一端的全部模组项。
pub async fn scan(project: &Project) -> Vec<ModRow> {
    let mut rows = scan_server_mods(&project.path).await;
    rows.extend(scan_client_mods(&project.path).await);
    rows
}

/// 要关联的模组项。
pub struct Target {
    pub project: Project,
    pub component: String,
    pub key: String,
}

/// 把模组项关联到 Forge 模组或 GitHub 项目。
pub async fn link(paths: &Paths, targets: &[Target], link: &Link) -> AppResult<()> {
    if link.version.trim().is_empty() || targets.is_empty() {
        return Err(AppError::new("请选择对应的来源和现在装的版本"));
    }
    // 安装过程会替换清单，等它做完再改
    let _guard = crate::install_tx::lock().await;
    let mut scans: HashMap<String, Vec<ModRow>> = HashMap::new();
    let mut entries = Vec::new();
    for target in targets {
        let end = read_end(paths, &target.project).await?;
        if let Some((file, _)) = end.manifest_of(&target.component, &target.key) {
            let mut manifest = read_json_safe(file)
                .await
                .ok_or_else(|| AppError::new(format!("读不到安装清单: {}", file.display())))?;
            link.write(&mut manifest);
            manifest["projectPath"] = json!(normalize_path(Path::new(&target.project.path)).to_string_lossy());
            write_json_atomic(file, &manifest).await?;
            continue;
        }
        if !scans.contains_key(&target.project.id) {
            scans.insert(target.project.id.clone(), scan(&target.project).await);
        }
        let row = scans[&target.project.id]
            .iter()
            .find(|r| r.component == target.component && r.key.to_lowercase() == target.key.to_lowercase())
            .ok_or_else(|| AppError::new(format!("没有找到 {}，请刷新模组列表", target.key)))?;
        if row.protected {
            return Err(AppError::new("SPT 自带的组件不能关联"));
        }
        let mut entry = Entry {
            project: target.project.id.clone(),
            project_path: normalize_path(Path::new(&target.project.path)).to_string_lossy().to_string(),
            component: row.component.clone(),
            key: row.key.clone(),
            scanned: row.version.clone(),
            linked_at: now_iso(),
            ..Default::default()
        };
        entry.set_link(link);
        entries.push(entry);
    }
    if !entries.is_empty() {
        edit(paths, |store| {
            for entry in entries {
                store.mods.retain(|e| {
                    !(e.project == entry.project && e.project_path == entry.project_path && e.is(&entry.component, &entry.key))
                });
                store.mods.push(entry);
            }
        })
        .await?;
    }
    Ok(())
}

/// 取消关联：之后只能手动更新。已经装好的文件不动。
pub async fn unlink(paths: &Paths, config: &Config, targets: &[Target]) -> AppResult<()> {
    let _guard = crate::install_tx::lock().await;
    let mut ids = HashSet::new();
    for target in targets {
        let end = read_end(paths, &target.project).await?;
        if let Some(link) = end.find(&target.component, &target.key, "") {
            ids.insert(link.id);
        }
        let Some((file, _)) = end.manifest_of(&target.component, &target.key) else { continue };
        let Some(mut manifest) = read_json_safe(file).await else { continue };
        source::clear(&mut manifest);
        // 压缩包还在的话，下载记录仍能认出它，记下来免得又自动关联上
        manifest["forgeUnlinked"] = json!(true);
        write_json_atomic(file, &manifest).await?;
    }
    edit(paths, |store| {
        store.mods.retain(|e| !targets.iter().any(|t| e.belongs_to(&t.project) && e.is(&t.component, &t.key)));
    })
    .await?;
    // 没有别的模组项还关联着它，自动更新也一并关掉
    for project in list_projects(config) {
        let end = read_end(paths, &project).await?;
        for (_, manifest) in &end.manifests {
            if let Some(id) = Source::of_manifest(manifest).filter(|_| is_confirmed(manifest)) {
                ids.remove(&id);
            }
        }
        for id in end.entries.iter().filter_map(Entry::source) {
            ids.remove(&id);
        }
    }
    if !ids.is_empty() {
        edit(paths, |store| ids.iter().for_each(|id| store.set_auto(id, false))).await?;
    }
    Ok(())
}

impl Store {
    fn set_auto(&mut self, id: &Source, on: bool) {
        match id {
            Source::Forge(id) if on => self.auto.insert(*id),
            Source::Forge(id) => self.auto.remove(id),
            Source::GitHub(id) if on => self.auto_github.insert(id.clone()),
            Source::GitHub(id) => self.auto_github.remove(id),
        };
    }
}

/// 开了自动更新的来源。
pub async fn auto_ids(paths: &Paths) -> BTreeSet<Source> {
    let store = load(paths).await;
    store.auto.into_iter().map(Source::Forge).chain(store.auto_github.into_iter().map(Source::GitHub)).collect()
}

pub async fn set_auto(paths: &Paths, id: &Source, on: bool) -> AppResult<()> {
    edit(paths, |store| store.set_auto(id, on)).await
}

/// 模组项被卸载或已经有了清单：去掉单独记录的关联。`keys` 的写法同 `library::mod_keys`。
pub async fn forget(paths: &Paths, project: &Project, keys: &HashSet<String>) {
    let stale = |e: &Entry| e.belongs_to(project) && keys.contains(&item_key(&e.component, &e.key));
    if load(paths).await.mods.iter().any(stale) {
        if let Err(err) = edit(paths, |store| store.mods.retain(|e| !stale(e))).await {
            crate::applog::warn("mods", format!("清理模组关联记录失败: {}", err.error));
        }
    }
}

/// 没有清单、但已经关联到这个来源的模组项，按现场文件合成旧清单，更新时才能清掉旧版的 DLL。
/// 不写 `installedAt`：不知道这些文件后来有没有改过，除了程序文件都会保留。
pub async fn unmanaged_versions(
    paths: &Paths,
    project: &Project,
    source: &Source,
    managed: &HashSet<String>,
) -> Vec<Value> {
    let mut out = Vec::new();
    for entry in load(paths).await.mods {
        let Some(link) = entry.link().filter(|l| l.id == *source) else { continue };
        if !entry.belongs_to(project)
            || managed.contains(&item_key(&entry.component, &entry.key))
        {
            continue;
        }
        let Some(files) = files_of(project, &entry.component, &entry.key).await else { continue }; // 模组已经不在了
        let files: Vec<String> = files.into_iter().map(|(rel, _)| rel).collect();
        let mut manifest = json!({
            "name": link.name,
            "serverKeys": [], "clientKeys": [], "patcherKeys": [],
            "files": files,
        });
        link.write(&mut manifest);
        manifest[format!("{}Keys", entry.component)] = json!([entry.key]);
        out.push(manifest);
    }
    out
}

/// 一个模组项的全部文件：（清单里的写法，实际位置）。停用的模组在停用目录里找；模组不在时返回 `None`。
pub async fn files_of(project: &Project, component: &str, key: &str) -> Option<Vec<(String, PathBuf)>> {
    let root = normalize_path(Path::new(&project.path));
    let layout = ModLayout::new(&root);
    let dir = match component {
        "server" => server_mods_rel(&server_base_name(&root).await),
        "patcher" => PATCHERS_REL.to_string(),
        _ => PLUGINS_REL.to_string(),
    };
    let rel = format!("{dir}\\{key}");
    let physical = layout.physical(&rel);
    let mut files = Vec::new();
    if physical.is_dir() {
        collect_files(&physical, &rel, &mut files);
    } else if physical.is_file() {
        files.push(rel);
    } else {
        return None;
    }
    Some(files.into_iter().map(|rel| (rel.clone(), layout.physical(&rel))).collect())
}

/// 目录里的普通文件，链接一律跳过：它们指向的内容不属于这个模组。
fn collect_files(dir: &Path, rel: &str, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let child = format!("{rel}\\{}", entry.file_name().to_string_lossy());
        if crate::util::is_link(&entry.path()) {
            continue;
        }
        if kind.is_dir() {
            collect_files(&entry.path(), &child, out);
        } else if kind.is_file() {
            out.push(child);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, version: &str, scanned: &str) -> Entry {
        Entry {
            component: "server".into(),
            key: key.into(),
            forge_id: 7,
            forge_name: "Foo".into(),
            version: version.into(),
            scanned: scanned.into(),
            ..Default::default()
        }
    }

    fn manifest(at: &str, extra: Value) -> (PathBuf, Value) {
        let mut m = json!({ "installedAt": at, "serverKeys": ["Foo"] });
        for (k, v) in extra.as_object().unwrap() {
            m[k] = v.clone();
        }
        (PathBuf::from(at), m)
    }

    #[test]
    fn the_latest_install_decides() {
        let linked = manifest("2026-01-01T00:00:00Z", json!({ "forgeId": 7, "forgeVersion": "1.0.0", "forgeName": "Foo" }));
        let guessed = manifest("2026-02-01T00:00:00Z", json!({ "forgeId": 9 }));
        // 只按名称匹配到的不算关联
        let end = EndLinks::new(vec![guessed.clone(), linked.clone()], vec![entry("Foo", "0.9.0", "")]);
        assert_eq!(end.find("server", "foo", ""), None);
        let end = EndLinks::new(vec![linked], vec![]);
        let link = end.find("server", "FOO", "").unwrap();
        assert_eq!((link.id, link.version.as_str()), (Source::Forge(7), "1.0.0"));
        assert!(end.find("client", "Foo", "").is_none());
    }

    #[test]
    fn a_changed_scan_means_the_user_replaced_the_files() {
        let end = EndLinks::new(vec![], vec![entry("Foo", "1.0.0", "1.0")]);
        let version = |scanned: &str| end.find("server", "Foo", scanned).unwrap().version;
        assert_eq!(version("1.0"), "1.0.0");
        assert_eq!(version(""), "1.0.0");
        assert_eq!(version("1.1.0"), "1.1.0");
    }
}
