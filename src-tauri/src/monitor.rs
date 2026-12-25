//! 进程状态、控制与后台自动管理（每 3 秒一次 tick）。

use crate::config::Config;
use crate::detect::{detect_project, Detected};
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::prefs;
use crate::procs::{self, Classified, LABELS};
use crate::server_probe::resolve_server_target;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Tracking {
    #[serde(default)]
    pub signature: String,
    #[serde(default)]
    pub saw_game: bool,
    #[serde(default)]
    pub absent_since: Option<i64>,
    /// 这次退出游戏已经存过画面设置了。等朋友离开时不重复存
    #[serde(default)]
    pub saved: bool,
    /// 退出游戏以后，最近一次看到朋友还连着的时间
    #[serde(default)]
    pub guest_seen: Option<i64>,
}

/// 断开多久才算真的离开：掉线重连、重开游戏都要一会儿
const LEAVE_MS: i64 = 120_000;

/// 朋友还在，或者刚断开、可能还会回来
fn friends_stay(now: i64, seen: Option<i64>) -> bool {
    seen.is_some_and(|at| now - at < LEAVE_MS)
}

pub struct Monitor {
    pub tracking: Mutex<Tracking>,
    pub events: Mutex<Vec<Value>>,
    pub last_error: Mutex<String>,
    pub headless_watch: Mutex<Option<HeadlessWatch>>,
    pub queue: Mutex<()>,
}

#[derive(Debug, Clone, Default)]
pub struct HeadlessWatch {
    pub start_ticks: String,
    pub baseline: u64,
    pub done: bool,
}

impl Monitor {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            tracking: Mutex::new(Tracking::default()),
            events: Mutex::new(Vec::new()),
            last_error: Mutex::new(String::new()),
            headless_watch: Mutex::new(None),
            queue: Mutex::new(()),
        })
    }

    pub async fn notify(&self, message: impl Into<String>, kind: &str) {
        self.notify_with(message, kind, Value::Null).await;
    }

    /// `more`：界面要另外弹出短提示时，写明内容和点了去哪
    pub async fn notify_with(&self, message: impl Into<String>, kind: &str, more: Value) {
        let message = message.into();
        crate::applog::log_level(kind, "monitor", &message);
        let mut events = self.events.lock().await;
        let id = format!("{}-{}", chrono::Utc::now().timestamp_millis(), events.len());
        events.push(json!({ "id": id, "message": message, "type": kind, "more": more }));
        let len = events.len();
        if len > 30 {
            events.drain(0..len - 30);
        }
    }

    pub async fn load_state(&self, paths: &Paths) {
        let file = paths.data_dir.join("process-state.json");
        if let Some(value) = crate::util::read_json_safe(&file).await {
            if let Some(tracking) = value.get("tracking") {
                if let Ok(parsed) = serde_json::from_value::<Tracking>(tracking.clone()) {
                    *self.tracking.lock().await = parsed;
                }
            }
        }
    }

    async fn persist(&self, paths: &Paths) {
        let tracking = self.tracking.lock().await.clone();
        let file = paths.data_dir.join("process-state.json");
        let _ = crate::util::write_json_atomic(&file, &json!({ "tracking": tracking })).await;
    }
}

/// 运行时上下文：配置 + 两端探测 + 服务端选择。
pub async fn runtime_context(config: &Config) -> (Value, HashMap<String, Detected>) {
    let mut detected = HashMap::new();
    if !config.main_path.is_empty() {
        detected.insert("main".to_string(), detect_project(&config.main_path).await);
    }
    if !config.headless_path.is_empty() {
        detected.insert("headless".to_string(), detect_project(&config.headless_path).await);
    }
    let target = resolve_server_target(config, &detected).await;
    (target, detected)
}

async fn classified_rows(
    config: &Config,
    server_target: &Value,
) -> AppResult<Vec<Classified>> {
    let rows = tokio::task::spawn_blocking(procs::list_processes)
        .await
        .map_err(|e| AppError::new(e.to_string()))??;
    procs::classify(
        &rows,
        &config.main_path,
        &config.headless_path,
        server_target.get("path").and_then(|v| v.as_str()).unwrap_or(""),
        config.server_only,
    )
}

