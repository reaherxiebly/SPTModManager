//! 战绩与对局收益：从 SPT 存档（`<服务端目录>\user\profiles\<编号>.json`）里读，不改动存档。
//!
//! SPT 没有提供战绩接口，存档里也只有累计数据和最近一局的计数，没有收益。4.0 起的服务端在每局结算时
//! 会马上保存存档，PMC 局还会顺带做一份备份（`profiles\backups`），所以：
//! - 管理器开着时，[`Records::sync`] 每隔几秒看一眼存档有没有变。对局进行中存档里还是开局时的装备，
//!   结算后的第一次保存就是离局时的装备，两者相减就是收益。
//! - 管理器没开的那些局，用 SPT 的备份补上：击杀等是准的，收益只能按上一份备份估算（[`Money::est`]）。
//!
//! 记下来的对局按端和存档编号存在 `<数据目录>\records\<端>\<编号>.json`。

use crate::config::Config;
use crate::detect::Detected;
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::save_owner::{self, is_headless};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;

/// 每个存档最多留多少局
const KEEP: usize = 300;
/// 一次交给界面多少局
const SHOW: usize = 50;
/// 保存时刻比对局结束晚这么多秒以上，身上的东西可能已经整理过，不能当成离局时的装备
const FRESH: i64 = 300;
/// Scav 带出的物品要等结算界面提交，最多等这么久
const SCAV_WAIT: i64 = 1800;

static REVISION: AtomicU64 = AtomicU64::new(1);

/// 数据每次有变化就加一，界面据此决定要不要重新读取
pub fn revision() -> u64 {
    REVISION.load(Ordering::Relaxed)
}

// ---------------- 价格与名称 ----------------

fn number<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Value::deserialize(d)?.as_f64().unwrap_or(0.0))
}

/// 物品模板里和估价有关的字段；数值为 0 表示没有
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Props {
    #[serde(rename = "MaxHpResource", deserialize_with = "number")]
    med: f64,
    #[serde(rename = "MaxResource", deserialize_with = "number")]
    resource: f64,
    #[serde(rename = "MaxDurability", deserialize_with = "number")]
    durability: f64,
    #[serde(rename = "MaximumNumberOfUsage", deserialize_with = "number")]
    usages: f64,
    #[serde(rename = "MaxRepairResource", deserialize_with = "number")]
    repair: f64,
    #[serde(rename = "StackMaxSize", deserialize_with = "number")]
    stack: f64,
}

#[derive(Debug, Clone, Default)]
struct Tpl {
    props: Props,
    price: f64,
    short: String,
    name: String,
}

/// 游戏数据库里用得到的部分
#[derive(Default)]
struct Refs {
    tpls: HashMap<String, Tpl>,
    /// 升到第 n+1 级需要的经验（每级单独的数量）
    exp: Vec<i64>,
    achievements: usize,
    priced: bool,
}

impl Refs {
    fn load(db: &Path) -> Self {
        #[derive(Deserialize)]
        struct Item {
            #[serde(rename = "_props", default)]
            props: Props,
        }
        #[derive(Deserialize)]
        struct Priced {
            #[serde(rename = "Id")]
            id: String,
            #[serde(rename = "Price", default, deserialize_with = "number")]
            price: f64,
        }
        #[derive(Deserialize)]
        struct Handbook {
            #[serde(rename = "Items")]
            items: Vec<Priced>,
        }
        let items: HashMap<String, Item> = read(&db.join("templates/items.json")).unwrap_or_default();
        let book: Option<Handbook> = read(&db.join("templates/handbook.json"));
        let mut tpls: HashMap<String, Tpl> =
            items.into_iter().map(|(id, x)| (id, Tpl { props: x.props, ..Tpl::default() })).collect();
        let priced = book.as_ref().is_some_and(|b| !b.items.is_empty());
        for x in book.into_iter().flat_map(|b| b.items) {
            tpls.entry(x.id).or_default().price = x.price;
        }
        for lang in ["en", "ch"] {
            let words: HashMap<String, Value> =
                read(&db.join(format!("locales/global/{lang}.json"))).unwrap_or_default();
            for (key, word) in &words {
                let Some((id, kind)) = key.split_once(' ') else { continue };
                let (Some(tpl), Some(word)) = (tpls.get_mut(id), word.as_str()) else { continue };
                match kind {
                    "ShortName" if !word.is_empty() => tpl.short = word.to_string(),
                    "Name" if !word.is_empty() => tpl.name = word.to_string(),
                    _ => {}
                }
            }
        }
        let globals: Value = read(&db.join("globals.json")).unwrap_or(Value::Null);
        let exp = globals
            .pointer("/config/exp/level/exp_table")
            .and_then(Value::as_array)
            .map(|l| l.iter().map(|x| int(x.get("exp"))).collect())
            .unwrap_or_default();
        let achievements =
            read::<Value>(&db.join("templates/achievements.json")).and_then(|v| v.as_array().map(Vec::len)).unwrap_or(0);
        Self { tpls, exp, achievements, priced }
    }

    fn price(&self, tpl: &str) -> f64 {
        self.tpls.get(tpl).map_or(0.0, |t| t.price)
    }

    fn stacks(&self, tpl: &str) -> bool {
        self.tpls.get(tpl).is_some_and(|t| t.props.stack > 1.0)
    }

    /// 剩余比例，算法和 SPT 的 `ItemHelper.GetItemQualityModifier` 一致
    fn quality(&self, tpl: &str, upd: Option<&Value>) -> f64 {
        let Some(upd) = upd else { return 1.0 };
        let none = Props::default();
        let p = self.tpls.get(tpl).map_or(&none, |t| &t.props);
        let at = |path: &str| upd.pointer(path).and_then(Value::as_f64);
        let part = |left: Option<f64>, max: f64| if max > 0.0 { left.unwrap_or(0.0) / max } else { 1.0 };
        let q = if upd.get("MedKit").is_some_and(Value::is_object) {
            part(at("/MedKit/HpResource"), p.med)
        } else if upd.get("Repairable").is_some_and(Value::is_object) {
            let now = at("/Repairable/Durability").unwrap_or(0.0);
            let max = if p.durability > 0.0 { p.durability } else { at("/Repairable/MaxDurability").unwrap_or(0.0) };
            if now <= 0.0 { 1.0 } else { part(Some(now), max).sqrt() }
        } else if upd.get("FoodDrink").is_some_and(Value::is_object) {
            part(at("/FoodDrink/HpPercent"), p.resource)
        } else if at("/Key/NumberOfUsages").is_some_and(|n| n > 0.0) && p.usages > 0.0 {
            (p.usages - at("/Key/NumberOfUsages").unwrap_or(0.0)) / p.usages
        } else if at("/Resource/UnitsConsumed").is_some_and(|n| n > 0.0) {
            part(at("/Resource/Value"), p.resource)
        } else if upd.get("RepairKit").is_some_and(Value::is_object) {
            part(at("/RepairKit/Resource"), p.repair)
        } else {
            1.0
        };
        q.clamp(0.01, 1.0)
    }

    fn short(&self, tpl: &str) -> String {
        self.tpls.get(tpl).map(|t| if t.short.is_empty() { t.name.clone() } else { t.short.clone() }).unwrap_or_default()
    }

    fn name(&self, tpl: &str) -> String {
        match self.tpls.get(tpl) {
            Some(t) if !t.name.is_empty() => t.name.clone(),
            Some(t) if !t.short.is_empty() => t.short.clone(),
            _ => "未知物品".to_string(),
        }
    }
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    parse(&std::fs::read(path).ok()?)
}

/// 去掉可能有的 BOM 再解析
fn parse<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).ok()
}

fn int(v: Option<&Value>) -> i64 {
    v.and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))).unwrap_or(0)
}

