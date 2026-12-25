//! 一份存档两处用：主端和 Fika 端各有一份同一个编号的存档，这里比较两边、互相同步，另管删除和回收站。
//!
//! 用法是：开着 Fika 和朋友联机，进度在 Fika 端；不联机时清掉 Fika 目录，把存档同步到主端接着玩，不用新建。
//! 谁的进度多、是不是分叉由 `save_versions.rs` 判断，依据记在 `<数据目录>\save-versions.json`。
//!
//! 平时不用手动同步：每次玩完、启动之前由 `save_auto.rs` 自动做，拿不准的才停下来问。
//!
//! 几条不能破的规矩：
//! - 只按存档编号配对，从不按名字；文件名和存档里的编号对不上就不处理。
//! - 服务端运行时不改文件：它以内存为准，会把旧内容写回来。
//! - 被换掉的一方有自己的进度时，整份放进回收站，不只靠会轮换的备份。管理器自己留的副本也一样，它可能是最后一份。
//! - 存档一写进去就算成功：后面清理成组文件、记台账时出的错只提醒，不能说成「没有改动」。
//! - 存档、`profileData`、`story-undo` 成组处理（见 `save_bin.rs`）。
//! - Headless 的存档只读。

use crate::compat::{join, norm_ver};
use crate::config::{load_config, Config, Project};
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::profile_backup;
use crate::records::{record_file, Records};
use crate::save_bin::{self as bin, Meta};
use crate::save_owner as owner;
use crate::save_versions::{self as ver, Line, Play, Track};
use crate::savefile::{self as sf, Summary};
use crate::saves::{self, text};
use crate::util::{same_location, win_key};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use tokio::sync::{Mutex, MutexGuard};

#[path = "save_auto.rs"]
mod auto;
use auto::After;
pub use auto::{end_name, follow, revision, run as auto_sync, watch, Touch};

/// 以前的 Fika 端：设置里已经清掉，或者目录已经不在了。只从它读，从不写它
pub const PAST: &str = "past";
const BOT: &str = "这是 Headless 的存档，只供联机时计算 AI，只能查看";
const ODD: &str = "这个存档的文件名和里面的编号不一致，服务端认不出来，没有改动";

/// 比较、同步、删除和更新台账不能交错
static LOCK: Mutex<()> = Mutex::const_new(());

// ---------------------------------------------------------------- 台账

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Ledger {
    rules: u32,
    saves: BTreeMap<String, Line>,
    /// 以前用过的 Fika 目录，最近的在前
    past: Vec<String>,
    /// 以前的 Fika 端那份，用户选过不要了：存档编号 → 当时的指纹。那边不会被改动，记住就不再问
    left: BTreeMap<String, Vec<String>>,
    /// 在这台电脑的游戏里登录过的存档，也就是用户自己的。朋友的存档不自动同步
    mine: BTreeSet<String>,
    /// 各个游戏目录的日志看到哪个时间了
    logs: BTreeMap<String, i64>,
    /// 停了自动同步的存档和原因：user 用户关的 | undo 换回过 | back 恢复过旧的 | del 删掉了一端的
    off: BTreeMap<String, String>,
    /// 同步到某一端时要移出哪些模组的内容，选过一次以后照做。键是「存档编号|目录」
    out: BTreeMap<String, Vec<String>>,
    /// 上次同步时两端没领的邮件附件，之后多出来的就是新收到的
    mail: BTreeMap<String, BTreeSet<String>>,
    /// 最近一次同步
    last: BTreeMap<String, Last>,
    /// 自动同步时停下来要问的事，下次再看时会重新判断
    asks: BTreeMap<String, Ask>,
    /// 已经提醒过的：存档编号 → 原因
    told: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Last {
    at: String,
    auto: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Ask {
    /// 当时两边的指纹，变了就不算了
    key: String,
    why: String,
    detail: Value,
    /// 什么时候（秒）
    at: i64,
}

/// 以前的 Fika 目录，后台查看文件有没有变化时用，免得每次都读台账
static KNOWN_PAST: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

impl Ledger {
    fn path(paths: &Paths) -> PathBuf {
        paths.data_dir.join("save-versions.json")
    }
    async fn load(paths: &Paths) -> AppResult<Self> {
        let file = Self::path(paths);
        // 断电之类的情况下写坏了，用上一次的：丢了记录就分不出谁是接着谁玩的
        let spare: Option<Ledger> = match std::fs::read(&file) {
            Ok(bytes) if serde_json::from_slice::<Ledger>(&bytes).is_ok() => None,
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => None,
            _ => std::fs::read(file.with_extension("bak")).ok().and_then(|b| serde_json::from_slice(&b).ok()),
        };
        let mut all = match spare {
            Some(all) => all,
            None => crate::util::load_json(&file, "存档进度编号").await?,
        };
        if all.rules != ver::RULES {
            all.saves.clear();
            all.rules = ver::RULES;
        }
        *KNOWN_PAST.lock().unwrap_or_else(|e| e.into_inner()) = all.past.clone();
        Ok(all)
    }
    async fn save(&self, paths: &Paths) -> AppResult<()> {
        let (file, data) = (Self::path(paths), serde_json::to_vec(self)?);
        saves::blocking(move || {
            use std::io::Write;
            std::fs::create_dir_all(file.parent().unwrap_or(&file))?;
            let temp = file.with_extension(format!("{}.tmp", crate::util::uid()));
            let write = || {
                let mut out = std::fs::File::create(&temp)?;
                out.write_all(&data)?;
                out.sync_all()?;
                drop(out);
                if file.exists() {
                    std::fs::rename(&file, file.with_extension("bak"))?;
                }
                std::fs::rename(&temp, &file)
            };
            write().inspect_err(|_| {
                let _ = std::fs::remove_file(&temp);
            })?;
            Ok(())
        })
        .await
    }
    /// 这个存档和以前的 Fika 端没关系了
    fn leave(&mut self, id: &str, print: &str) {
        let list = self.left.entry(id.to_lowercase()).or_default();
        if !list.iter().any(|p| p == print) {
            list.insert(0, print.to_string());
            list.truncate(PASTS);
        }
    }
}

/// 放着存档的一个地方
#[derive(Debug, Clone)]
pub struct Place {
    pub end: &'static str,
    pub root: PathBuf,
    /// 台账里用的名字
    key: String,
    /// 存档文件夹
    pub dir: PathBuf,
    /// 原来的目录已经没有了，这是管理器自己留的一份
    pub kept: bool,
}

impl Place {
    fn file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }
    /// 服务端的 `user` 目录
    fn user(&self) -> PathBuf {
        self.dir.parent().unwrap_or(&self.dir).to_path_buf()
    }
    /// 对局记录按端存放，以前的 Fika 端也是 headless
    fn record_end(&self) -> &'static str {
        if self.end == "main" { "main" } else { "headless" }
    }
}

fn copies(paths: &Paths, key: &str) -> PathBuf {
    paths.data_dir.join("save-copies").join(&crate::util::sha256_hex(key.as_bytes())[..16])
}

/// 最多记几个以前的 Fika 目录
const PASTS: usize = 4;

struct Places {
    list: Vec<Place>,
    /// 每一处的 SPT 目录，两端共用存档时也都算：哪一边的服务端在运行都不能动文件
    roots: Vec<PathBuf>,
    shared: bool,
}

/// 现在玩的不是本机两端的存档：这台电脑只当服务器，或者连着别的电脑上的服务端。这时不自动同步，手动的照常
pub fn paused(config: &Config) -> bool {
    config.server_only || config.remote_server
}

/// 存档在哪些地方，正在用的那一端排最前，以前的 Fika 端在最后。两端用链接共用一个文件夹时只算一处。
fn places(paths: &Paths, config: &Config, past: &[String], active: &str) -> Places {
    let mut ends = vec![("main", config.main_path.as_str()), ("headless", config.headless_path.as_str())];
    if active == "headless" {
        ends.reverse();
    }
    // 只当服务器时只有一个目录，以前的 Fika 端多半就是它，或者属于在这里玩的时候
    if !config.server_only {
        ends.extend(past.iter().map(|p| (PAST, p.as_str())));
    }
    let (mut out, mut roots, mut shared) = (Vec::<Place>::new(), Vec::new(), false);
    for (end, root) in ends.into_iter().filter(|(_, r)| !r.is_empty()) {
        let (root, key) = (PathBuf::from(root), win_key(root));
        let place = match saves::source_dir(&root) {
            Some(dir) => {
                roots.push(root.clone());
                Place { end, root, key, dir, kept: false }
            }
            None if end != "main" => {
                let dir = copies(paths, &key).join("profiles");
                if !dir.is_dir() {
                    continue;
                }
                Place { end: PAST, root, key, dir, kept: true }
            }
            None => continue,
        };
        if out.iter().any(|p| same_location(&p.dir, &place.dir)) {
            shared |= end != PAST;
        } else {
            out.push(place);
        }
    }
    Places { list: out, roots, shared }
}

// ---------------------------------------------------------------- 看一遍存档

/// 某处的一份存档
pub struct Found {
    place: usize,
    pub id: String,
    file: PathBuf,
    stamp: (u64, i64),
    bot: bool,
    /// 启动器用的登录名
    login: String,
    play: Play,
    print: String,
    version: [u32; 3],
    summary: Summary,
    /// 文件名和存档里的编号不一致
    odd: bool,
    /// 读不出来的原因
    bad: Option<String>,
    /// 只是正被别的程序占用，不是坏了
    locked: bool,
    /// 没领的邮件附件
    mail: BTreeSet<String>,
    /// 只有点名要的那个存档才留着内容
    profile: Option<Value>,
}

