//! 自动同步：玩完、启动之前把两端的同一个存档变成一样的，用户不用管。只有拿不准时才停下来问。
//!
//! 用途是 Headless 或 Fika 端用不了的时候，本地随时有一份最新的能接着玩；联机时又接着同一份。所以：
//! - 只管用户自己的存档（在这台电脑的游戏里登录过的），朋友放在这里的不动。
//! - 自己玩过的存档两端都留一份；不同编号的存档互不相干。
//! - 有服务端在运行就等它停；下面这些情况不替用户决定，停下来问，原因见 [`Desk::judge`]。
//! - 用户自己换回、恢复、删除过的，不会又自动改回去。

use super::*;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static REVISION: AtomicU64 = AtomicU64::new(1);
/// 用户刚做过决定，文件没变也要再看一遍
static AGAIN_NOW: AtomicBool = AtomicBool::new(false);
/// 没能同步成的，隔多久再试（秒）
const AGAIN: i64 = 300;

/// 自动同步做了什么、或者有新的事要问时加一，界面据此重新读取
pub fn revision() -> u64 {
    REVISION.load(Ordering::Relaxed)
}

/// 用户刚做过决定，或者换了目录：文件没变，后台也要再看一遍
pub(super) fn look_again() {
    AGAIN_NOW.store(true, Ordering::Relaxed);
}

/// 用户用管理器改动了一端以后，另一端怎么跟
#[derive(Default)]
pub(super) struct After<'a> {
    /// 改过的存档
    pub ids: Vec<String>,
    /// 改之前两端一样、要一起换的，见 [`Desk::pairs`]
    pub pairs: &'a [(String, String)],
    /// 整个换成了别的内容。另一端原来就不一样的话，先停掉自动同步
    pub swapped: bool,
    /// 改的可能是不算进度的内容（耐久、昵称、邮件），看着是同一版也要带过去
    pub all: bool,
    /// 移出了哪些模组的内容，另一端跟着少掉是应该的
    pub out: &'a [String],
}

/// 服务端自己的备份里有没有这个存档
fn backed(place: &Place, id: &str) -> bool {
    let dirs = std::fs::read_dir(place.dir.join("backups")).into_iter().flatten().flatten();
    dirs.map(|d| d.path().join(format!("{id}.json"))).any(|f| f.is_file())
}

fn is(link: &Value, key: &str) -> bool {
    link[key] == true
}

impl Desk {
    /// 有服务端在运行、文件还没更新时不能当真
    fn judge(&self, id: &str, found: &[Found], link: &Value) -> (&'static str, String) {
        let id = id.to_lowercase();
        if let Some(why) = self.ledger.off.get(&id) {
            return ("off", why.clone());
        }
        if !self.own(&id, found) {
            return ("off", "who".into());
        }
        let state = text(link, "state");
        let to = text(link, "to");
        let why = match state {
            "same" => return ("on", String::new()),
            // 那边以前有、现在只少了这一个，是用户自己删的
            "missing" if self.deleted(&id, to, found) => return ("off", "del".into()),
            "missing" if at(self, found, &id, text(link, "lead")).is_some_and(|f| f.play.fresh()) => return ("on", "fresh".into()),
            // 换过主端目录，这份在原来的目录里已经接着玩过了
            "missing" if is(link, "older") => return ("ask", "older".into()),
            "missing" | "ahead" if !text(link, "block").is_empty() => text(link, "block"),
            "ahead" if is(link, "mail") => "mail",
            "ahead" if is(link, "guess") => "guess",
            "ahead" if is(link, "lost") => "lost",
            "missing" | "ahead" => "",
            other => other,
        };
        if !why.is_empty() {
            return ("ask", why.to_string());
        }
        // 存档没变，停下来问的就还是那件事，服务端开着也一样
        match self.ledger.asks.get(&id).filter(|a| a.key == text(link, "key")) {
            Some(ask) => ("ask", ask.why.clone()),
            None => (if self.busy { "wait" } else { "go" }, String::new()),
        }
    }

    /// 是不是用户自己的存档。还没有登录记录、又只有这一个玩家存档时也算
    fn own(&self, id: &str, found: &[Found]) -> bool {
        let others = || found.iter().any(|f| !f.bot && !f.id.eq_ignore_ascii_case(id));
        self.ledger.mine.contains(id) || (self.ledger.mine.is_empty() && !others())
    }

