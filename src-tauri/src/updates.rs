//! 检查已关联的模组有没有适配当前 SPT 的新版本，并更新到那个版本。
//!
//! 只对照来源已确认的模组（从 Forge 安装，或用户手动关联），见 `links.rs`；
//! 每个模组的版本列表缓存在 `<数据目录>\library\update-cache.json`，断网时用上次的结果。

use crate::compat::{compat_level, parse_spt_range, project_family, CompatLevel, Family};
use crate::config::{list_projects, Config, Project};
use crate::detect::{detect_project, ModRow};
use crate::error::{AppError, AppResult};
use crate::forge::{forge_data, sort_forge_versions, urlencode, Forge};
use crate::forge_ops::perform_forge_install_each;
use crate::library::Library;
use crate::links::{self, EndLinks, Link, UNKNOWN_VERSION};
use crate::paths::Paths;
use crate::util::{norm_key, read_json_safe, write_json_atomic};
use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

/// Forge 批量接口一次最多查多少个模组
const BATCH: usize = 50;
/// 批量接口每个模组只带最近几个版本
const RECENT: usize = 10;
/// 同时发出的请求数
const PARALLEL: usize = 4;

// ---------------------------------------------------------------- 版本号比较

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Text(String),
    Num(u64),
}

/// 把「beta12」拆成「beta」「12」，这样 beta9 排在 beta12 前面。
fn tokens(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = text.chars().filter(char::is_ascii_alphanumeric).peekable();
    while let Some(first) = chars.peek().copied() {
        let digit = first.is_ascii_digit();
        let mut part = String::new();
        while let Some(c) = chars.next_if(|c| c.is_ascii_digit() == digit) {
            part.push(c.to_ascii_lowercase());
        }
        out.push(match part.parse() {
            Ok(n) if digit => Token::Num(n),
            _ => Token::Text(part),
        });
    }
    out
}

fn cmp_tokens(a: &[Token], b: &[Token]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        let order = match (x, y) {
            (Token::Num(x), Token::Num(y)) => x.cmp(y),
            (Token::Text(x), Token::Text(y)) => x.cmp(y),
            // 与语义化版本一致：数字排在文字前面
            (Token::Num(_), Token::Text(_)) => Ordering::Less,
            (Token::Text(_), Token::Num(_)) => Ordering::Greater,
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    a.len().cmp(&b.len())
}

/// 模组版本号：`v1.2.3`、`1.2`、`1.2.3.4`、`1.2.3b`、`1.2.3-beta.1`、`1.2.3+build`。
struct Version {
    nums: Vec<u64>,
    /// 末位数字后面的字母，例如 1.2.3b：作者用来标热修复，比 1.2.3 新
    suffix: Vec<Token>,
    pre: Vec<Token>,
}

fn parse_version(text: &str) -> Version {
    let text = text.trim().trim_start_matches(['v', 'V']);
    let text = text.split('+').next().unwrap_or("");
    let (core, pre) = text.split_once('-').unwrap_or((text, ""));
    let mut nums = Vec::new();
    let mut suffix = Vec::new();
    for part in core.split('.') {
        let digits = part.chars().take_while(char::is_ascii_digit).count();
        let Ok(n) = part[..digits].parse() else { break };
        nums.push(n);
        if digits < part.len() {
            suffix = tokens(&part[digits..]);
            break;
        }
    }
    while nums.last() == Some(&0) {
        nums.pop();
    }
    Version { nums, suffix, pre: tokens(pre) }
}

/// 比较两个模组版本号。多出来的 .0 不算更新；预发布版比同号正式版旧。
pub fn cmp_mod_version(a: &str, b: &str) -> Ordering {
    let (a, b) = (parse_version(a), parse_version(b));
    a.nums
        .cmp(&b.nums)
        .then_with(|| cmp_tokens(&a.suffix, &b.suffix))
        .then_with(|| match (a.pre.is_empty(), b.pre.is_empty()) {
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            _ => cmp_tokens(&a.pre, &b.pre),
        })
}

fn is_prerelease(version: &str) -> bool {
    !parse_version(version).pre.is_empty()
}

// ---------------------------------------------------------------- 判断有没有更新

/// Forge 上的一个版本，只留判断和展示要用的字段。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Release {
    pub version: String,
    pub constraint: String,
    pub published: String,
    pub size: u64,
    pub fika: String,
    pub notes: String,
}

impl Release {
    fn of(value: &Value) -> Self {
        let text = |field: &str| value.get(field).and_then(Value::as_str).unwrap_or("").to_string();
        Self {
            version: text("version"),
            constraint: text("spt_version_constraint"),
            published: text("published_at"),
            size: value.get("content_length").and_then(Value::as_u64).unwrap_or(0),
            fika: text("fika_compatibility"),
            notes: text("description").chars().take(6_000).collect(),
        }
    }

    fn level(&self, family: &Family) -> Option<CompatLevel> {
        compat_level(parse_spt_range(&self.constraint).as_ref(), Some(family))
    }

    fn fits(&self, family: &Family) -> bool {
        matches!(self.level(family), Some(CompatLevel::Exact | CompatLevel::Series))
    }

    fn published_at(&self) -> i64 {
        chrono::DateTime::parse_from_rfc3339(&self.published).map(|t| t.timestamp()).unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// 有适配当前系列的新版本
    Update,
    /// 有新版本，但只适配别的 SPT 系列
    Far,
    Latest,
    /// 不知道这一端是哪个 SPT 版本，或 Forge 上已经没有这个模组
    Unknown,
}

pub struct Verdict<'a> {
    pub status: Status,
    pub target: Option<&'a Release>,
    pub newest: Option<&'a Release>,
}

