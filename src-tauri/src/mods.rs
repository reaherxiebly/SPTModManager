//! 模组启用/禁用/卸载（按安装清单精确删除）。

use crate::config::Project;
use crate::detect::{
    core_owner_of_rel, is_core_component, is_protected_patcher, is_protected_plugin,
    server_base_name, server_disabled_rels, server_mods_rel, PATCHERS_DISABLED_REL, PATCHERS_REL,
    PLUGINS_DISABLED_REL, PLUGINS_REL,
};
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{
    assert_inside, copy_file_retry_dxgi, norm_key, now_iso, path_exists,
    prune_empty_dirs, read_json_safe, relative_string, remove_empty_parents_up_to, rmrf, uid,
    write_json,
};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub async fn location_of(root: &Path, component: &str, enabled: bool) -> PathBuf {
    match component {
        "server" => {
            let base = server_base_name(root).await;
            if !enabled {
                for rel in server_disabled_rels(&base) {
                    if root.join(&rel).exists() {
                        return root.join(rel);
                    }
                }
                return root.join(server_disabled_rels(&base)[0].clone());
            }
            root.join(server_mods_rel(&base))
        }
        "patcher" => root.join(if enabled { PATCHERS_REL } else { PATCHERS_DISABLED_REL }),
        _ => root.join(if enabled { PLUGINS_REL } else { PLUGINS_DISABLED_REL }),
    }
}

fn guard(component: &str, key: &str) -> AppResult<()> {
    if component == "server" && is_core_component("server", key) {
        return Err(AppError::new("受保护组件, 不可操作"));
    }
    if component == "patcher" && is_protected_patcher(key) {
        return Err(AppError::new("SPT 核心预补丁, 不可操作"));
    }
    if component == "client" && is_protected_plugin(key) {
        return Err(AppError::new("SPT 核心插件, 不可操作"));
    }
    Ok(())
}

pub async fn toggle_mod(
    project: &Project,
    component: &str,
    key: &str,
    enable: bool,
) -> AppResult<Value> {
    guard(component, key)?;
    let root = PathBuf::from(&project.path);
    let from = location_of(&root, component, !enable).await;
    let to = location_of(&root, component, enable).await;
    let mut src = assert_inside(&root, &from.join(key))?;
    if enable && component == "server" && !src.exists() {
        for rel in server_disabled_rels(&server_base_name(&root).await) {
            let candidate = assert_inside(&root, &root.join(rel).join(key))?;
            if candidate.exists() { src = candidate; break; }
        }
    }
    let dst = assert_inside(&root, &to.join(key))?;
    if !src.exists() {
        return Err(AppError::new(format!("未找到: {}", src.display())));
    }
    if dst.exists() {
        return Err(AppError::new(format!("目标位置已存在同名项: {}", dst.display())));
    }
    tokio::fs::create_dir_all(&to).await?;
    // plugins 等目录可能经交接点指向另一块盘，跨盘时 move_path 会回退为复制后删除。
    crate::util::move_path(&src, &dst).await?;
    Ok(json!({ "moved": key, "to": relative_string(&root, &dst) }))
}

