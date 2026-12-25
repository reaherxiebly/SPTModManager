//! SPT 存档内容的读取与修改：只处理内存里的 JSON，不碰磁盘（读写见 `saves.rs`）。
//!
//! 字段含义和各版本差别写在 `docs/SAVE-FORMAT.md`。版本之间的格式换算由新版服务端自己做，
//! 这里只处理服务端不管、或会让它拒绝读取整个存档的问题：模组留下的内容、物品结构损坏。

use crate::error::{AppError, AppResult};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

/// 系统邮件的发件人，SPT 固定用这个编号
pub const SYSTEM_SENDER: &str = "59e7125688a45068a6249071";
const RUB: &str = "5449016a4bdc2d6f028b456f";
const USD: &str = "5696686a4bdc2da3298b456a";
const EUR: &str = "569668774bdc2da2298b4568";
/// 一封邮件最多放这么多件（不算配件）
const MAIL_ROOTS: usize = 30;
/// 寄回的物品保留一年，过期的附件会被服务端删掉
const MAIL_KEEP_SECS: i64 = 365 * 86_400;
/// 技能满级时的进度
const SKILL_MAX: f64 = 5100.0;

/// 一份 SPT 自带的内容编号。不在里面的就是模组加的。
#[derive(Default)]
pub struct Catalog {
    pub items: HashSet<String>,
    pub traders: HashSet<String>,
    pub quests: HashSet<String>,
    pub customization: HashSet<String>,
}

pub fn is_id(value: &str) -> bool {
    value.len() == 24 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn num(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn list<'a>(value: &'a Value, pointer: &str) -> &'a [Value] {
    value.pointer(pointer).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn map<'a>(value: &'a Value, pointer: &str) -> Option<&'a Map<String, Value>> {
    value.pointer(pointer).and_then(Value::as_object)
}

pub fn spt_version(profile: &Value) -> &str {
    profile.pointer("/spt/version").and_then(Value::as_str).unwrap_or("")
}

/// 已经建好角色，不是刚注册或等待重置的空档
pub fn has_character(profile: &Value) -> bool {
    profile.pointer("/info/wipe").and_then(Value::as_bool) != Some(true)
        && profile.pointer("/characters/pmc/Info").is_some_and(|v| v.is_object())
        && profile.pointer("/characters/pmc/Inventory/items").is_some_and(|v| v.is_array())
}

// ---------------------------------------------------------------- 概况

/// 存档里有什么。修改前后各算一次，用来核对进度有没有少。
#[derive(Debug, Clone, Default, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Summary {
    pub nickname: String,
    pub side: String,
    pub edition: String,
    pub level: i64,
    pub experience: i64,
    /// 件数，配件和弹匣里的子弹也算
    pub items: usize,
    pub rub: i64,
    pub usd: i64,
    pub eur: i64,
    pub quests_done: usize,
    pub quests_active: usize,
    /// 各商人等级之和
    pub trader_levels: i64,
    pub traders: BTreeMap<String, i64>,
    /// 建好的藏身处设施数、等级之和
    pub hideout_built: usize,
    pub hideout_levels: i64,
    pub skills_max: usize,
    pub achievements: usize,
    pub migrations: usize,
}

pub fn quest_status(quest: &Value) -> i64 {
    match quest.get("status") {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        // 有的版本写成名称
        Some(Value::String(s)) => match s.as_str() {
            "Started" => 2,
            "AvailableForFinish" => 3,
            "Success" => 4,
            other => other.parse().unwrap_or(0),
        },
        _ => 0,
    }
}

/// 仓库、装备这些最外层容器不算物品
fn is_container(item: &Value) -> bool {
    text(item, "parentId").is_empty()
}

pub fn summarize(profile: &Value) -> Summary {
    let empty = Value::Null;
    let pmc = profile.pointer("/characters/pmc").unwrap_or(&empty);
    let items = list(pmc, "/Inventory/items");
    let money = |tpl: &str| {
        items
            .iter()
            .filter(|i| text(i, "_tpl") == tpl)
            .map(|i| i.pointer("/upd/StackObjectsCount").map_or(1.0, |v| num(Some(v))) as i64)
            .sum()
    };
    let traders: BTreeMap<String, i64> = map(pmc, "/TradersInfo")
        .into_iter()
        .flatten()
        .map(|(id, info)| (id.clone(), num(info.get("loyaltyLevel")) as i64))
        .collect();
    let areas = list(pmc, "/Hideout/Areas");
    let quests = list(pmc, "/Quests");
    Summary {
        nickname: pmc.pointer("/Info/Nickname").and_then(Value::as_str).unwrap_or("").to_string(),
        side: pmc.pointer("/Info/Side").and_then(Value::as_str).unwrap_or("").to_string(),
        edition: profile.pointer("/info/edition").and_then(Value::as_str).unwrap_or("").to_string(),
        level: num(pmc.pointer("/Info/Level")) as i64,
        experience: num(pmc.pointer("/Info/Experience")) as i64,
        items: items.iter().filter(|i| !is_container(i)).count(),
        rub: money(RUB),
        usd: money(USD),
        eur: money(EUR),
        quests_done: quests.iter().filter(|q| quest_status(q) == 4).count(),
        quests_active: quests.iter().filter(|q| matches!(quest_status(q), 2 | 3)).count(),
        trader_levels: traders.values().sum(),
        traders,
        hideout_built: areas.iter().filter(|a| num(a.get("level")) > 0.0).count(),
        hideout_levels: areas.iter().map(|a| num(a.get("level")) as i64).sum(),
        skills_max: list(pmc, "/Skills/Common").iter().filter(|s| num(s.get("Progress")) >= SKILL_MAX).count(),
        achievements: map(pmc, "/Achievements").map_or(0, Map::len),
        migrations: map(profile, "/spt/migrations").map_or(0, Map::len),
    }
}

// ---------------------------------------------------------------- 模组留下的内容

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Item,
    Suite,
    Worn,
    Trader,
    Quest,
}

/// 存档里出现、但 SPT 自带数据里没有的一个编号。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Foreign {
    pub id: String,
    pub kind: Kind,
    /// 出现几次（物品按件算）
    pub count: usize,
    /// 4.1.6 及更早的服务端见到它就拒绝读取整个存档
    pub blocking: bool,
}

/// 各处的物品列表：(位置, 旧服务端会不会因此拒绝读取)
fn item_lists(profile: &Value) -> Vec<(&[Value], bool)> {
    let mut out = vec![(list(profile, "/characters/pmc/Inventory/items"), true)];
    for dialog in map(profile, "/dialogues").into_iter().flat_map(|m| m.values()) {
        for message in list(dialog, "/messages") {
            out.push((list(message, "/items/data"), true));
        }
    }
    out.push((list(profile, "/characters/scav/Inventory/items"), false));
    for (group, inner) in [("/insurance", "/items"), ("/btrDelivery", "/items"), ("/characters/pmc/RagfairInfo/offers", "/items")] {
        out.extend(list(profile, group).iter().map(|entry| (list(entry, inner), false)));
    }
    for area in list(profile, "/characters/pmc/Hideout/Areas") {
        out.extend(list(area, "/slots").iter().map(|slot| (list(slot, "/item"), false)));
    }
    out
}

