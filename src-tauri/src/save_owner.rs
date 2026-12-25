//! 分清存档归谁：玩家正在用的、放着没用的、Fika 给 Headless 客户端建的。存档页和战绩共用。
//!
//! 存档由服务端读写，游戏客户端不碰。所以：
//! - 有 Fika 端时，管理器启动的是 Fika 端的服务端，进度只存在 Fika 端；主端里同名的存档是以前留下的，
//!   两边编号相同也互不同步。
//! - 连别人的服务端时，进度存在那台电脑的 `user\profiles`，本机没有。
//! - 同一个服务端上每个玩家一个文件，都是有效存档。

use crate::config::Config;
use crate::remote::is_here;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::Value;
use std::path::Path;

/// 玩家正在用的
pub const USER: &str = "user";
/// 现在的服务端不会读它
pub const IDLE: &str = "idle";
/// Headless 客户端的
pub const BOT: &str = "bot";

/// Fika 给 Headless 客户端建的存档。现在的 Fika 认 `MemberCategory`（`IsHeadlessProfile`：等于 UnitTest，即 128）；
/// 旧版认密码；存档还没建好角色时只有账号名可看。玩家自己起名 headless_xxx 不算
pub fn is_headless(profile: &Value) -> bool {
    static NAME: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^(?:headless|dedicated)_[0-9a-f]{24}$").unwrap());
    let text = |path: &str| profile.pointer(path).and_then(Value::as_str).unwrap_or("");
    let category = profile.pointer("/characters/pmc/Info/MemberCategory");
    category.is_some_and(|c| c.as_i64() == Some(128) || c.as_str() == Some("UnitTest"))
        || matches!(text("/info/password"), "fika-headless" | "fika-dedicated")
        || NAME.is_match(text("/info/username"))
        || NAME.is_match(text("/characters/pmc/Info/Nickname"))
}

/// 打过对局或者有经验；刚建好的空角色不算
pub fn played(profile: &Value) -> bool {
    let above = |path: &str| profile.pointer(path).and_then(Value::as_f64).is_some_and(|n| n > 0.0);
    above("/characters/pmc/Info/Experience")
        || ["pmc", "scav"].iter().any(|who| above(&format!("/characters/{who}/Stats/Eft/LastSessionDate")))
}

/// `active`：现在用哪一端的服务端；`remote`：上次进游戏连的是别的电脑
pub fn role(profile: &Value, end: &str, active: &str, remote: bool) -> &'static str {
    if is_headless(profile) {
        BOT
    } else if end != active || (remote && !played(profile)) {
        IDLE
    } else {
        USER
    }
}

/// 游戏客户端最近一次成功连上服务端的情况
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Session {
    /// 服务端在别的电脑上时是它的地址，在本机时为空
    pub remote: String,
    /// 登录的存档编号，日志里没有时为空
    pub profile: String,
}

/// 现在玩的是哪个服务端：设置了连别的电脑就是那一台，否则看上次连的是谁。
/// 只当服务器的电脑上，客户端日志是 Headless 写的，和玩家无关
pub fn session(config: &Config) -> Session {
    if config.server_only {
        return Session::default();
    }
    let mut last = last_session(Path::new(&config.main_path));
    if !config.remote().is_empty() {
        last.remote = config.remote().to_string();
    }
    last
}

/// 从客户端日志（`Logs\log_*`）里看上次连的是哪个服务端、用的哪个存档
pub fn last_session(game: &Path) -> Session {
    let mut runs: Vec<_> = std::fs::read_dir(game.join("Logs"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| (e.metadata().and_then(|m| m.modified()).ok(), e.path()))
        .collect();
    runs.sort_by(|a, b| b.cmp(a));
    // 没连上服务端的那几次跳过
    runs.iter().take(8).find_map(|(_, dir)| session_in(dir)).unwrap_or_default()
}

static PICKED: Lazy<Regex> = Lazy::new(|| Regex::new(r"SelectProfile ProfileId:([0-9a-fA-F]{24})").unwrap());

fn session_in(dir: &Path) -> Option<Session> {
    static ANSWER: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"<--- Response [^\n]*?URL: https?://(\[[^\]\s]+\]|[^/:,\s]+)(:\d+)?").unwrap());
    let files = |kind: &str| -> Vec<_> {
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
        entries.filter(|p| p.file_name().is_some_and(|n| { let n = n.to_string_lossy().to_lowercase(); n.contains(kind) && n.ends_with(".log") })).collect()
    };
    let (host, port) = files("backend").iter().find_map(|f| {
        let text = head(f, 512 << 10);
        let hit = ANSWER.captures(&text)?;
        Some((hit[1].to_string(), hit.get(2).map_or(String::new(), |p| p.as_str().to_string())))
    })?;
    let profile = files("application")
        .iter()
        .find_map(|f| PICKED.captures_iter(&head(f, 16 << 20)).last().map(|c| c[1].to_lowercase()))
        .unwrap_or_default();
    Some(Session { remote: if is_here(&host) { String::new() } else { host + &port }, profile })
}