/// 现在装的是 `current`，这一端该更新到哪个版本。`releases` 按发布时间从新到旧排列。
pub fn judge<'a>(releases: &'a [Release], current: &str, family: Option<&Family>) -> Verdict<'a> {
    let unknown = current == UNKNOWN_VERSION || current.is_empty();
    let newer = |r: &Release| unknown || cmp_mod_version(&r.version, current) == Ordering::Greater;
    let highest = |list: &[&'a Release]| list.iter().copied().max_by(|a, b| cmp_mod_version(&a.version, &b.version));
    // 装的是正式版时，只有没有别的正式版可用才考虑预发布版
    let stable_first = |list: Vec<&'a Release>| -> Vec<&'a Release> {
        let stable: Vec<_> = list.iter().copied().filter(|r| !is_prerelease(&r.version)).collect();
        if stable.is_empty() || (!unknown && is_prerelease(current)) { list } else { stable }
    };
    let newest = highest(&stable_first(releases.iter().collect()));
    let Some(family) = family else { return Verdict { status: Status::Unknown, target: None, newest } };

    let target = highest(&stable_first(releases.iter().filter(|r| r.fits(family)).collect()));
    let installed = releases.iter().find(|r| !unknown && cmp_mod_version(&r.version, current) == Ordering::Equal);
    let better = target.is_some_and(|t| {
        // 换系列时作者可能重新从小版本号编起：装着的不适配，而适配的那个发布得更晚，也算更新
        newer(t) || installed.is_some_and(|i| !i.fits(family) && t.published_at() > i.published_at())
    });
    let status = if better {
        Status::Update
    } else if newest.is_some_and(|n| newer(n) && !n.fits(family)) {
        Status::Far
    } else {
        Status::Latest
    };
    Verdict { status, target: target.filter(|_| better), newest }
}

// ---------------------------------------------------------------- 版本列表缓存

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    /// 查询时间，毫秒
    time: i64,
    name: String,
    author: String,
    url: String,
    releases: Vec<Release>,
    /// `releases` 是否是全部版本，而不只是最近几个
    full: bool,
    /// Forge 上已经查不到
    missing: bool,
}

impl Known {
    fn of(value: &Value, now: i64) -> Self {
        let text = |field: &str| value.get(field).and_then(Value::as_str).unwrap_or("").to_string();
        let versions = value.get("versions").and_then(Value::as_array).cloned().unwrap_or_default();
        Self {
            time: now,
            name: text("name"),
            author: value.pointer("/owner/name").and_then(Value::as_str).unwrap_or("").to_string(),
            url: text("detail_url"),
            full: versions.len() < RECENT,
            releases: sort_forge_versions(versions).iter().map(Release::of).collect(),
            missing: false,
        }
    }

    /// 上次已经取过全部版本时，把更早的接在后面，免得每次都重新取一遍。
    fn keep_history(&mut self, old: &Known) {
        if self.full || !old.full {
            return;
        }
        let oldest = self.releases.iter().map(Release::published_at).min().unwrap_or(0);
        let known: HashSet<&str> = self.releases.iter().map(|r| r.version.as_str()).collect();
        // 中间断开的话说明有版本没取到，不能当作全部
        if !old.releases.iter().any(|r| known.contains(r.version.as_str())) {
            return;
        }
        let earlier: Vec<Release> = old
            .releases
            .iter()
            .filter(|r| r.published_at() < oldest && !known.contains(r.version.as_str()))
            .cloned()
            .collect();
        self.releases.extend(earlier);
        self.full = true;
    }
}

type Cache = BTreeMap<u64, Known>;

fn cache_file(paths: &Paths) -> PathBuf {
    paths.data_dir.join("library").join("update-cache.json")
}