/// 有没有别的电脑正连着本机的服务端
async fn has_guests(processes: &[Classified]) -> bool {
    let pids: Vec<u32> = processes.iter().filter(|p| p.kind == "server").map(|p| p.pid).collect();
    !pids.is_empty() && tokio::task::spawn_blocking(move || !crate::remote::guests(&pids).is_empty()).await.unwrap_or(false)
}

/// /api/procs 的载荷。
pub async fn process_status(
    monitor: &Arc<Monitor>,
    config: &Config,
    server_target: &Value,
) -> AppResult<Value> {
    let processes = classified_rows(config, server_target).await?;
    let mut groups = Map::new();
    for (target, _label) in LABELS {
        let selected = procs::select(&processes, target)?;
        groups.insert(target.to_string(), serde_json::to_value(procs::summary(&selected))?);
    }
    let groups_value = Value::Object(groups);
    Ok(json!({
        "groups": groups_value,
        "game": groups_value.pointer("/game/count").and_then(|v| v.as_u64()).unwrap_or(0),
        "server": groups_value.pointer("/server/running").and_then(|v| v.as_bool()).unwrap_or(false),
        "launcher": groups_value.pointer("/launcher/running").and_then(|v| v.as_bool()).unwrap_or(false),
        "headlessManager": processes.iter().any(|p| p.kind == "headlessManager"),
        "headlessGame": processes.iter().filter(|p| p.kind == "headlessClient").count(),
        "headlessServer": processes.iter().any(|p| ["server", "inactiveServer"].contains(&p.kind.as_str()) && p.side == "headless"),
        "serverTarget": server_target,
        "events": monitor.events.lock().await.clone(),
        "headlessOnGameExit": config.headless_on_game_exit,
        "guests": has_guests(&processes).await,
        "monitorError": monitor.last_error.lock().await.clone(),
        "recordsRev": crate::records::revision(),
        "savesRev": crate::save_sync::revision(),
    }))
}

