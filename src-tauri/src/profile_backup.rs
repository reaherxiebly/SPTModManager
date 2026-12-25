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
use tokio::sync::Mutex;

/// 每个端保留的备份份数
pub const KEEP: usize = 10;
/// 自动同步前的备份单独算，每次玩完都会有，不能把别的备份挤掉
pub const AUTO: &str = "自动同步前";
const KEEP_AUTO: usize = 3;
pub const META: &str = "backup.json";
const SERVER_EXE: &str = "SPT.Server.exe";

/// 备份和恢复不能交错：备份不会拍到恢复了一半的档案，清理旧备份也不会删掉正在恢复的那份
static LOCK: Mutex<()> = Mutex::const_new(());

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

/// 档案文件（名称、大小、修改时间），按名称排序。目录不存在算没有档案；
/// 其他读取失败要报错，不能当成没有档案，否则会漏掉备份。
async fn list_profiles(dir: &Path) -> AppResult<Vec<(String, u64, i64)>> {
    let failed = |e: std::io::Error| AppError::new(format!("读取档案目录失败: {e}"));
    let mut out = Vec::new();
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(failed(e)),
    };
    while let Some(entry) = entries.next_entry().await.map_err(failed)? {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.to_lowercase().ends_with(".json") {
            continue;
        }
        let meta = entry.metadata().await.map_err(failed)?;
        if !meta.is_file() {
            continue;
        }
        out.push((name, meta.len(), crate::install_tx::mtime_ms(&meta)));
    }
    out.sort();
    Ok(out)
}

/// 备份目录里这些档案是否都在、大小也对（备份可能被手动删改过）
fn holds_all(dir: &Path, files: &[(String, u64, i64)]) -> bool {
    files.iter().all(|(name, len, _)| dir.join(name).metadata().is_ok_and(|m| m.is_file() && m.len() == *len))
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
    let _guard = LOCK.lock().await;
    backup_inner(paths, project_id, game_root, reason, None).await
}

/// 调用前须持有 [`LOCK`]。`protect`：清理旧备份时不删这一份（恢复时用，免得要恢复的那份被当成最旧的删掉）
async fn backup_inner(
    paths: &Paths,
    project_id: &str,
    game_root: &Path,
    reason: &str,
    protect: Option<&Path>,
) -> AppResult<Option<Snapshot>> {
    let Some(source) = profiles_dir(game_root) else { return Ok(None) };
    let files = list_profiles(&source).await?;
    if files.is_empty() {
        return Ok(None);
    }
    let sig = signature(&files);
    let root = backup_root(paths, project_id);
    let backups = existing(&root).await;
    let auto = reason == AUTO;
    let mut group = Vec::new();
    for (i, dir) in backups.into_iter().enumerate() {
        let meta = crate::util::read_json_safe(dir.join(META)).await.unwrap_or_default();
        let same = meta.get("reason").and_then(Value::as_str) == Some(AUTO);
        // 自动同步前的那几份很快会被换掉，别的操作不能指望它
        if i == 0 && (auto || !same) && meta.get("signature").and_then(Value::as_str) == Some(sig.as_str()) && holds_all(&dir, &files) {
            return Ok(Some(Snapshot { dir, count: files.len(), reused: true }));
        }
        if same == auto {
            group.push(dir);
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
    for old in group.iter().skip(if auto { KEEP_AUTO } else { KEEP }.saturating_sub(1)) {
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
            "names": meta.get("files").cloned().unwrap_or(json!([])),
        }));
    }
    out
}

fn is_bot(file: &Path) -> bool {
    std::fs::read(file).is_ok_and(|b| {
        serde_json::from_slice(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)).is_ok_and(|v| crate::save_owner::is_headless(&v))
    })
}

/// 备份目录名或档案文件名只能是单纯的名字，不能带路径
pub fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && Path::new(name).file_name().is_some_and(|n| n == name)
}

/// 服务端 exe 的完整路径（`win_key` 写法），目录里没有服务端时为空
fn server_keys(game_root: &Path) -> Vec<String> {
    let Some(base) = server_exe_base(game_root) else { return Vec::new() };
    let exe = game_root.join(base).join(SERVER_EXE);
    vec![crate::util::win_key(&exe.to_string_lossy()), crate::util::win_key(&crate::util::real_path(&exe).to_string_lossy())]
}