pub fn repeatable_ids(profile: &Value) -> HashSet<&str> {
    list(profile, "/characters/pmc/RepeatableQuests")
        .iter()
        .flat_map(|r| list(r, "/activeQuests").iter().chain(list(r, "/inactiveQuests")))
        .map(|q| text(q, "_id"))
        .collect()
}

/// 每个任务的编号和状态
pub fn quest_states(profile: &Value) -> impl Iterator<Item = (&str, i64)> {
    list(profile, "/characters/pmc/Quests").iter().map(|q| (text(q, "qid"), quest_status(q)))
}

/// 和这个商人做过买卖、涨过好感
pub fn dealt_with(profile: &Value, trader: &str) -> bool {
    let info = map(profile, "/characters/pmc/TradersInfo").and_then(|t| t.iter().find(|(id, _)| id.eq_ignore_ascii_case(trader))).map(|(_, v)| v);
    info.is_some_and(|t| num(t.get("salesSum")) > 0.0 || num(t.get("loyaltyLevel")) > 1.0)
}

/// 还没领、也没过期的邮件附件，每封一个记号。两端的服务端会各发一封一样的（保险寄回、跳蚤市场卖出），编号不同，
/// 所以按寄件人、种类、说的是哪件事来认；保险寄回哪几件是随机的，不看物品
pub fn unclaimed_mail(profile: &Value, now: i64) -> std::collections::BTreeSet<String> {
    const INSURANCE: i64 = 8;
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mails = map(profile, "/dialogues").into_iter().flat_map(|m| m.values()).flat_map(|d| list(d, "/messages"));
    for mail in mails {
        let (items, keep) = (list(mail, "/items/data"), num(mail.get("maxStorageTime")) as i64);
        let expired = keep > 0 && num(mail.get("dt")) as i64 + keep < now;
        if items.is_empty() || expired || mail.get("rewardCollected").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let kind = num(mail.get("type")) as i64;
        let mut about = mail.get("systemData").cloned().unwrap_or_default();
        if let Some(about) = about.as_object_mut() {
            about.remove("buyerNickname");
        }
        let mut what: Vec<_> = items.iter().map(|i| format!("{}×{}", text(i, "_tpl"), num(i.pointer("/upd/StackObjectsCount")).max(1.0))).collect();
        what.sort_unstable();
        if kind == INSURANCE && !about.is_null() {
            what.clear();
        }
        *seen.entry(crate::util::sha256_hex(json!([text(mail, "uid"), kind, about, what]).to_string().as_bytes())[..12].to_string()).or_default() += 1;
    }
    seen.into_iter().flat_map(|(key, n)| (0..n).map(move |i| format!("{key}{i}"))).collect()
}

/// 找出模组加进存档的内容。
pub fn foreign(profile: &Value, catalog: &Catalog) -> Vec<Foreign> {
    let mut found: BTreeMap<(Kind, String), (usize, bool)> = BTreeMap::new();
    let mut hit = |kind: Kind, id: &str, blocking: bool| {
        if is_id(id) {
            let entry = found.entry((kind, id.to_lowercase())).or_default();
            entry.0 += 1;
            entry.1 |= blocking;
        }
    };
    for (items, blocking) in item_lists(profile) {
        for item in items {
            let tpl = text(item, "_tpl");
            if !catalog.items.contains(tpl) {
                hit(Kind::Item, tpl, blocking);
            }
        }
    }
    for unlock in list(profile, "/customisationUnlocks") {
        let id = text(unlock, "id");
        if text(unlock, "type").eq_ignore_ascii_case("suite") && !catalog.customization.contains(id) {
            hit(Kind::Suite, id, true);
        }
    }
    for pointer in ["/characters/pmc/Customization", "/characters/pmc/Hideout/Customization"] {
        for id in map(profile, pointer).into_iter().flat_map(|m| m.values()).filter_map(Value::as_str) {
            if !catalog.customization.contains(id) {
                hit(Kind::Worn, id, false);
            }
        }
    }
    for (pointer, blocking) in [("/characters/pmc/TradersInfo", false), ("/traderPurchases", true)] {
        for id in map(profile, pointer).into_iter().flat_map(|m| m.keys()) {
            if !catalog.traders.contains(id) {
                hit(Kind::Trader, id, blocking);
            }
        }
    }
    for group in list(profile, "/characters/pmc/RepeatableQuests") {
        for quest in list(group, "/activeQuests") {
            let id = text(quest, "traderId");
            if !catalog.traders.contains(id) {
                hit(Kind::Trader, id, true);
            }
        }
    }
    let repeatable = repeatable_ids(profile);
    for quest in list(profile, "/characters/pmc/Quests") {
        let id = text(quest, "qid");
        if !catalog.quests.contains(id) && !repeatable.contains(id) {
            hit(Kind::Quest, id, false);
        }
    }
    found.into_iter().map(|((kind, id), (count, blocking))| Foreign { id, kind, count, blocking }).collect()
}

// ---------------------------------------------------------------- 结构问题

/// 存档本身坏掉的地方，和模组无关。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Issue {
    pub id: &'static str,
    pub count: usize,
}

/// 从最外层容器走不到的物品：箱子不见了，或互相装着
fn unreachable(items: &[Value]) -> HashSet<usize> {
    let mut children: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut queue: Vec<usize> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        match text(item, "parentId") {
            "" => queue.push(i),
            parent => children.entry(parent).or_default().push(i),
        }
    }
    let mut lost: HashSet<usize> = (0..items.len()).collect();
    while let Some(i) = queue.pop() {
        if lost.remove(&i) {
            queue.extend(children.get(text(&items[i], "_id")).into_iter().flatten());
        }
    }
    lost
}

/// 数量写成了负数、文字或空值。没写数量是正常的，服务端按 1 件算
fn bad_count(item: &Value) -> bool {
    item.pointer("/upd/StackObjectsCount").is_some_and(|v| v.as_f64().is_none_or(|n| n < 0.0))
}

pub fn issues(profile: &Value) -> Vec<Issue> {
    let items = list(profile, "/characters/pmc/Inventory/items");
    let mut seen = HashSet::new();
    let counts = [
        ("format", items.iter().filter(|i| !is_id(text(i, "_id"))).count()),
        ("duplicate", items.iter().filter(|i| !seen.insert(text(i, "_id"))).count()),
        ("orphan", unreachable(items).len()),
        ("count", items.iter().filter(|i| bad_count(i)).count()),
    ];
    counts.into_iter().filter(|(_, n)| *n > 0).map(|(id, count)| Issue { id, count }).collect()
}