fn text(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).unwrap_or("").to_string()
}

// ---------------- 存档快照 ----------------

/// 身上的一件物品
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Held {
    #[serde(rename = "i")]
    id: String,
    #[serde(rename = "t")]
    tpl: String,
    #[serde(rename = "n")]
    count: f64,
    /// 剩余比例
    #[serde(rename = "q")]
    quality: f64,
    /// 放在背包、口袋、胸挂或安全箱里；否则是穿戴着的装备（含装在上面的配件）
    #[serde(rename = "b", default)]
    bag: bool,
    /// 在战局里找到的
    #[serde(rename = "f", default)]
    fir: bool,
}

/// PMC 或 Scav 在某一时刻的样子
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Body {
    /// 最近一局的开始时间（秒），也用来认是哪一局；没打过是 0
    start: i64,
    sessions: i64,
    /// 累计局内秒数
    life: i64,
    exits: HashMap<String, i64>,
    held: Vec<Held>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Snap {
    /// 存档保存的时间（秒）
    at: i64,
    pmc: Body,
    scav: Body,
    /// PMC 名下全部物品的编号（含仓库）
    owned: HashSet<String>,
}

/// `[["Kills"], 5]` 这样的计数，键用 `/` 连起来
fn counters(list: Option<&Value>) -> HashMap<String, i64> {
    list.and_then(|v| v.get("Items"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|x| {
            let key: Vec<&str> = x.get("Key")?.as_array()?.iter().filter_map(Value::as_str).collect();
            Some((key.join("/"), int(x.get("Value"))))
        })
        .collect()
}

fn stats(character: &Value) -> Option<&Value> {
    character.pointer("/Stats/Eft").filter(|v| v.is_object())
}

/// `root` 指的物品（装备栏或仓库）以下的全部物品
fn held(character: &Value, root: &str, refs: &Refs) -> Vec<Held> {
    let root = text(character.pointer(root));
    let items = character.pointer("/Inventory/items").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let mut kids: HashMap<&str, Vec<&Value>> = HashMap::new();
    for x in items {
        if let Some(parent) = x.get("parentId").and_then(Value::as_str) {
            kids.entry(parent).or_default().push(x);
        }
    }
    let mut out = Vec::new();
    // take：每个上级只展开一次，存档里出现循环引用也不会卡住
    let mut todo = vec![(root, false)];
    while let Some((parent, bag)) = todo.pop() {
        for x in kids.remove(parent.as_str()).unwrap_or_default() {
            let (id, tpl) = (text(x.get("_id")), text(x.get("_tpl")));
            // 放在格子里的物品有坐标；弹匣里子弹的 location 是数字，配件没有
            let bag = bag || x.get("location").is_some_and(Value::is_object);
            let upd = x.get("upd");
            out.push(Held {
                count: upd.and_then(|u| u.get("StackObjectsCount")).and_then(Value::as_f64).unwrap_or(1.0),
                quality: refs.quality(&tpl, upd),
                fir: upd.and_then(|u| u.get("SpawnedInSession")).and_then(Value::as_bool).unwrap_or(false),
                bag,
                tpl,
                id: id.clone(),
            });
            todo.push((id, bag));
        }
    }
    out
}

fn body(character: &Value, side: &str, refs: &Refs) -> Body {
    let Some(eft) = stats(character) else { return Body::default() };
    let all = counters(eft.get("OverallCounters"));
    let exits = all
        .iter()
        .filter_map(|(k, v)| {
            let name = k.strip_prefix("ExitStatus/")?.strip_suffix(side)?.strip_suffix('/')?;
            Some((name.to_string(), *v))
        })
        .collect();
    Body {
        start: int(eft.get("LastSessionDate")),
        sessions: all.get(&format!("Sessions/{side}")).copied().unwrap_or(0),
        life: all.get(&format!("LifeTime/{side}")).copied().unwrap_or(0),
        exits,
        held: held(character, "/Inventory/equipment", refs),
    }
}

fn snap(profile: &Value, at: i64, refs: &Refs) -> Snap {
    let null = Value::Null;
    let pmc = profile.pointer("/characters/pmc").unwrap_or(&null);
    let scav = profile.pointer("/characters/scav").unwrap_or(&null);
    let owned = pmc
        .pointer("/Inventory/items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|x| text(x.get("_id")))
        .collect();
    Snap { at, pmc: body(pmc, "Pmc", refs), scav: body(scav, "Savage", refs), owned }
}

// ---------------- 收益 ----------------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Line {
    tpl: String,
    count: f64,
    value: f64,
}

/// 一局的收益，单位卢布。总价值收益 = `gain - lost - wear`
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Money {
    /// 新带出的物品，不算穿戴的装备；不会是负数
    loot: f64,
    /// 开局带入
    pre: f64,
    gain: f64,
    /// 丢失或用掉
    lost: f64,
    /// 耐久、药量等消耗
    wear: f64,
    items: Vec<Line>,
    gone: Vec<Line>,
    /// 没有价格、按 0 算的物品数量（一般是模组新增的）
    unpriced: usize,
    /// 估算值：开局装备取自这个时间（秒）的存档备份
    #[serde(default)]
    est: Option<i64>,
}

fn add(map: &mut HashMap<String, (f64, f64)>, tpl: &str, count: f64, value: f64) {
    let x = map.entry(tpl.to_string()).or_default();
    x.0 += count;
    x.1 += value;
}

fn lines(map: HashMap<String, (f64, f64)>) -> Vec<Line> {
    let mut out: Vec<Line> = map
        .into_iter()
        .filter(|(_, (count, value))| *count >= 0.5 || *value >= 0.5)
        .map(|(tpl, (count, value))| Line { tpl, count: count.round(), value: value.round() })
        .collect();
    out.sort_by(|a, b| b.value.total_cmp(&a.value).then_with(|| a.tpl.cmp(&b.tpl)));
    out
}

/// 比较开局和离局时身上的物品
fn profit(pre: &[Held], post: &[Held], refs: &Refs) -> Money {
    let before: HashMap<&str, &Held> = pre.iter().map(|x| (x.id.as_str(), x)).collect();
    let after: HashSet<&str> = post.iter().map(|x| x.id.as_str()).collect();
    let mut money = Money::default();
    let (mut loot, mut gone) = (HashMap::new(), HashMap::new());
    // 能堆叠的物品（子弹、钱）会拆开、合并，编号跟着变，先按种类记净增减：(袋里新增, 身上新增, 减少)
    let mut piles: HashMap<&str, (f64, f64, f64)> = HashMap::new();
    for x in post {
        let price = refs.price(&x.tpl);
        if !refs.tpls.contains_key(&x.tpl) && !before.contains_key(x.id.as_str()) {
            money.unpriced += 1;
        }
        let old = before.get(x.id.as_str());
        if refs.stacks(&x.tpl) {
            let more = x.count - old.map_or(0.0, |o| o.count);
            let pile = piles.entry(&x.tpl).or_default();
            match (more > 0.0, x.bag) {
                (true, true) => pile.0 += more,
                (true, false) => pile.1 += more,
                (false, _) => pile.2 -= more,
            }
            continue;
        }
        match old {
            None => {
                let value = price * x.count * x.quality;
                money.gain += value;
                if x.bag {
                    money.loot += value;
                    add(&mut loot, &x.tpl, x.count, value);
                }
            }
            Some(old) => {
                let less = price * (old.count * old.quality - x.count * x.quality);
                if less > 0.0 {
                    money.wear += less;
                    add(&mut gone, &x.tpl, 0.0, less);
                } else {
                    // 局内修理或补充过
                    money.gain -= less;
                }
            }
        }
    }
    for x in pre {
        money.pre += refs.price(&x.tpl) * x.count * x.quality;
        if after.contains(x.id.as_str()) {
            continue;
        }
        if refs.stacks(&x.tpl) {
            piles.entry(&x.tpl).or_default().2 += x.count;
            continue;
        }
        let value = refs.price(&x.tpl) * x.count * x.quality;
        money.lost += value;
        add(&mut gone, &x.tpl, x.count, value);
    }
    for (tpl, (bag, worn, less)) in piles {
        let price = refs.price(tpl);
        let net = bag + worn - less;
        if net > 0.0 {
            money.gain += price * net;
            let found = net.min(bag);
            money.loot += price * found;
            add(&mut loot, tpl, found, price * found);
        } else if net < 0.0 {
            money.lost -= price * net;
            add(&mut gone, tpl, -net, -price * net);
        }
    }
    money.items = lines(loot);
    money.gone = lines(gone);
    money
}

/// 用备份估算：备份之后可能从仓库拿过东西、买过东西，先把看得出来的这部分去掉
fn estimate(prev: &Snap, now: &Snap, dead: bool, refs: &Refs) -> Money {
    let had: HashSet<&str> = prev.pmc.held.iter().map(|x| x.id.as_str()).collect();
    let has: HashSet<&str> = now.pmc.held.iter().map(|x| x.id.as_str()).collect();
    // 还在仓库里的，是开局前放回去的，不是丢的
    let mut pre: Vec<Held> =
        prev.pmc.held.iter().filter(|x| has.contains(x.id.as_str()) || !now.owned.contains(&x.id)).cloned().collect();
    // 身上多出来的，仓库里原来就有的是开局前带上的。其余的看战局标记，但钱、子弹和一部分战利品没有这个标记，
    // 所以只有穿戴着的、医疗用品，以及和原来带的是同一种的（补货）才当作开局前买的。阵亡后标记会被清掉，不用它
    let kinds: HashSet<&str> = prev.pmc.held.iter().map(|x| x.tpl.as_str()).collect();
    let bought = |x: &Held| {
        let med = refs.tpls.get(&x.tpl).is_some_and(|t| t.props.med > 0.0);
        !dead && !x.fir && (!x.bag || med || kinds.contains(x.tpl.as_str()))
    };
    for x in now.pmc.held.iter().filter(|x| !had.contains(x.id.as_str())) {
        if prev.owned.contains(&x.id) || bought(x) {
            pre.push(x.clone());
        }
    }
    Money { est: Some(prev.at), ..profit(&pre, &now.pmc.held, refs) }
}

/// Scav 的初始装备不是玩家的：带出来的全算得到，没有损失
fn scav_profit(pre: &[Held], post: &[Held], refs: &Refs) -> Money {
    let had = profit(pre, post, refs);
    let all = profit(&[], post, refs);
    Money { loot: had.loot, items: had.items, unpriced: all.unpriced, gain: all.gain, ..Money::default() }
}

// ---------------- 对局记录 ----------------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Kill {
    name: String,
    /// pmc / scav / snip / boss / grd / raid / cult / man（真人）
    kind: String,
    weapon: String,
    part: String,
    /// 米
    distance: f64,
    level: i64,
    /// 开局后多少秒
    time: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Raid {
    /// `pmc` / `scav`
    side: String,
    start: i64,
    /// 用时（秒），不知道时是 0
    len: i64,
    /// 地图的内部名称；存档只在有击杀时记下地图
    map: String,
    /// ok 生还 / dead 阵亡 / run 匆匆撤离 / mia 失踪 / left 离开 / move 转移
    out: String,
    kills: Vec<Kill>,
    /// 计数里的击杀数，名单不全时以它为准
    count: i64,
    ammo_used: i64,
    ammo_hit: i64,
    head: i64,
    damage: i64,
    bodies: i64,
    exp: i64,
    /// 阵亡时的凶手
    killer: Option<Kill>,
    money: Option<Money>,
    /// 等待 Scav 结算：开局时身上的物品，以及结算时 PMC 名下已有的物品编号
    #[serde(skip_serializing_if = "Option::is_none")]
    wait: Option<Wait>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Wait {
    until: i64,
    pre: Vec<Held>,
    owned: HashSet<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    /// 上一次看到的存档
    last: Option<Snap>,
    /// 旧的在前
    raids: Vec<Raid>,
}

/// `AccountId` 为 0 的是 AI；真人只会出现在联机对局里
fn kind_of(role: &str, side: &str, account: &str) -> &'static str {
    let role = role.to_lowercase();
    let pmc_side = matches!(side.to_lowercase().as_str(), "bear" | "usec");
    if pmc_side && !matches!(account, "" | "0") {
        return "man";
    }
    match role.as_str() {
        "marksman" | "bossboarsniper" => "snip",
        "pmcbear" | "pmcusec" | "bear" | "usec" => "pmc",
        "pmcbot" | "exusec" | "arenafighterevent" | "arenafighter" => "raid",
        "followerbigpipe" | "followerbirdeye" => "boss",
        r if r.starts_with("boss") => "boss",
        r if r.starts_with("follower") || r == "tagillahelperagro" => "grd",
        r if r.starts_with("sectant") => "cult",
        _ if pmc_side => "pmc",
        _ => "scav",
    }
}

fn clock(v: &str) -> i64 {
    v.split('.').next().unwrap_or("").split(':').try_fold(0, |sum, x| Some(sum * 60 + x.parse::<i64>().ok()?)).unwrap_or(0)
}

/// 「编号 ShortName」取出编号
fn weapon_of(v: Option<&Value>) -> String {
    text(v).split(' ').next().unwrap_or("").to_string()
}

fn person(v: &Value) -> Kill {
    let get = |k: &str| text(v.get(k));
    Kill {
        name: get("Name"),
        kind: kind_of(&get("Role"), &get("Side"), &get("AccountId")).to_string(),
        weapon: weapon_of(v.get("Weapon").or_else(|| v.get("WeaponName"))),
        part: get("BodyPart"),
        distance: v.get("Distance").and_then(Value::as_f64).unwrap_or(0.0),
        level: int(v.get("Level")),
        time: clock(&get("Time")),
    }
}

/// 结局：累计计数里哪一项多了一次；认不出时看这一局有没有阵亡、有没有撤离经验
fn outcome(prev: Option<&Body>, now: &Body, session: &HashMap<String, i64>) -> &'static str {
    let mut more = now.exits.iter().filter_map(|(k, v)| {
        let d = v - prev?.exits.get(k).copied().unwrap_or(0);
        (d != 0).then_some((k.as_str(), d))
    });
    if let (Some((name, 1)), None) = (more.next(), more.next()) {
        match name {
            "Survived" => return "ok",
            "Killed" => return "dead",
            "Runner" => return "run",
            "MissingInAction" => return "mia",
            "Left" => return "left",
            "Transit" => return "move",
            _ => {}
        }
    }
    let n = |k: &str| session.get(k).copied().unwrap_or(0);
    if n("Deaths") > 0 {
        "dead"
    } else if n("Exp/ExpExitStatus") > 0 {
        "ok"
    } else {
        "left"
    }
}

/// 存档里最近一局的计数和名单（不含收益）
fn last_raid(character: &Value, side: &str, prev: Option<&Body>, now: &Body, at: i64) -> Raid {
    let null = Value::Null;
    let eft = stats(character).unwrap_or(&null);
    let session = counters(eft.get("SessionCounters"));
    let n = |k: &str| session.get(k).copied().unwrap_or(0);
    let victims = eft.get("Victims").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let out = outcome(prev, now, &session);
    let killer = eft.get("Aggressor").filter(|v| out == "dead" && v.is_object()).map(|v| {
        let part = text(eft.pointer("/DamageHistory/LethalDamagePart"));
        Kill { part: if part == "Common" { String::new() } else { part }, ..person(v) }
    });
    let life = prev.map_or(0, |p| now.life - p.life);
    let one = prev.is_some_and(|p| now.sessions - p.sessions == 1);
    Raid {
        side: side.to_string(),
        start: now.start,
        len: if one && life > 0 { life } else if (1..7200).contains(&(at - now.start)) { at - now.start } else { 0 },
        map: victims.iter().map(|v| text(v.get("Location"))).find(|v| !v.is_empty()).unwrap_or_default(),
        out: out.to_string(),
        count: n("Kills").max(victims.len() as i64),
        kills: victims.iter().map(person).collect(),
        ammo_used: n("AmmoUsed"),
        ammo_hit: n("AmmoReached"),
        head: n("HeadShots"),
        damage: n("CauseBodyDamage") / 100,
        bodies: n("BodiesLooted"),
        exp: n("ExpKill") + n("ExpLooting") + n("Exp/ExpExitStatus") + n("Exp/ExpHeal"),
        killer,
        ..Raid::default()
    }
}

impl Store {
    fn has(&self, side: &str, start: i64) -> bool {
        self.raids.iter().any(|r| r.side == side && r.start == start)
    }

    /// 并进另一端记下的对局。同一局两边都有时，用算过收益的那份
    fn join(&mut self, other: Store) {
        for raid in other.raids {
            match self.raids.iter_mut().find(|r| r.side == raid.side && r.start == raid.start) {
                Some(mine) if mine.money.as_ref().is_none_or(|m| m.est.is_some()) && raid.money.is_some() => *mine = raid,
                Some(_) => {}
                None => self.raids.push(raid),
            }
        }
        self.tidy();
    }

    fn tidy(&mut self) {
        self.raids.sort_by_key(|r| r.start);
        if self.raids.len() > KEEP {
            self.raids.drain(..self.raids.len() - KEEP);
        }
    }

    /// 看到一份新的存档。`live`：上一份就是它的前一次保存，中间没有漏掉。返回新记下的对局数
    fn observe(&mut self, profile: &Value, at: i64, live: bool, refs: &Refs) -> usize {
        let null = Value::Null;
        let now = snap(profile, at, refs);
        let prev = self.last.take();
        let mut added = 0;
        if now.pmc.start > 0 && !self.has("pmc", now.pmc.start) {
            let old = prev.as_ref().filter(|p| p.pmc.start != now.pmc.start);
            let who = profile.pointer("/characters/pmc").unwrap_or(&null);
            let mut raid = last_raid(who, "pmc", old.map(|p| &p.pmc), &now.pmc, at);
            let one = old.is_some_and(|p| now.pmc.sessions - p.pmc.sessions == 1);
            // 保存得太晚，身上的东西可能已经放回仓库了
            let fresh = live || at - now.pmc.start <= raid.len + FRESH;
            if let Some(p) = old.filter(|_| one && fresh && refs.priced) {
                // 对局进行中保存的存档，里面就是开局时的装备
                raid.money = Some(if live || p.at >= now.pmc.start {
                    profit(&p.pmc.held, &now.pmc.held, refs)
                } else {
                    estimate(p, &now, raid.out == "dead", refs)
                });
            }
            self.raids.push(raid);
            added += 1;
        }
        if now.scav.start > 0 && !self.has("scav", now.scav.start) {
            let old = prev.as_ref().filter(|p| p.scav.start != now.scav.start);
            let who = profile.pointer("/characters/scav").unwrap_or(&null);
            let mut raid = last_raid(who, "scav", old.map(|p| &p.scav), &now.scav, at);
            if matches!(raid.out.as_str(), "dead" | "mia" | "left") {
                // 没能撤离，什么也没带出来；初始装备不是玩家的，也不算损失
                raid.money = old.map(|_| Money::default());
            } else if let Some(p) = old.filter(|_| live && refs.priced) {
                raid.wait = Some(Wait { until: at + SCAV_WAIT, pre: p.scav.held.clone(), owned: p.owned.clone() });
            }
            self.raids.push(raid);
            added += 1;
        }
        let pmc = profile.pointer("/characters/pmc").unwrap_or(&null);
        self.settle(&now, pmc, live, refs);
        self.tidy();
        self.last = Some(now);
        added
    }

    /// Scav 局的物品在结算界面才提交：等身上的东西和开局时不同了再算
    fn settle(&mut self, now: &Snap, pmc: &Value, live: bool, refs: &Refs) {
        for raid in &mut self.raids {
            let Some(wait) = &raid.wait else { continue };
            if !live || now.at > wait.until || now.scav.start != raid.start {
                raid.wait = None;
                continue;
            }
            let had: HashSet<&str> = wait.pre.iter().map(|x| x.id.as_str()).collect();
            // 结算时顺手转进仓库的也是带出来的：原来就在 Scav 身上，或者带着战局标记
            let mut out = now.scav.held.clone();
            out.extend(
                held(pmc, "/Inventory/stash", refs)
                    .into_iter()
                    .filter(|x| !wait.owned.contains(&x.id) && (x.fir || had.contains(x.id.as_str()))),
            );
            if out == wait.pre {
                continue;
            }
            // 一件原来的都不剩，是服务端重新生成的 Scav，不是带出来的东西
            if out.iter().any(|x| had.contains(x.id.as_str())) {
                raid.money = Some(scav_profit(&wait.pre, &out, refs));
            }
            raid.wait = None;
        }
    }
}

// ---------------- 同步 ----------------

#[derive(Clone, PartialEq)]
struct Stamp {
    len: u64,
    mtime: i64,
}

struct Seen {
    stamp: Stamp,
    store: Store,
    /// 给界面的概况
    view: Value,
}

#[derive(Default)]
struct Inner {
    /// 存档文件 → 上次看到的样子
    seen: HashMap<PathBuf, Seen>,
    refs: Option<(PathBuf, i64, Arc<Refs>)>,
    /// 最近一次没读成的原因
    error: String,
}

#[derive(Default)]
pub struct Records {
    inner: Mutex<Inner>,
}

/// 有存档的一端
#[derive(Clone)]
struct Side {
    /// main / headless
    end: &'static str,
    base: PathBuf,
}

/// 两端的服务端目录；两端用链接共享同一个存档目录时只算一次（优先当前使用的服务端）
fn sides(config: &Config, detected: &HashMap<String, Detected>, active: &str) -> Vec<Side> {
    let mut ends = [("main", &config.main_path), ("headless", &config.headless_path)];
    if active == "headless" {
        ends.reverse();
    }
    let mut out: Vec<Side> = Vec::new();
    for (end, root) in ends {
        let Some(base) = detected.get(end).filter(|d| d.has_server_exe).and_then(|d| d.server_base.clone()) else {
            continue;
        };
        let base = Path::new(root).join(base);
        let dir = base.join("user").join("profiles");
        if out.iter().any(|s| crate::util::same_location(&s.base.join("user").join("profiles"), &dir)) {
            continue;
        }
        out.push(Side { end, base });
    }
    out
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    Some(Stamp { len: meta.len(), mtime: crate::install_tx::mtime_ms(&meta) })
}

fn profile_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json")) && p.is_file())
        .collect();
    out.sort();
    Ok(out)
}

