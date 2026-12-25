//! 用临时目录搭出主端和 Fika 端，走完同步、撤销、删除、恢复和清掉 Fika 目录以后的流程。

use super::*;
use crate::saves::{list, peek};
use serde_json::Map;

#[path = "save_auto_tests.rs"]
mod auto_tests;

const SAVE: &str = "6a0000000000000000000a01";
const OTHER: &str = "6b0000000000000000000b02";
const MOD_ITEM: &str = "aaaaaaaaaaaaaaaaaaaaaaa1";
const GUN: &str = "5448bd6b4bdc2dfc2f8b4569";

struct Env {
    paths: Paths,
    root: PathBuf,
    records: Records,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn write(path: PathBuf, text: impl AsRef<[u8]>) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

impl Env {
    /// 主端 `one`，Fika 端 `two`（装着 fika-server，服务端从它启动）
    async fn new() -> Self {
        let root = std::env::temp_dir().join(format!("spt-sync-{}", crate::util::uid()));
        let env = Env { paths: Paths::new(root.clone(), root.join("data")), root, records: Records::default() };
        env.spt("one", "4.1.5");
        env.spt("two", "4.1.5");
        std::fs::create_dir_all(env.user("two").join(r"mods\fika-server")).unwrap();
        env.ends("one", "two").await;
        env
    }
    fn spt(&self, name: &str, version: &str) {
        let server = self.root.join(name).join("SPT_Runtime");
        let db = server.join(r"SPT_Data\database");
        write(server.join("SPT.Server.exe"), "");
        write(self.root.join(name).join("EscapeFromTarkov.exe"), "");
        write(server.join("SPTarkov.Server.Core.dll"), if version.starts_with('5') { "ConvertLegacyProgress DisabledModdedContentService" } else { "" });
        write(server.join(r"SPT_Data\configs\core.json"), json!({ "sptVersion": version }).to_string());
        write(server.join("SPT.Server.deps.json"), json!({ "libraries": { format!("SPTarkov.Server.Core/{version}"): {} } }).to_string());
        let items = [GUN, "55d7217a4bdc2d86028b456d", "566abbc34bdc2d92178b4576", "627a4e6b255f7527fb05a0f6"];
        write(db.join(r"templates\items.json"), json!(items.iter().map(|i| (i.to_string(), json!({}))).collect::<Map<_, _>>()).to_string());
        write(db.join(r"templates\quests.json"), "{}");
        write(db.join(r"templates\customization.json"), "{}");
        write(db.join(r"traders\54cb50c76803fa8b248b4571\base.json"), "{}");
        std::fs::create_dir_all(server.join(r"user\profiles")).unwrap();
    }
    fn config(&self, main: &str, fika: &str) -> Config {
        let at = |n: &str| if n.is_empty() { String::new() } else { self.root.join(n).to_string_lossy().to_string() };
        Config { main_path: at(main), headless_path: at(fika), headless_enabled: !fika.is_empty(), ..Config::default() }
    }
    async fn ends(&self, main: &str, fika: &str) {
        crate::config::save_config(&self.paths, &self.config(main, fika)).await.unwrap();
    }
    /// 在「联机」页清掉 Fika 目录
    async fn clear_fika(&self) {
        // 这里只看手动的流程，自动同步先关掉
        for id in [SAVE, OTHER] {
            follow(&self.paths, &json!({ "id": id, "on": false })).await.unwrap();
        }
        self.clear_fika_now().await;
    }
    /// 自动同步开着时清掉
    async fn clear_fika_now(&self) {
        self.move_fika("").await;
    }
    /// 换掉 Fika 目录，和保存设置时的顺序一样
    async fn move_fika(&self, to: &str) {
        let before = load_config(&self.paths).await;
        leaving(&self.paths, &before, &self.config("one", to)).await.unwrap();
        self.ends("one", to).await;
        switched(&self.paths, &self.records, &before, &load_config(&self.paths).await).await.unwrap();
    }
    fn user(&self, name: &str) -> PathBuf {
        self.root.join(name).join(r"SPT_Runtime\user")
    }
    fn file(&self, name: &str, id: &str) -> PathBuf {
        self.user(name).join("profiles").join(format!("{id}.json"))
    }
    fn put(&self, name: &str, id: &str, v: &Value) {
        std::fs::write(self.file(name, id), v.to_string()).unwrap();
    }
    fn get(&self, name: &str, id: &str) -> Option<Value> {
        saves::parse(&std::fs::read(self.file(name, id)).ok()?).ok()
    }
    async fn list(&self) -> Value {
        list(&self.paths, &json!({})).await.unwrap()
    }
    async fn link(&self) -> Value {
        self.list().await["links"][SAVE].clone()
    }
    /// 各端的进度编号
    async fn numbers(&self) -> BTreeMap<String, u64> {
        let all = self.list().await;
        let one = |s: &Value| Some((s["end"].as_str()?.to_string(), s["no"].as_u64()?));
        all["saves"].as_array().unwrap().iter().filter(|s| s["id"] == SAVE).filter_map(one).collect()
    }
    /// 放一个假的服务端进程，用完要自己结束
    fn run_server(&self, name: &str) -> std::process::Child {
        let server = self.root.join(name).join(r"SPT_Runtime\SPT.Server.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &server).unwrap();
        std::process::Command::new(&server)
            .args(["--exact", "profile_backup::tests::fake_server_process"])
            .env("SPT_TEST_FAKE_SERVER", "1")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap()
    }
    fn data(&self, name: &str, file: &str) -> PathBuf {
        self.user(name).join("profileData").join(SAVE).join(file)
    }
    /// 存档变了以后，后台更新编号和副本
    async fn settle(&self) {
        refresh(&self.paths, &load_config(&self.paths).await).await.unwrap();
    }
    async fn bin(&self) -> Vec<(String, i64)> {
        let all = self.list().await["bin"].clone();
        all.as_array().unwrap().iter().map(|b| (b["why"].as_str().unwrap().to_string(), b["raids"].as_i64().unwrap())).collect()
    }
    fn raids(&self, end: &str) -> Vec<i64> {
        let all: Value = std::fs::read(record_file(&self.paths, end, SAVE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        all["raids"].as_array().into_iter().flatten().map(|r| r["start"].as_i64().unwrap()).collect()
    }
    fn put_raids(&self, end: &str, starts: &[i64]) {
        write(record_file(&self.paths, end, SAVE), json!({ "last": null, "raids": starts.iter().map(|s| json!({ "side": "pmc", "start": s })).collect::<Vec<_>>() }).to_string());
    }
    async fn sync(&self, body: Value) -> AppResult<Value> {
        let mut all = json!({ "id": SAVE });
        all.as_object_mut().unwrap().extend(body.as_object().unwrap().clone());
        sync(&self.paths, &self.records, &all).await
    }
}

/// 别的程序正开着这个文件：能读，不能改、不能删
fn lock(path: PathBuf) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).share_mode(1).open(path).unwrap()
}

fn with_mod_item(mut v: Value) -> Value {
    let items = v["characters"]["pmc"]["Inventory"]["items"].as_array_mut().unwrap();
    items.push(json!({ "_id": format!("{:024x}", 9), "_tpl": MOD_ITEM, "parentId": format!("{:024x}", 2), "slotId": "main" }));
    v
}

/// 打过 `raids` 局、有 `exp` 经验的存档
fn save(id: &str, login: &str, raids: i64, exp: i64) -> Value {
    let item = |n: usize| format!("{n:024x}");
    json!({
        "info": { "id": id, "username": login, "edition": "Standard" }, "spt": { "version": "4.1.5", "migrations": {} }, "friends": ["6f0000000000000000000f0f"],
        "characters": { "scav": { "Info": {} }, "pmc": {
            "_id": id,
            "Info": { "Nickname": "Kestrel", "Side": "Usec", "Level": 1 + raids, "Experience": exp, "RegistrationDate": 1000 },
            "Inventory": { "equipment": item(1), "stash": item(2), "items": [
                { "_id": item(1), "_tpl": "55d7217a4bdc2d86028b456d" }, { "_id": item(2), "_tpl": "566abbc34bdc2d92178b4576" },
                { "_id": item(4), "_tpl": GUN, "parentId": item(2), "slotId": "main" },
            ] },
            "Stats": { "Eft": { "TotalInGameTime": raids * 600, "LastSessionDate": if raids > 0 { 5000 + raids } else { 0 }, "OverallCounters": { "Items": [{ "Key": ["Sessions", "Pmc"], "Value": raids }] } } },
            "TradersInfo": {}, "Quests": [], "Hideout": { "Areas": [] },
        } },
    })
}

fn bot(id: &str) -> Value {
    let mut v = save(id, &format!("headless_{id}"), 0, 0);
    v["characters"]["pmc"]["Info"]["MemberCategory"] = json!(128);
    v
}

/// 用户的真实情况：主端有一份没打过的，Fika 端打到了 8 级。联机完想自己在主端接着玩
#[tokio::test]
async fn fika_progress_moves_to_the_main_end_and_back() {
    let env = Env::new().await;
    env.put("one", SAVE, &save(SAVE, "a", 0, 0));
    env.put("two", SAVE, &save(SAVE, "a", 5, 41693));
    write(env.user("two").join("profileData").join(SAVE).join("mod.json"), "\"fika\"");
    write(env.user("one").join("profileData").join(SAVE).join("mod.json"), "\"main\"");
    write(env.user("one").join("profileData").join(SAVE).join("only-main.json"), "1");
    write(crate::records::record_file(&env.paths, "headless", SAVE), json!({ "raids": [], "last": null }).to_string());
    let link = env.link().await;
    assert_eq!((link["state"].as_str(), link["lead"].as_str(), link["to"].as_str(), link["real"].as_bool(), link["lost"].as_bool()), (Some("ahead"), Some("headless"), Some("main"), Some(true), Some(false)));
    assert_eq!(env.numbers().await, BTreeMap::from([("main".to_string(), 1), ("headless".to_string(), 2)]), "进度多的编号大");
    assert_eq!(env.list().await["saves"].as_array().unwrap().iter().filter(|s| s["ahead"] == true).count(), 0, "没在用的那份没有更多的进度");

    let see = compare(&env.paths, &json!({ "id": SAVE })).await.unwrap();
    assert_eq!((see["from"].as_str(), see["to"].as_str(), see["sides"].as_array().unwrap().len(), see["busy"].as_bool()), (Some("headless"), Some("main"), 2, Some(false)));
    let old = std::fs::read(env.file("one", SAVE)).unwrap();
    let done = env.sync(json!({ "expect": { "from": see["sides"][0]["print"], "to": see["sides"][1]["print"] } })).await.unwrap();
    assert_eq!((done["ok"].as_bool(), done["to"].as_str(), done["no"].as_u64(), done["replaced"].as_str()), (Some(true), Some("main"), Some(2), Some("")));
    assert_eq!(std::fs::read(env.file("one", SAVE)).unwrap(), std::fs::read(env.file("two", SAVE)).unwrap(), "一个字节都不改");
    let data = |n: &str, f: &str| std::fs::read_to_string(env.user(n).join("profileData").join(SAVE).join(f)).ok();
    assert_eq!((data("one", "mod.json").as_deref(), data("one", "only-main.json").as_deref()), (Some("\"fika\""), Some("1")), "模组的附加数据一起带过去");
    assert!(crate::records::record_file(&env.paths, "main", SAVE).is_file(), "战绩一起带过去");
    assert_eq!((env.link().await["state"].as_str(), env.numbers().await["main"]), (Some("same"), 2));
    assert_eq!(env.sync(json!({ "from": "headless", "to": "main" })).await.unwrap()["same"], true, "再点一次不重复写");

    // 换回同步前，再同步一次
    unsync(&env.paths, &env.records, &json!({ "id": SAVE })).await.unwrap();
    assert_eq!(std::fs::read(env.file("one", SAVE)).unwrap(), old);
    assert_eq!(data("one", "mod.json").as_deref(), Some("\"main\""));
    assert!(!crate::records::record_file(&env.paths, "main", SAVE).is_file());
    assert_eq!((env.link().await["state"].as_str(), env.numbers().await["main"]), (Some("ahead"), 1));
    assert!(unsync(&env.paths, &env.records, &json!({ "id": SAVE })).await.is_err(), "只能撤销一次");
    env.sync(json!({})).await.unwrap();

    // 清掉 Fika 目录，自己在主端打两局，过几天又设回来
    env.clear_fika().await;
    env.put("one", SAVE, &save(SAVE, "a", 7, 60000));
    assert!(env.link().await.is_null(), "主端更新，以前的 Fika 端落后很正常");
    env.ends("one", "two").await;
    let link = env.link().await;
    assert_eq!((link["state"].as_str(), link["lead"].as_str(), link["to"].as_str(), link["lost"].as_bool()), (Some("ahead"), Some("main"), Some("headless"), Some(false)));
    assert_eq!(env.sync(json!({})).await.unwrap()["to"], "headless");
    assert_eq!(env.get("two", SAVE).unwrap()["characters"]["pmc"]["Info"]["Experience"], 60000);
}

/// 先清掉（甚至直接删掉）Fika 目录，才想起来要同步
#[tokio::test]
async fn progress_is_still_there_after_the_fika_folder_is_gone() {
    let env = Env::new().await;
    env.put("one", SAVE, &save(SAVE, "a", 0, 0));
    env.put("two", SAVE, &save(SAVE, "a", 5, 41693));
    env.put("two", OTHER, &save(OTHER, "b", 2, 300));
    env.put("two", "6c0000000000000000000c03", &bot("6c0000000000000000000c03"));
    write(env.user("two").join("profileData").join(SAVE).join("mod.json"), "1");
    watch(&env.paths, &env.records, &load_config(&env.paths).await).await;
    env.clear_fika().await;
    let ask = |all: &Value, end: &str| all["saves"].as_array().unwrap().iter().filter(|s| s["end"] == end).map(|s| s["id"].as_str().unwrap().to_string()).collect::<Vec<_>>().len();
    let all = env.list().await;
    assert_eq!((ask(&all, "main"), ask(&all, PAST)), (1, 3));
    assert_eq!((all["links"][SAVE]["lead"].as_str(), all["links"][OTHER]["state"].as_str(), all["links"][OTHER]["to"].as_str()), (Some(PAST), Some("missing"), Some("main")));

    std::fs::remove_dir_all(env.root.join("two")).unwrap();
    let all = env.list().await;
    assert_eq!((ask(&all, PAST), all["links"][SAVE]["state"].as_str()), (2, Some("ahead")), "用管理器留的副本，不含 Headless 的");
    assert_eq!(all["saves"].as_array().unwrap().iter().find(|s| s["end"] == PAST).unwrap()["kept"], true);
    assert!(peek(&env.paths, &json!({ "id": SAVE, "end": PAST, "path": "" })).await.is_ok());
    assert_eq!(saves::check(&env.paths, &json!({ "id": SAVE, "end": PAST })).await.unwrap()["need"], 0, "按主端来检查");
    assert!(saves::fix(&env.paths, &env.records, &json!({ "id": SAVE, "end": PAST })).await.unwrap_err().error.contains("只能查看"));

    env.sync(json!({})).await.unwrap();
    assert_eq!(env.get("one", SAVE).unwrap()["characters"]["pmc"]["Info"]["Experience"], 41693);
    assert!(env.user("one").join("profileData").join(SAVE).join("mod.json").is_file());
    sync(&env.paths, &env.records, &json!({ "id": OTHER })).await.unwrap();
    assert!(env.file("one", OTHER).is_file(), "主端没有的也能带过来");
}

#[tokio::test]
async fn both_played_apart_waits_for_a_choice_and_keeps_the_other() {
    let env = Env::new().await;
    env.put("one", SAVE, &save(SAVE, "a", 0, 0));
    env.put("two", SAVE, &save(SAVE, "a", 5, 500));
    env.sync(json!({})).await.unwrap();
    env.put("one", SAVE, &save(SAVE, "a", 6, 600));
    env.put("two", SAVE, &save(SAVE, "a", 9, 1200));
    assert_eq!((env.link().await["state"].as_str(), env.link().await["lead"].as_str()), (Some("fork"), Some("headless")));
    assert!(env.sync(json!({})).await.is_err(), "不替用户选方向");
    let ask = json!({ "from": "main", "to": "headless" });
    assert_eq!(env.sync(ask.clone()).await.unwrap()["need"], "confirm");
    assert_eq!(env.get("two", SAVE).unwrap()["characters"]["pmc"]["Info"]["Experience"], 1200, "没确认就不动");

    let done = env.sync(json!({ "from": "main", "to": "headless", "confirm": true })).await.unwrap();
    let kept = env.list().await["bin"].clone();
    assert_eq!((kept[0]["key"].clone(), kept[0]["why"].as_str(), kept[0]["summary"]["experience"].as_i64(), kept[0]["end"].as_str()), (done["replaced"].clone(), Some("rep"), Some(1200), Some("headless")));
    assert_eq!(env.link().await["state"], "same");
    env.put("two", SAVE, &save(SAVE, "a", 7, 700));
    assert_eq!((env.link().await["state"].as_str(), env.link().await["lost"].as_bool()), (Some("ahead"), Some(false)), "选过以后不再算分叉");

    // 后悔了：从回收站把没选的那份拿回来，现在的那份换进去
    let ask = json!({ "key": kept[0]["key"] });
    assert_eq!(restore(&env.paths, &env.records, &ask).await.unwrap()["need"], "exists");
    restore(&env.paths, &env.records, &json!({ "key": kept[0]["key"], "overwrite": true })).await.unwrap();
    assert_eq!(env.get("two", SAVE).unwrap()["characters"]["pmc"]["Info"]["Experience"], 1200);
    let bin = env.list().await["bin"].clone();
    assert_eq!((bin.as_array().unwrap().len(), bin[0]["summary"]["experience"].as_i64()), (1, Some(700)));
}

/// 以前的 Fika 端和主端都玩过，用户决定接着主端玩：不改那边，也不再问
#[tokio::test]
async fn choosing_the_main_end_leaves_the_old_fika_folder_alone() {
    let env = Env::new().await;
    env.put("two", SAVE, &save(SAVE, "a", 5, 500));
    env.sync(json!({})).await.unwrap();
    env.put("two", SAVE, &save(SAVE, "a", 9, 1200));
    env.clear_fika().await;
    env.put("one", SAVE, &save(SAVE, "a", 6, 600));
    assert_eq!(env.link().await["state"], "fork");
    let done = env.sync(json!({ "from": "main", "to": PAST, "confirm": true })).await.unwrap();
    assert_eq!(done["left"], true);
    assert!(env.link().await.is_null());
    assert_eq!(env.get("two", SAVE).unwrap()["characters"]["pmc"]["Info"]["Experience"], 1200);
}

#[tokio::test]
async fn missing_mods_and_changed_saves_stop_the_sync() {
    let env = Env::new().await;
    env.put("two", SAVE, &with_mod_item(save(SAVE, "a", 5, 500)));
    let see = compare(&env.paths, &json!({ "id": SAVE })).await.unwrap();
    assert_eq!((see["check"]["need"].as_i64(), see["link"]["state"].as_str()), (Some(1), Some("missing")));
    assert_eq!(env.sync(json!({})).await.unwrap()["need"], "mods");
    assert_eq!(env.sync(json!({ "expect": { "from": "旧的", "to": "" } })).await.unwrap()["need"], "changed");
    assert!(!env.file("one", SAVE).exists());
    let done = env.sync(json!({ "out": [""] })).await.unwrap();
    assert_eq!((done["itemsOut"].as_i64(), done["backup"].is_null()), (Some(1), true));
    assert!(std::fs::read_to_string(done["list"].as_str().unwrap()).unwrap().contains(MOD_ITEM), "主端原来没有存档、没有备份，移出的清单也要留下");
    assert!(!env.get("one", SAVE).unwrap().to_string().contains(MOD_ITEM));
    assert!(env.get("two", SAVE).unwrap().to_string().contains(MOD_ITEM), "原来的那份不变");
    assert_eq!(env.link().await["state"], "same", "少了模组物品也算同一版");
    // 自己在主端打了一局再同步回去：Fika 端那几件模组物品别处没有，要留下
    env.put("one", SAVE, &save(SAVE, "a", 6, 600));
    assert_eq!((env.link().await["state"].as_str(), env.link().await["lost"].as_bool()), (Some("ahead"), Some(true)));
    assert_ne!(env.sync(json!({})).await.unwrap()["replaced"], "");
    assert_eq!(env.bin().await, [("rep".to_string(), 5)]);
}

/// 两端各建过一个同名角色：编号不同，是两个存档
#[tokio::test]
async fn same_login_name_has_to_be_settled_first() {
    let env = Env::new().await;
    env.put("one", OTHER, &save(OTHER, "a", 1, 50));
    env.put("two", SAVE, &save(SAVE, "a", 5, 500));
    let ask = env.sync(json!({})).await.unwrap();
    assert_eq!((ask["need"].as_str(), ask["same"]["id"].as_str(), ask["same"]["newName"].as_str()), (Some("same"), Some(OTHER), Some("a-2")));
    assert!(!env.file("one", SAVE).exists());

    let done = env.sync(json!({ "same": "ren" })).await.unwrap();
    assert_eq!(done["renamed"], json!({ "nickname": "Kestrel", "raids": 1, "login": "a-2" }));
    assert_eq!(env.get("one", OTHER).unwrap()["info"]["username"], "a-2");
    assert_eq!(env.get("one", SAVE).unwrap()["info"]["username"], "a");
    assert!(env.list().await["saves"].as_array().unwrap().iter().all(|s| s["dup"] == false));
    unsync(&env.paths, &env.records, &json!({ "id": SAVE })).await.unwrap();
    assert_eq!((env.get("one", OTHER).unwrap()["info"]["username"].as_str(), env.file("one", SAVE).exists()), (Some("a"), false));

    env.sync(json!({ "same": "bin" })).await.unwrap();
    assert!(!env.file("one", OTHER).exists());
    let bin = env.list().await["bin"].clone();
    assert_eq!((bin[0]["why"].as_str(), bin[0]["id"].as_str()), (Some("same"), Some(OTHER)));
    // 恢复它时又会同名，同样要先决定
    assert_eq!(restore(&env.paths, &env.records, &json!({ "key": bin[0]["key"] })).await.unwrap()["need"], "same");
    unsync(&env.paths, &env.records, &json!({ "id": SAVE })).await.unwrap();
    assert!(env.file("one", OTHER).exists() && !env.file("one", SAVE).exists());
    assert!(env.list().await["bin"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn deleting_goes_through_the_bin_and_comes_back_whole() {
    let env = Env::new().await;
    env.put("one", SAVE, &save(SAVE, "a", 3, 300));
    env.put("two", SAVE, &save(SAVE, "a", 5, 500));
    write(env.user("two").join("profileData").join(SAVE).join("mod.json"), "1");
    env.list().await;
    assert!(remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": [] })).await.is_err());
    assert!(remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": [PAST] })).await.is_err());
    let gone = remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["headless"] })).await.unwrap();
    assert!(!env.file("two", SAVE).exists() && env.file("one", SAVE).exists(), "只删选中的那一端");
    assert!(!env.user("two").join("profileData").join(SAVE).exists());
    let all = env.list().await;
    assert_eq!((all["bin"][0]["no"].as_u64(), all["bin"][0]["raids"].as_i64(), all["links"][SAVE]["state"].as_str()), (Some(2), Some(5), Some("missing")));
    let back = restore(&env.paths, &env.records, &json!({ "key": gone["removed"][0]["key"] })).await.unwrap();
    assert_eq!(back["end"], "headless");
    assert_eq!(env.get("two", SAVE), Some(save(SAVE, "a", 5, 500)));
    assert!(env.user("two").join("profileData").join(SAVE).join("mod.json").is_file());
    assert_eq!((env.numbers().await["headless"], env.numbers().await["main"]), (2, 1), "编号接着原来的");
    assert!(env.list().await["bin"].as_array().unwrap().is_empty());

    // 两端都删；目录后来没了，也不会从副本里冒出来
    let gone = remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["main", "headless"] })).await.unwrap();
    assert_eq!(gone["removed"].as_array().unwrap().len(), 2);
    env.clear_fika().await;
    std::fs::remove_dir_all(env.root.join("two")).unwrap();
    assert!(env.list().await["saves"].as_array().unwrap().is_empty());
    // 原来那一端已经没有了，恢复到正在用的
    assert_eq!(restore(&env.paths, &env.records, &json!({ "key": gone["removed"][1]["key"] })).await.unwrap()["end"], "main");
    purge(&env.paths, &json!({ "key": gone["removed"][0]["key"] })).await.unwrap();
    assert!(env.list().await["bin"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn a_damaged_save_can_be_replaced_or_deleted_but_is_kept() {
    let env = Env::new().await;
    env.put("one", SAVE, &save(SAVE, "a", 3, 300));
    std::fs::write(env.file("two", SAVE), "{\"info\":").unwrap();
    let link = env.link().await;
    assert_eq!((link["state"].as_str(), link["lead"].as_str(), link["to"].as_str()), (Some("broken"), Some("main"), Some("headless")));
    env.sync(json!({})).await.unwrap();
    assert_eq!(env.get("two", SAVE), Some(save(SAVE, "a", 3, 300)));
    std::fs::write(env.file("two", SAVE), "{\"info\":").unwrap();
    remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["headless"] })).await.unwrap();
    let bin = env.list().await["bin"].clone();
    assert_eq!((bin.as_array().unwrap().len(), bin[0]["summary"].is_null()), (2, true));
    restore(&env.paths, &env.records, &json!({ "key": bin[0]["key"] })).await.unwrap();
    assert_eq!(std::fs::read_to_string(env.file("two", SAVE)).unwrap(), "{\"info\":");
}

#[tokio::test]
async fn headless_saves_are_read_only() {
    let env = Env::new().await;
    env.put("two", SAVE, &bot(SAVE));
    env.put("one", SAVE, &save(SAVE, "a", 1, 10));
    assert!(env.link().await.is_null());
    let no = |e: AppResult<Value>| e.unwrap_err().error.contains("Headless");
    assert!(no(env.sync(json!({ "from": "headless", "to": "main", "confirm": true })).await));
    assert!(no(env.sync(json!({ "from": "main", "to": "headless", "confirm": true })).await));
    assert!(no(remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["headless"] })).await));
    assert!(no(saves::fix(&env.paths, &env.records, &json!({ "id": SAVE, "end": "headless" })).await));
    assert!(no(saves::edit(&env.paths, &env.records, &json!({ "id": SAVE, "end": "headless", "ops": [{ "op": "set", "path": "/characters/pmc/Info/Level", "value": 9 }] })).await));
    assert!(no(saves::bring(&env.paths, &env.records, &json!({ "id": SAVE, "end": "headless", "target": "main", "overwrite": true })).await));
    assert_eq!((env.get("two", SAVE), env.get("one", SAVE)), (Some(bot(SAVE)), Some(save(SAVE, "a", 1, 10))));
}

