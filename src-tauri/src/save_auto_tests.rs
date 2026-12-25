//! 自动同步：玩完自动做，拿不准才停下来问，用户自己的操作不会被盖掉。

use super::*;

impl Env {
    async fn auto(&self) -> Value {
        auto_sync(&self.paths, &self.records, &load_config(&self.paths).await, true).await.unwrap()
    }
    /// 在这台电脑的游戏里登录过这些存档
    fn login(&self, ids: &[&str]) {
        let lines: String = ids.iter().map(|id| format!("x|Info|application|SelectProfile ProfileId:{id} AccountId:1\n")).collect();
        write(self.root.join(r"one\Logs\log_2026.12.23_1-51-42_0.16\2026.12.23 application.log"), lines);
    }
    fn exp(&self, name: &str) -> i64 {
        self.get(name, SAVE).map_or(-1, |v| v["characters"]["pmc"]["Info"]["Experience"].as_i64().unwrap())
    }
    fn play(&self, name: &str, raids: i64, exp: i64) {
        self.put(name, SAVE, &save(SAVE, "a", raids, exp));
    }
    async fn auto_of(&self) -> (String, String) {
        let link = self.link().await;
        (text(&link, "auto").to_string(), text(&link, "why").to_string())
    }
}

fn state(auto: &str, why: &str) -> (String, String) {
    (auto.to_string(), why.to_string())
}

fn count(v: &Value, key: &str) -> usize {
    v[key].as_array().unwrap().len()
}

/// 用户要的样子：在哪边玩完，另一边都自动跟上，什么都不用点
#[tokio::test]
async fn progress_follows_the_player_without_asking() {
    let env = Env::new().await;
    env.play("one", 0, 0);
    env.play("two", 5, 500);
    assert_eq!(env.auto_of().await, state("go", ""));
    let done = env.auto().await;
    assert_eq!((count(&done, "did"), count(&done, "asks"), done["did"][0]["to"].as_str(), done["did"][0]["no"].as_i64()), (1, 0, Some("main"), Some(2)));
    assert_eq!((env.exp("one"), env.auto_of().await), (500, state("on", "")));
    assert_eq!(env.link().await["last"]["auto"], true);

    // 清掉 Fika 目录自己玩，再设回来
    env.clear_fika_now().await;
    env.play("one", 6, 600);
    assert_eq!(count(&env.auto().await, "did"), 0, "以前的 Fika 端不去改");
    env.ends("one", "two").await;
    assert_eq!(env.auto().await["did"][0]["to"], "headless");
    assert_eq!((env.exp("two"), count(&env.auto().await, "did")), (600, 0));
    // 只整理过仓库也跟着走，但不算冲突
    env.put("two", SAVE, &with_mod_free_item(save(SAVE, "a", 6, 600)));
    assert_eq!(count(&env.auto().await, "did"), 1);
    assert_eq!(env.get("one", SAVE), env.get("two", SAVE));
    assert!(env.bin().await.is_empty(), "没有丢掉任何人的进度，回收站里不该有东西");
}

fn with_mod_free_item(mut v: Value) -> Value {
    let items = v["characters"]["pmc"]["Inventory"]["items"].as_array_mut().unwrap();
    items.push(json!({ "_id": format!("{:024x}", 8), "_tpl": GUN, "parentId": format!("{:024x}", 2), "slotId": "main" }));
    v
}

/// 忘了提前同步，直接把 Fika 文件夹删掉了：用管理器留的副本接着玩
#[tokio::test]
async fn a_deleted_fika_folder_still_reaches_the_main_end() {
    let env = Env::new().await;
    env.play("one", 0, 0);
    env.play("two", 5, 500);
    env.auto().await;
    env.play("two", 8, 800);
    env.settle().await;
    env.ends("one", "").await;
    std::fs::remove_dir_all(env.root.join("two")).unwrap();
    // 设置里还记着以前的目录
    let mut ledger = Ledger::load(&env.paths).await.unwrap();
    ledger.past = vec![env.root.join("two").to_string_lossy().to_string()];
    ledger.save(&env.paths).await.unwrap();
    assert_eq!(count(&env.auto().await, "did"), 1);
    assert_eq!(env.exp("one"), 800);
}

/// 清掉 Fika 目录之前先同步好
#[tokio::test]
async fn clearing_the_fika_folder_syncs_first() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.clear_fika_now().await;
    assert_eq!((env.exp("one"), env.link().await.is_null()), (500, true), "主端已经有了，以前那边不用再提");
}

/// 服务端开着时它以内存为准，等它停
#[tokio::test]
async fn waits_for_the_server_to_stop() {
    let env = Env::new().await;
    env.play("one", 0, 0);
    env.play("two", 5, 500);
    let mut server = env.run_server("two");
    let done = env.auto().await;
    let auto = env.auto_of().await;
    let look = watch(&env.paths, &env.records, &load_config(&env.paths).await).await;
    server.kill().unwrap();
    server.wait().unwrap();
    assert_eq!((done["busy"].as_bool(), auto, look, env.exp("one")), (Some(true), state("wait", ""), json!({}), 0));
}

/// 两端都单独玩过：不替用户选，只提醒一次；选好以后接着自动同步
#[tokio::test]
async fn a_conflict_asks_once_and_then_goes_on() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.auto().await;
    env.play("one", 6, 600);
    env.play("two", 9, 900);
    let first = env.auto().await;
    assert_eq!((first["asks"][0]["why"].as_str(), count(&first, "news"), first["asks"][0]["nickname"].as_str()), (Some("fork"), 1, Some("Kestrel")));
    let again = env.auto().await;
    assert_eq!((count(&again, "asks"), count(&again, "news"), count(&again, "did")), (1, 0, 0), "同一件事不反复提醒");
    assert_eq!((env.exp("one"), env.exp("two")), (600, 900));
    env.sync(json!({ "from": "main", "to": "headless", "confirm": true })).await.unwrap();
    assert_eq!((env.exp("two"), env.bin().await), (600, vec![("rep".to_string(), 9)]));
    env.play("two", 7, 700);
    assert_eq!((count(&env.auto().await, "did"), env.exp("one")), (1, 700));
}

/// 没有以前的记录，两边都打过：数字再像也不自动覆盖
#[tokio::test]
async fn never_guesses_from_numbers_alone() {
    let env = Env::new().await;
    env.play("one", 3, 300);
    env.play("two", 9, 900);
    let done = env.auto().await;
    assert_eq!((done["asks"][0]["why"].as_str(), env.exp("one")), (Some("guess"), 300));
}

/// 朋友的存档放在自己电脑的 Fika 端：不动、不提醒，打开开关才算自己的
#[tokio::test]
async fn only_the_players_own_saves_are_synced() {
    let env = Env::new().await;
    env.login(&[SAVE]);
    env.play("two", 5, 500);
    env.put("two", OTHER, &save(OTHER, "friend", 8, 800));
    let done = env.auto().await;
    assert_eq!((count(&done, "did"), count(&done, "asks"), env.file("one", OTHER).exists()), (1, 0, false));
    let link = env.list().await["links"][OTHER].clone();
    assert_eq!((link["auto"].as_str(), link["why"].as_str()), (Some("off"), Some("who")));
    follow(&env.paths, &json!({ "id": OTHER, "on": true })).await.unwrap();
    assert_eq!((count(&env.auto().await, "did"), env.file("one", OTHER).exists()), (1, true));
    // 日志清掉了也还记得
    std::fs::remove_dir_all(env.root.join(r"one\Logs")).unwrap();
    env.play("two", 6, 600);
    env.auto().await;
    assert_eq!(env.exp("one"), 600);
}