/// 暂停/恢复/停止一组进程。
pub async fn operate(
    config: &Config,
    server_target: &Value,
    target: &str,
    action: &str,
) -> AppResult<Value> {
    if !LABELS.iter().any(|(name, _)| *name == target) {
        return Err(AppError::new("无效的进程操作"));
    }
    if !["pause", "resume", "stop"].contains(&action) {
        return Err(AppError::new("无效的进程操作"));
    }
    let mut selected = procs::select(&classified_rows(config, server_target).await?, target)?;
    let mut results: Vec<Value> = Vec::new();
    let mut newly_paused: Vec<Classified> = Vec::new();

    let apply_blocking = |action: &'static str, items: Vec<Classified>| async move {
        tokio::task::spawn_blocking(move || {
            let payload: Vec<(u32, String, String)> = items
                .iter()
                .map(|p| (p.pid, p.exe.clone(), p.start_ticks.clone()))
                .collect();
            procs::apply_all(action, &payload)
        })
        .await
        .map_err(|e| AppError::new(e.to_string()))
    };

    // 先处理 Headless 管理器，再重新扫描以捕获刚启动的客户端。
    if action != "resume" {
        let managers: Vec<Classified> = selected
            .iter()
            .filter(|p| p.kind == "headlessManager" && (action == "stop" || !p.suspended))
            .cloned()
            .collect();
        if !managers.is_empty() {
            let records = apply_blocking(if action == "pause" { "pause" } else { "stop" }, managers).await?;
            for record in &records {
                let value = serde_json::to_value(record)?;
                if value.get("ok").and_then(|v| v.as_bool()) != Some(true) {
                    let pid = value.get("pid").and_then(|v| v.as_u64()).unwrap_or(0);
                    let error = value.get("error").and_then(|v| v.as_str()).unwrap_or("未知错误");
                    return Err(AppError::new(format!("PID {pid}: {error}")));
                }
                results.push(value);
            }
            selected = procs::select(&classified_rows(config, server_target).await?, target)?
                .into_iter()
                .filter(|p| p.kind != "headlessManager")
                .collect();
        }
    }

    selected.retain(|p| {
        action == "stop" || (if action == "pause" { !p.suspended } else { p.suspended })
    });
    let priority = |p: &Classified| -> i32 {
        match action {
            "resume" => match p.kind.as_str() {
                "server" | "inactiveServer" => 0,
                "headlessManager" => 3,
                "game" => 2,
                _ => 1,
            },
            _ => match p.kind.as_str() {
                "game" => 0,
                "server" | "inactiveServer" => 2,
                _ => 1,
            },
        }
    };
    selected.sort_by_key(priority);

    if !selected.is_empty() {
        let action_owned = action.to_string();
        let items = selected.clone();
        let records = tokio::task::spawn_blocking(move || {
            let payload: Vec<(u32, String, String)> = items
                .iter()
                .map(|p| (p.pid, p.exe.clone(), p.start_ticks.clone()))
                .collect();
            procs::apply_all(&action_owned, &payload)
        })
        .await
        .map_err(|e| AppError::new(e.to_string()))?;
        for record in records {
            let value = serde_json::to_value(&record)?;
            if value.get("ok").and_then(|v| v.as_bool()) != Some(true) {
                let pid = value.get("pid").and_then(|v| v.as_u64()).unwrap_or(0);
                let error = value.get("error").and_then(|v| v.as_str()).unwrap_or("未知错误");
                return Err(AppError::new(format!("PID {pid}: {error}")));
            }
            if action == "pause"
                && value.get("result").and_then(|v| v.as_str()) == Some("paused")
            {
                if let Some(found) = selected.iter().find(|p| p.pid as u64 == value.get("pid").and_then(|v| v.as_u64()).unwrap_or(0)) {
                    newly_paused.push(found.clone());
                }
            }
            results.push(value);
        }
    }

    let remaining = procs::select(&classified_rows(config, server_target).await?, target)?;
    if action == "stop" && !remaining.is_empty() {
        return Err(AppError::new("仍有目标进程存活，请重试停止"));
    }
    if action == "pause" && remaining.iter().any(|p| !p.suspended) {
        return Err(AppError::new("部分进程未进入暂停状态"));
    }
    if action == "resume" && remaining.iter().any(|p| p.suspended) {
        return Err(AppError::new("部分进程仍处于暂停状态"));
    }
    let changed = results
        .iter()
        .filter(|r| {
            let value = r.get("result").and_then(|v| v.as_str()).unwrap_or("");
            value != "unchanged" && value != "exited"
        })
        .count();
    Ok(json!({ "ok": true, "target": target, "action": action, "changed": changed, "results": results }))
}