/// 仅移除当前目录的一项。清单始终记录启用时的路径，即使组件已移到禁用目录。
pub async fn uninstall_component(
    paths: &Paths,
    project: &Project,
    component: &str,
    key: &str,
    enabled: bool,
    managed: bool,
) -> AppResult<Value> {
    guard(component, key)?;
    let field = match component {
        "server" => "serverKeys",
        "client" => "clientKeys",
        "patcher" => "patcherKeys",
        _ => return Err(AppError::new("未知组件类型")),
    };
    if Path::new(key).file_name() != Some(key.as_ref()) || key.contains(['/', '\\', ':'])
        || key.ends_with([' ', '.'])
    {
        return Err(AppError::new("无效的组件名称"));
    }
    let root = PathBuf::from(&project.path);
    let original = location_of(&root, component, true).await.join(key);
    let mut locations = vec![original.clone()];
    if component == "server" {
        for rel in server_disabled_rels(&server_base_name(&root).await) {
            locations.push(root.join(rel).join(key));
        }
    } else {
        locations.push(location_of(&root, component, false).await.join(key));
    }
    let mut found = locations.iter().filter(|p| p.exists());
    let Some(target) = found.next() else { return Err(AppError::new("未找到组件，请刷新列表")) };
    if found.next().is_some() || (target == &original) != enabled {
        return Err(AppError::new("组件状态已变化或存在同名副本，请检查目录并刷新列表"));
    }
    let target = assert_inside(&root, target)?;
    // 组件本身是链接（用户用交接点/符号链接共享的模组）：只删除这个链接，不动它指向的共享内容。
    let target_is_link = crate::util::is_link(&target);
    // plugins / user/mods 等所在目录本身可以是链接（多个实例共享），
    // 因此以组件所在目录的真实路径为边界，而不是游戏根目录。
    let real_target = if target_is_link {
        target.clone()
    } else {
        let parent = target.parent().ok_or_else(|| AppError::new("无效的组件路径"))?;
        let real_parent = crate::util::real_path(parent);
        let real_target = crate::util::real_path(&target);
        if !crate::util::is_under(&real_parent, &real_target) {
            return Err(AppError::new("组件路径指向其他目录，已停止卸载"));
        }
        real_target
    };

    let prefix = crate::util::win_key(&relative_string(&root, &original));
    let subtree = format!("{prefix}\\");
    let prefix_len = Path::new(&prefix).components().count();
    let dir = paths.manifest_dir(&project.id);
    let mut updates = Vec::new();
    let mut files = Vec::new();
    if dir.try_exists()? {
        let mut entries = tokio::fs::read_dir(dir).await?;
        while let Some(entry) = entries.next_entry().await? {
            if entry.path().extension().is_none_or(|e| e != "json") { continue; }
            let Some(mut manifest) = read_json_safe(entry.path()).await else { continue };
            if !manifest_matches_project(&manifest, &root) { continue; }
            let Some(keys) = manifest.get_mut(field).and_then(Value::as_array_mut) else { continue };
            let before = keys.len();
            keys.retain(|k| !k.as_str().is_some_and(|k| k.to_lowercase() == key.to_lowercase()));
            if before == keys.len() { continue; }
            let Some(list) = manifest.get_mut("files").and_then(Value::as_array_mut) else {
                return Err(AppError::new("安装清单缺少文件记录，已停止卸载"));
            };
            list.retain(|f| {
                let Some(rel) = f.as_str() else { return true };
                let path = crate::util::win_key(rel);
                if path == prefix {
                    files.push(target.clone());
                } else if path.starts_with(&subtree) {
                    // 用原始文件名构造路径，保留大小写。
                    let suffix: PathBuf = Path::new(rel).components().skip(prefix_len).collect();
                    files.push(target.join(suffix));
                } else {
                    return true;
                }
                false
            });
            updates.push((entry.path(), manifest));
        }
    }
    if managed == updates.is_empty() || (managed && files.is_empty()) {
        return Err(AppError::new("安装清单与当前组件不一致，请刷新后重试"));
    }
    let mut removed = Vec::new();
    let mut restored_core = Vec::new();
    if target_is_link {
        crate::util::remove_link(&target).await?;
        removed.push(relative_string(&root, &target));
        for (path, manifest) in updates {
            let empty = ["files", "serverKeys", "clientKeys", "patcherKeys"].iter()
                .all(|k| manifest.get(*k).and_then(Value::as_array).is_none_or(Vec::is_empty));
            if empty {
                if let Some(mid) = manifest.get("id").and_then(Value::as_str) {
                    if let Ok(list) = crate::core_replace::restore_for_manifest(paths, project, mid).await {
                        restored_core.extend(list);
                    }
                }
                tokio::fs::remove_file(path).await?;
            } else {
                crate::util::write_json_atomic(path, &manifest).await?;
            }
        }
    } else if managed {
        for path in files {
            let path = assert_inside(&target, &path)?;
            if core_owner_of_rel(&relative_string(&root, &path)).is_some() {
                continue;
            }
            if !path.try_exists()? { continue; }
            // 组件内部的单个文件若是链接，只删链接本身，不碰它指向的文件。
            if !crate::util::is_link(&path) {
                assert_inside(&real_target, &crate::util::real_path(&path))?;
            }
            tokio::fs::remove_file(&path).await?;
            removed.push(relative_string(&root, &path));
        }
        if target.is_dir() { prune_empty_dirs(&target).await; }
        for (path, manifest) in updates {
            let empty = ["files", "serverKeys", "clientKeys", "patcherKeys"].iter()
                .all(|k| manifest.get(*k).and_then(Value::as_array).is_none_or(Vec::is_empty));
            if empty {
                if let Some(mid) = manifest.get("id").and_then(Value::as_str) {
                    if let Ok(list) = crate::core_replace::restore_for_manifest(paths, project, mid).await {
                        restored_core.extend(list);
                    }
                }
                tokio::fs::remove_file(path).await?;
            } else {
                crate::util::write_json_atomic(path, &manifest).await?;
            }
        }
    } else {
        if target.is_dir() {
            tokio::fs::remove_dir_all(&target).await?;
        } else {
            tokio::fs::remove_file(&target).await?;
        }
        removed.push(relative_string(&root, &target));
    }
    Ok(json!({ "removed": removed, "restoredCore": restored_core, "remaining": target.exists() }))
}

pub fn manifest_matches_project(manifest: &Value, root: &Path) -> bool {
    let saved = manifest.get("projectPath").and_then(Value::as_str).unwrap_or("");
    saved.is_empty() || crate::util::win_key(&crate::util::normalize_path(Path::new(saved)).to_string_lossy())
        == crate::util::win_key(&crate::util::normalize_path(root).to_string_lossy())
}

