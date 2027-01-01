//! 全部前端命令（对应旧 HTTP /api/* 路由）。

use crate::archive::{
    analysis_summary, analyze_extract, extract_and_analyze, installed_status, install_to_sides,
    is_archive_name, root_parts_of, same_side, status_keys_from_value,
    strip_archive_ext, tar_extract, Analysis, SidesOutcome, SidesReport,
};
use crate::compat::{compat_label, compat_level, norm_ver, project_family, CompatLevel};
use crate::config::{
    archive_dir_exists, list_projects, load_config, other_which, project_from_config,
    require_archive_dir, require_project, save_config, Config, Project,
};
use crate::conflicts::{OnConflict, Scan};
use crate::detect::{detect_project, scan_client_mods, scan_server_mods};
use crate::error::{AppError, AppResult};
use crate::forge::forge_data;
use crate::forge_ops::{
    archive_source,
    download_forge_version, forge_compat_check, forge_local_state, perform_forge_install,
    prepare_forge,
};
use crate::headless::headless_issues as collect_headless_issues;
use crate::jobs::job_status;
use crate::library::{link_of, record_of};
use crate::links;
use crate::monitor::{operate, process_status, runtime_context};
use crate::prefs;
use crate::server_probe::{
    probe_tcp, resolve_launch_spec, server_log_files, server_ready, server_state_error,
    spawn_detached, spawn_hidden_console, ServerSession,
};
use crate::source::{Link, Source};
use crate::state::AppState;
use crate::util::{
    assert_inside, is_under, norm_key, now_iso, path_exists, read_json_safe, rmrf,
    sanitize_name, uid, write_json, APP_VERSION,
};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------- 状态 / 配置

#[tauri::command]
pub async fn app_state(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    // 上次中途退出的安装要先恢复，下面的目录检测与模组列表才是准的（已恢复过时立即返回）
    state.recovery.run(&state.paths).await;
    let config = load_config(&state.paths).await;
    let main = if config.main_path.is_empty() {
        None
    } else {
        Some(detect_project(&config.main_path).await)
    };
    let headless = if config.headless_path.is_empty() {
        None
    } else {
        Some(detect_project(&config.headless_path).await)
    };
    let mut detected = HashMap::new();
    if let Some(value) = main.clone() {
        detected.insert("main".to_string(), value);
    }
    if let Some(value) = headless.clone() {
        detected.insert("headless".to_string(), value);
    }
    let server_target = crate::server_probe::resolve_server_target(&config, &detected).await;
    let snapshot = read_json_safe(prefs::snapshot_path(&state.paths)).await;
    Ok(json!({
        "appVersion": APP_VERSION,
        "mainPath": config.main_path,
        "headlessEnabled": config.headless_enabled,
        "headlessPath": config.headless_path,
        "archiveDir": config.archive_dir,
        "archiveDirExists": archive_dir_exists(&config),
        "headlessOnGameExit": config.headless_on_game_exit,
        "serverTarget": server_target,
        "prefsSnapshot": snapshot.map(|s| json!({
            "savedAt": s.get("savedAt"),
            "keys": s.get("values").and_then(|v| v.as_object()).map(|o| o.len()).unwrap_or(0),
        })),
        "displayMode": config.display_mode,
        "downloadProxy": config.download_proxy,
        "githubMirror": config.github_mirror,
        "checkModUpdates": config.check_mod_updates,
        "githubToken": state.net.github.state(),
        "serverOnly": config.server_only,
        "remoteServer": config.remote_server,
        "remoteAddress": config.remote_address,
        "main": main.map(|d| json!({ "path": config.main_path, "detected": d })),
        "headless": headless.map(|d| json!({ "path": config.headless_path, "detected": d })),
        "recoveryNotices": state.recovery.take(),
    }))
}

#[tauri::command]
pub async fn save_app_config(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let mut config = load_config(&state.paths).await;
    let before = config.clone();
    if let Some(value) = body.get("mainPath").and_then(|v| v.as_str()) {
        let path = crate::util::normalize_path(Path::new(value));
        if !value.is_empty() && !path.exists() {
            return Err(AppError::new(format!("目录不存在: {}", path.display())));
        }
        if !value.is_empty() {
            crate::remote::refuse_share(&path)?;
            let detected = detect_project(&path.to_string_lossy()).await;
            if let Some(problem) = crate::detect::game_dir_problem(&detected, "主端") {
                return Err(AppError::new(problem));
            }
        }
        config.main_path = if value.is_empty() { String::new() } else { path.to_string_lossy().to_string() };
    }
    if let Some(value) = body.get("headlessPath").and_then(|v| v.as_str()) {
        let path = crate::util::normalize_path(Path::new(value));
        if !value.is_empty() && !path.exists() {
            return Err(AppError::new(format!("目录不存在: {}", path.display())));
        }
        if !value.is_empty() {
            if config.server_only {
                return Err(AppError::new("这台电脑只当服务器，只用一个目录，不需要 Fika 端"));
            }
            crate::remote::refuse_share(&path)?;
            let detected = detect_project(&path.to_string_lossy()).await;
            if let Some(problem) = crate::detect::game_dir_problem(&detected, "Fika 端") {
                return Err(AppError::new(problem));
            }
        }
        config.headless_path = if value.is_empty() { String::new() } else { path.to_string_lossy().to_string() };
    }
    if !config.main_path.is_empty()
        && !config.headless_path.is_empty()
        && crate::util::same_location(Path::new(&config.main_path), Path::new(&config.headless_path))
    {
        return Err(AppError::new(
            "Fika 端不能与主端是同一个目录（含经符号链接 / 交接点指向同一目录）。只用一个目录时请保持该项为空。",
        ));
    }
    if let Some(value) = body.get("headlessEnabled") {
        config.headless_enabled = value.as_bool().unwrap_or(false);
    }
    if let Some(value) = body.get("headlessOnGameExit").and_then(|v| v.as_str()) {
        if !["stop", "pause", "none"].contains(&value) {
            return Err(AppError::new("无效的 Headless 退出策略"));
        }
        config.headless_on_game_exit = value.to_string();
    }
    if let Some(value) = body.get("displayMode").and_then(|v| v.as_str()) {
        if !["", "fullscreen", "borderless", "windowed"].contains(&value) {
            return Err(AppError::new("无效的显示模式"));
        }
        config.display_mode = value.to_string();
    }
    if let Some(value) = body.get("archiveDir").and_then(|v| v.as_str()) {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            config.archive_dir = String::new();
        } else {
            let path = crate::util::normalize_path(Path::new(trimmed));
            if path.is_file() {
                return Err(AppError::new(format!("选择的路径不是文件夹: {}", path.display())));
            }
            tokio::fs::create_dir_all(&path).await?;
            config.archive_dir = path.to_string_lossy().to_string();
        }
    }
    if let Some(value) = body.get("downloadProxy").and_then(|v| v.as_str()) {
        config.download_proxy = crate::download::normalize_proxy(value)?;
    }
    if let Some(value) = body.get("githubMirror").and_then(|v| v.as_str()) {
        config.github_mirror = crate::download::normalize_mirror(value)?;
    }
    if let Some(value) = body.get("checkModUpdates").and_then(|v| v.as_bool()) {
        config.check_mod_updates = value;
    }
    if let Some(value) = body.get("remoteAddress").and_then(|v| v.as_str()) {
        config.remote_address = crate::remote::parse_address(value)?;
    }
    if let Some(value) = body.get("remoteServer").and_then(|v| v.as_bool()) {
        if value && config.server_only {
            return Err(AppError::new("这台电脑只当服务器，不连别的服务端"));
        }
        config.remote_server = value;
    }
    if let Err(err) = crate::save_sync::leaving(&state.paths, &before, &config).await {
        crate::applog::warn("saves", format!("没能记住原来的 Fika 目录：{}", err.error));
    }
    if before.main_path != config.main_path {
        // 「版本」页要列出用过的几套，方便换回去
        if let Err(err) = crate::spt_update::remember(&state.paths, &before).await {
            crate::applog::warn("spt_update", format!("没能记住原来的主端目录：{}", err.error));
        }
    }
    save_config(&state.paths, &config).await?;
    if let Err(err) = crate::save_sync::switched(&state.paths, &state.records, &before, &config).await {
        crate::applog::warn("saves", format!("没能记住原来的 Fika 目录：{}", err.error));
    }
    state.net.apply(crate::download::settings_from_config(&config));
    if before.download_proxy != config.download_proxy {
        // 换了出口，GitHub 按网络地址记的限制不一定还在
        state.github.forget_limit().await;
    }
    crate::applog::info(
        "config",
        format!(
            "已保存配置: main={} headless={} headlessEnabled={} displayMode={} remoteServer={}",
            !config.main_path.is_empty(),
            !config.headless_path.is_empty(),
            config.headless_enabled,
            config.display_mode,
            config.remote_server
        ),
    );
    if body.get("displayMode").is_some() && !config.display_mode.is_empty() {
        let paths = state.paths.clone();
        let config_clone = config.clone();
        tokio::spawn(async move {
            let _ = prefs::apply_display_prefs(&paths, &config_clone).await;
        });
    }
    Ok(json!({ "ok": true }))
}

/// 选好的文件夹是不是在别的电脑上。`share` 是它的网络路径，在本机时为空。
#[tauri::command]
pub async fn check_game_folder(path: String) -> AppResult<Value> {
    let share = tokio::task::spawn_blocking(move || crate::remote::share_of(&crate::util::normalize_path(Path::new(&path))))
        .await
        .map_err(|e| AppError::new(e.to_string()))?;
    Ok(json!({ "share": share.unwrap_or_default() }))
}

/// 看看选的目录能不能当服务器，里面有什么。只读。
#[tauri::command]
pub async fn inspect_server_folder(path: String) -> AppResult<Value> {
    Ok(crate::role::inspect(&path).await)
}

/// 换这台电脑的用途。`role`：server 只当服务器（`path` 是服务器目录）/ play 玩游戏（`path` 是主端）。
#[tauri::command]
pub async fn set_role(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let mut config = load_config(&state.paths).await;
    let before = config.clone();
    let (role, path) = (text_of(&body, "role"), text_of(&body, "path"));
    if path.is_empty() {
        return Err(AppError::new("没有选目录"));
    }
    ensure_stopped(&state, &config, "再更改这台电脑的用途").await?;
    // 改成服务器以后就没有 Fika 端了。趁档案备份还记在原来那一端名下，先把两端的存档同步好
    if role == "server" && !before.headless_path.is_empty() {
        if let Err(err) = crate::save_sync::auto_sync(&state.paths, &state.records, &before, true).await {
            crate::applog::warn("saves", format!("更改用途前没能自动同步存档：{}", err.error));
        }
    }
    match role {
        "server" => crate::role::to_server(&state.paths, &mut config, path).await?,
        "play" => crate::role::to_play(&state.paths, &mut config, path).await?,
        _ => return Err(AppError::new("无效的用途")),
    }
    if let Err(err) = crate::save_sync::leaving(&state.paths, &before, &config).await {
        crate::applog::warn("saves", format!("没能记住原来的 Fika 目录：{}", err.error));
    }
    save_config(&state.paths, &config).await?;
    if let Err(err) = crate::save_sync::switched(&state.paths, &state.records, &before, &config).await {
        crate::applog::warn("saves", format!("没能记住原来的 Fika 目录：{}", err.error));
    }
    crate::applog::info("config", format!("已更改这台电脑的用途: {}", crate::role::describe(&config)));
    Ok(json!({ "ok": true }))
}

/// 试着连一下别的电脑上的服务端，顺便看版本是不是和主端一样。
#[tauri::command]
pub async fn remote_test(state: tauri::State<'_, AppState>, address: String) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let local = if config.main_path.is_empty() { String::new() } else { detect_project(&config.main_path).await.spt_version };
    crate::remote::test(&address, &local).await
}

/// 朋友能用来连这台电脑的地址。
#[tauri::command]
pub async fn server_addresses(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let (target, _) = runtime_context(&config).await;
    let root = PathBuf::from(target.get("path").and_then(Value::as_str).unwrap_or(""));
    let (candidates, log) = crate::server_probe::server_address_candidates(&state.sessions, &root).await;
    let port = candidates.first().map_or(crate::remote::PORT as u32, |c| c.port);
    // 4.0 起默认用 https；日志里写着 http 的（装了改协议的模组）照它写
    let proto = log.address.as_ref().and_then(|a| a.get("proto")).and_then(Value::as_str).unwrap_or("https").to_lowercase();
    let list = tokio::task::spawn_blocking(crate::remote::reaches).await.map_err(|e| AppError::new(e.to_string()))?;
    let rows: Vec<Value> = list.iter().map(|r| json!({ "name": r.name, "who": r.who, "ip": r.ip, "url": format!("{proto}://{}:{port}", r.ip) })).collect();
    Ok(json!({ "addresses": rows }))
}

/// 模组自己的网页：是哪个模组的、网址是什么。`up`：服务端正在运行，可以去问它；不在运行时只从模组文件里读。
#[tauri::command]
pub async fn mod_pages(state: tauri::State<'_, AppState>, up: bool) -> AppResult<Value> {
    use crate::mod_pages::{from_server, match_up, scan};
    let config = load_config(&state.paths).await;
    let remote = config.remote();
    if !remote.is_empty() {
        // 别的电脑上的模组文件看不到，它不提供列表（4.0）就没有
        let found = if up { from_server(remote).await } else { None };
        return Ok(match found {
            Some((base, pages)) => json!({ "ready": true, "base": base, "pages": pages.unwrap_or_default() }),
            None => json!({ "ready": false, "base": "", "pages": [] }),
        });
    }
    let (target, _) = runtime_context(&config).await;
    let root = PathBuf::from(target.get("path").and_then(Value::as_str).unwrap_or(""));
    if root.as_os_str().is_empty() {
        return Ok(json!({ "ready": false, "base": "", "pages": [] }));
    }
    let (pages, names) = scan(&root).await;
    let (candidates, log) = crate::server_probe::server_address_candidates(&state.sessions, &root).await;
    let address = |c: &crate::server_probe::Candidate| if c.ip.contains(':') { format!("[{}]:{}", c.ip, c.port) } else { format!("{}:{}", c.ip, c.port) };
    if up {
        for candidate in &candidates {
            if let Some((base, listed)) = from_server(&address(candidate)).await {
                let pages = match listed {
                    Some(listed) => match_up(listed, &pages, &names),
                    None => pages,
                };
                return Ok(json!({ "ready": true, "base": base, "pages": pages }));
            }
        }
    }
    let proto = log.address.as_ref().and_then(|a| a.get("proto")).and_then(Value::as_str).unwrap_or("https").to_lowercase();
    let base = candidates.first().map(|c| format!("{proto}://{}", address(c))).unwrap_or_default();
    Ok(json!({ "ready": false, "base": base, "pages": pages }))
}

#[tauri::command]
pub async fn prefs_snapshot(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    let result = prefs::snapshot(&state.paths).await?;
    if result.get("saved").and_then(|v| v.as_bool()) != Some(true) {
        return Err(AppError::new("未读到画面设置 (游戏尚未运行过一次?)"));
    }
    state
        .monitor
        .notify(
            format!(
                "画面设置快照已手动保存 ({} 项)",
                result.get("keys").and_then(|v| v.as_u64()).unwrap_or(0)
            ),
            "ok",
        )
        .await;
    Ok(result)
}

#[derive(Debug, PartialEq, Eq)]
enum BrowseTarget {
    Drives { fell_back: bool },
    Dir { path: PathBuf, fell_back: bool },
}

/// 根据目标路径决定打开哪一层；开启 `fallback` 时，失效或不可读的起始路径会逐级向上回退，直至「此电脑」。
fn resolve_browse_target(
    raw: &str,
    fallback: bool,
    mut is_readable: impl FnMut(&Path) -> bool,
) -> BrowseTarget {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return BrowseTarget::Drives { fell_back: false };
    }
    let resolved = crate::util::normalize_path(Path::new(trimmed));
    if !fallback {
        return BrowseTarget::Dir { path: resolved, fell_back: false };
    }
    let mut cur = resolved.as_path();
    loop {
        if is_readable(cur) {
            return BrowseTarget::Dir {
                path: cur.to_path_buf(),
                fell_back: cur != resolved.as_path(),
            };
        }
        match cur.parent() {
            Some(parent) if parent != cur => cur = parent,
            _ => return BrowseTarget::Drives { fell_back: true },
        }
    }
}

fn list_drives_json() -> Vec<Value> {
    let mut drives = Vec::new();
    for letter in b'C'..=b'Z' {
        let root = format!("{}:\\", letter as char);
        if Path::new(&root).exists() {
            drives.push(json!({ "name": root, "path": root }));
        }
    }
    drives
}

#[tauri::command]
pub async fn browse_directory(path: String, fallback: Option<bool>) -> AppResult<Value> {
    let allow_fallback = fallback.unwrap_or(false);
    let target = tokio::task::spawn_blocking(move || {
        resolve_browse_target(&path, allow_fallback, |p| p.is_dir() && std::fs::read_dir(p).is_ok())
    })
    .await
    .map_err(|e| AppError::new(e.to_string()))?;
    let (resolved, fell_back) = match target {
        BrowseTarget::Drives { fell_back } => {
            return Ok(json!({
                "current": "",
                "parent": "",
                "fallback": fell_back,
                "entries": list_drives_json(),
            }));
        }
        BrowseTarget::Dir { path, fell_back } => (path, fell_back),
    };
    let mut entries = Vec::new();
    let mut read = tokio::fs::read_dir(&resolved).await?;
    while let Ok(Some(entry)) = read.next_entry().await {
        if entry.file_type().await.map(|t| t.is_dir()).unwrap_or(false) {
            entries.push(json!({
                "name": entry.file_name().to_string_lossy(),
                "path": entry.path().to_string_lossy(),
            }));
            if entries.len() >= 500 {
                break;
            }
        }
    }
    let parent = resolved
        .parent()
        .map(|p| {
            if p == resolved {
                String::new()
            } else {
                p.to_string_lossy().to_string()
            }
        })
        .unwrap_or_default();
    Ok(json!({
        "current": resolved.to_string_lossy(),
        "parent": parent,
        "fallback": fell_back,
        "entries": entries,
    }))
}

// ---------------------------------------------------------------- 模组