impl Found {
    pub fn new(place: usize, id: &str, file: PathBuf, stamp: (u64, i64), profile: Result<&Value, AppError>) -> Self {
        let mut out = Found {
            place,
            id: id.to_string(),
            file,
            stamp,
            bot: false,
            login: String::new(),
            play: Play::default(),
            print: String::new(),
            version: [0; 3],
            summary: Summary::default(),
            odd: false,
            bad: None,
            locked: false,
            mail: BTreeSet::new(),
            profile: None,
        };
        match profile {
            Err(e) => (out.locked, out.bad) = (e.locked(), Some(e.error)),
            Ok(p) => {
                let says = |at: &str| p.pointer(at).and_then(Value::as_str).filter(|v| !v.is_empty());
                out.odd = ["/info/id", "/characters/pmc/_id"].iter().filter_map(|at| says(at)).any(|v| !v.eq_ignore_ascii_case(id));
                out.bot = owner::is_headless(p);
                out.login = says("/info/username").unwrap_or("").to_string();
                out.version = saves::version_of(p).unwrap_or_default();
                out.summary = sf::summarize(p);
                out.play = ver::play(p, &out.summary, out.version);
                out.print = ver::print(p, &out.play);
                out.mail = sf::unclaimed_mail(p, chrono::Utc::now().timestamp());
            }
        }
        out
    }

    fn usable(&self) -> bool {
        self.bad.is_none() && !self.odd && !self.bot
    }

    fn name(&self) -> String {
        format!("{}.json", self.id)
    }
}

/// 一处的全部存档。`keep`：这个存档连内容一起留下
fn scan_place(index: usize, dir: &Path, keep: &str) -> Vec<Found> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(id) = name.strip_suffix(".json").filter(|id| sf::is_id(id)) else { continue };
        let file = entry.path();
        let Ok(stamp) = saves::stamp(&file) else { continue };
        match saves::load(&file) {
            Ok(save) => {
                let mut found = Found::new(index, id, file, save.stamp, Ok(&save.profile));
                if id.eq_ignore_ascii_case(keep) {
                    found.profile = Some(save.profile);
                }
                out.push(found);
            }
            Err(e) => out.push(Found::new(index, id, file, stamp, Err(e))),
        }
    }
    out
}

// ---------------------------------------------------------------- 工作台

/// 打开台账、弄清有哪些地方。拿着它的时候别的存档操作要等。
pub struct Desk {
    _guard: MutexGuard<'static, ()>,
    ledger: Ledger,
    dirty: bool,
    pub places: Vec<Place>,
    /// 两端用的是同一个存档文件夹
    pub shared: bool,
    pub active: String,
    /// 有服务端在运行：它内存里的进度比文件新，先不更新台账，也不能动文件
    pub busy: bool,
    /// 见 [`paused`]
    paused: bool,
    roots: Vec<PathBuf>,
    versions: HashMap<String, [u32; 3]>,
    /// 刚由管理器换掉的（第几处, 存档编号）→ 换掉的那份的轨迹。它已经另外留好了，副本是它或者它以前的一版时不用再留
    renewed: HashMap<(usize, String), Track>,
}

impl Desk {
    pub async fn open(paths: &Paths, config: &Config) -> AppResult<Self> {
        let guard = LOCK.lock().await;
        let ledger = Ledger::load(paths).await?;
        let (target, detected) = crate::monitor::runtime_context(config).await;
        let active = text(&target, "which").to_string();
        let Places { list: places, roots, shared } = places(paths, config, &ledger.past, &active);
        let versions = detected.into_iter().filter_map(|(end, d)| Some((end, norm_ver(&d.spt_version)?))).collect();
        let busy = profile_backup::any_running(&roots).await;
        Ok(Desk { _guard: guard, ledger, dirty: false, places, shared, active, busy, paused: paused(config), roots, versions, renewed: HashMap::new() })
    }

    /// 要改动文件了：刚停掉的服务端可能还没退干净，等一下再确认
    async fn ready(&mut self) -> AppResult<()> {
        if self.busy {
            profile_backup::ensure_stopped(&self.roots).await?;
            self.busy = false;
        }
        Ok(())
    }

    async fn look(&self, keep: &str) -> AppResult<Vec<Found>> {
        let (places, keep) = (self.places.clone(), keep.to_string());
        saves::blocking(move || Ok(places.iter().enumerate().flat_map(|(i, p)| scan_place(i, &p.dir, &keep)).collect())).await
    }

    /// 读一遍各处的存档，并记进台账
    async fn scan(&mut self, keep: &str) -> AppResult<Vec<Found>> {
        let mut found = self.look(keep).await?;
        self.note(&found);
        let skip = self.idle_past(&found);
        let mut i = 0;
        found.retain(|_| {
            i += 1;
            !skip.contains(&(i - 1))
        });
        Ok(found)
    }

    pub fn note(&mut self, found: &[Found]) {
        let live: Vec<String> = self.places.iter().map(|p| p.key.clone()).collect();
        let mut back = Vec::new();
        for f in found.iter().filter(|f| f.usable()) {
            let line = self.ledger.saves.entry(f.id.to_lowercase()).or_default();
            let change = ver::note(line, &live[f.place], &f.print, &f.play, &live);
            self.dirty |= change != ver::Change::None;
            self.dirty |= ver::settle(line, &live);
            if change == ver::Change::Back && self.places[f.place].end != PAST {
                back.push(f.id.to_lowercase());
            }
        }
        // 在外面换回了旧的一份，那是用户想要的，不能马上又用新的盖掉
        for id in back {
            self.went_back(&id, found);
        }
        self.undelete(found);
    }

    /// 以前的 Fika 端里用不上的：现在的某一端已经有它的全部进度，或者用户选过不要了；几处都有时只看进度最多的。
    /// 返回它们在 `found` 里的位置
    pub fn idle_past(&self, found: &[Found]) -> HashSet<usize> {
        let past = |f: &Found| self.places[f.place].end == PAST;
        let mut out = HashSet::new();
        let mut best: HashMap<String, usize> = HashMap::new();
        for (i, f) in found.iter().enumerate().filter(|(_, f)| past(f) && !f.bot) {
            let id = f.id.to_lowercase();
            let mut now = found.iter().filter(|o| !past(o) && o.id.eq_ignore_ascii_case(&id)).peekable();
            let has = now.peek().is_some();
            let newer = |o: &Found| {
                let link = self.track(f).zip(self.track(o)).and_then(|(a, b)| ver::relate(a, b));
                // 只是数字超过了它、不是从它接着玩的，它的进度别处就没有
                o.usable() && link.is_some_and(|l| l.state == "same" || (l.state == "ahead" && !l.first && !l.guess))
            };
            if has && (!f.usable() || self.ledger.left.get(&id).is_some_and(|l| l.contains(&f.print)) || now.any(newer)) {
                out.insert(i);
                continue;
            }
            match best.get(&id) {
                Some(j) if found[*j].play.rank(&f.play) != std::cmp::Ordering::Less => {
                    out.insert(i);
                }
                other => {
                    out.extend(other);
                    best.insert(id, i);
                }
            }
        }
        out
    }

    fn track(&self, f: &Found) -> Option<&Track> {
        self.ledger.saves.get(&f.id.to_lowercase())?.get(&self.places[f.place].key)
    }

    fn no(&self, f: &Found) -> u32 {
        self.track(f).and_then(Track::now).map_or(0, |m| m.no)
    }

    fn drop_track(&mut self, place: usize, id: &str) {
        let key = self.places[place].key.clone();
        if let Some(line) = self.ledger.saves.get_mut(&id.to_lowercase()) {
            line.remove(&key);
            self.dirty = true;
        }
    }

    /// 这一处读得出来的那份要换成别的内容了，它已经另外留好了。要在台账更新之前调用。
    /// 那边没有文件、或者读不出来时不能调用：管理器留的副本可能是最后一份
    fn renew(&mut self, place: usize, id: &str) {
        let id = id.to_lowercase();
        let Some(track) = self.ledger.saves.get(&id).and_then(|l| l.get(&self.places[place].key)).cloned() else { return };
        self.renewed.entry((place, id)).or_default().trail.extend(track.trail);
    }

    /// 别处现在的存档里有没有 `print` 这一版的全部进度
    async fn elsewhere(&self, place: usize, id: &str, print: &str) -> bool {
        let same = |f: &Found| f.place != place && f.usable() && f.id.eq_ignore_ascii_case(id) && self.track(f).is_some_and(|t| t.holds(print));
        self.look("").await.unwrap_or_default().iter().any(same)
    }

    /// 别处也有这个存档的 `user` 目录
    fn others(&self, place: usize, id: &str) -> Vec<PathBuf> {
        self.places.iter().enumerate().filter(|(i, p)| *i != place && !p.kept && p.file(id).exists()).map(|(_, p)| p.user()).collect()
    }