pub async fn uninstall_mod(
    paths: &Paths,
    project: &Project,
    component: &str,
    key: &str,
) -> AppResult<Value> {
    guard(component, key)?;
    let root = PathBuf::from(&project.path);
    let mut removed: Vec<String> = Vec::new();
    let manifest_dir = paths.manifest_dir(&project.id);
    let mut manifest_used: Option<(PathBuf, Value)> = None;
    let preferred_field = match component {
        "server" => "serverKeys",
        "patcher" => "patcherKeys",
        _ => "clientKeys",
    };
    let mut fallback_manifest: Option<(PathBuf, Value)> = None;
    if manifest_dir.exists() {
        if let Ok(mut entries) = tokio::fs::read_dir(&manifest_dir).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.ends_with(".json") {
                    continue;
                }
                let Some(manifest) = read_json_safe(entry.path()).await else { continue };
                // 主端换过目录时，旧清单记录的是旧目录的相对路径，不能拿来删新目录里的同名文件
                if !manifest_matches_project(&manifest, &root) {
                    continue;
                }
                let has_in = |field: &str| {
                    manifest
                        .get(field)
                        .and_then(|v| v.as_array())
                        .map(|list| {
                            list.iter()
                                .filter_map(|v| v.as_str())
                                .any(|k| norm_key(k) == norm_key(key))
                        })
                        .unwrap_or(false)
                };
                if has_in(preferred_field) {
                    manifest_used = Some((entry.path(), manifest));
                    break;
                }
                if fallback_manifest.is_none()
                    && ["serverKeys", "clientKeys", "patcherKeys"]
                        .iter()
                        .any(|field| has_in(field))
                {
                    fallback_manifest = Some((entry.path(), manifest));
                }
            }
        }
    }
    if manifest_used.is_none() {
        manifest_used = fallback_manifest;
    }
    // 卸载服务端模组前先备份档案：模组写进档案的数据卸载后可能让档案读不出来
    let touches_server = component == "server"
        || manifest_used
            .as_ref()
            .and_then(|(_, m)| m.get("serverKeys").and_then(Value::as_array))
            .is_some_and(|keys| !keys.is_empty());
    let profile_note = if touches_server {
        let label = manifest_used
            .as_ref()
            .and_then(|(_, m)| m.get("name").and_then(Value::as_str))
            .filter(|n| !n.is_empty())
            .unwrap_or(key);
        let backup =
            crate::profile_backup::backup_profiles(paths, &project.id, &root, &format!("卸载「{label}」前")).await;
        crate::profile_backup::describe(&backup)
    } else {
        None
    };

    let base = server_base_name(&root).await;
    let containers = ModContainers::new(&root, &base);
    let mut skipped: Vec<String> = Vec::new();
    let mut kept_for_others: Vec<String> = Vec::new();
    let mut restored_core: Vec<String> = Vec::new();
    match manifest_used {
        Some((manifest_file, manifest)) => {
            // 同一目录里其他模组的清单也列着的文件（共用的前置库、共用配置等）不删，免得卸载 A 弄坏 B
            let claimed = files_claimed_by_others(&manifest_dir, &root, &manifest_file).await;
            if let Some(files) = manifest.get("files").and_then(|v| v.as_array()) {
                for file in files {
                    let Some(rel) = file.as_str() else { continue };
                    if core_owner_of_rel(rel).is_some() {
                        continue;
                    }
                    if claimed.contains(&crate::util::win_key(rel)) {
                        kept_for_others.push(rel.to_string());
                        continue;
                    }
                    let target = assert_inside(&root, &root.join(rel))?;
                    // 路径上有用户用交接点 / 符号链接共享的目录：组件本身是链接时只删链接，
                    // 其他共享目录（例如实例与主端共享的游戏数据）里的文件保持不动
                    if let Some(link) = containers.foreign_link(&target) {
                        if containers.is_component_entry(&link) {
                            if crate::util::is_link(&link) {
                                crate::util::remove_link(&link).await?;
                                removed.push(relative_string(&root, &link));
                            }
                        } else {
                            skipped.push(rel.to_string());
                        }
                        continue;
                    }
                    // 文件本身是链接时 remove_file 只删链接；硬链接只删本目录这一份，另一端的文件保留
                    if tokio::fs::remove_file(&target).await.is_ok() {
                        removed.push(rel.to_string());
                    }
                    remove_empty_parents_up_to(&target, &root).await;
                }
            }
            let mut disabled_dirs = server_disabled_rels(&base);
            disabled_dirs.push(PLUGINS_DISABLED_REL.to_string());
            disabled_dirs.push(PATCHERS_DISABLED_REL.to_string());
            for rel in disabled_dirs {
                let candidate = root.join(&rel).join(key);
                if path_exists(&candidate) {
                    let safe = assert_inside(&root, &candidate)?;
                    remove_entry(&safe).await?;
                    removed.push(format!("{rel}\\{key}"));
                }
            }
            // 压缩包自带的空目录递归清理（只删空目录）
            let mut top_dirs: Vec<PathBuf> = Vec::new();
            for field in ["serverKeys", "clientKeys", "patcherKeys"] {
                let Some(list) = manifest.get(field).and_then(|v| v.as_array()) else { continue };
                for item in list.iter().filter_map(|v| v.as_str()) {
                    match field {
                        "serverKeys" => {
                            top_dirs.push(root.join(server_mods_rel(&base)).join(item));
                            for rel in server_disabled_rels(&base) {
                                top_dirs.push(root.join(rel).join(item));
                            }
                        }
                        "clientKeys" => {
                            top_dirs.push(root.join(PLUGINS_REL).join(item));
                            top_dirs.push(root.join(PLUGINS_DISABLED_REL).join(item));
                        }
                        _ => {
                            top_dirs.push(root.join(PATCHERS_REL).join(item));
                            top_dirs.push(root.join(PATCHERS_DISABLED_REL).join(item));
                        }
                    }
                }
            }
            for dir in top_dirs {
                prune_empty_dirs(&dir).await;
            }
            if let Some(mid) = manifest.get("id").and_then(Value::as_str) {
                if let Ok(list) = crate::core_replace::restore_for_manifest(paths, project, mid).await {
                    restored_core.extend(list);
                }
            }
            let _ = tokio::fs::remove_file(&manifest_file).await;
        }
        None => {
            for enabled in [true, false] {
                let candidate = location_of(&root, component, enabled).await.join(key);
                if path_exists(&candidate) {
                    let safe = assert_inside(&root, &candidate)?;
                    remove_entry(&safe).await?;
                    removed.push(relative_string(&root, &safe));
                }
            }
            if removed.is_empty() {
                return Err(AppError::new("未找到要删除的模组文件"));
            }
        }
    }
    Ok(json!({
        "removed": removed,
        "skippedShared": skipped,
        "keptForOthers": kept_for_others,
        "restoredCore": restored_core,
        "profileBackup": profile_note,
    }))
}

