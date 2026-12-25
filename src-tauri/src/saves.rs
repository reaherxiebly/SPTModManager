//! 存档管理：列出存档、对照某个 SPT 检查、修复、从旧目录带过来、换算后核对。
//!
//! 内容怎么判断、怎么改在 `savefile.rs`；写入都经过 `profile_backup::replace`（服务端必须关闭、先备份）。
//! 版本之间的格式换算由新版服务端第一次加载存档时自己做，这里只说明它会做什么、做完核对结果。

use crate::compat::norm_ver;
use crate::config::{load_config, require_project, Config};
use crate::detect::{detect_project, server_disabled_rels, server_exe_base, server_mods_rel};
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::profile_backup::{self, profiles_dir};
use crate::save_owner as owner;
use crate::records::Records;
use crate::save_sync::{self as sync, Desk, Found};
use crate::savefile::{self as sf, Catalog, Foreign, Kind, Summary};
use serde::de::IgnoredAny;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// 档案再大也只有几十 MB，超过就不是档案了
const MAX_SAVE: u64 = 200 << 20;
/// 找模组编号时跳过太大的文件
const MAX_SCAN: u64 = 80 << 20;

fn new_id() -> String {
    let secs = chrono::Utc::now().timestamp() as u32;
    let random = uuid::Uuid::new_v4().simple().to_string();
    format!("{secs:08x}{}", &random[..16])
}

pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tokio::task::spawn_blocking(work).await.map_err(|e| AppError::new(e.to_string()))?
}

// ---------------------------------------------------------------- 读取

/// 旧目录里的档案：SPT 3.x 的服务端在游戏根目录，4.0 起在单独的目录里
pub fn source_dir(root: &Path) -> Option<PathBuf> {
    let old = root.join("user").join("profiles");
    profiles_dir(root).or_else(|| old.is_dir().then_some(old))
}

pub struct Loaded {
    pub profile: Value,
    /// （大小, 修改时间）
    pub stamp: (u64, i64),
}

pub fn stamp(path: &Path) -> std::io::Result<(u64, i64)> {
    std::fs::metadata(path).map(|m| (m.len(), crate::install_tx::mtime_ms(&m)))
}

pub fn parse(bytes: &[u8]) -> Result<Value, serde_json::Error> {
    serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
}

pub fn load(path: &Path) -> AppResult<Loaded> {
    let failed = |e: std::io::Error| {
        let e = AppError::from(e);
        match e.locked() {
            true => AppError { status: e.status, ..AppError::new("存档正被别的程序占用，过一会儿再看") },
            false => AppError::new(format!("读不到存档：{}", e.error)),
        }
    };
    let stamp = stamp(path).map_err(failed)?;
    if stamp.0 > MAX_SAVE {
        return Err(AppError::new("这个文件太大，不像是存档"));
    }
    let bytes = std::fs::read(path).map_err(failed)?;
    let profile = parse(&bytes).map_err(|_| AppError::new("存档内容不完整，读不出来"))?;
    if !profile.get("characters").is_some_and(Value::is_object) {
        return Err(AppError::new("这个文件不是 SPT 存档"));
    }
    Ok(Loaded { profile, stamp })
}

fn save_path(dir: &Path, id: &str) -> AppResult<PathBuf> {
    if !sf::is_id(id) {
        return Err(AppError::new("存档编号不对"));
    }
    Ok(dir.join(format!("{id}.json")))
}

/// 存档的内容是哪个版本的写法。`spt.version` 是建角色时的版本，服务端换算以后不会改它，
/// 所以还要看执行过的换算：名字以 400、410、500 结尾的，说明已经是那个版本的写法。
pub fn version_of(profile: &Value) -> Option<[u32; 3]> {
    let done = migration_names(profile).into_iter().filter_map(|name| {
        if name.starts_with("311x") {
            return Some([4, 0, 0]);
        }
        let digits = name.get(name.len().checked_sub(3)?..)?;
        let n: u32 = digits.parse().ok().filter(|n| *n >= 400)?;
        Some([n / 100, n / 10 % 10, n % 10])
    });
    done.chain(norm_ver(sf::spt_version(profile))).max()
}

fn version_text(profile: &Value) -> String {
    version_of(profile).map(crate::compat::join).unwrap_or_default()
}

/// 一个目录里的全部存档，最近玩过的在前。读不出来的也列出来，方便用备份恢复。
/// `role` 说明存档归谁（见 `save_owner.rs`）；读不出来的按所在的端算。`place`：第几个地方，写进返回的每一项
fn list_dir(place: usize, dir: &Path, end: &str, active: &str, session: &owner::Session, moves: &Moves, root: &Path) -> Vec<(Value, Found)> {
    let mut out: Vec<(i64, (Value, Found))> = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(id) = name.strip_suffix(".json").filter(|id| sf::is_id(id)) else { continue };
        let Ok(stamp) = stamp(&entry.path()) else { continue };
        let mut row = json!({ "id": id, "file": name, "end": end, "size": stamp.0, "mtime": stamp.1, "last": session.profile == id.to_lowercase() });
        row["role"] = json!(if end == active { owner::USER } else { owner::IDLE });
        let found = match load(&entry.path()) {
            Ok(save) => {
                let summary = sf::summarize(&save.profile);
                row["version"] = json!(version_text(&save.profile));
                row["ready"] = json!(sf::has_character(&save.profile));
                row["role"] = json!(owner::role(&save.profile, end, active, !session.remote.is_empty()));
                row["played"] = json!(owner::played(&save.profile));
                row["mods"] = json!(save.profile.pointer("/spt/mods").and_then(Value::as_array).map(|m| {
                    m.iter().filter_map(|m| m.get("name").and_then(Value::as_str)).collect::<Vec<_>>()
                }));
                if let Some(moved) = moves.get(&move_key(root, id)) {
                    row["moved"] = moved.state(&save.profile, &summary, stamp.1);
                }
                row["summary"] = json!(summary);
                Found::new(place, id, entry.path(), save.stamp, Ok(&save.profile))
            }
            Err(err) => {
                row["error"] = json!(err.error);
                row["locked"] = json!(err.locked());
                Found::new(place, id, entry.path(), stamp, Err(err))
            }
        };
        out.push((stamp.1, (row, found)));
    }
    out.sort_by_key(|(at, _)| -at);
    out.into_iter().map(|(_, row)| row).collect()
}

/// 没在用的存档里有没有正在用的那边缺的进度：那边没有这个角色，或者进度更少
fn mark_ahead(saves: &mut [Value], links: &Map<String, Value>) {
    for s in saves.iter_mut().filter(|s| s["role"] == owner::IDLE && s["played"] == true) {
        let link = links.get(text(s, "id"));
        s["ahead"] = json!(link.is_some_and(|l| l["lead"] == s["end"] && l["real"] == true && l["state"] != "same" && l["older"] != true));
    }
}

/// 两端（或 `dir` 指定的目录）里的存档。`active`：现在用哪一端的服务端；`remote`：上次进游戏连的别的电脑。
pub async fn list(paths: &Paths, body: &Value) -> AppResult<Value> {
    let moves = Moves::load(paths).await;
    let dir = text(body, "dir");
    if !dir.is_empty() {
        let root = PathBuf::from(dir);
        return blocking(move || {
            let dir = source_dir(&root)
                .ok_or_else(|| AppError::new("这里没有 SPT 服务端。请选装着旧版 SPT 的文件夹，里面要有 SPT_Runtime 或 SPT 目录"))?;
            let list = list_dir(0, &dir, "", "", &owner::Session::default(), &moves, &root);
            Ok(json!({ "saves": list.into_iter().map(|(row, _)| row).collect::<Vec<_>>(), "active": "", "remote": "" }))
        })
        .await;
    }
    let config = load_config(paths).await;
    let mut desk = Desk::open(paths, &config).await?;
    let (places, active) = (desk.places.clone(), desk.active.clone());
    let game = PathBuf::from(&config.main_path);
    let (list, session) = blocking(move || {
        let session = owner::last_session(&game);
        let list: Vec<_> = places.iter().enumerate().flat_map(|(i, p)| list_dir(i, &p.dir, p.end, &active, &session, &moves, &p.root)).collect();
        Ok((list, session))
    })
    .await?;
    let (rows, found): (Vec<Value>, Vec<Found>) = list.into_iter().unzip();
    desk.note(&found);
    let skip = desk.idle_past(&found);
    let kept = rows.into_iter().zip(found).enumerate().filter(|(i, _)| !skip.contains(i)).map(|(_, x)| x);
    let (mut saves, found): (Vec<Value>, Vec<Found>) = kept.unzip();
    let mut links = Map::new();
    for (row, f) in saves.iter_mut().zip(&found) {
        if let (Some(row), Value::Object(more)) = (row.as_object_mut(), desk.extra(f, &found)) {
            row.extend(more);
        }
        if let Some(link) = desk.link(&f.id, &found).filter(|_| !links.contains_key(&f.id)) {
            links.insert(f.id.clone(), desk.more(paths, &f.id, &found, link));
        }
    }
    mark_ahead(&mut saves, &links);
    let out = json!({
        "saves": saves, "active": desk.active, "remote": session.remote, "links": links, "bin": crate::save_bin::list(paths), "shared": desk.shared, "busy": desk.busy,
    });
    desk.close(paths, &found).await;
    Ok(out)
}