/// 每 3 秒的后台检查：主端游戏退出后按策略处理 Headless。
pub async fn tick(
    paths: &Paths,
    monitor: &Arc<Monitor>,
    config: &Config,
    server_target: &Value,
) {
    let outcome: AppResult<()> = async {
        let processes = classified_rows(config, server_target).await?;
        let signature = format!(
            "{}|{}",
            crate::util::win_key(&config.main_path),
            crate::util::win_key(&config.headless_path)
        );
        {
            let mut tracking = monitor.tracking.lock().await;
            if tracking.signature != signature {
                *tracking = Tracking { signature, ..Default::default() };
            }
        }
        let game_running = processes.iter().any(|p| p.kind == "game");
        if game_running {
            let mut tracking = monitor.tracking.lock().await;
            if !tracking.saw_game || tracking.absent_since.is_some() {
                *tracking = Tracking { signature: tracking.signature.clone(), saw_game: true, ..Default::default() };
                drop(tracking);
                monitor.persist(paths).await;
            }
        } else {
            let should_finish = {
                let tracking = monitor.tracking.lock().await;
                tracking.saw_game
            };
            if should_finish {
                let now = chrono::Utc::now().timestamp_millis();
                {
                    let mut tracking = monitor.tracking.lock().await;
                    if tracking.absent_since.is_none() {
                        tracking.absent_since = Some(now);
                    }
                }
                let absent = monitor.tracking.lock().await.absent_since.unwrap_or(now);
                if now - absent >= 5000 {
                    let saved = std::mem::replace(&mut monitor.tracking.lock().await.saved, true);
                    if saved {
                        // 上一轮已经存过，这一轮只是在等朋友离开
                    } else if let Err(err) = prefs::snapshot(paths).await {
                        monitor
                            .notify(format!("画面设置快照保存失败: {}", err.error), "err")
                            .await;
                    } else {
                        let saved = prefs::snapshot_file_size(paths);
                        if saved > 0 {
                            monitor.notify("主端游戏已退出, 画面设置快照已更新", "info").await;
                        }
                    }
                    let policy = config.headless_on_game_exit.as_str();
                    let handle = policy != "none" && !procs::select(&processes, "headless").unwrap_or_default().is_empty();
                    // 对局可能正由 Headless 主持，朋友还连着就先留着它
                    let (first, wait) = {
                        let here = handle && has_guests(&processes).await;
                        let mut tracking = monitor.tracking.lock().await;
                        let first = here && tracking.guest_seen.is_none();
                        if here {
                            tracking.guest_seen = Some(now);
                        }
                        (first, handle && friends_stay(now, tracking.guest_seen))
                    };
                    if first {
                        monitor.notify("主端游戏已退出，朋友还连着，Headless 先继续运行，等他们离开再停止", "info").await;
                        monitor.persist(paths).await;
                    }
                    if handle && !wait {
                        let waited = monitor.tracking.lock().await.guest_seen.is_some();
                        let action = if policy == "pause" { "pause" } else { "stop" };
                        operate(config, server_target, "headless", action).await?;
                        monitor
                            .notify(
                                format!(
                                    "{}，已自动{} Headless（含管理器和客户端）",
                                    if waited { "朋友都离开了" } else { "检测到主端游戏退出" },
                                    if policy == "pause" { "暂停" } else { "停止" }
                                ),
                                "ok",
                            )
                            .await;
                    }
                    if !wait {
                        let mut tracking = monitor.tracking.lock().await;
                        *tracking = Tracking { signature: tracking.signature.clone(), ..Default::default() };
                        drop(tracking);
                        monitor.persist(paths).await;
                    }
                }
            }
        }
        watch_headless_prefs(paths, monitor, config, &processes).await;
        *monitor.last_error.lock().await = String::new();
        Ok(())
    }
    .await;
    if let Err(err) = outcome {
        let last = monitor.last_error.lock().await;        if *last != err.error {
            drop(last);
            monitor
                .notify(format!("自动进程管理失败: {}", err.error), "err")
                .await;
            *monitor.last_error.lock().await = err.error;
        }
    }
}