impl Inner {
    /// 数据库按目录和修改时间缓存：装模组不会改它，升级 SPT 会
    fn refs(&mut self, base: &Path) -> Arc<Refs> {
        let db = [base.join("SPT_Data/database"), base.join("SPT_Data/Server/database")]
            .into_iter()
            .find(|p| p.is_dir())
            .unwrap_or_default();
        let mtime = stamp(&db.join("templates/handbook.json")).map_or(0, |s| s.mtime);
        if let Some((path, at, refs)) = &self.refs {
            if *path == db && *at == mtime {
                return refs.clone();
            }
        }
        let refs = Arc::new(Refs::load(&db));
        self.refs = Some((db, mtime, refs.clone()));
        refs
    }

    /// 读一遍有变化的存档，返回要写进日志的话。读到写了一半的文件就跳过，下一轮再读
    fn sync(&mut self, root: &Path, sides: &[Side]) -> Vec<String> {
        let mut notes = Vec::new();
        let mut alive = HashSet::new();
        self.error.clear();
        for side in sides {
            let dir = side.base.join("user").join("profiles");
            let files = match profile_files(&dir) {
                Ok(files) => files,
                Err(e) => {
                    self.error = format!("读取存档目录失败：{e}");
                    alive.extend(self.seen.keys().filter(|p| p.starts_with(&dir)).cloned());
                    continue;
                }
            };
            for path in files {
                alive.insert(path.clone());
                let Some(now) = stamp(&path) else { continue };
                if self.seen.get(&path).is_some_and(|s| s.stamp == now) {
                    continue;
                }
                let Some(profile) = read::<Value>(&path) else {
                    if !self.seen.contains_key(&path) {
                        self.error = "存档内容读不出来，可能正在写入".to_string();
                    }
                    continue;
                };
                // 读的过程中又被改写了，下一轮再说
                if stamp(&path).as_ref() != Some(&now) {
                    continue;
                }
                let refs = self.refs(&side.base);
                let id = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
                let file = root.join(side.end).join(format!("{id}.json"));
                let at = now.mtime / 1000;
                let (mut store, live) = match self.seen.remove(&path) {
                    Some(old) => (old.store, true),
                    None => (load(&file, &dir, &id, &refs), false),
                };
                if !is_headless(&profile) && stats(profile.pointer("/characters/pmc").unwrap_or(&Value::Null)).is_some() {
                    let added = store.observe(&profile, at, live, &refs);
                    if live && added > 0 {
                        notes.extend(store.raids.iter().rev().take(added).map(note));
                    }
                    if let Err(e) = save(&file, &store) {
                        crate::applog::warn("records", format!("保存对局记录失败 {}: {e}", file.display()));
                    }
                }
                let view = summary(&profile, &id, side.end, &refs);
                self.seen.insert(path, Seen { stamp: now, store, view });
                REVISION.fetch_add(1, Ordering::Relaxed);
            }
        }
        let before = self.seen.len();
        self.seen.retain(|path, _| alive.contains(path));
        if self.seen.len() != before {
            REVISION.fetch_add(1, Ordering::Relaxed);
        }
        notes
    }
}

