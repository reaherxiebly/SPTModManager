//! 同一个存档在主端和 Fika 端各有一份时，哪边的进度更多：只做计算，不碰磁盘（读写见 `save_sync.rs`）。
//!
//! 不能看文件时间，也不能比整个文件：服务端每次启动都会把全部存档重写一遍，登录一次会改掉每日任务、
//! 生产时间和邮件。所以只取玩家自己玩出来的内容算「指纹」，并给每个地方记一条轨迹：
//! - 指纹没变，就是没动过；一边的现状出现在另一边的轨迹里，说明另一边是从它接着玩的，直接就能同步。
//! - 两边都离开了共同的那一版，就是分叉：进度没法合并，只能由用户选一份。
//! - 每一版有个编号，进度多的编号一定更大，内容相同编号就相同。
//! - 只有确定是接着玩出来的，才算「落后的那边没有自己的内容」；数字变少、对不上的，一律当成有。
//!   自动同步全靠这一条：没有人在旁边确认，拿不准就停下来问。

use crate::savefile::{self as sf, Summary};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// 每个地方最多记多少版
const KEEP: usize = 40;
/// 被换掉的轨迹最多留几条，以后恢复回来时认得出和现在的是分叉
const PAST: usize = 6;
/// 指纹的算法变了就加一，旧台账作废
pub const RULES: u32 = 1;

/// 玩到哪了。对局数、时长和经验把 PMC 和 Scav 合在一起：打 Scav 不会改动 PMC 那一半
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Play {
    /// 存档写法的系列，如 [4, 1]。跨系列时经验的算法不同，不能直接比
    pub series: [u32; 2],
    pub prestige: i64,
    /// 这一轮角色是什么时候建的（秒）
    pub born: i64,
    pub raids: i64,
    pub seconds: i64,
    pub exp: i64,
    pub quests: usize,
    pub hideout: i64,
    /// 最近一局开始的时间（秒）
    pub last: i64,
    /// 在启动器里清过档，等着重新建角色
    pub reset: bool,
}

fn int(v: Option<&Value>) -> i64 {
    v.and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))).unwrap_or(0)
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn list<'a>(v: &'a Value, at: &str) -> &'a [Value] {
    v.pointer(at).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// 累计数据里带某个标签的几项加起来（官方也是按标签匹配，不看顺序）
fn total(character: &Value, tag: &str) -> i64 {
    let has = |x: &&Value| list(x, "/Key").iter().any(|k| k.as_str() == Some(tag));
    list(character, "/Stats/Eft/OverallCounters/Items").iter().filter(has).map(|x| int(x.get("Value"))).sum()
}

/// 每日、每周任务以外的任务和它们的状态。每日任务过了期，登录一次就会被服务端清掉，不能算进度
fn lasting_quests<'a>(pmc: &'a Value, daily: &HashSet<&str>) -> BTreeMap<&'a str, i64> {
    list(pmc, "/Quests").iter().filter(|q| !daily.contains(text(q, "qid"))).map(|q| (text(q, "qid"), sf::quest_status(q))).collect()
}

pub fn play(profile: &Value, summary: &Summary, version: [u32; 3]) -> Play {
    let null = Value::Null;
    let of = |who: &str| profile.pointer("/characters").and_then(|c| c.get(who)).unwrap_or(&null);
    let (pmc, scav) = (of("pmc"), of("scav"));
    let both = |f: &dyn Fn(&Value) -> i64| f(pmc) + f(scav);
    // 申请了威望、还没重新建角色时，存档里仍是旧的经验，但它其实已经更进一步
    let pending = profile.pointer("/spt/pendingPrestige/prestigeLevel").map(|v| int(Some(v))).filter(|n| *n > 0);
    let wiped = profile.pointer("/info/wipe").and_then(Value::as_bool) == Some(true);
    Play {
        series: [version[0], version[1]],
        // 5.0 起 PrestigeLevel 只是显示用的，SPT 的威望记在 pve 里
        prestige: int(pmc.pointer("/Info/PrestigeLevels/pve").or_else(|| pmc.pointer("/Info/PrestigeLevel"))).max(pending.unwrap_or(0)),
        born: int(pmc.pointer("/Info/RegistrationDate")),
        raids: both(&|c| total(c, "Sessions")),
        // TotalInGameTime 要到下一局才把上一局加进去
        seconds: both(&|c| int(c.pointer("/Stats/Eft/TotalInGameTime"))).max(both(&|c| total(c, "LifeTime"))),
        exp: both(&|c| int(c.pointer("/Info/Experience"))),
        quests: lasting_quests(pmc, &sf::repeatable_ids(profile)).values().filter(|s| **s == 4).count(),
        hideout: summary.hideout_levels,
        last: ["pmc", "scav"].iter().map(|who| int(of(who).pointer("/Stats/Eft/LastSessionDate"))).max().unwrap_or(0),
        reset: wiped && pending.is_none(),
    }
}

impl Play {
    /// 一局都没打过
    pub fn fresh(&self) -> bool {
        self.raids == 0 && self.seconds == 0 && self.last == 0 && self.prestige == 0
    }

    /// 谁的进度更多。同一轮角色先看经验；跨系列或重新建过角色的，经验没有可比性
    pub fn rank(&self, other: &Play) -> Ordering {
        let round = self.series == other.series && self.born == other.born;
        let exp = if round { self.exp.cmp(&other.exp) } else { Ordering::Equal };
        (self.prestige, !self.reset)
            .cmp(&(other.prestige, !other.reset))
            .then(exp)
            .then(self.raids.cmp(&other.raids))
            .then(self.seconds.cmp(&other.seconds))
            .then(self.quests.cmp(&other.quests))
            .then(self.hideout.cmp(&other.hideout))
            .then(self.last.cmp(&other.last))
    }

    /// 每一项都不比对方少
    fn covers(&self, other: &Play) -> bool {
        self.prestige >= other.prestige
            && self.raids >= other.raids
            && self.seconds >= other.seconds
            && self.last >= other.last
            && (self.series != other.series || (self.exp >= other.exp && self.quests >= other.quests && self.hideout >= other.hideout))
    }
}

/// 从一版到另一版发生了什么
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    /// 打过对局
    Played,
    /// 没打对局，但在菜单里交了任务、升了藏身处
    Menu,
    /// 只整理、买卖过物品，或者被新版服务端换算过
    Touched,
    /// 有一项变少了：换回了旧的，或者用工具改过，不是接着玩出来的
    Less,
    /// 角色重新建过
    Restarted,
}

fn step(from: &Play, to: &Play) -> Step {
    let menu = |p: &Play| (p.exp, p.quests, p.hideout);
    if to.prestige > from.prestige {
        Step::Played
    } else if to.reset || to.born != from.born {
        Step::Restarted
    } else if to.raids < from.raids || to.seconds < from.seconds || to.last < from.last {
        Step::Less
    } else if to.raids > from.raids || to.seconds > from.seconds || to.last > from.last {
        // 局数多了，经验或做完的任务却少了：是另一份存档换进来的，或者服务端删掉了缺模组的任务
        if to.covers(from) { Step::Played } else { Step::Less }
    } else if to.series != from.series || menu(to) == menu(from) {
        Step::Touched
    } else if to.covers(from) {
        Step::Menu
    } else {
        Step::Less
    }
}