    fn deleted(&self, id: &str, to: &str, found: &[Found]) -> bool {
        let Some(i) = self.places.iter().position(|p| p.end == to) else { return false };
        if !self.ledger.saves.get(id).is_some_and(|l| l.contains_key(&self.places[i].key)) {
            return false;
        }
        // 那边的玩家存档全没了：服务端自己的备份里还有它，是用户删的；连备份都没有，是重装过服务端
        found.iter().any(|f| f.place == i && !f.bot) || backed(&self.places[i], id)
    }

    /// 一个玩家存档都没有、服务端自己的备份里也没有的一端：是重装过，以前在那边的都不算用户删掉的。
    /// 要在往那边放第一份之前认出来，放了以后就看着像只少了别的几个
    fn reinstalled(&mut self, found: &[Found]) {
        for (i, place) in self.places.iter().enumerate().filter(|(_, p)| p.end != PAST) {
            if found.iter().any(|f| f.place == i && !f.bot) {
                continue;
            }
            for (id, line) in &mut self.ledger.saves {
                if line.contains_key(&place.key) && !backed(place, id) {
                    ver::vacate(line, &place.key);
                    self.dirty = true;
                }
            }
        }
    }

    /// 给界面看的：自动同步现在怎么样（go 马上就做 | wait 等服务端停 | rest 现在玩的不是这里的，
    /// 先不做 | on 开着 | off 关着 | ask 要用户决定）、
    /// 原因、能不能换回上一次同步
    pub fn more(&self, paths: &Paths, id: &str, found: &[Found], mut link: Value) -> Value {
        let (auto, why) = match self.judge(id, found, &link) {
            ("go" | "wait", why) if self.paused => ("rest", why),
            other => other,
        };
        let key = id.to_lowercase();
        let undo = read_undo(paths, id).filter(|u| at(self, found, id, &u.end).is_some_and(|f| f.stamp == u.wrote));
        if let Some(ask) = self.ledger.asks.get(&key).filter(|a| auto == "ask" && a.why == why) {
            link["detail"] = ask.detail.clone();
        }
        link["auto"] = json!(auto);
        link["why"] = json!(why);
        link["undo"] = json!(undo.map(|u| u.end));
        link["last"] = json!(self.ledger.last.get(&key));
        link
    }

    /// 停掉自动同步。用户自己关的不改成别的原因
    pub(super) fn stop(&mut self, id: &str, why: &str) {
        let id = id.to_lowercase();
        self.ledger.asks.remove(&id);
        if self.ledger.off.get(&id).is_none_or(|w| w != "user") {
            self.ledger.off.insert(id, why.to_string());
        }
        self.dirty = true;
    }

    /// 同步好了，没有要问的了。`hand`：是用户动手做的，停掉的自动同步也接着做
    pub(super) fn settled(&mut self, id: &str, hand: bool) {
        let id = id.to_lowercase();
        self.ledger.asks.remove(&id);
        self.ledger.told.remove(&id);
        if hand {
            look_again();
            if self.ledger.off.get(&id).is_some_and(|w| w != "user") {
                self.ledger.off.remove(&id);
            }
        }
        self.dirty = true;
    }

    /// 这个存档哪里都没有了，没有要问的了。用户自己关的自动同步、选过移出哪些模组都留着，可能马上又恢复
    pub(super) fn forget(&mut self, id: &str) {
        let id = id.to_lowercase();
        let all = &mut self.ledger;
        if all.off.get(&id).is_some_and(|w| w != "user") {
            all.off.remove(&id);
        }
        all.asks.remove(&id);
        all.told.remove(&id);
        self.dirty = true;
    }

    /// 删掉的又从回收站放回来了
    pub(super) fn back_again(&mut self, id: &str) {
        let id = id.to_lowercase();
        if self.ledger.off.get(&id).is_some_and(|w| w == "del") {
            self.ledger.off.remove(&id);
            self.dirty = true;
        }
    }