/// 第一次看到这个存档：读出以前记下的，再用 SPT 自己的备份补上管理器没开时的对局
fn load(file: &Path, dir: &Path, id: &str, refs: &Refs) -> Store {
    let mut store: Store = read(file).unwrap_or_default();
    let mut backups: Vec<(i64, PathBuf)> = std::fs::read_dir(dir.join("backups"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path().join(format!("{id}.json"));
            Some((stamp(&path)?.mtime / 1000, path))
        })
        .collect();
    backups.sort();
    backups.dedup_by_key(|x| x.0);
    let known = store.last.as_ref().map_or(0, |s| s.at);
    for (at, path) in backups.into_iter().filter(|x| x.0 > known) {
        if let Some(profile) = read::<Value>(&path) {
            store.observe(&profile, at, false, refs);
        }
    }
    store
}

fn save(file: &Path, store: &Store) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = file.with_extension("tmp");
    std::fs::write(&temp, serde_json::to_vec(store)?)?;
    std::fs::rename(&temp, file)
}

fn note(raid: &Raid) -> String {
    let out = match raid.out.as_str() {
        "ok" => "生还",
        "dead" => "阵亡",
        "run" => "匆匆撤离",
        "mia" => "失踪",
        "move" => "转移到下一张地图",
        _ => "离开",
    };
    let money = raid.money.as_ref().map_or(String::new(), |m| {
        format!("，带出物品 ₽{:.0}，总价值 {:+.0}", m.loot, m.gain - m.lost - m.wear)
    });
    format!("记下一局对局：{}，{out}，击杀 {}{money}", if raid.side == "scav" { "Scav" } else { "PMC" }, raid.count)
}