    /// 同一处另一个登录名相同的存档：启动器按登录名找，两份相同时会登录、删除到错的那一份
    fn twin<'a>(&self, found: &'a [Found], place: usize, id: &str, login: &str) -> Option<&'a Found> {
        found.iter().find(|f| f.place == place && !f.bot && f.bad.is_none() && !login.is_empty() && f.login == login && !f.id.eq_ignore_ascii_case(id))
    }

    /// 列表里每个存档多出来的几项
    pub fn extra(&self, f: &Found, found: &[Found]) -> Value {
        json!({
            "no": self.no(f), "raids": f.play.raids, "lastRaid": f.play.last, "odd": f.odd, "kept": self.places[f.place].kept,
            "dup": self.twin(found, f.place, &f.id, &f.login).is_some(),
        })
    }

    /// 能不能把 `from` 的内容放到 `to`：新版写过的存档拿回旧版，经验和好感的数值就错了，服务端不会拦
    fn newer(&self, from: &Found, to: &str) -> bool {
        self.versions.get(to).is_some_and(|v| [from.version[0], from.version[1]] > [v[0], v[1]])
    }

    /// 同一个存档在各处是什么关系。没有另一端、或者不需要用户知道时返回 `None`。
    pub fn link(&self, id: &str, found: &[Found]) -> Option<Value> {
        let skip = self.idle_past(found);
        let mut here: Vec<&Found> = found.iter().enumerate().filter(|(i, f)| f.id.eq_ignore_ascii_case(id) && !skip.contains(i)).map(|(_, f)| f).collect();
        if here.iter().any(|f| f.bot) {
            return None;
        }
        // 正被占用的只是暂时读不到，等能读了再说
        if here.iter().any(|f| f.locked) {
            return None;
        }
        here.sort_by_key(|f| f.place);
        let end = |f: &Found| self.places[f.place].end;
        // 以前的 Fika 端是更新的 SPT，那份哪一端都带不回来，不能让它挡住现在这两端
        let now: Vec<&str> = self.places.iter().map(|p| p.end).filter(|e| *e != PAST).collect();
        if now.len() > 1 && here.iter().any(|f| end(f) != PAST) {
            here.retain(|f| end(f) != PAST || !now.iter().all(|to| self.newer(f, to)));
        }
        // 三处都有时，以前的 Fika 端是从现在这份接着玩出来的才先说它，否则先弄清现在这两端。
        // 现在这两端已经一样了，再说以前那边的：它有别处没有的进度，不能不提
        if let [first, second, last] = here[..] {
            if end(last) == PAST {
                let relate = |x: &Found, y: &Found| self.track(x).zip(self.track(y)).filter(|_| x.usable() && y.usable()).and_then(|(a, b)| ver::relate(a, b));
                let onward = relate(first, last).is_some_and(|l| l.state == "ahead" && !l.first && !l.guess && !l.lost);
                let same = relate(first, second).is_some_and(|l| l.state == "same");
                here = if onward || same { vec![first, last] } else { vec![first, second] };
            }
        }
        let mut new_mail = false;
        let state = |state: &str, lead: &Found, to: &str, l: Option<&ver::Link>, key: String, mail: bool| {
            json!({
                "state": state, "lead": end(lead), "to": to, "key": key, "mail": mail,
                "real": l.is_none_or(|l| l.real), "guess": l.is_some_and(|l| l.guess), "lost": l.is_some_and(|l| l.lost),
                "block": if self.newer(lead, to) { "newer" } else { "" },
            })
        };
        match here[..] {
            [only] if only.usable() => {
                // 正在用的那一端没有，就往那边放；正在用的是 Fika 端时，主端没有也说一声
                let to = if end(only) != self.active { self.active.as_str() } else { "main" };
                (to != end(only) && self.places.iter().any(|p| p.end == to)).then(|| {
                    let mut link = state("missing", only, to, None, only.print[..8].to_string(), false);
                    // 换过主端目录：在原来的目录里接着玩过，那边的才是最新的
                    let live: Vec<String> = self.places.iter().map(|p| p.key.clone()).collect();
                    let line = self.ledger.saves.get(&id.to_lowercase());
                    let there = |key: &str| saves::source_dir(Path::new(key)).is_some_and(|dir| dir.join(only.name()).is_file());
                    let gone = |key: &str| !live.iter().any(|x| x == key) && there(key);
                    // 在原来的主端目录里单独玩过，还没选过用哪一份
                    let apart = to == "main" && line.is_some_and(|l| ver::apart_elsewhere(l, &live[only.place], gone));
                    link["apart"] = json!(apart);
                    link["older"] = json!(apart || line.is_some_and(|l| ver::newer_elsewhere(l, &live[only.place], gone)));
                    link
                })
            }
            [a, b] => {
                let key = format!("{}:{}", a.print.get(..8).unwrap_or("-"), b.print.get(..8).unwrap_or("-"));
                match (a.usable(), b.usable()) {
                    (true, false) if b.bad.is_some() => return (end(b) != PAST).then(|| state("broken", a, end(b), None, key, false)),
                    (false, true) if a.bad.is_some() => return (end(a) != PAST).then(|| state("broken", b, end(a), None, key, false)),
                    (true, true) => {}
                    _ => return None,
                }
                let (ta, tb) = (self.track(a)?, self.track(b)?);
                let mut l = ver::relate(ta, tb)?;
                // 上次同步以后，`x` 收到了 `y` 没有的邮件附件。不算进度，但换掉就领不到了
                let old = self.ledger.mail.get(&id.to_lowercase());
                let got = |x: &Found, y: &Found| x.mail.iter().any(|m| !y.mail.contains(m) && !old.is_some_and(|o| o.contains(m)));
                match (l.state, got(a, b), got(b, a)) {
                    // 收到新邮件的那边少几件模组物品：换过去另一边的就没了
                    ("same", x, y) if x != y => l = ver::Link { state: "ahead", first: x, lost: if x { ta.lacks(tb) } else { tb.lacks(ta) }, ..l },
                    ("ahead", x, y) if !l.lost && if l.first { y && !b.play.fresh() } else { x && !a.play.fresh() } => (l.lost, new_mail) = (true, true),
                    _ => {}
                }
                let (lead, other) = if l.first { (a, b) } else { (b, a) };
                // 不用的那一端落后很正常，不必提
                let idle = |f: &Found| end(f) != "main" && end(f) != self.active;
                if l.state == "ahead" && idle(other) && !(l.guess && end(other) == PAST) {
                    return None;
                }
                Some(state(l.state, lead, end(other), Some(&l), key, new_mail))
            }
            _ => None,
        }
    }

    /// 存下台账，再给 Fika 端留一份副本
    pub async fn close(&mut self, paths: &Paths, found: &[Found]) {
        if self.busy {
            return;
        }
        if std::mem::take(&mut self.dirty) {
            if let Err(e) = self.ledger.save(paths).await {
                crate::applog::warn("saves", format!("进度编号没能存下：{}", e.error));
            }
        }
        for (i, _) in self.places.iter().enumerate().filter(|(_, p)| p.end != "main" && !p.kept) {
            if let Err(e) = self.keep(paths, i, found).await {
                crate::applog::warn("saves", format!("Fika 端存档的副本没能更新：{}", e.error));
            }
        }
    }

    /// 用户可能直接在磁盘上删掉整个 Fika 目录，所以有变化时留一份，之后仍能同步到主端。
    /// 副本可能已经是最后一份：那边的文件没了、换成了别的进度（比如在原位置重装），旧的副本先放进回收站；读不出来时不动它。
    async fn keep(&self, paths: &Paths, index: usize, found: &[Found]) -> AppResult<()> {
        let place = &self.places[index];
        let to = copies(paths, &place.key);
        let list = to.join("index.json");
        let mut known = copied(&to);
        let before = known.clone();
        let copy_of = |id: &str| to.join("profiles").join(format!("{id}.json"));
        for (id, print) in &before {
            let now = found.iter().find(|f| f.place == index && f.id.eq_ignore_ascii_case(id));
            let why = match now {
                Some(f) if f.usable() => if f.print == *print { continue } else { "rep" },
                Some(_) => continue,
                None => {
                    let there = place.dir.read_dir().map_or_else(|e| e.kind() == std::io::ErrorKind::NotFound, |_| true);
                    if there && !place.file(id).exists() { "gone" } else { continue }
                }
            };
            if let Some((copy, print)) = self.copy(paths, index, id).await? {
                let renewed = self.renewed.get(&(index, id.to_lowercase())).is_some_and(|t| t.passed(&print));
                if now.and_then(|f| self.track(f)).is_some_and(|t| renewed || t.holds(&print)) {
                    continue; // 现在这份有它的全部进度，下面直接更新
                }
                if !renewed {
                    let track = self.ledger.saves.get(&id.to_lowercase()).and_then(|l| ver::known(l, &print)).unwrap_or_default();
                    put_aside(paths, place, &to, &copy, track, why).await?;
                    let what = if why == "gone" { "不在文件夹里了" } else { "换成了别的进度" };
                    crate::applog::info("saves", format!("Fika 端的存档 {} {what}，管理器留的副本已放进回收站", copy.summary.nickname));
                }
            }
            drop_copy(&to, id);
            known.remove(id);
        }
        let more: Vec<_> = found
            .iter()
            .filter(|f| f.place == index && f.usable() && (known.get(&f.id) != Some(&f.print) || !copy_of(&f.id).is_file()))
            .map(|f| (f.id.clone(), f.file.clone(), f.print.clone(), f.stamp))
            .collect();
        let mut failed = None;
        if !more.is_empty() {
            let (user, to) = (place.user(), to.clone());
            let (done, error) = saves::blocking(move || {
                let (mut done, mut failed) = (Vec::new(), None);
                for (id, file, print, stamp) in more {
                    // 刚好又变了就等下一次
                    if saves::stamp(&file).ok() != Some(stamp) {
                        continue;
                    }
                    // 有一个没成，不能连累别的
                    let copy = to.join("profiles").join(format!("{id}.json"));
                    match bin::copy_file(&file, &copy).and_then(|()| bin::mirror_extras(&user, &to, &id)) {
                        Ok(()) => done.push((id, print)),
                        Err(e) => {
                            failed.get_or_insert(e);
                        }
                    }
                }
                Ok((done, failed))
            })
            .await?;
            known.extend(done);
            failed = error;
        }
        if known != before {
            crate::util::write_json_atomic(&list, &json!(known)).await?;
        }
        failed.map_or(Ok(()), |e| Err(e.into()))
    }

    /// 管理器在 `index` 这一处留的副本：内容和指纹。指纹以读出来的为准，上次没记全时副本可能比记的新
    async fn copy(&self, paths: &Paths, index: usize, id: &str) -> AppResult<Option<(Found, String)>> {
        let to = copies(paths, &self.places[index].key);
        let file = to.join("profiles").join(format!("{id}.json"));
        if !file.is_file() {
            return Ok(None);
        }
        let known = copied(&to).into_iter().find(|(x, _)| x.eq_ignore_ascii_case(id)).map_or_else(String::new, |(_, print)| print);
        let id = id.to_string();
        let copy = saves::blocking(move || {
            let save = saves::load(&file);
            Ok(Found::new(index, &id, file, (0, 0), save.as_ref().map(|s| &s.profile).map_err(Clone::clone)))
        })
        .await?;
        let print = if copy.usable() { copy.print.clone() } else { known };
        Ok(Some((copy, print)))
    }

    /// 这一端的存档不是玩出来的，是整个换掉的（`id` 为空是全部），记下来，免得当成接着原来的玩。
    /// 别的端的服务端在运行时也要记，只是先不看那一端
    async fn swapped(&mut self, paths: &Paths, end: &str, id: &str) -> AppResult<()> {
        let mut found = self.look("").await?;
        if self.busy {
            found.retain(|f| self.places[f.place].end == end);
        }
        for f in found.iter().filter(|f| f.usable() && self.places[f.place].end == end && (id.is_empty() || f.id.eq_ignore_ascii_case(id))) {
            if let Some(line) = self.ledger.saves.get_mut(&f.id.to_lowercase()) {
                ver::swapped(line, &self.places[f.place].key, &f.print);
                self.dirty = true;
            }
        }
        self.note(&found);
        if self.busy {
            return self.ledger.save(paths).await;
        }
        self.close(paths, &found).await;
        Ok(())
    }
}