#[tokio::test]
async fn never_goes_back_to_an_older_spt_or_into_a_wrong_file() {
    let env = Env::new().await;
    env.spt("two", "5.0.0");
    let mut newer = save(SAVE, "a", 5, 500);
    newer["spt"]["migrations"] = json!({ "ConvertLegacyProgress500": 1 });
    env.put("two", SAVE, &newer);
    env.put("one", SAVE, &save(SAVE, "a", 1, 10));
    assert_eq!(env.link().await["block"], "newer");
    assert!(env.sync(json!({})).await.unwrap_err().error.contains("不能带回旧版"));

    // 主端往新版同步：服务端会换算，等它做完再核对
    env.put("two", SAVE, &save(SAVE, "a", 0, 0));
    env.put("one", SAVE, &save(SAVE, "a", 2, 20));
    assert_eq!(env.sync(json!({})).await.unwrap()["cross"], true);
    let moved = env.list().await["saves"].as_array().unwrap().iter().find(|s| s["end"] == "headless").unwrap()["moved"].clone();
    assert_eq!(moved["state"], "wait");

    // 文件名和里面的编号对不上：服务端按文件名认，按里面的编号登录
    env.put("one", SAVE, &save(OTHER, "a", 9, 900));
    let all = env.list().await;
    assert!(all["links"][SAVE].is_null());
    assert_eq!(all["saves"].as_array().unwrap().iter().filter(|s| s["odd"] == true).count(), 1);
    assert!(env.sync(json!({ "from": "main", "to": "headless", "confirm": true })).await.unwrap_err().error.contains("不一致"));
}

