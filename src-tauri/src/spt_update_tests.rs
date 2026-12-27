//! 用临时目录里的假 SPT 检查：写哪些文件、出错还原、退回、中途退出。

use super::*;
use crate::install_tx::tests::{put, snapshot};

struct Env {
    base: PathBuf,
    paths: Paths,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn deps(version: &str) -> Vec<u8> {
    format!(r#"{{"libraries":{{"SPT.Server/{version}-RELEASE+abc.20260905":{{}}}}}}"#).into_bytes()
}

fn checks(files: &[(&str, &[u8])]) -> Vec<u8> {
    let list: Vec<Value> = files.iter().map(|(p, d)| json!({ "Path": p, "Hash": hash_of(d) })).collect();
    base64::engine::general_purpose::STANDARD.encode(serde_json::to_vec(&list).unwrap()).into_bytes()
}

const HTTP_OLD: &str = "{\n  \"ip\": \"127.0.0.1\",\n  \"port\": 6969,\n  \"backendIp\": \"127.0.0.1\",\n  \"backendPort\": 6969,\n  \"logRequests\": true\n}\n";
const HTTP_NEW: &str = "{\n  \"ip\": \"127.0.0.1\",\n  \"port\": 6969,\n  \"backendIp\": \"127.0.0.1\",\n  \"backendPort\": 6969,\n  \"logRequests\": true,\n  \"trustedProxies\": []\n}\n";
const CORE: &str = r#"{"compatibleTarkovVersion":"0.16.9.40743"}"#;

fn data(root: &Path, http: &str, bot: &[u8]) {
    let d = r"SPT_Runtime\SPT_Data";
    put(root, &format!(r"{d}\configs\http.json"), http.as_bytes());
    put(root, &format!(r"{d}\configs\bot.json"), bot);
    put(root, &format!(r"{d}\configs\core.json"), CORE.as_bytes());
    put(
        root,
        &format!(r"{d}\checks.dat"),
        &checks(&[("configs/http.json", http.as_bytes()), ("configs/bot.json", bot), ("configs/core.json", CORE.as_bytes())]),
    );
}

impl Env {
    fn new(tag: &str) -> Self {
        let base = std::env::temp_dir().join(format!("spt-up-{tag}-{}", uid()));
        let env = Self { paths: Paths::new(base.join("app"), base.join("data")), base };
        for p in [&env.paths.temp_root, &env.paths.manifest_root, &env.paths.transaction_root] {
            std::fs::create_dir_all(p).unwrap();
        }
        for name in ["main", "fika"] {
            env.old(name);
        }
        let pkg = env.dir("pkg");
        put(&pkg, r"SPT_Runtime\SPT.Server.exe", b"server 7");
        put(&pkg, r"SPT_Runtime\SPT.Server.deps.json", &deps("4.1.7"));
        put(&pkg, r"SPT_Runtime\same.dll", b"same");
        put(&pkg, r"SPT_Runtime\new\added.dll", b"added");
        put(&pkg, r"BepInEx\core\BepInEx.dll", b"bep 7");
        put(&pkg, r"BepInEx\config\BepInEx.cfg", b"default");
        data(&pkg, HTTP_NEW, b"bot");
        env
    }

    fn dir(&self, name: &str) -> PathBuf {
        self.base.join(name)
    }

    fn old(&self, name: &str) {
        let root = self.dir(name);
        put(&root, r"SPT_Runtime\SPT.Server.exe", b"server 5");
        put(&root, r"SPT_Runtime\SPT.Server.deps.json", &deps("4.1.5"));
        put(&root, r"SPT_Runtime\same.dll", b"same");
        put(&root, r"SPT_Runtime\user\mods\Demo\demo.dll", b"mod");
        put(&root, r"SPT_Runtime\user\profiles\0123456789abcdef01234567.json", b"{\"info\":{}}");
        put(&root, r"BepInEx\core\BepInEx.dll", b"bep 5");
        put(&root, r"BepInEx\config\BepInEx.cfg", b"mine");
        put(&root, r"BepInEx\plugins\Demo.dll", b"plugin");
        data(&root, HTTP_OLD, b"bot");
    }

    fn config(&self, fika: bool) -> Config {
        Config {
            main_path: self.dir("main").to_string_lossy().to_string(),
            headless_path: if fika { self.dir("fika").to_string_lossy().to_string() } else { String::new() },
            ..Default::default()
        }
    }

    /// 从比较开始走完更新，跳过下载和解压
    async fn update(&self, fika: bool) -> AppResult<Backup> {
        let config = self.config(fika);
        let zip = self.dir("pkg.zip");
        pack(&self.dir("pkg"), &zip);
        let job = Job { paths: &self.paths, config: &config, version: "4.1.7", file: "" };
        let list = ends(&config, "4.1.7").await?;
        let temp = self.paths.temp_root.join(uid());
        write(&job, &list, &zip, &temp, &|_| {}).await.map(|(b, _, _)| b)
    }

    fn read(&self, dir: &str, rel: &str) -> String {
        String::from_utf8(std::fs::read(self.dir(dir).join(rel)).unwrap_or_default()).unwrap()
    }
}

fn pack(dir: &Path, zip: &Path) {
    use std::io::Write;
    let mut out = zip::ZipWriter::new(std::fs::File::create(zip).unwrap());
    for e in walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| e.file_type().is_file()) {
        let rel = crate::util::relative_string(dir, e.path()).replace('\\', "/");
        out.start_file(rel, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&std::fs::read(e.path()).unwrap()).unwrap();
    }
    out.finish().unwrap();
}

/// 更新、退回都要占同一把锁，逐个跑
static ONE: Mutex<()> = Mutex::const_new(());

#[tokio::test]
async fn updates_both_ends_and_goes_back_exactly() {
    let _one = ONE.lock().await;
    let env = Env::new("both");
    let before = [snapshot(&env.dir("main")), snapshot(&env.dir("fika"))];
    let backup = env.update(true).await.unwrap();
    for end in ["main", "fika"] {
        assert_eq!(env.read(end, r"SPT_Runtime\SPT.Server.exe"), "server 7");
        assert_eq!(env.read(end, r"SPT_Runtime\new\added.dll"), "added");
        assert_eq!(env.read(end, r"BepInEx\config\BepInEx.cfg"), "mine", "模组设置是用户的");
        assert_eq!(env.read(end, r"SPT_Runtime\user\mods\Demo\demo.dll"), "mod");
        assert_eq!(env.read(end, r"BepInEx\plugins\Demo.dll"), "plugin");
    }
    assert!(!backup.sides[0].replaced.iter().any(|r| r.contains("same.dll")), "一样的文件不重写");
    assert_eq!((backup.from.as_str(), backup.state), ("4.1.5", State::Done));
    assert_eq!(std::fs::read_dir(&env.paths.transaction_root).unwrap().count(), 0);
    let view = overview(&env.paths, &env.config(true)).await;
    assert_eq!((view["backups"][0]["can"].as_bool(), view["backups"][0]["saves"].as_bool()), (Some(true), Some(true)));

    let done = undo(&env.paths, &Records::default(), &env.config(true), &backup.id, false).await.unwrap();
    assert_eq!(done["version"], "4.1.5");
    assert_eq!([snapshot(&env.dir("main")), snapshot(&env.dir("fika"))], before);
    assert!(backups(&env.paths).await.is_empty());
}

#[tokio::test]
async fn keeps_what_the_user_changed() {
    let _one = ONE.lock().await;
    let env = Env::new("mine");
    // 新版没有改 bot.json，用户改过；http.json 两边都改过
    put(&env.dir("main"), r"SPT_Runtime\SPT_Data\configs\bot.json", b"my bot");
    let mine = HTTP_OLD.replace("\"ip\": \"127.0.0.1\"", "\"ip\": \"0.0.0.0\"").replace("\"backendPort\": 6969", "\"backendPort\": 7000");
    put(&env.dir("main"), r"SPT_Runtime\SPT_Data\configs\http.json", mine.as_bytes());
    assert_eq!(edited_configs(&env.dir("main"), "SPT_Runtime"), ["bot.json", "http.json"]);
    let backup = env.update(false).await.unwrap();
    assert_eq!(env.read("main", r"SPT_Runtime\SPT_Data\configs\bot.json"), "my bot");
    let http: Value = serde_json::from_str(&env.read("main", r"SPT_Runtime\SPT_Data\configs\http.json")).unwrap();
    assert_eq!((http["ip"].as_str(), http["backendIp"].as_str(), http["backendPort"].as_i64()), (Some("0.0.0.0"), Some("127.0.0.1"), Some(7000)));
    assert!(http["trustedProxies"].is_array(), "其余用新版的");
    assert_eq!(backup.sides.len(), 1);
}

#[test]
fn an_unknown_checksum_format_blames_nobody() {
    let env = Env::new("format");
    let list = json!([{ "Path": "configs/bot.json", "Hash": "00" }, { "Path": "configs/http.json", "Hash": "11" }]);
    let text = base64::engine::general_purpose::STANDARD.encode(list.to_string());
    put(&env.dir("main"), r"SPT_Runtime\SPT_Data\checks.dat", text.as_bytes());
    assert!(edited_configs(&env.dir("main"), "SPT_Runtime").is_empty());
}

#[tokio::test]
async fn a_locked_file_leaves_both_ends_as_they_were() {
    let _one = ONE.lock().await;
    use std::os::windows::fs::OpenOptionsExt;
    let env = Env::new("locked");
    let before = [snapshot(&env.dir("main")), snapshot(&env.dir("fika"))];
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(env.dir("fika").join(r"SPT_Runtime\SPT.Server.exe")).unwrap();
    let err = env.update(true).await.unwrap_err();
    drop(held);
    assert!(err.error.contains("已经换回 4.1.5"), "{}", err.error);
    assert_eq!([snapshot(&env.dir("main")), snapshot(&env.dir("fika"))], before);
    assert!(backups(&env.paths).await.is_empty(), "没有更新成就不留备份");
}

#[tokio::test]
async fn an_update_cut_off_halfway_is_put_back() {
    let _one = ONE.lock().await;
    let env = Env::new("cut");
    let before = [snapshot(&env.dir("main")), snapshot(&env.dir("fika"))];
    let mut backup = env.update(true).await.unwrap();
    // 主端写完、Fika 端已由事务还原时断电
    for rel in &backup.sides[1].replaced {
        std::fs::remove_file(env.dir("fika").join(rel)).unwrap();
        std::fs::copy(backup.files(&env.paths, &backup.sides[1]).join(rel), env.dir("fika").join(rel)).unwrap();
    }
    for rel in &backup.sides[1].added {
        std::fs::remove_file(env.dir("fika").join(rel)).unwrap();
    }
    let _ = std::fs::remove_dir(env.dir("fika").join(r"SPT_Runtime\new"));
    backup.state = State::Applying;
    backup.save(&env.paths).await.unwrap();
    let notices = recover(&env.paths).await;
    assert!(notices.len() == 1 && notices[0].text.contains("已经换回 4.1.5"), "{notices:?}");
    assert_eq!([snapshot(&env.dir("main")), snapshot(&env.dir("fika"))], before);
    assert!(recover(&env.paths).await.is_empty());
}

#[tokio::test]
async fn a_shared_folder_is_written_once() {
    let _one = ONE.lock().await;
    let env = Env::new("shared");
    let link = env.dir("fika").join("SPT_Runtime");
    std::fs::remove_dir_all(&link).unwrap();
    std::fs::create_dir(&link).unwrap();
    crate::instances::create_junction(&env.dir("main").join("SPT_Runtime"), &link).unwrap();
    let before = snapshot(&env.dir("main"));
    let backup = env.update(true).await.unwrap();
    assert!(backup.sides[0].replaced.iter().any(|r| r.contains("SPT.Server.exe")));
    assert!(!backup.sides[1].replaced.iter().any(|r| r.contains("SPT_Runtime")), "{:?}", backup.sides[1].replaced);
    assert!(crate::util::is_link(&link));
    undo(&env.paths, &Records::default(), &env.config(true), &backup.id, false).await.unwrap();
    assert_eq!(snapshot(&env.dir("main")), before);
}

#[tokio::test]
async fn refuses_what_cannot_be_updated_in_place() {
    let _one = ONE.lock().await;
    let env = Env::new("refuse");
    let config = env.config(true);
    let why = |r: AppResult<Vec<End>>| r.err().map(|e| e.error).unwrap_or_default();
    assert!(why(ends(&config, "5.0.0").await).contains("不是同一系列"));
    assert!(why(ends(&config, "4.1.5").await).contains("已经是"));
    assert!(why(ends(&config, "4.1.4").await).contains("更新的"));
    // 包里不是要的版本
    put(&env.dir("pkg"), r"SPT_Runtime\SPT.Server.deps.json", &deps("4.1.6"));
    let before = snapshot(&env.dir("main"));
    assert!(env.update(true).await.unwrap_err().error.contains("4.1.6"));
    assert_eq!(snapshot(&env.dir("main")), before);
}

#[tokio::test]
async fn cancelling_before_writing_changes_nothing() {
    let _one = ONE.lock().await;
    let env = Env::new("cancel");
    let before = snapshot(&env.dir("main"));
    let net = Net::new();
    assert!(cancel(&net, "4.1.7"));
    let err = env.update(true).await.unwrap_err();
    CANCEL.store(false, Ordering::SeqCst);
    assert!(err.error.contains("没有改动"), "{}", err.error);
    assert_eq!(snapshot(&env.dir("main")), before);
    let writing = Writing::begin().unwrap();
    assert!(!cancel(&net, "4.1.7"), "开始写以后不能取消");
    drop(writing);
}

#[tokio::test]
async fn switches_the_whole_set_and_back() {
    let _one = ONE.lock().await;
    let env = Env::new("sets");
    let new = env.dir("SPT-5.0.0");
    put(&new, r"SPT_Runtime\SPT.Server.exe", b"server");
    put(&new, r"SPT_Runtime\SPT.Server.deps.json", &deps("5.0.0"));
    put(&new, r"BepInEx\core\x.dll", b"x");
    let first = Config { headless_enabled: true, ..env.config(true) };
    crate::config::save_config(&env.paths, &first).await.unwrap();
    let records = Records::default();
    let got = switch(&env.paths, &records, &first, &new.to_string_lossy()).await.unwrap();
    assert_eq!((got["version"].as_str(), got["fika"].as_str()), (Some("5.0.0"), Some("")));
    let now = crate::config::load_config(&env.paths).await;
    assert!(now.headless_path.is_empty() && !now.headless_enabled);
    let view = overview(&env.paths, &now).await;
    assert_eq!((view["sets"][0]["version"].as_str(), view["sets"][0]["fikaVersion"].as_str()), (Some("4.1.5"), Some("4.1.5")));
    switch(&env.paths, &records, &now, &first.main_path).await.unwrap();
    let back = crate::config::load_config(&env.paths).await;
    assert_eq!((back.main_path, back.headless_path, back.headless_enabled), (first.main_path, first.headless_path, true));
}

#[test]
fn carries_only_the_addresses() {
    assert!(carry_network(HTTP_OLD, HTTP_NEW).is_none(), "没改过就用新的");
    let odd = HTTP_OLD.replace("\"ip\": \"127.0.0.1\"", "\"ip\": \"192.168.1.5\"");
    let out = carry_network(&odd, HTTP_NEW).unwrap();
    assert_eq!(out, HTTP_NEW.replacen("127.0.0.1", "192.168.1.5", 1));
    assert!(carry_network("坏的", HTTP_NEW).is_none());
}

/// 用真实的发布包更新真实目录的副本。`SPT_UP_PKG`：包；`SPT_UP_MAIN` / `SPT_UP_FIKA`：副本，会被改动
#[tokio::test]
#[ignore]
async fn runs_on_a_real_copy() {
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let base = std::env::temp_dir().join(format!("spt-up-real-{}", uid()));
    let paths = Paths::new(base.join("app"), base.join("data"));
    paths.ensure().await;
    let config = Config { main_path: var("SPT_UP_MAIN"), headless_path: var("SPT_UP_FIKA"), ..Default::default() };
    let version = var("SPT_UP_TO");
    let list = ends(&config, &version).await.unwrap();
    let before: Vec<_> = list.iter().map(|e| snapshot(&e.root)).collect();
    println!("改过的设置：{:?}", edited_configs(&list[0].root, list[0].base));
    let job = Job { paths: &paths, config: &config, version: &version, file: "" };
    let t = std::time::Instant::now();
    let temp = paths.temp_root.join(uid());
    let (backup, kept, edited) = write(&job, &list, Path::new(&var("SPT_UP_PKG")), &temp, &|m| println!("{:?} {m}", t.elapsed())).await.unwrap();
    println!("用时 {:?}，备份 {} 字节，保留 {kept:?}，换掉改过的 {edited:?}", t.elapsed(), backup.bytes);
    for s in &backup.sides {
        println!("{}：换 {} 个，加 {} 个", s.id, s.replaced.len(), s.added.len());
    }
    if var("SPT_UP_KEEP").is_empty() {
        undo(&paths, &Records::default(), &config, &backup.id, true).await.unwrap();
        for (end, was) in list.iter().zip(&before) {
            assert!(snapshot(&end.root) == *was, "{} 退回后和原来不一样", end.root.display());
        }
        println!("退回后和更新前一模一样");
    }
    let _ = std::fs::remove_dir_all(&base);
}