/// 副本里有哪些存档，各是哪一版：存档编号 → 指纹。有文件但没记上的，指纹是空的
fn copied(to: &Path) -> BTreeMap<String, String> {
    let mut known: BTreeMap<String, String> = std::fs::read(to.join("index.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    for entry in std::fs::read_dir(to.join("profiles")).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if let Some(id) = name.strip_suffix(".json").filter(|id| sf::is_id(id) && !known.keys().any(|k| k.eq_ignore_ascii_case(id))) {
            known.insert(id.to_string(), String::new());
        }
    }
    known
}

fn drop_copy(to: &Path, id: &str) {
    let _ = std::fs::remove_file(to.join("profiles").join(format!("{id}.json")));
    let _ = bin::clear_extras(to, id, &[]);
}

// ---------------------------------------------------------------- 比较

/// 从哪一端到哪一端。没指定时按判断结果来；两边都玩过的不替用户选
fn direction(body: &Value, link: Option<&Value>) -> Option<(String, String)> {
    let (from, to) = (text(body, "from"), text(body, "to"));
    if !from.is_empty() && !to.is_empty() {
        return Some((from.to_string(), to.to_string()));
    }
    let link = link.filter(|l| matches!(text(l, "state"), "ahead" | "missing" | "broken"))?;
    Some((text(link, "lead").to_string(), text(link, "to").to_string()))
}

/// 能写进去的一端
fn target<'a>(desk: &'a Desk, to: &str) -> AppResult<(usize, &'a Place)> {
    let place = desk.places.iter().enumerate().find(|(_, p)| p.end == to && p.end != PAST);
    place.ok_or_else(|| {
        AppError::new(if desk.shared { "两端用的是同一个存档文件夹，不用同步" } else { "那一端没有 SPT 服务端，放不了存档" })
    })
}

fn at<'a>(desk: &Desk, found: &'a [Found], id: &str, end: &str) -> Option<&'a Found> {
    found.iter().find(|f| f.id.eq_ignore_ascii_case(id) && desk.places[f.place].end == end)
}

/// 目标端的服务端会不会接受这个存档：缺哪些模组、版本行不行
async fn examine(desk: &Desk, src: &Found, to: usize) -> AppResult<(saves::Report, std::sync::Arc<saves::Base>)> {
    let place = &desk.places[to];
    if let Some(bad) = &src.bad {
        return Err(AppError::new(bad.clone()));
    }
    let version = desk.versions.get(place.end).copied().ok_or_else(|| AppError::new("认不出那一端的 SPT 版本，没法对照"))?;
    let target = saves::Target { root: place.root.clone(), version, planned: false };
    let hints = desk.roots.clone();
    let profile = src.profile.clone().unwrap_or_default();
    saves::blocking(move || {
        let base = saves::load_base(&target.root)?;
        Ok((saves::inspect(&profile, &target, &base, &hints), base))
    })
    .await
}

/// 用 `src` 换掉 `dst` 会少掉哪些模组的内容：那边的服务端没装这些模组，读存档时去掉了
async fn less(desk: &Desk, src: &Found, dst: &Found) -> AppResult<Vec<String>> {
    let (from, to) = (&desk.places[src.place], &desk.places[dst.place]);
    let here = (from.end != PAST).then(|| from.root.clone());
    let version = desk.versions.get(from.end).or(desk.versions.get(to.end)).copied().unwrap_or(src.version);
    let (root, file, hints) = (to.root.clone(), src.file.clone(), desk.roots.clone());
    let Some(old) = dst.profile.clone() else { return Ok(Vec::new()) };
    saves::blocking(move || saves::missing_mods(&old, &root, &std::fs::read(file)?, here.as_deref(), version, &hints)).await
}

/// 服务端把缺模组的内容收在存档里，旧版服务端认不出，会丢掉
fn drops_parked(profile: &Value, base: &saves::Base) -> bool {
    !base.parks && profile.get("disabledModdedContent").is_some_and(|v| v.as_object().is_some_and(|m| m.values().any(|x| x.as_array().is_none_or(|a| !a.is_empty()) && !x.is_null())))
}

fn free_login(found: &[Found], place: usize, login: &str) -> String {
    let taken: HashSet<&str> = found.iter().filter(|f| f.place == place).map(|f| f.login.as_str()).collect();
    (2..).map(|n| format!("{login}-{n}")).find(|n| !taken.contains(n.as_str())).unwrap_or_default()
}

fn twin_view(desk: &Desk, found: &[Found], twin: &Found) -> Value {
    json!({
        "id": twin.id, "end": desk.places[twin.place].end, "nickname": twin.summary.nickname, "level": twin.summary.level,
        "raids": twin.play.raids, "lastRaid": twin.play.last, "newName": free_login(found, twin.place, &twin.login),
    })
}

/// 比较两端的同一个存档。body 为 { id, from?, to? }。只读取。
pub async fn compare(paths: &Paths, body: &Value) -> AppResult<Value> {
    let config = load_config(paths).await;
    let mut desk = Desk::open(paths, &config).await?;
    let id = text(body, "id").to_string();
    let found = desk.scan(&id).await?;
    let link = desk.link(&id, &found).map(|l| desk.more(paths, &id, &found, l));
    let sides: Vec<Value> = found
        .iter()
        .filter(|f| f.id.eq_ignore_ascii_case(&id) && !f.bot)
        .map(|f| {
            json!({
                "end": desk.places[f.place].end, "home": desk.places[f.place].end == desk.active, "kept": desk.places[f.place].kept,
                "no": desk.no(f), "summary": f.summary, "raids": f.play.raids, "seconds": f.play.seconds, "lastRaid": f.play.last,
                "version": join(f.version), "size": f.stamp.0, "mtime": f.stamp.1, "error": f.bad, "print": f.print,
            })
        })
        .collect();
    let mut out = json!({ "id": id, "link": link, "sides": sides, "busy": desk.busy, "shared": desk.shared });
    if let Some((from, to)) = direction(body, link.as_ref()) {
        let src = at(&desk, &found, &id, &from).filter(|f| f.usable()).ok_or_else(|| AppError::new("那一端没有这个存档，或者读不出来"))?;
        let (to_index, _) = target(&desk, &to)?;
        let (report, base) = examine(&desk, src, to_index).await?;
        out["from"] = json!(from);
        out["to"] = json!(to);
        out["same"] = json!(desk.twin(&found, to_index, &id, &src.login).map(|t| twin_view(&desk, &found, t)));
        out["drops"] = json!(src.profile.as_ref().is_some_and(|p| drops_parked(p, &base)));
        out["check"] = report.json;
        // 上次选过要移出的，先替用户勾上
        out["out"] = json!(desk.ledger.out.get(&out_key(&id, &desk.places[to_index])));
        out["less"] = match at(&desk, &found, &id, &to) {
            Some(dst) => json!(less(&desk, src, dst).await?),
            None => json!([]),
        };
        if let Some(check) = out["check"].as_object_mut() {
            check.remove("traderMax");
        }
    }
    desk.close(paths, &found).await;
    Ok(out)
}

// ---------------------------------------------------------------- 同步

/// 为什么要同步
#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    /// 用户在窗口里点的
    Hand,
    /// 玩完、启动前自动做的，有要用户决定的就停下。`backed`：这一轮已经备份过那一端了
    Auto { backed: bool },
    /// 用户刚在一端恢复、修改过，让另一端跟上。有要用户决定的也停下
    Follow,
}

fn out_key(id: &str, place: &Place) -> String {
    format!("{}|{}", id.to_lowercase(), place.key)
}