/// 还没登录过、又有好几个存档：分不清是谁的，不自动做
#[tokio::test]
async fn several_unknown_saves_are_left_alone() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.put("two", OTHER, &save(OTHER, "friend", 8, 800));
    assert_eq!(count(&env.auto().await, "did"), 0);
    env.login(&[SAVE]);
    assert_eq!(env.auto().await["did"][0]["id"], SAVE);
}

/// 用户删掉了一端的，不会又放回来；服务端重装过，存档全没了，就放回去
#[tokio::test]
async fn deleted_saves_do_not_come_back() {
    let env = Env::new().await;
    env.login(&[SAVE, OTHER]);
    env.play("two", 5, 500);
    env.put("two", OTHER, &save(OTHER, "b", 8, 800));
    assert_eq!(count(&env.auto().await, "did"), 2);
    // 在管理器里删
    remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["main"] })).await.unwrap();
    assert_eq!((count(&env.auto().await, "did"), env.auto_of().await), (0, state("off", "del")));
    env.sync(json!({})).await.unwrap();
    assert_eq!((env.exp("one"), env.auto_of().await), (500, state("on", "")), "自己又同步过去，就接着自动同步");
    // 直接在文件夹里删
    std::fs::remove_file(env.file("one", SAVE)).unwrap();
    assert_eq!((count(&env.auto().await, "did"), env.auto_of().await), (0, state("off", "del")));
    std::fs::remove_file(env.file("one", OTHER)).unwrap();
    assert_eq!(env.auto().await["did"][0]["id"], OTHER, "主端一个玩家存档都没有了，当成重装");
    assert_eq!(env.auto_of().await, state("off", "del"), "先前删掉的仍然不放");
}

/// 换回同步前的样子以后，不会马上又同步过去
#[tokio::test]
async fn undoing_stops_the_automatic_sync() {
    let env = Env::new().await;
    env.play("one", 0, 0);
    env.play("two", 5, 500);
    env.auto().await;
    assert_eq!(env.link().await["undo"], "main");
    unsync(&env.paths, &env.records, &json!({ "id": SAVE })).await.unwrap();
    assert_eq!((count(&env.auto().await, "did"), env.exp("one"), env.auto_of().await), (0, 0, state("off", "undo")));
    follow(&env.paths, &json!({ "id": SAVE, "on": true })).await.unwrap();
    assert_eq!((count(&env.auto().await, "did"), env.exp("one")), (1, 500));
    // 用户自己关掉的，手动同步一次也不会替他打开
    follow(&env.paths, &json!({ "id": SAVE, "on": false })).await.unwrap();
    env.play("two", 6, 600);
    assert_eq!(count(&env.auto().await, "did"), 0);
    env.sync(json!({})).await.unwrap();
    assert_eq!(env.auto_of().await, state("off", "user"));
}

/// 每个存档各有一份可以换回的，互不影响
#[tokio::test]
async fn each_save_can_be_undone_on_its_own() {
    let env = Env::new().await;
    env.login(&[SAVE, OTHER]);
    env.play("one", 0, 0);
    env.put("one", OTHER, &save(OTHER, "b", 0, 0));
    env.play("two", 5, 500);
    env.put("two", OTHER, &save(OTHER, "b", 8, 800));
    assert_eq!(count(&env.auto().await, "did"), 2);
    let list = profile_backup::list(&env.paths, "main").await;
    assert_eq!((list.len(), list[0]["reason"].as_str()), (1, Some(profile_backup::AUTO)), "一轮只备份一次");
    unsync(&env.paths, &env.records, &json!({ "id": SAVE })).await.unwrap();
    unsync(&env.paths, &env.records, &json!({ "id": OTHER })).await.unwrap();
    assert_eq!((env.exp("one"), env.get("one", OTHER)), (0, Some(save(OTHER, "b", 0, 0))));
}

/// 恢复旧备份是用户要的：两端一起回到旧的，不会被另一端的新进度盖掉
#[tokio::test]
async fn restoring_a_backup_takes_the_other_end_along() {
    let env = Env::new().await;
    let config = load_config(&env.paths).await;
    let fika = crate::config::require_project(&config, "headless").unwrap();
    env.play("two", 5, 500);
    env.auto().await;
    let made = profile_backup::backup_profiles(&env.paths, "headless", Path::new(&fika.path), "手动备份").await.unwrap().unwrap();
    let id = made.dir.file_name().unwrap().to_string_lossy().to_string();
    env.play("two", 9, 900);
    env.auto().await;
    restore_backup(&env.paths, &env.records, &config, &fika, &id, "").await.unwrap();
    assert_eq!((env.exp("one"), env.exp("two"), env.auto_of().await), (500, 500, state("on", "")));
    assert_eq!(count(&env.auto().await, "did"), 0);
    assert_eq!(env.bin().await, [("rep".to_string(), 9)], "主端换下来的那份还在");

    // 本来就不一样时，只动用户选的那一端，自动同步先停
    env.play("one", 7, 700);
    restore_backup(&env.paths, &env.records, &config, &fika, &id, "").await.unwrap();
    assert_eq!((env.exp("one"), env.exp("two")), (700, 500));
}

/// 在文件夹里手动换回旧的一份：停下，不用新的盖掉
#[tokio::test]
async fn an_older_file_put_back_by_hand_is_respected() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.auto().await;
    env.play("two", 9, 900);
    env.auto().await;
    env.play("one", 5, 500);
    assert_eq!((count(&env.auto().await, "did"), env.exp("one"), env.auto_of().await), (0, 500, state("off", "back")));
}

/// 从回收站覆盖恢复：两端一起换
#[tokio::test]
async fn restoring_from_the_bin_takes_the_other_end_along() {
    let env = Env::new().await;
    env.play("one", 1, 10);
    env.play("two", 9, 900);
    let done = env.sync(json!({ "from": "headless", "to": "main", "confirm": true })).await.unwrap();
    restore(&env.paths, &env.records, &json!({ "key": done["replaced"], "end": "main", "overwrite": true })).await.unwrap();
    assert_eq!((env.exp("one"), env.exp("two")), (10, 10));
    assert_eq!(env.bin().await, [("rep".to_string(), 9)], "两端换下来的是同一份，只留一次");
    assert_eq!((env.auto_of().await, count(&env.auto().await, "did")), (state("on", ""), 0));
}

/// AI 改过的存档，另一端也跟着改；改小了也一样
#[tokio::test]
async fn edits_reach_both_ends() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.auto().await;
    let ask = json!({ "id": SAVE, "end": "main", "ops": [{ "op": "set", "path": "/characters/pmc/Info/Experience", "value": 100 }] });
    saves::edit(&env.paths, &env.records, &ask).await.unwrap();
    assert_eq!((env.exp("one"), env.exp("two"), env.auto_of().await), (100, 100, state("on", "")));
}

/// 缺模组：第一次要问，选过以后照做；另一端也没装的，修复时两端一起改
#[tokio::test]
async fn missing_mods_ask_the_first_time_only() {
    let env = Env::new().await;
    env.put("two", SAVE, &with_mod_item(save(SAVE, "a", 5, 500)));
    let done = env.auto().await;
    assert_eq!((done["asks"][0]["why"].as_str(), done["asks"][0]["detail"]["mods"].as_array().unwrap().len(), env.file("one", SAVE).exists()), (Some("mods"), 1, false));
    assert_eq!(env.auto_of().await, state("ask", "mods"));
    env.sync(json!({ "out": [""] })).await.unwrap();
    env.put("two", SAVE, &with_mod_item(save(SAVE, "a", 6, 600)));
    assert_eq!((count(&env.auto().await, "did"), env.exp("one")), (1, 600));
    assert!(!env.get("one", SAVE).unwrap().to_string().contains(MOD_ITEM));
    assert_eq!(compare(&env.paths, &json!({ "id": SAVE, "from": "headless", "to": "main" })).await.unwrap()["out"], json!([""]));

    // Fika 端自己也没装那个模组：在那边修复，两端还是同一版
    saves::fix(&env.paths, &env.records, &json!({ "id": SAVE, "end": "headless", "out": [""] })).await.unwrap();
    assert_eq!(env.link().await["state"], "same");
    env.play("two", 7, 700);
    assert_eq!((count(&env.auto().await, "did"), env.exp("one")), (1, 700), "修过以后接着自动同步，不会说有冲突");
}