#[tokio::test]
async fn one_folder_shared_by_a_junction_is_one_save() {
    let env = Env::new().await;
    env.put("one", SAVE, &save(SAVE, "a", 3, 300));
    let dir = env.user("two").join("profiles");
    crate::instances::create_junction(&env.user("one").join("profiles"), &dir).unwrap();
    let all = env.list().await;
    assert_eq!((all["saves"].as_array().unwrap().len(), all["shared"].as_bool(), all["links"].as_object().unwrap().len()), (1, Some(true), 0));
    assert!(env.sync(json!({ "from": "headless", "to": "main", "confirm": true })).await.unwrap_err().error.contains("同一个存档文件夹"));
}

/// 不用 Fika 的用户：什么都不多出来
#[tokio::test]
async fn players_without_fika_see_nothing_new() {
    let env = Env::new().await;
    env.ends("one", "").await;
    env.put("one", SAVE, &save(SAVE, "a", 3, 300));
    let all = env.list().await;
    assert_eq!((all["links"].as_object().unwrap().len(), all["bin"].as_array().unwrap().len(), all["saves"][0]["role"].as_str()), (0, 0, Some("user")));
    assert_eq!(remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["main"] })).await.unwrap()["removed"].as_array().unwrap().len(), 1);
}

/// 带旧版存档进来时，同名的和被覆盖的同样处理
#[tokio::test]
async fn bringing_an_old_save_in_does_not_clash_or_lose_anything() {
    let env = Env::new().await;
    env.spt("old", "4.1.5");
    env.put("old", SAVE, &save(SAVE, "a", 50, 9000));
    env.put("one", OTHER, &save(OTHER, "a", 1, 50));
    let dir = env.root.join("old").to_string_lossy().to_string();
    let ask = |more: Value| {
        let mut all = json!({ "id": SAVE, "dir": dir, "target": "main" });
        all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        all
    };
    assert_eq!(saves::bring(&env.paths, &env.records, &ask(json!({}))).await.unwrap()["need"], "same");
    assert!(!env.file("one", SAVE).exists());
    saves::bring(&env.paths, &env.records, &ask(json!({ "same": "ren" }))).await.unwrap();
    assert_eq!(env.get("one", OTHER).unwrap()["info"]["username"], "a-2");
    env.put("one", SAVE, &save(SAVE, "a", 60, 9900));
    saves::bring(&env.paths, &env.records, &ask(json!({ "overwrite": true }))).await.unwrap();
    assert_eq!(env.list().await["bin"][0]["summary"]["experience"], 9900, "被覆盖的进了回收站");
}

