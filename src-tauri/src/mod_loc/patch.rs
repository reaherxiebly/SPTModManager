//! 带程序文件的汉化：独立的汉化插件，和替换模组本体的汉化版。
//!
//! 装过什么记在 `<数据目录>\library\mod-loc-patches.json`，按游戏目录分开。记录只说明装过，
//! 现在还在不在以磁盘上的文件为准，所以撤销、手动删除、模组更新之后都不用改记录。
//! 不是用管理器装的汉化插件也认得出来：它会声明依赖那个模组，名字里写着汉化。
//!
//! 停用是把插件的 DLL 改名加上 `.disabled`，BepInEx 只加载 `.dll`。

use super::{own, run_blocking, scan_tree, Dll, Tree};
use crate::community_loc::{CommunityLocalization, FileChange};
use crate::config::Project;
use crate::detect::{PLUGINS_DISABLED_REL, PLUGINS_REL};
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{load_json, normalize_path, sha256_hex, write_json_atomic};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tokio::sync::Mutex;

static LOCK: Lazy<Mutex<()>> = Lazy::new(|| Mutex::new(()));

/// 名字里写着是汉化
static MARK: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)zh[-_.]?(?:cn|hans|chs)|(?:^|[^a-z0-9])(?:zh|chs|cn)(?:$|[^a-z0-9])|chinese|[汉漢]化|中文|简体").unwrap()
});

pub(super) const OFF: &str = ".disabled";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Patch {
    pub name: String,
    pub version: String,
    /// 替换了模组本体；不是的就是独立插件
    pub swap: bool,
    /// 主程序文件，相对游戏目录，用 `/` 分隔
    pub dll: String,
    /// 装进去的全部文件
    pub files: Vec<String>,
    /// 安装记录的编号，换回原版时用
    pub record: String,
    /// 主程序文件装好时的校验值。模组更新后对不上，说明汉化版已经被盖掉
    pub hash: String,
    pub at: String,
}

type Book = BTreeMap<String, BTreeMap<String, Patch>>;

fn book_file(paths: &Paths) -> PathBuf {
    paths.data_dir.join("library").join("mod-loc-patches.json")
}

fn key_of(root: &Path) -> String {
    normalize_path(root).to_string_lossy().to_lowercase()
}

/// 这个游戏目录里装过的
pub(super) async fn saved(paths: &Paths, root: &Path) -> AppResult<BTreeMap<String, Patch>> {
    let mut book: Book = load_json(&book_file(paths), "汉化插件记录").await?;
    Ok(book.remove(&key_of(root)).unwrap_or_default())
}

pub(super) async fn remember(paths: &Paths, root: &Path, guid: &str, patch: Patch) -> AppResult<()> {
    let _guard = LOCK.lock().await;
    let mut book: Book = load_json(&book_file(paths), "汉化插件记录").await?;
    book.entry(key_of(root)).or_default().insert(guid.to_lowercase(), patch);
    write_json_atomic(book_file(paths), &serde_json::to_value(&book)?).await
}

/// 名字、标识或文件名写着是汉化
pub(super) fn is_marked(dll: &Dll) -> bool {
    let file = dll.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    MARK.is_match(&file) || dll.info.plugins.iter().any(|p| MARK.is_match(&p.guid) || MARK.is_match(&p.name))
}

/// 是给哪个模组做的汉化插件：写着汉化，又声明依赖它。依赖了好几个时，取标识或名字对得上的那个。
pub(super) fn target_of<'a>(dll: &'a Dll, dlls: &'a [Dll]) -> Option<&'a str> {
    if dll.info.plugins.is_empty() || !is_marked(dll) {
        return None;
    }
    let own = |guid: &str| dll.info.plugins.iter().any(|p| p.guid.eq_ignore_ascii_case(guid));
    let installed = |guid: &str| dlls.iter().any(|d| d.info.plugins.iter().any(|p| p.guid.eq_ignore_ascii_case(guid)));
    let mut deps = dll.info.deps.iter().map(|d| d.guid.as_str()).filter(|g| !own(g) && installed(g));
    let near = |guid: &&str| dll.info.plugins.iter().any(|p| p.guid.to_lowercase().starts_with(&guid.to_lowercase()));
    deps.clone().find(near).or_else(|| deps.next())
}

/// 现在装着的带程序文件的汉化。
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Now {
    pub patch: Patch,
    pub on: bool,
    /// 主程序文件现在的位置，相对游戏目录
    pub at: String,
    /// 不是用管理器装的
    pub seen: bool,
}

impl Now {
    pub fn json(&self) -> Value {
        json!({
            "name": self.patch.name, "version": self.patch.version, "swap": self.patch.swap,
            "on": self.on, "seen": self.seen, "at": self.patch.at,
        })
    }

    /// 整个组件被停用了：在停用目录里
    fn parked_component(&self) -> Option<&str> {
        self.at.strip_prefix(&format!("{}/", slashed(PLUGINS_DISABLED_REL)))?.split('/').next()
    }
}

pub(super) fn slashed(rel: &str) -> String {
    rel.replace('\\', "/")
}