async fn load_cache(paths: &Paths) -> Cache {
    read_json_safe(cache_file(paths)).await.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

/// 取得这些模组的版本列表。返回缓存，以及没能连上 Forge 时的说明。
async fn refresh(paths: &Paths, forge: &Arc<Forge>, ids: &BTreeSet<u64>, max_age_ms: i64) -> (Cache, String) {
    let mut cache = load_cache(paths).await;
    let now = chrono::Utc::now().timestamp_millis();
    let stale: Vec<u64> =
        ids.iter().copied().filter(|id| cache.get(id).is_none_or(|k| now - k.time >= max_age_ms)).collect();
    if stale.is_empty() {
        return (cache, String::new());
    }
    let answers: Vec<(Vec<u64>, AppResult<Value>)> = stream::iter(stale.chunks(BATCH).map(<[u64]>::to_vec))
        .map(|chunk| async move {
            let list = chunk.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
            let query = format!("/mods?filter%5Bid%5D={}&per_page={BATCH}&include=versions", urlencode(&list));
            (chunk, forge.get(&query, 0).await)
        })
        .buffer_unordered(PARALLEL)
        .collect()
        .await;
    let mut warning = String::new();
    for (chunk, answer) in answers {
        let value = match answer {
            // 离线时 Forge 客户端会给出旧结果；这里自己的缓存更准，不用它
            Ok(value) if value.get("_offline").is_none() => value,
            Ok(_) => {
                warning = forge.status().await["warning"].as_str().unwrap_or("连不上 Forge").to_string();
                continue;
            }
            Err(err) => {
                warning = err.error;
                continue;
            }
        };
        let mut found: HashMap<u64, Known> = forge_data(&value)
            .iter()
            .filter_map(|m| Some((m.get("id")?.as_u64()?, Known::of(m, now))))
            .collect();
        for id in chunk {
            let mut known = found.remove(&id).unwrap_or(Known { time: now, missing: true, full: true, ..Default::default() });
            if let Some(old) = cache.get(&id) {
                if known.missing {
                    (known.name, known.author, known.url) = (old.name.clone(), old.author.clone(), old.url.clone());
                } else {
                    known.keep_history(old);
                }
            }
            cache.insert(id, known);
        }
    }
    (cache, warning)
}

// ---------------------------------------------------------------- 两端装了什么

struct Item {
    row: ModRow,
    link: Link,
}

struct End {
    project: Project,
    spt_version: String,
    rows: Vec<ModRow>,
    links: EndLinks,
    items: Vec<Item>,
}

impl End {
    fn sides(&self, id: u64) -> Sides {
        let has = |server: bool| self.items.iter().any(|i| i.link.id == id && (i.row.component == "server") == server);
        Sides { server: has(true), client: has(false) }
    }
}

async fn read_ends(paths: &Paths, config: &Config) -> AppResult<Vec<End>> {
    let mut out = Vec::new();
    for project in list_projects(config) {
        let links = links::read_end(paths, &project).await?;
        let rows = links::scan(&project).await;
        let items = rows
            .iter()
            .filter(|row| !row.protected)
            .filter_map(|row| {
                let link = links.find(&row.component, &row.key, &row.version)?;
                Some(Item { row: row.clone(), link })
            })
            .collect();
        let spt_version = detect_project(&project.path).await.spt_version;
        out.push(End { project, spt_version, rows, links, items });
    }
    Ok(out)
}

/// 一端装了这个模组的哪几侧。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sides {
    pub server: bool,
    pub client: bool,
}

/// 更新时要不要只装一侧：用户把两侧分开装在两端（例如 Fika 端只装服务端）时保持原样。
/// 另一端没有补上缺的那一侧时整包安装：新版可能新增了另一侧，缺了就用不了。
pub fn side_filter(mine: Sides, other: Sides) -> Option<&'static str> {
    match (mine.server, mine.client) {
        (true, false) if other.client => Some("server"),
        (false, true) if other.server => Some("client"),
        _ => None,
    }
}

// ---------------------------------------------------------------- 检查更新

/// 检查全部已关联的模组。`max_age_ms` 以内查过的不再联网。
pub async fn check(paths: &Paths, config: &Config, forge: &Arc<Forge>, max_age_ms: i64) -> AppResult<Value> {
    let ends = read_ends(paths, config).await?;
    let ids: BTreeSet<u64> = ends.iter().flat_map(|e| e.items.iter().map(|i| i.link.id)).collect();
    let (mut cache, warning) = refresh(paths, forge, &ids, max_age_ms).await;

    // 最近几个版本里没有适配的、也看不到现在装的那个版本，就取全部版本再判断
    let families: Vec<Option<Family>> = ends.iter().map(|e| project_family(&e.spt_version)).collect();
    let deeper: Vec<u64> = ids
        .iter()
        .copied()
        .filter(|id| {
            let Some(known) = cache.get(id).filter(|k| !k.full) else { return false };
            ends.iter().zip(&families).any(|(end, family)| {
                let Some(family) = family else { return false };
                end.items.iter().filter(|i| i.link.id == *id).any(|item| {
                    let seen = known.releases.iter().any(|r| cmp_mod_version(&r.version, &item.link.version).is_eq());
                    !seen && !known.releases.iter().any(|r| r.fits(family))
                })
            })
        })
        .collect();
    if warning.is_empty() {
        let lists: Vec<(u64, AppResult<Vec<Value>>)> = stream::iter(deeper)
            .map(|id| async move { (id, forge.versions(&id.to_string()).await) })
            .buffer_unordered(PARALLEL)
            .collect()
            .await;
        for (id, list) in lists {
            if let (Ok(list), Some(known)) = (list, cache.get_mut(&id)) {
                known.releases = list.iter().map(Release::of).collect();
                known.full = true;
            }
        }
    }
    cache.retain(|id, _| ids.contains(id));
    if let Ok(value) = serde_json::to_value(&cache) {
        let _ = write_json_atomic(cache_file(paths), &value).await;
    }

    let auto = links::auto_ids(paths).await;
    let mods: Vec<Value> = ids
        .iter()
        .map(|id| {
            let known = cache.get(id);
            let mut rows = Vec::new();
            for (end, family) in ends.iter().zip(&families) {
                let items: Vec<&Item> = end.items.iter().filter(|i| i.link.id == *id).collect();
                // 同一个模组的几个组件版本不一致时，以最旧的为准
                let Some(current) = items.iter().map(|i| i.link.version.as_str()).min_by(|a, b| {
                    (*b == UNKNOWN_VERSION).cmp(&(*a == UNKNOWN_VERSION)).then_with(|| cmp_mod_version(a, b))
                }) else {
                    continue;
                };
                let releases = known.map(|k| k.releases.as_slice()).unwrap_or_default();
                let verdict = judge(releases, current, family.as_ref());
                let status = if releases.is_empty() { Status::Unknown } else { verdict.status };
                rows.push(json!({
                    "project": end.project.id,
                    "sptVersion": end.spt_version,
                    "version": current,
                    "status": status,
                    "components": items.iter().map(|i| json!({ "component": i.row.component, "key": i.row.key })).collect::<Vec<_>>(),
                    "target": verdict.target.map(|r| json!({
                        "version": r.version,
                        "constraint": r.constraint,
                        "level": family.as_ref().and_then(|f| r.level(f)).map(CompatLevel::as_str),
                        "published": r.published,
                        "size": r.size,
                        "fika": r.fika,
                        "notes": r.notes,
                    })),
                    "newest": verdict.newest.map(|r| json!({ "version": r.version, "constraint": r.constraint })),
                }));
            }
            let saved = ends.iter().flat_map(|e| &e.items).find(|i| i.link.id == *id && !i.link.name.is_empty());
            let name = known.map(|k| k.name.clone()).filter(|n| !n.is_empty());
            json!({
                "id": id,
                "name": name.or_else(|| saved.map(|i| i.link.name.clone())).unwrap_or_default(),
                "author": known.map(|k| k.author.clone()).unwrap_or_default(),
                "url": known.map(|k| k.url.clone()).unwrap_or_default(),
                "auto": auto.contains(id),
                "missing": known.is_some_and(|k| k.missing),
                "checked": known.is_some(),
                "ends": rows,
            })
        })
        .collect();
    let checked_at = ids.iter().filter_map(|id| cache.get(id)).map(|k| k.time).min();
    let checked_at = checked_at.or_else(|| warning.is_empty().then(|| chrono::Utc::now().timestamp_millis()));
    Ok(json!({ "mods": mods, "checkedAt": checked_at, "warning": warning }))
}