// ---------------------------------------------------------------- 修复

#[derive(Debug, Default, PartialEq)]
pub struct Repair {
    /// 从角色物品里拿走的件数（移出的、寄走的、重复的），用来精确核对
    pub taken: usize,
    /// 应该寄回的件数，要和真正寄出的一样
    pub mail_due: usize,
    /// 移出的内容：{ kind, data }，写进备份旁边的清单
    pub removed: Vec<Value>,
    /// 移出的模组物品件数
    pub items_out: usize,
    /// 用邮件寄回的普通物品件数（配件也算）
    pub mailed: usize,
    /// 移出的模组任务个数
    pub quests_out: usize,
}

/// 把 `out` 里的编号从一组物品里拿掉。返回（拿掉的，原来装在它们里面、现在没地方放的普通物品）。
/// 普通物品的配件跟着普通物品走；它里面还有要拿掉的，同样拿掉。
fn take_items(items: &mut Vec<Value>, out: &HashSet<String>) -> (Vec<Value>, Vec<Vec<Value>>) {
    let bad = |item: &Value| out.contains(&text(item, "_tpl").to_lowercase());
    if !items.iter().any(bad) {
        return Default::default();
    }
    let index: HashMap<String, usize> =
        items.iter().enumerate().map(|(i, item)| (text(item, "_id").to_string(), i)).collect();
    let parent: Vec<Option<usize>> =
        items.iter().map(|item| index.get(text(item, "parentId")).copied()).collect();
    // 每件普通物品往外找：直接装在被拿掉的东西里的，是一组的开头
    let mut group_of: Vec<Option<usize>> = vec![None; items.len()];
    for (i, item) in items.iter().enumerate() {
        if bad(item) {
            continue;
        }
        let (mut at, mut steps) = (i, 0);
        while let Some(up) = parent[at] {
            if bad(&items[up]) {
                group_of[i] = Some(at);
                break;
            }
            at = up;
            steps += 1;
            if steps > items.len() {
                break; // 互相装着，留给结构检查处理
            }
        }
    }
    let mut removed = Vec::new();
    let mut groups: BTreeMap<usize, Vec<Value>> = BTreeMap::new();
    let mut kept = Vec::with_capacity(items.len());
    for (i, item) in std::mem::take(items).into_iter().enumerate() {
        if bad(&item) {
            removed.push(item);
        } else if let Some(group) = group_of[i] {
            let entry = groups.entry(group).or_default();
            // 开头那件放最前面
            if i == group { entry.insert(0, item) } else { entry.push(item) }
        } else {
            kept.push(item);
        }
    }
    *items = kept;
    (removed, groups.into_values().collect())
}

struct Mail<'a> {
    groups: Vec<Vec<Value>>,
    new_id: &'a mut dyn FnMut() -> String,
    now: i64,
}

impl Mail<'_> {
    fn send(mut self, profile: &mut Value) -> usize {
        let total = self.groups.iter().map(Vec::len).sum();
        if total == 0 {
            return 0;
        }
        let Some(root) = profile.as_object_mut() else { return 0 };
        let dialogs = root.entry("dialogues").or_insert_with(|| json!({}));
        if !dialogs.is_object() {
            *dialogs = json!({});
        }
        let dialog = dialogs
            .as_object_mut()
            .expect("上面刚确认是对象")
            .entry(SYSTEM_SENDER)
            .or_insert_with(|| json!({ "_id": SYSTEM_SENDER, "type": 7, "messages": [], "pinned": false, "new": 0, "attachmentsNew": 0 }));
        for chunk in std::mem::take(&mut self.groups).chunks(MAIL_ROOTS) {
            let stash = (self.new_id)();
            let mut data = Vec::new();
            for group in chunk {
                for (i, item) in group.iter().enumerate() {
                    let mut item = item.clone();
                    if let (0, Some(o)) = (i, item.as_object_mut()) {
                        o.insert("parentId".into(), json!(stash));
                        o.insert("slotId".into(), json!("main"));
                        o.remove("location");
                    }
                    data.push(item);
                }
            }
            let message = json!({
                "_id": (self.new_id)(), "uid": SYSTEM_SENDER, "type": 7, "dt": self.now,
                "text": "SPT 模组管理器：修复存档时，这些物品原来的位置已经不在了，请领回仓库。",
                "hasRewards": true, "rewardCollected": false, "maxStorageTime": MAIL_KEEP_SECS,
                "items": { "stash": stash, "data": data },
            });
            if let Some(o) = dialog.as_object_mut() {
                for key in ["new", "attachmentsNew"] {
                    let n = num(o.get(key)) as i64 + 1;
                    o.insert(key.into(), json!(n));
                }
                let messages = o.entry("messages").or_insert_with(|| json!([]));
                if !messages.is_array() {
                    *messages = json!([]);
                }
                messages.as_array_mut().expect("上面刚确认是数组").push(message);
            }
        }
        total
    }
}

/// 最外层容器用到了模组的模板时换成自带的。返回 (容器编号, 可用的模板)
fn container_defaults(profile: &Value) -> Vec<(String, &'static [&'static str])> {
    let inventory = profile.pointer("/characters/pmc/Inventory");
    [
        ("equipment", &["55d7217a4bdc2d86028b456d"] as &'static [_]),
        // 从大到小，避免放不下
        ("stash", &["6602bcf19cc643f44a04274b", "5811ce772459770e9e5f9532", "566abbc34bdc2d92178b4576"]),
        ("sortingTable", &["602543c13fee350cd564d032"]),
        ("questRaidItems", &["5963866286f7747bf429b572"]),
        ("questStashItems", &["5963866b86f7747bfa1c4462"]),
        ("hideoutCustomizationStashId", &["673c7b00cbf4b984b5099181"]),
    ]
    .into_iter()
    .filter_map(|(key, tpls)| Some((inventory?.get(key)?.as_str()?.to_string(), tpls)))
    .collect()
}

/// 身上的服装、头和语音换回默认
fn default_worn(part: &str, usec: bool) -> Option<&'static str> {
    Some(match (part, usec) {
        ("Head", true) => "5cde96047d6c8b20b577f016",
        ("Head", false) => "5cc084dd14c02e000b0550a3",
        ("Body", true) => "5cde95d97d6c8b647a3769b0",
        ("Body", false) => "5cc0858d14c02e000c6bea66",
        ("Feet", true) => "5cde95ef7d6c8b04713c4f2d",
        ("Feet", false) => "5cc085bb14c02e000e67a5c5",
        ("Hands", true) => "5cde95fa7d6c8b04737c2d13",
        ("Hands", false) => "5cc0876314c02e000c6bea6b",
        ("Voice", true) => "5fc1223595572123ae7384a3",
        ("Voice", false) => "5fc1221a95572123ae7384a2",
        ("DogTag", true) => "674731d1170146228c0d222a",
        ("DogTag", false) => "674731c8bafff850080488bb",
        ("Wall", _) => "675844bdf94a97cbbe096f1a",
        ("Floor", _) => "6758443ff94a97cbbe096f18",
        ("Light", _) => "675fe8abbc3deae49a0b947f",
        ("Ceiling", _) => "673b3f977038192ee006aa09",
        ("ShootingRangeMark", _) => "67585d416c72998cf60ed85a",
        _ => return None,
    })
}