    /// 有一端回到了旧的一份，另一端还在。两边不一样就先停下，免得马上又被新的盖掉
    pub(super) fn went_back(&mut self, id: &str, found: &[Found]) {
        let link = self.link(id, found);
        if link.is_some_and(|l| !matches!(text(&l, "state"), "same" | "missing")) && !self.ledger.off.contains_key(&id.to_lowercase()) {
            self.stop(id, "back");
        }
    }

    /// 删掉过一端的，那一端又有了（恢复备份、自己放回来），不再算删掉了。两边不一样就先停下
    pub(super) fn undelete(&mut self, found: &[Found]) {
        let both = |id: &str| found.iter().filter(|f| f.usable() && f.id.eq_ignore_ascii_case(id) && self.places[f.place].end != PAST).count() > 1;
        let back: Vec<String> = self.ledger.off.iter().filter(|(id, why)| *why == "del" && both(id)).map(|(id, _)| id.clone()).collect();
        for id in back {
            self.ledger.off.remove(&id);
            self.dirty = true;
            self.went_back(&id, found);
        }
    }

    /// 用户挑定了现在这一份，以前的 Fika 端那份不用再提。管理器留的副本可能是最后一份，先放进回收站
    pub(super) async fn leave_past(&mut self, paths: &Paths, id: &str) {
        for f in self.look("").await.unwrap_or_default().iter().filter(|f| f.usable() && f.id.eq_ignore_ascii_case(id)) {
            if self.places[f.place].end != PAST {
                continue;
            }
            if self.places[f.place].kept && !self.elsewhere(f.place, id, &f.print).await {
                if let Err(e) = take_out(paths, self, f, "rep").await {
                    crate::applog::warn("saves", format!("以前 Fika 端的副本没能放进回收站：{}", e.error));
                    continue;
                }
            }
            self.ledger.leave(id, &f.print);
            self.dirty = true;
        }
    }

    /// 用户要改动 `end` 这一端的 `id`（空的是全部）。改之前两端一样、自动同步又开着的，改完另一端也要跟上：（存档编号, 另一端）
    pub(super) fn pairs(&self, end: &str, id: &str, found: &[Found]) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for f in found.iter().filter(|f| self.places[f.place].end == end && (id.is_empty() || f.id.eq_ignore_ascii_case(id))) {
            let Some(link) = self.link(&f.id, found) else { continue };
            let other = [text(&link, "lead"), text(&link, "to")].into_iter().find(|e| *e != end && *e != PAST);
            if let Some(other) = other.filter(|_| text(&link, "state") == "same" && self.judge(&f.id, found, &link).0 == "on") {
                out.push((f.id.to_lowercase(), other.to_string()));
            }
        }
        out
    }

    /// `end` 这一端改好了，让另一端也变成一样的。做不到的停掉自动同步，不能反过来把用户的改动盖掉。
    /// 返回另一端跟上了没有：{ to, ok, same }，没有要跟的是 null。`same`：没跟上，但进度还是一样的
    pub(super) async fn follow(&mut self, paths: &Paths, records: &Records, end: &str, after: After<'_>) -> Value {
        let mut out = Value::Null;
        let Ok(found) = self.scan("").await else { return out };
        let mut ids: Vec<String> = found.iter().filter(|f| self.places[f.place].end == end && f.usable()).map(|f| f.id.to_lowercase()).collect();
        ids.retain(|x| after.ids.iter().any(|id| id.eq_ignore_ascii_case(x)));
        for id in ids {
            let link = self.link(&id, &found).unwrap_or_default();
            let same = text(&link, "state") == "same";
            if matches!(text(&link, "state"), "" | "missing") || (same && !after.all) {
                continue;
            }
            let Some((_, to)) = after.pairs.iter().find(|(x, _)| *x == id) else {
                if after.swapped {
                    self.went_back(&id, &found);
                }
                continue;
            };
            let mut tell = |ok: bool| out = json!({ "to": to, "ok": ok && out["ok"] != false, "same": !ok && same && out["same"] != false });
            let body = json!({ "id": id, "from": end, "to": to, "confirm": true, "gone": after.out });
            let why = match copy_over(paths, records, self, &body, Mode::Follow).await {
                Ok(done) if done["ok"] == true => {
                    crate::applog::info("saves", format!("存档 {} 在一端改过，另一端也换成了一样的", text(&done, "nickname")));
                    tell(true);
                    continue;
                }
                Ok(done) => format!("要先处理：{}", text(&done, "need")),
                Err(e) => e.error,
            };
            tell(false);
            crate::applog::warn("saves", format!("存档 {id} 在一端改过，另一端没能跟上（{why}）"));
            // 还是同一版的，以后照常同步
            if !same {
                self.stop(&id, "back");
            }
        }
        let found = self.scan("").await.unwrap_or_default();
        if self.busy {
            // 另一端的服务端开着：它停下以后不能把刚改的盖掉，所以现在就要存下来
            if let Err(e) = self.ledger.save(paths).await {
                crate::applog::warn("saves", format!("进度编号没能存下：{}", e.error));
            }
        }
        self.close(paths, &found).await;
        out
    }

    /// 记住在这台电脑的游戏里登录过的存档
    async fn learn(&mut self, game: &str) {
        if game.is_empty() {
            return;
        }
        let (key, root) = (win_key(game), PathBuf::from(game));
        let since = self.ledger.logs.get(&key).copied().unwrap_or(0);
        let Ok((ids, newest)) = saves::blocking(move || Ok(owner::logins(&root, since))).await else { return };
        let before = self.ledger.mine.len();
        self.ledger.mine.extend(ids);
        self.dirty |= before != self.ledger.mine.len() || newest != since;
        self.ledger.logs.insert(key, newest);
    }
}