// ---------------------------------------------------------------- 更新

/// 更新时缺哪些前置。`wanted` 为（模组编号，要装的版本，装到哪一端）。
/// 返回（缺少的前置，没能查到前置的模组编号）：手动更新时查不到也可以继续，自动更新时应该留给用户处理。
pub async fn missing_dependencies(
    paths: &Paths,
    config: &Config,
    forge: &Arc<Forge>,
    wanted: &[(u64, String, String)],
) -> AppResult<(Vec<Value>, BTreeSet<u64>)> {
    let ends = read_ends(paths, config).await?;
    let mut lookups = Vec::new();
    for (id, version, project) in wanted {
        if let Some(at) = ends.iter().position(|e| e.project.id == *project) {
            lookups.push((*id, version.clone(), at, ends[at].spt_version.clone()));
        }
    }
    let answers: Vec<(u64, usize, AppResult<Value>)> = stream::iter(lookups)
        .map(|(id, version, at, spt)| async move {
            (id, at, forge.dependencies(&id.to_string(), &version, &spt).await)
        })
        .buffered(PARALLEL)
        .collect()
        .await;
    let mut out: Vec<Value> = Vec::new();
    let mut unknown = BTreeSet::new();
    for (id, at, answer) in answers {
        let end = &ends[at];
        let Ok(answer) = answer else {
            unknown.insert(id);
            continue;
        };
        let deps = answer.get("deps").and_then(Value::as_array).cloned().unwrap_or_default();
        for dep in deps {
            if dependency_installed(&dep, end) {
                continue;
            }
            let same = |v: &Value| v["id"] == dep["id"] && v["project"] == json!(end.project.id);
            if out.iter().any(same) {
                continue;
            }
            let mut dep = dep.clone();
            dep["project"] = json!(end.project.id);
            dep["parentId"] = json!(id);
            out.push(dep);
        }
    }
    Ok((out, unknown))
}

fn dependency_installed(dep: &Value, end: &End) -> bool {
    let id = dep.get("id").and_then(Value::as_u64);
    if end.items.iter().any(|i| Some(i.link.id) == id) || end.links.mentions(id) {
        return true;
    }
    // 手动装的前置没有编号，按名称认：宁可少提示，也不重复装一份
    let name = norm_key(dep.get("name").and_then(Value::as_str).unwrap_or(""));
    name.len() >= 4
        && end.rows.iter().any(|row| {
            [&row.name, &row.key].into_iter().map(|n| norm_key(n)).any(|n| n.len() >= 4 && (n.contains(&name) || name.contains(&n)))
        })
}

/// 把一个模组更新到指定版本。`wanted` 为（端，版本）。
pub async fn update(
    paths: &Paths,
    config: &Config,
    forge: &Arc<Forge>,
    library: &Library,
    id: u64,
    wanted: &[(Project, String)],
) -> AppResult<Value> {
    let ends = read_ends(paths, config).await?;
    let mut by_version: BTreeMap<&str, Vec<(Project, Option<&str>)>> = BTreeMap::new();
    for (project, version) in wanted {
        let mine = ends.iter().find(|e| e.project.id == project.id).map(|e| e.sides(id)).unwrap_or_default();
        if mine == Sides::default() {
            return Err(AppError::new(format!("{}里已经没有这个模组，或者关联已经取消，请刷新列表", project.name)));
        }
        let other = ends.iter().find(|e| e.project.id != project.id).map(|e| e.sides(id)).unwrap_or_default();
        by_version.entry(version).or_default().push((project.clone(), side_filter(mine, other)));
    }
    let name = ends.iter().flat_map(|e| &e.items).find(|i| i.link.id == id).map(|i| i.link.name.clone());
    let mut extra = json!({});
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        extra["forgeName"] = json!(name);
    }
    let mut installed = Vec::new();
    let mut last = Value::Null;
    for (version, targets) in by_version {
        let result =
            perform_forge_install_each(paths, config, forge, library, &id.to_string(), version, &targets, false, &extra)
                .await?;
        if result["ok"] != json!(true) {
            return Err(AppError::new(format!(
                "版本不兼容：{version} 适配 SPT {}",
                result["modCompat"].as_str().unwrap_or("未知")
            )));
        }
        installed.extend(result["installed"].as_array().cloned().unwrap_or_default());
        last = result;
    }
    last["installed"] = Value::Array(installed);
    Ok(last)
}