// ---------------------------------------------------------------- 对照用的数据

/// 一份 SPT 自带的内容，以及它的服务端会不会某些处理。
pub struct Base {
    catalog: Catalog,
    /// 每个商人最高几级
    trader_max: HashMap<String, i64>,
    /// 缺了模组时，服务端会把模组内容收起来，而不是拒绝读取（4.1.7、5.0.0 起）
    pub parks: bool,
    /// 服务端带着把旧进度换算到 5.0 的步骤
    converts: bool,
}

/// 只要键，不要内容：物品和任务数据有几十 MB
fn keys_of(path: &Path) -> AppResult<HashSet<String>> {
    let bytes = std::fs::read(path).map_err(|e| AppError::new(format!("读不到 {}：{e}", path.display())))?;
    let all: HashMap<String, IgnoredAny> =
        serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes))
            .map_err(|e| AppError::new(format!("{} 的内容不对：{e}", path.display())))?;
    Ok(all.into_keys().collect())
}

fn holds(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

const PURGE: &str = "purgeDisabledModdedContent";

/// 设置里某个开关开没开，它在哪一层各版本不一样
fn switch(settings: &Value, name: &str) -> Option<bool> {
    let map = settings.as_object()?;
    map.get(name).and_then(Value::as_bool).or_else(|| map.values().find_map(|v| switch(v, name)))
}

pub fn load_base(root: &Path) -> AppResult<Arc<Base>> {
    /// 读过的不再读，文件变了才重读
    static CACHE: Mutex<Vec<(String, Arc<Base>)>> = Mutex::new(Vec::new());
    let server = root.join(server_exe_base(root).ok_or_else(|| AppError::new("这个目录里没有 SPT 服务端"))?);
    let db = server.join("SPT_Data").join("database");
    let core = server.join("SPT_Data").join("configs").join("core.json");
    let items = db.join("templates").join("items.json");
    let key = format!("{}|{:?}|{:?}", crate::util::win_key(&items.to_string_lossy()), stamp(&items).ok(), stamp(&core).ok());
    let lock = || CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, base)) = lock().iter().find(|(k, _)| *k == key) {
        return Ok(base.clone());
    }
    let mut trader_max = HashMap::new();
    for entry in std::fs::read_dir(db.join("traders")).map_err(|e| AppError::new(format!("读不到商人数据：{e}")))?.flatten() {
        let id = entry.file_name().to_string_lossy().to_string();
        if sf::is_id(&id) {
            let levels = std::fs::read(entry.path().join("base.json"))
                .ok()
                .and_then(|b| parse(&b).ok())
                .and_then(|v| v.get("loyaltyLevels").and_then(Value::as_array).map(|l| l.len() as i64));
            trader_max.insert(id, levels.unwrap_or(1));
        }
    }
    let dll = std::fs::read_dir(&server)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            name.starts_with("spt") && name.ends_with(".server.core.dll")
        })
        .and_then(|p| std::fs::read(p).ok())
        .unwrap_or_default();
    let settings = std::fs::read(&core).ok().and_then(|b| parse(&b).ok());
    let base = Arc::new(Base {
        catalog: Catalog {
            items: keys_of(&items)?,
            quests: keys_of(&db.join("templates").join("quests.json"))?,
            customization: keys_of(&db.join("templates").join("customization.json"))?,
            traders: trader_max.keys().cloned().collect(),
        },
        trader_max,
        parks: (holds(&dll, b"DisabledModdedContentService") || settings.as_ref().is_some_and(|v| switch(v, PURGE).is_some()))
            // 打开了这个开关，收起来的内容会被永久删除，不能指望它
            && settings.as_ref().and_then(|v| switch(v, PURGE)) != Some(true),
        converts: holds(&dll, b"ConvertLegacyProgress"),
    });
    let mut cache = lock();
    cache.truncate(3);
    cache.insert(0, (key, base.clone()));
    Ok(base)
}

/// 服务端模组的文件夹名，只看开着的
fn enabled_mods(root: &Path) -> HashSet<String> {
    let dirs = server_exe_base(root).map(|base| root.join(server_mods_rel(base))).and_then(|dir| std::fs::read_dir(dir).ok());
    dirs.into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_lowercase()).collect()
}

/// 用 `new` 换掉 `old` 会少掉哪些模组的内容：`old` 里有、`new` 里哪儿都没有，而且是因为 `new` 那一端没装这个模组。
/// 装着模组的，少了就是玩家自己用掉、卖掉的，不算。`here`：`new` 所在的 SPT 目录，已经没有了就都算；返回模组名，认不出的为空
pub fn missing_mods(old: &Value, old_root: &Path, new: &[u8], here: Option<&Path>, version: [u32; 3], hints: &[PathBuf]) -> AppResult<Vec<String>> {
    let target = Target { root: here.unwrap_or(old_root).to_path_buf(), version, planned: false };
    let base = load_base(&target.root)?;
    let quests: HashMap<&str, i64> = sf::quest_states(old).collect();
    let matters = |f: &Foreign| match f.kind {
        // 没接的任务、没打过交道的商人是服务端自己加的，换个地方也会有
        sf::Kind::Quest => matches!(quests.get(f.id.as_str()), Some(2 | 3 | 4 | 5 | 8)),
        sf::Kind::Trader => sf::dealt_with(old, &f.id),
        sf::Kind::Worn => false,
        sf::Kind::Item | sf::Kind::Suite => true,
    };
    let mut gone: HashSet<String> = sf::foreign(old, &base.catalog).into_iter().filter(matters).map(|f| f.id).collect();
    let mut kept = HashSet::new();
    ids_in(new, &gone, &mut kept);
    gone.retain(|id| !kept.contains(id));
    if gone.is_empty() {
        return Ok(Vec::new());
    }
    // 有的模组运行时才算出编号，看不出装没装；那边开着的模组这边都有，就当装着
    let covered = enabled_mods(old_root).is_subset(&enabled_mods(&target.root));
    let report = inspect(old, &target, &base, hints);
    let absent = |g: &Group| here.is_none() || matches!(g.state, "none" | "off" | "park") || (g.state == "maybe" && !covered);
    Ok(report.groups.iter().filter(|g| g.ids.iter().any(|id| gone.contains(id)) && absent(g)).map(|g| g.key.clone()).collect())
}

/// 文件里出现的 24 位编号中，有哪些是 `wanted` 里的。DLL 里的文字是 UTF-16，两种写法都找
fn ids_in(bytes: &[u8], wanted: &HashSet<String>, found: &mut HashSet<String>) {
    let mut take = |run: &mut Vec<u8>| {
        if run.len() == 24 {
            let id = String::from_utf8_lossy(run).to_lowercase();
            if wanted.contains(&id) {
                found.insert(id);
            }
        }
        run.clear();
    };
    let mut run = Vec::new();
    for b in bytes {
        if b.is_ascii_hexdigit() { run.push(*b) } else { take(&mut run) }
    }
    take(&mut run);
    for start in [0, 1] {
        for [low, high] in bytes.get(start..).unwrap_or_default().as_chunks::<2>().0 {
            if *high == 0 && low.is_ascii_hexdigit() { run.push(*low) } else { take(&mut run) }
        }
        take(&mut run);
    }
}

#[derive(Clone)]
struct Owner {
    /// 服务端模组的文件夹名
    key: String,
    enabled: bool,
}