/// 本目录其他安装清单列出的文件（`win_key` 形式），`exclude` 是正在卸载的清单。
/// 读不了的清单跳过；只看属于当前目录的清单，与 `uninstall_mod` 选清单的规则一致。
async fn files_claimed_by_others(manifest_dir: &Path, root: &Path, exclude: &Path) -> HashSet<String> {
    let mut claimed = HashSet::new();
    let Ok(mut entries) = tokio::fs::read_dir(manifest_dir).await else { return claimed };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if path == exclude || path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some(manifest) = read_json_safe(&path).await else { continue };
        if !manifest_matches_project(&manifest, root) {
            continue;
        }
        if let Some(files) = manifest.get("files").and_then(Value::as_array) {
            claimed.extend(files.iter().filter_map(Value::as_str).map(crate::util::win_key));
        }
    }
    claimed
}

/// 删除一个模组项：是链接（交接点 / 符号链接）时只删链接本身，不碰它指向的共享内容。
async fn remove_entry(path: &Path) -> AppResult<()> {
    if crate::util::is_link(path) {
        crate::util::remove_link(path).await
    } else {
        rmrf(path).await;
        Ok(())
    }
}

/// 模组所在的容器目录（plugins / patchers / user\mods 及禁用目录）与它们的上级。
/// 这些目录本身可以是多个实例共享的链接，经过它们删除其中的模组是预期行为（与 `uninstall_component` 一致）；
/// 路径上的其他链接（模组项本身、游戏数据目录等）则不跟随。
struct ModContainers {
    root: PathBuf,
    /// 直接存放模组项的目录
    mod_dirs: Vec<String>,
    /// 模组目录及其上级（BepInEx、SPT_Runtime、SPT_Runtime\user）
    allowed: Vec<String>,
}

impl ModContainers {
    fn new(root: &Path, base: &str) -> Self {
        let key = |rel: &str| crate::util::win_key(&root.join(rel).to_string_lossy());
        let mut rels: Vec<String> = vec![
            PLUGINS_REL.into(),
            PLUGINS_DISABLED_REL.into(),
            PATCHERS_REL.into(),
            PATCHERS_DISABLED_REL.into(),
            server_mods_rel(base),
        ];
        rels.extend(server_disabled_rels(base));
        let mod_dirs: Vec<String> = rels.iter().map(|r| key(r)).collect();
        let mut allowed = mod_dirs.clone();
        allowed.extend(["BepInEx".to_string(), base.to_string(), format!("{base}\\user")].iter().map(|r| key(r)));
        Self { root: crate::util::normalize_path(root), mod_dirs, allowed }
    }

    /// 目标路径的上级里（不含游戏根目录与目标本身）最外层的「非容器」链接。
    fn foreign_link(&self, target: &Path) -> Option<PathBuf> {
        let target = crate::util::normalize_path(target);
        let mut found = None;
        let mut cur = target.parent();
        while let Some(dir) = cur {
            if dir == self.root || !crate::util::is_under(&self.root, dir) {
                break;
            }
            let key = crate::util::win_key(&dir.to_string_lossy());
            if crate::util::is_link(dir) && !self.allowed.contains(&key) {
                found = Some(dir.to_path_buf());
            }
            cur = dir.parent();
        }
        found
    }

