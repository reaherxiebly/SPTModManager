//! 模组安装事务：改动游戏目录前先备份，失败时还原，中途退出的安装在下次启动时还原。
//!
//! 每次安装占一个目录 `<数据目录>\transactions\<编号>\`，里面是 `journal.json` 和 `backup\`。
//! 日志在改动游戏目录之前一次写完（先写临时文件再改名），所以任何时刻都能判断该怎么办：
//! - 没有日志：还没开始改动，直接删掉事务目录；
//! - `applying`：按日志还原；
//! - `committed`：安装已经完成，只剩清理备份。

use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{
    copy_file_retry_dxgi, file_identity, is_link, is_under, normalize_path, prune_empty_dirs,
    relative_string, remove_empty_parents_up_to, remove_link, rmrf, same_location, uid, win_key,
    write_json_atomic,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::{Mutex, MutexGuard, OnceCell};

/// 安装与恢复共用一把锁：两次安装不会交错，恢复也不会把正在进行的安装当成中断的安装。
static INSTALL_LOCK: Mutex<()> = Mutex::const_new(());

pub async fn lock() -> MutexGuard<'static, ()> {
    INSTALL_LOCK.lock().await
}

const JOURNAL_FILE: &str = "journal.json";
const BACKUP_DIR: &str = "backup";
/// FAT / exFAT 的时间精度是 2 秒
const MTIME_TOLERANCE_MS: i64 = 2_000;

// ---------------------------------------------------------------- 日志

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum TxState {
    Applying,
    Committed,
}

/// 文件的大小与修改时间，用来判断中断之后有没有被别的程序动过。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Stamp {
    size: u64,
    mtime: i64,
}

impl Stamp {
    fn of(meta: &std::fs::Metadata) -> Self {
        Self { size: meta.len(), mtime: mtime_ms(meta) }
    }

    fn same(&self, other: &Stamp) -> bool {
        self.size == other.size && (self.mtime - other.mtime).abs() <= MTIME_TOLERANCE_MS
    }
}