/// 玩家自己玩出来的内容的指纹。登录、每日任务刷新、保险到期、回血这些不算。
pub fn print(profile: &Value, play: &Play) -> String {
    let null = Value::Null;
    let pmc = profile.pointer("/characters/pmc").unwrap_or(&null);
    let near = |v: Option<&Value>| (v.and_then(Value::as_f64).unwrap_or(0.0) * 100.0).round() as i64;
    let mut items: Vec<_> = list(pmc, "/Inventory/items")
        .iter()
        .map(|i| (text(i, "_id"), text(i, "_tpl"), text(i, "parentId"), text(i, "slotId"), near(i.pointer("/upd/StackObjectsCount"))))
        .collect();
    items.sort_unstable();
    // 只看接了、做完、失败的；没接的任务解锁与否是服务端算的
    let mut quests = lasting_quests(pmc, &sf::repeatable_ids(profile));
    quests.retain(|_, s| matches!(s, 2 | 3 | 4 | 5 | 8));
    // 任务做到哪了。别的计数（成就、过期的每日任务）服务端自己会增删
    let counters: BTreeMap<&str, i64> = pmc
        .pointer("/TaskConditionCounters")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, c)| quests.contains_key(text(c, "sourceId")))
        .map(|(id, c)| (id.as_str(), near(c.get("value"))))
        .collect();
    let keys = |at: &str| pmc.pointer(at).and_then(Value::as_object).into_iter().flat_map(|m| m.keys()).collect::<BTreeSet<_>>();
    let traders: BTreeMap<_, _> = pmc
        .pointer("/TradersInfo")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(id, t)| (id, (near(t.get("standing")), near(t.get("salesSum")))))
        .collect();
    let areas: BTreeMap<_, _> = list(pmc, "/Hideout/Areas").iter().map(|a| (int(a.get("type")), int(a.get("level")))).collect();
    let skills: BTreeMap<_, _> =
        ["/Skills/Common", "/Skills/Mastering"].iter().flat_map(|at| list(pmc, at)).map(|s| (text(s, "Id"), near(s.get("Progress")))).collect();
    let clothes: BTreeSet<_> = list(profile, "/customisationUnlocks").iter().map(|c| text(c, "id")).collect();
    let builds: BTreeSet<_> = ["weaponBuilds", "equipmentBuilds", "magazineBuilds"]
        .iter()
        .flat_map(|k| list(profile, &format!("/userbuilds/{k}")))
        .map(|b| text(b, "Id"))
        .collect();
    let all = json!([
        [play.prestige, play.born, play.raids, play.seconds, play.exp, play.last, play.reset],
        items, quests, counters, int(pmc.pointer("/Info/Level")), traders, areas, skills, keys("/Achievements"), clothes, builds,
    ]);
    crate::util::sha256_hex(all.to_string().as_bytes())[..24].to_string()
}

/// 一版进度
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Mark {
    /// 指纹。同步时移出了模组物品，两边的内容就不完全一样，但仍算同一版，所以可能有几个。
    /// 第一个是这条轨迹上实际的那份
    pub prints: Vec<String>,
    /// 上面哪几个是移出过模组物品的，比原来的少几件
    pub cut: Vec<String>,
    pub no: u32,
    pub play: Play,
}

impl Mark {
    fn has(&self, print: &str) -> bool {
        self.prints.iter().any(|p| p == print)
    }
    fn is(&self, other: &Mark) -> bool {
        self.prints.iter().any(|p| other.has(p))
    }
    /// 实际的内容比原来的少几件模组物品
    fn thin(&self) -> bool {
        self.cut.contains(&self.prints[0])
    }
    /// 和 `old` 是同一版，但 `old` 那边有这份没有的东西
    fn misses(&self, old: &Mark) -> bool {
        old.prints[0] != self.prints[0] && (!old.thin() || self.thin())
    }
    /// 实际的内容是 `print` 这一份
    fn lead(&mut self, print: &str) {
        if let Some(i) = self.prints.iter().position(|p| p == print) {
            self.prints[..=i].rotate_right(1);
        }
    }
}

/// 一个地方的一份存档是怎么变过来的，最后一个是现在的样子
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Track {
    pub trail: Vec<Mark>,
}

impl Track {
    pub fn now(&self) -> Option<&Mark> {
        self.trail.last()
    }
    fn at(&self, mark: &Mark) -> Option<usize> {
        self.trail.iter().rposition(|m| m.is(mark))
    }
    /// 从 `print` 这一版变过来的（或者就是它）
    pub fn passed(&self, print: &str) -> bool {
        self.trail.iter().any(|m| m.has(print))
    }
    /// 现在这一版有 `print` 那一版的全部进度：从它一路接着玩过来，中间没有换回旧的、没有重新建过角色。
    /// 只问「是不是从它变过来的」用 [`Track::passed`]，要不要另外留一份得用这个
    pub fn holds(&self, print: &str) -> bool {
        // 这边那一版是移出过模组物品的，`print` 就可能还有这边没有的东西
        let whole = |m: &Mark| m.prints[0] == print || !m.thin();
        self.trail.iter().rposition(|m| m.has(print)).is_some_and(|i| whole(&self.trail[i]) && self.unbroken(i))
    }
    /// 和 `other` 是同一版，但移出过模组物品，比那边少几件
    pub fn lacks(&self, other: &Track) -> bool {
        self.now().zip(other.now()).is_some_and(|(mine, old)| mine.is(old) && mine.misses(old))
    }
    fn unbroken(&self, from: usize) -> bool {
        self.trail[from..].windows(2).all(|w| !matches!(step(&w[0].play, &w[1].play), Step::Less | Step::Restarted))
    }
    /// 到 `print` 这一版为止的轨迹
    pub fn until(&self, print: &str) -> Option<Track> {
        let i = self.trail.iter().rposition(|m| m.has(print))?;
        let mut trail = self.trail[..=i].to_vec();
        trail[i].lead(print);
        Some(Track { trail })
    }
}

/// 同一个存档编号在各处的轨迹，键是地方。以 `OLD` 开头的是被换掉的，只用来认出以后恢复回来的内容
pub type Line = BTreeMap<String, Track>;
const OLD: &str = "~";

/// 这条轨迹要被换掉了：别处没有的话留着，以后恢复回来时认得出它是从哪一版分开的
fn retire(line: &mut Line, place: &str) {
    let Some(track) = line.remove(place) else { return };
    let Some(now) = track.now() else { return };
    if line.values().any(|t| t.at(now).is_some()) {
        return;
    }
    let old: Vec<String> = line.keys().filter(|k| k.starts_with(OLD)).cloned().collect();
    let next = old.last().and_then(|k| k[OLD.len()..].parse::<u32>().ok()).map_or(0, |n| n + 1);
    for key in old.iter().take((old.len() + 1).saturating_sub(PAST)) {
        line.remove(key);
    }
    line.insert(format!("{OLD}{next:06}"), track);
}