// ---------------- 给界面的数据 ----------------

fn summary(profile: &Value, id: &str, end: &str, refs: &Refs) -> Value {
    let null = Value::Null;
    let pmc = profile.pointer("/characters/pmc").unwrap_or(&null);
    let scav = profile.pointer("/characters/scav").unwrap_or(&null);
    let info = pmc.get("Info").filter(|v| v.is_object());
    let mut out = json!({
        "id": id, "end": end, "headless": is_headless(profile), "played": save_owner::played(profile),
        "name": text(profile.pointer("/info/username")),
        "created": info.is_some_and(|i| !text(i.get("Nickname")).is_empty()),
        "version": text(profile.pointer("/spt/version")),
    });
    let Some(info) = info else { return out };
    let Some(eft) = stats(pmc) else {
        out["old"] = json!(true);
        return out;
    };
    let empty = Map::new();
    let sum = |a: &HashMap<String, i64>, b: &HashMap<String, i64>, k: &str| {
        a.get(k).copied().unwrap_or(0) + b.get(k).copied().unwrap_or(0)
    };
    let a = counters(eft.get("OverallCounters"));
    let b = stats(scav).map(|s| counters(s.get("OverallCounters"))).unwrap_or_default();
    let all = |k: &str| sum(&a, &b, k);
    let total = |k: &str| all(&format!("{k}/Pmc")) + all(&format!("{k}/Savage"));
    let top = |k: &str| a.get(k).copied().unwrap_or(0).max(b.get(k).copied().unwrap_or(0));
    let (level, exp) = (int(info.get("Level")).max(1), int(info.get("Experience")));
    let reach = |n: i64| refs.exp.iter().take(n.max(0) as usize).sum::<i64>();
    let max = refs.exp.len() as i64;
    let in_game = int(eft.get("TotalInGameTime")) + stats(scav).map_or(0, |s| int(s.get("TotalInGameTime")));
    let quests = pmc.get("Quests").and_then(Value::as_array).map_or(0, |l| {
        l.iter().filter(|q| q.get("status").is_some_and(|s| s.as_i64() == Some(4) || s.as_str() == Some("Success"))).count()
    });
    let extra = json!({
        "name": text(info.get("Nickname")), "side": text(info.get("Side")), "edition": text(info.get("GameVersion")),
        "level": level, "exp": exp, "levelAt": reach(level),
        "nextAt": if level < max { json!(reach(level + 1)) } else { Value::Null },
        "since": int(info.get("RegistrationDate")),
        // TotalInGameTime 要到下一局才把上一局加进去
        "seconds": in_game.max(total("LifeTime")),
        "sessions": total("Sessions"), "survived": total("ExitStatus/Survived") + total("ExitStatus/Runner") + total("ExitStatus/Transit"), "deaths": all("Deaths"), "kills": all("Kills"), "killsPmc": all("KilledPmc"), "killsScav": all("KilledSavage"),
        "heads": all("HeadShots"), "streak": top("LongestKillStreak"), "far": top("LongestKillShot") as f64 / 100.0,
        "quests": quests, "achievements": pmc.get("Achievements").and_then(Value::as_object).unwrap_or(&empty).len(), "achievementsAll": refs.achievements,
        "lastPlayed": int(eft.get("LastSessionDate")).max(stats(scav).map_or(0, |s| int(s.get("LastSessionDate")))),
    });
    if let (Some(out), Value::Object(extra)) = (out.as_object_mut(), extra) {
        out.extend(extra);
    }
    out
}