    /// 是否为模组目录下的一项（如 `BepInEx\plugins\SAIN`）。
    fn is_component_entry(&self, path: &Path) -> bool {
        path.parent()
            .is_some_and(|p| self.mod_dirs.contains(&crate::util::win_key(&p.to_string_lossy())))
    }
}

/// 读取某个端的安装清单（供模组列表与兼容版本编辑使用）。
pub async fn read_manifests(paths: &Paths, project_id: &str) -> Vec<Value> {
    let dir = paths.manifest_dir(project_id);
    let mut out = Vec::new();
    let Ok(mut entries) = tokio::fs::read_dir(&dir).await else { return out };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".json") {
            continue;
        }
        if let Some(value) = read_json_safe(entry.path()).await {
            out.push(value);
        }
    }
    out
}

pub async fn find_manifest_for_key(
    paths: &Paths,
    project: &Project,
    component: Option<&str>,
    key: &str,
) -> Option<(PathBuf, Value)> {
    let dir = paths.manifest_dir(&project.id);
    let Ok(mut entries) = tokio::fs::read_dir(&dir).await else { return None };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".json") {
            continue;
        }
        let Some(manifest) = read_json_safe(entry.path()).await else { continue };
        if !manifest_matches_project(&manifest, Path::new(&project.path)) { continue; }
        if let Some(component) = component {
            let field = format!("{component}Keys");
            let matches = manifest.get(&field).and_then(Value::as_array).is_some_and(|keys| {
                keys.iter().filter_map(Value::as_str).any(|k| k.to_lowercase() == key.to_lowercase())
            });
            if matches { return Some((entry.path(), manifest)); }
            continue;
        }
        let mut keys: Vec<String> = Vec::new();
        for field in ["serverKeys", "clientKeys", "patcherKeys"] {
            if let Some(list) = manifest.get(field).and_then(|v| v.as_array()) {
                keys.extend(list.iter().filter_map(|v| v.as_str().map(|s| s.to_string())));
            }
        }
        if keys.iter().any(|k| norm_key(k) == norm_key(key)) {
            return Some((entry.path(), manifest));
        }
    }
    None
}

pub fn manifest_files_exist(root: &str, manifest: &Value) -> usize {
    manifest
        .get("files")
        .and_then(|v| v.as_array())
        .map(|files| {
            files
                .iter()
                .filter_map(|f| f.as_str())
                .filter(|rel| Path::new(root).join(rel).exists())
                .count()
        })
        .unwrap_or(0)
}

/// 把已安装在另一端的单个模组组件（服务端 / 客户端 / 预补丁）复制到目标端并登记清单。
pub async fn copy_mod_between_projects(
    paths: &Paths,
    from: &Project,
    to: &Project,
    component: &str,
    key: &str,
) -> AppResult<Value> {
    guard(component, key)?;
    let from_root = PathBuf::from(&from.path);
    let to_root = PathBuf::from(&to.path);
    if crate::util::same_location(&from_root, &to_root) {
        return Err(AppError::new("两端目录实际指向同一位置（可能经过符号链接/交接点），无需复制"));
    }
    let src_enabled = assert_inside(&from_root, &location_of(&from_root, component, true).await.join(key))?;
    let src_disabled = assert_inside(&from_root, &location_of(&from_root, component, false).await.join(key))?;
    let src = if src_enabled.exists() {
        src_enabled
    } else if src_disabled.exists() {
        src_disabled
    } else {
        return Err(AppError::new(format!("在{}中未找到该模组: {key}", from.name)));
    };
    if component == "server" {
        crate::archive::require_server_dir(&to_root, &to.name)?;
    }
    let dst_dir = location_of(&to_root, component, true).await;
    let dst = assert_inside(&to_root, &dst_dir.join(key))?;
    let dst_disabled = assert_inside(&to_root, &location_of(&to_root, component, false).await.join(key))?;
    if dst_disabled.exists() && !dst.exists() {
        // 目标端已存在禁用版本时直接启用，不重复覆盖
        let moved = toggle_mod(to, component, key, true).await?;
        return Ok(json!({ "ok": true, "reusedDisabled": true, "to": moved.get("to") }));
    }
    tokio::fs::create_dir_all(&dst_dir).await?;
    let meta = tokio::fs::metadata(&src).await?;
    let mut written = Vec::new();
    if crate::util::same_location(&src, &dst) {
        return Err(AppError::new("目标端的模组目录与来源是同一个共享目录（符号链接/交接点），已存在该模组"));
    }
    if meta.is_dir() {
        crate::util::copy_tree_follow(&src, &dst, &to_root, &mut written).await?;
    } else {
        copy_file_retry_dxgi(&src, &dst).await?;
        written.push(relative_string(&to_root, &dst));
    }
    // 写入独立清单以便卸载与历史追踪（继承源端清单的元信息）
    let src_manifest = find_manifest_for_key(paths, from, Some(component), key).await.map(|(_, m)| m);
    let manifest_id = uid();
    let (server_keys, client_keys, patcher_keys) = match component {
        "server" => (vec![key.to_string()], Vec::new(), Vec::new()),
        "patcher" => (Vec::new(), Vec::new(), vec![key.to_string()]),
        _ => (Vec::new(), vec![key.to_string()], Vec::new()),
    };
    let mut manifest = json!({
        "id": manifest_id,
        "name": src_manifest.as_ref().and_then(|m| m.get("name")).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(key),
        "version": src_manifest.as_ref().and_then(|m| m.get("version")).cloned().unwrap_or(json!("")),
        "author": src_manifest.as_ref().and_then(|m| m.get("author")).cloned().unwrap_or(json!("")),
        "archive": src_manifest.as_ref().and_then(|m| m.get("archive")).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| s.to_string()).unwrap_or_else(|| format!("从{}复制", from.name)),
        "installedAt": now_iso(),
        "compat": src_manifest.as_ref().and_then(|m| m.get("compat")).cloned().unwrap_or(Value::Null),
        "serverKeys": server_keys,
        "clientKeys": client_keys,
        "patcherKeys": patcher_keys,
        "files": written,
        "projectPath": crate::util::normalize_path(&to_root).to_string_lossy(),
    });
    // 文件和来源端一样，关联也一起带过去，两端才能一起检查更新
    let link = crate::links::read_end(paths, from).await.ok().and_then(|end| end.find(component, key, ""));
    if let Some(link) = link {
        link.write(&mut manifest);
    }
    let manifest_dir = paths.manifest_dir(&to.id);
    tokio::fs::create_dir_all(&manifest_dir).await?;
    write_json(manifest_dir.join(format!("{manifest_id}.json")), &manifest).await?;
    Ok(json!({
        "ok": true,
        "filesWritten": written.len(),
        "to": relative_string(&to_root, &dst),
    }))
}