pub fn mtime_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 一个路径在安装前的样子。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Before {
    /// 原来没有这个文件
    Missing,
    /// 原文件已存到 `backup\<file>`
    Saved {
        file: String,
        stamp: Stamp,
        id: Option<(u32, u64)>,
        /// 备份是复制出来的（跨磁盘）而原文件又是硬链接时，记下另一个硬链接的位置，还原时重新链接
        sibling: Option<PathBuf>,
    },
    /// 原来是文件符号链接：链接本身改名放在同目录，不碰它指向的文件
    Moved { to: PathBuf },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Step {
    path: PathBuf,
    before: Before,
    /// 写入后应有的样子；None 表示这一步是删除，或写入的是管理器自己的清单
    after: Option<Stamp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Journal {
    state: TxState,
    project_name: String,
    mod_name: String,
    root: PathBuf,
    started_at: String,
    /// 本次要新建的目录（上级在前）
    created_dirs: Vec<PathBuf>,
    /// 清理旧文件后可能因为变空而删掉的目录，还原时补回来
    removable_dirs: Vec<PathBuf>,
    steps: Vec<Step>,
}

async fn write_journal(dir: &Path, journal: &Journal) -> AppResult<()> {
    use tokio::io::AsyncWriteExt;
    let temp = dir.join(format!("{JOURNAL_FILE}.tmp"));
    let mut file = tokio::fs::File::create(&temp).await?;
    file.write_all(&serde_json::to_vec(journal)?).await?;
    file.sync_all().await?;
    drop(file);
    tokio::fs::rename(&temp, dir.join(JOURNAL_FILE)).await?;
    Ok(())
}

// ---------------------------------------------------------------- 安装

/// 一次安装要做的全部改动。路径都是绝对路径。
#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub project_name: String,
    pub mod_name: String,
    pub root: PathBuf,
    /// （来源文件，目标文件），目标不重复
    pub copies: Vec<(PathBuf, PathBuf)>,
    /// 压缩包里的目录（含空目录）
    pub dirs: Vec<PathBuf>,
    /// 升级后不再需要的旧文件
    pub removals: Vec<PathBuf>,
    /// 旧版独有的模组文件夹：清理后把里面的空目录一并删掉
    pub prune: Vec<PathBuf>,
    pub manifest: PathBuf,
    pub old_manifests: Vec<PathBuf>,
}

#[derive(Debug)]
pub struct InstallTx {
    dir: PathBuf,
    plan: Plan,
    journal: Journal,
    /// 没能备份、因此不会去删的旧文件
    unsaved: Vec<PathBuf>,
    removal_start: usize,
    manifest_start: usize,
}

impl InstallTx {
    /// 检查目标、备份将被改动的文件并写好日志。失败时没有改动过游戏目录。
    pub async fn begin(paths: &Paths, plan: Plan) -> AppResult<Self> {
        resolve_pending(paths, &plan.root).await?;
        check_space(&plan)?;
        let dir = paths.transaction_root.join(uid());
        tokio::fs::create_dir_all(dir.join(BACKUP_DIR)).await?;
        match Self::prepare(&dir, plan).await {
            Ok(tx) => Ok(tx),
            Err(err) => {
                rmrf(&dir).await;
                Err(err)
            }
        }
    }

    async fn prepare(dir: &Path, plan: Plan) -> AppResult<Self> {
        let mut steps = Vec::new();
        let mut created = NewDirs::default();
        for path in &plan.dirs {
            created.add(path)?;
        }
        for (src, dst) in &plan.copies {
            if let Some(parent) = dst.parent() {
                created.add(parent)?;
            }
            let before = save_before(dir, steps.len(), dst).await?;
            if matches!(before, Before::Saved { .. }) {
                ensure_replaceable(dst).await?;
            }
            let after = Stamp::of(&std::fs::metadata(src)?);
            steps.push(Step { path: dst.clone(), before, after: Some(after) });
        }
        let removal_start = steps.len();
        let mut unsaved = Vec::new();
        for path in &plan.removals {
            // 旧文件备份不了就留着，不影响安装新版本
            match save_before(dir, steps.len(), path).await {
                Ok(Before::Missing) => {}
                Ok(before) => steps.push(Step { path: path.clone(), before, after: None }),
                Err(_) => unsaved.push(path.clone()),
            }
        }
        let manifest_start = steps.len();
        for path in &plan.old_manifests {
            let before = save_before(dir, steps.len(), path).await?;
            steps.push(Step { path: path.clone(), before, after: None });
        }
        steps.push(Step { path: plan.manifest.clone(), before: Before::Missing, after: None });

        let journal = Journal {
            state: TxState::Applying,
            project_name: plan.project_name.clone(),
            mod_name: plan.mod_name.clone(),
            root: normalize_path(&plan.root),
            started_at: crate::util::now_iso(),
            created_dirs: created.list,
            removable_dirs: removable_dirs(&plan),
            steps,
        };
        write_journal(dir, &journal).await?;
        crate::applog::info(
            "install_tx",
            format!("开始安装事务: {} → {} ({} 步)", journal.mod_name, journal.project_name, journal.steps.len()),
        );
        Ok(Self { dir: dir.to_path_buf(), plan, journal, unsaved, removal_start, manifest_start })
    }

    /// 写入新版本的全部文件。
    pub async fn copy_files(&self) -> AppResult<()> {
        self.copy_first(self.plan.copies.len()).await
    }

    async fn copy_first(&self, count: usize) -> AppResult<()> {
        for path in &self.journal.created_dirs {
            tokio::fs::create_dir_all(path).await?;
        }
        for (step, (src, dst)) in self.journal.steps.iter().zip(&self.plan.copies).take(count) {
            // 先拿掉原文件再写：原文件可能与另一端共享硬链接，也可能就是备份所指的那份数据，不能原地覆盖
            take_away(step).await?;
            copy_file_retry_dxgi(src, dst).await?;
        }
        Ok(())
    }

    /// 删除旧版遗留的文件，返回没能删掉的（通常是正被占用）；这些文件不影响安装结果。
    pub async fn remove_stale(&self) -> Vec<PathBuf> {
        let mut kept = self.unsaved.clone();
        for step in &self.journal.steps[self.removal_start..self.manifest_start] {
            if take_away(step).await.is_err() {
                kept.push(step.path.clone());
                continue;
            }
            remove_empty_parents_up_to(&step.path, &self.plan.root).await;
        }
        for dir in &self.plan.prune {
            prune_empty_dirs(dir).await;
        }
        // 新版自带的空目录如果刚好被当成空目录删了，补回来
        for dir in &self.plan.dirs {
            let _ = tokio::fs::create_dir_all(dir).await;
        }
        kept
    }

    /// 写入新清单并删除被它取代的旧清单。
    pub async fn write_manifest(&self, value: &Value) -> AppResult<()> {
        write_json_atomic(&self.plan.manifest, value)
            .await
            .map_err(|err| AppError::new(format!("写入安装清单失败: {}", err.error)))?;
        for step in &self.journal.steps[self.manifest_start..] {
            if step.path != self.plan.manifest {
                take_away(step).await?;
            }
        }
        Ok(())
    }

    /// 标记完成并清理备份。标记写不进去时返回错误，由调用方回滚。
    pub async fn commit(&mut self) -> AppResult<()> {
        self.journal.state = TxState::Committed;
        if let Err(err) = write_journal(&self.dir, &self.journal).await {
            self.journal.state = TxState::Applying;
            return Err(err);
        }
        finish(&self.dir, &self.journal).await;
        crate::applog::info(
            "install_tx",
            format!("提交安装事务: {} → {}", self.journal.mod_name, self.journal.project_name),
        );
        Ok(())
    }

    /// 还原到安装前。返回没能还原的文件；这时保留备份，下次安装或启动时再试。
    pub async fn rollback(&self) -> Vec<String> {
        let problems = undo(&self.dir, &self.journal, None).await;
        if problems.is_empty() {
            rmrf(&self.dir).await;
            crate::applog::warn(
                "install_tx",
                format!("已回滚安装事务: {} → {}", self.journal.mod_name, self.journal.project_name),
            );
        } else {
            crate::applog::error(
                "install_tx",
                format!(
                    "回滚安装事务 {} → {} 时有 {} 个文件未还原: {}",
                    self.journal.mod_name,
                    self.journal.project_name,
                    problems.len(),
                    brief(&problems)
                ),
            );
        }
        problems
    }
}

/// 收集需要新建的目录，并确认路径上没有同名文件挡着。
#[derive(Default)]
struct NewDirs {
    list: Vec<PathBuf>,
    seen: HashSet<String>,
}

impl NewDirs {
    fn add(&mut self, dir: &Path) -> AppResult<()> {
        let mut missing = Vec::new();
        let mut cur = Some(dir);
        while let Some(path) = cur {
            if self.seen.contains(&win_key(&path.to_string_lossy())) {
                break;
            }
            match std::fs::metadata(path) {
                Ok(meta) if meta.is_dir() => break,
                Ok(_) => {
                    return Err(AppError::new(format!("{} 是文件，无法在这里创建同名文件夹", path.display())))
                }
                Err(_) if is_link(path) => {
                    return Err(AppError::new(format!("{} 是已失效的链接，请先修复或删除", path.display())))
                }
                Err(_) => missing.push(path.to_path_buf()),
            }
            cur = path.parent();
        }
        for path in missing.into_iter().rev() {
            self.seen.insert(win_key(&path.to_string_lossy()));
            self.list.push(path);
        }
        Ok(())
    }
}

/// 清理旧文件后可能变空的目录：旧文件在游戏目录内的各级上级，以及旧模组文件夹里的全部子目录。
fn removable_dirs(plan: &Plan) -> Vec<PathBuf> {
    let root = normalize_path(&plan.root);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut push = |path: &Path| {
        if seen.insert(win_key(&path.to_string_lossy())) {
            out.push(path.to_path_buf());
        }
    };
    for file in &plan.removals {
        let mut cur = file.parent();
        while let Some(dir) = cur.filter(|d| is_under(&root, d)) {
            push(dir);
            cur = dir.parent();
        }
    }
    for top in &plan.prune {
        for entry in walkdir::WalkDir::new(top).follow_links(false).into_iter().flatten() {
            if entry.file_type().is_dir() {
                push(entry.path());
            }
        }
    }
    out
}

/// 备份一个即将被覆盖或删除的文件。
async fn save_before(tx_dir: &Path, index: usize, path: &Path) -> AppResult<Before> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Before::Missing),
        Err(err) => return Err(AppError::new(format!("无法读取 {}: {err}", path.display()))),
    };
    if std::fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false) {
        return Err(AppError::new(format!("{} 是文件夹，无法写入同名文件", path.display())));
    }
    if meta.file_type().is_symlink() {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let tag = tx_dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        return Ok(Before::Moved { to: path.with_file_name(format!("{name}.sptmm-{tag}")) });
    }
    save_file(tx_dir, index, path, &meta, true).await
}