/// 服务端运行时：能看，不能动，编号也先不更新
#[tokio::test]
async fn nothing_moves_while_a_server_runs() {
    let env = Env::new().await;
    env.put("one", SAVE, &save(SAVE, "a", 1, 10));
    env.put("two", SAVE, &save(SAVE, "a", 5, 500));
    env.list().await;
    let before = std::fs::read(Ledger::path(&env.paths)).unwrap();
    env.spt("old", "4.1.5");
    env.put("old", SAVE, &save(SAVE, "a", 3, 90));
    let mut child = env.run_server("two");
    env.put("two", SAVE, &save(SAVE, "a", 6, 600));
    let seen = env.numbers().await;
    let old = env.root.join("old").to_string_lossy().to_string();
    let results = [
        env.sync(json!({})).await,
        remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["main"] })).await,
        // 主端自己的服务端没开，也不能一边说放回收站、一边直接盖掉
        saves::bring(&env.paths, &env.records, &json!({ "id": SAVE, "dir": old, "target": "main", "overwrite": true })).await,
        restore(&env.paths, &env.records, &json!({ "key": "x" })).await,
    ];
    let after = std::fs::read(Ledger::path(&env.paths)).unwrap();
    // 先结束子进程再断言，断言失败时不会留下它
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(seen["headless"], 3, "显示的是最新的");
    assert!(results.iter().all(|r| r.is_err()));
    assert_eq!(before, after);
    assert_eq!(env.get("one", SAVE), Some(save(SAVE, "a", 1, 10)));
}