/// 把某个端的模组清单导出成 JSON 文件（只含名称、版本、来源和开关状态）。
/// 用户在保存对话框里取消时返回空路径。
#[tauri::command]
pub async fn export_mod_list(state: tauri::State<'_, AppState>, project: String) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let which = if project.is_empty() { "main".to_string() } else { project };
    let target = require_project(&config, &which)?;
    let root = Path::new(&target.path);
    let detected = detect_project(&target.path).await;
    let mut rows = scan_server_mods(&target.path).await;
    rows.extend(scan_client_mods(&target.path).await);
    let manifests: Vec<Value> = crate::mods::read_manifests(&state.paths, &target.id)
        .await
        .into_iter()
        .filter(|m| crate::mods::manifest_matches_project(m, root))
        .collect();
    let exported_at = crate::util::now_iso();
    let list = crate::modlist::build(&target.name, &detected.spt_version, APP_VERSION, &exported_at, &manifests, &rows);
    let count = list["mods"].as_array().map_or(0, Vec::len) + list["unmanaged"].as_array().map_or(0, Vec::len);
    let file_name = format!("模组清单-{}-{}.json", sanitize_name(&target.name), exported_at.get(..10).unwrap_or(""));
    let picked = tokio::task::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_title("导出模组清单")
            .set_file_name(&file_name)
            .add_filter("JSON", &["json"])
            .save_file()
    })
    .await
    .map_err(|e| AppError::new(e.to_string()))?;
    let Some(path) = picked else { return Ok(json!({ "path": "" })) };
    write_json(&path, &list).await?;
    crate::applog::info("mods", format!("已导出模组清单 ({count} 项): {}", path.display()));
    Ok(json!({ "path": path.to_string_lossy(), "count": count }))
}

#[tauri::command]
pub async fn list_mods(state: tauri::State<'_, AppState>, project: String) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let which = if project.is_empty() { "main".to_string() } else { project };
    let target = require_project(&config, &which)?;
    let mut server_mods = scan_server_mods(&target.path).await;
    let mut client_mods = scan_client_mods(&target.path).await;

    let other = project_from_config(&config, other_which(&which));
    let mut pair_index: HashMap<String, (bool, String)> = HashMap::new();
    if let Some(other) = other.as_ref() {
        let mut other_rows = scan_server_mods(&other.path).await;
        other_rows.extend(scan_client_mods(&other.path).await);
        for row in other_rows {
            pair_index.insert(
                format!("{}:{}", row.component, norm_key(&row.key)),
                (row.enabled, row.key.clone()),
            );
        }
    }

    let manifest_dir = state.paths.manifest_dir(&target.id);
    let mod_links = links::read_end(&state.paths, &target).await?;
    let auto = links::auto_ids(&state.paths).await;
    let authors = crate::updates::known_authors(&state.paths).await;
    let mut manifests = Vec::new();
    let mut key_index: HashMap<String, Value> = HashMap::new();
    if manifest_dir.exists() {
        if let Ok(mut entries) = tokio::fs::read_dir(&manifest_dir).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.ends_with(".json") {
                    continue;
                }
                let Some(manifest) = read_json_safe(entry.path()).await else { continue };
                if !crate::mods::manifest_matches_project(&manifest, Path::new(&target.path)) { continue; }
                manifests.push(json!({
                    "id": manifest.get("id"),
                    "name": manifest.get("name"),
                    "version": manifest.get("version"),
                    "archive": manifest.get("archive"),
                    "installedAt": manifest.get("installedAt"),
                    "files": manifest.get("files").and_then(|v| v.as_array()).map(|f| f.len()).unwrap_or(0),
                    "compat": manifest.get("compat").map(|c| compat_label(serde_json::from_value(c.clone()).ok().as_ref())),
                    "forgeId": manifest.get("forgeId").cloned().unwrap_or(Value::Null),
                    "forgeName": manifest.get("forgeName").cloned().unwrap_or(json!("")),
                    // 非空才说明来源可靠（从 Forge 下载或手动关联），只有编号的可能是按名称猜的
                    "forgeVersion": manifest.get("forgeVersion").cloned().unwrap_or(json!("")),
                    "github": manifest.get("githubRepo").cloned().unwrap_or(json!("")),
                    "depFor": manifest.get("depFor").cloned().unwrap_or(Value::Null),
                    "dependencies": manifest.get("dependencies").cloned().unwrap_or(json!([])),
                }));
                for field in ["serverKeys", "clientKeys", "patcherKeys"] {
                    if let Some(list) = manifest.get(field).and_then(|v| v.as_array()) {
                        for key in list.iter().filter_map(|v| v.as_str()) {
                            key_index.insert(format!("{field}:{}", key.to_lowercase()), manifest.clone());
                        }
                    }
                }
            }
        }
    }

    let active_core = crate::core_replace::active_for_project(&state.paths, &target);
    // 平时隐藏的核心插件目录（BepInEx\plugins\spt / sptushonka）若被其他模组或汉化替换了文件，
    // 自动浮出到列表中显示「核心」与被顶替信息，方便查看与一键恢复原版。
    for ((comp, key_lower), reps) in &active_core.by_core {
        if comp == "client" && !client_mods.iter().any(|r| r.component == "client" && r.key.to_lowercase() == *key_lower) {
            let core_dir = Path::new(&target.path).join(crate::detect::PLUGINS_REL).join(key_lower);
            if core_dir.exists() {
                let (size, files) = crate::util::dir_size_and_count(&core_dir).await;
                let key_name = core_dir
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| key_lower.clone());
                client_mods.push(crate::detect::ModRow {
                    key: key_name.clone(),
                    component: "client".to_string(),
                    kind: Some("folder".to_string()),
                    enabled: true,
                    name: key_name,
                    name_source: "folder".to_string(),
                    version: String::new(),
                    author: "SPT 核心".to_string(),
                    log_target: String::new(),
                    protected: true,
                    core: true,
                    is_fika_server: false,
                    replaced_by: reps.clone(),
                    replaces_core: Vec::new(),
                    files,
                    size,
                });
            }
        }
    }
    for row in client_mods.iter_mut().chain(server_mods.iter_mut()) {
        if let Some(reps) = active_core.by_core.get(&(row.component.clone(), row.key.to_lowercase())) {
            row.replaced_by = reps.clone();
        }
    }

    let decorate = |row: &mut Value| {
        let key = row.get("key").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let component = row.get("component").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let is_core = row.get("core").and_then(|v| v.as_bool()).unwrap_or(false);
        if other.is_some() {
            let pair = pair_index.get(&format!("{component}:{}", norm_key(&key)));
            row["otherEnd"] = match pair {
                Some((enabled, key)) => json!({ "enabled": enabled, "key": key }),
                None => Value::Null,
            };
        } else {
            row["otherEnd"] = Value::Null;
        }
        if is_core {
            row["link"] = Value::Null;
            return;
        }
        // 确认过的来源；只按名称匹配到的不算
        let scanned = row.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
        row["link"] = mod_links
            .find(&component, &key, &scanned)
            .map(|link| {
                let auto = auto.contains(&link.id);
                json!({ "id": link.id, "name": link.name, "version": link.version, "file": link.file, "auto": auto })
            })
            .unwrap_or(Value::Null);
        if let Some(manifest) = key_index.get(&format!("{component}Keys:{}", key.to_lowercase())) {
            row["managed"] = json!(true);
            for field in ["version", "author"] {
                if row[field].as_str().unwrap_or("").is_empty() {
                    row[field] = json!(manifest[field].as_str().unwrap_or(""));
                }
            }
            row["compat"] = manifest
                .get("compat")
                .map(|c| json!(compat_label(serde_json::from_value(c.clone()).ok().as_ref())))
                .unwrap_or(json!(""));
            row["compatRange"] = manifest.get("compat").cloned().unwrap_or(Value::Null);
            row["archive"] = manifest.get("archive").cloned().unwrap_or(json!(""));
            row["installedAt"] = manifest.get("installedAt").cloned().unwrap_or(json!(""));
            if let Some(mid) = manifest.get("id").and_then(Value::as_str) {
                if let Some(core_rels) = active_core.by_manifest.get(mid) {
                    row["replacesCore"] = json!(core_rels);
                }
            }
            // 日志未覆盖该模组 (例如服务器日志早于本次安装) 时, 用安装清单里的模组名
            // 代替文件夹名。仅在显示名就是文件夹名时替换, 以免覆盖日志/package.json
            // 已给出的更准确名称 (例如 "Haavk.Server" 不该被清单名 "Haavk" 取代)。
            if row.get("nameSource").and_then(|v| v.as_str()) == Some("folder") {
                if let Some(better) = manifest
                    .get("name")
                    .and_then(|v| v.as_str())
                    .filter(|n| manifest_name_better(n, &key))
                {
                    row["name"] = json!(better);
                    row["nameSource"] = json!("manifest");
                }
            }
        }
        // 客户端插件的文件里没有作者，用来源上写的
        if row["author"].as_str().unwrap_or("").is_empty() {
            let on_forge = row["link"]["id"].as_u64().and_then(|id| authors.get(&id).cloned());
            let on_github = || row["link"]["name"].as_str()?.split_once('/').map(|(owner, _)| owner.to_string());
            let from = if row["link"]["id"].is_string() { on_github() } else { on_forge };
            row["author"] = json!(from.unwrap_or_default());
        }
        if row.get("compat").and_then(|v| v.as_str()).unwrap_or("").is_empty() {
            let target = row.get("logTarget").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if !target.is_empty() {
                row["compat"] = json!(format!("{target} (日志)"));
            }
        }
    };

    let mut server_json: Vec<Value> = Vec::new();
    for row in server_mods.iter_mut() {
        let mut value = serde_json::to_value(&*row)?;
        decorate(&mut value);
        server_json.push(value);
    }
    let mut client_json: Vec<Value> = Vec::new();
    for row in client_mods.iter_mut() {
        let mut value = serde_json::to_value(&*row)?;
        decorate(&mut value);
        client_json.push(value);
    }

    Ok(json!({
        "server": server_json,
        "client": client_json,
        "manifests": manifests,
        "pair": other.map(|o| json!({ "id": o.id, "name": o.name })),
    }))
}

#[tauri::command]
pub async fn set_manifest_compat(
    state: tauri::State<'_, AppState>,
    body: Value,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let project = require_project(
        &config,
        body.get("project").and_then(|v| v.as_str()).unwrap_or("main"),
    )?;
    let manifest_dir = state.paths.manifest_dir(&project.id);
    if !manifest_dir.exists() {
        return Err(AppError::new("该项目没有安装记录"));
    }
    let key = body.get("key").and_then(|v| v.as_str()).unwrap_or("");
    let found = crate::mods::find_manifest_for_key(
        &state.paths, &project, body.get("component").and_then(Value::as_str), key,
    )
        .await
        .ok_or_else(|| {
            AppError::new("该模组没有安装记录 (仅经本管理器安装的模组支持编辑兼容版本)")
        })?;
    let (file, mut manifest) = found;
    let min = body.get("min").and_then(|v| v.as_str()).and_then(norm_ver);
    let max = body.get("max").and_then(|v| v.as_str()).and_then(norm_ver);
    let compat = if min.is_none() && max.is_none() {
        Value::Null
    } else {
        json!({
            "min": min,
            "max": max,
            "maxExclusive": false,
            "label": format!(
                "{} ~ {}",
                min.map(crate::compat::join).unwrap_or_else(|| "?".to_string()),
                max.map(crate::compat::join).unwrap_or_else(|| "?".to_string())
            ),
            "source": "手动设置",
        })
    };
    manifest["compat"] = compat.clone();
    write_json(&file, &manifest).await?;
    Ok(json!({ "ok": true, "compat": compat }))
}

#[tauri::command]
pub async fn toggle_mod(
    state: tauri::State<'_, AppState>,
    body: Value,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let project = require_project(
        &config,
        body.get("project").and_then(|v| v.as_str()).unwrap_or("main"),
    )?;
    let component = body.get("component").and_then(|v| v.as_str()).unwrap_or("");
    let key = body.get("key").and_then(|v| v.as_str()).unwrap_or("");
    let enable = body.get("enable").and_then(|v| v.as_bool()).unwrap_or(false);
    let res = crate::mods::toggle_mod(&project, component, key, enable).await;
    match &res {
        Ok(_) => crate::applog::info("mods", format!("切换模组状态: {} {}/{} -> enable={}", project.id, component, key, enable)),
        Err(err) => crate::applog::error("mods", format!("切换模组状态失败: {} {}/{}: {}", project.id, component, key, err.error)),
    }
    res
}

/// 一次开关多个模组。`items` 每项和 toggle_mod 的参数一样，逐个处理，失败的不影响后面的。
#[tauri::command]
pub async fn toggle_mods(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let (mut done, mut failed) = (0usize, Vec::new());
    for item in body.get("items").and_then(Value::as_array).into_iter().flatten() {
        let text = |name: &str| item.get(name).and_then(Value::as_str).unwrap_or("");
        let (project, component, key) = (text("project"), text("component"), text("key"));
        let result = match (require_project(&config, project), item.get("enable").and_then(Value::as_bool)) {
            (Ok(target), Some(enable)) => crate::mods::toggle_mod(&target, component, key, enable).await.map(|_| ()),
            (Ok(_), None) => Err(AppError::new("没有说开启还是关闭")),
            (Err(err), _) => Err(err),
        };
        match result {
            Ok(()) => done += 1,
            Err(err) => {
                crate::applog::error("mods", format!("切换模组状态失败: {project} {component}/{key}: {}", err.error));
                failed.push(json!({ "project": project, "component": component, "key": key, "error": err.error }));
            }
        }
    }
    crate::applog::info("mods", format!("批量切换模组状态: 完成 {done}，失败 {}", failed.len()));
    Ok(json!({ "done": done, "failed": failed }))
}

/// 模组方案。带 `set` 时保存，不带时读取。
#[tauri::command]
pub async fn mod_plans(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let Some(set) = body.get("set") else { return crate::plans::load(&state.paths, &config.main_path).await };
    let main = body.get("main").and_then(Value::as_str).unwrap_or("");
    if config.main_path.is_empty() || !crate::util::same_location(Path::new(main), Path::new(&config.main_path)) {
        return Err(AppError::new("主端目录已经换了，请刷新后再试"));
    }
    crate::plans::save(&state.paths, &config.main_path, set).await
}

/// GitHub 访问令牌：验证并保存、清除、放回刚清除的。返回里不带令牌本身。
#[tauri::command]
pub async fn github_token(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    crate::gh_token::command(&state.paths, &state.github, &state.net.github, &body).await
}

#[tauri::command]
pub async fn uninstall_mod(
    state: tauri::State<'_, AppState>,
    body: Value,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let project = require_project(
        &config,
        body.get("project").and_then(|v| v.as_str()).unwrap_or("main"),
    )?;
    if body.get("scope").and_then(Value::as_str) == Some("component") {
        if body["projectPath"].as_str() != Some(project.path.as_str()) {
            return Err(AppError::new("目标目录已变化，请刷新列表"));
        }
        let (component, key) = (body["component"].as_str().unwrap_or(""), body["key"].as_str().unwrap_or(""));
        let result = crate::mods::uninstall_component(
            &state.paths,
            &project,
            component,
            key,
            body["enabled"].as_bool().ok_or_else(|| AppError::new("缺少组件状态"))?,
            body["managed"].as_bool().ok_or_else(|| AppError::new("缺少清单状态"))?,
        ).await?;
        links::forget(&state.paths, &project, &[links::item_key(component, key)].into()).await;
        return Ok(result);
    }
    let component = body.get("component").and_then(|v| v.as_str()).unwrap_or("");
    let key = body.get("key").and_then(|v| v.as_str()).unwrap_or("");
    let res = crate::mods::uninstall_mod(&state.paths, &project, component, key).await;
    match &res {
        Ok(v) => {
            links::forget(&state.paths, &project, &[links::item_key(component, key)].into()).await;
            let n = v.get("removed").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
            crate::applog::info("mods", format!("已卸载模组: {} {}/{} (删除 {} 项)", project.id, component, key, n));
        }
        Err(err) => crate::applog::error("mods", format!("卸载模组失败: {} {}/{}: {}", project.id, component, key, err.error)),
    }
    res
}

#[tauri::command]
pub async fn batch_uninstall(
    state: tauri::State<'_, AppState>,
    body: Value,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let project = require_project(
        &config,
        body.get("project").and_then(|v| v.as_str()).unwrap_or("main"),
    )?;
    let mut results = Vec::new();
    for item in body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let key = item.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let component = item.get("component").and_then(|v| v.as_str()).unwrap_or("");
        match crate::mods::uninstall_mod(&state.paths, &project, component, key).await {
            Ok(value) => {
                links::forget(&state.paths, &project, &[links::item_key(component, key)].into()).await;
                results.push(json!({
                    "key": key,
                    "ok": true,
                    "removed": value.get("removed").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
                    "profileBackup": value.get("profileBackup").cloned().unwrap_or(Value::Null),
                }));
            }
            Err(err) => {
                crate::applog::error("mods", format!("批量卸载失败: {} {}/{}: {}", project.id, component, key, err.error));
                results.push(json!({ "key": key, "ok": false, "error": err.error }));
            }
        }
    }
    Ok(json!({ "results": results }))
}

#[tauri::command]
pub async fn restore_core_file(
    state: tauri::State<'_, AppState>,
    body: Value,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let project = require_project(
        &config,
        body.get("project").and_then(|v| v.as_str()).unwrap_or("main"),
    )?;
    ensure_stopped(&state, &config, "再恢复核心文件").await?;
    let component = body.get("component").and_then(|v| v.as_str()).unwrap_or("");
    let key = body.get("key").and_then(|v| v.as_str()).unwrap_or("");
    let res = crate::core_replace::restore_core_component(&state.paths, &project, component, key).await?;
    crate::applog::info("core", format!("已恢复核心组件原版: {} {}/{}", project.id, component, key));
    Ok(res)
}

#[tauri::command]
pub async fn sync_mod(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let project = require_project(
        &config,
        body.get("project").and_then(|v| v.as_str()).unwrap_or("main"),
    )?;
    let other = project_from_config(&config, other_which(&project.id))
        .ok_or_else(|| AppError::new("另一端未启用或未设置"))?;
    let enable = body.get("enable").and_then(|v| v.as_bool()).unwrap_or(false);
    let component = body.get("component").and_then(|v| v.as_str()).unwrap_or("");
    let key = body.get("key").and_then(|v| v.as_str()).unwrap_or("");
    let mods = if component == "server" {
        scan_server_mods(&other.path).await
    } else {
        scan_client_mods(&other.path).await
    };
    let found = mods
        .iter()
        .find(|m| m.component == component && norm_key(&m.key) == norm_key(key))
        .or_else(|| mods.iter().find(|m| norm_key(&m.key) == norm_key(key)))
        .cloned();
    let Some(found) = found else {
        return Err(AppError::new(format!("另一端未安装该模组: {key}")));
    };
    if found.enabled == enable {
        return Ok(json!({ "noop": true, "message": "另一端已是目标状态" }));
    }
    let result = crate::mods::toggle_mod(&other, &found.component, &found.key, enable).await?;
    Ok(json!({
        "synced": true,
        "otherEnd": other.name,
        "moved": result.get("moved"),
        "to": result.get("to"),
    }))
}