/// 在一个目录的服务端模组里找这些编号是谁加的。开着的优先。
fn owners(root: &Path, wanted: &HashSet<String>) -> (HashMap<String, Owner>, bool) {
    let mut out: HashMap<String, Owner> = HashMap::new();
    let Some(base) = server_exe_base(root) else { return (out, false) };
    let mut any = false;
    let dirs = std::iter::once((server_mods_rel(base), true)).chain(server_disabled_rels(base).into_iter().map(|d| (d, false)));
    for (rel, enabled) in dirs {
        for entry in std::fs::read_dir(root.join(rel)).into_iter().flatten().flatten() {
            any |= enabled;
            let left: HashSet<String> = wanted.iter().filter(|id| !out.contains_key(*id)).cloned().collect();
            if left.is_empty() {
                continue;
            }
            let mut found = HashSet::new();
            for file in walkdir::WalkDir::new(entry.path()).follow_links(true).max_depth(12).into_iter().flatten() {
                let name = file.file_name().to_string_lossy().to_lowercase();
                let known = [".json", ".jsonc", ".json5", ".dll", ".js", ".ts", ".cs", ".yaml", ".yml", ".txt"];
                if file.file_type().is_file()
                    && known.iter().any(|ext| name.ends_with(ext))
                    && file.metadata().is_ok_and(|m| m.len() <= MAX_SCAN)
                {
                    if let Ok(bytes) = std::fs::read(file.path()) {
                        ids_in(&bytes, &left, &mut found);
                    }
                }
            }
            let key = entry.file_name().to_string_lossy().to_string();
            out.extend(found.into_iter().map(|id| (id, Owner { key: key.clone(), enabled })));
        }
    }
    (out, any)
}

// ---------------------------------------------------------------- 检查

/// 从 `from` 到 `to`，新版服务端第一次加载时会做的换算（官方自带，不用我们改）
fn conversions(from: [u32; 3], to: [u32; 3]) -> Vec<(&'static str, &'static str)> {
    let crosses = |at: [u32; 3]| from < at && to >= at;
    let mut out = Vec::new();
    if crosses([4, 0, 0]) {
        out.push(("服装、语音和藏身处装修换成新的写法", "身上的衣服换回默认，买过的还在，可以重新换上。"));
        out.push(("整理保险、生产和统计记录", "时间和数量换成新版要求的写法，内容不变。"));
    }
    if crosses([4, 1, 0]) {
        out.push(("补齐威望记录", "已经达到的威望补上对应的记录。"));
    }
    if crosses([5, 0, 0]) {
        out.push(("经验换算到新版的等级表", "每一级需要的经验变了。换算后等级和这一级的进度不变。"));
        out.push(("商人好感按新版任务重算", "按完成过的任务重新计算好感，再定商人等级。"));
        out.push(("补上新版才有的内容", "通行证、剧情结局和地图解锁记录，从零开始。"));
        out.push(("任务物品移到单独的任务仓库", "新版把任务物品和普通物品分开放。"));
    }
    out
}

/// 检查结果里一个模组留下的内容
#[derive(Default)]
struct Group {
    key: String,
    /// on 装着并开着 | off 装着但关了 | park 服务端会收起来 | none 没有安装 | maybe 认不出来源
    state: &'static str,
    ids: Vec<String>,
    counts: BTreeMap<Kind, usize>,
    blocking: bool,
}

pub struct Target {
    pub root: PathBuf,
    pub version: [u32; 3],
    /// 还没装，只知道版本号；内容对照用 `root` 的数据
    pub planned: bool,
}

pub struct Report {
    pub json: Value,
    groups: Vec<Group>,
    issues: Vec<sf::Issue>,
    /// 完全不能用的原因
    pub stop: Option<&'static str>,
}

/// 按版本能不能带过去；能的话返回 `None`
fn version_stop(from: [u32; 3], target: &Target, converts: bool) -> Option<&'static str> {
    let minor = |v: [u32; 3]| [v[0], v[1]];
    if from == [0, 0, 0] {
        Some("unknown")
    } else if from < [3, 10, 0] {
        Some("old")
    } else if minor(from) > minor(target.version) {
        Some("newer")
    } else if from < [5, 0, 0] && target.version >= [5, 0, 0] && !target.planned && !converts {
        // 早期的 5.0 测试版不会换算旧进度，直接用会丢等级
        Some("early")
    } else {
        None
    }
}

/// `hints`：另外几个目录，只用来认模组的名字
pub fn inspect(profile: &Value, target: &Target, base: &Base, hints: &[PathBuf]) -> Report {
    let from = version_of(profile).unwrap_or_default();
    let stop = version_stop(from, target, base.converts);
    let foreign = sf::foreign(profile, &base.catalog);
    let wanted: HashSet<String> = foreign.iter().map(|f| f.id.clone()).collect();
    let cross = [from[0], from[1]] != [target.version[0], target.version[1]];
    let parks = if target.planned { target.version >= [4, 1, 7] } else { base.parks };

    let mut known: HashMap<String, Owner> = HashMap::new();
    let mut any_mods = false;
    if !wanted.is_empty() {
        let (here, any) = owners(&target.root, &wanted);
        any_mods = any;
        known = here;
        for root in hints {
            let left: HashSet<String> = wanted.iter().filter(|id| !known.contains_key(*id)).cloned().collect();
            if left.is_empty() {
                break;
            }
            // 别的目录里装着不算，只借它的名字
            known.extend(owners(root, &left).0.into_iter().map(|(id, o)| (id, Owner { key: o.key, enabled: false })));
        }
    }
    let here_disabled: HashSet<String> = server_exe_base(&target.root)
        .into_iter()
        .flat_map(server_disabled_rels)
        .flat_map(|rel| std::fs::read_dir(target.root.join(rel)).into_iter().flatten().flatten())
        .map(|e| e.file_name().to_string_lossy().to_lowercase())
        .collect();

    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    for Foreign { id, kind, count, blocking } in foreign {
        let owner = known.get(&id);
        let key = owner.map(|o| o.key.clone()).unwrap_or_default();
        let group = groups.entry(key.to_lowercase()).or_insert_with(|| Group { key, state: "none", ..Default::default() });
        group.state = match owner {
            // 新版还没装：现在的模组多半要换新版，装好之前服务端先收起来
            _ if target.planned && cross && parks => "park",
            Some(o) if o.enabled && !(target.planned && cross) => "on",
            _ if parks => "park",
            Some(_) if here_disabled.contains(&group.key.to_lowercase()) => "off",
            Some(_) => "none",
            // 有的模组运行时才算出编号，文件里找不到；装着模组时不能断定它没装
            None if any_mods && !target.planned => "maybe",
            None => "none",
        };
        group.ids.push(id);
        *group.counts.entry(kind).or_default() += count;
        group.blocking |= blocking;
    }
    let groups: Vec<Group> = groups.into_values().collect();
    let issues = sf::issues(profile);
    let stuck = groups.iter().filter(|g| g.blocking && matches!(g.state, "none" | "off")).count();
    let need = issues.len() + stuck;
    let auto: Vec<Value> =
        if stop.is_some() { Vec::new() } else { conversions(from, target.version).into_iter().map(|(n, d)| json!({ "name": n, "detail": d })).collect() };
    let mods: Vec<Value> = groups
        .iter()
        .map(|g| {
            let n = |k: Kind| g.counts.get(&k).copied().unwrap_or(0);
            json!({
                "key": g.key, "state": g.state, "blocking": g.blocking, "stuck": g.blocking && matches!(g.state, "none" | "off"),
                "items": n(Kind::Item), "suites": n(Kind::Suite).max(n(Kind::Worn).min(1)),
                "traders": g.ids.iter().filter(|id| profile.pointer("/characters/pmc/TradersInfo").is_some_and(|t| t.get(id.as_str()).is_some())).count(),
                "quests": n(Kind::Quest),
            })
        })
        .collect();
    let json = json!({
        "from": crate::compat::join(from), "version": crate::compat::join(target.version), "planned": target.planned,
        "cross": cross, "parks": parks, "stop": stop, "need": need, "issues": issues, "mods": mods, "auto": auto,
        "ready": sf::has_character(profile),
        "traderMax": base.trader_max,
    });
    Report { json, groups, issues, stop }
}

pub fn text<'a>(body: &'a Value, key: &str) -> &'a str {
    body.get(key).and_then(Value::as_str).unwrap_or("")
}

/// 存档放在哪：{ end } 是主端 / Fika 端 / 以前的 Fika 端，{ dir } 是别的目录。返回（SPT 目录, 存档文件夹）
async fn source(paths: &Paths, config: &Config, body: &Value) -> AppResult<(PathBuf, PathBuf)> {
    let root = match (text(body, "dir"), end_of(body)) {
        ("", sync::PAST) => return sync::past_place(paths, config, text(body, "id")).await,
        ("", end) => PathBuf::from(require_project(config, end)?.path),
        (dir, _) => PathBuf::from(dir),
    };
    let dir = source_dir(&root).ok_or_else(|| AppError::new("这个目录里没有存档"))?;
    Ok((root, dir))
}

/// 能改的一端。以前的 Fika 端只读
fn writable(config: &Config, body: &Value) -> AppResult<crate::config::Project> {
    match end_of(body) {
        sync::PAST => Err(AppError::new("以前的 Fika 端只能查看，不会改动。先把存档同步到主端")),
        end => require_project(config, end),
    }
}