pub fn has_manifest_dir(paths: &Paths, project_id: &str) -> bool {
    path_exists(&paths.manifest_dir(project_id))
}

#[cfg(all(test, windows))]
mod component_tests {
    use super::*;

    #[tokio::test]
    async fn scoped_uninstall_keeps_siblings_and_untracked_files() -> AppResult<()> {
        let root = std::env::temp_dir().join(format!("spt-components-{}", uid()));
        let paths = Paths::new(root.clone(), root.join("data"));
        let project = Project {
            id: "main".into(), path: root.to_string_lossy().into(),
            name: "test".into(), kind: "main".into(),
        };
        let dir = paths.manifest_dir("main");
        tokio::fs::create_dir_all(&dir).await?;
        let file = dir.join("bundle.json");
        let server = r"SPT_Runtime\user\mods\Demo\main.dll";
        let client = r"BepInEx\plugins\Demo\part.dll";
        let sibling = r"BepInEx\plugins\DemoExtra\other.dll";
        let patcher = r"BepInEx\patchers\Demo.dll";
        let custom = r"BepInEx\plugins\Demo\custom.ini";
        for rel in [server, client, sibling, patcher, custom] {
            let path = root.join(rel);
            tokio::fs::create_dir_all(path.parent().unwrap()).await?;
            tokio::fs::write(path, b"test").await?;
        }
        write_json(&file, &json!({
            "serverKeys":["Demo"], "clientKeys":["Demo","DemoExtra"], "patcherKeys":["Demo.dll"],
            "files":[server,client,sibling,patcher]
        })).await?;
        toggle_mod(&project, "client", "Demo", false).await?;
        assert!(uninstall_component(&paths, &project, "client", "Demo", true, true).await.is_err());
        assert!(uninstall_component(&paths, &project, "client", r"..\patchers", true, false).await.is_err());
        assert!(uninstall_component(&paths, &project, "patcher", "spt-prepatch.dll", true, false).await.is_err());
        assert!(uninstall_component(&paths, &project, "patcher", "sptushonka-prepatch.dll", true, false).await.is_err());
        assert!(toggle_mod(&project, "patcher", "sptushonka-prepatch.dll", false).await.is_err());
        assert!(uninstall_mod(&paths, &project, "patcher", "sptushonka-prepatch.dll").await.is_err());
        let result = uninstall_component(&paths, &project, "client", "Demo", false, true).await?;
        assert_eq!(result["remaining"], true);
        assert!(!root.join(r"BepInEx\plugins_disabled\Demo\part.dll").exists());
        assert!(root.join(r"BepInEx\plugins_disabled\Demo\custom.ini").exists());
        let manifest = read_json_safe(&file).await.unwrap();
        assert_eq!(manifest["clientKeys"], json!(["DemoExtra"]));
        assert_eq!(manifest["files"], json!([server,sibling,patcher]));
        uninstall_component(&paths, &project, "patcher", "Demo.dll", true, true).await?;
        assert!(!root.join(patcher).exists());
        assert!(root.join(server).exists() && root.join(sibling).exists());
        uninstall_component(&paths, &project, "server", "Demo", true, true).await?;
        assert!(!root.join(server).exists() && root.join(sibling).exists());
        uninstall_component(&paths, &project, "client", "DemoExtra", true, true).await?;
        assert!(!file.exists());
        tokio::fs::remove_dir_all(root).await?;
        Ok(())
    }