/// 同一磁盘用硬链接做备份：不占空间，还原后仍是原来那个文件（修改时间、与另一端的硬链接关系都不变）；
/// 跨磁盘时改为复制。
async fn save_file(
    tx_dir: &Path,
    index: usize,
    path: &Path,
    meta: &std::fs::Metadata,
    allow_link: bool,
) -> AppResult<Before> {
    let file = format!("{index:05}");
    let backup = tx_dir.join(BACKUP_DIR).join(&file);
    let identity = file_identity(path);
    let mut sibling = None;
    if !(allow_link && std::fs::hard_link(path, &backup).is_ok()) {
        tokio::fs::copy(path, &backup)
            .await
            .map_err(|err| AppError::new(format!("备份 {} 失败: {err}", path.display())))?;
        if let Some((id, links)) = identity.filter(|(_, links)| *links > 1) {
            debug_assert!(links > 1);
            sibling = crate::util::hard_link_names(path).into_iter().find(|other| {
                !same_location(other, path) && file_identity(other).is_some_and(|(o, _)| o == id)
            });
        }
    }
    Ok(Before::Saved { file, stamp: Stamp::of(meta), id: identity.map(|(id, _)| id), sibling })
}

/// 覆盖前确认文件没有被占用：游戏或服务端运行时，已加载的 DLL 无法改写。
async fn ensure_replaceable(path: &Path) -> AppResult<()> {
    let readonly = std::fs::metadata(path).map(|m| m.permissions().readonly()).unwrap_or(false);
    if readonly {
        return Ok(()); // 只读文件不能用写方式试探，交给后面的删除步骤处理
    }
    let mut last = None;
    for attempt in 0..3u64 {
        match std::fs::OpenOptions::new().write(true).open(path) {
            Ok(_) => return Ok(()),
            Err(err) => last = Some(err),
        }
        tokio::time::sleep(Duration::from_millis(150 * (attempt + 1))).await;
    }
    Err(AppError::new(format!(
        "{} 正被占用，请先关闭游戏和服务端再安装（{}）",
        path.display(),
        last.map(|e| e.to_string()).unwrap_or_default()
    )))
}

/// 目标磁盘连净增的部分都放不下时，直接拒绝，不必写到一半再回滚。
fn check_space(plan: &Plan) -> AppResult<()> {
    let size = |path: &Path| std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let incoming: u64 = plan.copies.iter().map(|(src, _)| size(src)).sum();
    let replaced: u64 = plan.copies.iter().map(|(_, dst)| size(dst)).sum();
    let need = incoming.saturating_sub(replaced);
    match crate::installer::free_space(&plan.root) {
        Some(free) if free < need => Err(AppError::new(format!(
            "磁盘空间不足：安装需要 {}，{} 所在磁盘只剩 {}",
            crate::download::fmt_bytes(need),
            plan.root.display(),
            crate::download::fmt_bytes(free)
        ))),
        _ => Ok(()),
    }
}

/// 把原文件从原位置拿走（内容已在备份里；符号链接则改名）。
async fn take_away(step: &Step) -> AppResult<()> {
    match &step.before {
        Before::Missing => Ok(()),
        Before::Saved { .. } => force_remove(&step.path).await,
        Before::Moved { to } => Ok(tokio::fs::rename(&step.path, to).await?),
    }
}