/// 模组箱子里装着普通物品
fn boxed(raids: i64, exp: i64) -> Value {
    let mut v = with_mod_item(save(SAVE, "a", raids, exp));
    let items = v["characters"]["pmc"]["Inventory"]["items"].as_array_mut().unwrap();
    items.push(json!({ "_id": format!("{:024x}", 10), "_tpl": GUN, "parentId": format!("{:024x}", 9), "slotId": "main" }));
    v
}

/// 模组箱子里的普通物品用邮件寄回：那封信是管理器自己写的，不能当成主端收到了新邮件、反过来往回同步
#[tokio::test]
async fn items_mailed_back_are_not_new_mail() {
    let env = Env::new().await;
    env.put("two", SAVE, &boxed(5, 500));
    env.auto().await;
    let done = env.sync(json!({ "out": [""] })).await.unwrap();
    assert_eq!((done["mailed"].as_i64(), env.auto_of().await), (Some(1), state("on", "")));
    assert_eq!(env.link().await["state"], "same");
    env.put("two", SAVE, &boxed(6, 600));
    assert_eq!((count(&env.auto().await, "did"), count(&env.auto().await, "did")), (1, 0));
    assert_eq!((env.exp("one"), env.auto_of().await), (600, state("on", "")));
}

/// 主端装着模组、Fika 端没装：Fika 端的服务端把物品去掉了，同步回来主端就少了，先问
#[tokio::test]
async fn mod_items_the_other_server_dropped_are_not_lost() {
    let env = Env::new().await;
    write(env.user("one").join(r"mods\gun-pack\db\items.json"), format!("{{\"{MOD_ITEM}\":{{}}}}"));
    let mut full = with_mod_item(save(SAVE, "a", 5, 500));
    env.put("one", SAVE, &full);
    env.put("two", SAVE, &full);
    assert_eq!(env.auto_of().await, state("on", ""));
    env.play("two", 6, 600);
    let done = env.auto().await;
    assert_eq!((done["asks"][0]["why"].as_str(), done["asks"][0]["detail"]["less"].clone(), env.exp("one")), (Some("less"), json!(["gun-pack"]), 500));
    // 手动选了就换，换下来的整份留着
    env.sync(json!({})).await.unwrap();
    assert_eq!((env.exp("one"), env.bin().await), (600, vec![("rep".to_string(), 5)]));
    // 两边都装着时，是玩家自己用掉的，不用问
    write(env.user("two").join(r"mods\gun-pack\db\items.json"), format!("{{\"{MOD_ITEM}\":{{}}}}"));
    full = with_mod_item(save(SAVE, "a", 7, 700));
    env.put("two", SAVE, &full);
    env.auto().await;
    env.play("two", 8, 800);
    assert_eq!((count(&env.auto().await, "did"), env.exp("one")), (1, 800));
}

fn with_mail(mut v: Value, n: usize) -> Value {
    let mail: Vec<Value> = (0..n)
        .map(|i| json!({ "_id": format!("{:024x}", 100 + i), "uid": "54cb50c76803fa8b248b4571", "type": 4, "dt": 4_000_000_000i64, "maxStorageTime": 1000, "hasRewards": true, "rewardCollected": false,
            "systemData": { "soldItem": format!("item{i}"), "buyerNickname": "x" }, "items": { "stash": format!("{:024x}", 200 + i), "data": [{ "_id": format!("{:024x}", 300 + i), "_tpl": GUN }] } }))
        .collect();
    v["dialogues"] = json!({ "54cb50c76803fa8b248b4571": { "messages": mail } });
    v
}

/// 邮件里没领的东西：只有一边收到新的就带过去；要被换掉的那边有新的就先问
#[tokio::test]
async fn new_mail_attachments_are_not_dropped() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.auto().await;
    env.put("one", SAVE, &with_mail(save(SAVE, "a", 5, 500), 1));
    assert_eq!((env.auto().await["did"][0]["to"].as_str(), env.get("two", SAVE)), (Some("headless"), Some(with_mail(save(SAVE, "a", 5, 500), 1))));
    env.put("one", SAVE, &with_mail(save(SAVE, "a", 5, 500), 2));
    env.put("two", SAVE, &with_mail(save(SAVE, "a", 6, 600), 1));
    let done = env.auto().await;
    assert_eq!((done["asks"][0]["why"].as_str(), env.exp("one")), (Some("mail"), 500));
    // 上次同步时就有的，在一边领掉了，不算新的
    let env = Env::new().await;
    env.put("two", SAVE, &with_mail(save(SAVE, "a", 5, 500), 1));
    env.auto().await;
    env.play("two", 6, 600);
    assert_eq!((count(&env.auto().await, "did"), env.exp("one")), (1, 600));
}

/// 文件正被别的程序占着：不是坏了，等一会儿再试，什么都不改
#[tokio::test]
async fn a_busy_file_is_not_a_broken_one() {
    use std::os::windows::fs::OpenOptionsExt;
    let env = Env::new().await;
    env.play("one", 1, 10);
    env.play("two", 5, 500);
    env.settle().await;
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(env.file("one", SAVE)).unwrap();
    let done = env.auto().await;
    let all = env.list().await;
    drop(held);
    assert_eq!((done["retry"].as_bool(), count(&done, "did"), count(&done, "asks")), (Some(true), 0, 0));
    assert!(all["links"][SAVE].is_null() && all["saves"].as_array().unwrap().iter().any(|s| s["locked"] == true));

    // 成组的文件写不进去：存档还是旧的，记下没成，之后再试
    write(env.data("one", "mod.json"), "main");
    write(env.data("two", "mod.json"), "fika");
    env.sync(json!({})).await.unwrap();
    env.play("two", 6, 600);
    write(env.data("two", "mod.json"), "fika 2");
    let held = lock(env.data("one", "mod.json"));
    let done = env.auto().await;
    drop(held);
    assert_eq!((count(&done, "did"), env.exp("one"), std::fs::read_to_string(env.data("one", "mod.json")).unwrap().as_str()), (0, 500, "fika"));
    assert_eq!((count(&env.auto().await, "did"), env.exp("one")), (1, 600));
}

/// 同名、换版本都要用户决定
#[tokio::test]
async fn same_names_and_new_versions_ask() {
    let env = Env::new().await;
    env.login(&[SAVE]);
    env.put("one", OTHER, &save(OTHER, "a", 1, 50));
    env.play("two", 5, 500);
    let done = env.auto().await;
    assert_eq!((done["asks"][0]["why"].as_str(), done["asks"][0]["detail"]["same"]["id"].as_str(), env.file("one", SAVE).exists()), (Some("same"), Some(OTHER), false));

    let env = Env::new().await;
    env.spt("one", "5.0.0");
    env.play("two", 5, 500);
    let done = env.auto().await;
    assert_eq!((done["asks"][0]["why"].as_str(), env.file("one", SAVE).exists()), (Some("cross"), false));
}