fn array_mut<'a>(value: &'a mut Value, pointer: &str) -> Option<&'a mut Vec<Value>> {
    value.pointer_mut(pointer).and_then(Value::as_array_mut)
}

/// 拿掉数组里符合条件的，拿掉的记到 `removed`
fn drain(target: Option<&mut Vec<Value>>, kind: &str, removed: &mut Vec<Value>, bad: impl Fn(&Value) -> bool) {
    let Some(items) = target else { return };
    for item in std::mem::take(items) {
        if bad(&item) {
            removed.push(json!({ "kind": kind, "data": item }));
        } else {
            items.push(item);
        }
    }
}

fn drain_keys(target: Option<&mut Value>, kind: &str, removed: &mut Vec<Value>, out: &HashSet<String>) {
    let Some(entries) = target.and_then(Value::as_object_mut) else { return };
    let keys: Vec<String> = entries.keys().filter(|k| out.contains(&k.to_lowercase())).cloned().collect();
    for key in keys {
        if let Some(data) = entries.remove(&key) {
            removed.push(json!({ "kind": kind, "id": key, "data": data }));
        }
    }
}

/// 修改存档：`out` 里的编号（模组内容）移出存档；`structure` 为真时修好结构问题。
/// 普通物品一件不少：没地方放的用系统邮件寄回。
pub fn repair(
    profile: &mut Value,
    catalog: &Catalog,
    out: &HashSet<String>,
    structure: bool,
    now: i64,
    new_id: &mut dyn FnMut() -> String,
) -> Repair {
    let mut done = Repair::default();
    let mut mail: Vec<Vec<Value>> = Vec::new();
    let mut gone: HashSet<String> = HashSet::new();

    if structure {
        done.taken += fix_ids(profile, new_id);
        // 先补数量再寄：寄走的也要是对的
        for item in array_mut(profile, "/characters/pmc/Inventory/items").into_iter().flatten() {
            if bad_count(item) {
                if let Some(upd) = item.get_mut("upd").and_then(Value::as_object_mut) {
                    upd.insert("StackObjectsCount".into(), json!(1));
                }
            }
        }
        mail.extend(take_lost(profile));
        done.taken += mail.iter().flatten().filter(|i| !is_container(i)).count();
    }

    if !out.is_empty() {
        let containers = container_defaults(profile);
        let usec = !text(profile.pointer("/characters/pmc/Info").unwrap_or(&Value::Null), "Side").eq_ignore_ascii_case("bear");
        for item in array_mut(profile, "/characters/pmc/Inventory/items").into_iter().flatten() {
            if !out.contains(&text(item, "_tpl").to_lowercase()) {
                continue;
            }
            let id = text(item, "_id").to_string();
            let choices: &[&str] = if text(item, "slotId") == "Pockets" {
                &["627a4e6b255f7527fb05a0f6"]
            } else {
                containers.iter().find(|(c, _)| *c == id).map_or(&[], |(_, t)| t)
            };
            if let Some(tpl) = choices.iter().find(|t| catalog.items.contains(**t)) {
                done.removed.push(json!({ "kind": "container", "id": id, "data": item["_tpl"] }));
                item["_tpl"] = json!(tpl);
            }
        }

        // 自己的物品：没地方放的寄回
        let mut own: Vec<String> = ["/characters/pmc/Inventory/items", "/characters/scav/Inventory/items"].map(String::from).to_vec();
        for (group, inner) in [("/insurance", "items"), ("/btrDelivery", "items")] {
            own.extend((0..list(profile, group).len()).map(|i| format!("{group}/{i}/{inner}")));
        }
        for pointer in own {
            if let Some(items) = array_mut(profile, &pointer) {
                let (removed, freed) = take_items(items, out);
                done.items_out += removed.len();
                if pointer == "/characters/pmc/Inventory/items" {
                    done.taken += removed.iter().chain(freed.iter().flatten()).filter(|i| !is_container(i)).count();
                }
                gone.extend(removed.iter().chain(freed.iter().flatten()).map(|i| text(i, "_id").to_string()));
                done.removed.extend(removed.into_iter().map(|data| json!({ "kind": "item", "data": data })));
                mail.extend(freed);
            }
        }
        // 正在卖的：整单撤下，里面的普通物品寄回
        if let Some(offers) = array_mut(profile, "/characters/pmc/RagfairInfo/offers") {
            offers.retain_mut(|offer| {
                let Some(items) = array_mut(offer, "/items") else { return true };
                let (removed, freed) = take_items(items, out);
                if removed.is_empty() {
                    return true;
                }
                done.items_out += removed.len();
                done.removed.extend(removed.into_iter().map(|data| json!({ "kind": "item", "data": data })));
                mail.extend(freed);
                let rest = std::mem::take(items);
                if !rest.is_empty() {
                    mail.extend(split_groups(rest));
                }
                false
            });
        }
        // 藏身处插槽里的（发电机燃料、滤芯这类）
        for area in array_mut(profile, "/characters/pmc/Hideout/Areas").into_iter().flatten() {
            for slot in array_mut(area, "/slots").into_iter().flatten() {
                let Some(items) = array_mut(slot, "/item") else { continue };
                let before = items.len();
                drain(Some(items), "item", &mut done.removed, |i| out.contains(&text(i, "_tpl").to_lowercase()));
                done.items_out += before - items.len();
                if before > 0 && items.is_empty() {
                    if let Some(o) = slot.as_object_mut() {
                        o.remove("item");
                    }
                }
            }
        }
        // 邮件附件：里面的普通物品留在原来那封邮件里
        for dialog in profile.pointer_mut("/dialogues").and_then(Value::as_object_mut).into_iter().flat_map(|m| m.values_mut()) {
            for message in array_mut(dialog, "/messages").into_iter().flatten() {
                let stash = message.pointer("/items/stash").cloned();
                let Some(items) = array_mut(message, "/items/data") else { continue };
                let (removed, freed) = take_items(items, out);
                if removed.is_empty() {
                    continue;
                }
                done.items_out += removed.len();
                done.removed.extend(removed.into_iter().map(|data| json!({ "kind": "item", "data": data })));
                for mut group in freed {
                    if let (Some(first), Some(stash)) = (group.first_mut().and_then(Value::as_object_mut), &stash) {
                        first.insert("parentId".into(), stash.clone());
                        first.insert("slotId".into(), json!("main"));
                        first.remove("location");
                    }
                    items.extend(group);
                }
                if items.is_empty() {
                    message["hasRewards"] = json!(false);
                    message["rewardCollected"] = json!(true);
                }
            }
        }

        let has = |v: &Value, key: &str| out.contains(&text(v, key).to_lowercase());
        drain(array_mut(profile, "/customisationUnlocks"), "suite", &mut done.removed, |v| has(v, "id"));
        for pointer in ["/characters/pmc/Customization", "/characters/pmc/Hideout/Customization"] {
            if let Some(parts) = profile.pointer_mut(pointer).and_then(Value::as_object_mut) {
                for (part, id) in parts.iter_mut() {
                    if !id.as_str().is_some_and(|v| out.contains(&v.to_lowercase())) {
                        continue;
                    }
                    if let Some(tpl) = default_worn(part, usec) {
                        done.removed.push(json!({ "kind": "worn", "id": part, "data": id }));
                        *id = json!(tpl);
                    }
                }
            }
        }
        // 商人：好感、购买记录、对话、保险、发的每日任务
        for pointer in ["/characters/pmc/TradersInfo", "/characters/scav/TradersInfo", "/traderPurchases"] {
            drain_keys(profile.pointer_mut(pointer), "trader", &mut done.removed, out);
        }
        rescue_dialogs(profile, out, &mut mail, &mut done.removed);
        drain(array_mut(profile, "/characters/pmc/InsuredItems"), "insured", &mut done.removed, |v| {
            has(v, "tid") || gone.contains(text(v, "itemId"))
        });
        for group in array_mut(profile, "/characters/pmc/RepeatableQuests").into_iter().flatten() {
            for key in ["/activeQuests", "/inactiveQuests"] {
                drain(array_mut(group, key), "repeatable", &mut done.removed, |v| has(v, "traderId"));
            }
        }
        // 任务和它的计数
        for who in ["pmc", "scav"] {
            let from = done.removed.len();
            drain(array_mut(profile, &format!("/characters/{who}/Quests")), "quest", &mut done.removed, |v| has(v, "qid"));
            if who == "pmc" {
                done.quests_out = done.removed.len() - from;
            }
            if let Some(counters) =
                profile.pointer_mut(&format!("/characters/{who}/TaskConditionCounters")).and_then(Value::as_object_mut)
            {
                counters.retain(|_, v| !has(v, "sourceId"));
            }
        }
        for key in ["weaponBuilds", "equipmentBuilds", "magazineBuilds"] {
            drain(array_mut(profile, &format!("/userbuilds/{key}")), "build", &mut done.removed, |build| {
                ["/items", "/Items"].iter().flat_map(|p| list(build, p)).any(|i| has(i, "_tpl") || has(i, "TemplateId"))
            });
        }
        for pointer in ["/characters/pmc/Encyclopedia", "/characters/pmc/WishList"] {
            if let Some(entries) = profile.pointer_mut(pointer).and_then(Value::as_object_mut) {
                entries.retain(|k, _| !out.contains(&k.to_lowercase()));
            }
        }
    }

    // 快捷栏和收藏指向的物品已经不在仓库里了
    gone.extend(mail.iter().flatten().map(|i| text(i, "_id").to_string()));
    if !gone.is_empty() {
        if let Some(panel) = profile.pointer_mut("/characters/pmc/Inventory/fastPanel").and_then(Value::as_object_mut) {
            panel.retain(|_, v| !v.as_str().is_some_and(|id| gone.contains(id)));
        }
        if let Some(favorites) = array_mut(profile, "/characters/pmc/Inventory/favoriteItems") {
            favorites.retain(|v| !v.as_str().is_some_and(|id| gone.contains(id)));
        }
        if let Some(insured) = array_mut(profile, "/characters/pmc/InsuredItems") {
            insured.retain(|v| !gone.contains(text(v, "itemId")));
        }
    }
    done.mail_due = mail.iter().map(Vec::len).sum();
    done.mailed = Mail { groups: mail, new_id, now }.send(profile);
    done
}