/// 这个地方换成了 `track` 这条轨迹上的那一版
pub fn put(line: &mut Line, place: &str, track: Track) {
    retire(line, place);
    line.retain(|k, t| !k.starts_with(OLD) || t.now().is_some_and(|m| track.at(m).is_none()));
    line.insert(place.to_string(), track);
}

/// 这个地方已经没有这个存档了，也不当成用户删掉的：以后那边再有时重新认
pub fn vacate(line: &mut Line, place: &str) {
    retire(line, place);
}

/// 到 `print` 这一版为止的轨迹，在哪里记过都算
pub fn known(line: &Line, print: &str) -> Option<Track> {
    line.values().find_map(|t| t.until(print))
}

/// 这个地方的存档不是玩出来的，是整个换掉的（恢复备份、从别的目录带过来）：不能接在原来的后面
pub fn swapped(line: &mut Line, place: &str, print: &str) {
    if line.get(place).and_then(Track::now).is_some_and(|m| !m.has(print)) {
        retire(line, place);
    }
}

/// 别处（`there` 说还在的目录）有没有从这一版接着玩出来的更新的进度
pub fn newer_elsewhere(line: &Line, place: &str, there: impl Fn(&str) -> bool) -> bool {
    let Some(now) = line.get(place).and_then(Track::now) else { return false };
    line.iter().filter(|(k, _)| !k.starts_with(OLD)).any(|(k, t)| {
        let further = t.at(now).zip(t.now()).is_some_and(|(i, last)| i + 1 < t.trail.len() && matches!(step(&now.play, &last.play), Step::Played | Step::Menu));
        further && there(k)
    })
}

/// 别处（`there` 说还在的目录）有没有和这一份各玩各的、没有选过用哪份的进度
pub fn apart_elsewhere(line: &Line, place: &str, there: impl Fn(&str) -> bool) -> bool {
    let Some(mine) = line.get(place) else { return false };
    let others = line.iter().filter(|(k, _)| !k.starts_with(OLD) && *k != place);
    others.filter(|(_, t)| relate(t, mine).is_some_and(|l| l.state != "same" && l.lost)).any(|(k, _)| there(k))
}

/// 进度多的编号更大，内容一样的编号相同。换回旧的一版以后，要和另一端重新对一遍
pub fn settle(line: &mut Line, live: &[String]) -> bool {
    let mut changed = false;
    // 每次把一对调对，地方最多几个，很快就稳定
    for _ in 0..live.len() * 2 {
        let nows: Vec<Mark> = live.iter().filter_map(|k| line.get(k)?.now().cloned()).collect();
        let pairs = nows.iter().enumerate().flat_map(|(i, a)| nows.iter().skip(i + 1).map(move |b| (a, b)));
        let wrong = pairs.filter_map(|(a, b)| {
            if a.is(b) {
                return (a.no != b.no).then(|| (if a.no < b.no { a } else { b }, a.no.max(b.no)));
            }
            match a.play.rank(&b.play) {
                Ordering::Greater if a.no <= b.no => Some((a, b.no + 1)),
                Ordering::Less if b.no <= a.no => Some((b, a.no + 1)),
                _ => None,
            }
        });
        let Some((mark, no)) = wrong.map(|(m, no)| (m.clone(), no)).next() else { break };
        for m in line.values_mut().flat_map(|t| t.trail.iter_mut()).filter(|m| m.is(&mark)) {
            m.no = no;
        }
        changed = true;
    }
    changed
}

/// 太长了从旧的开始去掉，但和别处共同的那一版要留着，否则分叉会认不出来
fn trim(line: &mut Line, place: &str) {
    let Some(track) = line.get(place).filter(|t| t.trail.len() > KEEP) else { return };
    let last = track.trail.len() - 1;
    let shared: HashSet<usize> =
        line.iter().filter(|(k, _)| *k != place).filter_map(|(_, t)| track.trail.iter().rposition(|m| t.at(m).is_some())).collect();
    let mut extra = track.trail.len() - KEEP;
    let mut i = 0;
    if let Some(track) = line.get_mut(place) {
        track.trail.retain(|_| {
            let drop = extra > 0 && i != last && !shared.contains(&i);
            extra -= usize::from(drop);
            i += 1;
            !drop
        });
    }
}

/// 这一处的存档和上次看到的相比
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    None,
    New,
    /// 对局或经验比原来少：有人在外面换回了旧的一份
    Back,
}

/// 某处的存档现在是 `print` / `play` 这个样子，记进轨迹。`live`：现在用得到的地方，编号只和它们比。
pub fn note(line: &mut Line, place: &str, print: &str, play: &Play, live: &[String]) -> Change {
    if let Some(mark) = line.get_mut(place).and_then(|t| t.trail.last_mut()).filter(|m| m.has(print)) {
        let same = mark.prints[0] == print;
        mark.lead(print);
        return if same { Change::None } else { Change::New };
    }
    let was = line.get(place).and_then(Track::now).map(|m| m.play.clone());
    let was = was.filter(|w| w.born == play.born);
    let less = was.as_ref().is_some_and(|w| !play.covers(w));
    // 做完的任务变少不算：服务端会删掉缺模组的任务
    let back = was.as_ref().is_some_and(|w| play.raids < w.raids || play.seconds < w.seconds || play.last < w.last || (play.series == w.series && play.exp < w.exp));
    let change = if back { Change::Back } else { Change::New };
    // 只是把东西放回了原处，正好和自己以前的某一版一样：不是退回去，是新的一版。以前那版改个名，免得混在一起
    let again = line.get(place).is_some_and(|t| t.passed(print)) && !less;
    if again && !line.iter().any(|(k, t)| k != place && !k.starts_with(OLD) && t.now().is_some_and(|m| m.has(print))) {
        for name in line.values_mut().flat_map(|t| t.trail.iter_mut()).flat_map(|m| m.prints.iter_mut().chain(&mut m.cut)).filter(|p| *p == print) {
            name.push('~');
        }
    }
    // 换回了自己以前的一版（恢复备份），或者和别处的某一版一模一样（手动复制过来的）：接着那条轨迹
    let known = line.get(place).and_then(|t| t.until(print)).or_else(|| line.iter().filter(|(k, _)| *k != place).find_map(|(_, t)| t.until(print)));
    if let Some(track) = known {
        retire(line, place);
        line.insert(place.to_string(), track);
        return change;
    }
    let others: Vec<(String, Mark)> = line
        .iter()
        .filter(|(k, _)| *k != place && live.contains(k))
        .filter_map(|(k, t)| Some((k.clone(), t.now()?.clone())))
        .collect();
    let mine = line.get(place).and_then(Track::now).map_or(0, |m| m.no);
    let below = others.iter().filter(|(_, m)| play.rank(&m.play) != Ordering::Less).map(|(_, m)| m.no).max().unwrap_or(0);
    let no = mine.max(below) + 1;
    // 进度比它多的，编号也要更大
    for (_, mark) in others.iter().filter(|(_, m)| play.rank(&m.play) == Ordering::Less && m.no <= no) {
        for m in line.values_mut().flat_map(|t| t.trail.iter_mut()).filter(|m| m.is(mark)) {
            m.no = no + 1;
        }
    }
    line.entry(place.to_string()).or_default().trail.push(Mark { prints: vec![print.to_string()], cut: Vec::new(), no, play: play.clone() });
    trim(line, place);
    change
}