// ---------------------------------------------------------------- 找对应的 Forge 模组

/// 给没有关联的模组找名称对得上的 Forge 模组。`items` 为（标识，名称，文件夹名）。
pub async fn suggest(forge: &Arc<Forge>, items: Vec<(String, String, String)>) -> Value {
    let found: Vec<(String, Option<Value>)> = stream::iter(items)
        .map(|(tag, name, key)| async move { (tag, forge.match_mod(&name, &key).await.ok().flatten()) })
        .buffer_unordered(PARALLEL)
        .collect()
        .await;
    let map = found
        .into_iter()
        .map(|(tag, hit)| {
            // 只对上零散几个词的不拿来提示，让用户自己搜
            let hit = hit.filter(|h| h.get("confidence").and_then(Value::as_str) != Some("partial"));
            (tag, hit.unwrap_or(Value::Null))
        })
        .collect();
    Value::Object(map)
}

/// 搜索 Forge 模组：名称、页面链接（`/mod/791/…`）或编号都可以。
pub async fn search(forge: &Arc<Forge>, text: &str) -> AppResult<Value> {
    let text = text.trim();
    let query = match mod_id_in(text) {
        Some(id) => format!("/mods?filter%5Bid%5D={id}&per_page=1"),
        None if text.chars().count() < 2 => return Ok(json!({ "results": [] })),
        None => format!("/mods?query={}&per_page=8", urlencode(text)),
    };
    let value = forge.get(&query, 600_000).await?;
    let results: Vec<Value> = forge_data(&value)
        .iter()
        .map(|m| {
            json!({
                "id": m.get("id"),
                "name": m.get("name"),
                "author": m.pointer("/owner/name").cloned().unwrap_or(json!("")),
                "downloads": m.get("downloads").cloned().unwrap_or(json!(0)),
                "thumbnail": m.get("thumbnail").cloned().unwrap_or(json!("")),
            })
        })
        .collect();
    Ok(json!({ "results": results }))
}