/// 把能同步的都同步好。返回 { busy, retry, did: [做好的], asks: [要用户决定的], news: [还没提醒过的] }。
/// `force`：刚才没成的也再试一次
pub async fn run(paths: &Paths, records: &Records, config: &Config, force: bool) -> AppResult<Value> {
    if paused(config) {
        return Ok(json!({ "busy": false, "retry": false, "did": [], "asks": [], "news": [] }));
    }
    let mut desk = Desk::open(paths, config).await?;
    desk.learn(&config.main_path).await;
    let mut found = desk.scan("").await?;
    if desk.busy {
        return Ok(json!({ "busy": true, "retry": true, "did": [], "asks": [], "news": [] }));
    }
    let mut ids: Vec<String> = Vec::new();
    for f in found.iter().filter(|f| !f.bot && !f.odd) {
        let id = f.id.to_lowercase();
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    desk.reinstalled(&found);
    let now = chrono::Utc::now().timestamp();
    let mut retry = found.iter().any(|f| f.locked);
    let (mut did, mut asks, mut news) = (Vec::new(), Vec::new(), Vec::new());
    let mut backed: HashSet<String> = HashSet::new();
    let before = desk.ledger.asks.clone();
    for id in &ids {
        let old = desk.ledger.asks.get(id).cloned();
        if let Some(ask) = &old {
            // 上次停下来问的，情况可能变了（比如装上了缺的模组），重新看一遍；刚失败的先等等
            if ask.why == "fail" && !force && now - ask.at < AGAIN && desk.link(id, &found).is_some_and(|l| text(&l, "key") == ask.key) {
                retry = true;
            } else {
                desk.ledger.asks.remove(id);
            }
        }
        // 三处都有时，先从以前的 Fika 端接过来，再同步现在的两端，所以可能要做两次
        for _ in 0..3 {
            let Some(link) = desk.link(id, &found) else { break };
            if desk.judge(id, &found, &link).0 != "go" {
                break;
            }
            let (to, key) = (text(&link, "to").to_string(), text(&link, "key").to_string());
            let mode = Mode::Auto { backed: backed.contains(&to) };
            let ask = |why: &str, detail: Value| Ask { key: key.clone(), why: why.into(), detail, at: now };
            match copy_over(paths, records, &mut desk, &json!({ "id": id }), mode).await {
                Ok(done) if done["ok"] == true => {
                    backed.insert(to.clone());
                    crate::applog::info("saves", format!("已自动把存档 {} 同步到{}，进度编号 {}", text(&done, "nickname"), end_name(&to), done["no"]));
                    if done["same"] != true {
                        did.push(json!({ "id": id, "nickname": done["nickname"], "from": done["from"], "to": to, "no": done["no"], "warn": done["warn"] }));
                    }
                }
                Ok(done) if text(&done, "need") == "changed" => retry = true,
                Ok(done) => {
                    let why = text(&done, "need").to_string();
                    desk.ledger.asks.insert(id.clone(), ask(&why, done));
                }
                Err(e) if e.locked() => retry = true,
                Err(e) => {
                    crate::applog::warn("saves", format!("没能自动同步存档 {id}：{}", e.error));
                    retry = true;
                    desk.ledger.asks.insert(id.clone(), ask("fail", json!({ "error": e.error })));
                }
            }
            desk.dirty = true;
            found = desk.scan("").await?;
        }
        // 要用户决定的：同一件事只提醒一次，解决以后再出现才又提醒
        let link = desk.link(id, &found).map(|l| desk.more(paths, id, &found, l));
        match link {
            // 版本更新、带不回来的，决定不了什么，不提醒
            Some(mut link) if link["auto"] == "ask" && !matches!(text(&link, "why"), "older" | "newer") => {
                let why = text(&link, "why").to_string();
                let name = found.iter().find(|f| f.id.eq_ignore_ascii_case(id) && f.usable()).map(|f| f.summary.nickname.clone());
                link["id"] = json!(id);
                link["nickname"] = json!(name);
                link["say"] = json!(says(&why, is(&link, "real")));
                if desk.ledger.told.get(id) != Some(&why) {
                    desk.ledger.told.insert(id.clone(), why);
                    desk.dirty = true;
                    news.push(link.clone());
                }
                asks.push(link);
            }
            Some(_) => desk.dirty |= desk.ledger.told.remove(id).is_some(),
            // 只剩一处了，比如正在换 Fika 目录，不能算解决了
            None => {}
        }
        // 只少了这一个，记下来：以后那边别的存档也没了，也不会当成重装
        if let Some(l) = desk.link(id, &found).filter(|l| text(l, "state") == "missing" && !desk.ledger.off.contains_key(id)) {
            if desk.deleted(id, text(&l, "to"), &found) {
                desk.stop(id, "del");
            }
        }
    }
    desk.dirty |= before != desk.ledger.asks;
    if !did.is_empty() || !news.is_empty() || before.keys().ne(desk.ledger.asks.keys()) {
        REVISION.fetch_add(1, Ordering::Relaxed);
    }
    desk.close(paths, &found).await;
    Ok(json!({ "busy": false, "retry": retry, "did": did, "asks": asks, "news": news }))
}

/// 提醒里怎么说，前面接角色名
fn says(why: &str, real: bool) -> &'static str {
    match why {
        "fork" if !real => "两端的物品不完全相同，要选一份接着玩",
        "fork" => "在两端都单独玩过，要选一份接着玩",
        "fail" => "没能自动同步",
        _ => "没有自动同步，要先处理一下",
    }
}