/// 管理器留的副本可能是最后一份：存档坏了、文件夹重装过，都不能把它弄没
#[tokio::test]
async fn the_kept_copy_is_never_simply_dropped() {
    let env = Env::new().await;
    env.put("one", SAVE, &save(SAVE, "a", 1, 10));
    env.put("two", SAVE, &save(SAVE, "a", 9, 900));
    env.put("two", OTHER, &save(OTHER, "b", 1, 10));
    write(env.data("two", "mod.json"), "1");
    env.settle().await;
    let key = win_key(&env.root.join("two").to_string_lossy());
    let copy = copies(&env.paths, &key).join("profiles").join(format!("{SAVE}.json"));
    assert!(copy.is_file());

    std::fs::write(env.file("two", SAVE), "{\"info\":").unwrap();
    env.settle().await;
    assert!(copy.is_file() && env.bin().await.is_empty(), "写坏了不是删掉了");

    // 整个文件夹删掉，在原位置重装，Headless 先建好了自己的存档
    std::fs::remove_dir_all(env.root.join("two")).unwrap();
    env.settle().await;
    assert_eq!((env.link().await["lead"].as_str(), env.bin().await.len()), (Some(PAST), 0));
    env.spt("two", "4.1.5");
    std::fs::create_dir_all(env.user("two").join(r"mods\fika-server")).unwrap();
    env.put("two", "6c0000000000000000000c03", &bot("6c0000000000000000000c03"));
    env.settle().await;
    assert_eq!(env.bin().await.iter().filter(|b| **b == ("gone".to_string(), 9)).count(), 1, "进了回收站，看得到也找得回");
    let bin = env.list().await["bin"].clone();
    let key = bin.as_array().unwrap().iter().find(|b| b["raids"] == 9).unwrap()["key"].clone();
    restore(&env.paths, &env.records, &json!({ "key": key })).await.unwrap();
    assert_eq!(env.get("two", SAVE), Some(save(SAVE, "a", 9, 900)));
    assert!(env.data("two", "mod.json").is_file());

    // 照主端重新建 Fika 端：那边的变成了旧的进度
    env.settle().await;
    env.put("two", SAVE, &save(SAVE, "a", 1, 10));
    env.settle().await;
    assert_eq!(env.bin().await.iter().filter(|b| **b == ("rep".to_string(), 9)).count(), 1);
}