/// 三处都有时：以前的 Fika 端是从现在这份接着玩的，先接过来，再让两端一样
#[tokio::test]
async fn an_old_fika_folder_catches_up_in_one_go() {
    let env = Env::new().await;
    env.play("one", 4, 400);
    env.auto().await;
    env.play("two", 9, 900);
    env.settle().await;
    env.spt("three", "4.1.5");
    std::fs::create_dir_all(env.user("three").join(r"mods\fika-server")).unwrap();
    env.put("three", SAVE, &save(SAVE, "a", 4, 400));
    follow(&env.paths, &json!({ "id": SAVE, "on": false })).await.unwrap();
    env.move_fika("three").await;
    follow(&env.paths, &json!({ "id": SAVE, "on": true })).await.unwrap();
    let done = env.auto().await;
    assert_eq!((count(&done, "did"), env.exp("three"), env.exp("one")), (2, 900, 900));
    assert_eq!(env.auto_of().await, state("on", ""));
}

/// 台账写坏了用上一次的，不会因此认不出谁是接着谁玩的
#[tokio::test]
async fn a_damaged_ledger_falls_back_to_the_last_good_one() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.auto().await;
    env.settle().await;
    env.play("two", 6, 600);
    env.auto().await;
    env.play("two", 7, 700);
    env.settle().await;
    std::fs::write(Ledger::path(&env.paths), "{ 写了一半").unwrap();
    let link = env.link().await;
    assert_eq!((link["state"].as_str(), link["guess"].as_bool()), (Some("ahead"), Some(false)));
    assert_eq!((count(&env.auto().await, "did"), env.exp("one")), (1, 700));
}

fn gun_pack(env: &Env, name: &str) {
    write(env.user(name).join(r"mods\gun-pack\db\items.json"), format!("{{\"{MOD_ITEM}\":{{}}}}"));
}

/// 还没决定用哪一份时，Fika 端重装过、存档没了：管理器留的副本是最后一份，不能被主端的旧进度盖掉
#[tokio::test]
async fn the_last_copy_survives_an_automatic_sync() {
    let env = Env::new().await;
    env.play("one", 1, 10);
    env.play("two", 9, 900);
    env.auto().await;
    assert_eq!(env.auto_of().await.0, "ask");
    std::fs::remove_dir_all(env.user("two").join("profiles")).unwrap();
    std::fs::create_dir_all(env.user("two").join("profiles")).unwrap();
    env.auto().await;
    assert_eq!((env.exp("two"), env.bin().await), (10, vec![("rep".to_string(), 9)]));
}

/// 坏掉的存档被换掉或删掉：副本里还有它最后一份好的，也进回收站
#[tokio::test]
async fn the_last_good_copy_of_a_broken_save_is_kept() {
    for delete in [false, true] {
        let env = Env::new().await;
        env.play("one", 1, 10);
        env.play("two", 9, 900);
        env.settle().await;
        std::fs::write(env.file("two", SAVE), "{\"info\":").unwrap();
        env.settle().await;
        if delete {
            remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["headless"] })).await.unwrap();
        } else {
            env.sync(json!({ "from": "main", "to": "headless", "confirm": true })).await.unwrap();
        }
        assert_eq!((env.bin().await.len(), env.bin().await.iter().filter(|b| b.1 == 9).count()), (2, 1), "坏的一份、好的一份（delete={delete}）");
    }
}

/// 不要以前 Fika 端的那份、那边的目录又已经删掉了：副本进回收站，还找得回来
#[tokio::test]
async fn a_copy_the_player_turned_down_goes_to_the_bin() {
    let env = Env::new().await;
    env.play("one", 4, 400);
    env.play("two", 9, 900);
    env.clear_fika().await;
    std::fs::remove_dir_all(env.root.join("two")).unwrap();
    assert_eq!(env.link().await["lead"], PAST);
    let done = env.sync(json!({ "from": "main", "to": PAST, "confirm": true })).await.unwrap();
    assert_eq!((done["left"].as_bool(), env.link().await.is_null(), env.bin().await), (Some(true), true, vec![("rep".to_string(), 9)]));
    let back = restore(&env.paths, &env.records, &json!({ "key": done["replaced"], "end": "main", "overwrite": true })).await.unwrap();
    assert_eq!((back["end"].as_str(), env.exp("one")), (Some("main"), 900));
}

/// 从以前的 Fika 端同步过来又换回：那边的还看得到，可以再选
#[tokio::test]
async fn undoing_a_sync_from_the_old_fika_folder_still_offers_it() {
    let env = Env::new().await;
    env.play("one", 4, 400);
    env.play("two", 9, 900);
    env.clear_fika().await;
    std::fs::remove_dir_all(env.root.join("two")).unwrap();
    env.sync(json!({ "from": PAST, "to": "main", "confirm": true })).await.unwrap();
    unsync(&env.paths, &env.records, &json!({ "id": SAVE })).await.unwrap();
    assert_eq!((env.exp("one"), env.link().await["lead"].as_str(), env.bin().await.len()), (400, Some(PAST), 0));
}

/// 换回时，另一端已经没有这份了：同步过来的那份先放进回收站
#[tokio::test]
async fn undoing_never_drops_the_only_copy() {
    let env = Env::new().await;
    env.play("one", 1, 10);
    env.play("two", 9, 900);
    env.sync(json!({ "from": "headless", "to": "main", "confirm": true })).await.unwrap();
    remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["headless"] })).await.unwrap();
    let key = env.list().await["bin"].as_array().unwrap().iter().find(|b| b["why"] == "del").unwrap()["key"].clone();
    purge(&env.paths, &json!({ "key": key })).await.unwrap();
    unsync(&env.paths, &env.records, &json!({ "id": SAVE })).await.unwrap();
    assert_eq!((env.exp("one"), env.bin().await), (10, vec![("rep".to_string(), 9)]));
}

/// 另一端的服务端开着时恢复了备份：等它停下，也不能用它的新进度盖掉刚恢复的
#[tokio::test]
async fn a_restore_is_respected_even_while_the_other_server_runs() {
    let env = Env::new().await;
    let config = load_config(&env.paths).await;
    let main = crate::config::require_project(&config, "main").unwrap();
    env.play("two", 5, 500);
    env.auto().await;
    let made = profile_backup::backup_profiles(&env.paths, "main", Path::new(&main.path), "手动备份").await.unwrap().unwrap();
    let id = made.dir.file_name().unwrap().to_string_lossy().to_string();
    env.play("two", 9, 900);
    env.auto().await;
    let mut server = env.run_server("two");
    let done = restore_backup(&env.paths, &env.records, &config, &main, &id, "").await;
    server.kill().unwrap();
    server.wait().unwrap();
    assert_eq!(done.unwrap()["followed"], json!({ "to": "headless", "ok": false, "same": false }));
    assert_eq!((count(&env.auto().await, "did"), env.exp("one"), env.exp("two")), (0, 500, 900));
    assert_eq!(env.auto_of().await, state("off", "back"));
}

/// 备份没能恢复：什么都没变，以前 Fika 端那份要照样提醒
#[tokio::test]
async fn a_failed_restore_decides_nothing() {
    let env = Env::new().await;
    env.play("one", 4, 400);
    env.play("two", 9, 900);
    env.clear_fika().await;
    let config = load_config(&env.paths).await;
    let main = crate::config::require_project(&config, "main").unwrap();
    assert!(restore_backup(&env.paths, &env.records, &config, &main, "没有这一份", "").await.is_err());
    assert_eq!(env.link().await["lead"], PAST);
}