    #[tokio::test]
    async fn uninstall_mod_keeps_files_other_mods_still_list() -> AppResult<()> {
        let root = std::env::temp_dir().join(format!("spt-uninstall-shared-{}", uid()));
        let game = root.join("game");
        let paths = Paths::new(root.clone(), root.join("data"));
        let project = Project {
            id: "main".into(), path: game.to_string_lossy().into(),
            name: "test".into(), kind: "main".into(),
        };
        let a_only = r"BepInEx\plugins\ModA\ModA.dll";
        let b_only = r"BepInEx\plugins\ModB\ModB.dll";
        // 两个模组都带了同一个前置库和同一份配置
        let shared_lib = r"BepInEx\plugins\CommonLib.dll";
        let shared_cfg = r"BepInEx\config\common.cfg";
        for rel in [a_only, b_only, shared_lib, shared_cfg] {
            let path = game.join(rel);
            tokio::fs::create_dir_all(path.parent().unwrap()).await?;
            tokio::fs::write(path, b"x").await?;
        }
        let dir = paths.manifest_dir("main");
        tokio::fs::create_dir_all(&dir).await?;
        let a = dir.join("a.json");
        let b = dir.join("b.json");
        write_json(&a, &json!({ "clientKeys": ["ModA"], "files": [a_only, shared_lib, shared_cfg] })).await?;
        // 大小写和斜杠写法不同也要认出是同一个文件
        write_json(&b, &json!({
            "clientKeys": ["ModB"],
            "files": [b_only, "BepInEx/plugins/commonlib.dll", "BepInEx/config/Common.cfg"],
        })).await?;

        let result = uninstall_mod(&paths, &project, "client", "ModA").await?;
        let gone_a = !game.join(a_only).exists();
        let lib_kept = game.join(shared_lib).exists();
        let cfg_kept = game.join(shared_cfg).exists();
        let a_manifest_gone = !a.exists();
        // B 卸载时这些文件不再被别人列着，应当删掉
        uninstall_mod(&paths, &project, "client", "ModB").await?;
        let lib_gone_after_b = !game.join(shared_lib).exists();
        let _ = tokio::fs::remove_dir_all(&root).await;

        assert!(gone_a, "{result}");
        assert!(lib_kept && cfg_kept, "ModB 仍在用的文件被删了: {result}");
        assert_eq!(result["keptForOthers"], json!([shared_lib, shared_cfg]));
        assert!(a_manifest_gone);
        assert!(lib_gone_after_b);
        Ok(())
    }