fn no_bots(profile: &Value) -> AppResult<()> {
    match owner::is_headless(profile) {
        true => Err(AppError::new("这是 Headless 的存档，只供联机时计算 AI，只能查看，不能修改")),
        false => Ok(()),
    }
}

fn end_of(body: &Value) -> &str {
    match text(body, "end") {
        "" => "main",
        end => end,
    }
}

fn source_file(root: &Path, id: &str) -> AppResult<PathBuf> {
    save_path(&source_dir(root).ok_or_else(|| AppError::new("这个目录里没有存档"))?, id)
}

/// 对照哪个 SPT：默认是存档所在的端；`target` 是另一端；`version` 是还没安装的版本
async fn target_of(config: &Config, body: &Value, root: &Path) -> AppResult<Target> {
    if let Some(version) = norm_ver(text(body, "version")) {
        return Ok(Target { root: root.to_path_buf(), version, planned: true });
    }
    let root = match text(body, "target") {
        "" => root.to_path_buf(),
        which => PathBuf::from(require_project(config, which)?.path),
    };
    let found = detect_project(&root.to_string_lossy()).await.spt_version;
    let version = norm_ver(&found).ok_or_else(|| AppError::new("认不出这个目录的 SPT 版本，没法对照"))?;
    Ok(Target { root, version, planned: false })
}

fn hint_roots(config: &Config, root: &Path) -> Vec<PathBuf> {
    ["main", "headless"]
        .into_iter()
        .filter_map(|w| require_project(config, w).ok())
        .map(|p| PathBuf::from(p.path))
        .chain(std::iter::once(root.to_path_buf()))
        .collect()
}

/// 检查一个存档。body 为 { id, end | dir, target?, version? }。只读取，不改动任何文件。
pub async fn check(paths: &Paths, body: &Value) -> AppResult<Value> {
    let config = load_config(paths).await;
    let (root, dir) = source(paths, &config, body).await?;
    let file = save_path(&dir, text(body, "id"))?;
    // 以前的 Fika 端只会往正在用的那一端同步，按那一端来看
    let past = end_of(body) == sync::PAST && text(body, "dir").is_empty() && text(body, "target").is_empty();
    let home = match past {
        true => PathBuf::from(require_project(&config, text(&crate::monitor::runtime_context(&config).await.0, "which"))?.path),
        false => root.clone(),
    };
    let target = target_of(&config, body, &home).await?;
    let hints = hint_roots(&config, &root);
    blocking(move || {
        let save = load(&file)?;
        let base = load_base(&target.root)?;
        Ok(inspect(&save.profile, &target, &base, &hints).json)
    })
    .await
}

// ---------------------------------------------------------------- 修复与带过来

/// 用户选了移出的模组 → 要移出的编号。没选、但会让服务端拒绝读取的，返回它们的名字
pub fn chosen(report: &Report, body: &Value) -> (HashSet<String>, Vec<String>) {
    let out: HashSet<String> =
        body.get("out").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_lowercase).collect();
    let (mut ids, mut left) = (HashSet::new(), Vec::new());
    for group in &report.groups {
        if out.contains(&group.key.to_lowercase()) && group.state != "on" {
            ids.extend(group.ids.iter().cloned());
        } else if group.blocking && matches!(group.state, "none" | "off") {
            left.push(if group.key.is_empty() { "来源不明的模组".to_string() } else { group.key.clone() });
        }
    }
    (ids, left)
}

/// 存档里有 `key` 这个模组的内容，而那一端没装它
pub fn absent(report: &Report, key: &str) -> bool {
    report.groups.iter().any(|g| g.key.eq_ignore_ascii_case(key) && g.state != "on")
}

/// 缺了会让服务端拒绝读取的模组，写法和 `out` 一样
pub fn lacking(report: &Report) -> Vec<String> {
    report.groups.iter().filter(|g| g.blocking && matches!(g.state, "none" | "off")).map(|g| g.key.clone()).collect()
}

pub struct Fixed {
    pub data: Vec<u8>,
    before: Summary,
    after: Summary,
    pub done: sf::Repair,
    left: Vec<String>,
}

/// 在内存里改好并核对；有任何对不上就报错，不写文件
pub fn fix_in_memory(profile: &Value, report: &Report, base: &Base, body: &Value) -> AppResult<Fixed> {
    let (ids, left) = chosen(report, body);
    let before = sf::summarize(profile);
    let mut fixed = profile.clone();
    let now = chrono::Utc::now().timestamp();
    let done = sf::repair(&mut fixed, &base.catalog, &ids, !report.issues.is_empty(), now, &mut new_id);
    let after = sf::summarize(&fixed);
    sf::verify(&before, &after, &done)?;
    if !sf::issues(&fixed).is_empty() || sf::foreign(&fixed, &base.catalog).iter().any(|f| f.blocking && ids.contains(&f.id)) {
        return Err(AppError::new("有的内容没能处理干净，没有写入，原来的存档没有变。可以让 AI 帮忙看看"));
    }
    let data = serde_json::to_vec(&fixed)?;
    Ok(Fixed { data, before, after, done, left })
}

/// 移出的内容写在备份旁边，以后查得到。原来没有存档、也就没有备份时，写在数据目录的 `save-removed` 里。返回写到了哪里
pub async fn keep_removed(paths: &Paths, backup: Option<&profile_backup::Snapshot>, id: &str, removed: &[Value]) -> String {
    if removed.is_empty() {
        return String::new();
    }
    let file = match backup {
        Some(b) => b.dir.join(format!("{id}.removed.txt")),
        None => paths.data_dir.join("save-removed").join(format!("{}-{id}.txt", chrono::Local::now().format("%Y%m%d-%H%M%S-%3f"))),
    };
    match crate::util::write_json(&file, &json!({ "removed": removed })).await {
        Ok(()) => file.to_string_lossy().to_string(),
        Err(err) => {
            crate::applog::warn("saves", format!("移出的内容没能另存：{}", err.error));
            String::new()
        }
    }
}

pub fn backup_id(backup: Option<&profile_backup::Snapshot>) -> Value {
    json!(backup.and_then(|b| b.dir.file_name()).map(|n| n.to_string_lossy().to_string()))
}

/// 修复一个存档。body 为 { id, end, out: [模组文件夹名] }。
pub async fn fix(paths: &Paths, records: &Records, body: &Value) -> AppResult<Value> {
    let config = load_config(paths).await;
    let project = writable(&config, body)?;
    let root = PathBuf::from(&project.path);
    let id = text(body, "id").to_string();
    let file = source_file(&root, &id)?;
    let target = target_of(&config, &json!({}), &root).await?;
    let hints = hint_roots(&config, &root);
    let ask = body.clone();
    let (stamp, fixed) = blocking(move || {
        let save = load(&file)?;
        no_bots(&save.profile)?;
        let base = load_base(&target.root)?;
        let report = inspect(&save.profile, &target, &base, &hints);
        let fixed = fix_in_memory(&save.profile, &report, &base, &ask)?;
        Ok((save.stamp, fixed))
    })
    .await?;
    let touch = sync::Touch::begin(paths, &config, &project.id, &id).await?;
    let backup =
        profile_backup::replace(paths, &project.id, &root, &format!("{id}.json"), Some(stamp), &fixed.data, "修复存档前").await?;
    let out: Vec<String> = body.get("out").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    let followed = touch.trimmed(paths, records, &out).await;
    keep_removed(paths, backup.as_ref(), &id, &fixed.done.removed).await;
    Ok(json!({
        "before": fixed.before, "after": fixed.after, "itemsOut": fixed.done.items_out, "mailed": fixed.done.mailed,
        "left": fixed.left, "backup": backup_id(backup.as_ref()), "followed": followed,
    }))
}