/// `place` 这一份移出过模组物品，变成了 `print`：还是同一版，只是比别处的少几件
pub fn thinned(line: &mut Line, place: &str, print: &str) {
    if let Some(mark) = line.get_mut(place).and_then(|t| t.trail.last_mut()).filter(|m| !m.has(print)) {
        mark.prints.insert(0, print.to_string());
        mark.cut.push(print.to_string());
    }
}

/// 把 `from` 同步到了 `to`：两边从此是同一版。`print`：写进去的内容的指纹，移出过模组物品时和原来的不同
pub fn synced(line: &mut Line, from: &str, to: &str, print: &str) {
    let Some(mut track) = line.get(from).cloned() else { return };
    if let Some(mark) = track.trail.last_mut().filter(|m| !m.has(print)) {
        mark.prints.push(print.to_string());
        mark.cut.push(print.to_string());
    }
    line.insert(from.to_string(), track.clone());
    retire(line, to);
    if let Some(mark) = track.trail.last_mut() {
        mark.lead(print);
    }
    line.insert(to.to_string(), track);
}

/// 两处的同一个存档是什么关系
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Link {
    /// same 一样 | ahead 一边是从另一边接着玩的 | fork 两边都单独玩过 | restart 一边重新建过角色
    pub state: &'static str,
    /// 进度更多的是不是第一个；一样时没有意义
    pub first: bool,
    /// 差的是打过的对局或经验，值得提醒；只在仓库里动过东西的不算
    pub real: bool,
    /// 没有以前的记录，是按等级、对局数这些推断的
    pub guess: bool,
    /// 落后的那边也有自己的进度，被换掉就没了，要另外留一份
    pub lost: bool,
}

pub fn relate(a: &Track, b: &Track) -> Option<Link> {
    let (x, y) = (a.now()?, b.now()?);
    let more = x.play.rank(&y.play) != Ordering::Less;
    let link = |state, first| Link { state, first, real: true, guess: false, lost: false };
    if x.is(y) {
        return Some(Link { real: false, ..link("same", true) });
    }
    // 有一边变少了，看不出是怎么来的，只能比数字，而且要当成两边都有自己的内容
    let numbers = || Link { guess: true, lost: true, ..unrecorded(&x.play, &y.play) };
    // 从旧的一边走到新的一边。`track` 的第 `at` 版：新的那边是从哪一份接着玩的，和旧的那边实际的内容可能差几件模组物品；
    // 中间换回过更旧的一份再玩的，旧的那边也有它自己的进度
    let onward = |old: &Mark, new: &Mark, (track, at): (&Track, usize), first: bool| {
        let lost = track.trail[at].misses(old) || !track.unbroken(at);
        match step(&old.play, &new.play) {
            Step::Restarted => Link { lost: true, ..link("restart", more) },
            Step::Less => numbers(),
            Step::Played | Step::Menu => Link { lost, ..link("ahead", first) },
            Step::Touched => Link { real: false, lost, ..link("ahead", first) },
        }
    };
    Some(match (b.at(x), a.at(y)) {
        (Some(i), None) => onward(x, y, (b, i), false),
        (None, Some(i)) => onward(y, x, (a, i), true),
        (Some(i), Some(j)) => if more { onward(y, x, (a, j), true) } else { onward(x, y, (b, i), false) },
        (None, None) => match a.trail.iter().rev().find(|m| b.at(m).is_some()) {
            Some(base) => match (step(&base.play, &x.play), step(&base.play, &y.play)) {
                (Step::Restarted, _) | (_, Step::Restarted) => Link { lost: true, ..link("restart", more) },
                (Step::Less, _) | (_, Step::Less) => numbers(),
                (Step::Touched, Step::Touched) => Link { lost: true, real: false, ..link("fork", more) },
                // 只整理过仓库的那边不算有进度，但换掉之前仍要留一份
                (_, Step::Touched) => Link { lost: true, ..link("ahead", true) },
                (Step::Touched, _) => Link { lost: true, ..link("ahead", false) },
                _ => Link { lost: true, ..link("fork", more) },
            },
            None => unrecorded(&x.play, &y.play),
        },
    })
}