    #[tokio::test]
    async fn uninstall_mod_ignores_manifests_of_previous_main_dir() -> AppResult<()> {
        let root = std::env::temp_dir().join(format!("spt-uninstall-{}", uid()));
        let game = root.join("new-game");
        let paths = Paths::new(root.clone(), root.join("data"));
        let project = Project {
            id: "main".into(), path: game.to_string_lossy().into(),
            name: "test".into(), kind: "main".into(),
        };
        let plugin = r"BepInEx\plugins\Demo\Demo.dll";
        let config = r"BepInEx\config\demo.cfg";
        for rel in [plugin, config] {
            let path = game.join(rel);
            tokio::fs::create_dir_all(path.parent().unwrap()).await?;
            tokio::fs::write(path, b"x").await?;
        }
        let dir = paths.manifest_dir("main");
        tokio::fs::create_dir_all(&dir).await?;
        // 旧主端目录留下的清单：列着同名文件，但不属于当前目录
        let old = dir.join("old.json");
        write_json(&old, &json!({
            "clientKeys": ["Demo"], "files": [plugin, config],
            "projectPath": root.join("old-game").to_string_lossy(),
        })).await?;
        let result = uninstall_mod(&paths, &project, "client", "Demo").await?;
        // 没有本目录的清单：只按组件位置删除模组本身，不按旧清单删 config
        assert!(!game.join(plugin).exists());
        assert!(game.join(config).exists(), "旧清单不能删掉当前目录里的同名文件: {result}");
        assert!(old.exists());
        tokio::fs::remove_dir_all(root).await?;
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod link_tests {
    use super::*;
    use crate::instances::create_junction;

    #[tokio::test]
    async fn linked_plugins_are_listed_toggled_and_unlinked_safely() -> AppResult<()> {
        let root = std::env::temp_dir().join(format!("spt-modlinks-{}", uid()));
        let game = root.join("game");
        let shared = root.join("shared");
        let paths = Paths::new(root.clone(), root.join("data"));
        let project = Project {
            id: "main".into(), path: game.to_string_lossy().into(),
            name: "test".into(), kind: "main".into(),
        };
        // 共享的模组文件夹以交接点挂进 BepInEx/plugins
        tokio::fs::create_dir_all(shared.join("SharedMod")).await?;
        tokio::fs::write(shared.join("SharedMod").join("mod.dll"), b"x").await?;
        tokio::fs::create_dir_all(game.join(PLUGINS_REL).join("SharedMod")).await?;
        create_junction(&shared.join("SharedMod"), &game.join(PLUGINS_REL).join("SharedMod"))?;
        // 整个 user/mods 目录本身是交接点（多实例共享服务端模组）
        let shared_mods = root.join("shared-mods");
        tokio::fs::create_dir_all(shared_mods.join("ServerMod")).await?;
        tokio::fs::write(shared_mods.join("ServerMod").join("package.json"), br#"{"name":"ServerMod"}"#).await?;
        tokio::fs::create_dir_all(game.join(r"SPT\user\mods")).await?;
        create_junction(&shared_mods, &game.join(r"SPT\user\mods"))?;
        tokio::fs::create_dir_all(game.join(r"SPT")).await?;
        tokio::fs::write(game.join(r"SPT\SPT.Server.exe"), b"").await?;

        let client = crate::detect::scan_client_mods(&project.path).await;
        let row = client.iter().find(|r| r.key == "SharedMod").expect("交接点形式的插件目录应出现在列表中");
        assert_eq!(row.files, 1);

        toggle_mod(&project, "client", "SharedMod", false).await?;
        assert!(game.join(PLUGINS_DISABLED_REL).join("SharedMod").join("mod.dll").exists());
        toggle_mod(&project, "client", "SharedMod", true).await?;

        // 卸载链接形式的组件：只删链接，共享内容保留
        uninstall_component(&paths, &project, "client", "SharedMod", true, false).await?;
        assert!(!game.join(PLUGINS_REL).join("SharedMod").exists());
        assert!(shared.join("SharedMod").join("mod.dll").exists());

        // user/mods 是交接点时，其中的普通模组仍可卸载（不再误报“指向其他目录”）
        uninstall_component(&paths, &project, "server", "ServerMod", true, false).await?;
        assert!(!shared_mods.join("ServerMod").exists());

        crate::util::remove_link(&game.join(r"SPT\user\mods")).await?;
        tokio::fs::remove_dir_all(root).await?;
        Ok(())
    }

    #[tokio::test]
    async fn uninstall_mod_only_unlinks_shared_component_dirs() -> AppResult<()> {
        let root = std::env::temp_dir().join(format!("spt-modlinks2-{}", uid()));
        let game = root.join("game");
        let shared = root.join("shared");
        let paths = Paths::new(root.clone(), root.join("data"));
        let project = Project {
            id: "main".into(), path: game.to_string_lossy().into(),
            name: "test".into(), kind: "main".into(),
        };
        // 插件目录是指向共享内容的交接点；游戏数据目录也是交接点（软连接实例）
        tokio::fs::create_dir_all(shared.join("SharedMod")).await?;
        tokio::fs::write(shared.join("SharedMod").join("mod.dll"), b"x").await?;
        tokio::fs::create_dir_all(shared.join("Data").join("StreamingAssets")).await?;
        tokio::fs::write(shared.join("Data").join("StreamingAssets").join("x.bundle"), b"x").await?;
        tokio::fs::create_dir_all(game.join(PLUGINS_REL).join("SharedMod")).await?;
        tokio::fs::create_dir_all(game.join("EscapeFromTarkov_Data")).await?;
        create_junction(&shared.join("SharedMod"), &game.join(PLUGINS_REL).join("SharedMod"))?;
        create_junction(&shared.join("Data"), &game.join("EscapeFromTarkov_Data"))?;
        let dir = paths.manifest_dir("main");
        tokio::fs::create_dir_all(&dir).await?;
        write_json(dir.join("m.json"), &json!({
            "clientKeys": ["SharedMod"],
            "files": [r"BepInEx\plugins\SharedMod\mod.dll", r"EscapeFromTarkov_Data\StreamingAssets\x.bundle"],
            "projectPath": game.to_string_lossy(),
        })).await?;
        let result = uninstall_mod(&paths, &project, "client", "SharedMod").await?;
        assert!(!game.join(PLUGINS_REL).join("SharedMod").exists());
        assert!(shared.join("SharedMod").join("mod.dll").exists(), "共享的模组内容不能被删");
        assert!(shared.join("Data").join("StreamingAssets").join("x.bundle").exists(), "共享的游戏数据不能被删");
        assert_eq!(result["skippedShared"], json!([r"EscapeFromTarkov_Data\StreamingAssets\x.bundle"]));
        crate::util::remove_link(&game.join("EscapeFromTarkov_Data")).await?;
        tokio::fs::remove_dir_all(root).await?;
        Ok(())
    }
}