/// 看磁盘上现在是什么情况。
pub(super) fn now(root: &Path, guid: &str, saved: Option<&Patch>, dlls: &[Dll]) -> Option<Now> {
    if let Some(patch) = saved {
        let same = || std::fs::read(root.join(&patch.dll)).is_ok_and(|bytes| sha256_hex(&bytes) == patch.hash);
        if patch.swap && same() {
            return Some(Now { patch: patch.clone(), on: true, at: patch.dll.clone(), seen: false });
        }
        if !patch.swap {
            let moved = patch.dll.replacen(&slashed(PLUGINS_REL), &slashed(PLUGINS_DISABLED_REL), 1);
            let places = [(patch.dll.clone(), true), (format!("{}{OFF}", patch.dll), false), (moved, false)];
            if let Some((at, on)) = places.into_iter().find(|(rel, _)| root.join(rel).is_file()) {
                return Some(Now { patch: patch.clone(), on, at, seen: false });
            }
        }
    }
    let dll = dlls.iter().find(|d| target_of(d, dlls).is_some_and(|g| g.eq_ignore_ascii_case(guid)))?;
    let plugin = dll.info.plugins.first()?;
    let at = slashed(&crate::util::relative_string(root, &dll.path));
    let name = at.trim_end_matches(OFF).to_string();
    let patch = Patch {
        name: plugin.name.clone(),
        version: plugin.version.clone(),
        files: std::iter::once(name.clone()).chain(beside(root, dll)).collect(),
        dll: name,
        ..Patch::default()
    };
    Some(Now { patch, on: dll.enabled && !dll.parked, at, seen: true })
}

/// 和汉化插件放在一起的译文文件，例如 `ZhCN.tsv`
fn beside(root: &Path, dll: &Dll) -> Vec<String> {
    let Some(dir) = dll.path.parent() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| e.path().is_file() && own::lang_path(&e.file_name().to_string_lossy()))
        .map(|e| slashed(&crate::util::relative_string(root, &e.path())))
        .collect()
}

async fn current(paths: &Paths, root: &Path, guid: &str) -> AppResult<(Now, Tree)> {
    super::check_guid(guid)?;
    let saved = saved(paths, root).await?.remove(&guid.to_lowercase());
    let (at, id) = (root.to_path_buf(), guid.to_string());
    let (found, tree) = run_blocking(move || {
        let tree = scan_tree(&at, &Default::default());
        (now(&at, &id, saved.as_ref(), &tree.dlls), tree)
    })
    .await?;
    let found = found.ok_or_else(|| AppError::new("没有找到这个汉化插件，请刷新列表"))?;
    Ok((found, tree))
}

/// 启用或停用独立的汉化插件，重启游戏后生效。
pub async fn toggle(paths: &Paths, community: &CommunityLocalization, project: &Project, guid: &str, on: bool) -> AppResult<Value> {
    let root = Path::new(&project.path);
    let (found, tree) = current(paths, root, guid).await?;
    if found.patch.swap {
        return Err(AppError::new("汉化版替换了模组本体，没有单独的开关，可以换回原版"));
    }
    if found.on != on {
        match found.parked_component() {
            Some(key) => {
                // 和模组放在同一个文件夹里、跟着模组一起停用的，不能单独打开
                let mine = |d: &&Dll| d.info.plugins.iter().any(|p| p.guid.eq_ignore_ascii_case(guid));
                if tree.dlls.iter().find(mine).is_some_and(|d| d.key == key) {
                    return Err(AppError::new("模组本身已停用，先启用模组"));
                }
                crate::mods::toggle_mod(project, "client", key, true).await?;
            }
            None => {
                let from = root.join(&found.at);
                let to = root.join(if on { found.patch.dll.clone() } else { format!("{}{OFF}", found.patch.dll) });
                community.rename_all(&[(from, to)]).await?;
            }
        }
    }
    Ok(json!({ "on": on }))
}

/// 要删掉的文件：装进去的那些，加上现在改了名或挪了位置的主程序文件。
pub(super) fn leftovers(root: &Path, now: &Now) -> Vec<FileChange> {
    let moved = now.parked_component().is_some();
    let place = |rel: &String| if moved { rel.replacen(&slashed(PLUGINS_REL), &slashed(PLUGINS_DISABLED_REL), 1) } else { rel.clone() };
    let mut list: Vec<String> = now.patch.files.iter().filter(|rel| **rel != now.patch.dll).map(place).collect();
    list.push(now.at.clone());
    list.retain(|rel| root.join(rel).is_file());
    list.into_iter().map(|path| FileChange { path, after: None }).collect()
}

/// 卸载独立插件，或者把替换掉的本体换回来。返回的 `redo` 表示撤销时要重新装上那条记录。
pub async fn remove(paths: &Paths, community: &CommunityLocalization, root: &str, guid: &str, label: &str) -> AppResult<Value> {
    let at = Path::new(root);
    let (found, _) = current(paths, at, guid).await?;
    if found.patch.swap {
        community.restore(root, &found.patch.record).await?;
        return Ok(json!({ "id": found.patch.record, "redo": true }));
    }
    let changes = leftovers(at, &found);
    let gone: Vec<PathBuf> = changes.iter().map(|c| at.join(&c.path)).collect();
    let id = community.change(root, label, "patch-remove", changes).await?;
    for file in gone {
        crate::util::remove_empty_parents_up_to(&file, at).await;
    }
    Ok(json!({ "id": id, "redo": false }))
}