/// 模组商人的对话整个拿掉，没领的普通附件转寄
fn rescue_dialogs(profile: &mut Value, out: &HashSet<String>, mail: &mut Vec<Vec<Value>>, removed: &mut Vec<Value>) {
    let from = removed.len();
    drain_keys(profile.pointer_mut("/dialogues"), "dialog", removed, out);
    for entry in &removed[from..] {
        for message in list(entry, "/data/messages") {
            if message.get("rewardCollected").and_then(Value::as_bool) != Some(true) {
                mail.extend(split_groups(list(message, "/items/data").to_vec()));
            }
        }
    }
}

/// 把一组平铺的物品按最外层那件分开，每组开头是最外层那件
fn split_groups(items: Vec<Value>) -> Vec<Vec<Value>> {
    let index: HashMap<String, usize> =
        items.iter().enumerate().map(|(i, item)| (text(item, "_id").to_string(), i)).collect();
    let top = |start: usize| {
        let (mut at, mut path) = (start, HashSet::from([start]));
        while let Some(&up) = index.get(text(&items[at], "parentId")) {
            if !path.insert(up) {
                return path.into_iter().min().unwrap_or(start); // 互相装着：取最前面那件当外层
            }
            at = up;
        }
        at
    };
    let tops: Vec<usize> = (0..items.len()).map(top).collect();
    let mut groups: BTreeMap<usize, Vec<Value>> = BTreeMap::new();
    for (i, item) in items.into_iter().enumerate() {
        let group = groups.entry(tops[i]).or_default();
        if i == tops[i] { group.insert(0, item) } else { group.push(item) }
    }
    groups.into_values().collect()
}

/// 找不到箱子的物品从仓库里拿出来，按最外层分组
fn take_lost(profile: &mut Value) -> Vec<Vec<Value>> {
    let Some(items) = array_mut(profile, "/characters/pmc/Inventory/items") else { return Vec::new() };
    let lost = unreachable(items);
    if lost.is_empty() {
        return Vec::new();
    }
    let (mut kept, mut out) = (Vec::new(), Vec::new());
    for (i, item) in std::mem::take(items).into_iter().enumerate() {
        if lost.contains(&i) { out.push(item) } else { kept.push(item) }
    }
    *items = kept;
    split_groups(out)
}