/// 在这台电脑的游戏里登录过的存档编号，这些就是用户自己的。`since`：上次看到的日志时间，返回新的
pub fn logins(game: &Path, since: i64) -> (Vec<String>, i64) {
    /// 第一次最多看这么多次游戏的日志
    const RUNS: usize = 60;
    let mut runs: Vec<_> = std::fs::read_dir(game.join("Logs"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| Some((crate::install_tx::mtime_ms(&e.metadata().ok()?), e.path())))
        // 最后一次的日志可能还在写，下次要重新看
        .filter(|(at, _)| *at >= since)
        .collect();
    runs.sort_by(|a, b| b.cmp(a));
    let newest = runs.first().map_or(since, |(at, _)| *at);
    let ids = runs.iter().take(RUNS).flat_map(|(_, dir)| {
        let logs = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
        let logs = logs.filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().ends_with("application.log")));
        logs.flat_map(|f| PICKED.captures_iter(&head(&f, 4 << 20)).map(|c| c[1].to_lowercase()).collect::<Vec<_>>()).collect::<Vec<_>>()
    });
    let mut ids: Vec<String> = ids.collect();
    ids.sort_unstable();
    ids.dedup();
    (ids, newest)
}

fn head(file: &Path, max: u64) -> String {
    use std::io::Read;
    let mut bytes = Vec::new();
    if let Ok(f) = std::fs::File::open(file) {
        let _ = f.take(max).read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::net::UdpSocket;

    fn save(name: &str, category: i64, exp: i64) -> Value {
        json!({ "info": { "username": name }, "characters": { "pmc": { "Info": { "Nickname": name, "MemberCategory": category, "Experience": exp } } } })
    }

    #[test]
    fn tells_headless_saves_from_players() {
        let id = "6a0000000000000000000b02";
        assert!(is_headless(&save(&format!("headless_{id}"), 128, 0)));
        assert!(is_headless(&save("改过名字", 128, 0)), "Fika 只认这个类别");
        assert!(is_headless(&json!({ "info": { "username": format!("headless_{id}") }, "characters": {} })), "还没建好角色");
        assert!(is_headless(&json!({ "info": { "username": "x", "password": "fika-dedicated" } })), "旧版 Fika");
        assert!(!is_headless(&save("headless_hunter", 0, 5)), "玩家自己起的名字");
        assert!(!is_headless(&save("someone", 1026, 5)), "Unheard 版的类别是 1026");
    }

    #[test]
    fn only_the_end_in_use_counts() {
        let (old, new, bot) = (save("a", 1026, 900), save("a", 1026, 0), save("x", 128, 0));
        assert_eq!(role(&new, "headless", "headless", false), USER);
        assert_eq!(role(&old, "main", "headless", false), IDLE);
        assert_eq!(role(&old, "main", "main", false), USER, "没有 Fika 端");
        assert_eq!(role(&bot, "main", "main", false), BOT, "Headless 和主端用同一个服务端");
        assert_eq!(role(&new, "main", "main", true), IDLE, "在别人的服务端上玩，本机这个没打过");
        assert_eq!(role(&old, "main", "main", true), USER, "本机也玩过，不能藏起来");
    }

    #[test]
    fn reads_which_server_the_game_last_reached() {
        let root = std::env::temp_dir().join(format!("spt-owner-{}", crate::util::uid()));
        let log = |run: &str, name: &str, text: &str| {
            let dir = root.join("Logs").join(run);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(name), text).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(30));
        };
        assert_eq!(last_session(&root), Session::default(), "没有日志");
        let ask = |to: &str| format!("backend|---> Request HTTPS, id [1]: URL: https://{to}/client/game/mode, crc: .\n");
        let answer = |to: &str| format!("{}backend|<--- Response HTTPS, id [1]: URL: https://{to}/client/game/mode, crc: .\n", ask(to));
        log("log_1", "a_backend.log", &answer("203.0.113.7:6969"));
        log("log_1", "a application.log", "SelectProfile ProfileId:6A0000000000000000000A01 AccountId:1\n");
        let far = Session { remote: "203.0.113.7:6969".into(), profile: "6a0000000000000000000a01".into() };
        assert_eq!(last_session(&root), far);
        // 设置里写明连哪台的，以设置为准；服务器电脑上不看这些日志
        let mut config = Config { main_path: root.to_string_lossy().to_string(), remote_address: "10.0.0.2:6969".into(), ..Default::default() };
        assert_eq!(session(&config), far);
        config.remote_server = true;
        assert_eq!(session(&config).remote, "10.0.0.2:6969");
        config.server_only = true;
        assert_eq!(session(&config), Session::default());
        log("log_2", "b_backend.log", &ask("127.0.0.1:6969"));
        assert_eq!(last_session(&root), far, "没连上的不算");
        log("log_3", "c backend.log", &answer("127.0.0.1:6969"));
        assert_eq!(last_session(&root), Session::default());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn own_addresses_are_not_remote() {
        assert!(is_here("127.0.0.1") && is_here("[::1]") && is_here("localhost") && is_here("0.0.0.0"));
        assert!(!is_here("203.0.113.7") && !is_here("play.example.com"));
        // 能联网的电脑上，局域网地址也算本机
        if let Ok(a) = UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("203.0.113.7:9").and_then(|()| s.local_addr())) {
            assert!(is_here(&a.ip().to_string()));
        }
    }
}