/// 主端装着模组、Fika 端没装：修复 Fika 端时寄回的普通物品不算新邮件，主端的模组物品不能跟着没了
#[tokio::test]
async fn repairing_one_end_leaves_the_mod_items_on_the_other() {
    let env = Env::new().await;
    gun_pack(&env, "one");
    env.put("one", SAVE, &boxed(5, 500));
    env.put("two", SAVE, &boxed(5, 500));
    env.auto().await;
    let done = saves::fix(&env.paths, &env.records, &json!({ "id": SAVE, "end": "headless", "out": ["gun-pack"] })).await.unwrap();
    assert_eq!((done["mailed"].as_i64(), env.get("one", SAVE)), (Some(1), Some(boxed(5, 500))));
    assert_eq!((count(&env.auto().await, "did"), env.auto_of().await), (0, state("on", "")));

    // 接着在缺模组的那端改等级：带过去会少东西，不能悄悄换
    let ask = json!({ "id": SAVE, "end": "headless", "ops": [{ "op": "set", "path": "/characters/pmc/Info/Experience", "value": 600 }] });
    let done = saves::edit(&env.paths, &env.records, &ask).await.unwrap();
    assert_eq!((done["followed"].clone(), env.get("one", SAVE)), (json!({ "to": "main", "ok": false, "same": false }), Some(boxed(5, 500))));
    assert_eq!(count(&env.auto().await, "did"), 0);
}

/// 用管理器改的是耐久、昵称这些不算进度的内容，另一端也要跟着改
#[tokio::test]
async fn edits_that_are_not_progress_reach_both_ends_too() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.auto().await;
    let ask = json!({ "id": SAVE, "end": "main", "ops": [{ "op": "set", "path": "/characters/pmc/Info/Nickname", "value": "Heron" }] });
    let done = saves::edit(&env.paths, &env.records, &ask).await.unwrap();
    assert_eq!(done["followed"], json!({ "to": "headless", "ok": true, "same": false }));
    assert_eq!((env.get("two", SAVE), env.bin().await.len()), (env.get("one", SAVE), 0));
    assert_eq!(env.get("two", SAVE).unwrap()["characters"]["pmc"]["Info"]["Nickname"], "Heron");
}

/// 删掉过一端，后来又恢复了备份：不再算删掉的，也不会马上被另一端盖掉
#[tokio::test]
async fn a_save_brought_back_is_no_longer_deleted() {
    let env = Env::new().await;
    let config = load_config(&env.paths).await;
    let main = crate::config::require_project(&config, "main").unwrap();
    env.play("two", 5, 500);
    env.auto().await;
    let made = profile_backup::backup_profiles(&env.paths, "main", Path::new(&main.path), "手动备份").await.unwrap().unwrap();
    let id = made.dir.file_name().unwrap().to_string_lossy().to_string();
    remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["main"] })).await.unwrap();
    assert_eq!(env.auto_of().await, state("off", "del"));
    restore_backup(&env.paths, &env.records, &config, &main, &id, "").await.unwrap();
    assert_eq!(env.auto_of().await, state("on", ""));
    env.play("two", 7, 700);
    assert_eq!((count(&env.auto().await, "did"), env.exp("one")), (1, 700));

    remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["main"] })).await.unwrap();
    restore_backup(&env.paths, &env.records, &config, &main, &id, "").await.unwrap();
    assert_eq!((count(&env.auto().await, "did"), env.exp("one"), env.auto_of().await), (0, 500, state("off", "back")));
}

/// 保存新设置的那一刻，后台先看了一遍：以前 Fika 端的冲突不会消失，也不会再提醒一次
#[tokio::test]
async fn switching_folders_keeps_the_question_open() {
    let env = Env::new().await;
    env.play("one", 4, 400);
    env.play("two", 9, 900);
    assert_eq!(count(&env.auto().await, "news"), 1);
    let before = load_config(&env.paths).await;
    leaving(&env.paths, &before, &env.config("one", "")).await.unwrap();
    env.ends("one", "").await;
    let done = env.auto().await;
    assert_eq!((count(&done, "asks"), count(&done, "news"), done["asks"][0]["lead"].as_str()), (1, 0, Some(PAST)));
    switched(&env.paths, &env.records, &before, &load_config(&env.paths).await).await.unwrap();
    assert_eq!((count(&env.auto().await, "news"), env.exp("one")), (0, 400));
    // 又设回来：不当成以前的
    env.move_fika("two").await;
    assert!(Ledger::load(&env.paths).await.unwrap().past.is_empty());
}

/// 停下来问的事，服务端开着时也还是那件事，不会变成「等服务端停下自动同步」
#[tokio::test]
async fn an_open_question_stays_open_while_a_server_runs() {
    let env = Env::new().await;
    env.put("two", SAVE, &with_mod_item(save(SAVE, "a", 5, 500)));
    env.auto().await;
    let mut server = env.run_server("two");
    let auto = env.auto_of().await;
    server.kill().unwrap();
    server.wait().unwrap();
    assert_eq!(auto, state("ask", "mods"));
}

/// 不要以前 Fika 端的那份：文件没有变化，后台也要接着把选定的放到现在的 Fika 端
#[tokio::test]
async fn a_choice_is_acted_on_even_when_no_file_changed() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.auto().await;
    env.play("one", 6, 600);
    env.play("two", 9, 900);
    env.settle().await;
    env.spt("three", "4.1.5");
    std::fs::create_dir_all(env.user("three").join(r"mods\fika-server")).unwrap();
    env.move_fika("three").await;
    let config = load_config(&env.paths).await;
    watch(&env.paths, &env.records, &config).await;
    assert_eq!((env.auto_of().await.0.as_str(), env.exp("three")), ("ask", -1));
    env.sync(json!({ "from": "main", "to": PAST, "confirm": true })).await.unwrap();
    watch(&env.paths, &env.records, &config).await;
    assert_eq!(env.exp("three"), 600);
}

/// 在文件夹里直接放回一份旧的：管理器留的副本是那 9 局唯一的一份，先进回收站
#[tokio::test]
async fn an_old_file_put_back_never_costs_the_newer_copy() {
    let env = Env::new().await;
    env.play("two", 4, 400);
    env.settle().await;
    env.play("two", 9, 900);
    env.settle().await;
    env.play("two", 4, 400);
    env.settle().await;
    assert_eq!(env.bin().await, [("rep".to_string(), 9)]);
}

/// 一端换回旧的以后又接着玩：局数再多，也没有另一端那几局，不能自动盖掉
#[tokio::test]
async fn progress_after_going_back_does_not_replace_the_other_end() {
    let env = Env::new().await;
    env.play("two", 9, 900);
    env.auto().await;
    env.settle().await;
    env.play("one", 5, 500);
    env.settle().await;
    env.play("one", 12, 1200);
    env.settle().await;
    let link = env.link().await;
    assert_eq!((link["state"].as_str(), link["lost"].as_bool()), (Some("ahead"), Some(true)), "{link}");
    assert_eq!((count(&env.auto().await, "did"), env.exp("two")), (0, 900));
}

/// 两端都没装那个模组：在一端移出，另一端跟着移出，不算少了东西
#[tokio::test]
async fn removing_a_missing_mod_takes_the_other_end_along() {
    let env = Env::new().await;
    for name in ["one", "two"] {
        env.put(name, SAVE, &with_mod_item(save(SAVE, "a", 5, 500)));
    }
    env.auto().await;
    let done = saves::fix(&env.paths, &env.records, &json!({ "id": SAVE, "end": "headless", "out": [""] })).await.unwrap();
    assert_eq!(done["followed"]["ok"], true);
    assert!(!env.get("one", SAVE).unwrap().to_string().contains(MOD_ITEM));
    assert_eq!(env.auto_of().await, state("on", ""));
}