/// 两边都没有共同的记录，只能看数字。有一项对不上就当成分叉，让用户自己选
fn unrecorded(x: &Play, y: &Play) -> Link {
    let more = x.rank(y) != Ordering::Less;
    let link = |state, first| Link { state, first, real: true, guess: false, lost: false };
    // 没打过的那份，有一项比打过的还多：多半是用工具改过，换掉之前要留一份
    let made = |idle: &Play, played: &Play| {
        idle.series == played.series && (idle.exp > played.exp || idle.quests > played.quests || idle.hideout > played.hideout)
    };
    let onto = |idle: &Play, played: &Play, first| Link { guess: made(idle, played), lost: made(idle, played), ..link("ahead", first) };
    match (x.fresh(), y.fresh()) {
        // 建角色的时间不同，是重新开始的；没打过对局也不能拿老角色盖掉
        _ if x.born != y.born && !(x.fresh() && y.fresh()) => Link { lost: true, ..link("restart", more) },
        // 都没打过对局，但可能在菜单里交过任务，或者用管理器改过等级
        (true, true) if x.born == y.born && x.exp != y.exp && if more { x } else { y }.covers(if more { y } else { x }) => {
            Link { guess: true, lost: true, ..link("ahead", more) }
        }
        (true, true) => Link { real: false, lost: true, ..link("fork", more) },
        (false, true) => onto(y, x, true),
        (true, false) => onto(x, y, false),
        _ if x.covers(y) && !y.covers(x) => Link { guess: true, lost: true, ..link("ahead", true) },
        _ if y.covers(x) && !x.covers(y) => Link { guess: true, lost: true, ..link("ahead", false) },
        // 对局、经验、任务都一样，只是物品不同：多半是手动复制过再整理了仓库
        _ => Link { lost: true, real: x != y, ..link("fork", more) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: &str = "main";
    const F: &str = "fika";

    fn at(raids: i64, exp: i64) -> Play {
        Play { series: [4, 1], born: 100, raids, seconds: raids * 600, exp, last: if raids > 0 { 1000 + raids } else { 0 }, ..Play::default() }
    }

    struct Two {
        line: Line,
    }

    impl Two {
        fn new() -> Self {
            Two { line: Line::new() }
        }
        /// 内容由数字和 `tag` 决定
        fn see(&mut self, place: &str, play: &Play, tag: &str) -> &mut Self {
            let live = [M.to_string(), F.to_string()];
            note(&mut self.line, place, &format!("{}-{}-{tag}", play.raids, play.exp), play, &live);
            settle(&mut self.line, &live);
            self
        }
        /// 整个换掉：恢复备份、从别的目录带过来
        fn swap(&mut self, place: &str, play: &Play, tag: &str) -> &mut Self {
            swapped(&mut self.line, place, &format!("{}-{}-{tag}", play.raids, play.exp));
            self.see(place, play, tag)
        }
        fn no(&self) -> (u32, u32) {
            let n = |k: &str| self.line.get(k).and_then(Track::now).map_or(0, |m| m.no);
            (n(M), n(F))
        }
        fn link(&self) -> Link {
            relate(&self.line[M], &self.line[F]).unwrap()
        }
        fn copy(&mut self, from: &str, to: &str) -> &mut Self {
            let print = self.line[from].now().unwrap().prints[0].clone();
            synced(&mut self.line, from, to, &print);
            self
        }
    }

    #[test]
    fn the_one_played_more_gets_the_larger_number() {
        let mut t = Two::new();
        t.see(M, &at(0, 0), "").see(F, &at(5, 41693), "");
        assert_eq!(t.no(), (1, 2));
        let l = t.link();
        assert_eq!((l.state, l.first, l.real, l.guess, l.lost), ("ahead", false, true, false, false), "主端没打过，不会丢东西");

        // 先看到进度多的那边，编号也一样
        let mut t = Two::new();
        t.see(F, &at(5, 41693), "").see(M, &at(0, 0), "");
        assert_eq!(t.no(), (1, 2));
    }

    #[test]
    fn playing_on_after_a_sync_keeps_one_line_of_history() {
        let mut t = Two::new();
        t.see(M, &at(0, 0), "").see(F, &at(5, 500), "").copy(F, M);
        assert_eq!((t.no(), t.link().state), ((2, 2), "same"));
        t.see(F, &at(5, 500), "");
        assert_eq!(t.no(), (2, 2), "没变就不加编号");

        // 自己在主端打了两局，再同步回去
        t.see(M, &at(7, 900), "");
        assert_eq!(t.no(), (3, 2));
        let l = t.link();
        assert_eq!((l.state, l.first, l.guess, l.lost), ("ahead", true, false, false));
        t.copy(M, F).see(F, &at(9, 1200), "");
        assert_eq!((t.no(), t.link().first), ((3, 4), false));
    }

    #[test]
    fn both_played_apart_is_a_fork_even_when_one_has_more_of_everything() {
        let mut t = Two::new();
        t.see(F, &at(5, 500), "").copy(F, M);
        t.see(F, &at(9, 1200), "").see(M, &at(6, 600), "");
        let l = t.link();
        assert_eq!((l.state, l.first, l.lost), ("fork", false, true));
        let (m, f) = t.no();
        assert!(f > m, "进度多的编号更大：{m} {f}");
        // 选了主端那份：两边从此一样，接着玩不再算分叉
        t.copy(M, F).see(F, &at(7, 700), "");
        assert_eq!((t.link().state, t.link().first), ("ahead", false));
        assert!(t.no().1 > t.no().0);
    }

    #[test]
    fn moving_things_in_the_stash_does_not_beat_a_raid() {
        let mut t = Two::new();
        t.see(F, &at(5, 500), "").copy(F, M);
        t.see(F, &at(5, 500), "整理过仓库");
        let l = t.link();
        assert_eq!((l.state, l.first, l.real), ("ahead", false, false), "可以同步，但不用提醒");
        t.see(M, &at(6, 600), "");
        let l = t.link();
        assert_eq!((l.state, l.first, l.real, l.lost), ("ahead", true, true, true));
        let mut t = Two::new();
        t.see(F, &at(5, 500), "").copy(F, M).see(F, &at(5, 500), "a").see(M, &at(5, 500), "b");
        assert_eq!((t.link().state, t.link().real), ("fork", false));
    }

    /// 交任务、升级藏身处不动对局数，但也是进度
    #[test]
    fn progress_made_in_the_menu_counts() {
        let mut t = Two::new();
        t.see(F, &at(5, 500), "").copy(F, M).see(M, &Play { quests: 2, ..at(5, 700) }, "");
        assert_eq!((t.link().state, t.link().first, t.link().real), ("ahead", true, true));
        t.see(F, &at(6, 600), "");
        assert_eq!((t.link().state, t.link().real), ("fork", true), "两边都有进度，不替用户选");
    }

    #[test]
    fn restored_and_hand_copied_saves_get_their_old_number_back() {
        let mut t = Two::new();
        t.see(F, &at(5, 500), "").copy(F, M).see(F, &at(6, 600), "").see(F, &at(7, 700), "");
        assert_eq!(t.no(), (1, 3));
        t.see(F, &at(6, 600), "");
        assert_eq!(t.no(), (1, 2), "恢复了备份");
        t.see(M, &at(6, 600), "");
        assert_eq!((t.no(), t.link().state), ((2, 2), "same"), "用户自己把文件复制过来了");
    }

    /// 恢复没记过的备份：不能当成接着现在的玩出来的
    #[test]
    fn a_restored_backup_is_not_a_continuation() {
        // 分叉后选了主端，又把 Fika 端同步前的那份从备份恢复回来
        let mut t = Two::new();
        t.see(F, &at(5, 500), "").copy(F, M).see(F, &at(10, 1500), "").see(M, &at(6, 600), "").copy(M, F);
        t.see(F, &at(10, 1500), "");
        let l = t.link();
        assert_eq!((l.state, l.first, l.lost), ("fork", false, true), "认得出是以前分开的那份");
        assert!(t.no().1 > t.no().0, "{:?}", t.no());
        // 从来没见过的备份
        let mut t = Two::new();
        t.see(F, &at(5, 500), "").copy(F, M).swap(F, &at(10, 1500), "");
        let l = t.link();
        assert_eq!((l.state, l.first, l.guess, l.lost), ("ahead", false, true, true));
        // 交任务之前自动备份的一份：局数一样，经验少
        let mut t = Two::new();
        t.see(F, &Play { quests: 3, ..at(6, 2600) }, "").copy(F, M).swap(F, &at(6, 600), "");
        let l = t.link();
        assert_eq!((l.state, l.first, l.lost), ("ahead", true, true), "主端那份更多");
        assert!(t.no().0 > t.no().1);
        // 用别的工具换的文件，管理器不知道
        let mut t = Two::new();
        t.see(F, &Play { quests: 3, ..at(6, 2600) }, "").copy(F, M).see(F, &at(6, 600), "");
        assert_eq!((t.link().state, t.link().first, t.link().lost), ("ahead", true, true));
        t.see(F, &at(4, 400), "");
        assert_eq!((t.link().state, t.link().first, t.link().lost), ("ahead", true, true), "不是重新建过角色");
    }

    /// 换回旧的一版以后，编号仍然是进度多的更大
    #[test]
    fn numbers_are_put_right_after_a_restore() {
        for raids in 6..10 {
            let mut t = Two::new();
            t.see(F, &at(5, 500), "").copy(F, M).see(F, &at(10, 1500), "").see(M, &at(6, 600), "").copy(M, F);
            for n in 7..=raids {
                t.see(M, &at(n, n * 100), "");
            }
            t.see(F, &at(10, 1500), "");
            assert!(t.no().1 > t.no().0, "主端 {raids} 局：{:?}", t.no());
        }
    }

    #[test]
    fn playing_one_end_for_long_does_not_hide_a_fork() {
        let mut t = Two::new();
        t.see(F, &at(5, 500), "").copy(F, M).see(M, &at(6, 550), "");
        for n in 6..100 {
            t.see(F, &at(n, n * 100), "");
            assert_eq!((t.link().state, t.link().guess), ("fork", false), "第 {n} 局");
        }
        assert_eq!(t.line[F].trail.len(), KEEP);
    }

    /// 没打过对局、但用工具改过等级的，不能悄悄换掉
    #[test]
    fn an_edited_save_without_raids_is_kept() {
        let mut t = Two::new();
        t.see(M, &at(0, 3_000_000), "").see(F, &at(1, 500), "");
        assert_eq!((t.link().state, t.link().first, t.link().guess, t.link().lost), ("ahead", false, true, true));
    }

    /// 移出过模组物品以后，带着那几件的那份仍然有自己的内容
    #[test]
    fn mod_items_left_on_one_side_are_not_thrown_away() {
        let live = [M.to_string(), F.to_string()];
        let mut t = Two::new();
        t.see(F, &at(5, 500), "带模组物品");
        synced(&mut t.line, F, M, "少了几件");
        note(&mut t.line, M, "少了几件", &at(5, 500), &live);
        t.see(F, &at(5, 500), "带模组物品");
        assert_eq!((t.link().state, t.link().lost), ("same", false));
        t.see(M, &at(6, 600), "");
        assert_eq!((t.link().state, t.link().first, t.link().lost), ("ahead", true, true), "Fika 端那几件别处没有");
        // 反过来，Fika 端接着自己那份玩的，主端没有别的内容
        let mut t = Two::new();
        t.see(F, &at(5, 500), "带模组物品");
        synced(&mut t.line, F, M, "少了几件");
        t.see(F, &at(6, 600), "");
        assert_eq!((t.link().state, t.link().first, t.link().lost), ("ahead", false, false), "主端那份只是少了几件，不用每次都问");
    }

    /// 在主端修复时移出了模组物品：不能算成更新的一版，把 Fika 端的也盖没
    #[test]
    fn taking_mod_items_out_of_one_side_is_not_progress() {
        let mut t = Two::new();
        t.see(F, &at(5, 500), "").copy(F, M);
        thinned(&mut t.line, M, "少了几件");
        note(&mut t.line, M, "少了几件", &at(5, 500), &[M.into(), F.into()]);
        assert_eq!((t.link().state, t.no()), ("same", (1, 1)));
        t.see(F, &at(6, 600), "");
        assert_eq!((t.link().state, t.link().first, t.link().lost), ("ahead", false, false));
        let mut t = Two::new();
        t.see(F, &at(5, 500), "").copy(F, M);
        thinned(&mut t.line, M, "少了几件");
        t.see(M, &at(6, 600), "");
        assert_eq!((t.link().state, t.link().first, t.link().lost), ("ahead", true, true), "Fika 端那几件别处没有");
    }

    /// 穿上一把枪又放回原处：指纹回到以前那一版，但它是最新的
    #[test]
    fn putting_things_back_is_not_going_back() {
        let mut t = Two::new();
        t.see(F, &at(5, 500), "放着").copy(F, M).see(F, &at(5, 500), "穿上").copy(F, M);
        t.see(F, &at(5, 500), "放着");
        let l = t.link();
        assert_eq!((l.state, l.first, l.lost), ("ahead", false, false), "不能用主端穿着的那份盖回来");
        assert!(t.no().1 > t.no().0);
        t.copy(F, M).see(M, &at(6, 600), "");
        assert_eq!((t.link().state, t.link().first, t.link().lost), ("ahead", true, false));
        // 还没同步过就放回去了，和主端就是一样的
        let mut t = Two::new();
        t.see(F, &at(5, 500), "放着").copy(F, M).see(F, &at(5, 500), "穿上").see(F, &at(5, 500), "放着");
        assert_eq!(t.link().state, "same");
    }

    /// 管理器没开着时换进来的另一份存档，局数更多，但经验和任务少
    #[test]
    fn a_different_line_with_more_raids_is_not_a_continuation() {
        let mut t = Two::new();
        t.see(F, &Play { quests: 8, ..at(10, 1500) }, "").copy(F, M).see(F, &Play { quests: 5, ..at(11, 1100) }, "");
        let l = t.link();
        assert_eq!((l.guess, l.lost), (true, true));
        assert!(t.no().0 > t.no().1);
        // 经验多了，但服务端删掉了缺模组的任务
        let mut t = Two::new();
        t.see(F, &Play { quests: 8, ..at(10, 1500) }, "").copy(F, M).see(M, &Play { quests: 6, ..at(11, 1600) }, "");
        assert!(t.link().lost);
    }

    #[test]
    fn tells_when_an_older_copy_was_put_back() {
        let live = [M.to_string(), F.to_string()];
        let mut t = Two::new();
        t.see(F, &at(5, 500), "").see(F, &at(6, 600), "").copy(F, M);
        assert_eq!(note(&mut t.line, F, "5-500-", &at(5, 500), &live), Change::Back);
        assert_eq!(note(&mut t.line, F, "5-500-", &at(5, 500), &live), Change::None);
        assert_eq!(note(&mut t.line, F, "6-600-", &at(6, 600), &live), Change::New, "又拿回新的");
        assert_eq!(note(&mut t.line, F, "4-450-没见过", &at(4, 450), &live), Change::Back);
        assert_eq!(note(&mut t.line, F, "新角色", &Play { born: 9, ..at(0, 0) }, &live), Change::New, "重新开始另有判断");
    }

    #[test]
    fn knows_when_another_folder_has_gone_further() {
        let mut t = Two::new();
        t.see(F, &at(5, 500), "").copy(F, M).see(M, &at(9, 900), "");
        assert!(newer_elsewhere(&t.line, F, |k| k == M), "旧的主端目录里接着玩过");
        assert!(!newer_elsewhere(&t.line, F, |_| false), "那个目录已经不在了");
        assert!(!newer_elsewhere(&t.line, M, |k| k != M));
    }

    #[test]
    fn a_new_character_never_replaces_the_old_one_silently() {
        let mut t = Two::new();
        t.see(F, &at(50, 90_000), "").copy(F, M);
        let again = Play { born: 9999, seconds: 30_000, last: 0, ..at(0, 0) };
        t.see(F, &again, "新角色");
        let l = t.link();
        assert_eq!((l.state, l.first, l.lost), ("restart", true, true), "主端那份进度更多");
        // 清了档、还没重新建角色：文件里还是旧的经验
        let mut t = Two::new();
        t.see(F, &at(50, 90_000), "").copy(F, M).see(F, &Play { reset: true, ..at(50, 90_000) }, "清档");
        assert_eq!((t.link().state, t.link().first), ("restart", true));
    }

    #[test]
    fn prestige_counts_as_progress_although_experience_starts_over() {
        let mut t = Two::new();
        t.see(F, &at(300, 5_000_000), "").copy(F, M);
        t.see(F, &Play { prestige: 1, born: 7777, exp: 0, ..at(300, 0) }, "威望");
        let l = t.link();
        assert_eq!((l.state, l.first), ("ahead", false));
        assert!(t.no().1 > t.no().0);
    }

    #[test]
    fn without_records_only_clear_cases_are_decided() {
        let mut t = Two::new();
        t.see(M, &at(5, 500), "").see(F, &at(9, 1200), "");
        let l = t.link();
        assert_eq!((l.state, l.first, l.guess, l.lost), ("ahead", false, true, true));
        let mut t = Two::new();
        t.see(M, &at(5, 2000), "").see(F, &at(9, 1200), "");
        assert_eq!(t.link().state, "fork", "经验和对局数对不上，不替用户决定");
        let mut t = Two::new();
        t.see(M, &Play { born: 5, ..at(5, 500) }, "").see(F, &at(9, 1200), "");
        assert_eq!(t.link().state, "restart");
        // 重新建的角色还没打过对局
        let mut t = Two::new();
        t.see(M, &at(120, 90_000), "").see(F, &Play { born: 5, ..at(0, 0) }, "");
        assert_eq!((t.link().state, t.link().first, t.link().lost), ("restart", true, true));
        let mut t = Two::new();
        t.see(M, &at(5, 500), "整理过仓库").see(F, &at(5, 500), "");
        assert_eq!((t.link().state, t.link().real), ("fork", false), "进度一样，不用当成冲突提醒");
    }

    #[test]
    fn a_server_conversion_is_not_progress() {
        let mut t = Two::new();
        t.see(M, &at(5, 500), "").copy(M, F);
        t.see(F, &Play { series: [5, 0], ..at(5, 80) }, "换算过");
        assert!(!t.link().real);
        t.see(M, &at(6, 600), "");
        assert_eq!((t.link().state, t.link().first), ("ahead", true));
    }

    #[test]
    fn a_sync_that_left_mod_items_behind_still_counts_as_the_same() {
        let mut t = Two::new();
        t.see(F, &at(5, 500), "");
        synced(&mut t.line, F, M, "少了几件");
        note(&mut t.line, M, "少了几件", &at(5, 500), &[M.into(), F.into()]);
        assert_eq!((t.link().state, t.no()), ("same", (1, 1)));
    }

    #[test]
    fn the_history_is_bounded() {
        let mut t = Two::new();
        for i in 0..100 {
            t.see(M, &at(i, i * 10), "");
        }
        assert_eq!((t.line[M].trail.len(), t.no().0), (KEEP, 100));
    }

    /// 按任意顺序打局、整理仓库、交任务、同步、备份、恢复，走遍 5 步以内的情况：
    /// 说「落后的那边没有自己的内容」时，那边做过的事另一边必须全都有；进度多的编号必须更大。
    #[test]
    fn never_calls_a_side_with_its_own_progress_empty() {
        /// 一份存档做过哪些事：（第几件, 种类）。0 打一局 | 1 交任务 | 2 整理仓库
        type Done = Vec<(u32, u8)>;
        #[derive(Clone, Default)]
        struct World {
            line: Line,
            saves: [Done; 2],
            /// 备份：（内容, 管理器当时记过没有）
            backups: Vec<(Done, bool)>,
            count: u32,
            /// 放回原处的整理，不算丢了东西
            undone: Vec<u32>,
        }
        fn play_of(done: &Done) -> Play {
            let n = |kind| done.iter().filter(|(_, k)| *k == kind).count() as i64;
            // 每一局给的经验不同，分开打的两局数字也对不上
            let exp = done.iter().map(|(i, k)| match k { 0 => 100 + i64::from(*i) * 7, 1 => 30, _ => 0 }).sum();
            Play { quests: n(1) as usize, exp, last: done.iter().filter(|(_, k)| *k == 0).map(|(i, _)| 1000 + i64::from(*i)).max().unwrap_or(0), ..at(n(0), 0) }
        }
        let name = [M, F];
        let live = [M.to_string(), F.to_string()];
        fn see(w: &mut World, i: usize, live: &[String]) {
            let done = w.saves[i].clone();
            note(&mut w.line, &live[i], &format!("{done:?}"), &play_of(&done), live);
            settle(&mut w.line, live);
        }
        let check = |w: &World, path: &[String]| {
            let l = relate(&w.line[M], &w.line[F]).unwrap();
            let (lead, other) = if l.first { (0, 1) } else { (1, 0) };
            let within = w.saves[other].iter().all(|x| w.saves[lead].contains(x) || w.undone.contains(&x.0));
            assert!(l.state != "ahead" || l.lost || within, "{path:?}\n{l:?}\n{:?}", w.saves);
            assert_eq!(l.state == "same", w.saves[0] == w.saves[1], "{path:?}");
            assert_ne!(l.state, "restart", "{path:?}");
            let no = |i: usize| w.line[name[i]].now().unwrap().no;
            match play_of(&w.saves[0]).rank(&play_of(&w.saves[1])) {
                Ordering::Greater => assert!(no(0) > no(1), "{path:?}"),
                Ordering::Less => assert!(no(0) < no(1), "{path:?}"),
                Ordering::Equal => {}
            }
        };
        let mut start = World { count: 1, saves: [vec![(0, 0)], vec![(0, 0)]], ..World::default() };
        for i in 0..2 {
            see(&mut start, i, &live);
        }
        let mut todo = vec![(start, Vec::<String>::new())];
        let mut seen = 0;
        while let Some((w, path)) = todo.pop() {
            check(&w, &path);
            seen += 1;
            if path.len() == 5 {
                continue;
            }
            let mut next = |f: &dyn Fn(&mut World), what: String| {
                let mut w = w.clone();
                f(&mut w);
                todo.push((w, path.iter().cloned().chain([what]).collect()));
            };
            for i in 0..2 {
                for kind in 0..3 {
                    next(&|w| { w.saves[i].push((w.count, kind)); w.count += 1; see(w, i, &live); }, format!("{} 做 {kind}", name[i]));
                }
                if let Some((n, _)) = w.saves[i].last().filter(|(_, k)| *k == 2).copied() {
                    next(&|w| { w.saves[i].pop(); w.undone.push(n); see(w, i, &live); }, format!("{} 放回原处", name[i]));
                }
                next(&|w| { synced(&mut w.line, name[i], name[1 - i], &format!("{:?}", w.saves[i])); w.saves[1 - i] = w.saves[i].clone(); see(w, 1 - i, &live); }, format!("用 {} 的", name[i]));
                if w.backups.len() < 2 {
                    // 服务端开着时自动备份的：打完那一局还没记进台账，接着又交了任务
                    next(&|w| {
                        w.saves[i].push((w.count, 0));
                        w.backups.push((w.saves[i].clone(), false));
                        w.saves[i].push((w.count + 1, 1));
                        w.count += 2;
                        see(w, i, &live);
                    }, format!("{} 打完备份再交任务", name[i]));
                    next(&|w| w.backups.push((w.saves[i].clone(), true)), format!("备份 {}", name[i]));
                }
                for b in 0..w.backups.len() {
                    next(&|w| {
                        let (done, _) = w.backups[b].clone();
                        swapped(&mut w.line, name[i], &format!("{done:?}"));
                        w.saves[i] = done;
                        see(w, i, &live);
                    }, format!("恢复 {b} 到 {}", name[i]));
                    if w.backups[b].1 {
                        next(&|w| {
                            let old = std::mem::replace(&mut w.saves[i], w.backups[b].0.clone());
                            // 对局和任务的数字都没少，只是仓库不一样：和「放回原处」分不出来，以后做的为准
                            if play_of(&w.saves[i]).covers(&play_of(&old)) {
                                w.undone.extend(old.iter().filter(|(_, k)| *k == 2).map(|x| x.0));
                            }
                            see(w, i, &live);
                        }, format!("手动换成 {b} 到 {}", name[i]));
                    }
                }
            }
        }
        assert!(seen > 100_000, "{seen}");
    }

    fn save() -> Value {
        json!({
            "info": { "id": "6a0000000000000000000a01", "wipe": false }, "spt": {},
            "characters": {
                "pmc": {
                    "Info": { "Level": 9, "Experience": 100, "RegistrationDate": 77 },
                    "Inventory": { "items": [{ "_id": "a", "_tpl": "t", "upd": { "StackObjectsCount": 5, "MedKit": { "HpResource": 3 } } }] },
                    "Health": { "UpdateTime": 1 }, "Quests": [{ "qid": "q", "status": 4 }, { "qid": "r", "status": 1 }],
                    "TradersInfo": { "x": { "standing": 0.2, "salesSum": 10.0, "nextResupply": 5 } },
                    "Hideout": { "Areas": [{ "type": 3, "level": 1 }], "Production": {} },
                    "Stats": { "Eft": { "TotalInGameTime": 60, "LastSessionDate": 500, "OverallCounters": { "Items": [
                        { "Key": ["Sessions", "Pmc"], "Value": 2 }, { "Key": ["LifeTime", "Pmc"], "Value": 90 }, { "Key": ["Kills"], "Value": 9 }
                    ] } } },
                },
                "scav": { "Info": { "Experience": 7 }, "Stats": { "Eft": { "TotalInGameTime": 0, "LastSessionDate": 600, "OverallCounters": { "Items": [{ "Key": ["Sessions", "Savage"], "Value": 1 }] } } } },
            },
            "dialogues": {},
        })
    }

    fn look(v: &Value) -> (Play, String) {
        let p = play(v, &sf::summarize(v), [4, 1, 5]);
        let print = print(v, &p);
        (p, print)
    }

    #[test]
    fn reads_both_halves_of_the_character() {
        let (p, _) = look(&save());
        assert_eq!((p.raids, p.seconds, p.exp, p.last, p.quests, p.hideout, p.born, p.series), (3, 90, 107, 600, 1, 1, 77, [4, 1]));
        assert!(!p.fresh() && !p.reset);
        let mut v = save();
        v["info"]["wipe"] = json!(true);
        assert!(look(&v).0.reset);
        v["spt"]["pendingPrestige"] = json!({ "prestigeLevel": 2 });
        assert_eq!((look(&v).0.reset, look(&v).0.prestige), (false, 2), "申请了威望，还没重新建角色");
        v["characters"]["pmc"]["Info"]["PrestigeLevel"] = json!(4);
        v["characters"]["pmc"]["Info"]["PrestigeLevels"] = json!({ "regular": 4, "pve": 1 });
        v["spt"] = json!({});
        assert_eq!(look(&v).0.prestige, 1);
        assert_eq!(look(&json!({ "info": {}, "characters": {} })).0, Play { series: [4, 1], ..Play::default() });
    }

    #[test]
    fn only_things_the_player_did_change_the_fingerprint() {
        let base = look(&save()).1;
        let changed = |f: &dyn Fn(&mut Value)| {
            let mut v = save();
            f(&mut v);
            look(&v).1 != base
        };
        // 登录、后台任务会改的
        assert!(!changed(&|v| v["dialogues"] = json!({ "x": { "messages": [1] } })));
        assert!(!changed(&|v| v["characters"]["pmc"]["Health"]["UpdateTime"] = json!(99)));
        assert!(!changed(&|v| v["characters"]["pmc"]["TradersInfo"]["x"]["nextResupply"] = json!(9)));
        assert!(!changed(&|v| v["characters"]["pmc"]["Quests"][1]["status"] = json!(9)));
        assert!(!changed(&|v| v["characters"]["pmc"]["Hideout"]["Production"] = json!({ "a": 1 })));
        assert!(!changed(&|v| v["spt"]["mods"] = json!([1])));
        // 每日任务过期以后被清掉
        let mut day = save();
        day["characters"]["pmc"]["RepeatableQuests"] = json!([{ "activeQuests": [{ "_id": "d" }], "inactiveQuests": [] }]);
        let before = look(&day);
        day["characters"]["pmc"]["Quests"].as_array_mut().unwrap().push(json!({ "qid": "d", "status": 4 }));
        day["characters"]["pmc"]["TaskConditionCounters"] = json!({ "n": { "sourceId": "d", "value": 3 } });
        assert_eq!(look(&day), before);
        // 玩家做的，或者用 AI 改的
        assert!(changed(&|v| v["characters"]["pmc"]["TaskConditionCounters"] = json!({ "n": { "sourceId": "q", "value": 3 } })));
        assert!(changed(&|v| v["characters"]["pmc"]["Info"]["Level"] = json!(10)));
        assert!(changed(&|v| v["characters"]["pmc"]["Inventory"]["items"][0]["upd"]["StackObjectsCount"] = json!(4)));
        assert!(changed(&|v| v["characters"]["pmc"]["Quests"][1]["status"] = json!(2)));
        assert!(changed(&|v| v["characters"]["pmc"]["Hideout"]["Areas"][0]["level"] = json!(2)));
        assert!(changed(&|v| v["characters"]["scav"]["Info"]["Experience"] = json!(8)), "只打了 Scav");
        assert!(changed(&|v| v["characters"]["pmc"]["TradersInfo"]["x"]["salesSum"] = json!(11.5)));
    }
}