/// 在启动器里删掉的，也能从回收站找回来；接着玩的不会一份份堆进去
#[tokio::test]
async fn only_real_replacements_end_up_in_the_bin() {
    let env = Env::new().await;
    for n in 1..6 {
        env.put("two", SAVE, &save(SAVE, "a", n, n * 100));
        env.settle().await;
    }
    env.put("one", SAVE, &save(SAVE, "a", 0, 0));
    env.sync(json!({})).await.unwrap();
    env.put("one", SAVE, &save(SAVE, "a", 7, 700));
    env.sync(json!({})).await.unwrap();
    assert!(env.bin().await.is_empty(), "同步换掉的是它自己以前的一版");
    std::fs::remove_file(env.file("two", SAVE)).unwrap();
    env.settle().await;
    env.settle().await;
    assert_eq!(env.bin().await, [("gone".to_string(), 7)]);
}

/// 模组的数据文件被别的程序占着：写不全就换回来，原来的一份都不能少，之后还能重试
#[tokio::test]
async fn a_locked_file_never_costs_any_mod_data() {
    let env = Env::new().await;
    env.put("one", SAVE, &save(SAVE, "a", 1, 10));
    env.put("two", SAVE, &save(SAVE, "a", 5, 500));
    write(env.data("one", "a.json"), "main a");
    write(env.data("one", "z.json"), "main z");
    write(env.data("two", "z.json"), "fika z");
    let read = |n: &str, f: &str| std::fs::read_to_string(env.data(n, f)).unwrap();
    for _ in 0..2 {
        let busy = lock(env.data("one", "z.json"));
        assert!(env.sync(json!({})).await.is_err());
        drop(busy);
        assert_eq!((env.get("one", SAVE), read("one", "a.json").as_str(), read("one", "z.json").as_str()), (Some(save(SAVE, "a", 1, 10)), "main a", "main z"));
    }
    env.sync(json!({})).await.unwrap();
    assert_eq!((read("one", "a.json").as_str(), read("one", "z.json").as_str()), ("main a", "fika z"));

    // 换回时也一样，关掉占用的程序再点一次就行
    let busy = lock(env.data("one", "z.json"));
    assert!(unsync(&env.paths, &env.records, &json!({ "id": SAVE })).await.unwrap_err().error.contains("再试一次"));
    drop(busy);
    unsync(&env.paths, &env.records, &json!({ "id": SAVE })).await.unwrap();
    assert_eq!((env.get("one", SAVE), read("one", "a.json").as_str(), read("one", "z.json").as_str()), (Some(save(SAVE, "a", 1, 10)), "main a", "main z"));

    // 删除：存档已经删掉了，不能说没有删除
    let busy = lock(env.data("two", "z.json"));
    let gone = remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["headless"] })).await.unwrap();
    drop(busy);
    assert!(gone["removed"].as_array().unwrap().len() == 1 && gone["warn"].as_str().unwrap().contains("已经删除"));
    assert_eq!((env.file("two", SAVE).exists(), env.bin().await), (false, vec![("del".to_string(), 5)]));
}