/// 恢复整端的备份时，有冲突的那个存档没有变：照样提醒，不当成用户恢复过
#[tokio::test]
async fn restoring_unchanged_saves_keeps_the_question() {
    let env = Env::new().await;
    env.login(&[SAVE, OTHER]);
    let config = load_config(&env.paths).await;
    let main = crate::config::require_project(&config, "main").unwrap();
    env.play("one", 4, 400);
    env.play("two", 9, 900);
    env.put("one", OTHER, &save(OTHER, "b", 2, 200));
    assert_eq!((env.auto().await["asks"][0]["why"].as_str(), env.auto_of().await), (Some("guess"), state("ask", "guess")));
    let made = profile_backup::backup_profiles(&env.paths, "main", Path::new(&main.path), "手动备份").await.unwrap().unwrap();
    let id = made.dir.file_name().unwrap().to_string_lossy().to_string();
    env.put("one", OTHER, &save(OTHER, "b", 3, 300));
    env.auto().await;
    restore_backup(&env.paths, &env.records, &config, &main, &id, "").await.unwrap();
    assert_eq!(env.auto_of().await, state("ask", "guess"));
    assert_eq!((env.get("one", OTHER), env.get("two", OTHER)), (Some(save(OTHER, "b", 2, 200)), Some(save(OTHER, "b", 2, 200))), "变了的那个两端一起换");
}

/// 现在的两端已经一样了，以前 Fika 端有别处没有的进度时还要提
#[tokio::test]
async fn the_old_fika_folder_is_still_mentioned_once_both_ends_match() {
    let env = Env::new().await;
    env.play("one", 4, 400);
    env.play("two", 9, 900);
    env.spt("three", "4.1.5");
    std::fs::create_dir_all(env.user("three").join(r"mods\fika-server")).unwrap();
    env.settle().await;
    env.move_fika("three").await;
    env.put("three", SAVE, &save(SAVE, "a", 4, 400));
    env.settle().await;
    let link = env.link().await;
    assert_eq!((link["lead"].as_str(), link["state"].as_str(), link["auto"].as_str()), (Some(PAST), Some("ahead"), Some("ask")), "{link}");
}

/// 换回到一半失败：存档已经换掉了，回收站里那份就是最后一份，要留着
#[tokio::test]
async fn an_undo_that_stops_halfway_keeps_the_last_copy() {
    let env = Env::new().await;
    env.play("one", 1, 10);
    env.play("two", 9, 900);
    write(env.data("one", "z.json"), "main z");
    write(env.data("two", "z.json"), "fika z");
    env.sync(json!({ "from": "headless", "to": "main", "confirm": true })).await.unwrap();
    remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["headless"] })).await.unwrap();
    let key = env.list().await["bin"].as_array().unwrap().iter().find(|b| b["why"] == "del").unwrap()["key"].clone();
    purge(&env.paths, &json!({ "key": key })).await.unwrap();
    let busy = lock(env.data("one", "z.json"));
    assert!(unsync(&env.paths, &env.records, &json!({ "id": SAVE })).await.is_err());
    drop(busy);
    let nines = |b: &Vec<(String, i64)>| b.iter().filter(|b| b.1 == 9).count();
    assert!(env.exp("one") == 900 || nines(&env.bin().await) == 1);
    unsync(&env.paths, &env.records, &json!({ "id": SAVE })).await.unwrap();
    assert_eq!((env.exp("one"), nines(&env.bin().await)), (10, 1));
}

/// 要换掉的存档被占着：没换成，回收站里不留多余的一份
#[tokio::test]
async fn a_failed_replacement_leaves_nothing_in_the_bin() {
    let env = Env::new().await;
    env.play("one", 1, 10);
    env.play("two", 9, 900);
    let done = env.sync(json!({ "from": "headless", "to": "main", "confirm": true })).await.unwrap();
    env.spt("old", "4.1.5");
    env.put("old", SAVE, &save(SAVE, "a", 3, 90));
    let dir = env.root.join("old").to_string_lossy().to_string();
    let before = env.bin().await;
    let busy = lock(env.file("one", SAVE));
    let back = restore(&env.paths, &env.records, &json!({ "key": done["replaced"], "end": "main", "overwrite": true })).await;
    let bring = saves::bring(&env.paths, &env.records, &json!({ "id": SAVE, "dir": dir, "target": "main", "overwrite": true })).await;
    drop(busy);
    assert!(back.is_err() && bring.is_err());
    assert_eq!((env.exp("one"), env.bin().await), (900, before));
}

/// 只删掉管理器留的副本：和现在的两端没有关系，以后照常自动同步
#[tokio::test]
async fn deleting_the_kept_copy_does_not_stop_the_sync() {
    let env = Env::new().await;
    env.play("one", 4, 400);
    env.play("two", 9, 900);
    env.clear_fika_now().await;
    std::fs::remove_dir_all(env.root.join("two")).unwrap();
    remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": [PAST] })).await.unwrap();
    env.spt("three", "4.1.5");
    std::fs::create_dir_all(env.user("three").join(r"mods\fika-server")).unwrap();
    env.move_fika("three").await;
    assert_eq!((count(&env.auto().await, "did"), env.exp("three")), (1, 400));
}

/// 一个存档的附加数据读不到：别的存档照样留副本，也不会当成没有副本
#[tokio::test]
async fn one_unreadable_file_does_not_cost_the_other_copies() {
    use std::os::windows::fs::OpenOptionsExt;
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.put("two", OTHER, &save(OTHER, "b", 8, 800));
    write(env.data("two", "z.json"), "1");
    let busy = std::fs::OpenOptions::new().read(true).share_mode(0).open(env.data("two", "z.json")).unwrap();
    let _ = refresh(&env.paths, &load_config(&env.paths).await).await;
    drop(busy);
    let key = win_key(&env.root.join("two").to_string_lossy());
    let kept = copied(&copies(&env.paths, &key));
    assert!(kept.contains_key(SAVE) && kept.contains_key(OTHER), "{kept:?}");
    env.settle().await;
    assert!(copies(&env.paths, &key).join("profileData").join(SAVE).join("z.json").is_file(), "下次补上");
}

/// 只有一个存档的人在启动器里删掉它：服务端自己的备份里还有，说明没有重装过，不放回来
#[tokio::test]
async fn the_only_save_deleted_in_the_launcher_stays_deleted() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.auto().await;
    write(env.user("one").join(r"profiles\backups\2026-12-24_10-00-00").join(format!("{SAVE}.json")), "{}");
    std::fs::remove_file(env.file("one", SAVE)).unwrap();
    assert_eq!((count(&env.auto().await, "did"), env.exp("one"), env.auto_of().await), (0, -1, state("off", "del")));
}

/// 两端版本一样，只是存档刚从旧版带进来、还没换算：照常在另一端也放一份，从哪边启动就由哪边换算
#[tokio::test]
async fn a_save_that_is_not_converted_yet_reaches_both_ends() {
    let env = Env::new().await;
    env.spt("one", "5.0.0");
    env.spt("two", "5.0.0");
    env.play("two", 5, 500);
    let done = env.auto().await;
    assert_eq!((count(&done, "did"), count(&done, "asks"), env.exp("one")), (1, 0, 500));
    // Fika 端的服务端先换算、接着玩：主端那份旧格式的照样跟上
    let mut now = save(SAVE, "a", 5, 450);
    now["spt"]["version"] = json!("5.0.0");
    env.put("two", SAVE, &now);
    assert_eq!(count(&env.auto().await, "asks"), 0);
    let mut now = save(SAVE, "a", 6, 550);
    now["spt"]["version"] = json!("5.0.0");
    env.put("two", SAVE, &now);
    assert_eq!((count(&env.auto().await, "did"), env.exp("one"), env.auto_of().await), (1, 550, state("on", "")));
}

/// 恢复过旧的一份，后来又决定用新的：恢复的那份也留在回收站里
#[tokio::test]
async fn a_restored_save_is_kept_when_the_player_changes_their_mind() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.auto().await;
    env.play("two", 9, 900);
    env.auto().await;
    env.play("one", 5, 500);
    env.auto().await;
    assert_eq!(env.auto_of().await, state("off", "back"));
    env.sync(json!({ "from": "headless", "to": "main", "confirm": true })).await.unwrap();
    assert_eq!((env.exp("one"), env.auto_of().await), (900, state("on", "")));
    assert!(env.bin().await.contains(&("rep".to_string(), 5)));
}