/// 这些目录里有没有服务端在运行。看不出来时当作在运行。
pub async fn any_running(roots: &[PathBuf]) -> bool {
    match scan().await {
        Ok(scan) => check_stopped(&scan, &roots.iter().flat_map(|r| server_keys(r)).collect::<Vec<_>>()).is_err(),
        Err(_) => true,
    }
}

/// 确认这些目录的服务端都没在运行，无法确认时报错
pub async fn ensure_stopped(roots: &[PathBuf]) -> AppResult<()> {
    wait_stopped(roots.iter().flat_map(|r| server_keys(r)).collect()).await
}

/// 确认这个端的服务端没在运行（按服务端 exe 的完整路径判断），无法确认时也报错。
async fn ensure_server_stopped(game_root: &Path) -> AppResult<()> {
    wait_stopped(server_keys(game_root)).await
}

async fn wait_stopped(keys: Vec<String>) -> AppResult<()> {
    if keys.is_empty() {
        return Ok(());
    }
    // 进程刚启动或正在退出的一瞬间读不出路径（刚点完「停止」就会碰上），过一会儿再看，一直读不出才拒绝
    for _ in 0..UNSURE_RETRIES {
        match scan().await {
            Ok(scan) if unsure(&scan) => tokio::time::sleep(UNSURE_WAIT).await,
            result => return check_stopped(&result?, &keys),
        }
    }
    check_stopped(&scan().await?, &keys)
}

const UNSURE_RETRIES: usize = 8;
const UNSURE_WAIT: std::time::Duration = std::time::Duration::from_millis(250);

async fn scan() -> AppResult<crate::procs::Scan> {
    match tokio::task::spawn_blocking(crate::procs::scan_processes).await {
        Ok(Ok(scan)) => Ok(scan),
        // 宁可让用户重试，也不在不确定时覆盖档案
        _ => Err(AppError::new("读不到进程列表，无法确认服务端已关闭，没有改动存档")),
    }
}

/// 有服务端在运行，但看不出属于哪个目录
fn unsure(scan: &crate::procs::Scan) -> bool {
    scan.unreadable.iter().any(|name| name.eq_ignore_ascii_case(SERVER_EXE))
}

/// `keys`：服务端 exe 的完整路径（`win_key` 写法）
fn check_stopped(scan: &crate::procs::Scan, keys: &[String]) -> AppResult<()> {
    if scan.rows.iter().any(|row| keys.contains(&crate::util::win_key(&row.exe))) {
        return Err(AppError::new("服务端正在运行，请先关闭服务端再改动存档"));
    }
    if unsure(scan) {
        return Err(AppError::new(
            "有一个 SPT.Server.exe 正在运行，但没有权限查看它属于哪个目录，请先关闭它再改动存档",
        ));
    }
    Ok(())
}

/// 用一份备份覆盖当前档案。要求服务端已关闭；覆盖前先把当前档案备份一份。
/// 备份里没有、但现在有的档案文件保持不动。`only`：只恢复这一个档案文件，空的时候恢复全部。
pub async fn restore(paths: &Paths, project_id: &str, game_root: &Path, id: &str, only: &str) -> AppResult<Value> {
    if !plain_name(id) {
        return Err(AppError::new("备份名称不对"));
    }
    let Some(target) = profiles_dir(game_root) else {
        return Err(AppError::new("这个端没有服务端，没有档案可以恢复"));
    };
    let _guard = LOCK.lock().await;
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
        .filter(|name| only.is_empty() || name.eq_ignore_ascii_case(only))
        .map(str::to_string)
        .collect();
    if files.is_empty() || files.iter().any(|name| !dir.join(name).is_file()) {
        return Err(AppError::new("这份备份不完整，没有恢复"));
    }
    // Headless 的存档只供联机时计算 AI，换掉它 Headless 就登录不了，恢复时跳过
    let (bots, files): (Vec<String>, Vec<String>) = files.into_iter().partition(|name| is_bot(&target.join(name)));
    if files.is_empty() {
        return Err(AppError::new("这是 Headless 的存档，只能查看，不能恢复"));
    }
    ensure_server_stopped(game_root).await?;
    let safety = backup_inner(paths, project_id, game_root, "恢复备份前的档案", Some(&dir))
        .await
        .map_err(|err| AppError::new(format!("先备份当前档案时失败，没有恢复：{}", err.error)))?;

    // 备份可能花了一些时间，覆盖前再确认一次服务端没有在这期间启动
    ensure_server_stopped(game_root).await?;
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
                "恢复 {name} 失败：{err}。已恢复 {} 个文件{}",
                restored.len(),
                safety.as_ref().map(|s| format!("，恢复前的档案在 {}", s.dir.display())).unwrap_or_default()
            )));
        }
        restored.push(name.clone());
    }
    // 档案已经恢复完，这里读不到目录也不算失败
    let kept: Vec<String> = list_profiles(&target)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|(name, _, _)| name)
        .filter(|name| !files.iter().chain(&bots).any(|f| f.eq_ignore_ascii_case(name)))
        .collect();
    Ok(json!({
        "restored": restored.len(),
        "kept": kept,
        "bots": bots.len(),
        "safety": safety.map(|s| s.dir.to_string_lossy().to_string()),
    }))
}

