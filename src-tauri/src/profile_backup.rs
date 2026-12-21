//! 装、卸服务端模组前自动备份 SPT 档案（`<服务端目录>\user\profiles\*.json`）。
//!
//! 服务端模组会往档案里写自己的物品、任务和商人数据；升级或卸载后档案可能读不出来。
//! 每个端在数据目录的 `profile-backups\<端>\` 下保留最近 [`KEEP`] 份，档案没变时不重复备份。
//! 设置页「档案备份」可以列出备份并恢复；恢复前要求服务端已关闭，并先把当前档案再备份一份。

use crate::detect::server_exe_base;
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// 每个端保留的备份份数
pub const KEEP: usize = 10;
const META: &str = "backup.json";

pub struct Snapshot {
    pub dir: PathBuf,
    pub count: usize,
    /// 档案和最近一份备份完全相同，没有再复制
    pub reused: bool,
}

pub fn backup_root(paths: &Paths, project_id: &str) -> PathBuf {
    paths.data_dir.join("profile-backups").join(project_id)
}

pub fn profiles_dir(game_root: &Path) -> Option<PathBuf> {
    server_exe_base(game_root).map(|base| game_root.join(base).join("user").join("profiles"))
}

/// 档案文件（名称、大小、修改时间），按名称排序
async fn list_profiles(dir: &Path) -> Vec<(String, u64, i64)> {
    let mut out = Vec::new();
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else { return out };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.to_lowercase().ends_with(".json") {
            continue;
        }
        let Ok(meta) = entry.metadata().await else { continue };
        if !meta.is_file() {
            continue;
        }
        out.push((name, meta.len(), crate::install_tx::mtime_ms(&meta)));
    }
    out.sort();
    out
}

fn signature(files: &[(String, u64, i64)]) -> String {
    files.iter().map(|(name, len, mtime)| format!("{name}|{len}|{mtime}")).collect::<Vec<_>>().join("\n")
}

/// 已有的备份目录，最新的在前（目录名以时间开头）
async fn existing(root: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let Ok(mut entries) = tokio::fs::read_dir(root).await else { return dirs };
    while let Ok(Some(entry)) = entries.next_entry().await {
        if entry.path().join(META).is_file() {
            dirs.push(entry.path());
        }
    }
    dirs.sort();
    dirs.reverse();
    dirs
}

/// 备份档案。没有服务端或没有档案时返回 `None`。`reason` 写进备份说明，例如「安装 XXX 前」。
pub async fn backup_profiles(
    paths: &Paths,
    project_id: &str,
    game_root: &Path,
    reason: &str,
) -> AppResult<Option<Snapshot>> {
    backup_inner(paths, project_id, game_root, reason, None).await
}

/// `protect`：清理旧备份时不删这一份（恢复时用，免得要恢复的那份被当成最旧的删掉）
async fn backup_inner(
    paths: &Paths,
    project_id: &str,
    game_root: &Path,
    reason: &str,
    protect: Option<&Path>,
) -> AppResult<Option<Snapshot>> {
    let Some(source) = profiles_dir(game_root) else { return Ok(None) };
    let files = list_profiles(&source).await;
    if files.is_empty() {
        return Ok(None);
    }
    let sig = signature(&files);
    let root = backup_root(paths, project_id);
    let backups = existing(&root).await;
    if let Some(latest) = backups.first() {
        let same = crate::util::read_json_safe(latest.join(META))
            .await
            .and_then(|m| m.get("signature").and_then(Value::as_str).map(|s| s == sig))
            .unwrap_or(false);
        if same {
            return Ok(Some(Snapshot { dir: latest.clone(), count: files.len(), reused: true }));
        }
    }

    let mut dir = root.join(chrono::Local::now().format("%Y%m%d-%H%M%S-%3f").to_string());
    if dir.exists() {
        dir = root.join(format!("{}-{}", dir.file_name().unwrap_or_default().to_string_lossy(), crate::util::uid()));
    }
    let copied: AppResult<()> = async {
        tokio::fs::create_dir_all(&dir).await.map_err(|e| AppError::new(format!("建立备份目录失败: {e}")))?;
        for (name, _, _) in &files {
            tokio::fs::copy(source.join(name), dir.join(name))
                .await
                .map_err(|e| AppError::new(format!("备份档案 {name} 失败: {e}")))?;
        }
        // 说明文件最后写：有它才算一份完整的备份
        crate::util::write_json(
            dir.join(META),
            &json!({
                "reason": reason,
                "createdAt": crate::util::now_iso(),
                "source": source.to_string_lossy(),
                "files": files.iter().map(|(name, _, _)| name).collect::<Vec<_>>(),
                "signature": sig,
            }),
        )
        .await
    }
    .await;
    if let Err(err) = copied {
        crate::util::rmrf(&dir).await;
        return Err(err);
    }
    // 新的一份已完整，再删最旧的
    for old in backups.iter().skip(KEEP.saturating_sub(1)) {
        if Some(old.as_path()) != protect {
            crate::util::rmrf(old).await;
        }
    }
    Ok(Some(Snapshot { dir, count: files.len(), reused: false }))
}