/// 换回的必须是用户看到的那一次
#[tokio::test]
async fn undo_only_takes_back_the_sync_on_screen() {
    let env = Env::new().await;
    env.play("one", 1, 10);
    env.play("two", 9, 900);
    env.sync(json!({ "from": "headless", "to": "main", "confirm": true })).await.unwrap();
    assert!(unsync(&env.paths, &env.records, &json!({ "id": SAVE, "end": "headless" })).await.is_err());
    assert_eq!(env.exp("one"), 900);
    unsync(&env.paths, &env.records, &json!({ "id": SAVE, "end": "main" })).await.unwrap();
    assert_eq!(env.exp("one"), 10);
}

/// 回收站里有没有带着模组物品的那份
fn bin_has_mod_item(env: &Env) -> bool {
    walkdir::WalkDir::new(env.paths.data_dir.join("save-bin")).into_iter().flatten().any(|e| {
        e.file_name().to_string_lossy() == format!("{SAVE}.json") && e.depth() == 2 && std::fs::read_to_string(e.path()).unwrap().contains(MOD_ITEM)
    })
}

/// Fika 端的带着模组物品，主端的移出过
async fn one_end_without_the_mod(env: &Env) {
    gun_pack(env, "two");
    env.put("two", SAVE, &with_mod_item(save(SAVE, "a", 5, 500)));
    env.auto().await;
    assert_eq!(env.sync(json!({ "out": ["gun-pack"] })).await.unwrap()["ok"], true);
    assert_eq!(env.auto_of().await, state("on", ""));
}

/// 主端那份移出过模组物品：Fika 端完整的那份没了、坏了、删了，都不能当成主端已经有了
#[tokio::test]
async fn the_copy_with_mod_items_is_never_covered_by_the_shorter_one() {
    for how in ["emptied", "broken", "deleted"] {
        let env = Env::new().await;
        one_end_without_the_mod(&env).await;
        assert!(!bin_has_mod_item(&env));
        if how == "emptied" {
            std::fs::remove_dir_all(env.user("two").join("profiles")).unwrap();
            std::fs::create_dir_all(env.user("two").join("profiles")).unwrap();
            assert_eq!(count(&env.auto().await, "did"), 1);
        } else {
            std::fs::write(env.file("two", SAVE), "{\"info\":").unwrap();
            if how == "broken" {
                env.sync(json!({ "from": "main", "to": "headless", "confirm": true })).await.unwrap();
            } else {
                remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["headless"] })).await.unwrap();
            }
        }
        assert!(bin_has_mod_item(&env), "{how}");
    }
}

/// 两端是同一版，但主端少几件模组物品：主端改昵称、收到新邮件，都不能悄悄盖掉完整的那份
#[tokio::test]
async fn the_shorter_copy_never_quietly_replaces_the_whole_one() {
    let env = Env::new().await;
    one_end_without_the_mod(&env).await;
    gun_pack(&env, "one");
    let ask = json!({ "id": SAVE, "end": "main", "ops": [{ "op": "set", "path": "/characters/pmc/Info/Nickname", "value": "Heron" }] });
    let done = saves::edit(&env.paths, &env.records, &ask).await.unwrap();
    assert_eq!(done["followed"], json!({ "to": "headless", "ok": false, "same": true }));
    env.put("one", SAVE, &with_mail(save(SAVE, "a", 5, 500), 1));
    let done = env.auto().await;
    assert_eq!((count(&done, "did"), done["asks"][0]["why"].as_str(), done["asks"][0]["lead"].as_str()), (0, Some("lost"), Some("main")));
    assert!(env.get("two", SAVE).unwrap().to_string().contains(MOD_ITEM));
}

/// 以前的 Fika 目录是更新的 SPT，那份带不回来：不能挡住主端和现在的 Fika 端
#[tokio::test]
async fn a_newer_old_fika_folder_does_not_block_the_two_ends() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.auto().await;
    env.spt("two", "5.0.0");
    let mut now = save(SAVE, "a", 7, 700);
    now["spt"]["version"] = json!("5.0.0");
    env.put("two", SAVE, &now);
    env.auto().await;
    assert_eq!(env.auto_of().await, state("ask", "newer"));
    env.spt("three", "4.1.5");
    std::fs::create_dir_all(env.user("three").join(r"mods\fika-server")).unwrap();
    env.move_fika("three").await;
    env.auto().await;
    assert_eq!((env.exp("three"), env.auto_of().await), (500, state("on", "")));
    env.play("one", 8, 800);
    env.auto().await;
    assert_eq!((env.exp("three"), env.get("two", SAVE)), (800, Some(now)));
}

/// 回收站里那份是坏的，不能当成已经留过这份进度
#[tokio::test]
async fn a_broken_save_in_the_bin_does_not_count_as_kept() {
    let env = Env::new().await;
    let config = load_config(&env.paths).await;
    let fika = crate::config::require_project(&config, "headless").unwrap();
    env.play("two", 5, 500);
    env.auto().await;
    let made = profile_backup::backup_profiles(&env.paths, "headless", Path::new(&fika.path), "手动备份").await.unwrap().unwrap();
    let id = made.dir.file_name().unwrap().to_string_lossy().to_string();
    env.play("two", 9, 900);
    env.auto().await;
    std::fs::write(env.file("two", SAVE), "{\"info\":").unwrap();
    env.sync(json!({ "from": "main", "to": "headless", "confirm": true })).await.unwrap();
    restore_backup(&env.paths, &env.records, &config, &fika, &id, "").await.unwrap();
    assert_eq!((env.exp("one"), env.exp("two")), (500, 500));
    assert!(env.bin().await.contains(&("rep".to_string(), 9)), "{:?}", env.bin().await);
}

/// 以前 Fika 端那份看不出是不是同一路进度：主端的数字超过它，也还要问，不能就这样不见了
#[tokio::test]
async fn an_undecided_old_copy_stays_until_the_player_decides() {
    let env = Env::new().await;
    env.play("one", 3, 300);
    env.play("two", 9, 900);
    env.auto().await;
    env.clear_fika_now().await;
    std::fs::remove_dir_all(env.root.join("two")).unwrap();
    env.play("one", 12, 1200);
    env.auto().await;
    let link = env.link().await;
    assert_eq!((link["lead"].as_str(), link["to"].as_str(), env.auto_of().await), (Some("main"), Some(PAST), state("ask", "guess")));
    let done = env.sync(json!({ "from": "main", "to": PAST, "confirm": true })).await.unwrap();
    assert_eq!((done["left"].as_bool(), env.link().await.is_null(), env.bin().await), (Some(true), true, vec![("rep".to_string(), 9)]));
}

/// 在启动器或文件夹里删掉一端以后，又把自动同步打开：放回去，不会自己又关上
#[tokio::test]
async fn turning_the_sync_on_again_brings_a_deleted_save_back() {
    let env = Env::new().await;
    env.login(&[SAVE, OTHER]);
    env.play("two", 5, 500);
    env.put("two", OTHER, &save(OTHER, "b", 8, 800));
    env.auto().await;
    std::fs::remove_file(env.file("one", SAVE)).unwrap();
    env.auto().await;
    assert_eq!(env.auto_of().await, state("off", "del"));
    follow(&env.paths, &json!({ "id": SAVE, "on": true })).await.unwrap();
    assert_eq!((count(&env.auto().await, "did"), env.exp("one"), env.auto_of().await), (1, 500, state("on", "")));
}