/// 对局记录跟着存档走，两边各自记下的都不丢
#[tokio::test]
async fn raid_records_follow_the_save() {
    let env = Env::new().await;
    env.put("one", SAVE, &save(SAVE, "a", 3, 300));
    env.sync(json!({})).await.unwrap();
    env.put("two", SAVE, &save(SAVE, "a", 5, 500));
    env.put_raids("main", &[1, 2, 3]);
    env.put_raids("headless", &[4, 5]);
    env.sync(json!({})).await.unwrap();
    assert_eq!(env.raids("main"), [1, 2, 3, 4, 5], "主端以前的战绩还在");
    assert_eq!(env.raids("headless"), [4, 5]);

    // 分叉以后选了主端：Fika 端的战绩跟着存档进回收站，恢复时一起回来
    env.put("one", SAVE, &save(SAVE, "a", 6, 600));
    env.put("two", SAVE, &save(SAVE, "a", 9, 900));
    env.put_raids("main", &[1, 6]);
    env.put_raids("headless", &[7, 8, 9]);
    let done = env.sync(json!({ "from": "main", "to": "headless", "confirm": true })).await.unwrap();
    assert_eq!(env.raids("headless"), [1, 6]);
    follow(&env.paths, &json!({ "id": SAVE, "on": false })).await.unwrap();
    restore(&env.paths, &env.records, &json!({ "key": done["replaced"], "overwrite": true })).await.unwrap();
    assert_eq!(env.raids("headless"), [7, 8, 9]);
    assert_eq!(env.link().await["state"], "fork", "认得出是以前分开的那份");
}

/// 恢复备份以后，不会把旧的内容当成更新的进度
#[tokio::test]
async fn restoring_a_backup_does_not_make_it_the_newest() {
    let env = Env::new().await;
    let config = load_config(&env.paths).await;
    let fika = crate::config::require_project(&config, "headless").unwrap();
    // 服务端开着时备份的一份：台账里没有
    env.put("two", SAVE, &save(SAVE, "a", 6, 600));
    let made = profile_backup::backup_profiles(&env.paths, "headless", Path::new(&fika.path), "手动备份").await.unwrap().unwrap();
    let id = made.dir.file_name().unwrap().to_string_lossy().to_string();
    env.put("two", SAVE, &save(SAVE, "a", 6, 2600));
    env.sync(json!({})).await.unwrap();
    assert_eq!(env.link().await["state"], "same");
    follow(&env.paths, &json!({ "id": SAVE, "on": false })).await.unwrap();
    restore_backup(&env.paths, &env.records, &config, &fika, &id, "").await.unwrap();
    let link = env.link().await;
    assert_eq!((link["state"].as_str(), link["lead"].as_str(), link["lost"].as_bool()), (Some("ahead"), Some("main"), Some(true)));
    assert_eq!(env.get("two", SAVE), Some(save(SAVE, "a", 6, 600)));
    let no = env.numbers().await;
    assert!(no["main"] > no["headless"], "{no:?}");
}