/// 删除一个档案文件。要求服务端已关闭；`expected` 见 [`replace`]。调用前要先另存一份。
pub async fn remove(game_root: &Path, name: &str, expected: (u64, i64)) -> AppResult<()> {
    let file = match profiles_dir(game_root) {
        Some(dir) if plain_name(name) => dir.join(name),
        _ => return Err(AppError::new("档案文件名不对")),
    };
    let _guard = LOCK.lock().await;
    ensure_server_stopped(game_root).await?;
    let now = tokio::fs::metadata(&file).await.ok().map(|m| (m.len(), crate::install_tx::mtime_ms(&m)));
    if now != Some(expected) {
        return Err(AppError::new("档案刚刚被别的程序改过，没有删除。请刷新后再试"));
    }
    // 文件本身是链接时，这里删的是链接
    tokio::fs::remove_file(&file).await.map_err(|e| AppError::new(format!("删除档案失败：{e}")))
}

/// 写入一个改好的档案。要求服务端已关闭；写之前先备份。`reason` 为空时不备份，调用的地方已经另外留好了。
/// `expected`：读取时原文件的（大小, 修改时间），期间被别的程序改过就不写；目标原来没有这个文件时为 `None`。
/// 返回写之前的备份（没有可备份的档案时为 `None`）。
pub async fn replace(
    paths: &Paths,
    project_id: &str,
    game_root: &Path,
    name: &str,
    expected: Option<(u64, i64)>,
    data: &[u8],
    reason: &str,
) -> AppResult<Option<Snapshot>> {
    if !plain_name(name) || !name.to_lowercase().ends_with(".json") {
        return Err(AppError::new("档案文件名不对"));
    }
    let Some(target) = profiles_dir(game_root) else {
        return Err(AppError::new("这个目录没有服务端，放不了档案"));
    };
    let _guard = LOCK.lock().await;
    ensure_server_stopped(game_root).await?;
    let safety = match reason {
        "" => None,
        _ => backup_inner(paths, project_id, game_root, reason, None)
            .await
            .map_err(|err| AppError::new(format!("先备份当前档案时失败，没有改动：{}", err.error)))?,
    };
    ensure_server_stopped(game_root).await?;
    // 文件本身是链接时改它指向的那个，不把链接换成普通文件
    let link = target.join(name);
    let file = if tokio::fs::symlink_metadata(&link).await.is_ok_and(|m| m.is_symlink()) { crate::util::real_path(&link) } else { link };
    let now = tokio::fs::metadata(&file).await.ok().map(|m| (m.len(), crate::install_tx::mtime_ms(&m)));
    if now != expected {
        return Err(AppError::new("档案刚刚被别的程序改过，没有写入。请重新检查后再试"));
    }
    tokio::fs::create_dir_all(&target).await.map_err(|e| AppError::new(format!("建立档案目录失败: {e}")))?;
    // 先写成临时文件再改名替换，中途失败不会留下写了一半的档案
    let temp = file.with_file_name(format!(".{name}.saving"));
    let step = async {
        let mut out = tokio::fs::File::create(&temp).await?;
        tokio::io::AsyncWriteExt::write_all(&mut out, data).await?;
        // 先落到磁盘上再换掉原来的，断电不会剩下一个空文件
        out.sync_all().await?;
        drop(out);
        tokio::fs::rename(&temp, &file).await
    }
    .await;
    if let Err(err) = step {
        let _ = tokio::fs::remove_file(&temp).await;
        return Err(AppError::new(format!("写入档案失败，原来的档案没有变：{err}")));
    }
    Ok(safety)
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

        assert!(restore(&paths, "main", &game, "..", "").await.is_err());
        assert!(restore(&paths, "main", &game, r"..\x", "").await.is_err());

        let done = restore(&paths, "main", &game, &id, "").await.unwrap();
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

    const FAKE_SERVER: &str = "SPT_TEST_FAKE_SERVER";

    /// 不是真正的用例：下面的测试把测试程序自身复制成 `SPT.Server.exe`，只运行这一项来充当服务端。
    #[test]
    fn fake_server_process() {
        if std::env::var_os(FAKE_SERVER).is_some() {
            std::thread::sleep(std::time::Duration::from_secs(120));
        }
    }

    #[tokio::test]
    async fn restore_is_refused_while_the_server_runs_and_works_after_it_stops() {
        let (paths, game) = env();
        let server = game.join(r"SPT\SPT.Server.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &server).unwrap();
        put_profile(&game, "abc.json", b"old");
        let first = backup_profiles(&paths, "main", &game, "装 A 前").await.unwrap().unwrap();
        let id = first.dir.file_name().unwrap().to_string_lossy().to_string();
        put_profile(&game, "abc.json", b"current");
        let profile = game.join(r"SPT\user\profiles\abc.json");

        let mut child = std::process::Command::new(&server)
            .args(["--exact", "profile_backup::tests::fake_server_process"])
            .env(FAKE_SERVER, "1")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let refused = restore(&paths, "main", &game, &id, "").await;
        let untouched = std::fs::read(&profile).unwrap();
        let backups = list(&paths, "main").await.len();
        // 先结束子进程再断言，断言失败时不会留下它
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(refused.unwrap_err().error.contains("服务端正在运行"));
        assert_eq!(untouched, b"current", "拒绝恢复时不能动当前档案");
        assert_eq!(backups, 1, "拒绝恢复时不另建备份");

        let done = restore(&paths, "main", &game, &id, "").await.unwrap();
        assert_eq!(std::fs::read(&profile).unwrap(), b"old");
        let safety = PathBuf::from(done["safety"].as_str().unwrap());
        assert_eq!(std::fs::read(safety.join("abc.json")).unwrap(), b"current");

        let _ = std::fs::remove_dir_all(&paths.app_dir);
    }

    #[test]
    fn a_server_that_cannot_be_identified_counts_as_running() {
        let keys = [crate::util::win_key(r"C:\game\SPT\SPT.Server.exe")];
        let unreadable = |name: &str| crate::procs::Scan { rows: Vec::new(), unreadable: vec![name.to_string()] };
        assert!(check_stopped(&crate::procs::Scan::default(), &keys).is_ok());
        assert!(check_stopped(&unreadable("spt.server.exe"), &keys).is_err());
        assert!(check_stopped(&unreadable("EscapeFromTarkov.exe"), &keys).is_ok());
    }

    #[tokio::test]
    async fn restoring_the_oldest_backup_does_not_prune_it() {
        let (paths, game) = env();
        for i in 0..KEEP {
            put_profile(&game, "abc.json", "x".repeat(i + 1).as_bytes());
            backup_profiles(&paths, "main", &game, "循环").await.unwrap().unwrap();
        }
        put_profile(&game, "abc.json", b"current-profile");
        let oldest = existing(&backup_root(&paths, "main")).await.pop().unwrap();
        let id = oldest.file_name().unwrap().to_string_lossy().to_string();

        restore(&paths, "main", &game, &id, "").await.unwrap();
        assert_eq!(std::fs::read(game.join(r"SPT\user\profiles\abc.json")).unwrap(), b"x");
        assert!(oldest.join("abc.json").is_file(), "正在恢复的备份不能被清理");

        let _ = std::fs::remove_dir_all(&paths.app_dir);
    }

    #[tokio::test]
    async fn restoring_leaves_the_headless_save_alone() {
        let (paths, game) = env();
        let bot = |v: i64| json!({ "v": v, "characters": { "pmc": { "Info": { "MemberCategory": 128 } } } }).to_string();
        put_profile(&game, "abc.json", b"{\"v\":1}");
        put_profile(&game, "bot.json", bot(1).as_bytes());
        let first = backup_profiles(&paths, "main", &game, "装 A 前").await.unwrap().unwrap();
        let id = first.dir.file_name().unwrap().to_string_lossy().to_string();
        put_profile(&game, "abc.json", b"{\"v\":22}");
        put_profile(&game, "bot.json", bot(22).as_bytes());
        assert!(restore(&paths, "main", &game, &id, "bot.json").await.unwrap_err().error.contains("Headless"));
        let done = restore(&paths, "main", &game, &id, "").await.unwrap();
        assert_eq!((done["restored"].as_i64(), done["bots"].as_i64(), done["kept"].clone()), (Some(1), Some(1), json!([])));
        let read = |n: &str| std::fs::read_to_string(game.join(r"SPT\user\profiles").join(n)).unwrap();
        assert_eq!((read("abc.json"), read("bot.json")), ("{\"v\":1}".to_string(), bot(22)));

        let now = std::fs::metadata(game.join(r"SPT\user\profiles\abc.json")).map(|m| (m.len(), crate::install_tx::mtime_ms(&m))).unwrap();
        assert!(remove(&game, "abc.json", (now.0 + 1, now.1)).await.is_err(), "文件变过就不删");
        assert!(remove(&game, r"..\abc.json", now).await.is_err());
        remove(&game, "abc.json", now).await.unwrap();
        assert!(!game.join(r"SPT\user\profiles\abc.json").exists());
        let _ = std::fs::remove_dir_all(&paths.app_dir);
    }

    #[tokio::test]
    async fn a_damaged_backup_is_not_reused_or_restored() {
        let (paths, game) = env();
        put_profile(&game, "abc.json", b"data");
        let first = backup_profiles(&paths, "main", &game, "装 A 前").await.unwrap().unwrap();
        let id = first.dir.file_name().unwrap().to_string_lossy().to_string();
        std::fs::remove_file(first.dir.join("abc.json")).unwrap();

        assert!(restore(&paths, "main", &game, &id, "").await.is_err());
        let again = backup_profiles(&paths, "main", &game, "装 B 前").await.unwrap().unwrap();
        assert!(!again.reused, "上一份缺文件时要重新备份");
        assert_eq!(std::fs::read(again.dir.join("abc.json")).unwrap(), b"data");

        let _ = std::fs::remove_dir_all(&paths.app_dir);
    }

    #[tokio::test]
    async fn an_unreadable_profile_folder_is_an_error_not_empty() {
        let (paths, game) = env();
        // 用同名文件代替目录，读取会失败，但不是「不存在」
        let profiles = game.join(r"SPT\user\profiles");
        std::fs::remove_dir(&profiles).unwrap();
        std::fs::write(&profiles, b"").unwrap();
        assert!(backup_profiles(&paths, "main", &game, "测试").await.is_err());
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

    /// 自动同步每次玩完都会备份一次，不能把手动备份、装模组前的备份挤掉
    #[tokio::test]
    async fn automatic_backups_rotate_on_their_own() {
        let (paths, game) = env();
        let save = game.join(r"SPT\user\profiles\a.json");
        std::fs::write(&save, "0").unwrap();
        backup_profiles(&paths, "main", &game, "手动备份").await.unwrap();
        for i in 1..=6 {
            std::fs::write(&save, "x".repeat(i + 1)).unwrap();
            backup_profiles(&paths, "main", &game, AUTO).await.unwrap();
        }
        let reasons = |l: &[Value]| l.iter().map(|b| b["reason"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(reasons(&list(&paths, "main").await), [AUTO, AUTO, AUTO, "手动备份"]);
        // 内容没变也要另外留一份：自动同步前的很快会被换掉
        let kept = backup_profiles(&paths, "main", &game, "安装模组前").await.unwrap().unwrap();
        assert!(!kept.reused && backup_profiles(&paths, "main", &game, AUTO).await.unwrap().unwrap().reused);
        let _ = std::fs::remove_dir_all(game.parent().unwrap());
    }
}