#[tauri::command]
pub async fn copy_mod_to_project(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let from_id = body.get("from").and_then(|v| v.as_str()).unwrap_or("main");
    let to_id = body.get("to").and_then(|v| v.as_str()).unwrap_or("headless");
    if from_id == to_id {
        return Err(AppError::new("来源端与目标端相同"));
    }
    let from = require_project(&config, from_id)?;
    let to = require_project(&config, to_id)?;
    let component = body.get("component").and_then(|v| v.as_str()).unwrap_or("client");
    let key = body.get("key").and_then(|v| v.as_str()).unwrap_or("");
    if key.is_empty() {
        return Err(AppError::new("未指定模组键"));
    }
    crate::mods::copy_mod_between_projects(&state.paths, &from, &to, component, key).await
}

// ---------------------------------------------------------------- 压缩包

#[tauri::command]
pub async fn list_archives(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let dir = config.archive_dir.clone();
    if dir.trim().is_empty() || !Path::new(&dir).is_dir() {
        return Ok(json!({ "dir": dir, "exists": false, "files": [] }));
    }
    let mut files = Vec::new();
    let mut cache = HashMap::new();
    let mut read = tokio::fs::read_dir(&dir).await?;
    while let Ok(Some(entry)) = read.next_entry().await {
        let name = entry.file_name().to_string_lossy().to_string();
        if !is_archive_name(&name) {
            continue;
        }
        let path = entry.path();
        let meta = entry.metadata().await?;
        let mut cached = state.library.analysis(&path, None).await;
        if let Some(value) = cached.as_mut() {
            if let Some(analysis) = value.get("analysis").cloned() {
                let keys = status_keys_from_value(&analysis);
                let status = installed_status(
                    &config,
                    &keys.server_keys,
                    &keys.client_keys,
                    &keys.patcher_keys,
                    &keys.root_keys,
                    &[],
                    &mut cache,
                )
                .await;
                value["installed"] = status;
            }
        }
        files.push(json!({
            "name": name,
            "size": meta.len(),
            "mtime": meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0),
            "cached": cached,
        }));
    }
    files.sort_by(|a, b| {
        b.get("mtime").and_then(|v| v.as_f64()).unwrap_or(0.0)
            .partial_cmp(&a.get("mtime").and_then(|v| v.as_f64()).unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(json!({ "dir": dir, "exists": true, "files": files }))
}

#[tauri::command]
pub async fn delete_archive(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let dir = require_archive_dir(&config)?;
    let name = Path::new(body.get("name").and_then(|v| v.as_str()).unwrap_or(""))
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if name.is_empty() || !is_archive_name(&name) {
        return Err(AppError::new("无效的压缩包名"));
    }
    let file = assert_inside(&dir, &dir.join(&name))?;
    if !file.exists() {
        return Err(AppError::new(format!("文件不存在: {name}")));
    }
    tokio::fs::remove_file(&file).await?;
    Ok(json!({ "ok": true, "name": name }))
}

/// 批量给压缩包改名，安装记录、下载记录、标签都跟着改。
#[tauri::command]
pub async fn rename_archives(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    require_archive_dir(&config)?;
    let items: Vec<crate::rename::Rename> = serde_json::from_value(body.get("items").cloned().unwrap_or_else(|| json!([])))?;
    crate::rename::rename_archives(&state.paths, &state.library, &config.archive_dir, &items).await
}

/// 要整理的是压缩包目录里的文件（`name`），还是从别处拖进来的（`path`）。
fn tidy_source(config: &Config, body: &Value) -> AppResult<(PathBuf, String)> {
    let name = text_of(body, "name");
    if name.is_empty() {
        let path = crate::util::normalize_path(Path::new(text_of(body, "path")));
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !is_archive_name(&name) {
            return Err(AppError::new("只能整理 zip / 7z / rar / tar 压缩包"));
        }
        return Ok((path, name));
    }
    let dir = require_archive_dir(config)?;
    if !is_archive_name(name) || Path::new(name).file_name().is_none_or(|n| n != name) {
        return Err(AppError::new("无效的压缩包名"));
    }
    let file = assert_inside(&dir, &dir.join(name))?;
    Ok((file, name.to_string()))
}

/// 看一个压缩包的目录要不要整理。
#[tauri::command]
pub async fn tidy_scan(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let (file, name) = tidy_source(&config, &body)?;
    let origin = state.library.origin(&file).await.unwrap_or(name);
    crate::tidy::scan(&state.paths, &file, &strip_archive_ext(&origin)).await
}

/// 检查 AI 安排的目录。
#[tauri::command]
pub async fn tidy_plan(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let moves: Vec<crate::tidy::Move> = serde_json::from_value(body.get("moves").cloned().unwrap_or_else(|| json!([])))?;
    crate::tidy::plan(&state.paths, text_of(&body, "id"), &moves).await
}

/// 按排好的目录重新打包，保存到压缩包目录。
#[tauri::command]
pub async fn tidy_apply(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    require_archive_dir(&config)?;
    let (file, _) = tidy_source(&config, &body)?;
    let known = state.library.analysis(&file, None).await.and_then(|v| v.get("forge").cloned()).unwrap_or(Value::Null);
    let (saved, kept) =
        crate::tidy::apply(&state.paths, &state.library, &config.archive_dir, text_of(&body, "id"), &file, text_of(&body, "to")).await?;
    let name = saved.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    // 已经整理好了，分析失败不算失败：列表里可以再分析一次
    let cached = analyze_file(&state, &config, &saved, &name, false, known).await.unwrap_or(Value::Null);
    Ok(json!({ "name": name, "kept": kept, "path": saved.to_string_lossy(), "cached": cached }))
}

/// 撤销整理，换回原来的压缩包。
#[tauri::command]
pub async fn tidy_undo(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let dir = require_archive_dir(&config)?;
    let known = state.library.analysis(&dir.join(text_of(&body, "name")), None).await;
    let known = known.and_then(|v| v.get("forge").cloned()).unwrap_or(Value::Null);
    let file =
        crate::tidy::undo(&state.paths, &state.library, &config.archive_dir, text_of(&body, "name"), text_of(&body, "kept"), text_of(&body, "old")).await?;
    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let cached = analyze_file(&state, &config, &file, &name, false, known).await.unwrap_or(Value::Null);
    Ok(json!({ "name": name, "cached": cached }))
}

/// 在 GitHub 上找项目简介，给 AI 起名时参考。
#[tauri::command]
pub async fn github_about(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let queries: Vec<String> = serde_json::from_value(body.get("queries").cloned().unwrap_or_else(|| json!([])))?;
    Ok(state.github.about(&queries).await)
}

#[tauri::command]
pub async fn archives_status(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let mut cache = HashMap::new();
    let mut statuses = Map::new();
    for item in body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default().into_iter().take(500) {
        let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let analysis = item.get("analysis").cloned().unwrap_or(json!({}));
        let keys = status_keys_from_value(&analysis);
        let status = installed_status(
            &config,
            &keys.server_keys,
            &keys.client_keys,
            &keys.patcher_keys,
            &keys.root_keys,
            &[],
            &mut cache,
        )
        .await;
        statuses.insert(name, status);
    }
    Ok(json!({ "statuses": statuses }))
}

#[tauri::command]
pub async fn analyze_archive(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let dir = require_archive_dir(&config)?;
    let name = Path::new(body.get("name").and_then(|v| v.as_str()).unwrap_or(""))
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let file = assert_inside(&dir, &dir.join(&name))?;
    if !file.exists() {
        return Err(AppError::new(format!("文件不存在: {name}")));
    }
    let enrich = body.get("enrich").and_then(|v| v.as_bool()).unwrap_or(false);
    if !enrich {
        if let Some(mut cached) = state.library.analysis(&file, None).await {
            let analysis = cached.get("analysis").cloned().unwrap_or(json!({}));
            let keys = status_keys_from_value(&analysis);
            cached["installed"] = installed_status(
                &config,
                &keys.server_keys,
                &keys.client_keys,
                &keys.patcher_keys,
                &keys.root_keys,
                &[],
                &mut HashMap::new(),
            )
            .await;
            return Ok(cached);
        }
    }
    analyze_file(&state, &config, &file, &name, enrich, Value::Null).await
}

/// 解压分析压缩包目录里的一个文件，结果写进缓存。`forge` 是已经知道的 Forge 信息，没有就传空。
async fn analyze_file(state: &AppState, config: &Config, file: &Path, name: &str, enrich: bool, mut forge: Value) -> AppResult<Value> {
    let (tmp_id, _dir, analysis) = extract_and_analyze(&state.paths, file, name).await?;
    let outcome = async {
        let root_parts = root_parts_of(&analysis).await;
        let installed = installed_status(
            config,
            &analysis.server_keys,
            &analysis.client_keys,
            &analysis.patcher_keys,
            &[],
            &root_parts,
            &mut HashMap::new(),
        )
        .await;
        if enrich {
            forge = Value::Null;
            let probe_name = if analysis.name.is_empty() {
                name.to_string()
            } else {
                analysis.name.clone()
            };
            let probe_key = analysis
                .client_keys
                .first()
                .or_else(|| analysis.server_keys.first())
                .cloned()
                .unwrap_or_else(|| probe_name.clone());
            if let Ok(Some(found)) = state.forge.match_mod(&probe_name, &probe_key).await {
                let id = found.get("id").and_then(|v| v.as_u64()).unwrap_or(0).to_string();
                let detail = state
                    .forge
                    .get(&format!("/mod/{id}"), 3_600_000)
                    .await
                    .ok()
                    .and_then(|v| v.get("data").cloned())
                    .unwrap_or(Value::Null);
                forge = json!({
                    "id": found.get("id"),
                    "name": found.get("name"),
                    "category": detail.get("category").and_then(|c| c.get("title")).cloned().unwrap_or(json!("")),
                    "teaser": detail.get("teaser").cloned().unwrap_or(json!("")),
                    "thumbnail": detail.get("thumbnail").cloned().unwrap_or(json!("")),
                    "latestVersion": found.get("latestVersion"),
                    "constraint": found.get("constraint"),
                    "fika": found.get("fika"),
                    "detailUrl": found.get("detailUrl"),
                    "confidence": found.get("confidence"),
                });
            }
        }
        let mut summary = analysis_summary(&analysis);
        let root_keys: Vec<String> = installed
            .as_object()
            .map(|states| {
                states
                    .values()
                    .filter_map(|st| st.get("root").and_then(|r| r.as_object()))
                    .flat_map(|r| r.keys().cloned())
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default();
        summary["rootKeys"] = json!(root_keys);
        // 从 GitHub 下载或手动关联过的，重新分析后仍然记得
        let downloads = state.library.downloads(&config.archive_dir).await;
        let github = record_of(&downloads, name).and_then(link_of).filter(|l| l.id.forge_id().is_none());
        let result = json!({
            "name": name,
            "analysis": summary,
            "installed": installed,
            "forge": if github.is_some() { Value::Null } else { forge },
            "github": github.map(|l| json!({ "id": l.id, "name": l.name, "version": l.version, "file": l.file })),
        });
        let _ = state.library.analysis(file, Some(result.clone())).await;
        Ok(result)
    }
    .await;
    rmrf(state.paths.temp_root.join(&tmp_id)).await;
    outcome
}

#[tauri::command]
pub async fn install_archives(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    require_archive_dir(&config)?;
    let target_ids = body
        .get("targets")
        .and_then(|v| v.as_array())
        .map(|list| list.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect::<Vec<_>>())
        .unwrap_or_else(|| vec!["main".to_string()]);
    let mut targets = Vec::new();
    for id in target_ids {
        targets.push(require_project(&config, &id)?);
    }
    if targets.is_empty() {
        return Err(AppError::new("未选择安装目标"));
    }
    let force = body.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
    let component_filter = match body.get("component").and_then(|v| v.as_str()) {
        Some("server") => Some("server"),
        Some("client") => Some("client"),
        _ => None,
    };
    let mut fam_cache = HashMap::new();
    for project in &targets {
        let detected = detect_project(&project.path).await;
        fam_cache.insert(project.id.clone(), project_family(&detected.spt_version));
    }
    let on_conflict = OnConflict::from_body(&body);
    let check_only = body.get("checkOnly").and_then(|v| v.as_bool()).unwrap_or(false);
    let downloads = state.library.downloads(&config.archive_dir).await;

    // 先把整批都解压分析好，查完冲突再开始写：用户取消时，前面的压缩包也不会已经装进去
    let mut items: Vec<(String, Result<BatchItem, Value>)> = Vec::new();
    for raw in body.get("names").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let name = Path::new(raw.as_str().unwrap_or(""))
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let file = Path::new(&config.archive_dir).join(&name);
        if !file.exists() {
            let failed = json!({ "name": name, "ok": false, "error": "文件不存在" });
            items.push((name, Err(failed)));
            continue;
        }
        let (tmp_dir, analysis) = match extract_and_analyze(&state.paths, &file, &name).await {
            Ok((_, tmp_dir, analysis)) => (tmp_dir, analysis),
            Err(err) => {
                let failed =
                    json!({ "name": name, "ok": false, "error": err.error, "topEntries": err.top_entries });
                items.push((name, Err(failed)));
                continue;
            }
        };
        // 同一 x.y 系列内视为可用，只拦截跨系列（如 4.0 / 5.0 模组装到 4.1）
        let mism: Vec<String> = targets
            .iter()
            .filter(|p| {
                !force
                    && compat_level(analysis.compat.as_ref(), fam_cache.get(&p.id).and_then(|f| f.as_ref()))
                        == Some(CompatLevel::Other)
            })
            .map(|p| p.id.clone())
            .collect();
        if !mism.is_empty() {
            rmrf(&tmp_dir).await;
            let failed = json!({
                "name": name,
                "ok": false,
                "compatMismatch": true,
                "error": format!("版本不兼容: 模组适配 SPT [{}]，与目标端不是同一系列", compat_label(analysis.compat.as_ref())),
                "targets": mism,
            });
            items.push((name, Err(failed)));
            continue;
        }
        let hint = body.get("forge").and_then(|v| v.get(&name));
        let extra = archive_source(&downloads, &name, hint);
        items.push((name, Ok(BatchItem { tmp_dir, analysis, extra })));
    }

    if on_conflict.is_none() || check_only {
        let mut scan = Scan::default();
        for (name, item) in &items {
            let Ok(item) = item else { continue };
            let label = &item.analysis.name;
            scan.add(&state.paths, &item.analysis, &same_side(&targets, component_filter), label, name, &item.extra).await;
        }
        if check_only || !scan.groups.is_empty() {
            for item in items.iter().filter_map(|(_, item)| item.as_ref().ok()) {
                rmrf(&item.tmp_dir).await;
            }
            return Ok(json!({ "results": [], "conflicts": scan.groups }));
        }
    }

    let mut results = Vec::new();
    for (name, item) in items {
        let BatchItem { tmp_dir, analysis, extra } = match item {
            Ok(item) => item,
            Err(failed) => {
                results.push(failed);
                continue;
            }
        };
        let outcome = install_to_sides(
            &state.paths,
            &analysis,
            &targets,
            &analysis.name,
            &name,
            &extra,
            component_filter,
            // 上面已经查过整批
            Some(on_conflict.unwrap_or(OnConflict::Overwrite)),
        )
        .await;
        rmrf(&tmp_dir).await;
        results.push(match outcome {
            SidesOutcome::Conflicts(groups) => json!({ "name": name, "ok": false, "conflicts": groups }),
            SidesOutcome::Done(SidesReport { rows, error: Some(error) }) => {
                json!({ "name": name, "ok": false, "error": error, "installed": rows })
            }
            SidesOutcome::Done(SidesReport { rows, error: None }) => json!({
                "name": name,
                "ok": true,
                "modName": analysis.name,
                "compat": if analysis.compat.is_some() { compat_label(analysis.compat.as_ref()) } else { String::new() },
                "serverKeys": analysis.server_keys,
                "clientKeys": analysis.client_keys,
                "installed": rows,
            }),
        });
    }
    Ok(json!({ "results": results }))
}

/// 批量安装里已经解压分析好的一个压缩包
struct BatchItem {
    tmp_dir: PathBuf,
    analysis: Analysis,
    extra: Value,
}

/// 拖拽/文件选择后的分析（替代 /api/upload）。
#[tauri::command]
pub async fn upload_archive(state: tauri::State<'_, AppState>, path: String) -> AppResult<Value> {
    let source = crate::util::normalize_path(Path::new(&path));
    let file_name = source
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let lower = file_name.to_lowercase();
    let meta = tokio::fs::metadata(&source)
        .await
        .map_err(|_| AppError::new(format!("找不到文件: {}", source.display())))?;
    let is_dir = meta.is_dir();
    if is_dir {
        if source.join("EscapeFromTarkov.exe").exists() || is_under(&state.paths.app_dir, &source) {
            return Err(AppError::new("不能把游戏目录或管理器目录当作模组拖入，请拖入模组的压缩包或解压出的模组文件夹"));
        }
        let (size, count) = crate::util::dir_size_and_count(&source).await;
        if size > 2 * 1024 * 1024 * 1024 || count > 20_000 {
            return Err(AppError::new(format!(
                "文件夹过大（{} 个文件，{}），不像单个模组。请只拖入模组本身的文件夹",
                count,
                crate::download::fmt_bytes(size)
            )));
        }
    } else if !(is_archive_name(&lower) || lower.ends_with(".gz") || lower.ends_with(".dll")) {
        return Err(AppError::new(
            "不支持的格式：请拖入 zip / 7z / rar / tar 压缩包、单个插件 DLL，或解压后的模组文件夹",
        ));
    }
    let id = uid();
    let up_dir = state.paths.temp_root.join(&id);
    let ex_dir = up_dir.join("extracted");
    tokio::fs::create_dir_all(&ex_dir).await?;
    let prepared = if is_dir {
        let mut written = Vec::new();
        let dest = ex_dir.join(crate::util::sanitize_name(&file_name));
        // 用户本地的模组文件夹可能含链接，复制其实际内容。
        crate::util::copy_tree_follow(&source, &dest, &ex_dir, &mut written).await
    } else {
        tar_extract(&state.paths, &source, &ex_dir).await
    };
    if let Err(err) = prepared {
        rmrf(&up_dir).await;
        return Err(err);
    }
    let base = if is_dir { file_name.clone() } else { strip_archive_ext(&file_name) };
    match analyze_extract(&state.paths, &ex_dir, &base).await {
        Ok(analysis) => {
            let config = load_config(&state.paths).await;
            let root_parts = root_parts_of(&analysis).await;
            let installed = installed_status(
                &config,
                &analysis.server_keys,
                &analysis.client_keys,
                &analysis.patcher_keys,
                &[],
                &root_parts,
                &mut HashMap::new(),
            )
            .await;
            Ok(json!({
                "uploadId": id,
                "archive": file_name,
                "analysis": analysis_summary(&analysis),
                "installed": installed,
                "forge": Value::Null,
            }))
        }
        Err(err) => {
            rmrf(&up_dir).await;
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn cancel_upload(state: tauri::State<'_, AppState>, upload_id: String) -> AppResult<Value> {
    let safe = sanitize_name(&upload_id);
    rmrf(state.paths.temp_root.join(safe)).await;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn install_upload(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let upload_id = sanitize_name(body.get("uploadId").and_then(|v| v.as_str()).unwrap_or(""));
    let up_dir = state.paths.temp_root.join(&upload_id);
    let ex_dir = up_dir.join("extracted");
    if !ex_dir.exists() {
        return Err(AppError::new("上传已过期, 请重新拖入压缩包"));
    }
    let archive = body.get("archive").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let base = strip_archive_ext(&archive);
    let analysis = analyze_extract(&state.paths, &ex_dir, &base).await?;
    let config = load_config(&state.paths).await;
    let mut targets = Vec::new();
    for id in body
        .get("targets")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
    {
        targets.push(require_project(&config, id.as_str().unwrap_or(""))?);
    }
    let force = body.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
    if !force {
        if let Some(compat) = analysis.compat.as_ref() {
            let mut mismatches = Vec::new();
            for project in &targets {
                let detected = detect_project(&project.path).await;
                let family = project_family(&detected.spt_version);
                if compat_level(Some(compat), family.as_ref()) == Some(CompatLevel::Other) {
                    mismatches.push(json!({
                        "project": project.id,
                        "projectName": project.name,
                        "projectVersion": if detected.spt_version.is_empty() { "未知".to_string() } else { detected.spt_version },
                        "modCompat": compat_label(Some(compat)),
                    }));
                }
            }
            if !mismatches.is_empty() {
                return Err(AppError::with_mismatches("版本不兼容", Value::Array(mismatches)));
            }
        }
    }
    let extra = confirmed_source(&body);
    let mod_name = body.get("name").and_then(|v| v.as_str()).unwrap_or("");
    if body.get("checkOnly").and_then(|v| v.as_bool()).unwrap_or(false) {
        let mut scan = Scan::default();
        scan.add(&state.paths, &analysis, &same_side(&targets, None), mod_name, &archive, &extra).await;
        return Ok(json!({ "results": [], "conflicts": scan.groups }));
    }
    let on_conflict = OnConflict::from_body(&body);
    let outcome =
        install_to_sides(&state.paths, &analysis, &targets, mod_name, &archive, &extra, None, on_conflict).await;
    let report = match outcome {
        // 保留上传的文件，用户选好后接着装
        SidesOutcome::Conflicts(groups) => return Ok(json!({ "results": [], "conflicts": groups })),
        SidesOutcome::Done(report) => report,
    };
    // 失败时保留上传的文件，用户排除问题后可以直接重试
    if let Some(error) = report.error {
        return Err(AppError::new(error));
    }
    rmrf(&up_dir).await;
    Ok(json!({ "results": report.rows }))
}

// ---------------------------------------------------------------- Forge

fn params_of(body: &Value) -> HashMap<String, String> {
    body.as_object()
        .map(|map| {
            map.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

#[tauri::command]
pub async fn forge_browse(state: tauri::State<'_, AppState>, query: Value) -> AppResult<Value> {
    let params = params_of(&query);
    let mut result = state.forge.browse(&params).await?;
    let local = forge_local_state(&state.paths, &load_config(&state.paths).await, &state.library).await?;
    if let Some(list) = result.get_mut("results").and_then(|v| v.as_array_mut()) {
        for item in list.iter_mut() {
            let id = item.get("id").and_then(|v| v.as_u64()).unwrap_or(0).to_string();
            item["local"] = local.get(&id).cloned().unwrap_or(Value::Null);
        }
    }
    result["network"] = state.forge.status().await;
    Ok(result)
}

#[tauri::command]
pub async fn forge_local(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    Ok(json!({
        "mods": forge_local_state(&state.paths, &config, &state.library).await?,
        "network": state.forge.status().await,
    }))
}

#[tauri::command]
pub async fn forge_categories(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    Ok(json!({
        "categories": state.forge.categories().await?,
        "network": state.forge.status().await,
    }))
}

#[tauri::command]
pub async fn forge_spt_versions(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    let mut versions: Vec<String> = Vec::new();
    let mut page = 1u64;
    loop {
        // 必须指定排序：不排序时 Forge 的分页不稳定，会重复返回 4.1.6、漏掉 4.1.5（2026-12-01 实测）
        match state
            .forge
            .get(&format!("/spt/versions?per_page=50&page={page}&sort=version"), 3_600_000)
            .await
        {
            Ok(value) => {
                for item in forge_data(&value) {
                    if let Some(version) = item.get("version").and_then(|v| v.as_str()) {
                        if version.split('.').count() == 3
                            && version.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
                            && !versions.iter().any(|v| v == version)
                        {
                            versions.push(version.to_string());
                        }
                    }
                }
                let last = value
                    .get("meta")
                    .and_then(|m| m.get("last_page"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1);
                if page >= last.max(1) {
                    break;
                }
                page += 1;
            }
            Err(err) => {
                let offline = state
                    .forge
                    .status()
                    .await
                    .get("offline")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if !offline {
                    return Err(err);
                }
                break;
            }
        }
    }
    // Forge 收录的版本（已正式发布）；只在本机探测到、Forge 尚未收录的（如 5.0 测试版）由前端标为测试版
    let forge_listed = versions.clone();
    let config = load_config(&state.paths).await;
    for project in list_projects(&config) {
        let detected = detect_project(&project.path).await;
        if detected.spt_version.split('.').count() == 3 && !versions.contains(&detected.spt_version) {
            versions.push(detected.spt_version);
        }
    }
    let by_version_desc = |a: &String, b: &String| match (norm_ver(a), norm_ver(b)) {
        (Some(va), Some(vb)) => crate::compat::cmp_ver(vb, va).cmp(&0),
        _ => std::cmp::Ordering::Equal,
    };
    versions.sort_by(by_version_desc);
    let mut forge_listed = forge_listed;
    forge_listed.sort_by(by_version_desc);
    Ok(json!({ "versions": versions, "forgeListed": forge_listed, "network": state.forge.status().await }))
}

#[tauri::command]
pub async fn forge_latest(state: tauri::State<'_, AppState>, id: String) -> AppResult<Value> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::new("无效的模组 ID"));
    }
    Ok(json!({ "latest": state.forge.latest(&id).await? }))
}

#[tauri::command]
pub async fn forge_mod(state: tauri::State<'_, AppState>, id: String) -> AppResult<Value> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::new("无效的模组 ID"));
    }
    let mod_path = format!("/mod/{id}");
    let (mod_value, versions) = tokio::try_join!(
        state.forge.get(&mod_path, 600_000),
        state.forge.versions(&id)
    )?;
    let detail = mod_value.get("data").cloned().unwrap_or(json!({}));
    let config = load_config(&state.paths).await;
    let local = forge_local_state(&state.paths, &config, &state.library).await?;
    let local = local.get(&id).cloned().unwrap_or(Value::Null);
    let list: Vec<Value> = versions
        .iter()
        .map(|v| {
            let constraint = v.get("spt_version_constraint").and_then(|x| x.as_str()).unwrap_or("");
            json!({
                "local": {
                    "downloads": local.get("downloads").and_then(|d| d.as_array()).map(|list| {
                        list.iter().filter(|item| item.get("version").and_then(|x| x.as_str()) == v.get("version").and_then(|x| x.as_str())).cloned().collect::<Vec<_>>()
                    }).unwrap_or_default(),
                    "installations": local.get("installations").cloned().unwrap_or(json!([])),
                },
                "id": v.get("id"),
                "version": v.get("version"),
                "constraint": constraint,
                "compat": crate::compat::parse_spt_range(constraint),
                "fika": v.get("fika_compatibility").cloned().unwrap_or(json!("")),
                "size": v.get("content_length").cloned().unwrap_or(json!(0)),
                "published": v.get("published_at").cloned().unwrap_or(json!("")),
                "downloads": v.get("downloads").cloned().unwrap_or(json!(0)),
                "description": v.get("description").cloned().unwrap_or(json!("")),
            })
        })
        .collect();
    Ok(json!({
        "mod": {
            "id": detail.get("id"),
            "name": detail.get("name"),
            "author": detail.get("owner").and_then(|o| o.get("name")).cloned().unwrap_or(json!("")),
            "teaser": detail.get("teaser").cloned().unwrap_or(json!("")),
            "fika": detail.get("fika_compatibility").map(|v| !v.is_null()).unwrap_or(false),
            "detailUrl": detail.get("detail_url").cloned().unwrap_or(json!("")),
            "thumbnail": detail.get("thumbnail").cloned().unwrap_or(json!("")),
            "description": detail.get("description").cloned().unwrap_or(json!("")),
        },
        "versions": list,
        "local": local,
    }))
}

#[tauri::command]
pub async fn forge_dependencies(
    state: tauri::State<'_, AppState>,
    id: String,
    version: String,
    spt: Option<String>,
) -> AppResult<Value> {
    let mut spt_version = spt.unwrap_or_default();
    if spt_version.is_empty() {
        let config = load_config(&state.paths).await;
        if !config.main_path.is_empty() {
            spt_version = detect_project(&config.main_path).await.spt_version;
        }
    }
    state.forge.dependencies(&id, &version, &spt_version).await
}

#[tauri::command]
pub async fn forge_download(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let dir = require_archive_dir(&config)?;
    let id = mod_id_of(&body, "id").map(|id| id.to_string()).unwrap_or_default();
    let version = body.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let versions = state.forge.versions(&id).await?;
    let found = versions
        .iter()
        .find(|v| v.get("version").and_then(|x| x.as_str()) == Some(&version))
        .cloned()
        .ok_or_else(|| AppError::new("未找到发布版本"))?;
    if let Some(record) = state.library.downloaded(&config.archive_dir, &id, &version).await {
        return Ok(json!({
            "ok": true,
            "file": record.get("name"),
            "reused": true,
        }));
    }
    let file = download_forge_version(&state.forge, &dir, &id, &version, &found).await?;
    let record = state
        .library
        .remember(&config.archive_dir, &id, &version, &file)
        .await?;
    Ok(json!({
        "ok": true,
        "file": record.get("name"),
        "reused": false,
    }))
}

#[tauri::command]
pub async fn forge_link_archive(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let source = source_of(&body, "id").ok_or_else(|| AppError::new("无效的模组 ID"))?;
    let id = source.to_string();
    let version = body.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if name != Path::new(&name).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
        || !is_archive_name(&name)
    {
        return Err(AppError::new("无效的本地压缩包名称"));
    }
    // GitHub 的版本号是从发布里认出来的，界面只给出认到的那些，不再查一次
    let known = match &source {
        Source::GitHub(_) => !version.is_empty(),
        Source::Forge(_) => {
            let versions = state.forge.versions(&id).await?;
            versions.iter().any(|v| v.get("version").and_then(|x| x.as_str()) == Some(&version))
        }
    };
    if !known {
        return Err(AppError::new("未找到发布版本"));
    }
    let dir = require_archive_dir(&config)?;
    let file = assert_inside(&dir, &dir.join(&name))?;
    if !file.is_file() {
        return Err(AppError::new("压缩包不存在"));
    }
    let (tmp_id, _dir, analysis) = extract_and_analyze(&state.paths, &file, &name).await?;
    let outcome = async {
        let root_parts = root_parts_of(&analysis).await;
        let installed = installed_status(
            &config,
            &analysis.server_keys,
            &analysis.client_keys,
            &analysis.patcher_keys,
            &[],
            &root_parts,
            &mut HashMap::new(),
        )
        .await;
        let mut summary = analysis_summary(&analysis);
        let root_keys: Vec<String> = installed
            .as_object()
            .map(|states| {
                states
                    .values()
                    .filter_map(|st| st.get("root").and_then(|r| r.as_object()))
                    .flat_map(|r| r.keys().cloned())
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default();
        summary["rootKeys"] = json!(root_keys);
        // 一致性检查：压缩包分析出的名称/版本与 Forge 模组信息比对。
        // 一致 → 直接关联；不一致 → 返回分析结果由前端询问；force → 仍按用户选择关联。
        let mod_name = body.get("modName").and_then(|v| v.as_str()).unwrap_or("");
        let force = body.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
        let link = Link {
            id: source.clone(),
            name: mod_name.to_string(),
            version: version.clone(),
            file: text_of(&body, "file").to_string(),
        };
        let github = source.forge_id().is_none();
        let consistent = archive_matches_forge(&analysis, &name, mod_name, &version);
        if !consistent && !force {
            return Ok::<Value, AppError>(json!({
                "ok": true,
                "consistent": false,
                "analyzed": true,
                "analysis": summary,
            }));
        }
        let _ = state
            .library
            .analysis(
                &file,
                Some(json!({
                    "name": name,
                    "analysis": summary,
                    "installed": installed,
                    "forge": if github { Value::Null } else { json!({
                        "id": link.id,
                        "name": if mod_name.is_empty() { analysis.name.clone() } else { mod_name.to_string() },
                        "confidence": "manual",
                        "latestVersion": version,
                    }) },
                    "github": github.then(|| json!({ "id": link.id, "name": link.name, "version": version, "file": link.file })),
                })),
            )
            .await;
        if github {
            let _ = state.library.remember_file(&config.archive_dir, &link, &name, &file).await;
        } else {
            let _ = state.library.remember(&config.archive_dir, &id, &version, &file).await;
        }
        for project in list_projects(&config) {
            for manifest in crate::mods::read_manifests(&state.paths, &project.id).await {
                let archive = manifest.get("archive").and_then(|v| v.as_str()).unwrap_or("");
                if archive != name {
                    continue;
                }
                let project_path = manifest.get("projectPath").and_then(|v| v.as_str()).unwrap_or("");
                if !project_path.is_empty()
                    && crate::util::normalize_path(Path::new(project_path))
                        != crate::util::normalize_path(Path::new(&project.path))
                {
                    continue;
                }
                let mut updated = manifest.clone();
                let named = Link::of_manifest(&manifest).filter(|old| mod_name.is_empty() && old.id == link.id);
                Link { name: named.map(|old| old.name).unwrap_or_else(|| link.name.clone()), ..link.clone() }.write(&mut updated);
                updated["projectPath"] = json!(crate::util::normalize_path(Path::new(&project.path)).to_string_lossy());
                let id_value = manifest.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                if !id_value.is_empty() {
                    let _ = write_json(
                        state.paths.manifest_dir(&project.id).join(format!("{id_value}.json")),
                        &updated,
                    )
                    .await;
                }
            }
        }
        Ok::<Value, AppError>(json!({ "ok": true, "consistent": true, "analysis": summary }))
    }
    .await;
    rmrf(state.paths.temp_root.join(&tmp_id)).await;
    outcome
}

/// 安装清单里的模组名是否比文件夹名更适合作为显示名。
///
/// 只在两者名称键互为包含关系时采用 (例如 `LootNet` ↔ `LootNetServer`),
/// 避免把同名文件夹的清单名错配到别的模组上。
fn manifest_name_better(manifest_name: &str, key: &str) -> bool {
    let a = norm_key(manifest_name);
    let b = norm_key(key);
    a.len() >= 3 && a != b && (a.contains(&b) || b.contains(&a))
}

/// 压缩包与 Forge 模组信息的一致性检查：
/// - 分析名/客户端/服务端键与 Forge 模组名（或版本文件名线索）模糊匹配；
/// - 文件名中包含 Forge 模组名的关键词则视为一致。
///
/// 无法判断时返回 true（不阻挠用户手动关联）。
fn archive_matches_forge(
    analysis: &crate::archive::Analysis,
    archive_name: &str,
    forge_name: &str,
    version: &str,
) -> bool {
    let norm = |s: &str| -> String {
        s.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || (*c as u32) >= 0x4e00 && (*c as u32) <= 0x9fff)
            .collect()
    };
    let forge_norm = norm(forge_name);
    let candidates = [
        analysis.name.as_str(),
        analysis.author.as_str(),
        &analysis.client_keys.join(" "),
        &analysis.server_keys.join(" "),
        archive_name,
    ];
    let hay = candidates.iter().map(|s| norm(s)).collect::<Vec<_>>().join(" ");
    if forge_norm.is_empty() {
        return true;
    }
    // 名称整体或至少 5 字符的片段命中即视为一致
    if hay.contains(&forge_norm) {
        return true;
    }
    let mut matched = false;
    for token in forge_norm.split_whitespace() {
        if token.chars().count() >= 5 && hay.contains(token) {
            matched = true;
            break;
        }
    }
    // 版本号线索
    if !version.is_empty() && hay.contains(version) {
        matched = true;
    }
    matched
}

#[tauri::command]
pub async fn forge_compat(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    forge_compat_check(&config, &state.forge).await
}

/// 抓取 Forge 模组图标（图床有防盗链，必须由后端带 Referer 获取）。
#[tauri::command]
pub async fn forge_icon(state: tauri::State<'_, AppState>, url: String) -> AppResult<Value> {
    if url.is_empty() {
        return Err(AppError::new("图标地址为空"));
    }
    let data_url = state.forge.fetch_icon(&state.paths, &url).await?;
    Ok(json!({ "dataUrl": data_url }))
}

#[tauri::command]
pub async fn forge_install(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    require_archive_dir(&config)?;
    let id = mod_id_of(&body, "id").map(|id| id.to_string()).unwrap_or_default();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::new("无效的模组 ID"));
    }
    let mut targets = Vec::new();
    for value in body
        .get("targets")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_else(|| vec![json!("main")])
    {
        targets.push(require_project(&config, value.as_str().unwrap_or(""))?);
    }
    if targets.is_empty() {
        return Err(AppError::new("未选择安装目标"));
    }
    let version = body.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let force = body.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
    let local = forge_local_state(&state.paths, &config, &state.library).await?;
    let existing = local.get(&id).cloned().unwrap_or(Value::Null);
    let confirm = body.get("confirmExisting").and_then(|v| v.as_bool()).unwrap_or(false);
    if !confirm {
        let has_download = existing
            .get("downloads")
            .and_then(|v| v.as_array())
            .map(|list| list.iter().any(|d| d.get("version").and_then(|v| v.as_str()) == Some(&version)))
            .unwrap_or(false);
        let has_install = existing
            .get("installations")
            .and_then(|v| v.as_array())
            .map(|list| {
                list.iter().any(|i| {
                    let project = i.get("project").and_then(|v| v.as_str()).unwrap_or("");
                    let state_name = i.get("state").and_then(|v| v.as_str()).unwrap_or("");
                    targets.iter().any(|t| t.id == project)
                        && ["installed", "disabled", "partial"].contains(&state_name)
                })
            })
            .unwrap_or(false);
        if has_download || has_install {
            return Ok(json!({
                "duplicate": true,
                "message": "已有下载或安装记录，请确认后继续；将优先使用本地包。",
                "local": existing,
            }));
        }
    }
    let on_conflict = OnConflict::from_body(&body);
    let mut extra = json!({});
    if let Some((dep_for, parent)) = body.get("depFor").and_then(|d| Some((d, mod_id_of(d, "id")?))) {
        extra["depFor"] = json!({ "id": parent.to_string(), "name": text_of(dep_for, "name") });
    }

    let key = format!("{id}:{version}");
    if body.get("withDependencies").and_then(|v| v.as_bool()).unwrap_or(false) {
        state.forge.begin_install(&key).await?;
        let result = async {
            let spt = detect_project(&targets[0].path).await.spt_version;
            let resolved = state.forge.dependencies(&id, &version, &spt).await?;
            let parent_name = state
                .forge
                .get(&format!("/mod/{id}"), 3_600_000)
                .await
                .ok()
                .and_then(|v| v.get("data").and_then(|d| d.get("name")).and_then(|n| n.as_str()).map(|s| s.to_string()))
                .unwrap_or_default();
            let sides = same_side(&targets, None);
            let prepare = |id: String, version: String| {
                let (state, config, targets) = (&state, &config, &sides);
                async move {
                    prepare_forge(
                        &state.paths,
                        config,
                        &state.forge,
                        &state.library,
                        &id,
                        &version,
                        targets,
                        force,
                        &json!({}),
                    )
                    .await
                }
            };
            // 本体和前置都先下载、解压好，查完冲突再开始写：用户取消时，前置也不会已经装进去
            let main_package = prepare(id.clone(), version.clone()).await?;
            if let Some(mismatch) = main_package.mismatch() {
                main_package.cleanup().await;
                return Ok(mismatch);
            }
            let mut deps = Vec::new();
            for dep in resolved.get("deps").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
                let dep_id = dep.get("id").and_then(|v| v.as_u64()).unwrap_or(0).to_string();
                let dep_name = dep.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let dep_version = dep.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let downloadable = dep.get("downloadable").and_then(|v| v.as_bool()).unwrap_or(false);
                let conflict = dep.get("conflict").and_then(|v| v.as_bool()).unwrap_or(false);
                let package = if !downloadable || conflict {
                    Err(if conflict { "版本约束冲突, 请手动处理" } else { "没有适配当前 SPT 版本的发布" }.to_string())
                } else {
                    let dep_key = format!("{dep_id}:{dep_version}");
                    state.forge.begin_install(&dep_key).await.ok();
                    let package = prepare(dep_id.clone(), dep_version.clone()).await;
                    state.forge.end_install(&dep_key).await;
                    package.map_err(|err| err.error)
                };
                deps.push((dep_id, dep_name, dep_version, package));
            }
            let packages = || deps.iter().filter_map(|(.., package)| package.as_ref().ok());
            if on_conflict.is_none() {
                let mut scan = Scan::default();
                for package in packages().filter(|p| p.mismatch().is_none()) {
                    package.scan(&mut scan, &state.paths, &sides).await;
                }
                main_package.scan(&mut scan, &state.paths, &sides).await;
                if !scan.groups.is_empty() {
                    for package in packages() {
                        package.cleanup().await;
                    }
                    main_package.cleanup().await;
                    return Ok(main_package.conflicts(scan.groups));
                }
            }
            let decided = Some(on_conflict.unwrap_or(OnConflict::Overwrite));
            let mut dep_results = Vec::new();
            for (dep_id, dep_name, dep_version, package) in &deps {
                let outcome = match package {
                    Ok(package) => {
                        let extra = json!({ "depFor": { "id": id, "name": parent_name } });
                        let outcome = package.install(&state.paths, &sides, &extra, decided).await;
                        package.cleanup().await;
                        outcome.map_err(|err| err.error)
                    }
                    Err(error) => Err(error.clone()),
                };
                dep_results.push(match outcome {
                    Ok(value) if value.get("ok").and_then(|v| v.as_bool()) == Some(true) => json!({
                        "id": dep_id,
                        "name": dep_name,
                        "version": value.get("version"),
                        "ok": true,
                        "file": value.get("file"),
                        "installed": value.get("installed"),
                    }),
                    Ok(value) => json!({
                        "id": dep_id,
                        "name": dep_name,
                        "version": dep_version,
                        "ok": false,
                        "error": if value.get("compatMismatch").and_then(|v| v.as_bool()) == Some(true) {
                            format!("版本不兼容: {}", value.get("modCompat").and_then(|v| v.as_str()).unwrap_or(""))
                        } else {
                            "安装失败".to_string()
                        },
                    }),
                    Err(error) => json!({
                        "id": dep_id,
                        "name": dep_name,
                        "version": dep_version,
                        "ok": false,
                        "error": error,
                    }),
                });
            }
            let dependencies: Vec<Value> = dep_results
                .iter()
                .filter(|d| d.get("ok").and_then(|v| v.as_bool()) == Some(true))
                .map(|d| json!({
                    "id": d.get("id"),
                    "name": d.get("name"),
                    "version": d.get("version"),
                }))
                .collect();
            let extra = json!({ "dependencies": dependencies });
            let installed = main_package.install(&state.paths, &sides, &extra, decided).await;
            main_package.cleanup().await;
            let mut main = installed?;
            main["dependencies"] = json!(dep_results);
            Ok(main)
        }
        .await;
        state.forge.end_install(&key).await;
        return result;
    }
    state.forge.begin_install(&key).await?;
    let result = perform_forge_install(
        &state.paths,
        &config,
        &state.forge,
        &state.library,
        &id,
        &version,
        &targets,
        force,
        &extra,
        on_conflict,
    )
    .await;
    state.forge.end_install(&key).await;
    result
}

// ---------------------------------------------------------------- 模组更新与关联

fn text_of<'a>(value: &'a Value, field: &str) -> &'a str {
    value.get(field).and_then(Value::as_str).unwrap_or("")
}

/// 界面传来的模组编号。界面不解释编号，拿到什么就传回什么：可能是数字，也可能是字符串。
fn mod_id_of(value: &Value, field: &str) -> Option<u64> {
    let id = value.get(field)?;
    id.as_u64().or_else(|| id.as_str()?.parse().ok()).filter(|id| *id > 0)
}

/// 同上，也可能是 GitHub 来源。
fn source_of(value: &Value, field: &str) -> Option<Source> {
    value.get(field).and_then(Source::of_value)
}

/// 安装确认窗口里选好的来源。编号和版本都有才算用户确认过，否则不记，免得把按名称匹配到的当成真的。
fn confirmed_source(body: &Value) -> Value {
    let (name, version) = (text_of(body, "forgeName").to_string(), text_of(body, "forgeVersion").to_string());
    match source_of(body, "forgeId") {
        Some(Source::Forge(id)) if !version.is_empty() => {
            json!({ "forgeId": id.to_string(), "forgeName": name, "forgeVersion": version })
        }
        Some(id) if !version.is_empty() => Link { id, name, version, file: text_of(body, "forgeFile").to_string() }.fields(),
        _ => json!({}),
    }
}

fn list_of<'a>(value: &'a Value, field: &str) -> &'a [Value] {
    value.get(field).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

fn link_targets(config: &Config, body: &Value) -> AppResult<Vec<links::Target>> {
    list_of(body, "items")
        .iter()
        .map(|item| {
            let component = text_of(item, "component");
            if !["server", "client", "patcher"].contains(&component) {
                return Err(AppError::new("未知组件类型"));
            }
            Ok(links::Target {
                project: require_project(config, text_of(item, "project"))?,
                component: component.to_string(),
                key: text_of(item, "key").to_string(),
            })
        })
        .collect()
}

/// 对照 Forge 和 GitHub 检查已关联的模组。`maxAge`（分钟）以内查过的不再联网，0 表示重新查。
#[tauri::command]
pub async fn mod_updates(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let minutes = body.get("maxAge").and_then(Value::as_i64).unwrap_or(0).clamp(0, 7 * 24 * 60);
    crate::updates::check(&state.paths, &config, &state.forge, &state.github, minutes * 60_000).await
}

/// 升级 SPT 前检查装着的模组。body 为 { version, from, fika, items: [{ tag, name, key, version, id, compat }] }。
#[tauri::command]
pub async fn spt_upgrade_check(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let mods = list_of(&body, "items")
        .iter()
        .take(1000)
        .map(|i| crate::spt_upgrade::Installed {
            tag: text_of(i, "tag").to_string(),
            name: text_of(i, "name").to_string(),
            key: text_of(i, "key").to_string(),
            version: text_of(i, "version").to_string(),
            source: source_of(i, "id"),
            compat: i.get("compat").and_then(|c| serde_json::from_value(c.clone()).ok()),
        })
        .collect();
    let fika = body.get("fika").and_then(Value::as_bool).unwrap_or(false);
    let (version, from) = (text_of(&body, "version"), text_of(&body, "from"));
    crate::spt_upgrade::check(&state.paths, &state.forge, &state.github, version, from, mods, fika).await
}

/// 要更新的这些模组还缺哪些前置。
#[tauri::command]
pub async fn mod_update_needs(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let wanted: Vec<(u64, String, String)> = list_of(&body, "items")
        .iter()
        .filter_map(|i| Some((mod_id_of(i, "id")?, text_of(i, "version").to_string(), text_of(i, "project").to_string())))
        .collect();
    let (needs, unknown) = crate::updates::missing_dependencies(&state.paths, &config, &state.forge, &wanted).await?;
    Ok(json!({ "needs": needs, "unknown": unknown }))
}

/// 更新一个模组：body 为 { id, ends: [{ project, version }] }。
#[tauri::command]
pub async fn mod_update(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    require_archive_dir(&config)?;
    let id = source_of(&body, "id").ok_or_else(|| AppError::new("无效的模组 ID"))?;
    let mut ends = Vec::new();
    for end in list_of(&body, "ends") {
        let version = text_of(end, "version");
        if version.is_empty() {
            return Err(AppError::new("没有指定要更新到的版本"));
        }
        ends.push((require_project(&config, text_of(end, "project"))?, version.to_string()));
    }
    if ends.is_empty() {
        return Err(AppError::new("未选择安装目标"));
    }
    ensure_stopped(&state, &config, "再更新模组").await?;
    let on_conflict = OnConflict::from_body(&body);
    let key = format!("update:{id}");
    state.forge.begin_install(&key).await?;
    let result = crate::updates::update(
        &state.paths,
        &config,
        &state.forge,
        &state.github,
        &state.library,
        &id,
        &ends,
        on_conflict,
    )
    .await;
    state.forge.end_install(&key).await;
    match &result {
        Ok(value) if value["ok"] != json!(true) => {
            crate::applog::info("updates", format!("模组 {id} 的新版会覆盖其他模组的文件，还没有安装"))
        }
        Ok(value) => crate::applog::info("updates", format!("已更新模组 {id} 到 {}", text_of(value, "version"))),
        Err(err) => crate::applog::error("updates", format!("更新模组 {id} 失败: {}", err.error)),
    }
    result
}

/// 把已安装的模组关联到来源：body 为 { items: [{ project, component, key }], id, name, version, file, auto }。
#[tauri::command]
pub async fn link_mod(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let targets = link_targets(&config, &body)?;
    let text = |field: &str| text_of(&body, field).to_string();
    let id = source_of(&body, "id").ok_or_else(|| AppError::new("无效的模组 ID"))?;
    let link = Link { id, name: text("name"), version: text("version"), file: text("file") };
    links::link(&state.paths, &targets, &link).await?;
    if let Some(auto) = body.get("auto").and_then(Value::as_bool) {
        links::set_auto(&state.paths, &link.id, auto).await?;
    }
    crate::applog::info("mods", format!("已关联 {} 个组件到 {} {}", targets.len(), link.id, link.version));
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn unlink_mod(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let targets = link_targets(&config, &body)?;
    links::unlink(&state.paths, &config, &targets).await?;
    crate::applog::info("mods", format!("已取消 {} 个组件的来源关联", targets.len()));
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn set_mod_auto_update(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let id = source_of(&body, "id").ok_or_else(|| AppError::new("无效的模组 ID"))?;
    links::set_auto(&state.paths, &id, body.get("on").and_then(Value::as_bool).unwrap_or(false)).await?;
    Ok(json!({ "ok": true }))
}

/// 给没有关联的模组找来源：Forge 上名称对得上的模组，和写在模组文件里的 GitHub 项目。
/// body 为 { items: [{ tag, name, key, parts: [{ project, component, key }] }] }。
#[tauri::command]
pub async fn suggest_mod_links(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let list = || list_of(&body, "items").iter().take(500);
    let text = |i: &Value, field: &str| text_of(i, field).to_string();
    let items = list().map(|i| (text(i, "tag"), text(i, "name"), text(i, "key"))).collect();
    let files = list()
        .map(|i| {
            let parts = link_targets(&config, &json!({ "items": list_of(i, "parts") })).unwrap_or_default();
            (text(i, "tag"), vec![text(i, "name")], parts)
        })
        .collect();
    let (found, github) =
        tokio::join!(crate::updates::suggest(&state.forge, items), crate::updates::suggest_github(files));
    Ok(json!({ "found": found, "github": github }))
}

/// 查看一个 GitHub 项目发布过哪些版本和文件。`url` 可以是链接，也可以是「作者/项目」。
#[tauri::command]
pub async fn github_project(state: tauri::State<'_, AppState>, url: String) -> AppResult<Value> {
    Ok(state.github.project(&url).await)
}

/// 从 GitHub 下载选好的文件：body 为 { repo, tag, files: [文件名], targets, install, force }。
#[tauri::command]
pub async fn github_download(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    require_archive_dir(&config)?;
    let names: Vec<String> = list_of(&body, "files").iter().filter_map(Value::as_str).map(str::to_string).collect();
    let mut targets = Vec::new();
    if body.get("install").and_then(Value::as_bool).unwrap_or(false) {
        for id in list_of(&body, "targets") {
            targets.push(require_project(&config, id.as_str().unwrap_or(""))?);
        }
        if targets.is_empty() {
            return Err(AppError::new("未选择安装目标"));
        }
    }
    let (repo, tag) = (text_of(&body, "repo"), text_of(&body, "tag"));
    let force = body.get("force").and_then(Value::as_bool).unwrap_or(false);
    let key = format!("github:{}@{tag}", repo.to_lowercase());
    state.forge.begin_install(&key).await?;
    let on_conflict = OnConflict::from_body(&body);
    let result = state
        .github
        .download_files(&state.paths, &config, &state.library, repo, tag, &names, &targets, force, on_conflict)
        .await;
    state.forge.end_install(&key).await;
    if let Ok(value) = &result {
        for r in list_of(value, "results") {
            let (name, error) = (text_of(r, "name"), text_of(r, "error"));
            match r["ok"] == json!(true) {
                true => crate::applog::info("github", format!("{repo} {tag}：{name} {}", if targets.is_empty() { "已下载" } else { "已安装" })),
                false => crate::applog::warn("github", format!("{repo} {tag}：{name} 没有装上 {error}")),
            }
        }
    }
    result
}

#[tauri::command]
pub async fn forge_search(state: tauri::State<'_, AppState>, query: String) -> AppResult<Value> {
    crate::updates::search(&state.forge, &query).await
}

// ---------------------------------------------------------------- 下载任务 / 网络

#[tauri::command]
pub async fn download_tasks(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    Ok(json!({ "tasks": state.net.tasks_json() }))
}

#[tauri::command]
pub async fn download_cancel(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let key = body.get("key").and_then(|v| v.as_str()).unwrap_or("");
    Ok(json!({ "ok": state.net.cancel(key) }))
}

#[tauri::command]
pub async fn download_dismiss(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let key = body.get("key").and_then(|v| v.as_str()).unwrap_or("");
    state.net.dismiss(key);
    Ok(json!({ "ok": true }))
}

/// 网络诊断。可带未保存的 downloadProxy / githubMirror 先试用，不写入配置。
#[tauri::command]
pub async fn network_test(state: tauri::State<'_, AppState>, body: Option<Value>) -> AppResult<Value> {
    let body = body.unwrap_or(Value::Null);
    let mut settings = state.net.settings();
    if let Some(value) = body.get("downloadProxy").and_then(|v| v.as_str()) {
        settings.proxy = crate::download::normalize_proxy(value)?;
    }
    if let Some(value) = body.get("githubMirror").and_then(|v| v.as_str()) {
        settings.github_mirror = crate::download::normalize_mirror(value)?;
    }
    let net = if settings == state.net.settings() {
        state.net.clone()
    } else {
        let trial = crate::download::Net::new();
        trial.apply(settings.clone());
        trial
    };
    let results = net.diagnose().await;
    let bad = results.iter().filter(|x| x.get("ok").and_then(Value::as_bool) != Some(true)).count();
    crate::applog::log_level(
        if bad > 0 { "WARN" } else { "INFO" },
        "network",
        format!("网络连通性测试完成: 总计 {} 项, 异常 {} 项", results.len(), bad),
    );
    let mode = match settings.proxy.as_str() {
        "" => "跟随系统代理".to_string(),
        "direct" => "直连（不使用代理）".to_string(),
        other => format!("代理 {other}"),
    };
    Ok(json!({ "results": results, "mode": mode }))
}

// ---------------------------------------------------------------- SPT 安装

#[tauri::command]
pub async fn spt_releases(
    state: tauri::State<'_, AppState>,
    refresh: Option<bool>,
) -> AppResult<Value> {
    let force = refresh.unwrap_or(false);
    let mut data = state.installer.fetch_releases(&state.net, force).await;
    let first_ch = data
        .get("releases")
        .and_then(|v| v.as_array())
        .and_then(|list| list.first())
        .and_then(|r| r.get("runtimeChannel"))
        .and_then(|v| v.as_str())
        .unwrap_or("10.0")
        .to_string();
    data["runtimes"] = crate::prep::detect_runtimes(&first_ch);
    Ok(data)
}

// ---------------------------------------------------------------- 准备工作 / 直链下载安装

#[tauri::command]
pub async fn prep_runtimes(channel: Option<String>) -> AppResult<Value> {
    let ch = channel.unwrap_or_else(|| "10.0".to_string());
    Ok(crate::prep::detect_runtimes(&ch))
}

#[tauri::command]
pub async fn prep_install_runtime(
    state: tauri::State<'_, AppState>,
    body: Value,
) -> AppResult<Value> {
    let channel = body
        .get("channel")
        .and_then(|v| v.as_str())
        .unwrap_or("10.0")
        .to_string();
    let kind = body
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop")
        .to_string();
    let paths = state.paths.clone();
    let net = state.net.clone();
    let job_id = crate::jobs::start_job(state.jobs.clone(), move |job| async move {
        crate::prep::install_runtime(&paths, &net, &channel, &kind, move |message| {
            let job = job.clone();
            tokio::spawn(async move { crate::jobs::log_line(&job, message).await });
        })
        .await
    })
    .await;
    Ok(json!({ "jobId": job_id }))
}

#[tauri::command]
pub async fn prep_catalog(
    state: tauri::State<'_, AppState>,
    refresh: Option<bool>,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    crate::prep::catalog_status(&state.paths, &config, &state.net, &state.github, &state.forge, refresh.unwrap_or(false)).await
}

#[tauri::command]
pub async fn prep_install_item(
    state: tauri::State<'_, AppState>,
    body: Value,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let item_id = body
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let Some(def) = crate::prep::find_catalog(&item_id) else {
        return Err(AppError::new(format!("未知工具项：{item_id}")));
    };
    if def.kind != "exe" {
        require_archive_dir(&config)?;
    }
    let do_install = body.get("install").and_then(|v| v.as_bool()).unwrap_or(true);
    let launch = body.get("launch").and_then(|v| v.as_bool()).unwrap_or(false);
    let target_dir = body
        .get("targetDir")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let mut targets = Vec::new();
    if let Some(arr) = body.get("targets").and_then(|v| v.as_array()) {
        for v in arr {
            if let Some(id) = v.as_str() {
                targets.push(require_project(&config, id)?);
            }
        }
    }
    let paths = state.paths.clone();
    let net = state.net.clone();
    let (github, forge) = (state.github.clone(), state.forge.clone());
    let library = state.library.clone();
    let job_id = crate::jobs::start_job(state.jobs.clone(), move |job| async move {
        crate::prep::install_catalog_item(
            &paths,
            &config,
            &net,
            &github,
            &forge,
            &library,
            &item_id,
            &targets,
            target_dir.as_deref(),
            launch,
            do_install,
            move |message| {
                let job = job.clone();
                tokio::spawn(async move { crate::jobs::log_line(&job, message).await });
            },
        )
        .await
    })
    .await;
    Ok(json!({ "jobId": job_id }))
}

#[tauri::command]
pub async fn prep_official_zh(
    state: tauri::State<'_, AppState>,
    body: Value,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let project_id = body
        .get("project")
        .and_then(|v| v.as_str())
        .unwrap_or("main");
    let project = require_project(&config, project_id)?;
    ensure_stopped(&state, &config, "再修改语言文件").await?;
    let include_tw = body
        .get("includeTw")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let paths = state.paths.clone();
    let net = state.net.clone();
    let community = state.community.clone();
    let job_id = crate::jobs::start_job(state.jobs.clone(), move |job| async move {
        crate::prep::install_official_zh_locales(
            &paths,
            &net,
            &community,
            &project,
            include_tw,
            move |message| {
                let job = job.clone();
                tokio::spawn(async move { crate::jobs::log_line(&job, message).await });
            },
        )
        .await
    })
    .await;
    Ok(json!({ "jobId": job_id }))
}

#[tauri::command]
pub async fn prep_download_url(
    state: tauri::State<'_, AppState>,
    body: Value,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let url = body
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    crate::prep::classify_link(&url)?;
    let mode = body
        .get("mode")
        .and_then(|v| v.as_str())
        .unwrap_or("mod")
        .to_string();
    if mode != "language" {
        require_archive_dir(&config)?;
    }
    let auto_install = body
        .get("autoInstall")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let mut targets = Vec::new();
    if let Some(arr) = body.get("targets").and_then(|v| v.as_array()) {
        for v in arr {
            if let Some(id) = v.as_str() {
                targets.push(require_project(&config, id)?);
            }
        }
    }
    let paths = state.paths.clone();
    let net = state.net.clone();
    let forge = state.forge.clone();
    let library = state.library.clone();
    let job_id = crate::jobs::start_job(state.jobs.clone(), move |job| async move {
        crate::prep::download_from_url(
            &paths,
            &config,
            &net,
            &forge,
            &library,
            &url,
            &mode,
            &targets,
            auto_install,
            move |message| {
                let job = job.clone();
                tokio::spawn(async move { crate::jobs::log_line(&job, message).await });
            },
        )
        .await
    })
    .await;
    Ok(json!({ "jobId": job_id }))
}

#[tauri::command]
pub async fn spt_download(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let version = body.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let installer = state.installer.clone();
    let net = state.net.clone();
    let job_id = crate::jobs::start_job(state.jobs.clone(), move |job| async move {
        installer
            .acquire_download(&net, &version, move |message| {
                let job = job.clone();
                tokio::spawn(async move { crate::jobs::log_line(&job, message).await });
            })
            .await
    })
    .await;
    Ok(json!({ "jobId": job_id }))
}

#[tauri::command]
pub async fn spt_prepare(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let installer = state.installer.clone();
    let source = body.get("sourcePath").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let target = body.get("targetPath").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let spt_path = body.get("sptPath").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let job_id = crate::jobs::start_job(state.jobs.clone(), move |job| async move {
        installer
            .prepare(&source, &target, &spt_path, false, move |message| {
                let job = job.clone();
                tokio::spawn(async move { crate::jobs::log_line(&job, message).await });
            })
            .await
    })
    .await;
    Ok(json!({ "jobId": job_id }))
}

/// SPT 安装完成后把安装目录设为主端，并写回安装结果（`mainSet`、`previousMain`）。
///
/// 以前安装流程只在日志里写「已设为主端」，配置里的主端目录并没有更新，
/// 「设置 → 目录」仍显示未设置，概览、模组管理等也都读不到新装的 SPT。
pub(crate) async fn adopt_installed_main(paths: &crate::paths::Paths, records: &crate::records::Records, summary: &mut Value) -> AppResult<()> {
    let target = summary.get("target").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if target.is_empty() {
        return Ok(());
    }
    let detected = detect_project(&target).await;
    if !detected.valid || !detected.has_server_exe {
        summary["mainSet"] = json!(false);
        return Ok(());
    }
    let mut config = load_config(paths).await;
    let before = config.clone();
    let previous = config.main_path.clone();
    let changed = previous.is_empty() || !crate::util::same_location(Path::new(&previous), Path::new(&target));
    config.main_path = crate::util::normalize_path(Path::new(&target)).to_string_lossy().to_string();
    // 新主端与原 Fika / Headless 端是同一目录时（例如把旧 Headless 目录清空后重装），清掉第二端避免冲突
    // 装的是另一个系列时，原来的 Fika 端连不上它，和原来的主端一起记下来，之后整套换回去
    let other_series = !config.headless_path.is_empty()
        && crate::compat::series_label(&detect_project(&config.headless_path).await.spt_version)
            != crate::compat::series_label(&detected.spt_version);
    if !config.headless_path.is_empty()
        && (other_series || crate::util::same_location(Path::new(&config.main_path), Path::new(&config.headless_path)))
    {
        config.headless_path.clear();
        config.headless_enabled = false;
    }
    if changed {
        crate::spt_update::remember(paths, &before).await?;
    }
    if let Err(err) = crate::save_sync::leaving(paths, &before, &config).await {
        crate::applog::warn("saves", format!("没能记住原来的 Fika 目录：{}", err.error));
    }
    save_config(paths, &config).await?;
    if let Err(err) = crate::save_sync::switched(paths, records, &before, &config).await {
        crate::applog::warn("saves", format!("没能记住原来的 Fika 目录：{}", err.error));
    }
    summary["mainSet"] = json!(true);
    summary["mainName"] = json!(crate::config::project_from_config(&config, "main").map_or("主端".into(), |p| p.name));
    summary["previousMain"] = json!(if changed { previous } else { String::new() });
    Ok(())
}

#[tauri::command]
pub async fn spt_install(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let installer = state.installer.clone();
    let paths = state.paths.clone();
    let records = state.records.clone();
    let token = body.get("token").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let job_id = crate::jobs::start_job(state.jobs.clone(), move |job| async move {
        let mut summary = installer
            .install(&token, {
                let job = job.clone();
                move |message| {
                    let job = job.clone();
                    tokio::spawn(async move { crate::jobs::log_line(&job, message).await });
                }
            })
            .await?;
        adopt_installed_main(&paths, &records, &mut summary).await?;
        crate::jobs::log_line(&job, main_adopted_message(&summary)).await;
        Ok(summary)
    })
    .await;
    Ok(json!({ "jobId": job_id }))
}

fn main_adopted_message(summary: &Value) -> String {
    let target = summary.get("target").and_then(|v| v.as_str()).unwrap_or("");
    if summary.get("mainSet").and_then(|v| v.as_bool()) != Some(true) {
        return format!("文件已安装到 {target}，但没有识别到 SPT 服务端，未设为主端。请在「设置 → 目录」中检查。");
    }
    // 只当服务器的电脑上叫「服务器」
    let name = summary.get("mainName").and_then(|v| v.as_str()).unwrap_or("主端");
    match summary.get("previousMain").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        Some(previous) => format!("已把{name}从 {previous} 切换为 {target}。原目录的文件保持不变。"),
        None => format!("已设为{name}：{target}"),
    }
}

/// 查找本机已安装的 SPT（官方安装器装完后，或用户不记得装在哪里时使用）。
#[tauri::command]
pub async fn spt_find_installs(state: tauri::State<'_, AppState>, dir: Option<String>) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let found = tokio::task::spawn_blocking(|| crate::discover::scan(&crate::discover::default_roots()))
        .await
        .map_err(|e| AppError::new(format!("查找失败：{e}")))?;
    let mut items = Vec::new();
    // 用户指定的位置可能不在常见的地方，单独看一眼
    let extra = dir.map(PathBuf::from).filter(|d| crate::detect::server_exe_base(d).is_some());
    let extra = extra.filter(|d| !found.iter().any(|(f, _)| crate::util::same_location(f, d)));
    let found = found.into_iter().chain(extra.map(|d| (d, crate::discover::InstallKind::Modern)));
    for (dir, kind) in found {
        let text = dir.to_string_lossy().to_string();
        let detected = detect_project(&text).await;
        let is_main = !config.main_path.is_empty() && crate::util::same_location(&dir, Path::new(&config.main_path));
        let is_headless =
            !config.headless_path.is_empty() && crate::util::same_location(&dir, Path::new(&config.headless_path));
        items.push(json!({
            "path": text,
            "legacy": kind == crate::discover::InstallKind::Legacy,
            "sptVersion": detected.spt_version,
            "buildType": detected.build_type,
            "isFika": detected.is_fika,
            "isHeadless": detected.is_headless,
            "createdMs": crate::discover::created_ms(&dir),
            "isMain": is_main,
            "isHeadlessSide": is_headless,
        }));
    }
    // 最近创建的排在前面（刚用官方安装器装好的通常就是第一个）
    items.sort_by_key(|v| -v.get("createdMs").and_then(|x| x.as_i64()).unwrap_or(0));
    Ok(json!({ "items": items }))
}

#[tauri::command]
pub async fn spt_discard(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    state
        .installer
        .discard(body.get("token").and_then(|v| v.as_str()).unwrap_or(""))
        .await;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn spt_auto_install(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let installer = state.installer.clone();
    let source = body.get("sourcePath").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let target = body.get("targetPath").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let version = body.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let net = state.net.clone();
    let paths = state.paths.clone();
    let records = state.records.clone();
    let job_id = crate::jobs::start_job(state.jobs.clone(), move |job| async move {
        let log = {
            let job = job.clone();
            move |message: String| {
                let job = job.clone();
                tokio::spawn(async move { crate::jobs::log_line(&job, message).await });
            }
        };
        installer.validate(&source, &target, "").await?;
        let downloaded = installer.acquire_download(&net, &version, log).await?;
        let spt_path = downloaded.get("path").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let plan = installer
            .prepare(&source, &target, &spt_path, true, {
                let job = job.clone();
                move |message: String| {
                    let job = job.clone();
                    tokio::spawn(async move { crate::jobs::log_line(&job, message).await });
                }
            })
            .await?;
        let token = plan.get("token").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let result = installer
            .install(&token, {
                let job = job.clone();
                move |message: String| {
                    let job = job.clone();
                    tokio::spawn(async move { crate::jobs::log_line(&job, message).await });
                }
            })
            .await;
        installer.discard(&token).await;
        let mut summary = result?;
        adopt_installed_main(&paths, &records, &mut summary).await?;
        crate::jobs::log_line(&job, main_adopted_message(&summary)).await;
        Ok(summary)
    })
    .await;
    Ok(json!({ "jobId": job_id }))
}

/// 「版本」页：用过的几套 SPT、更新前的备份。
#[tauri::command]
pub async fn spt_overview(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    state.recovery.run(&state.paths).await;
    Ok(crate::spt_update::overview(&state.paths, &load_config(&state.paths).await).await)
}

/// 更新到 `version` 前要告诉用户的情况。只读，不下载。
#[tauri::command]
pub async fn spt_update_check(state: tauri::State<'_, AppState>, version: String) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    crate::spt_update::check(&state.paths, &config, &state.installer, &state.net, &version).await
}

/// 直接更新现在的目录。body 为 { version, file }，`file` 是用户自己下载的包，可以没有。
#[tauri::command]
pub async fn spt_update_apply(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    ensure_stopped(&state, &config, "再更新 SPT").await?;
    let (version, file) = (text_of(&body, "version").to_string(), text_of(&body, "file").to_string());
    let (paths, installer, net) = (state.paths.clone(), state.installer.clone(), state.net.clone());
    let job_id = crate::jobs::start_job(state.jobs.clone(), move |job| async move {
        let log = move |message: String| {
            let job = job.clone();
            tokio::spawn(async move { crate::jobs::log_line(&job, message).await });
        };
        let ask = crate::spt_update::Job { paths: &paths, config: &config, version: &version, file: &file };
        crate::spt_update::apply(ask, &installer, &net, log).await
    })
    .await;
    Ok(json!({ "jobId": job_id }))
}

/// 停下还没开始写文件的更新。`stopped` 为假说明已经在换文件，停不了。
#[tauri::command]
pub async fn spt_update_cancel(state: tauri::State<'_, AppState>, version: String) -> AppResult<Value> {
    Ok(json!({ "stopped": crate::spt_update::cancel(&state.net, &version) }))
}

/// 退回更新前。body 为 { id, saves }，`saves` 为 "old" 时存档也换回更新前的。
#[tauri::command]
pub async fn spt_update_undo(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    ensure_stopped(&state, &config, "再退回").await?;
    let old = text_of(&body, "saves") == "old";
    crate::spt_update::undo(&state.paths, &state.records, &config, text_of(&body, "id"), old).await
}

#[tauri::command]
pub async fn spt_update_drop(state: tauri::State<'_, AppState>, id: String) -> AppResult<Value> {
    crate::spt_update::drop_backup(&state.paths, &id).await?;
    Ok(json!({ "ok": true }))
}

/// 换成另一套 SPT，主端和它的 Fika 端一起换。
#[tauri::command]
pub async fn spt_switch(state: tauri::State<'_, AppState>, main: String) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    ensure_stopped(&state, &config, "再换成另一套").await?;
    crate::spt_update::switch(&state.paths, &state.records, &config, &main).await
}

// ---------------------------------------------------------------- 汉化

#[tauri::command]
pub async fn localization_files(state: tauri::State<'_, AppState>, project: String) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let target = require_project(&config, &project)?;
    state.localization.scan(&target.path).await
}

#[tauri::command]
pub async fn localization_history(
    state: tauri::State<'_, AppState>,
    project: String,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let target = require_project(&config, &project)?;
    Ok(json!({ "records": state.localization.history(&target.path).await }))
}

#[tauri::command]
pub async fn localization_preview(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let target = require_project(
        &config,
        body.get("project").and_then(|v| v.as_str()).unwrap_or("main"),
    )?;
    state
        .localization
        .preview(
            &target.path,
            body.get("relativePath").and_then(|v| v.as_str()).unwrap_or(""),
            body.get("translations").unwrap_or(&Value::Null),
            body.get("source").and_then(|v| v.as_str()).unwrap_or("本地语言包"),
        )
        .await
}

#[tauri::command]
pub async fn localization_apply(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let target = require_project(
        &config,
        body.get("project").and_then(|v| v.as_str()).unwrap_or("main"),
    )?;
    ensure_stopped(&state, &config, "再修改语言文件").await?;
    state
        .localization
        .apply(body.get("token").and_then(|v| v.as_str()).unwrap_or(""), &target.path)
        .await
}

#[tauri::command]
pub async fn localization_restore(
    state: tauri::State<'_, AppState>,
    body: Value,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let target = require_project(
        &config,
        body.get("project").and_then(|v| v.as_str()).unwrap_or("main"),
    )?;
    state
        .localization
        .restore(&target.path, body.get("id").and_then(|v| v.as_str()).unwrap_or(""))
        .await
}

#[tauri::command]
pub async fn community_folders(state: tauri::State<'_, AppState>, project: String) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let target = require_project(&config, &project)?;
    state.community.folders(&target.path).await
}

#[tauri::command]
pub async fn community_history(
    state: tauri::State<'_, AppState>,
    project: String,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let target = require_project(&config, &project)?;
    state.community.history(&target.path).await
}

#[tauri::command]
pub async fn community_preview(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let target = require_project(
        &config,
        body.get("project").and_then(|v| v.as_str()).unwrap_or("main"),
    )?;
    let community = state.community.clone();
    let path = target.path.clone();
    let job_id = crate::jobs::start_job(state.jobs.clone(), move |_job| async move {
        community.preview(&path, &body).await
    })
    .await;
    Ok(json!({ "jobId": job_id }))
}

#[tauri::command]
pub async fn community_apply(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let target = require_project(
        &config,
        body.get("project").and_then(|v| v.as_str()).unwrap_or("main"),
    )?;
    ensure_stopped(&state, &config, "再修改语言文件").await?;
    let token = body.get("token").and_then(|v| v.as_str()).unwrap_or("");
    let res = state.community.apply(&target.path, token).await?;
    state.community.sync_core_replacements(&state.paths, &target, token).await;
    Ok(res)
}

#[tauri::command]
pub async fn community_restore(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let target = require_project(
        &config,
        body.get("project").and_then(|v| v.as_str()).unwrap_or("main"),
    )?;
    let id = body.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if !state.community.is_mods(id).await {
        ensure_stopped(&state, &config, "再修改语言文件").await?;
    }
    state.community.restore(&target.path, id).await
}

// ---------------------------------------------------------------- 模组汉化（F12 设置界面）

async fn loc_project(state: &tauri::State<'_, AppState>, body: &Value) -> AppResult<Project> {
    let config = load_config(&state.paths).await;
    require_project(&config, body.get("project").and_then(|v| v.as_str()).unwrap_or("main"))
}

/// 请求里的 `project` 对应的游戏目录
async fn loc_root(state: &tauri::State<'_, AppState>, body: &Value) -> AppResult<String> {
    Ok(loc_project(state, body).await?.path)
}

fn str_field<'a>(body: &'a Value, key: &str) -> &'a str {
    body.get(key).and_then(|v| v.as_str()).unwrap_or("")
}

fn list_field<T: serde::de::DeserializeOwned>(body: &Value, key: &str) -> AppResult<Vec<T>> {
    let list = body.get(key).cloned().unwrap_or_else(|| json!([]));
    serde_json::from_value(list).map_err(|e| AppError::new(format!("请求内容不对：{e}")))
}

#[tauri::command]
pub async fn mod_loc_list(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let project = loc_project(&state, &body).await?;
    let partners = crate::mod_loc::find::partners(&state.paths, &project).await;
    crate::mod_loc::list(&state.paths, &project.path, partners).await
}

#[tauri::command]
pub async fn mod_loc_content(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    crate::mod_loc::content(&state.paths, &loc_root(&state, &body).await?, str_field(&body, "guid")).await
}

/// 译文存进管理器，不动游戏目录
#[tauri::command]
pub async fn mod_loc_save(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let root = loc_root(&state, &body).await?;
    let items = list_field(&body, "items")?;
    crate::mod_loc::save(&state.paths, &root, str_field(&body, "guid"), &items, str_field(&body, "by"), str_field(&body, "model")).await
}

/// 装到某一端。只写译文文件，F12 中文插件会自己读取，所以游戏开着也能装。
#[tauri::command]
pub async fn mod_loc_install(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let root = loc_root(&state, &body).await?;
    let targets = list_field(&body, "items")?;
    crate::mod_loc::install(&state.paths, &state.community, &root, &targets, str_field(&body, "label")).await
}

#[tauri::command]
pub async fn mod_loc_toggle(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let root = loc_root(&state, &body).await?;
    let guids: Vec<String> = list_field(&body, "guids")?;
    crate::mod_loc::toggle(&state.community, &root, &guids, body.get("on").and_then(|v| v.as_bool()).unwrap_or(false)).await
}

#[tauri::command]
pub async fn mod_loc_remove(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let root = loc_root(&state, &body).await?;
    let guids: Vec<String> = list_field(&body, "guids")?;
    crate::mod_loc::remove(&state.paths, &state.community, &root, &guids, str_field(&body, "label")).await
}

/// 查一个模组有没有现成的中文。正在看哪个地方逐条发给界面。
#[tauri::command]
pub async fn mod_loc_find(
    state: tauri::State<'_, AppState>,
    body: Value,
    on_event: tauri::ipc::Channel<Value>,
) -> AppResult<Value> {
    let project = loc_project(&state, &body).await?;
    let want = serde_json::from_value(body)?;
    let net = state.net.settings();
    let tools = crate::mod_loc::find::Tools { paths: &state.paths, net: &net, forge: &state.forge, github: &state.github };
    let mut step = |n: u8| {
        let _ = on_event.send(json!({ "step": n }));
    };
    crate::mod_loc::find::find(tools, &project, &want, &mut step).await
}

#[tauri::command]
pub async fn mod_loc_find_stop(run_id: String) -> AppResult<Value> {
    crate::mod_loc::find::stop(&run_id);
    Ok(json!({ "ok": true }))
}

/// 看看选的文件或链接是哪一种汉化，不动游戏目录
#[tauri::command]
pub async fn mod_loc_read(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let project = loc_project(&state, &body).await?;
    let (guid, source, token) = (str_field(&body, "guid"), str_field(&body, "source"), str_field(&body, "token"));
    crate::mod_loc::import::read(&state.paths, &state.net, &project, guid, source, token).await
}

/// 装上认出来的汉化。译文游戏开着也能装，带程序文件的要先退出
#[tauri::command]
pub async fn mod_loc_import(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let project = loc_project(&state, &body).await?;
    let token = str_field(&body, "token");
    if crate::mod_loc::import::needs_stop(token).await {
        ensure_stopped(&state, &load_config(&state.paths).await, "再安装带程序文件的汉化").await?;
    }
    crate::mod_loc::import::install(&state.paths, &state.community, &project, token, str_field(&body, "label")).await
}

#[tauri::command]
pub async fn mod_loc_patch_toggle(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let project = loc_project(&state, &body).await?;
    ensure_stopped(&state, &load_config(&state.paths).await, "再开关汉化插件").await?;
    let on = body.get("on").and_then(|v| v.as_bool()).unwrap_or(false);
    crate::mod_loc::patch::toggle(&state.paths, &state.community, &project, str_field(&body, "guid"), on).await
}

/// 卸载汉化插件，或者把替换掉的模组本体换回来
#[tauri::command]
pub async fn mod_loc_patch_remove(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let root = loc_root(&state, &body).await?;
    ensure_stopped(&state, &load_config(&state.paths).await, "再改动汉化插件").await?;
    crate::mod_loc::patch::remove(&state.paths, &state.community, &root, str_field(&body, "guid"), str_field(&body, "label")).await
}

/// 撤销过的记录重新装上：撤销「换回原版」时用
#[tauri::command]
pub async fn community_redo(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let root = loc_root(&state, &body).await?;
    ensure_stopped(&state, &load_config(&state.paths).await, "再修改模组文件").await?;
    state.community.redo(&root, str_field(&body, "id")).await
}

async fn ensure_stopped(state: &tauri::State<'_, AppState>, config: &Config, then: &str) -> AppResult<()> {
    let (server_target, _) = runtime_context(config).await;
    let status = process_status(&state.monitor, config, &server_target).await?;
    let running = status
        .get("groups")
        .and_then(|g| g.as_object())
        .map(|groups| {
            groups.values().any(|group| {
                group.get("count").and_then(|v| v.as_u64()).unwrap_or(0) > 0
            })
        })
        .unwrap_or(false);
    if running {
        return Err(AppError::new(format!("请先停止游戏、服务端和启动器，{then}")));
    }
    Ok(())
}

// ---------------------------------------------------------------- 实例 / 任务 / 进程

#[tauri::command]
pub async fn create_instance_job(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    if config.main_path.is_empty() {
        return Err(AppError::new("未设置主端目录"));
    }
    if config.server_only {
        return Err(AppError::new("这台电脑只当服务器，只用一个目录，不需要 Fika 端"));
    }
    let target = body.get("targetPath").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if target.is_empty() {
        return Err(AppError::new("未选择目标文件夹"));
    }
    crate::remote::refuse_share(Path::new(&target))?;
    let mode = if body.get("mode").and_then(|v| v.as_str()) == Some("copy") {
        "copy".to_string()
    } else {
        "symlink".to_string()
    };
    let source = config.main_path.clone();
    let job_id = crate::jobs::start_job(state.jobs.clone(), move |job| async move {
        crate::instances::create_instance(&source, &target, &mode, Box::new(move |message| {
            let job = job.clone();
            tokio::spawn(async move { crate::jobs::log_line(&job, message).await });
        }))
        .await
    })
    .await;
    Ok(json!({ "jobId": job_id }))
}

#[tauri::command]
pub async fn job_state(state: tauri::State<'_, AppState>, id: String) -> AppResult<Value> {
    job_status(&state.jobs, &id)
        .await
        .ok_or_else(|| AppError::new("任务不存在"))
}

#[tauri::command]
pub async fn procs(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let (server_target, _) = runtime_context(&config).await;
    process_status(&state.monitor, &config, &server_target).await
}

/// 存档里的战绩和记下来的对局。
#[tauri::command]
pub async fn raid_records(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let (server_target, detected) = runtime_context(&config).await;
    let active = server_target.get("which").and_then(|v| v.as_str()).unwrap_or("main");
    state.records.view(&state.paths, &config, &detected, active).await
}

#[tauri::command]
pub async fn procs_control(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let (server_target, _) = runtime_context(&config).await;
    let target = body.get("target").and_then(|v| v.as_str()).unwrap_or("");
    let action = body.get("action").and_then(|v| v.as_str()).unwrap_or("");
    let result = operate(&config, &server_target, target, action).await;
    if let Err(ref err) = result {
        crate::applog::error("procs", format!("进程控制失败: target={target} action={action}: {}", err.error));
    }
    let result = result?;
    let label = if target == "server" {
        server_target.get("label").and_then(|v| v.as_str()).unwrap_or("当前服务端").to_string()
    } else {
        crate::procs::LABELS
            .iter()
            .find(|(name, _)| *name == target)
            .map(|(_, label)| label.to_string())
            .unwrap_or_else(|| target.to_string())
    };
    let suffix = match action {
        "pause" => "已暂停",
        "resume" => "已恢复",
        _ => "已停止",
    };
    state.monitor.notify(format!("{label}{suffix}"), "ok").await;
    let mut value = result;
    value["state"] = process_status(&state.monitor, &config, &server_target).await?;
    Ok(value)
}

#[tauri::command]
pub async fn server_ready_state(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let (server_target, _) = runtime_context(&config).await;
    let error = server_target.get("error").and_then(|v| v.as_str()).unwrap_or("");
    if !error.is_empty() {
        return Ok(json!({
            "ready": false, "failed": true, "status": "failed", "error": error,
            "serverTarget": server_target,
        }));
    }
    let status = process_status(&state.monitor, &config, &server_target).await?;
    let issue = server_state_error(&server_target, status.get("groups").unwrap_or(&Value::Null));
    if !issue.is_empty() {
        return Ok(json!({
            "ready": false, "failed": true, "status": "failed", "error": issue,
            "serverTarget": server_target,
        }));
    }
    let root = PathBuf::from(server_target.get("path").and_then(|v| v.as_str()).unwrap_or(""));
    let mut result = server_ready(&state.sessions, &root).await;
    let server_running = status
        .pointer("/groups/server/running")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !server_running {
        let key = crate::util::normalize_path(&root).to_string_lossy().to_lowercase();
        let session = state.sessions.lock().await.get(&key).cloned();
        let starting = result.get("failed").and_then(|v| v.as_bool()) != Some(true)
            && session
                .as_ref()
                .map(|s| crate::procs::pid_running(s.pid) && chrono::Utc::now().timestamp_millis() - s.started_at < 10_000)
                .unwrap_or(false);
        result["ready"] = json!(false);
        result["failed"] = json!(!starting);
        result["status"] = json!(if starting { "waiting" } else { "failed" });
        result["error"] = if starting {
            Value::Null
        } else {
            json!(result
                .get("error")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!(
                    "{}未运行，监听端口不能代替目标进程检测。",
                    server_target.get("label").and_then(|v| v.as_str()).unwrap_or("")
                )))
        };
    }
    result["serverTarget"] = server_target;
    Ok(result)
}

#[tauri::command]
pub async fn headless_issues(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let project = crate::config::headless_host(&config)?;
    collect_headless_issues(&project).await
}

#[tauri::command]
pub async fn disable_headless_issues(
    state: tauri::State<'_, AppState>,
    body: Value,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let project = crate::config::headless_host(&config)?;
    crate::headless::disable_issues(&project, &body).await
}

#[tauri::command]
pub async fn launch(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let target = body.get("target").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let (server_target, _) = runtime_context(&config).await;
    let spec = resolve_launch_spec(&config, &server_target, &target).await?;
    let exe = spec.get("exe").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let status = process_status(&state.monitor, &config, &server_target).await?;
    if target == "server" {
        let issue = server_state_error(&server_target, status.get("groups").unwrap_or(&Value::Null));
        if !issue.is_empty() {
            return Err(AppError::new(issue));
        }
    }
    let existing = status
        .pointer(&format!("/groups/{target}"))
        .cloned()
        .unwrap_or(Value::Null);
    if existing.get("running").and_then(|v| v.as_bool()) == Some(true) {
        if existing.get("pausedCount").and_then(|v| v.as_u64()).unwrap_or(0) > 0 {
            return Err(AppError::new(
                "该组件处于暂停状态（可能被外部工具挂起），请先停止后再启动",
            ));
        }
        return Ok(json!({
            "exe": exe,
            "alreadyRunning": true,
            "serverTarget": spec.get("serverTarget").cloned().unwrap_or(Value::Null),
        }));
    }
    let mut prefs_restored = false;
    if target == "launcher" && prefs::apply_display_prefs(&state.paths, &config).await {
        prefs_restored = true;
        state
            .monitor
            .notify(
                if config.headless_path.is_empty() {
                    "已按设置应用主端显示模式"
                } else {
                    "已恢复主端画面设置 (防止 Headless 端改成窗口化)"
                },
                "ok",
            )
            .await;
    }
    if target == "server" {
        let root = PathBuf::from(spec.get("root").and_then(|v| v.as_str()).unwrap_or(""));
        let readiness = server_ready(&state.sessions, &root).await;
        if readiness.get("listening").and_then(|v| v.as_bool()) == Some(true) {
            return Err(AppError::new(format!(
                "{}的端口已被占用，但该端服务端未运行；请先停止占用端口的旧服务端。",
                server_target.get("label").and_then(|v| v.as_str()).unwrap_or("")
            )));
        }
        let files = server_log_files(&root).await;
        let started_at = chrono::Utc::now().timestamp_millis();
        // SPT.Server 用相对路径 './sptLogger.json' 加载日志配置, 工作目录必须是
        // SPT.Server.exe 所在目录 (SPT_Runtime 或 SPT), 而不是项目根目录。
        let server_dir = Path::new(&exe).parent().unwrap_or(Path::new("."));
        let pid = spawn_hidden_console(&exe, server_dir)?;
        let baseline = files
            .iter()
            .map(|f| (f.path.clone(), f.size))
            .collect::<HashMap<_, _>>();
        state.sessions.lock().await.insert(
            crate::util::normalize_path(&root).to_string_lossy().to_lowercase(),
            ServerSession { pid, started_at, baseline },
        );
        crate::applog::info("launch", format!("已启动服务端 pid={pid}: {}", exe));
        return Ok(json!({
            "exe": exe,
            "pid": pid,
            "serverTarget": spec.get("serverTarget").cloned().unwrap_or(Value::Null),
        }));
    }
    spawn_detached(&exe, Path::new(&exe).parent().unwrap_or(Path::new(".")))?;
    crate::applog::info("launch", format!("已启动 {target}: {exe} (prefsRestored={prefs_restored})"));
    Ok(json!({ "exe": exe, "prefsRestored": prefs_restored }))
}

// ---------------------------------------------------------------- 工具

#[tauri::command]
pub async fn pick_archive(kind: String) -> AppResult<Value> {
    let (title, extensions): (&str, Vec<&str>) = if kind == "language" {
        ("选择汉化文件", vec!["zip", "7z", "rar", "json", "jsonc"])
    } else {
        ("选择模组压缩包或插件 DLL", vec!["zip", "7z", "rar", "tar", "tgz", "gz", "dll"])
    };
    let picked = rfd_pick_file(title, &extensions).await?;
    Ok(json!({ "path": picked }))
}

/// 使用原生文件对话框选择文件（rfd → IFileDialog）。
async fn rfd_pick_file(title: &str, extensions: &[&str]) -> AppResult<String> {
    let title = title.to_string();
    let filters: Vec<String> = extensions.iter().map(|e| e.to_string()).collect();
    let picked = tokio::task::spawn_blocking(move || {
        let refs: Vec<&str> = filters.iter().map(|s| s.as_str()).collect();
        rfd::FileDialog::new()
            .set_title(&title)
            .add_filter("支持的格式", &refs)
            .pick_file()
    })
    .await
    .map_err(|e| AppError::new(e.to_string()))?;
    Ok(picked.map(|p| p.to_string_lossy().to_string()).unwrap_or_default())
}

/// 目录选择（供设置页与实例创建使用）。
#[tauri::command]
pub async fn pick_folder(title: String) -> AppResult<Value> {
    let picked = tokio::task::spawn_blocking(move || {
        rfd::FileDialog::new().set_title(&title).pick_folder()
    })
    .await
    .map_err(|e| AppError::new(e.to_string()))?;
    Ok(json!({
        "path": picked.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
    }))
}

/// 用系统默认浏览器打开外部链接。
#[tauri::command]
pub async fn open_external(url: String) -> AppResult<Value> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(AppError::new("仅支持 http/https 链接"));
    }
    std::process::Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn()
        .map_err(|e| AppError::new(format!("打开链接失败: {e}")))?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ping_server(host: String, port: u32) -> AppResult<Value> {
    Ok(json!({ "listening": probe_tcp(&host, port, 1500).await }))
}

#[tauri::command]
pub async fn app_paths(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    Ok(json!({
        "dataDir": state.paths.data_dir.to_string_lossy(),
        "logDir": state.paths.log_root.to_string_lossy(),
        "appDir": state.paths.app_dir.to_string_lossy(),
        "version": APP_VERSION,
        "startedAt": now_iso(),
    }))
}

/// 接收前端日志面板的批量日志条目并落盘（仅本地保存）。
#[tauri::command]
pub async fn append_client_log(body: Value) -> AppResult<Value> {
    let entries = body
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut written = 0usize;
    for entry in entries.into_iter().take(50) {
        let level = entry.get("level").and_then(Value::as_str).unwrap_or("info");
        let raw = entry.get("message").and_then(Value::as_str).unwrap_or("");
        if raw.is_empty() {
            continue;
        }
        let clipped: String = raw.chars().take(4096).collect();
        crate::applog::log_level(level, "ui", clipped);
        written += 1;
    }
    Ok(json!({ "ok": true, "written": written }))
}

/// 以前哪些天有日志，新的在前。
#[tauri::command]
pub async fn app_log_days(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    let root = state.paths.log_root.clone();
    let days = tokio::task::spawn_blocking(move || crate::applog::days(&root)).await.map_err(|e| AppError::new(e.to_string()))?;
    Ok(json!({ "days": days, "today": chrono::Local::now().format("%Y-%m-%d").to_string() }))
}

/// 某一天的日志，今天的只有这次启动之前的。
#[tauri::command]
pub async fn app_log_read(state: tauri::State<'_, AppState>, day: String) -> AppResult<Value> {
    let root = state.paths.log_root.clone();
    let read = tokio::task::spawn_blocking(move || crate::applog::read_day(&root, &day)).await.map_err(|e| AppError::new(e.to_string()))?;
    let (lines, cut) = read.ok_or_else(|| AppError::new("日期不对"))?;
    Ok(json!({ "lines": lines, "cut": cut }))
}

/// 上报过的问题和编号，新的在前。
#[tauri::command]
pub async fn report_receipts(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    Ok(json!({ "items": crate::receipts::list(&state.paths).await }))
}

// ---------------------------------------------------------------- 档案备份

/// 某个端的档案备份列表。
#[tauri::command]
pub async fn profile_backups(state: tauri::State<'_, AppState>, project: String) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let target = require_project(&config, if project.is_empty() { "main" } else { &project })?;
    let profiles = crate::profile_backup::profiles_dir(Path::new(&target.path));
    Ok(json!({
        "project": target.id,
        "hasServer": profiles.is_some(),
        "backups": crate::profile_backup::list(&state.paths, &target.id).await,
    }))
}

/// 用一份备份覆盖某个端的当前档案（服务端须已关闭，覆盖前自动再备份一次）。
#[tauri::command]
pub async fn restore_profile_backup(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let target = require_project(&config, body.get("project").and_then(Value::as_str).unwrap_or("main"))?;
    let id = body.get("id").and_then(Value::as_str).unwrap_or("");
    let only = body.get("file").and_then(Value::as_str).unwrap_or("");
    crate::save_sync::restore_backup(&state.paths, &state.records, &config, &target, id, only).await
}

/// 在资源管理器中打开某个端的档案备份目录。
#[tauri::command]
pub async fn open_profile_backup_dir(state: tauri::State<'_, AppState>, project: String) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let target = require_project(&config, if project.is_empty() { "main" } else { &project })?;
    let dir = crate::profile_backup::backup_root(&state.paths, &target.id);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| AppError::new(format!("创建备份目录失败: {e}")))?;
    std::process::Command::new("explorer.exe")
        .arg(&dir)
        .spawn()
        .map_err(|e| AppError::new(format!("打开备份目录失败: {e}")))?;
    Ok(json!({ "ok": true, "path": dir.to_string_lossy() }))
}

/// 存档管理。`action`：list 列出、check 检查、fix 修复、bring 从旧目录带过来、moved 核对完收起、
/// backup 手动备份、peek 查看一块、edit 按路径修改；compare 比较两端、sync 同步、unsync 换回同步前、
/// remove 删除（进回收站）、restore 从回收站恢复、purge 彻底删除。各自的参数见 `saves.rs` 和 `save_sync.rs`。
#[tauri::command]
pub async fn saves(state: tauri::State<'_, AppState>, action: String, body: Value) -> AppResult<Value> {
    let paths = &state.paths;
    match action.as_str() {
        "list" => crate::saves::list(paths, &body).await,
        "check" => crate::saves::check(paths, &body).await,
        "fix" => crate::saves::fix(paths, &state.records, &body).await,
        "bring" => crate::saves::bring(paths, &state.records, &body).await,
        "moved" => crate::saves::forget_move(paths, &body).await,
        "backup" => crate::saves::backup(paths, &body).await,
        "peek" => crate::saves::peek(paths, &body).await,
        "edit" => crate::saves::edit(paths, &state.records, &body).await,
        "compare" => crate::save_sync::compare(paths, &body).await,
        "sync" => crate::save_sync::sync(paths, &state.records, &body).await,
        "auto" => crate::save_sync::auto_sync(paths, &state.records, &load_config(paths).await, true).await,
        "follow" => crate::save_sync::follow(paths, &body).await,
        "unsync" => crate::save_sync::unsync(paths, &state.records, &body).await,
        "remove" => crate::save_sync::remove(paths, &state.records, &body).await,
        "restore" => crate::save_sync::restore(paths, &state.records, &body).await,
        "purge" => crate::save_sync::purge(paths, &body).await,
        _ => Err(AppError::new("不认识的存档操作")),
    }
}

/// 在资源管理器中打开存档所在的文件夹。
#[tauri::command]
pub async fn open_saves_dir(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    let dir = crate::saves::folder(&state.paths, &body).await?;
    std::process::Command::new("explorer.exe")
        .arg(&dir)
        .spawn()
        .map_err(|e| AppError::new(format!("打开存档文件夹失败: {e}")))?;
    Ok(json!({ "ok": true, "path": dir.to_string_lossy() }))
}

/// 在资源管理器中打开本地应用日志目录。
#[tauri::command]
pub async fn open_log_dir(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    let dir = state.paths.log_root.clone();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| AppError::new(format!("创建日志目录失败: {e}")))?;
    std::process::Command::new("explorer.exe")
        .arg(&dir)
        .spawn()
        .map_err(|e| AppError::new(format!("打开日志目录失败: {e}")))?;
    Ok(json!({ "ok": true, "path": dir.to_string_lossy() }))
}