/// Headless 端改写共享注册表后自动恢复主端快照。
async fn watch_headless_prefs(
    paths: &Paths,
    monitor: &Arc<Monitor>,
    config: &Config,
    processes: &[Classified],
) {
    if config.headless_path.is_empty() {
        return;
    }
    let Some(client) = processes.iter().find(|p| p.kind == "headlessClient") else {
        *monitor.headless_watch.lock().await = None;
        return;
    };
    let log_file = Path::new(&config.headless_path).join("BepInEx").join("LogOutput.log");
    let meta = tokio::fs::metadata(&log_file).await.ok();
    {
        let mut watch = monitor.headless_watch.lock().await;
        let needs_new = watch
            .as_ref()
            .map(|w| w.start_ticks != client.start_ticks)
            .unwrap_or(true);
        if needs_new {
            let recent = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.elapsed().ok())
                .map(|e| e.as_secs() < 600)
                .unwrap_or(false);
            *watch = Some(HeadlessWatch {
                start_ticks: client.start_ticks.clone(),
                baseline: if recent { 0 } else { meta.as_ref().map(|m| m.len()).unwrap_or(0) },
                done: false,
            });
            if !prefs::has_snapshot(paths) {
                if let Ok(result) = prefs::snapshot(paths).await {
                    if result.get("saved").and_then(|v| v.as_bool()) == Some(true) {
                        monitor
                            .notify("已在 Headless 写入设置前抢救生成初始画面快照", "info")
                            .await;
                    }
                }
            }
        }
    }
    let Some(meta) = meta else { return };
    let watch_snapshot = monitor.headless_watch.lock().await.clone();
    let Some(watch) = watch_snapshot else { return };
    if watch.done {
        return;
    }
    let mut baseline = watch.baseline;
    if meta.len() < baseline {
        baseline = 0;
        if let Some(entry) = monitor.headless_watch.lock().await.as_mut() {
            entry.baseline = 0;
        }
    }
    if meta.len() <= baseline {
        return;
    }
    let length = (meta.len() - baseline).min(256 * 1024) as usize;
    let text = crate::util::read_tail(&log_file, length).await;
    if !text.contains("Setting graphics and volume") {
        return;
    }
    if let Some(entry) = monitor.headless_watch.lock().await.as_mut() {
        entry.done = true;
    }
    tokio::time::sleep(std::time::Duration::from_millis(4000)).await;
    match prefs::apply_display_prefs(paths, config).await {
        true => {
            monitor
                .notify("检测到 Headless 端改写画面设置，已自动恢复主端快照 (全屏/无边框)", "ok")
                .await;
        }
        false => {
            monitor
                .notify("画面设置恢复失败 (可能被安全软件拦截注册表写入)", "err")
                .await;
        }
    }
}

/// 自动同步了哪些存档、哪些要用户决定
async fn tell_saves(monitor: &Monitor, done: &Value) {
    let list = |key: &str| done.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    for it in list("did") {
        let (name, to) = (text(&it, "nickname"), crate::save_sync::end_name(&text(&it, "to")));
        monitor.notify_with(format!("已自动把存档 {name} 同步到{to}（进度编号 {}）", it["no"]), "ok", json!({ "toast": format!("{name} 已同步到{to}") })).await;
    }
    for it in list("news") {
        let (name, why) = (text(&it, "nickname"), text(&it, "say"));
        let more = json!({ "toast": format!("{name} {why}"), "save": it["id"], "why": it["why"] });
        monitor.notify_with(format!("存档 {name} {why}，在「存档」页查看"), "warn", more).await;
    }
}

/// 启动后台循环（每 3 秒读取一次配置并检查）。
pub fn start_monitor(paths: Paths, monitor: Arc<Monitor>, records: Arc<crate::records::Records>) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            let config = crate::config::load_config(&paths).await;
            let (server_target, detected) = runtime_context(&config).await;
            tick(&paths, &monitor, &config, &server_target).await;
            let active = server_target.get("which").and_then(|v| v.as_str()).unwrap_or("main");
            for note in records.sync(&paths, &config, &detected, active).await.unwrap_or_default() {
                monitor.notify(note, "ok").await;
            }
            tell_saves(&monitor, &crate::save_sync::watch(&paths, &records, &config).await).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_waits_until_friends_have_really_left() {
        assert!(!friends_stay(1_000_000, None), "没有人连着，照常停止");
        assert!(friends_stay(1_000_000, Some(1_000_000)));
        assert!(friends_stay(1_000_000 + LEAVE_MS - 1, Some(1_000_000)), "刚断开，可能是掉线重连");
        assert!(!friends_stay(1_000_000 + LEAVE_MS, Some(1_000_000)));
    }

    #[test]
    fn reads_the_state_saved_by_older_versions() {
        let old: Tracking = serde_json::from_value(json!({ "signature": "a|b", "saw_game": true, "absent_since": 5 })).unwrap();
        assert!(old.saw_game && !old.saved && old.guest_seen.is_none());
    }
}