/// 回收站里 Fika 端的存档放回主端：主端缺模组时先说，移出的那份原件还留着
#[tokio::test]
async fn restoring_to_the_other_end_checks_it_first() {
    let env = Env::new().await;
    env.put("two", SAVE, &with_mod_item(save(SAVE, "a", 5, 500)));
    let gone = remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["headless"] })).await.unwrap();
    let key = gone["removed"][0]["key"].clone();
    let ask = restore(&env.paths, &env.records, &json!({ "key": key, "end": "main" })).await.unwrap();
    assert_eq!((ask["need"].as_str(), ask["out"].clone(), env.file("one", SAVE).exists()), (Some("mods"), json!([""]), false));
    let done = restore(&env.paths, &env.records, &json!({ "key": key, "end": "main", "out": ask["out"] })).await.unwrap();
    assert_eq!((done["itemsOut"].as_i64(), done["kept"].as_bool(), env.bin().await.len()), (Some(1), Some(true), 1));
    assert!(!env.get("one", SAVE).unwrap().to_string().contains(MOD_ITEM));
    // 放回原来的一端不用问
    restore(&env.paths, &env.records, &json!({ "key": key })).await.unwrap();
    assert!(env.get("two", SAVE).unwrap().to_string().contains(MOD_ITEM) && env.bin().await.is_empty());
}

/// Fika 端直接换成另一个目录，原来那边的进度还找得到
#[tokio::test]
async fn progress_in_a_replaced_fika_folder_is_still_offered() {
    let env = Env::new().await;
    env.put("one", SAVE, &save(SAVE, "a", 4, 400));
    env.sync(json!({})).await.unwrap();
    env.put("two", SAVE, &save(SAVE, "a", 9, 900));
    env.spt("three", "4.1.5");
    std::fs::create_dir_all(env.user("three").join(r"mods\fika-server")).unwrap();
    env.put("three", SAVE, &save(SAVE, "a", 4, 400));
    follow(&env.paths, &json!({ "id": SAVE, "on": false })).await.unwrap();
    env.move_fika("three").await;
    let link = env.link().await;
    assert_eq!((link["state"].as_str(), link["lead"].as_str(), link["to"].as_str()), (Some("ahead"), Some(PAST), Some("headless")));
    assert!(peek(&env.paths, &json!({ "id": SAVE, "end": PAST, "path": "" })).await.is_ok());
    env.sync(json!({})).await.unwrap();
    assert_eq!(env.get("three", SAVE), Some(save(SAVE, "a", 9, 900)));
    let all = env.list().await;
    assert_eq!((all["links"][SAVE]["lead"].as_str(), all["links"][SAVE]["to"].as_str()), (Some("headless"), Some("main")), "接着说两端之间的");
    assert_eq!(all["saves"].as_array().unwrap().iter().filter(|s| s["end"] == PAST).count(), 0, "已经有它的全部进度，不用再列");
    // 目录换来换去、删掉都不影响
    std::fs::remove_dir_all(env.root.join("two")).unwrap();
    env.clear_fika().await;
    assert_eq!((env.link().await["state"].as_str(), env.link().await["to"].as_str()), (Some("ahead"), Some("main")));
    // 以前的目录改当主端：不是两端共用
    env.ends("three", "").await;
    assert_eq!((env.list().await["shared"].as_bool(), env.link().await.is_null()), (Some(false), true));
}

/// 换过主端目录：以前的 Fika 端是旧的，原来的主端接着玩过，不能推荐同步旧的
#[tokio::test]
async fn an_older_copy_is_marked_when_the_old_main_folder_went_further() {
    let env = Env::new().await;
    env.put("two", SAVE, &save(SAVE, "a", 5, 500));
    env.sync(json!({})).await.unwrap();
    env.clear_fika().await;
    env.put("one", SAVE, &save(SAVE, "a", 30, 3000));
    env.settle().await;
    env.spt("new", "4.1.5");
    env.ends("new", "").await;
    let link = env.link().await;
    assert_eq!((link["state"].as_str(), link["older"].as_bool()), (Some("missing"), Some(true)));
    assert!(env.list().await["saves"].as_array().unwrap().iter().all(|s| s["ahead"] != true));
    // 那个目录已经删掉了，就没有更新的可以带了
    std::fs::remove_dir_all(env.root.join("one")).unwrap();
    assert_eq!(env.link().await["older"], false);
}

/// 管理器自己留的副本可以删；用户以前的文件夹不去动
#[tokio::test]
async fn kept_copies_can_be_deleted_but_old_folders_are_left_alone() {
    let env = Env::new().await;
    env.put("two", SAVE, &save(SAVE, "a", 5, 500));
    env.clear_fika().await;
    let ask = json!({ "id": SAVE, "ends": [PAST] });
    assert!(remove(&env.paths, &env.records, &ask).await.unwrap_err().error.contains("只能查看"));
    std::fs::remove_dir_all(env.root.join("two")).unwrap();
    remove(&env.paths, &env.records, &ask).await.unwrap();
    let all = env.list().await;
    assert_eq!((all["saves"].as_array().unwrap().len(), env.bin().await), (0, vec![("del".to_string(), 5)]));
}

/// 两端的 `profileData` 用链接共用：删一端的存档，另一端的模组数据还在
#[tokio::test]
async fn shared_mod_data_stays_with_the_other_end() {
    let env = Env::new().await;
    env.put("one", SAVE, &save(SAVE, "a", 1, 10));
    env.put("two", SAVE, &save(SAVE, "a", 5, 500));
    write(env.data("one", "mod.json"), "1");
    std::fs::create_dir_all(env.user("two").join("profileData")).unwrap();
    crate::instances::create_junction(&env.user("one").join("profileData"), &env.user("two").join("profileData")).unwrap();
    env.sync(json!({})).await.unwrap();
    remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["headless"] })).await.unwrap();
    assert!(env.data("one", "mod.json").is_file());
    remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["main"] })).await.unwrap();
    assert!(!env.data("one", "mod.json").exists());
}

/// 两端共用一个存档文件夹时，哪一边的服务端在运行都不能动
#[tokio::test]
async fn a_shared_folder_is_busy_when_either_server_runs() {
    let env = Env::new().await;
    env.put("one", SAVE, &save(SAVE, "a", 3, 300));
    crate::instances::create_junction(&env.user("one").join("profiles"), &env.user("two").join("profiles")).unwrap();
    let mut child = env.run_server("one");
    let gone = remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["headless"] })).await;
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(gone.is_err() && env.file("one", SAVE).exists());
}