/// 某个端的备份，最新的在前：{ id, reason, createdAt, files }
pub async fn list(paths: &Paths, project_id: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for dir in existing(&backup_root(paths, project_id)).await {
        let Some(meta) = crate::util::read_json_safe(dir.join(META)).await else { continue };
        out.push(json!({
            "id": dir.file_name().unwrap_or_default().to_string_lossy(),
            "reason": meta.get("reason").cloned().unwrap_or(json!("")),
            "createdAt": meta.get("createdAt").cloned().unwrap_or(json!("")),
            "files": meta.get("files").and_then(Value::as_array).map_or(0, Vec::len),
        }));
    }
    out
}

/// 备份目录名或档案文件名只能是单纯的名字，不能带路径
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && Path::new(name).file_name().is_some_and(|n| n == name)
}

/// 这个端的服务端是否正在运行（按服务端 exe 的完整路径判断）
async fn server_running(game_root: &Path) -> bool {
    let Some(base) = server_exe_base(game_root) else { return false };
    let exe = game_root.join(base).join("SPT.Server.exe");
    let keys = [
        crate::util::win_key(&exe.to_string_lossy()),
        crate::util::win_key(&crate::util::real_path(&exe).to_string_lossy()),
    ];
    let rows = tokio::task::spawn_blocking(crate::procs::list_processes).await;
    match rows {
        Ok(Ok(rows)) => rows.iter().any(|row| keys.contains(&crate::util::win_key(&row.exe))),
        // 读不到进程列表时按「在运行」处理，宁可让用户确认关掉后再试
        _ => true,
    }
}