/// 允许用户通过系统文件对话框额外附带本地日志文件（受扩展名与敏感路径校验保护）。
#[tauri::command]
pub async fn diagnostics_pick_files() -> AppResult<Value> {
    let picked = tokio::task::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("选择要附带的日志文件")
            .add_filter("日志文件", &["log", "txt", "json", "jsonc", "ini", "cfg", "xml", "md"])
            .pick_files()
    })
    .await
    .map_err(|e| AppError::new(e.to_string()))?;
    let Some(files) = picked else {
        return Ok(json!({ "items": [], "skipped": [] }));
    };
    let (items, skipped) = crate::diagnostics::register_extra_files(files);
    Ok(json!({ "items": items, "skipped": skipped }))
}

/// 扫描当前可上传的诊断文件清单（不含任意磁盘路径，前端只凭 id 勾选）。
#[tauri::command]
pub async fn diagnostics_scan(
    state: tauri::State<'_, AppState>,
    body: Option<Value>,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let ui_log_len = body
        .as_ref()
        .and_then(|v| v.get("uiLogLen"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let items: Vec<crate::diagnostics::CandidateView> =
        crate::diagnostics::scan_candidates(&state.paths, &config, ui_log_len)
            .into_iter()
            .map(|c| c.view)
            .collect();
    Ok(json!({
        "items": items,
        "endpoint": crate::diagnostics::report_endpoint(),
        "logDir": state.paths.log_root.to_string_lossy(),
    }))
}

fn parse_report_form(body: &Value) -> crate::diagnostics::ReportForm {
    let selected_ids = body
        .get("selectedIds")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();
    crate::diagnostics::ReportForm {
        category: body.get("category").and_then(Value::as_str).unwrap_or("other").to_string(),
        title: body.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
        description: body.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
        contact: body.get("contact").and_then(Value::as_str).unwrap_or("").to_string(),
        selected_ids,
        ui_log: body.get("uiLog").and_then(Value::as_str).unwrap_or("").to_string(),
    }
}

/// 按用户勾选的文件脱敏打包并上传到 Cloudflare 专线。
#[tauri::command]
pub async fn diagnostics_upload(
    state: tauri::State<'_, AppState>,
    body: Value,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let events = state.monitor.events.lock().await.clone();
    let form = parse_report_form(&body);
    let bundle = crate::diagnostics::build_bundle_zip(&state.paths, &config, events, &form).await?;
    let res = crate::diagnostics::upload_bundle(state.net.api_client(), &bundle).await?;
    let id = res.get("reportId").and_then(Value::as_str).unwrap_or("");
    // 已经传上去了，编号没记成也不能说成失败
    if let Err(err) = crate::receipts::add(&state.paths, id, &form.title, bundle.file_count).await {
        crate::applog::warn("diagnostics", format!("上报编号没有记下来: {}", err.error));
    }
    Ok(json!({
        "ok": true,
        "reportId": res.get("reportId").cloned().unwrap_or(Value::Null),
        "receivedAt": res.get("receivedAt").cloned().unwrap_or(Value::Null),
        "size": res.get("size").cloned().unwrap_or(json!(bundle.zip_bytes.len())),
        "sha256": res.get("sha256").cloned().unwrap_or(Value::Null),
        "fileCount": bundle.file_count,
    }))
}

/// 离线导出脱敏诊断 ZIP 到用户选择的本地位置。
#[tauri::command]
pub async fn diagnostics_export(
    state: tauri::State<'_, AppState>,
    body: Value,
) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    let events = state.monitor.events.lock().await.clone();
    let mut form = parse_report_form(&body);
    if form.title.trim().is_empty() {
        form.title = "本地导出诊断包".to_string();
    }
    let bundle = crate::diagnostics::build_bundle_zip(&state.paths, &config, events, &form).await?;
    let file_name = format!("spt-diagnostics-{}.zip", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    let picked = tokio::task::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_title("导出诊断日志包")
            .set_file_name(&file_name)
            .add_filter("ZIP", &["zip"])
            .save_file()
    })
    .await
    .map_err(|e| AppError::new(e.to_string()))?;
    let Some(path) = picked else { return Ok(json!({ "path": "" })) };
    tokio::fs::write(&path, &bundle.zip_bytes)
        .await
        .map_err(|e| AppError::new(format!("保存诊断包失败: {e}")))?;
    crate::applog::info(
        "diagnostics",
        format!("已离线导出诊断包 ({} 文件, {} bytes): {}", bundle.file_count, bundle.zip_bytes.len(), path.display()),
    );
    Ok(json!({
        "path": path.to_string_lossy(),
        "size": bundle.zip_bytes.len(),
        "fileCount": bundle.file_count,
    }))
}

