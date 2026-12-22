//! 对话记录：每段对话一个文件，放在 `<data>/ai/chats/`。附件内容不保存，只留文件名。

use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{now_iso, read_json_safe, uid, write_json_atomic};
use serde_json::{json, Value};
use std::path::PathBuf;

fn dir(paths: &Paths) -> PathBuf {
    paths.data_dir.join("ai").join("chats")
}

fn file(paths: &Paths, id: &str) -> AppResult<PathBuf> {
    if id.len() < 8 || id.len() > 40 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(AppError::new("无效的对话编号"));
    }
    Ok(dir(paths).join(format!("{id}.json")))
}

/// 对话列表，最近的在前。
pub async fn list(paths: &Paths) -> AppResult<Value> {
    let mut out: Vec<Value> = Vec::new();
    if let Ok(mut entries) = tokio::fs::read_dir(dir(paths)).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            if entry.path().extension().is_none_or(|e| e != "json") {
                continue;
            }
            if let Some(chat) = read_json_safe(entry.path()).await {
                out.push(json!({ "id": chat["id"], "title": chat["title"], "updatedAt": chat["updatedAt"] }));
            }
        }
    }
    out.sort_by(|a, b| b["updatedAt"].as_str().cmp(&a["updatedAt"].as_str()));
    Ok(json!({ "chats": out }))
}

pub async fn load(paths: &Paths, id: &str) -> AppResult<Value> {
    read_json_safe(file(paths, id)?).await.ok_or_else(|| AppError::new("这段对话已经不在了"))
}

/// 附件的数据很大，也可能包含隐私，保存前去掉。
fn drop_data(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if map.get("type").and_then(Value::as_str) == Some("media") || map.contains_key("mimeType") {
                map.remove("data");
            }
            map.values_mut().for_each(drop_data);
        }
        Value::Array(list) => list.iter_mut().for_each(drop_data),
        _ => {}
    }
}

/// 保存对话，返回编号。没有编号时新建。
pub async fn save(paths: &Paths, body: Value) -> AppResult<Value> {
    let id = body.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(uid);
    let target = file(paths, &id)?;
    let title: String = body.get("title").and_then(Value::as_str).unwrap_or("").trim().chars().take(60).collect();
    let mut messages = body.get("messages").cloned().unwrap_or_else(|| json!([]));
    drop_data(&mut messages);
    let at = now_iso();
    let chat = json!({
        "id": id,
        "title": if title.is_empty() { "新对话".to_string() } else { title },
        "updatedAt": at,
        "model": body.get("model"),
        // 同一段对话一直用开始时的系统提示：有的模型会核对前文，变了就拒绝
        "system": body.get("system"),
        "env": body.get("env"),
        "messages": messages,
    });
    write_json_atomic(target, &chat).await?;
    Ok(json!({ "id": id, "updatedAt": at }))
}

pub async fn delete(paths: &Paths, id: &str) -> AppResult<Value> {
    let target = file(paths, id)?;
    if tokio::fs::try_exists(&target).await.unwrap_or(false) {
        tokio::fs::remove_file(target).await?;
    }
    Ok(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn chats_are_saved_without_attachments() {
        let root = std::env::temp_dir().join(format!("spt-chat-{}", uid()));
        let paths = Paths::new(root.clone(), root.join("data"));
        let first = save(&paths, json!({ "title": " 甲 ", "messages": [
            { "role": "user", "parts": [{ "type": "media", "kind": "image", "name": "a.png", "data": "QUJD" }] },
        ] })).await.unwrap();
        let id = first["id"].as_str().unwrap();
        let chat = load(&paths, id).await.unwrap();
        assert_eq!(chat["title"], "甲");
        assert_eq!(chat["messages"][0]["parts"][0]["name"], "a.png");
        assert!(!chat.to_string().contains("QUJD"));
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        save(&paths, json!({ "messages": [] })).await.unwrap();
        let all = list(&paths).await.unwrap();
        assert_eq!(all["chats"][0]["title"], "新对话", "最近的在前");
        assert_eq!(all["chats"].as_array().unwrap().len(), 2);
        delete(&paths, id).await.unwrap();
        assert!(load(&paths, id).await.is_err());
        assert!(load(&paths, "../../config").await.is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