fn mod_id_in(text: &str) -> Option<u64> {
    static LINK: once_cell::sync::Lazy<regex::Regex> =
        once_cell::sync::Lazy::new(|| regex::Regex::new(r"(?i)(?:^#?|/mod/)(\d{1,9})(?:$|[/?#])").unwrap());
    LINK.captures(text)?.get(1)?.as_str().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(version: &str, constraint: &str, day: u32) -> Release {
        Release {
            version: version.into(),
            constraint: constraint.into(),
            published: format!("2026-10-{day:02}T00:00:00Z"),
            ..Default::default()
        }
    }

    fn verdict(releases: &[Release], current: &str, spt: &str) -> (Status, String, String) {
        let v = judge(releases, current, project_family(spt).as_ref());
        let text = |r: Option<&Release>| r.map(|r| r.version.clone()).unwrap_or_default();
        (v.status, text(v.target), text(v.newest))
    }

    #[test]
    fn versions_compare_like_people_expect() {
        for (older, newer) in [
            ("1.0.4", "1.0.5"),
            ("1.9.0", "1.10.0"),
            ("v1.2", "1.2.1"),
            ("1.2.3", "1.2.3.1"),
            ("1.2.3", "1.2.3b"),
            ("1.2.3a", "1.2.3b"),
            ("2.0.0-beta.2", "2.0.0-beta.10"),
            ("2.0.0-beta9", "2.0.0-beta12"),
            ("2.0.0-rc1", "2.0.0"),
            ("0.9", "1"),
        ] {
            assert_eq!(cmp_mod_version(older, newer), Ordering::Less, "{older} < {newer}");
            assert_eq!(cmp_mod_version(newer, older), Ordering::Greater, "{newer} > {older}");
        }
        for (a, b) in [("1.0", "1.0.0"), ("v1.2.3", "1.2.3"), ("1.2.3+build5", "1.2.3"), ("1.0.0.0", "1")] {
            assert_eq!(cmp_mod_version(a, b), Ordering::Equal, "{a} = {b}");
        }
    }

    #[test]
    fn only_versions_of_the_same_series_are_offered() {
        let list = [
            release("5.0.0", "~5.0.0", 9),
            release("4.5.1", "~4.1.3", 8),
            release("4.5.0", "~4.1.0", 7),
            release("4.4.3", "~4.0.0", 6),
        ];
        // 5.0.0 只适配别的系列，仍然给出同系列里最高的
        assert_eq!(verdict(&list, "4.5.0", "4.1.0"), (Status::Update, "4.5.1".into(), "5.0.0".into()));
        assert_eq!(verdict(&list, "4.5.1", "4.1.5"), (Status::Far, String::new(), "5.0.0".into()));
        assert_eq!(verdict(&list, "4.4.3", "4.0.14"), (Status::Far, String::new(), "5.0.0".into()));
        assert_eq!(verdict(&list, "5.0.0", "5.0.0"), (Status::Latest, String::new(), "5.0.0".into()));
        assert_eq!(verdict(&list, "?", "4.1.5"), (Status::Update, "4.5.1".into(), "5.0.0".into()));
        assert_eq!(verdict(&list, "4.5.0", "").0, Status::Unknown);
    }

    #[test]
    fn versions_without_a_usable_constraint_are_never_offered() {
        let list = [release("2.0.0", "", 9), release("1.9.0", "随便写的", 8), release("1.0.0", "~4.1.0", 1)];
        assert_eq!(verdict(&list, "1.0.0", "4.1.5"), (Status::Far, String::new(), "2.0.0".into()));
    }

    #[test]
    fn prereleases_are_not_pushed_onto_stable_users() {
        let list = [release("2.0.0-beta.2", "~4.1.0", 9), release("1.0.0", "~4.1.0", 1)];
        assert_eq!(verdict(&list, "1.0.0", "4.1.5").0, Status::Latest);
        assert_eq!(verdict(&list, "2.0.0-beta.1", "4.1.5").1, "2.0.0-beta.2");
        // 只有预发布版适配这个系列
        let list = [release("2.0.0-beta.2", "~5.0.0", 9), release("1.0.0", "~4.1.0", 1)];
        assert_eq!(verdict(&list, "1.0.0", "5.0.0").1, "2.0.0-beta.2");
    }

    #[test]
    fn renumbered_releases_for_a_new_series_still_count() {
        let list = [release("1.0.0", "~4.1.0", 9), release("3.11.5", "~4.0.0", 1)];
        assert_eq!(verdict(&list, "3.11.5", "4.1.5").1, "1.0.0");
        // 装着的本来就适配时不倒着换
        assert_eq!(verdict(&list, "3.11.5", "4.0.14").0, Status::Latest);
    }

    #[test]
    fn split_installs_stay_split() {
        let sides = |server, client| Sides { server, client };
        assert_eq!(side_filter(sides(true, true), sides(true, false)), None);
        assert_eq!(side_filter(sides(true, false), sides(true, true)), Some("server"));
        assert_eq!(side_filter(sides(false, true), sides(true, false)), Some("client"));
        // 另一端也没有服务端部分：整包安装
        assert_eq!(side_filter(sides(false, true), sides(false, true)), None);
        assert_eq!(side_filter(sides(false, true), Sides::default()), None);
    }

    #[test]
    fn history_is_kept_only_when_it_connects() {
        let known = |versions: &[(&str, u32)], full| Known {
            releases: versions.iter().map(|(v, d)| release(v, "~4.1.0", *d)).collect(),
            full,
            ..Default::default()
        };
        let old = known(&[("1.3", 8), ("1.2", 6), ("1.1", 4), ("1.0", 2)], true);
        let mut new = known(&[("1.4", 9), ("1.2", 6), ("1.1", 4)], false);
        new.keep_history(&old);
        // 1.3 已经从 Forge 撤下，不再出现
        assert_eq!(new.releases.iter().map(|r| r.version.as_str()).collect::<Vec<_>>(), ["1.4", "1.2", "1.1", "1.0"]);
        assert!(new.full);
        let mut gap = known(&[("3.0", 20)], false);
        gap.keep_history(&old);
        assert!(!gap.full);
    }

    #[test]
    fn mod_ids_are_read_from_links_and_numbers() {
        assert_eq!(mod_id_in("https://sp-mod.com/mod/791/sain"), Some(791));
        assert_eq!(mod_id_in("https://sp-mod.com/mod/791"), Some(791));
        assert_eq!(mod_id_in("791"), Some(791));
        assert_eq!(mod_id_in("#791"), Some(791));
        assert_eq!(mod_id_in("Item Info 2"), None);
        assert_eq!(mod_id_in("SAIN"), None);
    }
}

/// 从关联到更新完成的整个过程，Forge 用本机的假服务代替。
#[cfg(all(test, windows))]
mod flow_tests {
    use super::*;
    use crate::config::save_config;
    use crate::download::{settings_from_config, Net};
    use crate::install_tx::tests::put;
    use crate::links::Target;
    use crate::mods::{copy_mod_between_projects, read_manifests, uninstall_component};
    use std::io::Write;
    use std::path::Path;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const CLIENT: &[u8] = b"MZ....BSJB....BepInEx....UnityEngine";
    const SERVER: &[u8] = b"MZ....BSJB....SPTarkov.Server.Core....SPTarkov.DI";

    struct Env {
        paths: Paths,
        config: Config,
        forge: Arc<Forge>,
        library: Library,
        server: tokio::task::JoinHandle<()>,
    }

    /// 只认模组 77：1.1.0 适配 4.1，2.0.0 只适配 5.0。
    fn answer(path: &str) -> Value {
        let version = |v: &str, constraint: &str, day: u32| {
            json!({
                "version": v, "spt_version_constraint": constraint, "content_length": 1234, "description": "改了一些东西",
                "fika_compatibility": "compatible", "published_at": format!("2026-10-{day:02}T00:00:00Z"),
            })
        };
        let versions = json!([version("2.0.0", "~5.0.0", 9), version("1.1.0", "~4.1.0", 5), version("1.0.0", "~4.1.0", 1)]);
        if path.starts_with("/mod/77/versions") {
            json!({ "success": true, "data": versions, "meta": { "current_page": 1, "last_page": 1 } })
        } else if path.starts_with("/mods/dependencies") {
            json!({ "success": true, "data": { "77:1.1.0": [
                { "id": 5, "name": "Big Brain", "latest_compatible_version": { "version": "1.4.0" } },
                { "id": 6, "name": "Waypoints", "latest_compatible_version": { "version": "2.0.0" } },
            ] } })
        } else {
            json!({ "success": true, "data": [
                { "id": 77, "name": "Demo Mod", "owner": { "name": "somebody" }, "detail_url": "", "versions": versions },
            ] })
        }
    }