pub fn end_name(end: &str) -> &'static str {
    if end == "main" { "主端" } else { "Fika 端" }
}

/// 开关一个存档的自动同步。body 为 { id, on }。打开时不管原来是谁的，都算用户自己要用的
pub async fn follow(paths: &Paths, body: &Value) -> AppResult<Value> {
    let id = Some(text(body, "id")).filter(|id| sf::is_id(id)).ok_or_else(|| AppError::new("存档编号不对"))?.to_lowercase();
    let on = body.get("on").and_then(Value::as_bool) == Some(true);
    let _guard = LOCK.lock().await;
    let mut ledger = Ledger::load(paths).await?;
    ledger.asks.remove(&id);
    ledger.told.remove(&id);
    if on {
        ledger.off.remove(&id);
        // 在启动器或文件夹里删掉过一端的，现在又要了：不再算删掉的，会放回去
        if let Some(line) = ledger.saves.get_mut(&id) {
            let gone = |key: &String| saves::source_dir(Path::new(key)).is_some_and(|dir| !dir.join(format!("{id}.json")).exists());
            for key in line.keys().filter(|key| gone(key)).cloned().collect::<Vec<_>>() {
                ver::vacate(line, &key);
            }
        }
        ledger.mine.insert(id);
    } else {
        ledger.off.insert(id, "user".into());
    }
    ledger.save(paths).await?;
    if on {
        look_again();
    }
    Ok(json!({ "ok": true, "on": on }))
}

