//! 上报过的问题：只记标题、时间、文件数和编号，存在本机，方便以后追问时找回编号。

use crate::error::AppResult;
use crate::paths::Paths;
use crate::util::{now_iso, read_json_safe, write_json_atomic};
use serde_json::{json, Value};
use std::path::PathBuf;
use tokio::sync::Mutex;

const KEEP: usize = 50;
static LOCK: Mutex<()> = Mutex::const_new(());

fn file(paths: &Paths) -> PathBuf {
    paths.data_dir.join("reports.json")
}

/// 新的在前
pub async fn list(paths: &Paths) -> Value {
    read_json_safe(file(paths)).await.and_then(|v| v.get("items").cloned()).filter(Value::is_array).unwrap_or_else(|| json!([]))
}

pub async fn add(paths: &Paths, id: &str, title: &str, files: usize) -> AppResult<()> {
    if id.is_empty() {
        return Ok(());
    }
    let _one = LOCK.lock().await;
    let mut items = list(paths).await.as_array().cloned().unwrap_or_default();
    let title: String = title.trim().chars().take(120).collect();
    items.insert(0, json!({ "id": id, "title": title, "at": now_iso(), "files": files }));
    items.truncate(KEEP);
    write_json_atomic(file(paths), &json!({ "items": items })).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn newest_first_and_no_more_than_fifty() {
        let dir = std::env::temp_dir().join(format!("spt-receipts-{}", crate::util::uid()));
        let paths = Paths::new(dir.clone(), dir.join("data"));
        assert_eq!(list(&paths).await, json!([]));
        add(&paths, "", "没有编号的不记", 1).await.unwrap();
        for i in 0..52 {
            add(&paths, &format!("id-{i}"), " 启动后闪退 ", 3).await.unwrap();
        }
        let items = list(&paths).await;
        assert_eq!(items.as_array().unwrap().len(), KEEP);
        assert_eq!((&items[0]["id"], &items[0]["title"], &items[0]["files"]), (&json!("id-51"), &json!("启动后闪退"), &json!(3)));
        let _ = std::fs::remove_dir_all(dir);
    }
}