/// 删除文件（符号链接只删链接本身）。安全软件可能短暂占用文件，稍等重试；只读属性会先去掉。
async fn force_remove(path: &Path) -> AppResult<()> {
    let mut last = None;
    for attempt in 0..4u64 {
        match std::fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => {
                if err.kind() == std::io::ErrorKind::PermissionDenied && !is_link(path) {
                    if let Ok(meta) = std::fs::metadata(path) {
                        let mut perm = meta.permissions();
                        if perm.readonly() {
                            #[allow(clippy::permissions_set_readonly_false)]
                            perm.set_readonly(false);
                            let _ = std::fs::set_permissions(path, perm);
                        }
                    }
                }
                last = Some(err);
            }
        }
        tokio::time::sleep(Duration::from_millis(100 * (attempt + 1))).await;
    }
    Err(AppError::new(format!(
        "无法替换或删除 {}，可能正被占用，请先关闭游戏和服务端（{}）",
        path.display(),
        last.map(|e| e.to_string()).unwrap_or_default()
    )))
}

// ---------------------------------------------------------------- 还原

/// 完成后的清理：删掉改名放在一旁的符号链接，再删掉事务目录。
async fn finish(dir: &Path, journal: &Journal) {
    for step in &journal.steps {
        if let Before::Moved { to } = &step.before {
            if is_link(to) {
                let _ = remove_link(to).await;
            }
        }
    }
    rmrf(dir).await;
}

/// 按日志还原，可重复执行。`preserve` 为中断后恢复时使用：中断之后又被改动过的文件先另存到那里。
async fn undo(dir: &Path, journal: &Journal, preserve: Option<&Path>) -> Vec<String> {
    let mut problems = Vec::new();
    let mut restore = Vec::new();
    // 先移走本次写入的文件，腾出空间（失败原因可能正是磁盘写满），再放回原文件
    for step in journal.steps.iter().rev() {
        match clear_current(journal, step, preserve).await {
            Ok(true) => restore.push(step),
            Ok(false) => {}
            Err(err) => problems.push(err.error),
        }
    }
    for path in &journal.removable_dirs {
        if !path.exists() {
            let _ = tokio::fs::create_dir_all(path).await;
        }
    }
    for step in restore {
        if let Err(err) = put_back(dir, step).await {
            problems.push(format!("{}（{}）", step.path.display(), err.error));
        }
    }
    for path in journal.created_dirs.iter().rev() {
        if !is_link(path) {
            let _ = tokio::fs::remove_dir(path).await; // 只删得掉空目录
        }
    }
    problems
}

/// 移走某个路径上现有的文件；返回是否需要放回原文件。
async fn clear_current(journal: &Journal, step: &Step, preserve: Option<&Path>) -> AppResult<bool> {
    let current = std::fs::symlink_metadata(&step.path).ok();
    match &step.before {
        // 链接还没改名，说明这一步没执行过
        Before::Moved { to } if std::fs::symlink_metadata(to).is_err() => return Ok(false),
        Before::Saved { stamp, id, .. } => {
            let same_file = match (id, file_identity(&step.path)) {
                (Some(a), Some((b, _))) => *a == b,
                _ => true,
            };
            if current.as_ref().is_some_and(|m| same_file && m.is_file() && stamp.same(&Stamp::of(m))) {
                return Ok(false); // 原文件还在原处
            }
        }
        _ => {}
    }
    if let Some(meta) = current {
        if let Some(keep_dir) = preserve {
            if changed_since(step, &meta) {
                let target = keep_dir.join(relative_string(&journal.root, &step.path).replace(':', "_"));
                if let Some(parent) = target.parent() {
                    tokio::fs::create_dir_all(parent).await?;
                }
                tokio::fs::copy(&step.path, &target).await?;
            }
        }
        force_remove(&step.path).await?;
    }
    Ok(!matches!(step.before, Before::Missing))
}

/// 现有文件既不是安装前的样子，也不是安装写入的样子：中断后被改动过，或是只写了一半。
fn changed_since(step: &Step, meta: &std::fs::Metadata) -> bool {
    let now = Stamp::of(meta);
    if let Before::Saved { stamp, .. } = &step.before {
        if stamp.same(&now) {
            return false;
        }
    }
    match &step.after {
        Some(after) => !after.same(&now),
        None => !matches!(step.before, Before::Missing),
    }
}

async fn put_back(dir: &Path, step: &Step) -> AppResult<()> {
    if let Some(parent) = step.path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    match &step.before {
        Before::Missing => Ok(()),
        Before::Moved { to } => Ok(tokio::fs::rename(to, &step.path).await?),
        Before::Saved { file, id, sibling, .. } => {
            let backup = dir.join(BACKUP_DIR).join(file);
            if let (Some(id), Some(other)) = (id, sibling) {
                let linked = file_identity(other).is_some_and(|(o, _)| o == *id)
                    && std::fs::hard_link(other, &step.path).is_ok();
                if linked {
                    return Ok(());
                }
            }
            if std::fs::hard_link(&backup, &step.path).is_ok() {
                return Ok(());
            }
            copy_file_retry_dxgi(&backup, &step.path).await
        }
    }
}

// ---------------------------------------------------------------- 中断后的恢复

#[derive(Debug, Clone, Serialize)]
pub struct Notice {
    pub level: &'static str,
    pub text: String,
}