/// 后台每隔几秒调用一次：存档有变化、服务端也停了，就自动同步，并更新编号和副本。
/// 没变化时只看一眼文件时间。做了什么、要问什么由调用的地方去提醒用户。
pub async fn watch(paths: &Paths, records: &Records, config: &Config) -> Value {
    if paused(config) {
        return json!({});
    }
    static SEEN: Mutex<(String, i64)> = Mutex::const_new((String::new(), 0));
    let past = KNOWN_PAST.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let roots: Vec<PathBuf> = [&config.main_path, &config.headless_path].into_iter().chain(&past).filter(|r| !r.is_empty()).map(PathBuf::from).collect();
    let mut look = String::new();
    for root in &roots {
        let Some(dir) = saves::source_dir(root) else { continue };
        let mut list: Vec<String> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| Some(format!("{:?}{:?}", e.file_name(), saves::stamp(&e.path()).ok()?)))
            .collect();
        list.sort();
        // 装上、卸掉模组以后，原来停下来问的可能不用问了
        let mods = dir.parent().and_then(|user| saves::stamp(&user.join("mods")).ok());
        look += &format!("{root:?}{list:?}{mods:?}");
    }
    let now = chrono::Utc::now().timestamp();
    let mut seen = SEEN.lock().await;
    let nothing = json!({});
    let still = seen.0 == look && (seen.1 == 0 || now < seen.1) && !AGAIN_NOW.load(Ordering::Relaxed);
    if still || profile_backup::any_running(&roots).await {
        return nothing;
    }
    AGAIN_NOW.store(false, Ordering::Relaxed);
    match run(paths, records, config, false).await {
        Ok(done) if is(&done, "busy") => nothing,
        Ok(done) => {
            // 被占用、没成功的，过一会儿再试
            *seen = (look, if is(&done, "retry") { now + AGAIN / 10 } else { 0 });
            done
        }
        Err(e) => {
            crate::applog::warn("saves", format!("没能自动同步存档：{}", e.error));
            *seen = (look, now + AGAIN / 10);
            nothing
        }
    }
}

/// 用户要直接改动某一端的存档（恢复备份、带入旧版、修复、AI 修改）：先看好改之前两端是不是一样，改完再决定另一端怎么办。
/// 拿着它的时候别的存档操作要等
pub struct Touch {
    desk: Desk,
    end: String,
    /// 空的是这一端的全部
    id: String,
    pairs: Vec<(String, String)>,
    /// 改之前这一端每个存档的指纹和没领的邮件附件
    was: HashMap<String, (String, BTreeSet<String>)>,
    /// 改之前先放进回收站的那份。没改成就不用留
    pub(super) spare: String,
}

impl Touch {
    pub(super) fn new(desk: Desk, end: &str, id: &str, found: &[Found]) -> Self {
        let pairs = desk.pairs(end, id, found);
        let here = found.iter().filter(|f| desk.places[f.place].end == end && f.usable());
        let was = here.map(|f| (f.id.to_lowercase(), (f.print.clone(), f.mail.clone()))).collect();
        Touch { desk, end: end.to_string(), id: id.to_string(), pairs, was, spare: String::new() }
    }

    /// 这一端现在的存档里，这次要动的那些
    async fn mine(&self) -> Vec<Found> {
        let mut found = self.desk.look("").await.unwrap_or_default();
        found.retain(|f| self.desk.places[f.place].end == self.end && f.usable() && (self.id.is_empty() || f.id.eq_ignore_ascii_case(&self.id)));
        found
    }

    pub async fn begin(paths: &Paths, config: &Config, end: &str, id: &str) -> AppResult<Self> {
        let mut desk = Desk::open(paths, config).await?;
        let found = desk.scan("").await?;
        Ok(Touch::new(desk, end, id, &found))
    }

    /// 没有改成
    pub async fn failed(self, paths: &Paths) {
        let _ = bin::purge(paths, &self.spare).await;
    }