/// 用一份备份覆盖当前档案。要求服务端已关闭；覆盖前先把当前档案备份一份。
/// 备份里没有、但现在有的档案文件保持不动。
pub async fn restore(paths: &Paths, project_id: &str, game_root: &Path, id: &str) -> AppResult<Value> {
    if !plain_name(id) {
        return Err(AppError::new("备份名称不对"));
    }
    let Some(target) = profiles_dir(game_root) else {
        return Err(AppError::new("这个端没有服务端，没有档案可以恢复"));
    };
    let dir = backup_root(paths, project_id).join(id);
    let meta = crate::util::read_json_safe(dir.join(META))
        .await
        .ok_or_else(|| AppError::new("找不到这份备份，可能已被清理"))?;
    let files: Vec<String> = meta
        .get("files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|name| plain_name(name) && name.to_lowercase().ends_with(".json"))
        .map(str::to_string)
        .collect();
    if files.is_empty() || files.iter().any(|name| !dir.join(name).is_file()) {
        return Err(AppError::new("这份备份不完整，没有恢复"));
    }
    if server_running(game_root).await {
        return Err(AppError::new("服务端正在运行，请先关闭服务端再恢复档案"));
    }
    let safety = backup_inner(paths, project_id, game_root, "恢复备份前的档案", Some(&dir))
        .await
        .map_err(|err| AppError::new(format!("先备份当前档案时失败，没有恢复：{}", err.error)))?;

    tokio::fs::create_dir_all(&target).await.map_err(|e| AppError::new(format!("建立档案目录失败: {e}")))?;
    let mut restored = Vec::new();
    for name in &files {
        // 先复制成临时文件再改名替换，中途失败不会留下写了一半的档案
        let temp = target.join(format!(".{name}.restoring"));
        let step = async {
            tokio::fs::copy(dir.join(name), &temp).await?;
            tokio::fs::rename(&temp, target.join(name)).await
        }
        .await;
        if let Err(err) = step {
            let _ = tokio::fs::remove_file(&temp).await;
            return Err(AppError::new(format!(
                "恢复 {name} 失败：{err}。已恢复 {} 个文件，恢复前的档案在 {}",
                restored.len(),
                safety.as_ref().map(|s| s.dir.display().to_string()).unwrap_or_default()
            )));
        }
        restored.push(name.clone());
    }
    let kept: Vec<String> = list_profiles(&target)
        .await
        .into_iter()
        .map(|(name, _, _)| name)
        .filter(|name| !files.iter().any(|f| f.eq_ignore_ascii_case(name)))
        .collect();
    Ok(json!({
        "restored": restored.len(),
        "kept": kept,
        "safety": safety.map(|s| s.dir.to_string_lossy().to_string()),
    }))
}

/// 给安装 / 卸载结果用的一句说明；备份失败不拦着安装，但要告诉用户
pub fn describe(result: &AppResult<Option<Snapshot>>) -> Option<String> {
    match result {
        Ok(Some(snap)) if !snap.reused => {
            Some(format!("事先把 {} 个档案备份到了 {}", snap.count, snap.dir.display()))
        }
        Ok(_) => None,
        Err(err) => Some(format!("没能事先备份档案（{}），建议手动备份服务端 user\\profiles 文件夹", err.error)),
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn env() -> (Paths, PathBuf) {
        let root = std::env::temp_dir().join(format!("spt-profbak-{}", crate::util::uid()));
        let game = root.join("game");
        std::fs::create_dir_all(game.join(r"SPT\user\profiles")).unwrap();
        std::fs::write(game.join(r"SPT\SPT.Server.exe"), b"").unwrap();
        (Paths::new(root.clone(), root.join("data")), game)
    }

    fn put_profile(game: &Path, name: &str, data: &[u8]) {
        std::fs::write(game.join(r"SPT\user\profiles").join(name), data).unwrap();
    }

    #[tokio::test]
    async fn backs_up_once_per_change_and_keeps_the_newest() {
        let (paths, game) = env();
        assert!(backup_profiles(&paths, "main", &game, "测试").await.unwrap().is_none(), "没有档案时不备份");

        put_profile(&game, "abc.json", b"{\"v\":1}");
        let first = backup_profiles(&paths, "main", &game, "安装 A 前").await.unwrap().unwrap();
        assert!(!first.reused);
        assert_eq!(std::fs::read(first.dir.join("abc.json")).unwrap(), b"{\"v\":1}");
        assert!(describe(&Ok(Some(Snapshot { dir: first.dir.clone(), count: 1, reused: false }))).is_some());

        let again = backup_profiles(&paths, "main", &game, "安装 B 前").await.unwrap().unwrap();
        assert!(again.reused, "档案没变时沿用上一份");
        assert_eq!(again.dir, first.dir);

        for i in 0..KEEP + 2 {
            // 每次长度都不同，避免同一毫秒内写入时被当成没变
            put_profile(&game, "abc.json", "x".repeat(i + 2).as_bytes());
            backup_profiles(&paths, "main", &game, "循环").await.unwrap().unwrap();
        }
        let kept = existing(&backup_root(&paths, "main")).await;
        assert_eq!(kept.len(), KEEP);
        let newest = std::fs::read(kept[0].join("abc.json")).unwrap();
        assert_eq!(newest, "x".repeat(KEEP + 3).as_bytes());

        let _ = std::fs::remove_dir_all(&paths.app_dir);
    }

    #[tokio::test]
    async fn restore_brings_back_files_and_keeps_a_safety_copy() {
        let (paths, game) = env();
        put_profile(&game, "abc.json", b"old");
        let first = backup_profiles(&paths, "main", &game, "装 A 前").await.unwrap().unwrap();
        let id = first.dir.file_name().unwrap().to_string_lossy().to_string();
        put_profile(&game, "abc.json", b"broken");
        put_profile(&game, "new.json", b"later");

        assert!(restore(&paths, "main", &game, "..").await.is_err());
        assert!(restore(&paths, "main", &game, r"..\x").await.is_err());

        let done = restore(&paths, "main", &game, &id).await.unwrap();
        assert_eq!(done["restored"], 1);
        assert_eq!(done["kept"], json!(["new.json"]));
        let profiles = game.join(r"SPT\user\profiles");
        assert_eq!(std::fs::read(profiles.join("abc.json")).unwrap(), b"old");
        assert_eq!(std::fs::read(profiles.join("new.json")).unwrap(), b"later");
        let safety = PathBuf::from(done["safety"].as_str().unwrap());
        assert_eq!(std::fs::read(safety.join("abc.json")).unwrap(), b"broken");
        assert!(!profiles.read_dir().unwrap().any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".restoring")));
        assert_eq!(list(&paths, "main").await.len(), 2);

        let _ = std::fs::remove_dir_all(&paths.app_dir);
    }

    #[test]
    fn only_plain_names_are_accepted() {
        assert!(plain_name("20261221-101010-123"));
        for bad in ["", ".", "..", r"a\b", "a/b", "C:x"] {
            assert!(!plain_name(bad), "{bad}");
        }
    }

    #[tokio::test]
    async fn no_server_means_no_backup() {
        let root = std::env::temp_dir().join(format!("spt-profbak-ns-{}", crate::util::uid()));
        std::fs::create_dir_all(root.join(r"game\BepInEx")).unwrap();
        let paths = Paths::new(root.clone(), root.join("data"));
        assert!(backup_profiles(&paths, "headless", &root.join("game"), "测试").await.unwrap().is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