fn raid_view(raid: &Raid, refs: &Refs) -> Value {
    let kill = |k: &Kill| {
        json!({ "name": k.name, "kind": k.kind, "weapon": refs.short(&k.weapon), "part": k.part, "distance": k.distance, "level": k.level, "time": k.time })
    };
    let goods = |l: &[Line]| -> Vec<Value> {
        l.iter().map(|x| json!({ "name": refs.name(&x.tpl), "count": x.count, "value": x.value })).collect()
    };
    json!({
        "id": format!("{}-{}", raid.side, raid.start), "side": raid.side, "start": raid.start, "len": raid.len, "map": raid.map, "out": raid.out,
        "kills": raid.kills.iter().map(kill).collect::<Vec<_>>(), "count": raid.count, "ammoUsed": raid.ammo_used, "ammoHit": raid.ammo_hit,
        "heads": raid.head, "damage": raid.damage, "bodies": raid.bodies, "exp": raid.exp, "killer": raid.killer.as_ref().map(kill),
        "waiting": raid.wait.is_some(),
        "money": raid.money.as_ref().map(|m| json!({
            "loot": m.loot.round(), "net": (m.gain - m.lost - m.wear).round(), "pre": m.pre.round(), "gain": m.gain.round(), "lost": m.lost.round(), "wear": m.wear.round(),
            "items": goods(&m.items), "gone": goods(&m.gone), "unpriced": m.unpriced, "est": m.est,
        })),
    })
}

/// 换存档文件期间占住，后台不会读到一半，也不会把换进来的进度当成新打的对局
pub struct Hold<'a>(tokio::sync::MutexGuard<'a, Inner>);