/// 编号写错的换新编号（里面的东西跟着改）；重复的：一样的删掉一份，不一样的换新编号。返回删掉几份
fn fix_ids(profile: &mut Value, new_id: &mut dyn FnMut() -> String) -> usize {
    let Some(items) = array_mut(profile, "/characters/pmc/Inventory/items") else { return 0 };
    let mut renamed: HashMap<String, String> = HashMap::new();
    for item in items.iter_mut() {
        let id = text(item, "_id").to_string();
        if !id.is_empty() && !is_id(&id) {
            let fresh = renamed.entry(id).or_insert_with(&mut *new_id).clone();
            item["_id"] = json!(fresh);
        }
    }
    for item in items.iter_mut() {
        if let Some(fresh) = renamed.get(text(item, "parentId")) {
            item["parentId"] = json!(fresh);
        }
    }
    let mut first: HashMap<String, Value> = HashMap::new();
    let before = items.len();
    items.retain_mut(|item| {
        let id = text(item, "_id").to_string();
        match first.get(&id) {
            Some(same) if same == item => false,
            Some(_) => {
                item["_id"] = json!(new_id());
                true
            }
            None => {
                first.insert(id, item.clone());
                true
            }
        }
    });
    before - items.len()
}

/// 修改后有没有少东西：只允许少掉移出的模组内容和寄走的物品
pub fn verify(before: &Summary, after: &Summary, done: &Repair) -> AppResult<()> {
    let same = before.level == after.level
        && before.experience == after.experience
        && before.quests_done <= after.quests_done + done.quests_out
        && (done.mailed > 0 || (before.rub, before.usd, before.eur) == (after.rub, after.usd, after.eur))
        && before.hideout_levels == after.hideout_levels
        && before.skills_max == after.skills_max
        && before.achievements == after.achievements;
    if !same || after.items + done.taken != before.items || done.mailed != done.mail_due {
        return Err(AppError::new("修改后的存档和原来对不上，没有写入，原来的存档没有变"));
    }
    Ok(())
}

// ---------------------------------------------------------------- 按路径查看和修改（给 AI 用）

/// 这些不能改：改了服务端就认不出这个存档，或会重复换算
const LOCKED: [&str; 8] =
    ["/info/id", "/info/scavId", "/info/aid", "/info/username", "/info/password", "/spt/version", "/spt/migrations", "/characters/pmc/_id"];

fn locked(path: &str) -> bool {
    path.is_empty()
        || LOCKED.iter().any(|l| path == *l || path.starts_with(&format!("{l}/")) || l.starts_with(&format!("{path}/")))
}

/// 账号名和密码不给模型看
pub fn redact(profile: &mut Value) {
    if let Some(info) = profile.get_mut("info").and_then(Value::as_object_mut) {
        for key in ["username", "password"] {
            info.remove(key);
        }
    }
}