/// 启动时的恢复结果。恢复只执行一次，界面取走提示后不再重复显示。
#[derive(Default)]
pub struct Recovery {
    done: OnceCell<()>,
    notices: std::sync::Mutex<Vec<Notice>>,
}

impl Recovery {
    pub async fn run(&self, paths: &Paths) {
        self.done
            .get_or_init(|| async {
                let mut found = recover_pending(paths).await;
                // 更新 SPT 要两端都写成才算数，剩下的一端在这里换回来
                found.extend(crate::spt_update::recover(paths).await);
                if let Ok(mut notices) = self.notices.lock() {
                    *notices = found;
                }
            })
            .await;
    }

    pub fn take(&self) -> Vec<Notice> {
        self.notices.lock().map(|mut n| std::mem::take(&mut *n)).unwrap_or_default()
    }
}

enum Outcome {
    /// 没有需要告诉用户的事
    Clean,
    /// 已还原；`Some` 为另存的、中断后又被改动过的文件所在目录
    Restored(Journal, Option<PathBuf>),
    /// 游戏目录现在不可用（例如移动硬盘没插）
    RootMissing(Journal),
    Failed(Journal, Vec<String>),
    Damaged,
}

/// 处理上次中途退出留下的安装。
pub async fn recover_pending(paths: &Paths) -> Vec<Notice> {
    let _guard = lock().await;
    let mut out = Vec::new();
    for dir in pending_dirs(paths).await {
        match recover_one(paths, &dir).await {
            Outcome::Clean => {}
            Outcome::Restored(journal, kept) => {
                let text = format!(
                    "上次安装「{}」到{}时中途退出，已恢复到安装前的状态，需要的话请重新安装。{}",
                    journal.mod_name,
                    journal.project_name,
                    kept.map(|p| format!("中断后有变动的文件另存在 {}", p.display())).unwrap_or_default()
                );
                crate::applog::warn("install_tx", &text);
                out.push(Notice { level: "warn", text });
            }
            Outcome::RootMissing(journal) => {
                let text = format!(
                    "上次安装「{}」时中途退出，但现在找不到目录 {}，还没有恢复。目录可用后重启管理器会自动恢复。",
                    journal.mod_name,
                    journal.root.display()
                );
                crate::applog::error("install_tx", &text);
                out.push(Notice { level: "err", text });
            }
            Outcome::Failed(journal, problems) => {
                let text = format!(
                    "上次安装「{}」到{}时中途退出，有 {} 个文件没能恢复：{}。请关闭游戏和服务端后重启管理器，会自动再试。",
                    journal.mod_name,
                    journal.project_name,
                    problems.len(),
                    brief(&problems)
                );
                crate::applog::error("install_tx", &text);
                out.push(Notice { level: "err", text });
            }
            Outcome::Damaged => {
                let text = format!("有一次中断的安装无法自动恢复（记录已损坏），被覆盖的原文件备份在 {}", dir.join(BACKUP_DIR).display());
                crate::applog::error("install_tx", &text);
                out.push(Notice { level: "err", text });
            }
        }
    }
    out
}

/// 同一游戏目录还有没处理完的中断安装时，先还原再开始新的安装。调用方须持有安装锁。
async fn resolve_pending(paths: &Paths, root: &Path) -> AppResult<()> {
    for dir in pending_dirs(paths).await {
        let Some(journal) = read_journal(&dir).await else { continue };
        if journal.state == TxState::Applying && !same_location(&journal.root, root) {
            continue;
        }
        if let Outcome::Failed(journal, problems) = recover_one(paths, &dir).await {
            return Err(AppError::new(format!(
                "上次安装「{}」没有完成，还有 {} 个文件没能恢复：{}。请先关闭游戏和服务端再试",
                journal.mod_name,
                problems.len(),
                brief(&problems)
            )));
        }
    }
    Ok(())
}

async fn pending_dirs(paths: &Paths) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(mut entries) = tokio::fs::read_dir(&paths.transaction_root).await else { return out };
    while let Ok(Some(entry)) = entries.next_entry().await {
        if entry.file_type().await.map(|t| t.is_dir()).unwrap_or(false) {
            out.push(entry.path());
        }
    }
    out
}