/// 从旧目录把存档带到某一端。body 为 { id, dir | end, target, out, overwrite, same }。旧目录只读取。
/// 那边有登录名相同的另一个存档时返回 { need: same }，`same` 说明怎么处理它：bin 放进回收站，ren 换个登录名。
pub async fn bring(paths: &Paths, records: &Records, body: &Value) -> AppResult<Value> {
    let config = load_config(paths).await;
    let (from, from_dir) = source(paths, &config, body).await?;
    let project = require_project(&config, match text(body, "target") { "" => "main", t => t })?;
    let root = PathBuf::from(&project.path);
    if crate::util::same_location(&from, &root) {
        return Err(AppError::new("存档已经在这个目录里了"));
    }
    let id = text(body, "id").to_string();
    let file = save_path(&from_dir, &id)?;
    let dir = profiles_dir(&root).ok_or_else(|| AppError::new("新的目录里没有 SPT 服务端"))?;
    let there = save_path(&dir, &id)?;
    let existing = stamp(&there).ok();
    if existing.is_some() && body.get("overwrite").and_then(Value::as_bool) != Some(true) {
        return Err(AppError { status: Some(409), ..AppError::new("那边已经有同一个存档") });
    }
    let target = target_of(&config, &json!({}), &root).await?;
    let hints = hint_roots(&config, &from);
    let ask = body.clone();
    let source = from.clone();
    let (fixed, version, migrations, login) = blocking(move || {
        let save = load(&file)?;
        no_bots(&save.profile)?;
        let base = load_base(&target.root)?;
        let report = inspect(&save.profile, &target, &base, &hints);
        if let Some(stop) = report.stop {
            return Err(AppError::new(stop_text(stop)));
        }
        let fixed = fix_in_memory(&save.profile, &report, &base, &ask)?;
        if !fixed.left.is_empty() {
            return Err(AppError::new(format!("{} 在新目录里没有安装，服务端会拒绝读取这个存档。先决定怎么处理它留下的内容", fixed.left.join("、"))));
        }
        let migrations = migration_names(&save.profile);
        let login = save.profile.pointer("/info/username").and_then(Value::as_str).unwrap_or("").to_string();
        Ok((fixed, version_text(&save.profile), migrations, login))
    })
    .await?;
    let how = text(body, "same");
    let touch = match sync::before_bring(paths, &config, &project.id, &id, &login, how).await? {
        sync::Bring::Ask(twin) => return Ok(json!({ "need": "same", "same": twin })),
        sync::Bring::Go(touch) => touch,
    };
    let mut hold = records.hold().await;
    let backup = match profile_backup::replace(paths, &project.id, &root, &format!("{id}.json"), existing, &fixed.data, "带入旧版存档前").await {
        Ok(backup) => backup,
        Err(e) => {
            touch.failed(paths).await;
            return Err(e);
        }
    };
    // 换进来的不是刚打完的一局
    hold.forget(&there);
    drop(hold);
    let (followed, twin) = touch.brought(paths, records, &login, how).await;
    let warn = twin.err().map_or_else(String::new, |e| format!("存档已经带过来，但同名的那个没能处理：{}", e.error));
    keep_removed(paths, backup.as_ref(), &id, &fixed.done.removed).await;
    let to = norm_ver(&detect_project(&project.path).await.spt_version).unwrap_or_default();
    let cross = norm_ver(&version).map(|v| [v[0], v[1]]) != Some([to[0], to[1]]);
    let written = stamp(&there).map_or(0, |s| s.1);
    let mut moves = Moves::load(paths).await;
    moves.0.insert(
        move_key(&root, &id),
        Move { at: crate::util::now_iso(), from: source.to_string_lossy().to_string(), version, to: crate::compat::join(to), written, cross, migrations, before: fixed.after.clone() },
    );
    moves.save(paths).await?;
    Ok(json!({ "before": fixed.before, "after": fixed.after, "itemsOut": fixed.done.items_out, "mailed": fixed.done.mailed, "cross": cross, "warn": warn, "followed": followed }))
}

pub fn stop_text(stop: &str) -> &'static str {
    match stop {
        "old" => "这个存档来自 SPT 3.10 以前的版本，新版服务端不会换算，没法直接带过来",
        "newer" => "这个存档来自更新的 SPT，不能带回旧版",
        "early" => "这个 5.0 版本还不会换算旧存档的等级和商人好感。先把它更新到更新的构建，再带存档过来",
        _ => "认不出这个存档来自哪个 SPT 版本",
    }
}

// ---------------------------------------------------------------- 带过来以后的核对

/// 一次「从旧版带过来」的记录，等服务端换算完用来核对
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Move {
    at: String,
    from: String,
    version: String,
    to: String,
    /// 带过来时文件的修改时间
    written: i64,
    /// 跨了系列，要等服务端换算
    cross: bool,
    /// 带过来时已有的换算记录
    migrations: Vec<String>,
    before: Summary,
}

#[derive(Debug, Clone, Default)]
struct Moves(BTreeMap<String, Move>);

fn move_key(root: &Path, id: &str) -> String {
    format!("{}|{id}", crate::util::win_key(&root.to_string_lossy()))
}

fn migration_names(profile: &Value) -> Vec<String> {
    profile.pointer("/spt/migrations").and_then(Value::as_object).map_or(Vec::new(), |m| m.keys().cloned().collect())
}

impl Move {
    fn state(&self, profile: &Value, after: &Summary, mtime: i64) -> Value {
        let converted = !self.cross
            || version_of(profile).map(|v| [v[0], v[1]]) != norm_ver(&self.version).map(|v| [v[0], v[1]])
            || migration_names(profile).iter().any(|m| !self.migrations.contains(m))
            // 4.0 到 4.1 可能没有要换算的，服务端保存过就算；到 5.0 一定有换算记录
            || (norm_ver(&self.to) < Some([5, 0, 0]) && mtime != self.written);
        let b = &self.before;
        // 开始玩以后数字本来就会变，只看有没有变少
        let fine = after.level >= b.level && after.quests_done >= b.quests_done && after.hideout_levels >= b.hideout_levels && after.achievements >= b.achievements;
        json!({ "state": if converted { "done" } else { "wait" }, "fine": fine, "from": self.from, "version": self.version, "at": self.at, "before": b, "after": after })
    }
}

impl Moves {
    fn path(paths: &Paths) -> PathBuf {
        paths.data_dir.join("save-moves.json")
    }
    async fn load(paths: &Paths) -> Self {
        Moves(crate::util::load_json(&Self::path(paths), "存档搬移记录").await.unwrap_or_default())
    }
    async fn save(&self, paths: &Paths) -> AppResult<()> {
        crate::util::write_json_atomic(Self::path(paths), &serde_json::to_value(&self.0)?).await
    }
    fn get(&self, key: &str) -> Option<&Move> {
        self.0.get(key)
    }
}

/// 核对过了，不再显示。body 为 { id, end }。
pub async fn forget_move(paths: &Paths, body: &Value) -> AppResult<Value> {
    let config = load_config(paths).await;
    drop_move(paths, &source(paths, &config, body).await?.0, text(body, "id")).await?;
    Ok(json!({ "ok": true }))
}

pub async fn drop_move(paths: &Paths, root: &Path, id: &str) -> AppResult<()> {
    let mut moves = Moves::load(paths).await;
    if moves.0.remove(&move_key(root, id)).is_some() {
        moves.save(paths).await?;
    }
    Ok(())
}

/// 跨系列放进 `root` 的存档，等服务端换算完再核对。`written`：写进去时文件的修改时间
pub async fn remember_move(paths: &Paths, root: &Path, id: &str, from: &Path, profile: &Value, to: [u32; 3], written: i64) -> AppResult<()> {
    let mut moves = Moves::load(paths).await;
    let entry = Move {
        at: crate::util::now_iso(),
        from: from.to_string_lossy().to_string(),
        version: version_text(profile),
        to: crate::compat::join(to),
        written,
        cross: true,
        migrations: migration_names(profile),
        before: sf::summarize(profile),
    };
    moves.0.insert(move_key(root, id), entry);
    moves.save(paths).await
}

/// 手动备份某一端的存档。
pub async fn backup(paths: &Paths, body: &Value) -> AppResult<Value> {
    let config = load_config(paths).await;
    let project = require_project(&config, end_of(body))?;
    let snap = profile_backup::backup_profiles(paths, &project.id, Path::new(&project.path), "手动备份")
        .await?
        .ok_or_else(|| AppError::new("这一端还没有存档"))?;
    Ok(json!({ "files": snap.count, "reused": snap.reused, "path": snap.dir.to_string_lossy() }))
}

/// 存档所在的文件夹，给「打开位置」用。
pub async fn folder(paths: &Paths, body: &Value) -> AppResult<PathBuf> {
    let config = load_config(paths).await;
    let (_, dir) = source(paths, &config, body).await?;
    dir.is_dir().then_some(dir).ok_or_else(|| AppError::new("还没有存档文件夹"))
}

// ---------------------------------------------------------------- 给 AI 用的查看和修改

/// 编号对应的中文名：物品、任务、商人
fn names(root: &Path) -> HashMap<String, String> {
    let Some(base) = server_exe_base(root) else { return HashMap::new() };
    let file = root.join(base).join(r"SPT_Data\database\locales\global\ch.json");
    let all: HashMap<String, Value> =
        std::fs::read(file).ok().and_then(|b| serde_json::from_slice(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)).ok()).unwrap_or_default();
    all.into_iter()
        .filter_map(|(k, v)| {
            let (id, what) = k.split_once(' ')?;
            (sf::is_id(id) && matches!(what, "Name" | "name" | "Nickname")).then(|| Some((id.to_string(), v.as_str()?.to_string())))?
        })
        .collect()
}

