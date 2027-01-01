//! SPT 核心文件替换备份与恢复。
//!
//! 某些补丁或汉化模组会覆盖 SPT 自带的核心文件（如 `BepInEx\patchers\sptushonka-prepatch.dll`、
//! `spt-prepatch.dll`，或 `BepInEx\plugins\spt(ushonka)\*`）。
//! 本模块在写入前把原版核心文件备份到 `<数据目录>\core-backups\<端>\`，并记录替换来源与文件哈希：
//! - 核心组件始终保留「核心」不可更改标签与防删除保护；
//! - 替换状态以磁盘当前文件的 SHA-256 为准：SPT 更新换掉核心文件或手动还原后，旧记录自动失效；
//! - 多个模组先后替换同一个核心文件时，始终保留最初的原版备份，不被中间版本覆盖；
//! - 卸载替换模组或点击「恢复原版」时，按备份还原原版核心文件，绝不删除核心文件。

use crate::config::Project;
use crate::detect::core_owner_of_rel;
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{
    assert_inside, normalize_path, now_iso, read_json_safe, sha256_hex, uid, win_key,
    write_json_atomic,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 展示给前端的核心文件替换摘要。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CoreReplacement {
    pub rel: String,
    #[serde(rename = "modName")]
    pub mod_name: String,
    pub archive: String,
    #[serde(rename = "manifestId")]
    pub manifest_id: String,
    #[serde(rename = "replacedAt")]
    pub replaced_at: String,
    #[serde(rename = "canRestore")]
    pub can_restore: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct Store {
    #[serde(rename = "projectPath")]
    project_path: String,
    entries: Vec<Entry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    rel: String,
    component: String,
    #[serde(rename = "coreKey")]
    core_key: String,
    #[serde(rename = "backupFile")]
    backup_file: String,
    #[serde(rename = "originalHash")]
    original_hash: String,
    #[serde(rename = "currentHash")]
    current_hash: String,
    #[serde(rename = "manifestId")]
    manifest_id: String,
    #[serde(rename = "modName")]
    mod_name: String,
    archive: String,
    #[serde(rename = "replacedAt")]
    replaced_at: String,
}

/// 安装事务提交前预备好的核心替换记录，事务提交成功后由 [`commit_prepared`] 写入持久化状态。
#[derive(Debug, Default)]
pub struct Prepared {
    dir: PathBuf,
    project_path: String,
    entries: Vec<Entry>,
    pub rels: Vec<String>,
}

/// 项目当前仍生效的核心替换索引。
#[derive(Debug, Default)]
pub struct ActiveReplacements {
    /// `(component, core_key_lower)` -> 生效替换列表
    pub by_core: HashMap<(String, String), Vec<CoreReplacement>>,
    /// `manifest_id` -> 生效替换的核心文件相对路径
    pub by_manifest: HashMap<String, Vec<String>>,
    /// `win_key(rel)` -> 当前替换它的模组名
    pub by_rel: HashMap<String, String>,
}

fn dir_of(paths: &Paths, project_id: &str) -> PathBuf {
    paths.data_dir.join("core-backups").join(project_id)
}

fn state_file(dir: &Path) -> PathBuf {
    dir.join("state.json")
}

fn path_matches(saved: &str, root: &Path) -> bool {
    saved.is_empty()
        || win_key(&normalize_path(Path::new(saved)).to_string_lossy())
            == win_key(&normalize_path(root).to_string_lossy())
}

fn hash_file(path: &Path) -> Option<String> {
    std::fs::read(path).ok().map(|bytes| sha256_hex(&bytes))
}

fn load_store(dir: &Path, root: &Path) -> Store {
    let path = state_file(dir);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Store {
            project_path: normalize_path(root).to_string_lossy().to_string(),
            entries: Vec::new(),
        };
    };
    let Ok(store) = serde_json::from_str::<Store>(&text) else {
        return Store {
            project_path: normalize_path(root).to_string_lossy().to_string(),
            entries: Vec::new(),
        };
    };
    if !path_matches(&store.project_path, root) {
        return Store {
            project_path: normalize_path(root).to_string_lossy().to_string(),
            entries: Vec::new(),
        };
    }
    store
}

async fn save_store(dir: &Path, store: &Store) -> AppResult<()> {
    tokio::fs::create_dir_all(dir).await?;
    let value = serde_json::to_value(store).map_err(|e| AppError::new(e.to_string()))?;
    write_json_atomic(state_file(dir), &value).await
}

/// 在安装写入之前，为所有即将被覆盖的核心文件备份原版内容。
/// 必须在调用 `InstallTx::begin` 并写入目标文件之前执行，这样读到的目标文件还是覆盖前的版本。
pub async fn prepare_install(
    paths: &Paths,
    project: &Project,
    incoming_files: &[(PathBuf, String)],
    targets: &[PathBuf],
    manifest_id: &str,
    mod_name: &str,
    archive: &str,
) -> AppResult<Prepared> {
    let root = PathBuf::from(&project.path);
    let dir = dir_of(paths, &project.id);
    let store = load_store(&dir, &root);
    let mut prepared = Prepared {
        dir: dir.clone(),
        project_path: normalize_path(&root).to_string_lossy().to_string(),
        entries: Vec::new(),
        rels: Vec::new(),
    };

    for ((src, rel), target) in incoming_files.iter().zip(targets) {
        let Some((component, core_key)) = core_owner_of_rel(rel) else {
            continue;
        };
        let Ok(new_bytes) = std::fs::read(src) else {
            continue;
        };
        let new_hash = sha256_hex(&new_bytes);
        let Ok(old_bytes) = std::fs::read(target) else {
            continue;
        };
        let old_hash = sha256_hex(&old_bytes);
        if old_hash == new_hash {
            continue;
        }

        // 若已有针对该文件的原版备份且磁盘当前仍是上次替换的版本，保留最初的原版备份；
        // 若磁盘内容与上次替换不同（例如 SPT 自身更新了核心文件），重新备份新的原版文件。
        let existing = store.entries.iter().find(|e| win_key(&e.rel) == win_key(rel));
        let (backup_file, original_hash) = match existing {
            Some(prev)
                if prev.current_hash == old_hash && dir.join(&prev.backup_file).is_file() =>
            {
                (prev.backup_file.clone(), prev.original_hash.clone())
            }
            _ => {
                tokio::fs::create_dir_all(&dir).await?;
                let file_name = format!("{}.bak", uid());
                tokio::fs::write(dir.join(&file_name), &old_bytes).await?;
                (file_name, old_hash)
            }
        };

        let display_mod = if !mod_name.is_empty() {
            mod_name.to_string()
        } else if !archive.is_empty() {
            crate::archive::strip_archive_ext(archive)
        } else {
            "第三方模组".to_string()
        };
        prepared.rels.push(rel.clone());
        prepared.entries.push(Entry {
            rel: rel.clone(),
            component,
            core_key,
            backup_file,
            original_hash,
            current_hash: new_hash,
            manifest_id: manifest_id.to_string(),
            mod_name: display_mod,
            archive: archive.to_string(),
            replaced_at: now_iso(),
        });
    }

    Ok(prepared)
}

/// 安装事务提交成功后，把预备好的核心替换记录写入持久化状态。
pub async fn commit_prepared(prepared: &Prepared, root: &Path) -> AppResult<()> {
    if prepared.entries.is_empty() {
        return Ok(());
    }
    let mut store = load_store(&prepared.dir, root);
    store.project_path = prepared.project_path.clone();
    for entry in &prepared.entries {
        if let Some(slot) = store.entries.iter_mut().find(|e| win_key(&e.rel) == win_key(&entry.rel))
        {
            if slot.backup_file != entry.backup_file {
                let _ = tokio::fs::remove_file(prepared.dir.join(&slot.backup_file)).await;
            }
            *slot = entry.clone();
        } else {
            store.entries.push(entry.clone());
        }
    }
    save_store(&prepared.dir, &store).await
}

/// 社区汉化包等其他模块覆盖核心文件时登记替换记录（原版字节由调用方提供）。
pub async fn record_external(
    paths: &Paths,
    project: &Project,
    rel: &str,
    before_bytes: &[u8],
    after_bytes: &[u8],
    mod_name: &str,
    archive: &str,
) -> AppResult<()> {
    let Some((component, core_key)) = core_owner_of_rel(rel) else {
        return Ok(());
    };
    let old_hash = sha256_hex(before_bytes);
    let new_hash = sha256_hex(after_bytes);
    if old_hash == new_hash {
        return Ok(());
    }
    let root = PathBuf::from(&project.path);
    let dir = dir_of(paths, &project.id);
    let mut store = load_store(&dir, &root);
    store.project_path = normalize_path(&root).to_string_lossy().to_string();

    let norm_rel = rel.replace('/', "\\");
    let existing = store.entries.iter().find(|e| win_key(&e.rel) == win_key(&norm_rel));
    let (backup_file, original_hash) = match existing {
        Some(prev) if prev.current_hash == old_hash && dir.join(&prev.backup_file).is_file() => {
            (prev.backup_file.clone(), prev.original_hash.clone())
        }
        _ => {
            tokio::fs::create_dir_all(&dir).await?;
            let file_name = format!("{}.bak", uid());
            tokio::fs::write(dir.join(&file_name), before_bytes).await?;
            (file_name, old_hash)
        }
    };

    let entry = Entry {
        rel: norm_rel.clone(),
        component,
        core_key,
        backup_file,
        original_hash,
        current_hash: new_hash,
        manifest_id: String::new(),
        mod_name: mod_name.to_string(),
        archive: archive.to_string(),
        replaced_at: now_iso(),
    };
    if let Some(slot) = store.entries.iter_mut().find(|e| win_key(&e.rel) == win_key(&norm_rel)) {
        if slot.backup_file != entry.backup_file {
            let _ = tokio::fs::remove_file(dir.join(&slot.backup_file)).await;
        }
        *slot = entry;
    } else {
        store.entries.push(entry);
    }
    save_store(&dir, &store).await
}

/// 读取当前仍生效的核心替换记录（按磁盘当前文件 SHA-256 核验，过滤已被还原或被 SPT 更新替换的过期记录）。
pub fn active_for_project(paths: &Paths, project: &Project) -> ActiveReplacements {
    let root = PathBuf::from(&project.path);
    let dir = dir_of(paths, &project.id);
    let store = load_store(&dir, &root);
    let mut out = ActiveReplacements::default();

    for entry in store.entries {
        let target = root.join(&entry.rel);
        let Some(disk_hash) = hash_file(&target) else {
            continue;
        };
        if disk_hash != entry.current_hash {
            continue;
        }
        let can_restore = dir.join(&entry.backup_file).is_file();
        let mod_name = if !entry.mod_name.is_empty() {
            entry.mod_name.clone()
        } else if !entry.archive.is_empty() {
            crate::archive::strip_archive_ext(&entry.archive)
        } else {
            "第三方模组".to_string()
        };
        let rep = CoreReplacement {
            rel: entry.rel.clone(),
            mod_name: mod_name.clone(),
            archive: entry.archive.clone(),
            manifest_id: entry.manifest_id.clone(),
            replaced_at: entry.replaced_at.clone(),
            can_restore,
        };
        out.by_rel.insert(win_key(&entry.rel), mod_name);
        if !entry.manifest_id.is_empty() {
            out.by_manifest
                .entry(entry.manifest_id.clone())
                .or_default()
                .push(entry.rel.clone());
        }
        out.by_core
            .entry((entry.component.clone(), entry.core_key.to_lowercase()))
            .or_default()
            .push(rep);
    }
    out
}

/// 卸载某个安装清单时，自动恢复它所替换的核心文件（仅当磁盘当前文件仍等于该清单写入的版本）。
pub async fn restore_for_manifest(
    paths: &Paths,
    project: &Project,
    manifest_id: &str,
) -> AppResult<Vec<String>> {
    if manifest_id.is_empty() {
        return Ok(Vec::new());
    }
    let _guard = crate::install_tx::lock().await;
    let root = PathBuf::from(&project.path);
    let dir = dir_of(paths, &project.id);
    let mut store = load_store(&dir, &root);
    if store.entries.is_empty() {
        return Ok(Vec::new());
    }

    let mut restored = Vec::new();
    let mut kept = Vec::new();
    let mut changed = false;

    for entry in store.entries.drain(..) {
        if entry.manifest_id != manifest_id {
            kept.push(entry);
            continue;
        }
        changed = true;
        let target = assert_inside(&root, &root.join(&entry.rel))?;
        let backup = dir.join(&entry.backup_file);
        if hash_file(&target).as_deref() == Some(entry.current_hash.as_str()) && backup.is_file() {
            let bytes = tokio::fs::read(&backup).await?;
            if let Some(parent) = target.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::write(&target, &bytes).await?;
            restored.push(entry.rel.clone());
        }
        let _ = tokio::fs::remove_file(&backup).await;
    }

    if changed {
        store.entries = kept;
        save_store(&dir, &store).await?;
    }
    Ok(restored)
}

/// 用户手动点击「恢复原版」：恢复指定核心组件下全部已替换的核心文件，并清理对应的纯替换清单。
pub async fn restore_core_component(
    paths: &Paths,
    project: &Project,
    component: &str,
    key: &str,
) -> AppResult<Value> {
    let _guard = crate::install_tx::lock().await;
    let root = PathBuf::from(&project.path);
    let dir = dir_of(paths, &project.id);
    let mut store = load_store(&dir, &root);
    let target_key = key.to_lowercase();

    let mut restored = Vec::new();
    let mut touched_manifests: Vec<(String, String)> = Vec::new();
    let mut kept = Vec::new();

    for entry in store.entries.drain(..) {
        if entry.component != component || entry.core_key.to_lowercase() != target_key {
            kept.push(entry);
            continue;
        }
        let target = assert_inside(&root, &root.join(&entry.rel))?;
        let backup = dir.join(&entry.backup_file);
        let on_disk = hash_file(&target);
        if on_disk.as_deref() == Some(entry.current_hash.as_str()) {
            if !backup.is_file() {
                kept.push(entry);
                return Err(AppError::new("找不到原版核心文件的备份，无法自动恢复"));
            }
            let bytes = tokio::fs::read(&backup).await?;
            if let Some(parent) = target.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::write(&target, &bytes).await?;
            restored.push(entry.rel.clone());
        }
        if !entry.manifest_id.is_empty() {
            touched_manifests.push((entry.manifest_id.clone(), entry.rel.clone()));
        }
        let _ = tokio::fs::remove_file(&backup).await;
    }

    if restored.is_empty() {
        return Err(AppError::new("该核心组件当前没有需要恢复的替换文件"));
    }

    store.entries = kept;
    save_store(&dir, &store).await?;

    // 同步清理关联清单中的 replacedCoreFiles；若清单没有其他组件文件，直接删除清单
    let manifest_dir = paths.manifest_dir(&project.id);
    for (mid, rel) in touched_manifests {
        let path = manifest_dir.join(format!("{mid}.json"));
        let Some(mut manifest) = read_json_safe(&path).await else {
            continue;
        };
        if let Some(list) = manifest.get_mut("replacedCoreFiles").and_then(Value::as_array_mut) {
            list.retain(|v| !v.as_str().is_some_and(|r| win_key(r) == win_key(&rel)));
        }
        let empty = ["files", "serverKeys", "clientKeys", "patcherKeys", "replacedCoreFiles"]
            .iter()
            .all(|k| manifest.get(*k).and_then(Value::as_array).is_none_or(Vec::is_empty));
        if empty {
            let _ = tokio::fs::remove_file(&path).await;
        } else {
            let _ = write_json_atomic(&path, &manifest).await;
        }
    }

    Ok(json!({ "restored": restored }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_env(tag: &str) -> (PathBuf, Paths, Project) {
        let root = std::env::temp_dir().join(format!("spt-core-rep-{tag}-{}", uid()));
        let game = root.join("game");
        let paths = Paths::new(root.clone(), root.join("data"));
        let project = Project {
            id: "main".into(),
            path: game.to_string_lossy().into(),
            name: "主端".into(),
            kind: "main".into(),
        };
        (root, paths, project)
    }

    #[tokio::test]
    async fn replace_rereplace_and_restore_preserves_original() -> AppResult<()> {
        let (root, paths, project) = test_env("chain");
        let game = PathBuf::from(&project.path);
        let rel = r"BepInEx\patchers\sptushonka-prepatch.dll";
        let target = game.join(rel);
        tokio::fs::create_dir_all(target.parent().unwrap()).await?;
        tokio::fs::write(&target, b"ORIGINAL_SPT_5_0").await?;

        // 模组 A 替换核心文件
        let src_a = root.join("a.dll");
        tokio::fs::write(&src_a, b"MOD_A_PATCH").await?;
        let prep_a = prepare_install(
            &paths,
            &project,
            &[(src_a.clone(), rel.into())],
            std::slice::from_ref(&target),
            "m-a",
            "ModA",
            "ModA.zip",
        )
        .await?;
        assert_eq!(prep_a.rels, vec![rel.to_string()]);
        tokio::fs::write(&target, b"MOD_A_PATCH").await?;
        commit_prepared(&prep_a, &game).await?;

        let active = active_for_project(&paths, &project);
        let reps = active.by_core.get(&("patcher".into(), "sptushonka-prepatch.dll".into())).unwrap();
        assert_eq!(reps.len(), 1);
        assert_eq!(reps[0].mod_name, "ModA");
        assert!(reps[0].can_restore);

        // 模组 B 再次覆盖同一个核心文件：原版备份仍应保持 ORIGINAL_SPT_5_0
        let src_b = root.join("b.dll");
        tokio::fs::write(&src_b, b"MOD_B_PATCH").await?;
        let prep_b = prepare_install(
            &paths,
            &project,
            &[(src_b.clone(), rel.into())],
            std::slice::from_ref(&target),
            "m-b",
            "ModB",
            "ModB.zip",
        )
        .await?;
        tokio::fs::write(&target, b"MOD_B_PATCH").await?;
        commit_prepared(&prep_b, &game).await?;

        let active2 = active_for_project(&paths, &project);
        let reps2 = active2.by_core.get(&("patcher".into(), "sptushonka-prepatch.dll".into())).unwrap();
        assert_eq!(reps2[0].mod_name, "ModB");

        // 恢复原版：磁盘内容必须回到最早的 ORIGINAL_SPT_5_0
        let res = restore_core_component(&paths, &project, "patcher", "sptushonka-prepatch.dll").await?;
        assert_eq!(res["restored"], json!([rel]));
        assert_eq!(tokio::fs::read(&target).await?, b"ORIGINAL_SPT_5_0");
        assert!(active_for_project(&paths, &project).by_core.is_empty());

        tokio::fs::remove_dir_all(root).await?;
        Ok(())
    }

    #[tokio::test]
    async fn spt_update_invalidates_stale_replacement_and_uninstall_does_not_clobber() -> AppResult<()> {
        let (root, paths, project) = test_env("stale");
        let game = PathBuf::from(&project.path);
        let rel = r"BepInEx\patchers\sptushonka-prepatch.dll";
        let target = game.join(rel);
        tokio::fs::create_dir_all(target.parent().unwrap()).await?;
        tokio::fs::write(&target, b"SPT_5_0_0").await?;

        let src = root.join("patch.dll");
        tokio::fs::write(&src, b"PATCH_5_0_0").await?;
        let prep = prepare_install(
            &paths,
            &project,
            &[(src, rel.into())],
            std::slice::from_ref(&target),
            "m-patch",
            "PatchMod",
            "PatchMod.zip",
        )
        .await?;
        tokio::fs::write(&target, b"PATCH_5_0_0").await?;
        commit_prepared(&prep, &game).await?;

        // 模拟 SPT 升级写入新版原版核心文件
        tokio::fs::write(&target, b"SPT_5_0_1_NEW").await?;
        assert!(active_for_project(&paths, &project).by_core.is_empty());

        // 卸载旧替换模组时，不得把新版 SPT_5_0_1_NEW 覆盖回旧版 SPT_5_0_0
        let restored = restore_for_manifest(&paths, &project, "m-patch").await?;
        assert!(restored.is_empty());
        assert_eq!(tokio::fs::read(&target).await?, b"SPT_5_0_1_NEW");

        tokio::fs::remove_dir_all(root).await?;
        Ok(())
    }
}