/// 太长的数组和对象只留开头，并说明一共有多少
pub fn outline(value: &Value, depth: usize, keep: usize) -> Value {
    match value {
        Value::Array(items) if depth == 0 && !items.is_empty() => json!(format!("[数组，{} 项]", items.len())),
        Value::Object(fields) if depth == 0 && !fields.is_empty() => json!(format!("{{对象，{} 个字段}}", fields.len())),
        Value::Array(items) => {
            let mut out: Vec<Value> = items.iter().take(keep).map(|v| outline(v, depth - 1, keep)).collect();
            if items.len() > keep {
                out.push(json!(format!("…一共 {} 项", items.len())));
            }
            Value::Array(out)
        }
        Value::Object(fields) => {
            let mut out: Map<String, Value> =
                fields.iter().take(keep.max(60)).map(|(k, v)| (k.clone(), outline(v, depth - 1, keep))).collect();
            if fields.len() > keep.max(60) {
                out.insert("…".into(), json!(format!("一共 {} 个字段", fields.len())));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// 按 JSON 指针修改：{ op: set | add | remove, path, value }。返回每一处的前后值。
/// `add` 往数组末尾加；`set` 的上一级必须存在，免得写错路径凭空多出一块。
pub fn edit(profile: &mut Value, ops: &[Value]) -> AppResult<Vec<Value>> {
    if ops.is_empty() || ops.len() > 200 {
        return Err(AppError::new("一次要改 1 到 200 处"));
    }
    let mut out = Vec::new();
    for op in ops {
        let path = text(op, "path");
        if !path.starts_with('/') || locked(path) {
            return Err(AppError::new(format!("「{path}」不能修改：路径要以 / 开头，账号、版本和换算记录不能改")));
        }
        let value = op.get("value").cloned();
        let missing = || AppError::new(format!("{path} 需要给出 value"));
        let before = profile.pointer(path).cloned();
        match text(op, "op") {
            "set" => {
                let value = value.ok_or_else(missing)?;
                if let Some(slot) = profile.pointer_mut(path) {
                    *slot = value;
                } else {
                    let (parent, key) = path.rsplit_once('/').unwrap_or(("", path));
                    profile
                        .pointer_mut(parent)
                        .and_then(Value::as_object_mut)
                        .ok_or_else(|| AppError::new(format!("存档里没有 {parent}")))?
                        .insert(key.replace("~1", "/").replace("~0", "~"), value);
                }
            }
            "add" => profile
                .pointer_mut(path)
                .and_then(Value::as_array_mut)
                .ok_or_else(|| AppError::new(format!("{path} 不是数组")))?
                .push(value.ok_or_else(missing)?),
            "remove" => {
                let (parent, key) = path.rsplit_once('/').unwrap_or(("", path));
                let removed = match profile.pointer_mut(parent) {
                    Some(Value::Object(o)) => o.remove(&key.replace("~1", "/").replace("~0", "~")).is_some(),
                    Some(Value::Array(a)) => key.parse::<usize>().ok().filter(|i| *i < a.len()).map(|i| a.remove(i)).is_some(),
                    _ => false,
                };
                if !removed {
                    return Err(AppError::new(format!("存档里没有 {path}")));
                }
            }
            other => return Err(AppError::new(format!("不认识的操作「{other}」，只能用 set、add、remove"))),
        }
        out.push(json!({
            "op": text(op, "op"), "path": path,
            "before": before.map(|v| outline(&v, 1, 6)),
            "after": profile.pointer(path).filter(|_| text(op, "op") != "remove").map(|v| outline(v, 1, 6)),
        }));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PISTOL: &str = "5448bd6b4bdc2dfc2f8b4569";
    const MOD_BOX: &str = "aaaaaaaaaaaaaaaaaaaaaaa1";
    const MOD_TRADER: &str = "aaaaaaaaaaaaaaaaaaaaaaa2";
    const MOD_QUEST: &str = "aaaaaaaaaaaaaaaaaaaaaaa3";
    const MOD_SUIT: &str = "aaaaaaaaaaaaaaaaaaaaaaa4";

    fn id(n: usize) -> String {
        format!("{n:024x}")
    }

    fn catalog() -> Catalog {
        let set = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect();
        Catalog {
            items: set(&[PISTOL, RUB, "55d7217a4bdc2d86028b456d", "566abbc34bdc2d92178b4576", "627a4e6b255f7527fb05a0f6", "57347d7224597744596b4e72"]),
            traders: set(&["54cb50c76803fa8b248b4571"]),
            quests: set(&["657315df034d76585f032e01"]),
            customization: set(&["5cde95d97d6c8b647a3769b0", "5cde9ec17d6c8b04723cf479"]),
        }
    }

    /// 仓库里有：3 万卢布、一个模组箱子（装着手枪和手枪里的弹匣）、模组口袋；加上模组商人、任务、衣服和一封带附件的邮件
    fn sample() -> Value {
        json!({
            "info": { "id": id(1), "scavId": id(2), "username": "someone", "edition": "Standard" },
            "spt": { "version": "4.1.5 (40743)" },
            "characters": { "scav": { "Info": {}, "Inventory": { "items": [] } }, "pmc": {
                "_id": id(1),
                "Info": { "Nickname": "Kestrel", "Side": "Usec", "Level": 27, "Experience": 1482310 },
                "Customization": { "Body": MOD_SUIT, "Head": "5cde95d97d6c8b647a3769b0" },
                "Inventory": {
                    "equipment": id(10), "stash": id(11), "fastPanel": { "Item4": id(22), "Item5": id(20) }, "favoriteItems": [id(22)],
                    "items": [
                        { "_id": id(10), "_tpl": "55d7217a4bdc2d86028b456d" },
                        { "_id": id(11), "_tpl": "566abbc34bdc2d92178b4576" },
                        { "_id": id(12), "_tpl": "aaaaaaaaaaaaaaaaaaaaaaa5", "parentId": id(10), "slotId": "Pockets" },
                        { "_id": id(20), "_tpl": RUB, "parentId": id(11), "slotId": "hideout", "location": { "x": 0, "y": 0, "r": 0 }, "upd": { "StackObjectsCount": 30000 } },
                        { "_id": id(21), "_tpl": MOD_BOX, "parentId": id(11), "slotId": "hideout", "location": { "x": 1, "y": 0, "r": 0 } },
                        { "_id": id(22), "_tpl": PISTOL, "parentId": id(21), "slotId": "main", "location": { "x": 0, "y": 0, "r": 0 } },
                        { "_id": id(23), "_tpl": PISTOL, "parentId": id(22), "slotId": "mod_magazine" },
                    ],
                },
                "InsuredItems": [{ "tid": "54cb50c76803fa8b248b4571", "itemId": id(22) }, { "tid": "54cb50c76803fa8b248b4571", "itemId": id(20) }],
                "TradersInfo": { "54cb50c76803fa8b248b4571": { "loyaltyLevel": 2 }, MOD_TRADER: { "loyaltyLevel": 1 } },
                "Quests": [{ "qid": "657315df034d76585f032e01", "status": 4 }, { "qid": MOD_QUEST, "status": 2 }],
                "TaskConditionCounters": { "a": { "sourceId": MOD_QUEST }, "b": { "sourceId": "657315df034d76585f032e01" } },
                "RepeatableQuests": [{ "activeQuests": [{ "_id": id(90), "traderId": MOD_TRADER }] }],
                "Hideout": { "Areas": [{ "type": 4, "level": 2, "slots": [{ "locationIndex": 0, "item": [{ "_tpl": MOD_BOX }] }, { "locationIndex": 1 }] }] },
                "Achievements": { "x": 1 },
            } },
            "customisationUnlocks": [{ "id": MOD_SUIT, "type": "suite" }, { "id": "5cde9ec17d6c8b04723cf479", "type": "suite" }, { "id": "aaaaaaaaaaaaaaaaaaaaaaa6", "type": "dogTag" }],
            "dialogues": { "54cb50c76803fa8b248b4571": { "messages": [{ "_id": id(70), "hasRewards": true, "rewardCollected": false, "items": { "stash": id(71), "data": [{ "_id": id(72), "_tpl": MOD_BOX, "parentId": id(71), "slotId": "main" }] } }] } },
            "traderPurchases": { MOD_TRADER: {} },
        })
    }

    fn ids() -> impl FnMut() -> String {
        let mut n = 0xf000;
        move || {
            n += 1;
            id(n)
        }
    }

    #[test]
    fn reads_what_is_in_a_save() {
        let s = summarize(&sample());
        assert_eq!((s.level, s.experience, s.rub, s.items), (27, 1482310, 30000, 5), "两个最外层容器不算物品");
        assert_eq!((s.quests_done, s.quests_active, s.trader_levels, s.hideout_built), (1, 1, 3, 1));
        assert_eq!(s.nickname, "Kestrel");
        assert!(has_character(&sample()));
        assert!(!has_character(&json!({ "info": { "wipe": true } })));
    }

    #[test]
    fn finds_what_mods_left_behind_and_which_of_it_blocks_loading() {
        let f = foreign(&sample(), &catalog());
        let get = |k: Kind, i: &str| f.iter().find(|x| x.kind == k && x.id == i).map(|x| (x.count, x.blocking));
        assert_eq!(get(Kind::Item, MOD_BOX), Some((3, true)), "仓库、邮件和藏身处各一件");
        assert_eq!(get(Kind::Suite, MOD_SUIT), Some((1, true)));
        assert_eq!(get(Kind::Worn, MOD_SUIT), Some((1, false)));
        assert_eq!(get(Kind::Trader, MOD_TRADER), Some((3, true)));
        assert_eq!(get(Kind::Quest, MOD_QUEST), Some((1, false)));
        assert_eq!(f.len(), 6, "狗牌解锁、原版任务和商人不算：{f:?}");
    }

    #[test]
    fn taking_mod_content_out_loses_nothing_else() {
        let mut p = sample();
        let c = catalog();
        let before = summarize(&p);
        let out: HashSet<String> = foreign(&p, &c).into_iter().map(|f| f.id).collect();
        let r = repair(&mut p, &c, &out, true, 1000, &mut ids());
        assert!(foreign(&p, &c).is_empty(), "{:?}", foreign(&p, &c));
        assert!(issues(&p).is_empty());
        assert_eq!((r.items_out, r.mailed), (3, 2), "手枪连同弹匣寄回");
        let after = summarize(&p);
        assert_eq!((after.level, after.experience, after.rub, after.quests_done, after.hideout_levels), (27, 1482310, 30000, 1, 2));
        verify(&before, &after, &r).unwrap();
        assert!(verify(&Summary { level: 28, ..before.clone() }, &after, &r).is_err());
        assert!(verify(&Summary { items: before.items + 1, ..before }, &after, &r).is_err(), "多少一件都算对不上");

        // 口袋换成自带的，不是删掉
        assert!(list(&p, "/characters/pmc/Inventory/items").iter().any(|i| text(i, "slotId") == "Pockets" && text(i, "_tpl") == "627a4e6b255f7527fb05a0f6"));
        // 寄回的邮件：最外层挂在邮件的仓库下，弹匣还在手枪上
        let mail = p.pointer(&format!("/dialogues/{SYSTEM_SENDER}/messages/0")).unwrap();
        let data = list(mail, "/items/data");
        assert_eq!(data[0]["parentId"], mail["items"]["stash"]);
        assert_eq!((text(&data[0], "slotId"), data[0].get("location")), ("main", None));
        assert_eq!(text(&data[1], "parentId"), text(&data[0], "_id"));
        assert_eq!(mail["hasRewards"], true);
        // 附件只有模组物品的邮件不能再显示「有东西可领」
        assert_eq!(p.pointer("/dialogues/54cb50c76803fa8b248b4571/messages/0/hasRewards"), Some(&json!(false)));
        // 指向寄走物品的引用清掉，别的留着
        assert_eq!(p.pointer("/characters/pmc/Inventory/fastPanel"), Some(&json!({ "Item5": id(20) })));
        assert_eq!(list(&p, "/characters/pmc/Inventory/favoriteItems").len(), 0);
        assert_eq!(list(&p, "/characters/pmc/InsuredItems").len(), 1);
        assert_eq!(p.pointer("/characters/pmc/Customization/Body"), Some(&json!("5cde95d97d6c8b647a3769b0")));
        assert_eq!(list(&p, "/customisationUnlocks").len(), 2);
        assert_eq!(map(&p, "/characters/pmc/TaskConditionCounters").unwrap().len(), 1);
        // 空插槽保留位置，不能留一个空数组
        assert_eq!(p.pointer("/characters/pmc/Hideout/Areas/0/slots/0"), Some(&json!({ "locationIndex": 0 })));
    }

    #[test]
    fn keeps_mods_the_user_wants_to_reinstall() {
        let mut p = sample();
        let c = catalog();
        let r = repair(&mut p, &c, &HashSet::from([MOD_SUIT.to_string()]), false, 0, &mut ids());
        assert_eq!((r.items_out, r.mailed), (0, 0));
        assert!(foreign(&p, &c).iter().any(|f| f.id == MOD_BOX));
        assert!(p.pointer(&format!("/dialogues/{SYSTEM_SENDER}")).is_none(), "没有要寄的就不建邮件");
    }

    #[test]
    fn nothing_to_do_changes_nothing() {
        let mut p = sample();
        repair(&mut p, &catalog(), &HashSet::new(), true, 0, &mut ids());
        assert_eq!(p, sample());
    }

    #[test]
    fn repairs_broken_inventories() {
        let mut p = sample();
        let items = array_mut(&mut p, "/characters/pmc/Inventory/items").unwrap();
        items.push(json!({ "_id": id(30), "_tpl": PISTOL, "parentId": id(999), "slotId": "hideout", "upd": { "StackObjectsCount": -5 } })); // 箱子没了
        items.push(json!({ "_id": id(31), "_tpl": PISTOL, "parentId": id(30), "slotId": "mod_magazine" }));
        items.push(json!({ "_id": id(32), "_tpl": PISTOL, "parentId": id(33), "slotId": "main" })); // 互相装着
        items.push(json!({ "_id": id(33), "_tpl": PISTOL, "parentId": id(32), "slotId": "main" }));
        items.push(json!({ "_id": "not-an-id", "_tpl": PISTOL, "parentId": id(11), "slotId": "hideout" })); // 编号写错
        items.push(json!({ "_id": id(20), "_tpl": PISTOL, "parentId": id(11), "slotId": "hideout" })); // 编号重复，内容不同
        items.push(json!({ "_id": id(34), "_tpl": RUB, "parentId": id(11), "slotId": "hideout", "upd": { "StackObjectsCount": null } }));
        let found: Vec<_> = issues(&p).into_iter().map(|i| (i.id, i.count)).collect();
        assert_eq!(found, vec![("format", 1), ("duplicate", 1), ("orphan", 4), ("count", 2)]);

        let r = repair(&mut p, &catalog(), &HashSet::new(), true, 0, &mut ids());
        assert!(issues(&p).is_empty(), "{:?}", issues(&p));
        assert_eq!(r.mailed, 4);
        assert_eq!(list(&p, "/characters/pmc/Inventory/items").len(), 7 + 3);
        let data = p.pointer(&format!("/dialogues/{SYSTEM_SENDER}/messages/0/items")).unwrap();
        assert_eq!(list(data, "/data").iter().filter(|i| i["parentId"] == data["stash"]).count(), 2, "两组，各有一件最外层的");
        assert_eq!(list(data, "/data").iter().find(|i| i["_id"] == id(30)).unwrap()["upd"]["StackObjectsCount"], 1, "寄走的数量也要补正");
    }

    #[test]
    fn traders_that_are_gone_hand_over_unclaimed_mail() {
        let mut p = sample();
        p["dialogues"][MOD_TRADER] = json!({ "messages": [
            { "rewardCollected": false, "items": { "stash": id(80), "data": [{ "_id": id(81), "_tpl": PISTOL, "parentId": id(80), "slotId": "main" }] } },
            { "rewardCollected": true, "items": { "stash": id(82), "data": [{ "_id": id(83), "_tpl": PISTOL, "parentId": id(82), "slotId": "main" }] } },
        ] });
        let r = repair(&mut p, &catalog(), &HashSet::from([MOD_TRADER.to_string()]), false, 0, &mut ids());
        assert_eq!(r.mailed, 1, "领过的不再寄一次");
        assert!(p.pointer(&format!("/dialogues/{MOD_TRADER}")).is_none());
    }

    #[test]
    fn edits_only_what_is_asked_and_never_the_account() {
        let mut p = sample();
        let done = edit(&mut p, &[
            json!({ "op": "set", "path": "/characters/pmc/Info/Level", "value": 28 }),
            json!({ "op": "remove", "path": "/characters/pmc/Quests/1" }),
            json!({ "op": "add", "path": "/customisationUnlocks", "value": { "id": MOD_SUIT } }),
        ]).unwrap();
        assert_eq!((done[0]["before"].clone(), done[0]["after"].clone()), (json!(27), json!(28)));
        assert_eq!(list(&p, "/characters/pmc/Quests").len(), 1);
        assert_eq!(list(&p, "/customisationUnlocks").len(), 4);
        for bad in ["/info/id", "/info", "/spt/migrations/x", "/spt", "", "/characters"] {
            assert!(edit(&mut p, &[json!({ "op": "set", "path": bad, "value": 1 })]).is_err(), "{bad} 应该不能改");
        }
        assert!(edit(&mut p, &[json!({ "op": "set", "path": "/characters/pmc/Nope/x", "value": 1 })]).is_err());
        assert!(edit(&mut p, &[json!({ "op": "remove", "path": "/characters/pmc/Quests/9" })]).is_err());
    }

    #[test]
    fn outline_stays_short() {
        let v = json!({ "a": [1, 2, 3, 4], "b": { "c": { "d": 1 } } });
        assert_eq!(outline(&v, 2, 2), json!({ "a": [1, 2, "…一共 4 项"], "b": { "c": "{对象，1 个字段}" } }));
        let mut p = sample();
        redact(&mut p);
        assert!(p["info"].get("username").is_none());
    }
}