/// 看存档里的一块。body 为 { id, end, path, find }。
/// `path` 是 JSON 指针，空的时候看整体结构；`find` 按名称或编号查物品、任务、商人在存档里的位置。
pub async fn peek(paths: &Paths, body: &Value) -> AppResult<Value> {
    let config = load_config(paths).await;
    let (root, dir) = source(paths, &config, body).await?;
    let file = save_path(&dir, text(body, "id"))?;
    let (path, find) = (text(body, "path").to_string(), text(body, "find").trim().to_lowercase());
    blocking(move || {
        let mut profile = load(&file)?.profile;
        sf::redact(&mut profile);
        if !find.is_empty() {
            let names = names(&root);
            let ids: HashMap<&str, &str> = names
                .iter()
                .filter(|(id, name)| **id == find || name.to_lowercase().contains(&find))
                .map(|(id, name)| (id.as_str(), name.as_str()))
                .collect();
            let mut hits = Vec::new();
            for (at, key) in [("/characters/pmc/Inventory/items", "_tpl"), ("/characters/pmc/Quests", "qid")] {
                for (i, v) in profile.pointer(at).and_then(Value::as_array).into_iter().flatten().enumerate() {
                    let id = text(v, key);
                    if ids.contains_key(id) || id == find || text(v, "_id") == find {
                        hits.push(json!({ "path": format!("{at}/{i}"), "name": names.get(id), "value": v }));
                    }
                }
            }
            for (id, v) in profile.pointer("/characters/pmc/TradersInfo").and_then(Value::as_object).into_iter().flatten() {
                if ids.contains_key(id.as_str()) || *id == find {
                    hits.push(json!({ "path": format!("/characters/pmc/TradersInfo/{id}"), "name": names.get(id), "value": v }));
                }
            }
            let total = hits.len();
            hits.truncate(40);
            let known: Vec<Value> = ids.iter().take(30).map(|(id, name)| json!({ "id": id, "name": name })).collect();
            return Ok(json!({ "total": total, "hits": hits, "ids": known }));
        }
        let value = profile.pointer(&path).ok_or_else(|| AppError::new(format!("存档里没有 {path}")))?;
        // 深的写不下就少展开一层
        for (depth, keep) in [(6, 60), (4, 40), (3, 25), (2, 15), (1, 15)] {
            let shown = sf::outline(value, depth, keep);
            if serde_json::to_string(&shown)?.len() <= 16_000 || depth == 1 {
                return Ok(json!({ "path": path, "value": shown }));
            }
        }
        unreachable!("最后一档一定返回")
    })
    .await
}