    /// 整个换成了别的内容，不是接着玩出来的。返回另一端跟上了没有，见 [`Desk::follow`]
    pub async fn swapped(mut self, paths: &Paths, records: &Records) -> Value {
        // 另一端换下来的那份和这边原来的一样，会放进回收站，管理器留的副本不用再放一次
        if let Some(index) = self.desk.places.iter().position(|p| p.end == self.end) {
            for (id, _) in self.pairs.clone() {
                self.desk.renew(index, &id);
            }
        }
        if let Err(e) = self.desk.swapped(paths, &self.end, &self.id).await {
            crate::applog::warn("saves", format!("进度编号没能更新：{}", e.error));
            return Value::Null;
        }
        // 没成功、内容没变的不算用户挑定了
        let changed = |f: &Found| self.was.get(&f.id.to_lowercase()).is_none_or(|(print, _)| *print != f.print);
        let ids: Vec<String> = self.mine().await.iter().filter(|f| changed(f)).map(|f| f.id.to_lowercase()).collect();
        for id in &ids {
            self.desk.leave_past(paths, id).await;
        }
        self.desk.follow(paths, records, &self.end, After { ids, pairs: &self.pairs, swapped: true, ..After::default() }).await
    }

    /// 改掉的那份备份里有，管理器留的副本不用再放进回收站
    fn renew(&mut self) {
        if let Some(index) = self.desk.places.iter().position(|p| p.end == self.end) {
            self.desk.renew(index, &self.id.clone());
        }
    }

    /// 带进来以后：记下这份是换进来的，再处理同名的那个
    pub async fn brought(mut self, paths: &Paths, records: &Records, login: &str, how: &str) -> (Value, AppResult<()>) {
        let twin = async {
            let found = self.desk.look(&self.id).await?;
            let (index, _) = target(&self.desk, &self.end)?;
            match self.desk.twin(&found, index, &self.id, login) {
                Some(twin) => settle_twin(paths, records, &mut self.desk, &found, twin, how, None).await.map(|_| ()),
                None => Ok(()),
            }
        }
        .await;
        (self.swapped(paths, records).await, twin)
    }

    /// 改了里面的内容
    pub async fn edited(mut self, paths: &Paths, records: &Records) -> Value {
        self.renew();
        self.desk.follow(paths, records, &self.end, After { ids: vec![self.id.clone()], pairs: &self.pairs, all: true, ..After::default() }).await
    }

    /// 移出了这些模组的内容。另一端也没装的，那边一样要移出；装着的不动，仍算同一版，只是这边少几件
    pub async fn trimmed(mut self, paths: &Paths, records: &Records, out: &[String]) -> Value {
        self.renew();
        // 寄回普通物品的那封信是刚写的，不是另一端没收到的新邮件
        for f in self.mine().await {
            let id = f.id.to_lowercase();
            let new: Vec<String> = f.mail.iter().filter(|m| self.was.get(&id).is_some_and(|(_, old)| !old.contains(*m))).cloned().collect();
            if !new.is_empty() {
                self.desk.ledger.mail.entry(id).or_default().extend(new);
                self.desk.dirty = true;
            }
        }
        let other = match self.pairs.first() {
            Some((_, to)) => self.lacks(to, out).await,
            None => false,
        };
        if !other && !out.is_empty() {
            let index = self.desk.places.iter().position(|p| p.end == self.end);
            if let (Some(index), Ok(found)) = (index, self.desk.look("").await) {
                let key = self.desk.places[index].key.clone();
                let now = found.iter().find(|f| f.place == index && f.id.eq_ignore_ascii_case(&self.id) && f.usable());
                if let Some((f, line)) = now.and_then(|f| Some((f, self.desk.ledger.saves.get_mut(&self.id.to_lowercase())?))) {
                    ver::thinned(line, &key, &f.print);
                    self.desk.dirty = true;
                }
            }
        }
        self.desk.follow(paths, records, &self.end, After { ids: vec![self.id.clone()], pairs: &self.pairs, all: other, out, ..After::default() }).await
    }

    /// `end` 那边的服务端是不是也没装 `out` 里的全部模组
    async fn lacks(&self, end: &str, out: &[String]) -> bool {
        let Ok((index, _)) = target(&self.desk, end) else { return false };
        let Ok(found) = self.desk.look(&self.id).await else { return false };
        let Some(old) = at(&self.desk, &found, &self.id, end) else { return false };
        match examine(&self.desk, old, index).await {
            Ok((report, _)) => out.iter().all(|key| saves::absent(&report, key)),
            Err(_) => false,
        }
    }
}