pub fn dummy_path() -> PathBuf {
    PathBuf::from(".")
}

pub fn dummy_exists(path: &Path) -> bool {
    path_exists(path)
}

#[cfg(test)]
mod adopt_tests {
    use super::*;

    fn fake_spt(dir: &Path) {
        std::fs::create_dir_all(dir.join("BepInEx/plugins")).unwrap();
        std::fs::create_dir_all(dir.join("SPT_Runtime")).unwrap();
        std::fs::write(dir.join("EscapeFromTarkov.exe"), b"").unwrap();
        std::fs::write(dir.join("SPT_Runtime/SPT.Server.exe"), b"").unwrap();
    }

    /// 安装 SPT 完成后写入主端（v2.15 及以前只提示「已设为主端」却没有写配置）
    #[tokio::test]
    async fn installed_spt_becomes_main() {
        let base = std::env::temp_dir().join(format!("spt-mm-adopt-{}", crate::util::uid()));
        let paths = crate::paths::Paths::new(base.clone(), base.join("data"));
        let first = base.join("SPT-A");
        let second = base.join("SPT-B");
        fake_spt(&first);
        fake_spt(&second);

        // 没有主端 → 设为主端
        let mut summary = json!({ "target": first.to_string_lossy() });
        adopt_installed_main(&paths, &Default::default(), &mut summary).await.unwrap();
        assert_eq!(summary["mainSet"], json!(true));
        assert_eq!(summary["previousMain"], json!(""));
        let config = load_config(&paths).await;
        assert!(crate::util::same_location(Path::new(&config.main_path), &first));
        assert!(main_adopted_message(&summary).starts_with("已设为主端"));

        // 已有主端、Fika 端恰好是新目录 → 切换主端并带回原目录，清掉冲突的 Fika 端
        let mut config = load_config(&paths).await;
        config.headless_path = second.to_string_lossy().to_string();
        save_config(&paths, &config).await.unwrap();
        let mut summary = json!({ "target": second.to_string_lossy() });
        adopt_installed_main(&paths, &Default::default(), &mut summary).await.unwrap();
        assert!(summary["previousMain"].as_str().unwrap().ends_with("SPT-A"));
        let config = load_config(&paths).await;
        assert!(crate::util::same_location(Path::new(&config.main_path), &second));
        assert!(config.headless_path.is_empty());
        assert!(main_adopted_message(&summary).starts_with("已把主端从"));

        // 识别不到服务端 → 不改配置，如实说明
        let bare = base.join("NoServer");
        std::fs::create_dir_all(&bare).unwrap();
        let mut summary = json!({ "target": bare.to_string_lossy() });
        adopt_installed_main(&paths, &Default::default(), &mut summary).await.unwrap();
        assert_eq!(summary["mainSet"], json!(false));
        assert!(crate::util::same_location(Path::new(&load_config(&paths).await.main_path), &second));
        assert!(main_adopted_message(&summary).contains("未设为主端"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn mod_ids_are_accepted_as_numbers_and_as_text() {
        let id = |v: Value| mod_id_of(&json!({ "id": v }), "id");
        assert_eq!((id(json!(77)), id(json!("77"))), (Some(77), Some(77)));
        for bad in [json!(0), json!(""), json!("77a"), json!("a/b"), json!(-1), Value::Null] {
            assert_eq!(id(bad), None);
        }
    }

    #[test]
    fn a_source_counts_only_when_its_version_was_chosen() {
        let picked = confirmed_source(&json!({ "forgeId": 77, "forgeName": "Demo", "forgeVersion": "1.0.0" }));
        assert_eq!(picked, json!({ "forgeId": "77", "forgeName": "Demo", "forgeVersion": "1.0.0" }));
        assert_eq!(confirmed_source(&json!({ "forgeId": 77, "forgeName": "Demo" })), json!({}));
        assert_eq!(confirmed_source(&json!({ "forgeVersion": "1.0.0" })), json!({}));
        // 选的是 GitHub 项目时，写成 GitHub 的字段
        let body = json!({ "forgeId": "github:a/b#foo", "forgeName": "A/B", "forgeFile": "Foo-*.zip", "forgeVersion": "1.0.0" });
        let expected = json!({ "githubId": "github:a/b#foo", "githubRepo": "A/B", "githubFile": "Foo-*.zip", "githubVersion": "1.0.0" });
        assert_eq!(confirmed_source(&body), expected);
    }
}

// ---------------------------------------------------------------- 标签与译文

/// 全部标签，以及每个模组有哪些标签。
#[tauri::command]
pub async fn mod_tags(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    crate::mod_meta::tags(&state.paths).await
}

/// 新建、修改、删除标签，或给一批模组加减标签。
#[tauri::command]
pub async fn mod_tags_apply(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    crate::mod_meta::tags_apply(&state.paths, &body).await
}

#[tauri::command]
pub async fn translations(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    crate::mod_meta::translations(&state.paths).await
}

#[tauri::command]
pub async fn translation_text(state: tauri::State<'_, AppState>, id: String) -> AppResult<Value> {
    crate::mod_meta::translation_text(&state.paths, &id).await
}

#[tauri::command]
pub async fn translations_save(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    crate::mod_meta::save_translations(&state.paths, &body).await
}

// ---------------------------------------------------------------- AI

#[tauri::command]
pub async fn ai_config(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    Ok(crate::ai::config::load(&state.paths).await?.view())
}

#[tauri::command]
pub async fn ai_save(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    crate::ai::config::save(&state.paths, &body).await
}

#[tauri::command]
pub async fn ai_provider_save(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    crate::ai::config::save_provider(&state.paths, &body).await
}

#[tauri::command]
pub async fn ai_provider_delete(state: tauri::State<'_, AppState>, id: String) -> AppResult<Value> {
    crate::ai::config::delete_provider(&state.paths, &id).await
}

/// 读取某个服务的模型列表（弹窗里还没保存的设置也可以）。
#[tauri::command]
pub async fn ai_models(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    crate::ai::models(&state.paths, &state.net.settings(), &body).await
}

#[tauri::command]
pub async fn ai_test(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    crate::ai::test(&state.paths, &state.net.settings(), &body).await
}

/// 对话的一步。过程通过 `on_event` 逐条发给界面，返回值是这一步的完整结果。
#[tauri::command]
pub async fn ai_chat(
    state: tauri::State<'_, AppState>,
    body: Value,
    on_event: tauri::ipc::Channel<Value>,
) -> AppResult<Value> {
    let body = serde_json::from_value(body)?;
    let mut emit = |event| {
        let _ = on_event.send(serde_json::to_value(event).unwrap_or(Value::Null));
    };
    let turn = crate::ai::chat(&state.paths, &state.net.settings(), body, &mut emit).await?;
    Ok(serde_json::to_value(turn)?)
}

#[tauri::command]
pub async fn ai_cancel(run_id: String) -> AppResult<Value> {
    crate::ai::cancel(&run_id);
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ai_chats(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    crate::ai::chats::list(&state.paths).await
}

#[tauri::command]
pub async fn ai_chat_load(state: tauri::State<'_, AppState>, id: String) -> AppResult<Value> {
    crate::ai::chats::load(&state.paths, &id).await
}

#[tauri::command]
pub async fn ai_chat_save(state: tauri::State<'_, AppState>, body: Value) -> AppResult<Value> {
    crate::ai::chats::save(&state.paths, body).await
}

#[tauri::command]
pub async fn ai_chat_delete(state: tauri::State<'_, AppState>, id: String) -> AppResult<Value> {
    crate::ai::chats::delete(&state.paths, &id).await
}

/// AI 可以查看的日志（范围和脱敏规则与上报问题相同）。
#[tauri::command]
pub async fn ai_logs(state: tauri::State<'_, AppState>) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    Ok(crate::ai::logs::sources(&state.paths, &config))
}

#[tauri::command]
pub async fn ai_log_read(state: tauri::State<'_, AppState>, id: String, lines: usize, find: String) -> AppResult<Value> {
    let config = load_config(&state.paths).await;
    crate::ai::logs::read(&state.paths, &config, &id, lines, &find)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browse_target_falls_back_to_nearest_readable_parent_or_drives() {
        let ok_empty = resolve_browse_target("", true, |_| true);
        assert_eq!(ok_empty, BrowseTarget::Drives { fell_back: false });

        let raw_missing = r"E:\Missing\Nested\Dir";
        assert_eq!(
            resolve_browse_target(raw_missing, false, |p| p == Path::new(r"E:\")),
            BrowseTarget::Dir { path: PathBuf::from(raw_missing), fell_back: false }
        );

        assert_eq!(
            resolve_browse_target(raw_missing, true, |p| p == Path::new(r"E:\")),
            BrowseTarget::Dir { path: PathBuf::from(r"E:\"), fell_back: true }
        );

        assert_eq!(
            resolve_browse_target(r"E:\Games\SPT", true, |p| p == Path::new(r"E:\Games\SPT")),
            BrowseTarget::Dir { path: PathBuf::from(r"E:\Games\SPT"), fell_back: false }
        );

        assert_eq!(
            resolve_browse_target(r"Z:\NoSuchDrive\Sub", true, |_| false),
            BrowseTarget::Drives { fell_back: true }
        );
    }
}