/// 按路径修改存档。body 为 { id, end, ops, dry }；`dry` 只算出会改成什么样，不写入。
pub async fn edit(paths: &Paths, records: &Records, body: &Value) -> AppResult<Value> {
    let config = load_config(paths).await;
    let project = writable(&config, body)?;
    let root = PathBuf::from(&project.path);
    let id = text(body, "id").to_string();
    let file = source_file(&root, &id)?;
    let ops: Vec<Value> = body.get("ops").and_then(Value::as_array).cloned().unwrap_or_default();
    let (stamp, data, changes) = blocking(move || {
        let save = load(&file)?;
        let mut profile = save.profile;
        no_bots(&profile)?;
        let base = load_base(&root)?;
        let trouble = |p: &Value| -> usize { sf::issues(p).iter().map(|i| i.count).sum() };
        let strange = |p: &Value| -> HashSet<String> { sf::foreign(p, &base.catalog).into_iter().map(|f| f.id).collect() };
        let (old_trouble, old_strange) = (trouble(&profile), strange(&profile));
        let changes = sf::edit(&mut profile, &ops)?;
        if trouble(&profile) > old_trouble {
            return Err(AppError::new("这样改会让物品找不到所在的箱子或编号重复，没有写入"));
        }
        if let Some(id) = strange(&profile).difference(&old_strange).next() {
            return Err(AppError::new(format!("{id} 在这个 SPT 里不存在，写进去服务端会拒绝读取，没有写入")));
        }
        Ok((save.stamp, serde_json::to_vec(&profile)?, changes))
    })
    .await?;
    if body.get("dry").and_then(Value::as_bool) == Some(true) {
        return Ok(json!({ "changes": changes }));
    }
    let touch = sync::Touch::begin(paths, &config, &project.id, &id).await?;
    let backup = profile_backup::replace(
        paths,
        &project.id,
        Path::new(&project.path),
        &format!("{id}.json"),
        Some(stamp),
        &data,
        "AI 修改存档前",
    )
    .await?;
    let followed = touch.edited(paths, records).await;
    let mut out = Map::from_iter([("changes".to_string(), json!(changes)), ("followed".to_string(), followed)]);
    out.insert("backup".into(), backup_id(backup.as_ref()));
    Ok(Value::Object(out))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    const SAVE: &str = "6a0000000000000000000a01";
    const MOD_ITEM: &str = "aaaaaaaaaaaaaaaaaaaaaaa1";
    const GUN: &str = "5448bd6b4bdc2dfc2f8b4569";

    struct Env {
        paths: Paths,
        root: PathBuf,
    }

    impl Drop for Env {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    impl Env {
        /// 主端是 4.1.5，Fika 端位置放一份 5.0（会换算、会收起模组内容）
        async fn new() -> Self {
            let root = std::env::temp_dir().join(format!("spt-saves-{}", crate::util::uid()));
            let env = Env { paths: Paths::new(root.clone(), root.join("data")), root };
            env.spt("old", "4.1.5", "");
            env.spt("new", "5.0.0", "ConvertLegacyProgress DisabledModdedContentService");
            env.use_ends("old", "new").await;
            env
        }
        fn spt(&self, name: &str, version: &str, dll: &str) {
            let server = self.root.join(name).join("SPT_Runtime");
            let db = server.join(r"SPT_Data\database");
            let put = |p: PathBuf, s: &str| {
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, s).unwrap();
            };
            put(server.join("SPT.Server.exe"), "");
            put(self.root.join(name).join("EscapeFromTarkov.exe"), "");
            put(server.join("SPTarkov.Server.Core.dll"), dll);
            put(server.join(r"SPT_Data\configs\core.json"), &json!({ "sptVersion": version }).to_string());
            put(server.join("SPT.Server.deps.json"), &json!({ "libraries": { format!("SPTarkov.Server.Core/{version}"): {} } }).to_string());
            let items = [GUN, "55d7217a4bdc2d86028b456d", "566abbc34bdc2d92178b4576", "627a4e6b255f7527fb05a0f6"];
            put(db.join(r"templates\items.json"), &json!(items.iter().map(|i| (i.to_string(), json!({}))).collect::<Map<_, _>>()).to_string());
            put(db.join(r"templates\quests.json"), "{}");
            put(db.join(r"templates\customization.json"), "{}");
            put(db.join(r"traders\54cb50c76803fa8b248b4571\base.json"), &json!({ "loyaltyLevels": [1, 2, 3, 4] }).to_string());
            std::fs::create_dir_all(server.join(r"user\profiles")).unwrap();
        }
        async fn use_ends(&self, main: &str, fika: &str) {
            let at = |n: &str| self.root.join(n).to_string_lossy().to_string();
            crate::util::write_json(&self.paths.config_path, &json!({ "mainPath": at(main), "headlessEnabled": true, "headlessPath": at(fika) })).await.unwrap();
        }
        fn file(&self, name: &str) -> PathBuf {
            self.root.join(name).join(r"SPT_Runtime\user\profiles").join(format!("{SAVE}.json"))
        }
        fn put(&self, name: &str, v: &Value) {
            std::fs::write(self.file(name), v.to_string()).unwrap();
        }
        fn get(&self, name: &str) -> Value {
            parse(&std::fs::read(self.file(name)).unwrap()).unwrap()
        }
        fn mod_file(&self, name: &str, dir: &str, folder: &str, bytes: &[u8]) {
            let p = self.root.join(name).join(r"SPT_Runtime\user").join(dir).join(folder).join("mod.dll");
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, bytes).unwrap();
        }
    }

    fn save(version: &str) -> Value {
        let id = |n: usize| format!("{n:024x}");
        json!({
            "info": { "id": SAVE, "username": "someone", "edition": "Standard" }, "spt": { "version": version, "migrations": {} },
            "characters": { "scav": { "Info": {} }, "pmc": {
                "Info": { "Nickname": "Kestrel", "Side": "Usec", "Level": 9, "Experience": 100 },
                "Inventory": { "equipment": id(1), "stash": id(2), "items": [
                    { "_id": id(1), "_tpl": "55d7217a4bdc2d86028b456d" }, { "_id": id(2), "_tpl": "566abbc34bdc2d92178b4576" },
                    { "_id": id(3), "_tpl": MOD_ITEM, "parentId": id(2), "slotId": "hideout" }, { "_id": id(4), "_tpl": GUN, "parentId": id(3), "slotId": "main" },
                ] },
                "TradersInfo": {}, "Quests": [], "Hideout": { "Areas": [] },
            } },
        })
    }

    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[tokio::test]
    async fn lists_saves_of_both_ends_and_names_broken_ones() {
        let env = Env::new().await;
        env.put("old", &save("4.1.5 (40743)"));
        std::fs::write(env.file("new"), "{\"info\":").unwrap();
        std::fs::write(env.root.join(r"old\SPT_Runtime\user\profiles\notes.json"), "{}").unwrap();
        let all = list(&env.paths, &json!({})).await.unwrap()["saves"].clone();
        let all = all.as_array().unwrap();
        assert_eq!(all.len(), 2, "不是存档的文件不列");
        assert_eq!((all[0]["end"].as_str(), all[0]["version"].as_str(), all[0]["summary"]["level"].as_i64()), (Some("main"), Some("4.1.5"), Some(9)));
        assert_eq!((all[0]["role"].as_str(), all[1]["role"].as_str()), (Some("user"), Some("idle")), "没装 Fika 时用主端的服务端");
        assert!(all[1]["error"].as_str().unwrap().contains("不完整"));
        assert!(!json!(all).to_string().contains("someone"), "不带出账号名");
        assert!(list(&env.paths, &json!({ "dir": env.root.join("data").to_string_lossy() })).await.is_err());
    }

    /// 装了 Fika：Fika 端的才是玩家在用的，主端同一个编号的是以前留下的
    #[tokio::test]
    async fn sorts_saves_by_who_uses_them() {
        let env = Env::new().await;
        std::fs::create_dir_all(env.root.join(r"new\SPT_Runtime\user\mods\fika-server")).unwrap();
        let (mut now, mut left) = (save("4.1.5"), save("4.1.5"));
        now["characters"]["pmc"]["Info"]["Experience"] = json!(41693);
        left["characters"]["pmc"]["Info"]["Experience"] = json!(0);
        env.put("new", &now);
        env.put("old", &left);
        let mut bot = save("4.1.5");
        bot["characters"]["pmc"]["Info"]["MemberCategory"] = json!(128);
        std::fs::write(env.file("new").with_file_name("6b0000000000000000000b03.json"), bot.to_string()).unwrap();
        let of = |r: &Value| -> BTreeMap<String, (String, Value)> {
            r["saves"].as_array().unwrap().iter().map(|s| (format!("{}/{}", s["end"].as_str().unwrap(), &s["id"].as_str().unwrap()[..3]), (s["role"].as_str().unwrap().to_string(), s["ahead"].clone()))).collect()
        };
        let r = list(&env.paths, &json!({})).await.unwrap();
        assert_eq!((r["active"].as_str(), r["remote"].as_str()), (Some("headless"), Some("")));
        let got = of(&r);
        assert_eq!(got.len(), 3);
        assert_eq!(got["headless/6a0"].0, "user");
        assert_eq!(got["headless/6b0"].0, "bot");
        assert_eq!(got["main/6a0"], ("idle".to_string(), Value::Null), "空的，不用提醒");

        left["characters"]["pmc"]["Info"]["Experience"] = json!(90000);
        env.put("old", &left);
        assert_eq!(of(&list(&env.paths, &json!({})).await.unwrap())["main/6a0"], ("idle".to_string(), json!(true)), "进度更多，要提醒");
    }

    #[tokio::test]
    async fn tells_missing_mods_from_installed_ones() {
        let env = Env::new().await;
        env.put("old", &save("4.1.5"));
        let ask = json!({ "id": SAVE, "end": "main" });
        let r = check(&env.paths, &ask).await.unwrap();
        assert_eq!((r["need"].as_i64(), r["mods"][0]["state"].as_str()), (Some(1), Some("none")), "一个模组都没装，肯定是缺了");

        env.mod_file("old", "mods", "Other", b"nothing here");
        let r = check(&env.paths, &ask).await.unwrap();
        assert_eq!((r["need"].as_i64(), r["mods"][0]["state"].as_str()), (Some(0), Some("maybe")), "装着别的模组时不能断定");

        env.mod_file("old", "dis_mods", "Backport", &utf16(&format!("x{MOD_ITEM}-")));
        let r = check(&env.paths, &ask).await.unwrap();
        assert_eq!((r["need"].as_i64(), r["mods"][0]["state"].as_str(), r["mods"][0]["key"].as_str()), (Some(1), Some("off"), Some("Backport")));

        let mut odd = vec![0x7f]; // 奇数位置开始的 UTF-16 也要认得
        odd.extend(utf16(&format!("\"{}\"", MOD_ITEM.to_uppercase())));
        env.mod_file("old", "mods", "Backport", &odd);
        let r = check(&env.paths, &ask).await.unwrap();
        assert_eq!((r["need"].as_i64(), r["mods"][0]["state"].as_str(), r["mods"][0]["items"].as_i64()), (Some(0), Some("on"), Some(1)));
    }

    #[tokio::test]
    async fn compares_with_a_version_that_is_not_installed_yet() {
        let env = Env::new().await;
        env.put("old", &save("4.1.5"));
        let at = |v: &str| json!({ "id": SAVE, "end": "main", "version": v });
        let r = check(&env.paths, &at("5.0.0")).await.unwrap();
        assert_eq!((r["stop"].clone(), r["need"].as_i64(), r["mods"][0]["state"].as_str(), r["auto"].as_array().unwrap().len()), (Value::Null, Some(0), Some("park"), 4));
        let r = check(&env.paths, &at("4.1.6")).await.unwrap();
        assert_eq!((r["need"].as_i64(), r["auto"].as_array().unwrap().len(), r["cross"].as_bool()), (Some(1), 0, Some(false)));
        assert_eq!(check(&env.paths, &at("4.0.13")).await.unwrap()["stop"], "newer");
        env.put("old", &save("3.9.8"));
        assert_eq!(check(&env.paths, &at("5.0.0")).await.unwrap()["stop"], "old");
        env.put("old", &save("3.11.4"));
        assert_eq!(check(&env.paths, &at("5.0.0")).await.unwrap()["auto"].as_array().unwrap().len(), 7);
    }

    #[tokio::test]
    async fn fixing_backs_up_first_and_can_be_undone() {
        let env = Env::new().await;
        env.put("old", &save("4.1.5"));
        let kept = fix(&env.paths, &Records::default(), &json!({ "id": SAVE, "end": "main", "out": [] })).await.unwrap();
        assert_eq!(kept["left"], json!(["来源不明的模组"]));
        assert_eq!(env.get("old"), save("4.1.5"), "什么都没选就不改内容");

        let r = fix(&env.paths, &Records::default(), &json!({ "id": SAVE, "end": "main", "out": [""] })).await.unwrap();
        assert_eq!((r["itemsOut"].as_i64(), r["mailed"].as_i64(), r["after"]["level"].as_i64()), (Some(1), Some(1), Some(9)));
        assert!(!env.get("old").to_string().contains(MOD_ITEM));
        assert_eq!(check(&env.paths, &json!({ "id": SAVE, "end": "main" })).await.unwrap()["need"], 0);
        let dir = profile_backup::backup_root(&env.paths, "main").join(r["backup"].as_str().unwrap());
        assert!(std::fs::read_to_string(dir.join(format!("{SAVE}.removed.txt"))).unwrap().contains(MOD_ITEM));

        let root = env.root.join("old");
        profile_backup::restore(&env.paths, "main", &root, r["backup"].as_str().unwrap(), &format!("{SAVE}.json")).await.unwrap();
        assert_eq!(env.get("old"), save("4.1.5"));
        assert!(profile_backup::restore(&env.paths, "main", &root, r["backup"].as_str().unwrap(), "other.json").await.is_err());
    }

    #[tokio::test]
    async fn brings_a_save_over_and_checks_it_after_the_server_converted_it() {
        let env = Env::new().await;
        env.put("old", &save("4.1.5"));
        let ask = json!({ "id": SAVE, "end": "main", "target": "headless" });
        assert_eq!(bring(&env.paths, &Records::default(), &ask).await.unwrap()["cross"], true);
        assert_eq!(env.get("old"), save("4.1.5"), "旧目录只读取");
        assert_eq!(env.get("new"), save("4.1.5"), "服务端会收起模组内容，不用我们改");
        assert_eq!(bring(&env.paths, &Records::default(), &ask).await.unwrap_err().status, Some(409), "不能悄悄覆盖");
        let moved = |v: Value| v["saves"].as_array().unwrap().iter().find(|s| s["end"] == "headless").unwrap()["moved"].clone();
        assert_eq!(moved(list(&env.paths, &json!({})).await.unwrap())["state"], "wait");

        // 服务端换算完，版本号还是旧的，只多了换算记录
        let mut converted = save("4.1.5 (40743)");
        converted["spt"]["migrations"] = json!({ "ConvertLegacyProgress500": 1 });
        converted["characters"]["pmc"]["Info"]["Experience"] = json!(80);
        env.put("new", &converted);
        let m = moved(list(&env.paths, &json!({})).await.unwrap());
        assert_eq!((m["state"].as_str(), m["fine"].as_bool(), m["before"]["experience"].as_i64()), (Some("done"), Some(true), Some(100)));
        let again = check(&env.paths, &json!({ "id": SAVE, "end": "headless" })).await.unwrap();
        assert_eq!((again["from"].as_str(), again["cross"].as_bool()), (Some("5.0.0"), Some(false)), "换算过的不再说要换算");
        forget_move(&env.paths, &json!({ "id": SAVE, "end": "headless" })).await.unwrap();
        assert!(moved(list(&env.paths, &json!({})).await.unwrap()).is_null());

        assert!(bring(&env.paths, &Records::default(), &json!({ "id": SAVE, "end": "headless", "target": "main", "overwrite": true })).await.unwrap_err().error.contains("不能带回旧版"));
    }

    #[tokio::test]
    async fn refuses_builds_that_would_lose_progress() {
        let env = Env::new().await;
        env.spt("new", "5.0.0", "early build");
        env.put("old", &save("4.1.5"));
        let err = bring(&env.paths, &Records::default(), &json!({ "id": SAVE, "end": "main", "target": "headless" })).await.unwrap_err();
        assert!(err.error.contains("还不会换算"), "{}", err.error);
        assert!(!env.file("new").exists());
        // 旧服务端缺模组：先要用户决定
        env.spt("new", "4.1.6", "");
        let ask = json!({ "id": SAVE, "end": "main", "target": "headless" });
        assert!(bring(&env.paths, &Records::default(), &ask).await.unwrap_err().error.contains("没有安装"));
        let ask = json!({ "id": SAVE, "end": "main", "target": "headless", "out": [""] });
        assert_eq!(bring(&env.paths, &Records::default(), &ask).await.unwrap()["itemsOut"], 1);
        assert!(!env.get("new").to_string().contains(MOD_ITEM));
        assert!(env.get("old").to_string().contains(MOD_ITEM));
    }

    #[tokio::test]
    async fn ai_can_look_and_edit_but_not_break_things() {
        let env = Env::new().await;
        env.put("old", &save("4.1.5"));
        let look = peek(&env.paths, &json!({ "id": SAVE, "path": "" })).await.unwrap();
        assert!(!look.to_string().contains("someone"));
        assert_eq!(peek(&env.paths, &json!({ "id": SAVE, "find": GUN })).await.unwrap()["hits"][0]["path"], "/characters/pmc/Inventory/items/3");
        let op = |path: &str, value: Value| json!({ "id": SAVE, "end": "main", "ops": [{ "op": "set", "path": path, "value": value }] });
        let mut dry = op("/characters/pmc/Info/Level", json!(10));
        dry["dry"] = json!(true);
        assert_eq!(edit(&env.paths, &Records::default(), &dry).await.unwrap()["changes"][0]["after"], 10);
        assert_eq!(env.get("old"), save("4.1.5"), "试算不写入");
        assert!(edit(&env.paths, &Records::default(), &op("/characters/pmc/Inventory/items/3/parentId", json!("ffffffffffffffffffffffff"))).await.is_err());
        assert!(edit(&env.paths, &Records::default(), &op("/characters/pmc/Inventory/items/3/_tpl", json!("bbbbbbbbbbbbbbbbbbbbbbbb"))).await.is_err());
        edit(&env.paths, &Records::default(), &op("/characters/pmc/Info/Level", json!(10))).await.unwrap();
        assert_eq!(env.get("old")["characters"]["pmc"]["Info"]["Level"], 10);
        assert!(save_path(Path::new("x"), r"..\..\config").is_err());
    }

    #[tokio::test]
    async fn works_through_a_junction() {
        let env = Env::new().await;
        env.put("old", &save("4.1.5"));
        // 存档文件夹是指向别处的链接
        let real = env.root.join("elsewhere");
        let dir = env.root.join(r"new\SPT_Runtime\user\profiles");
        std::fs::create_dir_all(&real).unwrap();
        crate::instances::create_junction(&real, &dir).unwrap();
        bring(&env.paths, &Records::default(), &json!({ "id": SAVE, "end": "main", "target": "headless" })).await.unwrap();
        assert!(real.join(format!("{SAVE}.json")).is_file());
        assert_eq!(list(&env.paths, &json!({})).await.unwrap()["saves"].as_array().unwrap().len(), 2);
    }

    /// 在真实目录的**副本**上跑一个操作：`SPT_SAVES_DIR` 主端、`SPT_SAVES_TO` 另一端、`SPT_SAVES_RUN` 是 {"action", ...}，也可以是几个依次执行。会写入，平时不跑
    #[tokio::test]
    #[ignore = "需要 SPT 目录的副本"]
    async fn runs_one_action_on_a_copy() {
        let (Ok(dir), Ok(run)) = (std::env::var("SPT_SAVES_DIR"), std::env::var("SPT_SAVES_RUN")) else { return };
        let env = Env::new().await;
        let to = std::env::var("SPT_SAVES_TO").unwrap_or_default();
        crate::util::write_json(&env.paths.config_path, &json!({ "mainPath": dir, "headlessPath": to, "headlessEnabled": !to.is_empty() })).await.unwrap();
        let ask: Value = serde_json::from_str(&run).unwrap();
        let records = crate::records::Records::default();
        let mut last = Value::Null;
        for mut ask in ask.as_array().cloned().unwrap_or_else(|| vec![ask]) {
            if ask["key"] == "last" {
                ask["key"] = last["removed"][0]["key"].clone();
            }
            if ask["list"] == "last" {
                ask["list"] = last["removed"].clone();
            }
            let mut out = match text(&ask, "action") {
                "check" => check(&env.paths, &ask).await,
                "fix" => fix(&env.paths, &Records::default(), &ask).await,
                "bring" => bring(&env.paths, &Records::default(), &ask).await,
                "edit" => edit(&env.paths, &Records::default(), &ask).await,
                "compare" => sync::compare(&env.paths, &ask).await,
                "sync" => sync::sync(&env.paths, &records, &ask).await,
                "unsync" => sync::unsync(&env.paths, &records, &ask).await,
                "auto" => sync::auto_sync(&env.paths, &records, &load_config(&env.paths).await, true).await,
                "follow" => sync::follow(&env.paths, &ask).await,
                "remove" => sync::remove(&env.paths, &records, &ask).await,
                "restore" => sync::restore(&env.paths, &Records::default(), &ask).await,
                _ => list(&env.paths, &ask).await,
            };
            if let Ok(o) = &mut out { o.as_object_mut().unwrap().remove("traderMax"); }
            last = out.as_ref().map_or(Value::Null, Value::clone);
            println!("{}", out.map_or_else(|e| format!("ERR {}", e.error), |v| v.to_string()));
        }
    }

    /// 用真实存档核对：`SPT_SAVES_DIR` 指向一个 SPT 目录。只读取，平时不跑
    #[tokio::test]
    #[ignore = "需要本机的 SPT 目录"]
    async fn reads_real_saves() {
        let Ok(dir) = std::env::var("SPT_SAVES_DIR") else { return };
        let env = Env::new().await;
        crate::util::write_json(&env.paths.config_path, &json!({ "mainPath": dir })).await.unwrap();
        for s in list(&env.paths, &json!({})).await.unwrap()["saves"].as_array().unwrap() {
            println!("{} {} {}", s["file"], s["version"], s["summary"]);
            for extra in [json!({}), json!({ "version": "5.0.0" })] {
                let mut ask = json!({ "id": s["id"], "end": "main" });
                ask.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
                let started = std::time::Instant::now();
                let mut r = check(&env.paths, &ask).await.unwrap();
                r.as_object_mut().unwrap().remove("traderMax");
                println!("  {} ms {r}", started.elapsed().as_millis());
            }
            println!("  {}", peek(&env.paths, &json!({ "id": s["id"], "find": "卢布" })).await.unwrap()["total"]);
        }
    }
}