/// 一端在原位置重装过：自己的几个存档都要放回去，不能只放第一个、别的当成用户删掉的
#[tokio::test]
async fn every_save_comes_back_after_a_reinstall() {
    let env = Env::new().await;
    env.login(&[SAVE, OTHER]);
    env.play("two", 5, 500);
    env.put("two", OTHER, &save(OTHER, "b", 8, 800));
    env.auto().await;
    let again = || {
        std::fs::remove_dir_all(env.user("one")).unwrap();
        std::fs::create_dir_all(env.user("one").join("profiles")).unwrap();
    };
    again();
    assert_eq!((count(&env.auto().await, "did"), env.exp("one"), env.get("one", OTHER).is_some()), (2, 500, true));

    // 其中一个用到了还没装的模组，先停着：另一个放回去以后，它也不算删掉的
    gun_pack(&env, "one");
    gun_pack(&env, "two");
    env.put("two", SAVE, &with_mod_item(save(SAVE, "a", 6, 600)));
    env.auto().await;
    again();
    for _ in 0..2 {
        env.auto().await;
        assert_eq!((env.auto_of().await, env.get("one", OTHER).is_some()), (state("ask", "mods"), true));
    }
    gun_pack(&env, "one");
    env.auto().await;
    assert_eq!((env.exp("one"), env.auto_of().await), (600, state("on", "")));
}

/// 还没选用哪一份就换了主端目录：不能当成新主端没有，直接用 Fika 端那份
#[tokio::test]
async fn an_open_conflict_survives_a_new_main_folder() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.auto().await;
    env.play("one", 7, 700);
    env.play("two", 8, 800);
    assert_eq!(env.auto().await["asks"][0]["why"], "fork");
    env.spt("new", "4.1.5");
    env.ends("new", "two").await;
    assert_eq!((count(&env.auto().await, "did"), env.file("new", SAVE).exists(), env.auto_of().await), (0, false, state("ask", "older")));
    assert_eq!(env.link().await["apart"], true);
    env.sync(json!({})).await.unwrap();
    assert_eq!((env.exp("new"), env.exp("one"), env.auto_of().await), (800, 700, state("on", "")));

    // 本来就一样的，换了目录照常放一份
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.auto().await;
    env.spt("new", "4.1.5");
    env.ends("new", "two").await;
    assert_eq!((count(&env.auto().await, "did"), env.exp("new")), (1, 500));
}

/// 两端一起删掉又撤销：和删除以前一样，冲突还是冲突，自己关掉的自动同步还是关着
#[tokio::test]
async fn undoing_a_delete_puts_both_ends_back_as_they_were() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.auto().await;
    env.play("one", 7, 700);
    env.play("two", 8, 800);
    env.auto().await;
    for off in [false, true] {
        if off {
            follow(&env.paths, &json!({ "id": SAVE, "on": false })).await.unwrap();
        }
        let before = env.auto_of().await;
        let gone = remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["headless", "main"] })).await.unwrap();
        assert_eq!((env.exp("one"), env.exp("two"), env.link().await.is_null()), (-1, -1, true));
        restore(&env.paths, &env.records, &json!({ "list": gone["removed"] })).await.unwrap();
        assert_eq!((count(&env.auto().await, "did"), env.exp("one"), env.exp("two")), (0, 700, 800));
        assert_eq!((env.auto_of().await, env.link().await["state"].as_str(), env.bin().await.len()), (before, Some("fork"), 0));
    }
    // 只删了一端又撤销，也一样
    let gone = remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["main"] })).await.unwrap();
    env.play("one", 1, 1);
    assert!(restore(&env.paths, &env.records, &json!({ "list": gone["removed"] })).await.unwrap_err().error.contains("回收站"));
    assert_eq!((env.exp("one"), env.bin().await.len()), (1, 1), "那边又有了别的，不去盖它");
}

/// 删掉的存档，对局记录跟着进回收站：以后从另一端同步过来，不会混进它的对局
#[tokio::test]
async fn raid_records_leave_with_the_deleted_save() {
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.auto().await;
    env.play("one", 6, 600);
    env.play("two", 8, 800);
    env.put_raids("main", &[1, 6]);
    env.put_raids("headless", &[1, 7, 8]);
    let gone = remove(&env.paths, &env.records, &json!({ "id": SAVE, "ends": ["main"] })).await.unwrap();
    assert!(env.raids("main").is_empty());
    env.sync(json!({})).await.unwrap();
    assert_eq!(env.raids("main"), [1, 7, 8]);
    restore(&env.paths, &env.records, &json!({ "key": gone["removed"][0]["key"], "end": "main", "overwrite": true })).await.unwrap();
    assert_eq!(env.raids("main"), [1, 6]);

    // 给同名的让位时也一样，换回同步前的样子会一起回来
    let env = Env::new().await;
    env.play("two", 5, 500);
    env.put("one", OTHER, &save(OTHER, "a", 2, 200));
    let record = record_file(&env.paths, "main", OTHER);
    write(record.clone(), json!({ "last": null, "raids": [{ "side": "pmc", "start": 2 }] }).to_string());
    env.sync(json!({ "from": "headless", "to": "main", "same": "bin" })).await.unwrap();
    assert!(!record.exists());
    unsync(&env.paths, &env.records, &json!({ "id": SAVE })).await.unwrap();
    assert!(env.file("one", OTHER).exists() && std::fs::read_to_string(&record).unwrap().contains("\"start\":2"));
}

/// 连着别的电脑上的服务端时，本机的存档先放着；改回来以后接着自动同步
#[tokio::test]
async fn rests_while_the_server_is_on_another_computer() {
    let env = Env::new().await;
    env.play("one", 0, 0);
    env.play("two", 5, 500);
    let mut config = load_config(&env.paths).await;
    (config.remote_server, config.remote_address) = (true, "192.168.1.20:6969".into());
    crate::config::save_config(&env.paths, &config).await.unwrap();
    let done = env.auto().await;
    assert_eq!((count(&done, "did"), env.exp("one"), env.auto_of().await), (0, 0, state("rest", "")));
    assert_eq!(watch(&env.paths, &env.records, &config).await, json!({}));
    config.remote_server = false;
    crate::config::save_config(&env.paths, &config).await.unwrap();
    assert_eq!((count(&env.auto().await, "did"), env.exp("one")), (1, 500));
}

/// 改成只当服务器：先把进度带到主端；当服务器期间不自动同步；换回来以后接着同步
#[tokio::test]
async fn changing_the_role_keeps_both_ends_in_step() {
    let env = Env::new().await;
    env.play("one", 0, 0);
    env.play("two", 5, 500);
    let before = load_config(&env.paths).await;
    let mut config = before.clone();
    crate::role::to_server(&env.paths, &mut config, &before.headless_path).await.unwrap();
    leaving(&env.paths, &before, &config).await.unwrap();
    crate::config::save_config(&env.paths, &config).await.unwrap();
    switched(&env.paths, &env.records, &before, &config).await.unwrap();
    assert_eq!(env.exp("one"), 500, "换之前先同步好");

    env.play("two", 7, 700);
    assert_eq!((count(&env.auto().await, "did"), env.exp("one")), (0, 500));
    let rows = env.list().await;
    let ends: Vec<_> = rows["saves"].as_array().unwrap().iter().map(|s| s["end"].as_str().unwrap().to_string()).collect();
    assert_eq!((ends, env.link().await.is_null()), (vec!["main".to_string()], true), "只有服务器这一个目录");

    let server = config.clone();
    crate::role::to_play(&env.paths, &mut config, &before.main_path).await.unwrap();
    leaving(&env.paths, &server, &config).await.unwrap();
    crate::config::save_config(&env.paths, &config).await.unwrap();
    switched(&env.paths, &env.records, &server, &config).await.unwrap();
    assert_eq!((config.headless_path.as_str(), count(&env.auto().await, "did"), env.exp("one")), (before.headless_path.as_str(), 1, 700));
}