/// 换回同步前要用的东西，每个存档只留最近一次
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Undo {
    id: String,
    end: String,
    root: String,
    /// 目标原来就有这个存档
    had: bool,
    /// 写进去以后文件的样子；之后又变过就不能换回了
    wrote: (u64, i64),
    /// 目标原来的轨迹
    track: Option<Track>,
    record: bool,
    /// 放进回收站的
    replaced: String,
    same: Option<SameUndo>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct SameUndo {
    id: String,
    /// 放进回收站时是它在回收站里的名字，改登录名时为空
    key: String,
    wrote: (u64, i64),
    track: Option<Track>,
}

fn undo_dir(paths: &Paths, id: &str) -> PathBuf {
    paths.data_dir.join("save-undo").join(id.to_lowercase())
}

fn read_undo(paths: &Paths, id: &str) -> Option<Undo> {
    let bytes = std::fs::read(undo_dir(paths, id).join("undo.json")).ok()?;
    serde_json::from_slice(&bytes).ok().filter(|u: &Undo| sf::is_id(&u.id))
}

/// 同一处的同名存档怎么办：`bin` 放进回收站，`ren` 换个登录名
/// `keep`：改名以前的那份放在哪个文件夹里，用来换回
async fn settle_twin(paths: &Paths, records: &Records, desk: &mut Desk, found: &[Found], twin: &Found, how: &str, keep: Option<&Path>) -> AppResult<SameUndo> {
    let place = desk.places[twin.place].clone();
    let track = desk.track(twin).cloned();
    if how == "bin" {
        let (key, warn) = take_out(paths, desk, twin, "same").await?;
        drop_record(paths, records, &place, &twin.id).await;
        if !warn.is_empty() {
            crate::applog::warn("saves", format!("同名存档已经放进回收站，但{warn}"));
        }
        return Ok(SameUndo { id: twin.id.clone(), key, track, ..SameUndo::default() });
    }
    let mut profile = saves::load(&twin.file)?.profile;
    let old = std::fs::read(&twin.file)?;
    let Some(name) = profile.pointer_mut("/info/username") else { return Err(AppError::new("那个同名存档里没有登录名")) };
    *name = json!(free_login(found, twin.place, &twin.login));
    let data = serde_json::to_vec(&profile)?;
    if let Some(keep) = keep {
        std::fs::create_dir_all(keep)?;
        std::fs::write(keep.join("same.json"), old)?;
    }
    profile_backup::replace(paths, place.end, &place.root, &twin.name(), Some(twin.stamp), &data, "改同名存档的登录名前").await?;
    Ok(SameUndo { id: twin.id.clone(), wrote: saves::stamp(&twin.file).unwrap_or_default(), track, ..SameUndo::default() })
}

/// 把一份存档复制进回收站
async fn shelve(paths: &Paths, desk: &Desk, f: &Found, why: &str) -> AppResult<String> {
    let place = &desk.places[f.place];
    put_aside(paths, place, &place.user(), f, desk.track(f).cloned().unwrap_or_default(), why).await
}

/// `user`：存档和成组文件所在的目录
async fn put_aside(paths: &Paths, place: &Place, user: &Path, f: &Found, track: Track, why: &str) -> AppResult<String> {
    let meta = Meta {
        id: f.id.clone(),
        end: place.record_end().to_string(),
        why: why.to_string(),
        at: crate::util::now_iso(),
        no: track.now().map_or(0, |m| m.no),
        version: if f.bad.is_some() { String::new() } else { join(f.version) },
        raids: f.play.raids,
        last: f.play.last,
        summary: f.bad.is_none().then(|| f.summary.clone()),
        track,
    };
    bin::put(paths, &f.file, user, record_file(paths, place.record_end(), &f.id), meta).await
}

/// 把一份存档移进回收站。返回它在回收站里的名字，以及没清理干净的说明：存档已经删掉了，这时不能说成没有删除
async fn take_out(paths: &Paths, desk: &mut Desk, f: &Found, why: &str) -> AppResult<(String, String)> {
    let place = desk.places[f.place].clone();
    let key = shelve(paths, desk, f, why).await?;
    let mut warn = String::new();
    let mut last = false;
    if place.kept {
        drop_copy(&copies(paths, &place.key), &f.id);
    } else {
        if let Err(e) = profile_backup::remove(&place.root, &f.name(), f.stamp).await {
            // 原来的还在，回收站里不留多余的一份
            let _ = bin::purge(paths, &key).await;
            return Err(e);
        }
        if let Err(e) = bin::clear_extras(&place.user(), &f.id, &desk.others(f.place, &f.id)) {
            warn = format!("模组存在旁边的数据没能删干净：{e}");
        }
        if let Err(e) = saves::drop_move(paths, &place.root, &f.id).await {
            crate::applog::warn("saves", format!("存档搬移记录没能清掉：{}", e.error));
        }
        // 副本里的内容要是删掉的这份里没有（比如这份已经坏了），留给 [`Desk::keep`] 放进回收站
        let copy = desk.copy(paths, f.place, &f.id).await.ok().flatten().map(|(_, print)| print);
        if let Some(print) = copy.filter(|print| !(f.usable() && (f.print == *print || desk.track(f).is_some_and(|t| t.holds(print))))) {
            last = !desk.elsewhere(f.place, &f.id, &print).await;
        }
        if !last {
            drop_copy(&copies(paths, &place.key), &f.id);
        }
    }
    if !last {
        desk.drop_track(f.place, &f.id);
    }
    Ok((key, warn))
}

/// 存档已经进了回收站，它的对局记录也在里面。原来的去掉，免得以后混进换进来的另一份
async fn drop_record(paths: &Paths, records: &Records, place: &Place, id: &str) {
    let mut hold = records.hold().await;
    hold.forget(&place.file(id));
    match std::fs::remove_file(record_file(paths, place.record_end(), id)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => crate::applog::warn("saves", format!("删掉的存档的对局记录没能清掉：{e}")),
        _ => {}
    }
}

fn need(what: &str, more: Value) -> AppResult<Value> {
    let mut out = json!({ "need": what });
    if let (Some(out), Value::Object(more)) = (out.as_object_mut(), more) {
        out.extend(more);
    }
    Ok(out)
}

/// 把存档从一端同步到另一端。body 为 { id, from?, to?, out: [要移出的模组], same: bin | ren, confirm, expect: { from, to } }。
/// 有要用户决定的事时不写入，返回 { need: changed | confirm | mods | same }。
pub async fn sync(paths: &Paths, records: &Records, body: &Value) -> AppResult<Value> {
    let config = load_config(paths).await;
    let mut desk = Desk::open(paths, &config).await?;
    copy_over(paths, records, &mut desk, body, Mode::Hand).await
}

async fn copy_over(paths: &Paths, records: &Records, desk: &mut Desk, body: &Value, mode: Mode) -> AppResult<Value> {
    let ready = desk.ready().await;
    let id = text(body, "id").to_string();
    let found = desk.scan(&id).await?;
    let link = desk.link(&id, &found);
    let (from, to) = direction(body, link.as_ref()).ok_or_else(|| AppError::new("两端没有需要同步的内容"))?;
    if from == to {
        return Err(AppError::new("两边是同一端"));
    }
    if to != PAST {
        ready?;
    }
    let src = at(desk, &found, &id, &from).ok_or_else(|| AppError::new("那一端没有这个存档"))?;
    let dst = at(desk, &found, &id, &to);
    if let Some(busy) = [Some(src), dst].into_iter().flatten().find(|f| f.locked) {
        return Err(AppError { status: Some(423), ..AppError::new(busy.bad.clone().unwrap_or_default()) });
    }
    if src.bot || dst.is_some_and(|d| d.bot) {
        return Err(AppError::new(BOT));
    }
    if src.odd || dst.is_some_and(|d| d.odd) {
        return Err(AppError::new(ODD));
    }
    if let Some(bad) = &src.bad {
        return Err(AppError::new(bad.clone()));
    }
    // 界面上看到的和现在的不一样了，要重新看过再决定
    if let Some(seen) = body.get("expect") {
        if text(seen, "from") != src.print || text(seen, "to") != dst.map_or("", |d| &d.print) {
            desk.close(paths, &found).await;
            return need("changed", json!({}));
        }
    }
    let state = link.as_ref().map_or("", |l| text(l, "state")).to_string();
    let is = |key: &str| link.as_ref().is_some_and(|l| l[key] == true);
    // 同一版里面，用户用管理器改过的耐久、昵称这些也要带过去
    let again = state == "same" && mode == Mode::Follow;
    if state == "same" && !again {
        let done = json!({ "ok": true, "same": true, "from": from, "to": to, "no": desk.no(src), "nickname": src.summary.nickname });
        desk.close(paths, &found).await;
        return Ok(done);
    }
    // 这边是移出过模组物品的，换过去另一边的就没了
    if again && dst.and_then(|d| desk.track(src).zip(desk.track(d))).is_some_and(|(from, to)| from.lacks(to)) {
        return need("less", json!({ "less": [], "to": to }));
    }
    let safe = again || (matches!(state.as_str(), "ahead" | "missing" | "broken") && link.as_ref().is_some_and(|l| text(l, "lead") == from));
    if dst.is_some() && !safe && body.get("confirm").and_then(Value::as_bool) != Some(true) {
        return need("confirm", json!({ "link": link }));
    }
    if let Some(past) = dst.filter(|_| to == PAST) {
        // 选了主端这份：以前的 Fika 端只读，不去改它，记住不再提醒。不写存档，服务端开着也可以
        // 管理器留的副本可能是那份进度的最后一份，先放进回收站
        let mut replaced = String::new();
        if desk.places[past.place].kept {
            (replaced, _) = take_out(paths, desk, past, "rep").await?;
        }
        desk.ledger.leave(&id, &past.print);
        desk.settled(&id, true);
        let done = json!({ "ok": true, "left": true, "from": from, "to": to, "no": desk.no(src), "nickname": src.summary.nickname, "replaced": replaced });
        desk.ledger.save(paths).await?;
        return Ok(done);
    }
    let (to_index, place) = target(desk, &to)?;
    let place = place.clone();
    let hand = mode == Mode::Hand;

    let (report, base) = examine(desk, src, to_index).await?;
    if let Some(stop) = report.stop {
        return Err(AppError::new(saves::stop_text(stop)));
    }
    let cross = report.json["cross"] == true;
    // 两端的服务端是同一系列，只是这份刚从旧版带进来、还没换算：照常放一份，从哪边启动就由哪边换算
    let series = |end: &str| desk.versions.get(end).map(|v| [v[0], v[1]]);
    if cross && !hand && !(series(&from).is_some() && series(&from) == series(&to)) {
        return need("cross", json!({ "to": to, "version": report.json["version"] }));
    }
    let key = out_key(&id, &place);
    let mut body = body.clone();
    if !hand {
        body["out"] = json!(desk.ledger.out.get(&key));
    }
    let (out, left) = saves::chosen(&report, &body);
    if !left.is_empty() {
        return need("mods", json!({ "mods": left, "to": to }));
    }
    let twin = desk.twin(&found, to_index, &id, &src.login);
    let how = text(&body, "same").to_string();
    if let Some(twin) = twin.filter(|_| !matches!(how.as_str(), "bin" | "ren")) {
        return need("same", json!({ "same": twin_view(desk, &found, twin), "to": to }));
    }
    let mut fewer = match dst.filter(|d| d.bad.is_none()) {
        Some(dst) => less(desk, src, dst).await?,
        None => Vec::new(),
    };
    // 用户刚在另一端选了移出的，这边一样移出，不算少了
    let gone: Vec<&str> = body.get("gone").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    fewer.retain(|key| !gone.iter().any(|g| g.eq_ignore_ascii_case(key)));
    if !hand {
        if !fewer.is_empty() {
            return need("less", json!({ "less": fewer, "to": to }));
        }
        if src.profile.as_ref().is_some_and(|p| drops_parked(p, &base)) {
            return need("drops", json!({ "to": to }));
        }
    }

    // 不用移出东西时一个字节都不改
    let profile = src.profile.as_ref().ok_or_else(|| AppError::new("读不到存档"))?;
    let fixed = if out.is_empty() { None } else { Some(saves::fix_in_memory(profile, &report, &base, &body)?) };
    let data = match &fixed {
        Some(f) => f.data.clone(),
        None => std::fs::read(&src.file)?,
    };
    let written = Found::new(to_index, &src.id, place.file(&src.id), (0, 0), saves::parse(&data).as_ref().map_err(|e| AppError::new(e.to_string())));
    if written.bad.is_some() || (fixed.is_none() && written.print != src.print) {
        return Err(AppError::new("存档刚刚有变化，没有写入。请重新核对"));
    }

    // 被换掉的那边有自己的进度，另外留一份。两端原来一样、这一端换下来的已经在回收站里时，不用再留
    let kept = |d: &Found| mode == Mode::Follow && d.usable() && bin::holds(paths, &d.id, &d.print);
    // 用户恢复或修改过的那一端，进度再少也是用户要过的
    let chosen = desk.ledger.off.get(&id.to_lowercase()).is_some_and(|why| why == "back");
    let replaced = match dst.filter(|d| (!safe || state == "broken" || is("lost") || chosen || !fewer.is_empty()) && !kept(d)) {
        Some(d) => shelve(paths, desk, d, "rep").await?,
        None => String::new(),
    };
    let mut undo = Undo {
        id: src.id.clone(),
        end: to.clone(),
        root: place.root.to_string_lossy().to_string(),
        had: dst.is_some(),
        track: dst.and_then(|d| desk.track(d)).cloned(),
        replaced: replaced.clone(),
        ..Undo::default()
    };
    // 先留在临时的文件夹里，同步成了再换掉上一次的：没成时，上一次的还能换回
    let safe_copy = undo_dir(paths, &format!(".{}-{}", src.id, crate::util::uid()));
    let name = src.name();
    let record = record_file(paths, place.record_end(), &src.id);
    undo.record = record.is_file();
    let keep = || -> std::io::Result<()> {
        std::fs::create_dir_all(&safe_copy)?;
        if let Some(d) = dst {
            bin::copy_file(&d.file, &safe_copy.join(&name))?;
        }
        bin::copy_extras(&place.user(), &safe_copy, &src.id)?;
        if undo.record {
            bin::copy_file(&record, &safe_copy.join("record.json"))?;
        }
        Ok(())
    };
    if let Err(e) = keep() {
        crate::util::rmrf(&safe_copy).await;
        let _ = bin::purge(paths, &replaced).await;
        return Err(e.into());
    }

    let mut hold = records.hold().await;
    let file = place.file(&src.id);
    let reason = match mode {
        Mode::Hand => "同步存档前",
        Mode::Auto { backed: true } => "",
        _ => profile_backup::AUTO,
    };
    // 成组的文件先写，存档最后写：中间断电的话，存档还是旧的，下次会重新同步
    let mut wrote = false;
    let work = async {
        bin::copy_extras(&desk.places[src.place].user(), &place.user(), &src.id)?;
        let backup = profile_backup::replace(paths, place.end, &place.root, &name, dst.map(|d| d.stamp), &data, reason).await?;
        wrote = true;
        if std::fs::read(&file)? != data {
            return Err(AppError::new("写进去的内容核对不上"));
        }
        Ok((backup, saves::stamp(&file)?))
    }
    .await;
    let backup = match work {
        Ok((backup, stamp)) => {
            undo.wrote = stamp;
            backup
        }
        Err(e) => {
            let back = if wrote { put_back(&safe_copy, &place, &src.id, undo.had) } else { bin::mirror_extras(&safe_copy, &place.user(), &src.id) };
            let error = match back {
                Ok(()) => {
                    let _ = bin::purge(paths, &replaced).await;
                    crate::util::rmrf(&safe_copy).await;
                    if wrote { format!("{}，已换回原来的存档", e.error) } else { e.error }
                }
                Err(b) => {
                    // 这里可能有唯一完整的一份，挪开，免得以后被当成临时文件清掉
                    let aside = paths.data_dir.join(format!("save-undo-failed-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
                    let at = if std::fs::rename(&safe_copy, &aside).is_ok() { aside } else { safe_copy };
                    format!("{}，原来的存档也没能完全换回（{b}）。同步前的一份在 {}", e.error, at.display())
                }
            };
            return Err(AppError { status: e.status, ..AppError::new(error) });
        }
    };

    // 到这里已经同步好了，后面出的错只提醒
    let mut warn = Vec::new();
    let mut soft = |what: &str, e: String| {
        crate::applog::warn("saves", format!("{what}：{e}"));
        warn.push(format!("{what}：{e}"));
    };
    let from_record = record_file(paths, desk.places[src.place].record_end(), &src.id);
    // 那边原来的进度是这份的一部分，它单独记下的对局也留着；是另一份进度时整个换掉，原来的在回收站里
    let join = safe && state != "broken" && !is("guess");
    if let Err(e) = hold.carry(paths, &src.id, &from_record, place.record_end(), &file, join) {
        soft("存档已经同步，但对局记录没能一起带过去", e.to_string());
    }
    drop(hold);

    let (from_key, to_key) = (desk.places[src.place].key.clone(), place.key.clone());
    if dst.is_some_and(Found::usable) {
        desk.renew(to_index, &id);
    }
    if let Some(line) = desk.ledger.saves.get_mut(&id.to_lowercase()) {
        ver::synced(line, &from_key, &to_key, &written.print);
        desk.dirty = true;
    }
    let list = saves::keep_removed(paths, backup.as_ref(), &src.id, fixed.as_ref().map_or(&[][..], |f| &f.done.removed)).await;
    let moved = if cross && hand {
        saves::remember_move(paths, &place.root, &src.id, &desk.places[src.place].root, profile, desk.versions[place.end], undo.wrote.1).await
    } else {
        saves::drop_move(paths, &place.root, &src.id).await
    };
    if let Err(e) = moved {
        soft("存档已经同步，但换算前的数字没能记下", e.error);
    }
    let mut renamed = Value::Null;
    if let Some(twin) = twin {
        let login = free_login(&found, to_index, &twin.login);
        match settle_twin(paths, records, desk, &found, twin, &how, Some(&safe_copy)).await {
            Ok(done) => {
                if done.key.is_empty() {
                    renamed = json!({ "nickname": twin.summary.nickname, "raids": twin.play.raids, "login": login });
                }
                undo.same = Some(done);
            }
            Err(e) => soft("存档已经同步，但同名的那个没能处理", e.error),
        }
    }
    let saved = match serde_json::to_value(&undo) {
        Ok(v) => crate::util::write_json(safe_copy.join("undo.json"), &v).await,
        Err(e) => Err(e.into()),
    };
    let last = undo_dir(paths, &src.id);
    crate::util::rmrf(&last).await;
    if let Err(e) = saved.and_then(|()| Ok(std::fs::rename(&safe_copy, &last)?)) {
        soft("存档已经同步，但不能一键换回，同步前的一份在回收站或备份里", e.error);
    }
    if hand {
        // 选过一次以后都照做；这次没有要移出的，就不再记着
        let picked: Vec<String> = body.get("out").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
        if out.is_empty() { desk.ledger.out.remove(&key); } else { desk.ledger.out.insert(key, picked); }
        // 用户动手选的，就是要一起用的
        desk.ledger.mine.insert(id.to_lowercase());
    }
    if from != PAST && hand {
        desk.leave_past(paths, &id).await;
    }
    // 移出模组物品时寄回普通物品的那封信是刚写的，也算两边都知道
    desk.ledger.mail.insert(id.to_lowercase(), src.mail.union(&written.mail).cloned().collect());
    desk.ledger.last.insert(id.to_lowercase(), Last { at: crate::util::now_iso(), auto: !hand });
    desk.settled(&id, !matches!(mode, Mode::Auto { .. }));
    let done = json!({
        "ok": true, "auto": !desk.ledger.off.contains_key(&id.to_lowercase()), "less": fewer, "from": from, "to": to, "no": desk.no(src), "nickname": src.summary.nickname, "cross": cross, "warn": warn.join("；"),
        "itemsOut": fixed.as_ref().map_or(0, |f| f.done.items_out), "mailed": fixed.as_ref().map_or(0, |f| f.done.mailed), "list": list,
        "replaced": replaced, "backup": saves::backup_id(backup.as_ref()), "renamed": renamed,
    });
    desk.finish(paths).await;
    Ok(done)
}

/// 用同步前留的那份换回去。先换存档本身，成组的文件有的换不了也不影响它
fn put_back(from: &Path, place: &Place, id: &str, had: bool) -> std::io::Result<()> {
    let (old, file) = (from.join(format!("{id}.json")), place.file(id));
    let save = match had {
        true => bin::copy_file(&old, &file),
        false if file.exists() => std::fs::remove_file(&file),
        false => Ok(()),
    };
    save.and(bin::mirror_extras(from, &place.user(), id))
}

/// 换回同步前的样子。body 为 { id, end? }，`end` 是要换回的那次同步写到了哪一端。只能撤销最近一次，而且之后存档没有再变过。
pub async fn unsync(paths: &Paths, records: &Records, body: &Value) -> AppResult<Value> {
    let config = load_config(paths).await;
    let mut desk = Desk::open(paths, &config).await?;
    let id = Some(text(body, "id")).filter(|id| sf::is_id(id)).ok_or_else(|| AppError::new("存档编号不对"))?;
    let from = undo_dir(paths, id);
    let undo = read_undo(paths, id).ok_or_else(|| AppError::new("没有可以换回的同步"))?;
    if !matches!(text(body, "end"), "") && text(body, "end") != undo.end {
        return Err(AppError::new("那次同步以后又自动同步过另一端，不能直接换回了。同步前的一份在「备份」或回收站里"));
    }
    desk.ready().await?;
    let (index, place) = target(&desk, &undo.end)?;
    let place = place.clone();
    let file = place.file(&undo.id);
    // 上一次换到一半的，可以接着换
    let half = if undo.had { std::fs::read(&file).ok() == std::fs::read(from.join(format!("{}.json", undo.id))).ok() } else { !file.exists() };
    if win_key(&place.root.to_string_lossy()) != win_key(&undo.root) || (!half && saves::stamp(&file).ok() != Some(undo.wrote)) {
        return Err(AppError::new("同步以后这个存档又变过，不能直接换回。同步前的一份在「备份」里"));
    }
    // 换掉的这份别处已经没有了（比如另一端后来删掉了），先放进回收站
    let found = desk.scan(id).await?;
    let mut spare = String::new();
    if let Some(now) = at(&desk, &found, id, &undo.end).filter(|f| f.usable() && !half) {
        if !desk.elsewhere(index, id, &now.print).await {
            spare = shelve(paths, &desk, now, "rep").await?;
        }
        desk.renew(index, id);
    }
    let mut hold = records.hold().await;
    if let Err(e) = put_back(&from, &place, &undo.id, undo.had) {
        // 存档本身没换掉才不用留；已经换掉的话，回收站里那份就是唯一的一份了
        if saves::stamp(&file).ok() == Some(undo.wrote) {
            let _ = bin::purge(paths, &spare).await;
        }
        return Err(AppError::new(format!("没能完全换回：{e}。关掉正在使用这些文件的程序再试一次；同步前的一份在 {}", from.display())));
    }
    let record = record_file(paths, place.record_end(), &undo.id);
    let back = if undo.record { bin::copy_file(&from.join("record.json"), &record) } else { std::fs::remove_file(&record) };
    if let Err(e) = back.or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }) {
        crate::applog::warn("saves", format!("对局记录没能换回：{e}"));
    }
    hold.forget(&file);
    drop(hold);
    if let Err(e) = saves::drop_move(paths, &place.root, &undo.id).await {
        crate::applog::warn("saves", format!("存档搬移记录没能清掉：{}", e.error));
    }

    let mut warn = String::new();
    if let Some(same) = &undo.same {
        if let Err(e) = twin_back(paths, records, &from, &place, same).await {
            warn = format!("存档已经换回，但同名的那个没能换回：{}", e.error);
        } else if let Some(track) = &same.track {
            ver::put(desk.ledger.saves.entry(same.id.to_lowercase()).or_default(), &place.key, track.clone());
        }
    }
    if !undo.replaced.is_empty() {
        // 已经换回去了，回收站里那份不用再留
        let _ = bin::purge(paths, &undo.replaced).await;
    }
    match undo.track {
        Some(track) => ver::put(desk.ledger.saves.entry(undo.id.to_lowercase()).or_default(), &place.key, track),
        None => desk.drop_track(index, &undo.id),
    }
    desk.dirty = true;
    if warn.is_empty() {
        crate::util::rmrf(&from).await;
    }
    // 不然马上又会自动同步过去
    desk.stop(&undo.id, "undo");
    desk.finish(paths).await;
    Ok(json!({ "ok": true, "id": undo.id, "end": undo.end, "warn": warn }))
}

async fn twin_back(paths: &Paths, records: &Records, from: &Path, place: &Place, same: &SameUndo) -> AppResult<()> {
    let there = place.file(&same.id);
    if !same.key.is_empty() {
        let (dir, old, _) = bin::find(paths, &same.key)?;
        if !there.exists() {
            bin::copy_file(&old, &there)?;
            bin::copy_extras(&dir, &place.user(), &same.id)?;
            let record = bin::record(&dir);
            if record.is_file() {
                records.hold().await.carry(paths, &same.id, &record, place.record_end(), &there, true)?;
            }
            bin::purge(paths, &same.key).await?;
        }
    } else if saves::stamp(&there).ok() == Some(same.wrote) {
        bin::copy_file(&from.join("same.json"), &there)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- 删除与恢复

/// 删除存档，先放进回收站。body 为 { id, ends: [main | headless | past] }。
/// `past` 只能删管理器自己留的副本，用户以前的 Fika 目录不去动。
pub async fn remove(paths: &Paths, records: &Records, body: &Value) -> AppResult<Value> {
    let config = load_config(paths).await;
    let mut desk = Desk::open(paths, &config).await?;
    let ready = desk.ready().await;
    let id = text(body, "id").to_string();
    let found = desk.scan(&id).await?;
    let ends: Vec<&str> = body.get("ends").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let mut list = Vec::new();
    for end in &ends {
        if *end != PAST {
            target(&desk, end)?;
        }
        let f = at(&desk, &found, &id, end).ok_or_else(|| AppError::new("那一端没有这个存档，可能已经删除了"))?;
        if f.bot {
            return Err(AppError::new(BOT));
        }
        if *end == PAST && !desk.places[f.place].kept {
            return Err(AppError::new("以前的 Fika 端只能查看，不会改动。不要了可以自己删掉那个文件夹"));
        }
        list.push(f);
    }
    if list.is_empty() {
        return Err(AppError::new("没有选要删除哪一端的"));
    }
    ready?;
    let (mut removed, mut warn) = (Vec::<Value>::new(), String::new());
    for f in list {
        let place = desk.places[f.place].clone();
        let end = place.end;
        match take_out(paths, &mut desk, f, "del").await {
            Ok((key, more)) => {
                if !place.kept {
                    drop_record(paths, records, &place, &id).await;
                }
                removed.push(json!({ "key": key, "end": end }));
                if !more.is_empty() {
                    warn = format!("存档已经删除，但{more}");
                }
            }
            Err(e) if removed.is_empty() => return Err(e),
            Err(e) => {
                warn = format!("只删掉了一端的，另一端没能删除：{}", e.error);
                break;
            }
        }
    }
    let left = desk.look("").await.unwrap_or_default().iter().any(|f| f.id.eq_ignore_ascii_case(&id));
    if left {
        // 用户不要这一端的了，不能又自动放回来。只删掉管理器留的副本，和现在的两端没有关系
        if ends.iter().any(|end| *end != PAST) {
            desk.stop(&id, "del");
        }
    } else {
        desk.forget(&id);
    }
    desk.finish(paths).await;
    Ok(json!({ "removed": removed, "warn": warn }))
}

/// 从回收站恢复。body 为 { key, end?, overwrite, same, out }。有要用户决定的事时返回 { need }，都不会悄悄覆盖：
/// exists 那边已经有同一个存档；mods 换到另一端，那边缺模组；same 有同名的。
/// 刚删掉又撤销时 body 为 { list: [{ key, end? }] }：一次全部放回，变回删除以前的样子，中间不会插进自动同步。
pub async fn restore(paths: &Paths, records: &Records, body: &Value) -> AppResult<Value> {
    let config = load_config(paths).await;
    let mut desk = Desk::open(paths, &config).await?;
    desk.ready().await?;
    let Some(list) = body.get("list").and_then(Value::as_array) else { return put_in(paths, records, &mut desk, body, false).await };
    let mut warn = String::new();
    for (i, one) in list.iter().enumerate() {
        match put_in(paths, records, &mut desk, one, true).await {
            Ok(done) if done.get("need").is_none() => warn = [warn, text(&done, "warn").to_string()].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join("；"),
            Ok(_) if i == 0 => return Err(AppError::new("那边现在有别的存档，请到回收站里恢复")),
            Err(e) if i == 0 => return Err(e),
            Ok(_) => return Err(AppError::new("只放回了一端的，另一端现在有别的存档，请到回收站里恢复")),
            Err(e) => return Err(AppError { status: e.status, ..AppError::new(format!("只放回了一端的，另一端没能放回：{}", e.error)) }),
        }
    }
    Ok(json!({ "ok": true, "warn": warn }))
}

/// 把回收站里的一份放回去。`undo`：撤销刚才的删除，不是用户挑定了这一份
async fn put_in(paths: &Paths, records: &Records, desk: &mut Desk, body: &Value, undo: bool) -> AppResult<Value> {
    let key = text(body, "key").to_string();
    let (dir, file, meta) = bin::find(paths, &key)?;
    let found = desk.scan(&meta.id).await?;
    let asked = match text(body, "end") { "" => meta.end.as_str(), end => end };
    let (index, place) = target(desk, asked).or_else(|_| target(desk, &desk.active))?;
    let place = place.clone();
    let pairs = desk.pairs(place.end, &meta.id, &found);
    let mut data = std::fs::read(&file)?;
    // 读不出来的坏存档也能原样放回去
    let parsed = saves::parse(&data).map_err(|e| AppError::new(e.to_string()));
    let mut old = Found::new(index, &meta.id, file.clone(), (0, 0), parsed.as_ref().map_err(Clone::clone));
    if old.bad.is_none() && desk.newer(&old, place.end) {
        return Err(AppError::new(saves::stop_text("newer")));
    }
    let there = at(desk, &found, &meta.id, place.end);
    if there.is_some_and(|t| t.bot) {
        return Err(AppError::new(BOT));
    }
    if let Some(t) = there.filter(|_| body.get("overwrite").and_then(Value::as_bool) != Some(true)) {
        return need("exists", json!({ "end": place.end, "level": t.summary.level, "raids": t.play.raids, "no": desk.no(t) }));
    }
    // 换到另一端、或者那边已经升级过：先看那边的服务端读不读得了
    let series = desk.versions.get(place.end).map(|v| [v[0], v[1]]);
    let away = place.end != meta.end || series != Some([old.version[0], old.version[1]]);
    let (mut fixed, mut cross) = (None, false);
    if let Some(profile) = parsed.ok().filter(|_| away) {
        old.profile = Some(profile);
        let (report, base) = examine(desk, &old, index).await?;
        if let Some(stop) = report.stop {
            return Err(AppError::new(saves::stop_text(stop)));
        }
        let (out, left) = saves::chosen(&report, body);
        if !left.is_empty() {
            return need("mods", json!({ "end": place.end, "mods": left, "out": saves::lacking(&report) }));
        }
        cross = report.json["cross"] == true;
        if let Some(profile) = old.profile.as_ref().filter(|_| !out.is_empty()) {
            let done = saves::fix_in_memory(profile, &report, &base, body)?;
            data = done.data.clone();
            fixed = Some(done);
        }
    }
    if let Some(twin) = desk.twin(&found, index, &meta.id, &old.login) {
        let name = free_login(&found, index, &old.login);
        if text(body, "same") != "ren" {
            let mut view = twin_view(desk, &found, twin);
            view["newName"] = json!(name);
            return need("same", json!({ "end": place.end, "same": view }));
        }
        let mut profile = saves::parse(&data).map_err(|e| AppError::new(e.to_string()))?;
        profile["info"]["username"] = json!(name);
        data = serde_json::to_vec(&profile)?;
    }
    let mut spare = String::new();
    if let Some(t) = there {
        spare = shelve(paths, desk, t, "rep").await?;
    }
    let mut hold = records.hold().await;
    let to = place.file(&meta.id);
    let name = format!("{}.json", meta.id);
    let backup = match profile_backup::replace(paths, place.end, &place.root, &name, there.map(|t| t.stamp), &data, "从回收站恢复前").await {
        Ok(backup) => backup,
        Err(e) => {
            // 没有换掉，回收站里不留多余的一份
            let _ = bin::purge(paths, &spare).await;
            return Err(e);
        }
    };
    let mut warn = String::new();
    if let Err(e) = bin::copy_extras(&dir, &place.user(), &meta.id) {
        warn = format!("存档已经恢复，但模组存在旁边的数据没能放回去：{e}。它还在回收站里");
    }
    let record = bin::record(&dir);
    hold.forget(&to);
    if record.is_file() || there.is_some() {
        if let Err(e) = hold.carry(paths, &meta.id, &record, place.record_end(), &to, there.is_none()) {
            crate::applog::warn("saves", format!("对局记录没能恢复：{e}"));
        }
    }
    drop(hold);
    if there.is_some_and(Found::usable) {
        desk.renew(index, &meta.id);
    }
    let line = desk.ledger.saves.entry(meta.id.to_lowercase()).or_default();
    if meta.track.trail.is_empty() {
        ver::swapped(line, &place.key, &old.print);
    } else {
        ver::put(line, &place.key, meta.track.clone());
    }
    desk.dirty = true;
    let moved = match old.profile.as_ref().filter(|_| cross) {
        Some(p) => saves::remember_move(paths, &place.root, &meta.id, &dir, p, desk.versions[place.end], saves::stamp(&to).map_or(0, |s| s.1)).await,
        None => saves::drop_move(paths, &place.root, &meta.id).await,
    };
    if let Err(e) = moved {
        crate::applog::warn("saves", format!("存档搬移记录没能更新：{}", e.error));
    }
    if let Some(f) = &fixed {
        saves::keep_removed(paths, backup.as_ref(), &meta.id, &f.done.removed).await;
    }
    // 移出过东西、或者没放全的，回收站里那份更完整，留着
    let kept = fixed.is_some() || !warn.is_empty();
    if !kept {
        if let Err(e) = bin::purge(paths, &key).await {
            crate::applog::warn("saves", e.error);
        }
    }
    let done = json!({ "ok": true, "followed": null, "id": meta.id, "end": place.end, "kept": kept, "itemsOut": fixed.map_or(0, |f| f.done.items_out), "cross": cross, "warn": warn });
    if undo {
        desk.back_again(&meta.id);
        desk.finish(paths).await;
        return Ok(done);
    }
    desk.finish(paths).await;
    desk.back_again(&meta.id);
    desk.leave_past(paths, &meta.id).await;
    let followed = desk.follow(paths, records, place.end, After { ids: vec![meta.id.to_lowercase()], pairs: &pairs, swapped: true, ..After::default() }).await;
    let mut done = done;
    done["followed"] = followed;
    Ok(done)
}

/// 彻底删除回收站里的一份。body 为 { key }。
pub async fn purge(paths: &Paths, body: &Value) -> AppResult<Value> {
    let _guard = LOCK.lock().await;
    bin::purge(paths, text(body, "key")).await?;
    Ok(json!({ "ok": true }))
}

// ---------------------------------------------------------------- 给别的操作用的

/// 用一份备份覆盖某一端现在的存档。`only`：只恢复这一个文件，空的时候恢复全部
pub async fn restore_backup(paths: &Paths, records: &Records, config: &Config, end: &Project, id: &str, only: &str) -> AppResult<Value> {
    let touch = Touch::begin(paths, config, &end.id, only.trim_end_matches(".json")).await?;
    let root = Path::new(&end.path);
    let mut hold = records.hold().await;
    let mut done = profile_backup::restore(paths, &end.id, root, id, only).await;
    // 失败时也可能已经恢复了一部分
    for entry in saves::source_dir(root).and_then(|d| d.read_dir().ok()).into_iter().flatten().flatten() {
        hold.forget(&entry.path());
    }
    drop(hold);
    let followed = touch.swapped(paths, records).await;
    if let Ok(done) = &mut done {
        done["followed"] = followed;
    }
    done
}

/// 从别的目录带存档进来之前要不要停下来问
pub enum Bring {
    /// 有同名的，要先说怎么办
    Ask(Value),
    /// 可以写了。写完交给 [`Touch::brought`]，这期间别的存档操作要等
    Go(Box<Touch>),
}

/// 从别的目录带存档进来之前：同名的要先说怎么办，被覆盖的先放进回收站。
pub async fn before_bring(paths: &Paths, config: &Config, end: &str, id: &str, login: &str, how: &str) -> AppResult<Bring> {
    let mut desk = Desk::open(paths, config).await?;
    let ready = desk.ready().await;
    let found = desk.scan(id).await?;
    let (index, _) = target(&desk, end)?;
    if let Some(twin) = desk.twin(&found, index, id, login).filter(|_| !matches!(how, "bin" | "ren")) {
        return Ok(Bring::Ask(twin_view(&desk, &found, twin)));
    }
    let old = at(&desk, &found, id, end);
    if old.is_some_and(|f| f.bot) {
        return Err(AppError::new(BOT));
    }
    ready?;
    let mut spare = String::new();
    if let Some(old) = old.filter(|f| f.bad.is_some() || !f.play.fresh()) {
        spare = shelve(paths, &desk, old, "rep").await?;
    }
    if old.is_some_and(Found::usable) {
        desk.renew(index, id);
    }
    let mut touch = Touch::new(desk, end, id, &found);
    touch.spare = spare;
    Ok(Bring::Go(Box::new(touch)))
}

impl Desk {
    /// 改动做完了，重新看一遍再存台账。存档已经改好，这里出错只记日志
    async fn finish(&mut self, paths: &Paths) {
        match self.scan("").await {
            Ok(now) => self.close(paths, &now).await,
            Err(e) => crate::applog::warn("saves", format!("进度编号没能更新：{}", e.error)),
        }
    }
}

/// 以前的 Fika 端里这个存档在哪：（SPT 目录, 存档文件夹）
pub async fn past_place(paths: &Paths, config: &Config, id: &str) -> AppResult<(PathBuf, PathBuf)> {
    let ledger = Ledger::load(paths).await?;
    let list = places(paths, config, &ledger.past, "main").list.into_iter().filter(|p| p.end == PAST && p.file(id).is_file());
    // 几处都有时列出来的是进度最多的那份，和 [`Desk::idle_past`] 一致
    let play = |p: &Place| ledger.saves.get(&id.to_lowercase()).and_then(|l| l.get(&p.key)?.now()).map(|m| m.play.clone()).unwrap_or_default();
    let best = list.reduce(|a, b| if play(&a).rank(&play(&b)) == std::cmp::Ordering::Less { b } else { a });
    best.map(|p| (p.root, p.dir)).ok_or_else(|| AppError::new("找不到以前的 Fika 端"))
}

/// Fika 端目录要换掉或清空了，存下新设置之前先记住原来的，之后还能从那边同步过来。
/// 晚了的话，后台可能先按新设置看一遍：以为原来那边的进度没有了，该问的也不问了
pub async fn leaving(paths: &Paths, before: &Config, after: &Config) -> AppResult<()> {
    let old = before.headless_path.as_str();
    if old.is_empty() || win_key(old) == win_key(&after.headless_path) {
        return Ok(());
    }
    let _guard = LOCK.lock().await;
    let mut ledger = Ledger::load(paths).await?;
    ledger.past.retain(|p| win_key(p) != win_key(old));
    ledger.past.insert(0, old.to_string());
    ledger.past.truncate(PASTS);
    ledger.save(paths).await
}

/// Fika 端目录换掉或清空以后，按改动前的设置 `before` 把该同步的都同步好，再更新台账和副本。
/// 存下新设置之前要先调用 [`leaving`]
pub async fn switched(paths: &Paths, records: &Records, before: &Config, after: &Config) -> AppResult<()> {
    let (old, new) = (before.headless_path.as_str(), after.headless_path.as_str());
    if win_key(old) == win_key(new) {
        return Ok(());
    }
    if paused(before) {
        refresh(paths, before).await?;
    } else if let Err(e) = auto_sync(paths, records, before, true).await {
        crate::applog::warn("saves", format!("清掉 Fika 目录前没能自动同步：{}", e.error));
        refresh(paths, before).await?;
    }
    let _guard = LOCK.lock().await;
    let mut ledger = Ledger::load(paths).await?;
    ledger.past.retain(|p| win_key(p) != win_key(new));
    auto::look_again();
    ledger.save(paths).await
}

async fn refresh(paths: &Paths, config: &Config) -> AppResult<()> {
    let mut desk = Desk::open(paths, config).await?;
    let found = desk.scan("").await?;
    desk.close(paths, &found).await;
    Ok(())
}

#[cfg(all(test, windows))]
#[path = "save_sync_tests.rs"]
mod tests;