impl Hold<'_> {
    /// 存档换进了 `to` 端的 `file`，它的对局记录 `from` 跟着过去。
    /// `join`：目标端原来的进度是换进来这份的一部分，那边单独记下的对局也留着
    pub fn carry(&mut self, paths: &Paths, id: &str, from: &Path, to: &str, file: &Path, join: bool) -> std::io::Result<()> {
        let mut store: Store = read(from).unwrap_or_default();
        let target = record_file(paths, to, id);
        if join {
            store.join(read(&target).unwrap_or_default());
        }
        // 目标端以前的备份属于被换掉的那份进度，不能再拿来补对局
        store.last.get_or_insert_with(Snap::default).at = chrono::Utc::now().timestamp();
        self.forget(file);
        save(&target, &store)
    }

    /// 这个文件换过了，下次重新读
    pub fn forget(&mut self, file: &Path) {
        self.0.seen.retain(|p, _| p.file_name() != file.file_name() || !crate::util::same_location(p, file));
        REVISION.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn record_file(paths: &Paths, end: &str, id: &str) -> PathBuf {
    paths.data_dir.join("records").join(end).join(format!("{id}.json"))
}

impl Records {
    pub async fn hold(&self) -> Hold<'_> {
        Hold(self.inner.lock().await)
    }

    /// 后台每隔几秒调用一次：存档没变时只看一眼文件时间
    pub async fn sync(self: &Arc<Self>, paths: &Paths, config: &Config, detected: &HashMap<String, Detected>, active: &str) -> AppResult<Vec<String>> {
        let (me, root) = (self.clone(), paths.data_dir.join("records"));
        let list = sides(config, detected, active);
        tokio::task::spawn_blocking(move || me.inner.blocking_lock().sync(&root, &list))
            .await
            .map_err(|e| AppError::new(e.to_string()))
    }

    /// 界面用的全部战绩。`state`：ok / none 没有存档 / old 存档格式太旧 / err 没读到
    pub async fn view(self: &Arc<Self>, paths: &Paths, config: &Config, detected: &HashMap<String, Detected>, active: &str) -> AppResult<Value> {
        let notes = self.sync(paths, config, detected, active).await?;
        for note in notes {
            crate::applog::info("records", note);
        }
        let list = sides(config, detected, active);
        let game = PathBuf::from(&config.main_path);
        let session = tokio::task::spawn_blocking(move || save_owner::last_session(&game)).await.unwrap_or_default();
        let legacy = detected.values().any(|d| d.legacy_spt) && list.is_empty();
        let mut inner = self.inner.lock().await;
        let mut profiles = Vec::new();
        for side in &list {
            let dir = side.base.join("user").join("profiles");
            let refs = if inner.seen.keys().any(|p| p.starts_with(&dir)) { inner.refs(&side.base) } else { Arc::default() };
            for (path, seen) in inner.seen.iter().filter(|(p, _)| p.starts_with(&dir)) {
                if seen.view["headless"] == json!(true) {
                    continue;
                }
                let mut view = seen.view.clone();
                view["key"] = json!(format!("{}/{}", side.end, path.file_stem().unwrap_or_default().to_string_lossy()));
                // 和「存档」页同一套规则
                let used = side.end == active && (session.remote.is_empty() || view["played"] == json!(true));
                view["role"] = json!(if used { save_owner::USER } else { save_owner::IDLE });
                view["last"] = json!(view["id"].as_str().is_some_and(|id| id.eq_ignore_ascii_case(&session.profile)));
                view["raids"] = seen.store.raids.iter().rev().take(SHOW).map(|r| raid_view(r, &refs)).collect();
                profiles.push(view);
            }
        }
        // 正在用的在前，本机上次登录的在前，再按最近玩过的排
        profiles.sort_by_key(|p| (p["role"] != json!(save_owner::USER), p["last"] != json!(true), -int(p.get("lastPlayed")), text(p.get("key"))));
        let old = legacy || (!profiles.is_empty() && profiles.iter().all(|p| p["old"] == json!(true)));
        profiles.retain(|p| p["old"] != json!(true));
        let state = if old {
            "old"
        } else if !profiles.is_empty() {
            "ok"
        } else if !inner.error.is_empty() {
            "err"
        } else {
            "none"
        };
        Ok(json!({ "state": state, "error": inner.error, "profiles": profiles, "remote": session.remote, "rev": revision() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tpl(price: f64, props: Props) -> Tpl {
        Tpl { props, price, ..Tpl::default() }
    }

    fn refs() -> Refs {
        let one = Props { stack: 1.0, ..Props::default() };
        Refs {
            tpls: HashMap::from([
                ("gun".into(), tpl(50_000.0, Props { durability: 100.0, ..one.clone() })),
                ("rig".into(), tpl(20_000.0, one.clone())),
                ("bag".into(), tpl(10_000.0, one.clone())),
                ("med".into(), tpl(8_000.0, Props { med: 400.0, ..one.clone() })),
                ("gpu".into(), tpl(200_000.0, one.clone())),
                ("ammo".into(), tpl(100.0, Props { stack: 60.0, ..Props::default() })),
                ("rub".into(), tpl(1.0, Props { stack: 500_000.0, ..Props::default() })),
            ]),
            exp: vec![0, 1000, 3000],
            achievements: 53,
            priced: true,
        }
    }

    fn item(id: &str, tpl: &str, parent: &str, slot: &str, upd: Value) -> Value {
        let mut v = json!({ "_id": id, "_tpl": tpl, "parentId": parent, "slotId": slot, "upd": upd });
        if !matches!(slot, "FirstPrimaryWeapon" | "Backpack" | "TacticalVest" | "cartridges") {
            v["location"] = json!({ "x": 0, "y": 0, "r": 0 });
        }
        v
    }

    /// 一份最小的存档。`raid`：最近一局的开始时间
    fn profile(sessions: i64, raid: i64, killed: i64, items: Vec<Value>) -> Value {
        let mut all = vec![json!({ "_id": "eq", "_tpl": "eq" }), json!({ "_id": "st", "_tpl": "st" })];
        all.extend(items);
        let count = |k: &[&str], v: i64| json!({ "Key": k, "Value": v });
        json!({
            "info": { "username": "kestrel" }, "spt": { "version": "4.1.5" },
            "characters": { "scav": {}, "pmc": {
                "Info": { "Nickname": "Kestrel", "Side": "Usec", "Level": 2, "Experience": 1500, "GameVersion": "standard" },
                "Inventory": { "equipment": "eq", "stash": "st", "items": all },
                "Achievements": { "a": 1 }, "Quests": [{ "status": 4 }, { "status": 2 }],
                "Stats": { "Eft": {
                    "LastSessionDate": raid, "TotalInGameTime": 100,
                    "OverallCounters": { "Items": [
                        count(&["Sessions", "Pmc"], sessions), count(&["LifeTime", "Pmc"], sessions * 1200), count(&["Kills"], 6), count(&["Deaths"], killed), count(&["HeadShots"], 3),
                        count(&["ExitStatus", "Survived", "Pmc"], sessions - killed), count(&["ExitStatus", "Killed", "Pmc"], killed),
                    ] },
                    "SessionCounters": { "Items": [count(&["Kills"], 2), count(&["AmmoUsed"], 40), count(&["AmmoReached"], 10)] },
                    "Victims": [
                        { "Name": "A", "Side": "Savage", "Role": "assault", "AccountId": "0", "Weapon": "gun ShortName", "BodyPart": "Head", "Distance": 6.5, "Time": "00:05:19.8250000", "Location": "bigmap", "Level": 1 },
                        { "Name": "B", "Side": "Bear", "Role": "pmcBEAR", "AccountId": "0", "Weapon": "gun ShortName", "BodyPart": "Chest", "Distance": 20.0, "Time": "01:00:02.1", "Location": "bigmap", "Level": 9 },
                    ],
                } },
            } },
        })
    }

    fn kit() -> Vec<Value> {
        vec![
            item("g1", "gun", "eq", "FirstPrimaryWeapon", json!({ "Repairable": { "Durability": 100, "MaxDurability": 100 } })),
            item("m1", "ammo", "g1", "cartridges", json!({ "StackObjectsCount": 60 })),
            item("b1", "bag", "eq", "Backpack", json!({})),
            item("h1", "med", "b1", "main", json!({ "MedKit": { "HpResource": 400 } })),
            item("a1", "ammo", "b1", "main", json!({ "StackObjectsCount": 60 })),
        ]
    }

    fn net(m: &Money) -> f64 {
        m.gain - m.lost - m.wear
    }

    #[test]
    fn survived_raid_counts_loot_gear_and_wear() {
        let r = refs();
        let mut store = Store::default();
        store.observe(&profile(3, 1_000, 0, kit()), 5_000, false, &r);
        let after = vec![
            item("g1", "gun", "eq", "FirstPrimaryWeapon", json!({ "Repairable": { "Durability": 81, "MaxDurability": 100 } })),
            item("m1", "ammo", "g1", "cartridges", json!({ "StackObjectsCount": 20 })),
            item("v9", "rig", "eq", "TacticalVest", json!({ "SpawnedInSession": true })),
            item("b1", "bag", "eq", "Backpack", json!({})),
            item("h1", "med", "b1", "main", json!({ "MedKit": { "HpResource": 100 } })),
            item("x1", "gpu", "b1", "main", json!({ "SpawnedInSession": true })),
            item("x2", "rub", "b1", "main", json!({ "StackObjectsCount": 5000, "SpawnedInSession": true })),
            // 原来那叠子弹被拆成两叠，编号变了，但没有多出来
            item("a2", "ammo", "v9", "1", json!({ "StackObjectsCount": 30 })),
            item("a3", "ammo", "b1", "main", json!({ "StackObjectsCount": 30 })),
        ];
        assert_eq!(store.observe(&profile(4, 9_000, 0, after), 10_200, true, &r), 1);
        let raid = store.raids.last().unwrap();
        assert_eq!((raid.out.as_str(), raid.len, raid.map.as_str(), raid.count), ("ok", 1200, "bigmap", 2));
        assert_eq!((raid.kills[0].kind.as_str(), raid.kills[1].kind.as_str()), ("scav", "pmc"));
        assert_eq!((raid.kills[0].time, raid.kills[1].time), (319, 3602));
        let m = raid.money.as_ref().unwrap();
        assert_eq!(m.est, None);
        // 显卡和卢布；穿在身上的胸挂只算进总价值
        assert_eq!(m.loot, 205_000.0);
        assert_eq!(m.gain, 225_000.0);
        // 用掉 40 发子弹
        assert_eq!(m.lost, 4_000.0);
        // 枪的耐久按平方根折算，药剩四分之一
        assert_eq!(m.wear.round(), (5_000.0_f64 + 6_000.0).round());
        let worth = |l: &[Held]| l.iter().map(|x| r.price(&x.tpl) * x.count * x.quality).sum::<f64>();
        let now = store.last.as_ref().unwrap();
        assert!((m.pre + net(m) - worth(&now.pmc.held)).abs() < 0.01, "带入加收益要等于带出");
        assert_eq!(m.items[0], Line { tpl: "gpu".into(), count: 1.0, value: 200_000.0 });
    }

    #[test]
    fn dead_raid_is_negative_but_loot_is_not() {
        let r = refs();
        let mut store = Store::default();
        store.observe(&profile(3, 1_000, 0, kit()), 5_000, false, &r);
        store.observe(&profile(4, 9_000, 1, vec![]), 10_200, true, &r);
        let raid = store.raids.last().unwrap();
        let m = raid.money.as_ref().unwrap();
        assert_eq!(raid.out, "dead");
        assert_eq!(m.loot, 0.0);
        assert_eq!(net(m), -(50_000.0 + 10_000.0 + 8_000.0 + 12_000.0));
    }

    #[test]
    fn same_raid_is_recorded_once_and_later_saves_do_not_change_it() {
        let r = refs();
        let mut store = Store::default();
        store.observe(&profile(3, 1_000, 0, kit()), 5_000, false, &r);
        store.observe(&profile(4, 9_000, 0, kit()), 10_200, true, &r);
        let first = store.raids.last().unwrap().money.clone();
        // 回到仓库卸下装备
        assert_eq!(store.observe(&profile(4, 9_000, 0, vec![]), 10_300, true, &r), 0);
        assert_eq!(store.raids.last().unwrap().money, first);
        assert_eq!(store.raids.len(), 2);
    }

    #[test]
    fn missed_raids_are_estimated_from_backups_or_left_blank() {
        let r = refs();
        let mut store = Store::default();
        store.observe(&profile(3, 1_000, 0, kit()), 5_000, false, &r);
        // 备份之后买了一个胸挂（没有战局标记），局内找到显卡，药放回了仓库
        let mut after = kit();
        after[3] = item("h1", "med", "st", "hideout", json!({ "MedKit": { "HpResource": 400 } }));
        after.push(item("v2", "rig", "eq", "TacticalVest", json!({})));
        after.push(item("x1", "gpu", "b1", "main", json!({ "SpawnedInSession": true })));
        // 捡到的钱没有战局标记
        after.push(item("x2", "rub", "b1", "main", json!({ "StackObjectsCount": 500 })));
        store.observe(&profile(4, 9_000, 0, after.clone()), 10_200, false, &r);
        let m = store.raids.last().unwrap().money.clone().unwrap();
        assert_eq!((m.est, m.loot, net(&m)), (Some(5_000), 200_500.0, 200_500.0));
        // 中间漏了一局：不知道开局带了什么
        store.observe(&profile(6, 30_000, 0, after.clone()), 31_200, false, &r);
        assert!(store.raids.last().unwrap().money.is_none());
        // 隔了很久才保存：身上的东西可能整理过
        store.observe(&profile(7, 50_000, 0, after), 60_000, false, &r);
        assert!(store.raids.last().unwrap().money.is_none());
    }

    #[test]
    fn save_made_during_the_raid_counts_as_exact() {
        let r = refs();
        let mut store = Store::default();
        // 对局 9000 秒开始，9100 秒时存档还是上一局的计数；之后管理器重启过
        store.observe(&profile(3, 1_000, 0, kit()), 9_100, false, &r);
        store.observe(&profile(4, 9_000, 0, kit()), 10_200, false, &r);
        let m = store.raids.last().unwrap().money.clone().unwrap();
        assert_eq!((m.est, net(&m)), (None, 0.0));
    }

    #[test]
    fn scav_loot_waits_for_the_transfer_screen() {
        let r = refs();
        let with = |start: i64, items: Vec<Value>, dead: i64| {
            let mut p = profile(3, 1_000, 0, kit());
            let mut scav = profile(i64::from(start > 0), start, dead, items)["characters"]["pmc"].clone();
            for x in scav.pointer_mut("/Stats/Eft/OverallCounters/Items").unwrap().as_array_mut().unwrap() {
                for k in x["Key"].as_array_mut().unwrap() {
                    if k == "Pmc" {
                        *k = json!("Savage");
                    }
                }
            }
            p["characters"]["scav"] = scav;
            p
        };
        let base = || vec![item("s1", "rig", "eq", "TacticalVest", json!({}))];
        let mut store = Store::default();
        store.observe(&with(0, base(), 0), 5_000, false, &r);
        store.observe(&with(9_000, base(), 0), 10_200, true, &r);
        assert!(store.raids.last().unwrap().money.is_none() && store.raids.last().unwrap().wait.is_some());
        let mut out = base();
        out.push(item("x1", "gpu", "s1", "1", json!({ "SpawnedInSession": true })));
        store.observe(&with(9_000, out, 0), 10_260, true, &r);
        let raid = store.raids.last().unwrap();
        let m = raid.money.as_ref().unwrap();
        assert_eq!((raid.side.as_str(), raid.wait.is_none(), m.loot, net(m)), ("scav", true, 200_000.0, 220_000.0));
        // 保存前已经把显卡转进仓库
        let mut store = Store::default();
        store.observe(&with(0, base(), 0), 5_000, false, &r);
        store.observe(&with(9_000, base(), 0), 10_200, true, &r);
        let mut moved = with(9_000, base(), 0);
        let stash = moved.pointer_mut("/characters/pmc/Inventory/items").unwrap().as_array_mut().unwrap();
        stash.push(item("x1", "gpu", "st", "hideout", json!({ "SpawnedInSession": true })));
        stash.push(item("n1", "gpu", "st", "hideout", json!({})));
        store.observe(&moved, 10_260, true, &r);
        assert_eq!(store.raids.last().unwrap().money.as_ref().unwrap().loot, 200_000.0);
        // 阵亡：什么也没带出来，也没有损失
        let mut store = Store::default();
        store.observe(&with(0, base(), 0), 5_000, false, &r);
        store.observe(&with(9_000, vec![], 1), 10_200, true, &r);
        assert_eq!(store.raids.last().unwrap().money, Some(Money::default()));
    }

    #[test]
    fn roles_are_grouped() {
        for (role, side, account, want) in [
            ("assault", "Savage", "0", "scav"), ("cursedAssault", "Savage", "0", "scav"), ("marksman", "Savage", "0", "snip"), ("pmcBot", "Savage", "0", "raid"),
            ("pmcUSEC", "Savage", "0", "pmc"), ("pmcBEAR", "Bear", "0", "pmc"), ("bossKilla", "Savage", "0", "boss"), ("followerBully", "Savage", "0", "grd"),
            ("sectantPriest", "Savage", "0", "cult"), ("assault", "Usec", "1789552", "man"),
        ] {
            assert_eq!(kind_of(role, side, account), want, "{role}");
        }
    }

    #[test]
    fn summary_reads_progress_and_flags_old_profiles() {
        let v = summary(&profile(5, 1_000, 1, vec![]), "id", "main", &refs());
        assert_eq!((v["level"].as_i64(), v["levelAt"].as_i64(), v["nextAt"].as_i64()), (Some(2), Some(1000), Some(4000)));
        assert_eq!((v["sessions"].as_i64(), v["survived"].as_i64(), v["seconds"].as_i64(), v["quests"].as_i64()), (Some(5), Some(4), Some(6000), Some(1)));
        // 建好存档还没建角色
        let fresh = summary(&json!({ "info": { "username": "new" }, "characters": { "pmc": {}, "scav": {} } }), "id", "main", &refs());
        assert_eq!((fresh["created"].as_bool(), fresh.get("old")), (Some(false), None));
        // 很早的版本没有 Stats.Eft
        let mut old = profile(5, 1_000, 1, vec![]);
        old["characters"]["pmc"]["Stats"] = json!({ "OverallCounters": { "Items": [] } });
        assert_eq!(summary(&old, "id", "main", &refs())["old"], json!(true));
    }

    #[test]
    fn sync_imports_backups_then_follows_saves() {
        let dir = std::env::temp_dir().join(format!("spt-records-{}", crate::util::uid()));
        let base = dir.join("game").join("SPT_Runtime");
        let profiles = base.join("user").join("profiles");
        let put = |path: PathBuf, v: &Value, at: u64| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, serde_json::to_vec(v).unwrap()).unwrap();
            let f = std::fs::File::options().write(true).open(&path).unwrap();
            f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(at)).unwrap();
        };
        let db = base.join("SPT_Data").join("database");
        put(db.join("templates/items.json"), &json!({ "gun": { "_props": { "MaxDurability": 100, "StackMaxSize": 1 } }, "bad": { "_props": { "MaxResource": "x" } } }), 1);
        put(db.join("templates/handbook.json"), &json!({ "Items": [{ "Id": "gun", "Price": 50000 }] }), 1);
        put(db.join("locales/global/ch.json"), &json!({ "gun Name": "步枪", "gun ShortName": "枪" }), 1);
        put(profiles.join("backups/2026-01-01_00-00-00/p1.json"), &profile(2, 1_000, 0, kit()), 5_000);
        put(profiles.join("backups/2026-01-01_01-00-00/p1.json"), &profile(3, 9_000, 0, kit()), 10_200);
        put(profiles.join("p1.json"), &profile(3, 9_000, 0, kit()), 10_300);
        let mut headless = profile(0, 0, 0, vec![]);
        headless["info"]["username"] = json!("headless_6a0000000000000000000b02");
        put(profiles.join("h1.json"), &headless, 10_300);

        let root = dir.join("records");
        let list = [Side { end: "main", base: base.clone() }];
        let mut inner = Inner::default();
        assert!(inner.sync(&root, &list).is_empty(), "补录的旧对局不写日志");
        assert_eq!(inner.error, "");
        let key = profiles.join("p1.json");
        assert_eq!(inner.seen[&key].store.raids.len(), 2);
        let refs = inner.refs(&base);
        assert_eq!(raid_view(&inner.seen[&key].store.raids[1], &refs)["kills"][0]["weapon"], json!("枪"));
        assert_eq!(inner.seen[&profiles.join("h1.json")].view["headless"], json!(true));

        // 写了一半的文件：保留上次的结果，写完再读
        std::fs::write(&key, b"{\"info\":").unwrap();
        inner.sync(&root, &list);
        assert_eq!(inner.seen[&key].store.raids.len(), 2);
        put(key.clone(), &profile(4, 20_000, 1, vec![]), 21_200);
        assert_eq!(inner.sync(&root, &list).len(), 1);
        assert_eq!(inner.seen[&key].store.raids[2].money.as_ref().unwrap().est, None);

        // 重启后从磁盘接上，不重复
        let mut again = Inner::default();
        again.sync(&root, &list);
        assert_eq!(again.seen[&key].store.raids.len(), 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