    impl Env {
        async fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!("spt-updates-{tag}-{}", crate::util::uid()));
            let paths = Paths::new(root.clone(), root.join("data"));
            for side in ["main", "headless"] {
                put(&root.join(side), r"SPT_Runtime\SPT.Server.exe", b"");
                put(&root.join(side), r"SPT_Runtime\SPT_Data\configs\core.json", br#"{"sptVersion":"4.1.5"}"#);
                put(&root.join(side), r"BepInEx\plugins\.keep", b"");
            }
            let text = |dir: &str| root.join(dir).to_string_lossy().to_string();
            let config = Config {
                main_path: text("main"),
                headless_path: text("headless"),
                archive_dir: text("downloads"),
                download_proxy: "direct".into(),
                ..Default::default()
            };
            save_config(&paths, &config).await.unwrap();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                while let Ok((mut socket, _)) = listener.accept().await {
                    let mut request = vec![0u8; 8192];
                    let n = socket.read(&mut request).await.unwrap_or(0);
                    let path = String::from_utf8_lossy(&request[..n]).split(' ').nth(1).unwrap_or("").to_string();
                    let body = answer(&path).to_string();
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(format!("{head}{body}").as_bytes()).await;
                }
            });
            let net = Net::new();
            net.apply(settings_from_config(&config));
            Self { forge: Forge::with_base(&paths, net, base), library: Library::new(&paths), paths, config, server }
        }

        fn project(&self, id: &str) -> Project {
            crate::config::project_from_config(&self.config, id).unwrap()
        }

        fn dir(&self, id: &str) -> PathBuf {
            PathBuf::from(self.project(id).path)
        }

        fn target(&self, project: &str, component: &str, key: &str) -> Target {
            Target { project: self.project(project), component: component.into(), key: key.into() }
        }

        /// 放一个压缩包并记成已经从 Forge 下载过
        async fn downloaded(&self, version: &str, files: &[(&str, &[u8])]) {
            let file = Path::new(&self.config.archive_dir).join(format!("Demo-{version}.zip"));
            std::fs::create_dir_all(&self.config.archive_dir).unwrap();
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
            for (name, data) in files {
                zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(data).unwrap();
            }
            zip.finish().unwrap();
            self.library.remember(&self.config.archive_dir, "77", version, &file).await.unwrap();
        }

        async fn check(&self) -> Value {
            check(&self.paths, &self.config, &self.forge, 0).await.unwrap()
        }

        async fn link_of(&self, project: &str, component: &str, key: &str) -> Option<Link> {
            links::read_end(&self.paths, &self.project(project)).await.unwrap().find(component, key, "")
        }
    }

    impl Drop for Env {
        fn drop(&mut self) {
            self.server.abort();
            let _ = std::fs::remove_dir_all(&self.paths.app_dir);
        }
    }

    #[tokio::test]
    async fn a_hand_copied_mod_is_linked_checked_and_updated() {
        let env = Env::new("flow").await;
        let (main, fika) = (env.dir("main"), env.dir("headless"));
        put(&main, r"BepInEx\plugins\Demo\Demo.dll", CLIENT);
        let old_lib = put(&main, r"BepInEx\plugins\Demo\OldLib.dll", b"MZ old");
        let notes = put(&main, r"BepInEx\plugins\Demo\notes.txt", b"mine");
        for side in [&main, &fika] {
            put(side, r"SPT_Runtime\user\mods\Demo-Server\Demo.dll", SERVER);
        }
        let config = put(&main, r"SPT_Runtime\user\mods\Demo-Server\config\config.json", b"{\"mine\":1}");

        assert_eq!(env.check().await["mods"], json!([]), "没有关联就不检查");
        let targets =
            [env.target("main", "client", "Demo"), env.target("main", "server", "Demo-Server"), env.target("headless", "server", "demo-server")];
        links::link(&env.paths, &targets, 77, "Demo Mod", "1.0.0").await.unwrap();
        links::set_auto(&env.paths, 77, true).await.unwrap();

        let result = env.check().await;
        let found = &result["mods"][0];
        assert_eq!((&found["name"], &found["auto"]), (&json!("Demo Mod"), &json!(true)));
        assert_eq!(found["ends"].as_array().unwrap().len(), 2);
        for end in found["ends"].as_array().unwrap() {
            assert_eq!((&end["status"], &end["version"]), (&json!("update"), &json!("1.0.0")));
            assert_eq!((&end["target"]["version"], &end["newest"]["version"]), (&json!("1.1.0"), &json!("2.0.0")));
            assert_eq!(end["target"]["level"], json!("exact"));
        }

        env.downloaded("1.1.0", &[
            ("BepInEx/plugins/Demo/Demo.dll", b"MZ....BSJB....BepInEx....UnityEngine 1.1.0"),
            ("SPT_Runtime/user/mods/Demo-Server/Demo.dll", b"MZ....BSJB....SPTarkov.Server.Core....SPTarkov.DI 1.1.0"),
            ("SPT_Runtime/user/mods/Demo-Server/config/config.json", b"{\"new\":1}"),
        ])
        .await;
        let wanted = [(env.project("main"), "1.1.0".to_string()), (env.project("headless"), "1.1.0".to_string())];
        let done = update(&env.paths, &env.config, &env.forge, &env.library, 77, &wanted).await.unwrap();
        assert_eq!(done["installed"].as_array().unwrap().len(), 2, "{done}");

        // 旧的 DLL 清掉，用户放的文件留着，改过的配置有备份
        assert!(!old_lib.exists() && notes.exists());
        assert_eq!(std::fs::read(&config).unwrap(), b"{\"new\":1}");
        let backups: Vec<_> = walkdir::WalkDir::new(env.paths.data_dir.join("config-backups"))
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file())
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(std::fs::read(backups[0].path()).unwrap(), b"{\"mine\":1}");
        // Fika 端原来只有服务端部分，更新后还是只有服务端部分
        assert!(!fika.join(r"BepInEx\plugins\Demo").exists());
        assert!(std::fs::read(fika.join(r"SPT_Runtime\user\mods\Demo-Server\Demo.dll")).unwrap().ends_with(b"1.1.0"));

        // 关联转到安装清单里，版本跟着变，单独的记录随之删掉
        let end = links::read_end(&env.paths, &env.project("main")).await.unwrap();
        assert!(end.entries().is_empty());
        assert_eq!(end.find("client", "Demo", "").unwrap().version, "1.1.0");
        let after = env.check().await;
        assert_eq!(after["mods"][0]["ends"][0]["status"], json!("far"), "剩下的新版只适配 5.0");
        assert_eq!(after["mods"][0]["auto"], json!(true));

        // 断网：用上次的结果，并说明原因
        env.server.abort();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let offline = env.check().await;
        assert!(!offline["warning"].as_str().unwrap().is_empty());
        assert_eq!(offline["checkedAt"], after["checkedAt"]);
        assert_eq!(offline["mods"], after["mods"]);
    }

    #[tokio::test]
    async fn unlinking_sticks_and_turns_auto_update_off() {
        let env = Env::new("unlink").await;
        env.downloaded("1.0.0", &[("BepInEx/plugins/Demo/Demo.dll", CLIENT)]).await;
        let main = [env.project("main")];
        crate::forge_ops::perform_forge_install(
            &env.paths, &env.config, &env.forge, &env.library, "77", "1.0.0", &main, false, &json!({ "forgeName": "Demo Mod" }),
        )
        .await
        .unwrap();
        links::set_auto(&env.paths, 77, true).await.unwrap();
        assert_eq!(env.link_of("main", "client", "Demo").await.unwrap().version, "1.0.0");

        // 复制到另一端：关联一起带过去
        copy_mod_between_projects(&env.paths, &main[0], &env.project("headless"), "client", "Demo").await.unwrap();
        assert_eq!(env.link_of("headless", "client", "Demo").await, env.link_of("main", "client", "Demo").await);

        // 压缩包和下载记录都还在，也不会再自动认回来
        links::unlink(&env.paths, &env.config, &[env.target("main", "client", "Demo")]).await.unwrap();
        assert_eq!(env.link_of("main", "client", "Demo").await, None);
        assert!(links::auto_ids(&env.paths).await.contains(&77), "另一端还关联着");
        links::unlink(&env.paths, &env.config, &[env.target("headless", "client", "Demo")]).await.unwrap();
        assert!(links::auto_ids(&env.paths).await.is_empty());

        // 重新关联写回清单
        links::link(&env.paths, &[env.target("main", "client", "Demo")], 77, "Demo Mod", UNKNOWN_VERSION).await.unwrap();
        let manifest = &read_manifests(&env.paths, "main").await[0];
        assert_eq!((&manifest["forgeId"], manifest.get("forgeUnlinked")), (&json!(77), None));
        assert_eq!(env.check().await["mods"][0]["ends"][0]["target"]["version"], json!("1.1.0"), "版本不明按旧版本处理");
    }

    #[tokio::test]
    async fn dependencies_already_on_that_end_are_not_asked_for() {
        let env = Env::new("needs").await;
        put(&env.dir("main"), r"BepInEx\plugins\Demo.dll", CLIENT);
        put(&env.dir("main"), r"BepInEx\plugins\DrakiaXYZ-BigBrain.dll", CLIENT);
        links::link(&env.paths, &[env.target("main", "client", "Demo.dll")], 77, "Demo Mod", "1.0.0").await.unwrap();
        let wanted = [(77, "1.1.0".to_string(), "main".to_string())];
        let (needs, unknown) = missing_dependencies(&env.paths, &env.config, &env.forge, &wanted).await.unwrap();
        let names: Vec<_> = needs.iter().map(|d| d["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["Waypoints"]);
        assert!(unknown.is_empty());

        // 连不上 Forge 时要说明没查到，不能当成不缺前置
        env.server.abort();
        let wanted = [(78, "1.0.0".to_string(), "main".to_string())];
        let (needs, unknown) = missing_dependencies(&env.paths, &env.config, &env.forge, &wanted).await.unwrap();
        assert!(needs.is_empty());
        assert_eq!(unknown, [78].into());

        // 卸载后单独的关联记录不留着
        let main = env.project("main");
        uninstall_component(&env.paths, &main, "client", "Demo.dll", true, false).await.unwrap();
        links::forget(&env.paths, &main, &[links::item_key("client", "Demo.dll")].into()).await;
        assert!(links::read_end(&env.paths, &main).await.unwrap().entries().is_empty());
        let gone = update(&env.paths, &env.config, &env.forge, &env.library, 77, &[(main, "1.1.0".into())]).await;
        assert!(gone.unwrap_err().error.contains("请刷新列表"));
    }
}
