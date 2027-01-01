//! 模组方案：记下哪些模组开着、哪些关着，之后一次换过去。只记开关，不复制也不删除文件。
//!
//! 每一套 SPT 各有各的方案，按主端目录分开。开关本身由界面算好差异后调用 `toggle_mods`。

use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::write_json_atomic;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use tokio::sync::Mutex;

/// 「端|组件|模组」→ 开着还是关着
type Map = BTreeMap<String, bool>;

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Plan {
    id: String,
    name: String,
    used_at: String,
    map: Map,
}

/// 「全部关闭」之前的状态
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Off {
    count: u32,
    map: Map,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Set {
    /// 正在用哪个方案
    cur: String,
    off: Option<Off>,
    plans: Vec<Plan>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Book {
    schema: u32,
    sets: BTreeMap<String, Set>,
}

static LOCK: Mutex<()> = Mutex::const_new(());

const MAX_PLANS: usize = 50;
const MAX_NAME: usize = 40;
const MAX_KEYS: usize = 8000;

fn file(paths: &Paths) -> PathBuf {
    paths.data_dir.join("mod-plans.json")
}

/// 同一个目录写法不同（大小写、末尾的斜杠）时也认得
fn set_key(main: &str) -> String {
    main.trim().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

async fn read(paths: &Paths) -> AppResult<Book> {
    let bytes = match tokio::fs::read(file(paths)).await {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Book::default()),
        Err(err) => return Err(AppError::new(format!("读取模组方案失败: {err}"))),
    };
    serde_json::from_slice(&bytes).map_err(|err| AppError::new(format!("模组方案文件损坏，没有读出来: {err}")))
}

fn checked(set: Set) -> AppResult<Set> {
    if set.plans.len() > MAX_PLANS {
        return Err(AppError::new(format!("最多存 {MAX_PLANS} 个方案，先删掉不用的")));
    }
    for plan in &set.plans {
        let len = plan.name.trim().chars().count();
        if plan.id.is_empty() || len == 0 || len > MAX_NAME {
            return Err(AppError::new("方案名称不能为空，也不能太长"));
        }
    }
    let maps = set.plans.iter().map(|p| &p.map).chain(set.off.iter().map(|o| &o.map));
    if maps.into_iter().any(|map| map.len() > MAX_KEYS) {
        return Err(AppError::new("模组太多，方案存不下"));
    }
    Ok(set)
}

pub async fn load(paths: &Paths, main: &str) -> AppResult<Value> {
    let mut book = read(paths).await?;
    Ok(json!({ "main": main, "set": book.sets.remove(&set_key(main)).unwrap_or_default() }))
}

pub async fn save(paths: &Paths, main: &str, set: &Value) -> AppResult<Value> {
    let set = checked(serde_json::from_value(set.clone()).map_err(|err| AppError::new(format!("方案内容不对: {err}")))?)?;
    let _one = LOCK.lock().await;
    let mut book = match read(paths).await {
        Ok(book) => book,
        // 损坏的文件留一份再重新开始，不悄悄盖掉
        Err(_) => {
            let _ = tokio::fs::rename(file(paths), paths.data_dir.join("mod-plans.broken.json")).await;
            Book::default()
        }
    };
    book.schema = 1;
    book.sets.insert(set_key(main), set);
    write_json_atomic(file(paths), &serde_json::to_value(&book)?).await?;
    Ok(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> (PathBuf, Paths) {
        let dir = std::env::temp_dir().join(format!("spt-plans-{}", crate::util::uid()));
        (dir.clone(), Paths::new(dir.clone(), dir.join("data")))
    }

    fn set(name: &str) -> Value {
        json!({ "cur": "a", "off": null, "plans": [{ "id": "a", "name": name, "usedAt": "2026-12-31T00:00:00Z", "map": { "main|client|sain": true } }] })
    }

    #[tokio::test]
    async fn each_spt_keeps_its_own_plans() {
        let (dir, paths) = temp();
        save(&paths, r"E:\Games\SPT", &set("联机")).await.unwrap();
        save(&paths, r"D:\SPT-5", &set("单机")).await.unwrap();
        // 同一个目录，写法不同
        assert_eq!(load(&paths, "e:/games/spt/").await.unwrap()["set"]["plans"][0]["name"], "联机");
        assert_eq!(load(&paths, r"D:\SPT-5").await.unwrap()["set"]["plans"][0]["map"]["main|client|sain"], true);
        assert_eq!(load(&paths, r"F:\new").await.unwrap()["set"]["plans"], json!([]));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn bad_input_is_refused_and_a_broken_file_is_kept_aside() {
        let (dir, paths) = temp();
        assert!(save(&paths, "x", &set("  ")).await.is_err());
        assert!(save(&paths, "x", &set(&"长".repeat(41))).await.is_err());
        assert!(save(&paths, "x", &json!({ "plans": "?" })).await.is_err());
        assert!(!file(&paths).exists());
        std::fs::create_dir_all(&paths.data_dir).unwrap();
        std::fs::write(file(&paths), "{坏了").unwrap();
        assert!(load(&paths, "x").await.is_err());
        save(&paths, "x", &set("新的")).await.unwrap();
        assert_eq!(load(&paths, "x").await.unwrap()["set"]["plans"][0]["name"], "新的");
        assert_eq!(std::fs::read_to_string(paths.data_dir.join("mod-plans.broken.json")).unwrap(), "{坏了");
        let _ = std::fs::remove_dir_all(dir);
    }
}