async fn read_journal(dir: &Path) -> Option<Journal> {
    let bytes = tokio::fs::read(dir.join(JOURNAL_FILE)).await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

async fn recover_one(paths: &Paths, dir: &Path) -> Outcome {
    if !dir.join(JOURNAL_FILE).exists() {
        rmrf(dir).await; // 备份阶段就退出了，游戏目录没有改动过
        return Outcome::Clean;
    }
    let Some(journal) = read_journal(dir).await.filter(|j| journal_is_sane(paths, j)) else {
        return Outcome::Damaged;
    };
    if journal.state == TxState::Committed {
        finish(dir, &journal).await;
        return Outcome::Clean;
    }
    if !journal.root.is_dir() {
        return Outcome::RootMissing(journal);
    }
    let keep = paths.data_dir.join("recovered").join(dir.file_name().unwrap_or_default());
    let problems = undo(dir, &journal, Some(&keep)).await;
    if !problems.is_empty() {
        return Outcome::Failed(journal, problems);
    }
    rmrf(dir).await;
    let kept = keep.exists().then_some(keep);
    Outcome::Restored(journal, kept)
}

/// 日志里的路径必须落在游戏目录或清单目录内，备份名必须是单纯的文件名。
fn journal_is_sane(paths: &Paths, journal: &Journal) -> bool {
    let root = normalize_path(&journal.root);
    let manifests = normalize_path(&paths.manifest_root);
    let inside = |p: &Path| {
        let p = normalize_path(p);
        is_under(&root, &p) || is_under(&manifests, &p)
    };
    journal.created_dirs.iter().chain(&journal.removable_dirs).all(|p| inside(p))
        && journal.steps.iter().all(|step| {
            inside(&step.path)
                && match &step.before {
                    Before::Missing => true,
                    Before::Moved { to } => inside(to),
                    Before::Saved { file, .. } => {
                        !file.is_empty() && file.chars().all(|c| c.is_ascii_digit())
                    }
                }
        })
}

/// 列出前几项，其余只写数量。
pub fn brief(items: &[String]) -> String {
    const SHOWN: usize = 5;
    let mut text = items.iter().take(SHOWN).cloned().collect::<Vec<_>>().join("、");
    if items.len() > SHOWN {
        text.push_str(&format!(" 等 {} 个", items.len()));
    }
    text
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::BTreeMap;

    /// 目录快照：相对路径 → 内容与修改时间（目录为 None）。不进入链接。
    pub fn snapshot(root: &Path) -> BTreeMap<String, Option<(Vec<u8>, i64)>> {
        let mut out = BTreeMap::new();
        for entry in walkdir::WalkDir::new(root).min_depth(1).follow_links(false).into_iter().flatten() {
            let rel = entry.path().strip_prefix(root).unwrap().to_string_lossy().to_string();
            let value = entry.file_type().is_file().then(|| {
                (std::fs::read(entry.path()).unwrap(), mtime_ms(&std::fs::metadata(entry.path()).unwrap()))
            });
            out.insert(rel, value);
        }
        out
    }

    pub fn put(root: &Path, rel: &str, data: &[u8]) -> PathBuf {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, data).unwrap();
        path
    }

    struct Env {
        base: PathBuf,
        paths: Paths,
        game: PathBuf,
        src: PathBuf,
    }

    impl Env {
        fn new(tag: &str) -> Self {
            let base = std::env::temp_dir().join(format!("spt-tx-{tag}-{}", uid()));
            let env = Self {
                paths: Paths::new(base.clone(), base.join("data")),
                game: base.join("game"),
                src: base.join("src"),
                base,
            };
            std::fs::create_dir_all(&env.game).unwrap();
            std::fs::create_dir_all(env.paths.manifest_dir("main")).unwrap();
            env
        }

        fn plan(&self, copies: &[&str], removals: &[&str]) -> Plan {
            Plan {
                project_name: "主端".into(),
                mod_name: "Demo".into(),
                root: self.game.clone(),
                copies: copies.iter().map(|r| (self.src.join(r), self.game.join(r))).collect(),
                removals: removals.iter().map(|r| self.game.join(r)).collect(),
                manifest: self.paths.manifest_dir("main").join("new.json"),
                ..Default::default()
            }
        }

        fn leftovers(&self) -> usize {
            std::fs::read_dir(&self.paths.transaction_root).map(|d| d.count()).unwrap_or(0)
        }
    }

    impl Drop for Env {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    #[tokio::test]
    async fn interrupted_install_is_restored_on_next_start() {
        let env = Env::new("crash");
        put(&env.game, r"BepInEx\plugins\Demo\a.dll", b"old a");
        put(&env.game, r"BepInEx\plugins\Demo\stale\s.dll", b"stale");
        put(&env.src, r"BepInEx\plugins\Demo\a.dll", b"new version of a");
        put(&env.src, r"BepInEx\plugins\Demo\sub\b.dll", b"new b");
        let before = snapshot(&env.game);
        {
            let _guard = lock().await;
            let tx = InstallTx::begin(
                &env.paths,
                env.plan(
                    &[r"BepInEx\plugins\Demo\a.dll", r"BepInEx\plugins\Demo\sub\b.dll"],
                    &[r"BepInEx\plugins\Demo\stale\s.dll"],
                ),
            )
            .await
            .unwrap();
            tx.copy_files().await.unwrap();
            assert!(tx.remove_stale().await.is_empty());
            tx.write_manifest(&json!({ "id": "new" })).await.unwrap();
            assert!(!env.game.join(r"BepInEx\plugins\Demo\stale").exists());
            // 这里模拟进程退出：没有提交也没有回滚
        }
        let recovery = Recovery::default();
        recovery.run(&env.paths).await;
        assert_eq!(snapshot(&env.game), before);
        assert!(!env.paths.manifest_dir("main").join("new.json").exists());
        assert_eq!(env.leftovers(), 0);
        let notices = recovery.take();
        assert_eq!(notices.len(), 1);
        assert!(notices[0].text.contains("Demo") && notices[0].text.contains("已恢复"), "{}", notices[0].text);
        assert!(!env.paths.data_dir.join("recovered").exists(), "没有额外变动时不该另存文件");
        // 只恢复一次，提示取走后不再重复
        recovery.run(&env.paths).await;
        assert!(recovery.take().is_empty());
    }

    /// 真的让一个子进程在安装中途崩溃，再由本进程恢复。
    #[tokio::test]
    async fn crashed_process_is_recovered_by_the_next_one() {
        const CHILD: &str = "SPT_MM_TX_CRASH_DIR";
        let files = [r"BepInEx\plugins\Demo\a.dll", r"BepInEx\plugins\Demo\sub\b.dll", "c.ini"];
        if let Some(base) = std::env::var_os(CHILD) {
            let base = PathBuf::from(base);
            let env = std::mem::ManuallyDrop::new(Env {
                paths: Paths::new(base.clone(), base.join("data")),
                game: base.join("game"),
                src: base.join("src"),
                base,
            });
            let _guard = lock().await;
            let tx = InstallTx::begin(&env.paths, env.plan(&files, &["stale.dll"])).await.unwrap();
            tx.copy_first(1).await.unwrap();
            std::fs::write(env.game.join(files[1]), b"half").unwrap(); // 第二个文件只写了一半
            std::process::abort();
        }
        let env = Env::new("abort");
        for (rel, data) in [(files[0], "old a"), ("c.ini", "old c"), ("stale.dll", "stale")] {
            put(&env.game, rel, data.as_bytes());
        }
        for rel in files {
            put(&env.src, rel, b"incoming version");
        }
        let before = snapshot(&env.game);
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "install_tx::tests::crashed_process_is_recovered_by_the_next_one"])
            .env(CHILD, &env.base)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(!status.success());
        assert_ne!(snapshot(&env.game), before, "子进程应已改动过目录");
        let notices = recover_pending(&env.paths).await;
        assert_eq!(snapshot(&env.game), before);
        assert_eq!((notices.len(), env.leftovers()), (1, 0));
    }

    #[tokio::test]
    async fn files_changed_after_the_interruption_are_set_aside() {
        let env = Env::new("changed");
        put(&env.game, "mod.cfg", b"old");
        put(&env.src, "mod.cfg", b"from the archive");
        {
            let _guard = lock().await;
            let tx = InstallTx::begin(&env.paths, env.plan(&["mod.cfg"], &[])).await.unwrap();
            tx.copy_files().await.unwrap();
        }
        // 中断之后用户又改了这个文件
        std::fs::write(env.game.join("mod.cfg"), b"edited by the user afterwards").unwrap();
        let notices = recover_pending(&env.paths).await;
        assert_eq!(std::fs::read(env.game.join("mod.cfg")).unwrap(), b"old");
        assert!(notices[0].text.contains("另存"), "{}", notices[0].text);
        let kept = walkdir::WalkDir::new(env.paths.data_dir.join("recovered"))
            .into_iter()
            .flatten()
            .find(|e| e.file_name() == "mod.cfg")
            .expect("改动过的文件应另存");
        assert_eq!(std::fs::read(kept.path()).unwrap(), b"edited by the user afterwards");
    }

    #[tokio::test]
    async fn leftovers_before_and_after_the_critical_section_are_just_cleaned() {
        let env = Env::new("edges");
        put(&env.game, "a.dll", b"old");
        put(&env.src, "a.dll", b"new one");
        // 备份阶段退出：没有日志
        std::fs::create_dir_all(env.paths.transaction_root.join("early").join(BACKUP_DIR)).unwrap();
        // 已提交但没来得及清理
        {
            let _guard = lock().await;
            let mut tx = InstallTx::begin(&env.paths, env.plan(&["a.dll"], &[])).await.unwrap();
            tx.copy_files().await.unwrap();
            tx.journal.state = TxState::Committed;
            write_journal(&tx.dir, &tx.journal).await.unwrap();
        }
        assert!(recover_pending(&env.paths).await.is_empty());
        assert_eq!(std::fs::read(env.game.join("a.dll")).unwrap(), b"new one");
        assert_eq!(env.leftovers(), 0);
    }

    #[tokio::test]
    async fn pending_install_is_kept_while_the_game_dir_is_unavailable() {
        let env = Env::new("offline");
        put(&env.game, "a.dll", b"old");
        put(&env.src, "a.dll", b"new one");
        {
            let _guard = lock().await;
            let tx = InstallTx::begin(&env.paths, env.plan(&["a.dll"], &[])).await.unwrap();
            tx.copy_files().await.unwrap();
        }
        let away = env.base.join("unplugged");
        std::fs::rename(&env.game, &away).unwrap();
        let notices = recover_pending(&env.paths).await;
        assert_eq!(notices[0].level, "err");
        assert!(notices[0].text.contains("找不到目录"), "{}", notices[0].text);
        assert!(!env.game.exists() && env.leftovers() == 1);
        std::fs::rename(&away, &env.game).unwrap();
        recover_pending(&env.paths).await;
        assert_eq!(std::fs::read(env.game.join("a.dll")).unwrap(), b"old");
    }

    #[tokio::test]
    async fn next_install_first_restores_the_interrupted_one() {
        let env = Env::new("again");
        put(&env.game, "a.dll", b"old");
        put(&env.src, "a.dll", b"half installed");
        let _guard = lock().await;
        let tx = InstallTx::begin(&env.paths, env.plan(&["a.dll"], &[])).await.unwrap();
        tx.copy_files().await.unwrap();
        drop(tx);
        std::fs::write(env.src.join("a.dll"), b"second attempt").unwrap();
        let mut tx = InstallTx::begin(&env.paths, env.plan(&["a.dll"], &[])).await.unwrap();
        assert_eq!(std::fs::read(env.game.join("a.dll")).unwrap(), b"old", "先还原再开始");
        tx.copy_files().await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(std::fs::read(env.game.join("a.dll")).unwrap(), b"second attempt");
        assert_eq!(env.leftovers(), 0);
    }

    #[tokio::test]
    async fn rollback_keeps_hard_links_to_the_other_end() {
        for allow_link in [true, false] {
            let env = Env::new("hard");
            let mine = put(&env.game, "ReShade.ini", b"shared");
            let other = env.base.join("other").join("ReShade.ini");
            std::fs::create_dir_all(other.parent().unwrap()).unwrap();
            std::fs::hard_link(&mine, &other).unwrap();
            put(&env.src, "ReShade.ini", b"incoming");
            let _guard = lock().await;
            let mut tx = InstallTx::begin(&env.paths, env.plan(&["ReShade.ini"], &[])).await.unwrap();
            if !allow_link {
                // 模拟数据目录在另一块磁盘：备份只能复制
                rmrf(tx.dir.join(BACKUP_DIR).join("00000")).await;
                let meta = std::fs::symlink_metadata(&mine).unwrap();
                let saved = save_file(&tx.dir, 0, &mine, &meta, false).await.unwrap();
                assert!(matches!(&saved, Before::Saved { sibling: Some(p), .. } if same_location(p, &other)), "{saved:?}");
                tx.journal.steps[0].before = saved;
            }
            tx.copy_files().await.unwrap();
            assert_eq!(std::fs::read(&mine).unwrap(), b"incoming");
            assert_eq!(std::fs::read(&other).unwrap(), b"shared", "不能连带改动另一端");
            assert!(tx.rollback().await.is_empty());
            assert_eq!(std::fs::read(&mine).unwrap(), b"shared");
            assert_eq!(file_identity(&mine).unwrap(), file_identity(&other).unwrap(), "硬链接关系应恢复");
            assert_eq!(file_identity(&mine).unwrap().1, 2);
        }
    }

    #[tokio::test]
    async fn file_symlinks_are_replaced_without_touching_their_target() {
        let env = Env::new("sym");
        let real = put(&env.base, r"other\mod.dll", b"other end");
        let link = env.game.join("mod.dll");
        if std::os::windows::fs::symlink_file(&real, &link).is_err() {
            eprintln!("跳过：当前账户没有创建符号链接的权限");
            return;
        }
        put(&env.src, "mod.dll", b"incoming");
        let _guard = lock().await;
        let tx = InstallTx::begin(&env.paths, env.plan(&["mod.dll"], &[])).await.unwrap();
        tx.copy_files().await.unwrap();
        assert_eq!(std::fs::read(&real).unwrap(), b"other end");
        assert!(tx.rollback().await.is_empty());
        assert!(is_link(&link), "还原后仍是原来的链接");

        let mut tx = InstallTx::begin(&env.paths, env.plan(&["mod.dll"], &[])).await.unwrap();
        tx.copy_files().await.unwrap();
        tx.commit().await.unwrap();
        assert!(!is_link(&link));
        assert_eq!(std::fs::read(&link).unwrap(), b"incoming");
        assert_eq!(std::fs::read(&real).unwrap(), b"other end");
        assert_eq!(std::fs::read_dir(&env.game).unwrap().count(), 1, "改名的旧链接应清掉");
    }

    #[tokio::test]
    async fn conflicts_are_refused_before_anything_changes() {
        let env = Env::new("conflict");
        put(&env.game, r"plugins\Foo\x.txt", b"x");
        put(&env.game, "blocked", b"a file");
        put(&env.src, r"plugins\Foo", b"file");
        put(&env.src, r"blocked2\a.dll", b"a");
        let before = snapshot(&env.game);
        let _guard = lock().await;
        let err = InstallTx::begin(&env.paths, env.plan(&[r"plugins\Foo"], &[])).await.unwrap_err();
        assert!(err.error.contains("是文件夹"), "{}", err.error);
        let mut plan = env.plan(&[], &[]);
        plan.copies.push((env.src.join(r"blocked2\a.dll"), env.game.join(r"blocked\a.dll")));
        let err = InstallTx::begin(&env.paths, plan).await.unwrap_err();
        assert!(err.error.contains("是文件"), "{}", err.error);
        // 正被占用的文件：开始前就拒绝
        use std::os::windows::fs::OpenOptionsExt;
        put(&env.game, "busy.dll", b"loaded");
        put(&env.src, "busy.dll", b"new");
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(env.game.join("busy.dll")).unwrap();
        let err = InstallTx::begin(&env.paths, env.plan(&["busy.dll"], &[])).await.unwrap_err();
        assert!(err.error.contains("正被占用"), "{}", err.error);
        drop(held);
        std::fs::remove_file(env.game.join("busy.dll")).unwrap();
        assert_eq!(snapshot(&env.game), before);
        assert_eq!(env.leftovers(), 0);
    }

    #[tokio::test]
    async fn read_only_files_are_replaced_and_restored() {
        let env = Env::new("readonly");
        let path = put(&env.game, "a.dll", b"old");
        let mut perm = std::fs::metadata(&path).unwrap().permissions();
        perm.set_readonly(true);
        std::fs::set_permissions(&path, perm).unwrap();
        put(&env.src, "a.dll", b"new one");
        let _guard = lock().await;
        let tx = InstallTx::begin(&env.paths, env.plan(&["a.dll"], &[])).await.unwrap();
        tx.copy_files().await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new one");
        assert!(tx.rollback().await.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        assert!(std::fs::metadata(&path).unwrap().permissions().readonly());
        assert_eq!(env.leftovers(), 0);
        force_remove(&path).await.unwrap();
    }
}
