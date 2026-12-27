//! 更新已经装好的 SPT：同一系列的补丁直接写进现在的目录。规则见 `docs/SPT-UPDATE.md`。
//!
//! 主端和 Fika 端一起更新，只写真正有变化的文件。两端各开一个安装事务（`install_tx.rs`），
//! 中途出错两端都还原；写成以后，换下来的文件留一份备份，之后可以退回。

use crate::compat::norm_ver;
use crate::config::{list_projects, Config, Project};
use crate::detect::{detect_project, server_exe_base};
use crate::download::Net;
use crate::error::{AppError, AppResult};
use crate::install_tx::{self, InstallTx, Notice, Plan};
use crate::installer::{self, Installer};
use crate::paths::Paths;
use crate::profile_backup;
use crate::records::Records;
use crate::upgrade::real_key;
use crate::util::{now_iso, path_exists, read_json_safe, rmrf, token32, uid, win_key, write_json_atomic};
use base64::Engine;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::Mutex;

/// 最多留几次更新前的备份
const KEEP: usize = 3;
const META: &str = "update.json";
/// 同时只更新一个；更新、退回、换一套共用
static BUSY: Mutex<()> = Mutex::const_new(());
static CANCEL: AtomicBool = AtomicBool::new(false);

// ---------------------------------------------------------------- 备份

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum State {
    /// 正在写游戏目录。启动时还看到它，说明上次没做完，按备份还原
    Applying,
    Done,
}

/// 一端换掉了哪些文件。路径都相对这一端的目录
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Side {
    id: String,
    path: PathBuf,
    /// 这一端更新前的版本。两端原来可能就不一样
    from: String,
    /// 原来有、被换掉的，备份在 `files\<端>\` 下
    replaced: Vec<String>,
    /// 原来没有、新加的
    added: Vec<String>,
    /// 更新前的存档在哪一份档案备份里，没有存档时为空
    #[serde(default)]
    saves: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Backup {
    id: String,
    from: String,
    to: String,
    at: String,
    state: State,
    bytes: u64,
    sides: Vec<Side>,
}

fn backup_root(paths: &Paths) -> PathBuf {
    paths.data_dir.join("spt-backups")
}

impl Backup {
    fn dir(&self, paths: &Paths) -> PathBuf {
        backup_root(paths).join(&self.id)
    }

    fn files(&self, paths: &Paths, side: &Side) -> PathBuf {
        self.dir(paths).join("files").join(&side.id)
    }

    fn saves(&self, paths: &Paths, side: &Side) -> PathBuf {
        self.dir(paths).join("saves").join(&side.id)
    }

    async fn save(&self, paths: &Paths) -> AppResult<()> {
        write_json_atomic(self.dir(paths).join(META), &serde_json::to_value(self)?).await
    }

    /// 备份里的路径只能是游戏目录里的相对路径
    fn sane(&self) -> bool {
        profile_backup::plain_name(&self.id)
            && self.sides.iter().all(|s| {
                profile_backup::plain_name(&s.id)
                    && s.path.is_absolute()
                    && s.replaced.iter().chain(&s.added).all(|rel| {
                        let p = Path::new(rel);
                        !rel.is_empty() && p.components().all(|c| matches!(c, std::path::Component::Normal(_)))
                    })
            })
    }
}

/// 全部备份，新的在前
async fn backups(paths: &Paths) -> Vec<Backup> {
    let mut out = Vec::new();
    let Ok(mut entries) = tokio::fs::read_dir(backup_root(paths)).await else { return out };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let Some(meta) = read_json_safe(entry.path().join(META)).await else { continue };
        let Ok(backup) = serde_json::from_value::<Backup>(meta) else { continue };
        if backup.sane() && entry.file_name().to_string_lossy() == backup.id {
            out.push(backup);
        }
    }
    out.sort_by(|a, b| b.id.cmp(&a.id));
    out
}

async fn backup_of(paths: &Paths, id: &str) -> AppResult<Backup> {
    backups(paths)
        .await
        .into_iter()
        .find(|b| b.id == id)
        .ok_or_else(|| AppError::new("找不到这份备份，可能已经删除"))
}

// ---------------------------------------------------------------- 发布包和现有文件的比较

/// `SPT_Data\checks.dat`：这个版本每个数据文件出厂时的校验值。用它看出哪些被用户改过
#[derive(Default)]
struct Checks(HashMap<String, String>);

impl Checks {
    fn load(data: &Path) -> Self {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Item {
            path: String,
            hash: String,
        }
        let read = || {
            let text = std::fs::read(data.join("checks.dat")).ok()?;
            let text: Vec<u8> = text.into_iter().filter(|b| !b.is_ascii_whitespace()).collect();
            let json = base64::engine::general_purpose::STANDARD.decode(text).ok()?;
            serde_json::from_slice::<Vec<Item>>(&json).ok()
        };
        let all = Self(read().unwrap_or_default().into_iter().map(|i| (win_key(&i.path), i.hash)).collect());
        // 一个都对不上，是清单换了写法，不是用户全改过，这时宁可认不出
        let small = |rel: &&String| std::fs::metadata(data.join(rel)).is_ok_and(|m| m.len() < 200_000);
        match all.0.keys().filter(small).take(80).any(|rel| all.pristine(rel, &data.join(rel)) == Some(true)) {
            true => all,
            false => Self::default(),
        }
    }

    /// 文件是不是出厂的样子，清单里没有它时为 None
    fn pristine(&self, rel: &str, file: &Path) -> Option<bool> {
        let want = self.0.get(&win_key(rel))?;
        let data = std::fs::read(file).ok()?;
        Some(hash_of(&data).eq_ignore_ascii_case(want))
    }
}

fn hash_of(data: &[u8]) -> String {
    format!("{:016X}", xxhash_rust::xxh3::xxh3_64(data))
}

fn same_content(a: &Path, b: &Path) -> std::io::Result<bool> {
    if std::fs::metadata(a)?.len() != std::fs::metadata(b)?.len() {
        return Ok(false);
    }
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (mut x, mut y) = (vec![0u8; 256 * 1024], vec![0u8; 256 * 1024]);
    loop {
        let n = a.read(&mut x)?;
        if n == 0 {
            return Ok(true);
        }
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
    }
}

/// 一端要写的文件
#[derive(Default)]
struct Changes {
    /// （相对路径，来源文件）
    replaced: Vec<(String, PathBuf)>,
    added: Vec<(String, PathBuf)>,
    /// 用户改过、新版没有变的设置，照旧用用户的
    kept: Vec<String>,
    /// 用户改过、新版也变了的，换成新版的，原来的在备份里
    edited: Vec<String>,
}

/// `http.json` 里的监听地址和端口。换掉以后朋友会连不上，所以带到新的文件里
const NETWORK: [&str; 4] = ["ip", "port", "backendIp", "backendPort"];

/// 把旧 `http.json` 的地址和端口写进新的。只换这几处的字，别的都不动；没有要换的时候为 None
fn carry_network(old: &str, new: &str) -> Option<String> {
    let parse = |text: &str| serde_json::from_str::<Value>(&crate::util::strip_json_comments(text)).ok();
    let (was, now) = (parse(old)?, parse(new)?);
    let mut out = new.to_string();
    for key in NETWORK {
        let (Some(a), Some(b)) = (was.get(key), now.get(key)) else { continue };
        if a == b || !(a.is_string() && b.is_string() || a.is_number() && b.is_number()) {
            continue;
        }
        let find = Regex::new(&format!(r#""{key}"\s*:\s*("(?:[^"\\]|\\.)*"|[0-9]+)"#)).ok()?;
        let at = find.captures(&out)?.get(1)?.range();
        out.replace_range(at, &a.to_string());
    }
    // 换错了地方（例如同名的键出现在别处）就宁可不带
    let check = parse(&out)?;
    let right = NETWORK.iter().all(|k| now.get(*k).is_none() || was.get(*k).is_none() || check.get(*k) == was.get(*k));
    (right && out != new).then_some(out)
}

/// 发布包里的文件哪些要写到 `root`。`taken`：已经由另一端写过的位置（两端共用同一个目录时）。
/// `scratch`：放改过地址的 `http.json`
fn compare(pkg: &Path, root: &Path, base: &str, taken: &mut HashSet<String>, scratch: &Path) -> AppResult<Changes> {
    let mut out = Changes::default();
    let data = format!("{base}\\SPT_Data");
    let checks = Checks::load(&root.join(&data));
    let mut files: Vec<(String, PathBuf)> = walkdir::WalkDir::new(pkg)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| (crate::util::relative_string(pkg, e.path()), e.into_path()))
        .collect();
    files.sort();
    let under = |key: &str, dir: &str| key.strip_prefix(&win_key(dir)).is_some_and(|rest| rest.starts_with('\\'));
    for (rel, src) in files {
        let dst = root.join(&rel);
        if !taken.insert(real_key(&dst)) {
            continue;
        }
        if !path_exists(&dst) {
            out.added.push((rel, src));
            continue;
        }
        let key = win_key(&rel);
        // 模组设置和 user 目录是用户的，包里带的只在没有时补上
        if under(&key, "BepInEx\\config") || under(&key, &format!("{base}\\user")) || same_content(&src, &dst)? {
            continue;
        }
        let mut src = src;
        if let Some(name) = rel.get(data.len() + 1..).filter(|_| under(&key, &data)) {
            if checks.pristine(name, &dst) == Some(false) {
                if checks.pristine(name, &src) == Some(true) {
                    out.kept.push(rel);
                    continue;
                }
                out.edited.push(rel.clone());
            }
            if win_key(name) == "configs\\http.json" {
                let read = |p: &Path| std::fs::read_to_string(p).unwrap_or_default();
                if let Some(text) = carry_network(&read(&dst), &read(&src)) {
                    let file = scratch.join(format!("http-{}.json", uid()));
                    std::fs::write(&file, text)?;
                    src = file;
                    if same_content(&src, &dst)? {
                        continue;
                    }
                }
            }
        }
        out.replaced.push((rel, src));
    }
    Ok(out)
}

/// 用户改过的 SPT 设置文件（`SPT_Data\configs`）。清单读不出来时认不出，返回空
fn edited_configs(root: &Path, base: &str) -> Vec<String> {
    let data = root.join(base).join("SPT_Data");
    let checks = Checks::load(&data);
    let mut out: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(data.join("configs")).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if checks.pristine(&format!("configs\\{name}"), &entry.path()) == Some(false) {
            out.push(name);
        }
    }
    out.sort();
    out
}

// ---------------------------------------------------------------- 更新前看一遍

struct End {
    project: Project,
    root: PathBuf,
    base: &'static str,
    version: String,
}

/// 要一起更新的各端。`target` 必须和它们是同一系列
async fn ends(config: &Config, target: &str) -> AppResult<Vec<End>> {
    let want = norm_ver(target).ok_or_else(|| AppError::new("版本号不对"))?;
    let mut out: Vec<End> = Vec::new();
    for project in list_projects(config) {
        let root = crate::util::normalize_path(Path::new(&project.path));
        crate::remote::refuse_share(&root)?;
        let found = detect_project(&project.path).await;
        let base = server_exe_base(&root)
            .ok_or_else(|| AppError::new(format!("{} 里没有找到 SPT 服务端，更新不了：{}", project.name, project.path)))?;
        let have = norm_ver(&found.spt_version)
            .ok_or_else(|| AppError::new(format!("认不出{}现在是哪个版本：{}", project.name, project.path)))?;
        if have[..2] != want[..2] {
            return Err(AppError::new(format!(
                "{}是 SPT {}，和 {target} 不是同一系列，不能直接更新，要另外装一套",
                project.name, found.spt_version
            )));
        }
        if have > want {
            return Err(AppError::new(format!("{}已经是更新的 SPT {}", project.name, found.spt_version)));
        }
        out.push(End { project, root, base, version: found.spt_version });
    }
    if out.is_empty() {
        return Err(AppError::new("还没有设置主端目录"));
    }
    if out.iter().all(|e| norm_ver(&e.version) == Some(want)) {
        return Err(AppError::new(format!("已经是 SPT {target}")));
    }
    Ok(out)
}

/// 更新到 `version` 之前要告诉用户的：两端、游戏版本、改过的设置、磁盘空间。只读，不下载
pub async fn check(paths: &Paths, config: &Config, installer: &Installer, net: &Net, version: &str) -> AppResult<Value> {
    let release = installer.find_release(net, version).await?;
    let main = detect_project(&config.main_path).await;
    let (Some(have), Some(want)) = (norm_ver(&main.spt_version), norm_ver(version)) else {
        return Err(AppError::new("认不出主端现在是哪个版本"));
    };
    let need = release.game_version.clone();
    let game = installer::game_version(Path::new(&config.main_path));
    let fits = installer::game_fits(&need, &game);
    // 前两位一样、游戏也不用换，才能直接更新
    if have[..2] != want[..2] || fits == Some(false) {
        let dir = free_dir(Path::new(&config.main_path), version);
        return Ok(json!({
            "kind": "big", "version": version, "from": main.spt_version, "need": need, "have": game,
            "dir": dir.to_string_lossy(), "freeBytes": installer::free_space(&dir),
        }));
    }
    let list = ends(config, version).await?;
    let mut edited: Vec<String> = Vec::new();
    for end in &list {
        let (root, base) = (end.root.clone(), end.base);
        edited.extend(crate::saves::blocking(move || Ok(edited_configs(&root, base))).await?);
    }
    edited.sort();
    edited.dedup();
    Ok(json!({
        "kind": "fix", "version": version, "from": main.spt_version, "need": need, "have": game, "fits": fits,
        "bytes": release.bytes, "edited": edited, "freeBytes": installer::free_space(&paths.data_dir),
        "ends": list.iter().map(|e| json!({ "id": e.project.id, "name": e.project.name, "path": e.project.path, "version": e.version })).collect::<Vec<_>>(),
    }))
}

/// 主端旁边一个还没用的文件夹名
fn free_dir(main: &Path, version: &str) -> PathBuf {
    let main = crate::util::normalize_path(main);
    let parent = main.parent().filter(|p| p.parent().is_some()).unwrap_or(&main).to_path_buf();
    let parent = if parent == main { PathBuf::from(main.ancestors().last().unwrap_or(&main)) } else { parent };
    (1..100)
        .map(|n| parent.join(if n == 1 { format!("SPT-{version}") } else { format!("SPT-{version}-{n}") }))
        .find(|dir| !path_exists(dir) || std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none()))
        .unwrap_or_else(|| parent.join(format!("SPT-{version}")))
}

// ---------------------------------------------------------------- 更新

/// 请求停下。已经开始换文件时不停，返回 false
pub fn cancel(net: &Net, version: &str) -> bool {
    if WRITING.load(Ordering::SeqCst) {
        return false;
    }
    CANCEL.store(true, Ordering::SeqCst);
    net.cancel(&format!("spt-{version}"));
    true
}
static WRITING: AtomicBool = AtomicBool::new(false);

fn go_on() -> AppResult<()> {
    match CANCEL.load(Ordering::SeqCst) {
        true => Err(AppError::new("已取消，没有改动任何文件")),
        false => Ok(()),
    }
}

/// 离开时把标记放下，出错、提前返回都算
struct Writing;
impl Writing {
    /// 从这里起不能再取消。和 [`cancel`] 抢先后：先立标记再看有没有人取消过
    fn begin() -> AppResult<Self> {
        WRITING.store(true, Ordering::SeqCst);
        let me = Self;
        go_on()?;
        Ok(me)
    }
}
impl Drop for Writing {
    fn drop(&mut self) {
        WRITING.store(false, Ordering::SeqCst);
    }
}

pub struct Job<'a> {
    pub paths: &'a Paths,
    pub config: &'a Config,
    pub version: &'a str,
    /// 用户自己下载好的包，空的时候联网下载
    pub file: &'a str,
}

/// 把两端更新到 `version`。界面按日志里的「第 N 步」显示进度，改这几句要同时改 `version.js`
pub async fn apply<L>(job: Job<'_>, installer: &Installer, net: &Net, log: L) -> AppResult<Value>
where
    L: Fn(String) + Send + Sync + Clone,
{
    let _one = BUSY.try_lock().map_err(|_| AppError::new("正在更新或退回 SPT，等它做完"))?;
    CANCEL.store(false, Ordering::SeqCst);
    let list = ends(job.config, job.version).await?;
    stopped(&list).await?;
    log(format!("第 1 步：下载 SPT {}", job.version));
    let package = if job.file.is_empty() {
        let got = installer.acquire_download(net, job.version, log.clone()).await?;
        PathBuf::from(got.get("path").and_then(Value::as_str).unwrap_or_default())
    } else {
        let file = PathBuf::from(job.file);
        installer.verify_local(net, job.version, &file).await?;
        file
    };
    go_on()?;
    log("第 2 步：核对文件".into());
    let temp = job.paths.temp_root.join(format!("spt-{}", token32()));
    let done = write(&job, &list, &package, &temp, &log).await;
    rmrf(&temp).await;
    let (backup, kept, edited) = done?;
    prune(job.paths).await;
    log(format!("已更新到 SPT {}", job.version));
    Ok(json!({ "version": job.version, "from": backup.from, "backup": backup.id, "kept": kept, "edited": edited }))
}

async fn stopped(list: &[End]) -> AppResult<()> {
    profile_backup::ensure_stopped(&list.iter().map(|e| e.root.clone()).collect::<Vec<_>>())
        .await
        .map_err(|_| AppError::new("请先停止服务端、启动器和游戏，再更新"))
}

async fn write<L: Fn(String)>(
    job: &Job<'_>,
    list: &[End],
    package: &Path,
    temp: &Path,
    log: &L,
) -> AppResult<(Backup, Vec<String>, Vec<String>)> {
    let paths = job.paths;
    let scratch = temp.join("own");
    tokio::fs::create_dir_all(&scratch).await?;
    let unpacked = temp.join("pkg");
    crate::archive::tar_extract(paths, package, &unpacked).await?;
    go_on()?;
    let pkg = installer::find_root(&unpacked, |p| server_exe_base(p).is_some()).await?;
    let base = server_exe_base(&pkg).unwrap_or_default();
    let inside = detect_project(&pkg.to_string_lossy()).await.spt_version;
    if inside != job.version {
        return Err(AppError::new(format!("包里是 SPT {inside}，不是 {}，没有更新", job.version)));
    }
    let need = installer::required_game(&pkg.join(base)).await;
    for end in list {
        if end.base != base {
            return Err(AppError::new(format!("{}的服务端在 {}，新版在 {base}，不能直接更新", end.project.name, end.base)));
        }
        let have = installer::game_version(&end.root);
        if !end.root.join("EscapeFromTarkov.exe").exists() {
            continue; // 只当服务器的目录里可以没有游戏
        }
        if installer::game_fits(&need, &have) != Some(true) {
            let have = if have.is_empty() { "认不出的版本" } else { have.as_str() };
            return Err(AppError::new(format!("SPT {} 要用 EFT {need}，{}是 {have}，没有更新", job.version, end.project.name)));
        }
    }
    let (mut taken, mut plans) = (HashSet::new(), Vec::new());
    for end in list {
        let (from, root, own, mut seen) = (pkg.clone(), end.root.clone(), scratch.clone(), std::mem::take(&mut taken));
        let (changes, seen) = crate::saves::blocking(move || {
            let out = compare(&from, &root, base, &mut seen, &own)?;
            Ok((out, seen))
        })
        .await?;
        taken = seen;
        go_on()?;
        plans.push(changes);
    }

    log("第 3 步：备份要替换的文件".into());
    let _guard = install_tx::lock().await;
    let mut backup = Backup {
        id: chrono::Local::now().format("%Y%m%d-%H%M%S-%3f").to_string(),
        from: list[0].version.clone(),
        to: job.version.to_string(),
        at: now_iso(),
        state: State::Applying,
        bytes: 0,
        sides: Vec::new(),
    };
    for (end, changes) in list.iter().zip(&plans) {
        let names = |l: &[(String, PathBuf)]| l.iter().map(|(rel, _)| rel.clone()).collect();
        backup.sides.push(Side {
            id: end.project.id.clone(),
            path: end.root.clone(),
            from: end.version.clone(),
            replaced: names(&changes.replaced),
            added: names(&changes.added),
            saves: String::new(),
        });
    }
    let dir = backup.dir(paths);
    let result = async {
        set_aside(paths, &mut backup, list).await?;
        go_on()?;
        stopped(list).await?;
        // 从这里起不能取消
        let _writing = Writing::begin()?;
        log(format!("第 4 步：换成 {} 的文件", job.version));
        backup.save(paths).await?;
        let copies = list.iter().zip(&plans).map(|(end, c)| {
            let to = |(rel, src): &(String, PathBuf)| (src.clone(), end.root.join(rel));
            (end.root.clone(), c.replaced.iter().chain(&c.added).map(to).collect(), Vec::new())
        });
        let what = format!("SPT {}", job.version);
        let log5 = || log("第 5 步：检查能不能用".into());
        let done = swap(paths, &what, copies.collect(), || async {
            log5();
            for end in list {
                let now = detect_project(&end.project.path).await;
                if now.spt_version != job.version || !now.has_server_exe {
                    return Err(AppError::new(format!("写完以后{}认不出是 SPT {}", end.project.name, job.version)));
                }
            }
            Ok(())
        })
        .await;
        if let Err(failed) = done {
            // 事务没能把两端都还原时，用更新前的备份再试一次。还不行就留着备份，下次启动时再试
            if !failed.clean {
                put_back(paths, &backup).await.map_err(|e| stuck(&failed.why, &e.why))?;
            }
            let why = failed.why.trim_end_matches('。');
            return Err(AppError::new(format!("{why}。已经换回 {}", backup.from)));
        }
        backup.state = State::Done;
        backup.save(paths).await
    }
    .await;
    if let Err(err) = result {
        if !err.error.contains(STUCK) {
            rmrf(&dir).await;
        }
        return Err(err);
    }
    let gather = |pick: fn(&Changes) -> &Vec<String>| {
        let mut out: Vec<String> = plans.iter().flat_map(|c| pick(c).iter().map(|rel| file_name(rel))).collect();
        out.sort();
        out.dedup();
        out
    };
    Ok((backup, gather(|c| &c.kept), gather(|c| &c.edited)))
}

fn file_name(rel: &str) -> String {
    rel.rsplit('\\').next().unwrap_or(rel).to_string()
}

/// 把要换掉的文件和现在的存档各留一份。同一磁盘用硬链接，不占空间：换文件时先拿走原来的再写新的，不会改到备份
async fn set_aside(paths: &Paths, backup: &mut Backup, list: &[End]) -> AppResult<()> {
    let reason = format!("更新到 SPT {} 前", backup.to);
    for (i, end) in list.iter().enumerate() {
        let side = backup.sides[i].clone();
        let to = backup.files(paths, &side);
        let root = side.path.clone();
        let rels = side.replaced.clone();
        backup.bytes += crate::saves::blocking(move || {
            let mut bytes = 0;
            for rel in rels {
                let (src, dst) = (root.join(&rel), to.join(&rel));
                if let Some(dir) = dst.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                if std::fs::hard_link(&src, &dst).is_err() {
                    std::fs::copy(&src, &dst).map_err(|e| AppError::new(format!("备份 {rel} 失败：{e}")))?;
                }
                bytes += std::fs::metadata(&dst)?.len();
            }
            Ok(bytes)
        })
        .await?;
        let snap = profile_backup::backup_profiles(paths, &end.project.id, &end.root, &reason)
            .await
            .map_err(|e| AppError::new(format!("备份存档失败，没有更新：{}", e.error)))?;
        if let Some(snap) = snap {
            // 档案备份只留最近几份，这里另存一份，退回时一定找得到
            let keep = backup.saves(paths, &side);
            copy_flat(&snap.dir, &keep).await?;
            backup.sides[i].saves = file_name(&snap.dir.to_string_lossy());
        }
    }
    Ok(())
}

async fn copy_flat(from: &Path, to: &Path) -> AppResult<()> {
    tokio::fs::create_dir_all(to).await?;
    let mut entries = tokio::fs::read_dir(from).await?;
    while let Some(entry) = entries.next_entry().await? {
        if entry.file_type().await?.is_file() {
            tokio::fs::copy(entry.path(), to.join(entry.file_name())).await?;
        }
    }
    Ok(())
}

const STUCK: &str = "没能全部换回原来的文件";

fn stuck(why: &str, left: &str) -> AppError {
    AppError::new(format!("{why}。{STUCK}：{left}。关掉占用它们的程序再重启管理器，会自动再试"))
}

/// 没有写成。`clean`：每个目录都已经是原来的样子
struct Failed {
    why: String,
    clean: bool,
}

/// 几个目录一起改：都写好、检查过才算数，有一个不行就全部还原。每项是（目录，要写的，要删的）
async fn swap<F, Fut>(paths: &Paths, what: &str, jobs: Vec<Work>, check: F) -> Result<(), Failed>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = AppResult<()>>,
{
    let mut open: Vec<InstallTx> = Vec::new();
    let result = async {
        for (root, copies, removals) in jobs {
            if copies.is_empty() && removals.is_empty() {
                continue;
            }
            let plan = Plan {
                project_name: root.display().to_string(),
                mod_name: what.to_string(),
                manifest: paths.manifest_root.join(format!("spt-{}.json", uid())),
                root,
                copies,
                removals,
                ..Default::default()
            };
            open.push(InstallTx::begin(paths, plan).await?);
        }
        for tx in &open {
            tx.copy_files().await?;
            let left = tx.remove_stale().await;
            if !left.is_empty() {
                let left: Vec<String> = left.iter().map(|p| p.display().to_string()).collect();
                return Err(AppError::new(format!("有文件删不掉，可能正被占用：{}", install_tx::brief(&left))));
            }
        }
        check().await
    }
    .await;
    let mut committed = 0;
    let why = match result {
        Err(err) => err.error,
        Ok(()) => {
            let mut why = None;
            for tx in open.iter_mut() {
                if let Err(err) = tx.commit().await {
                    why = Some(err.error);
                    break;
                }
                committed += 1;
            }
            match why {
                None => return Ok(()),
                Some(why) => why,
            }
        }
    };
    let mut left = Vec::new();
    for tx in open.iter().skip(committed).rev() {
        left.extend(tx.rollback().await);
    }
    match left.is_empty() {
        true => Err(Failed { why, clean: committed == 0 }),
        false => Err(Failed { why: format!("{why}（{}）", install_tx::brief(&left)), clean: false }),
    }
}
type Work = (PathBuf, Vec<(PathBuf, PathBuf)>, Vec<PathBuf>);

async fn prune(paths: &Paths) {
    for old in backups(paths).await.into_iter().filter(|b| b.state == State::Done).skip(KEEP) {
        rmrf(old.dir(paths)).await;
    }
}

// ---------------------------------------------------------------- 退回

/// 按备份把文件换回去，新加的删掉
async fn put_back(paths: &Paths, backup: &Backup) -> Result<(), Failed> {
    let mut jobs = Vec::new();
    for side in &backup.sides {
        let from = backup.files(paths, side);
        if let Some(gone) = side.replaced.iter().find(|rel| !from.join(rel).is_file()) {
            return Err(Failed { why: format!("备份不完整，少了 {gone}，没有改动任何文件"), clean: true });
        }
        jobs.push((
            side.path.clone(),
            side.replaced.iter().map(|rel| (from.join(rel), side.path.join(rel))).collect(),
            side.added.iter().map(|rel| side.path.join(rel)).collect(),
        ));
    }
    swap(paths, &format!("SPT {}", backup.from), jobs, || async { Ok(()) }).await
}

/// 退回更新前。`old_saves`：存档也换回更新前的，现在的会先备份
pub async fn undo(paths: &Paths, records: &Records, config: &Config, id: &str, old_saves: bool) -> AppResult<Value> {
    let _one = BUSY.try_lock().map_err(|_| AppError::new("正在更新或退回 SPT，等它做完"))?;
    let backup = backup_of(paths, id).await?;
    let projects = list_projects(config);
    for side in &backup.sides {
        let now = detect_project(&side.path.to_string_lossy()).await;
        // 上次退回只做成了一端时，已经退回的那端再做一遍也没关系
        if now.spt_version != backup.to && now.spt_version != side.from {
            let is = if now.spt_version.is_empty() { "找不到了".to_string() } else { format!("是 SPT {}", now.spt_version) };
            return Err(AppError::new(format!(
                "{} 现在{is}，不是这次更新后的 {}，退不回去",
                side.path.display(),
                backup.to
            )));
        }
    }
    profile_backup::ensure_stopped(&backup.sides.iter().map(|s| s.path.clone()).collect::<Vec<_>>())
        .await
        .map_err(|_| AppError::new("请先停止服务端、启动器和游戏，再退回"))?;
    // 存档要用到的先看好，免得文件换回去了才发现换不了存档
    let mut saves = Vec::new();
    if old_saves {
        for side in backup.sides.iter().filter(|s| !s.saves.is_empty()) {
            let project = projects.iter().find(|p| p.id == side.id && crate::util::same_location(Path::new(&p.path), &side.path));
            let Some(project) = project else {
                return Err(AppError::new("现在用的已经不是更新时的那一套，先换回那一套再退回"));
            };
            let at = profile_backup::backup_root(paths, &side.id).join(&side.saves);
            if !at.join(profile_backup::META).is_file() {
                copy_flat(&backup.saves(paths, side), &at).await?;
            }
            saves.push((project, side.saves.clone()));
        }
    }
    {
        let _guard = install_tx::lock().await;
        put_back(paths, &backup).await.map_err(|f| match f.clean {
            true => AppError::new(format!("{}。现在还是 {}", f.why.trim_end_matches('。'), backup.to)),
            false => AppError::new(format!("{}。只退回了一部分，关掉占用文件的程序再退回一次", f.why)),
        })?;
    }
    let mut warning = String::new();
    for (project, id) in &saves {
        if let Err(err) = crate::save_sync::restore_backup(paths, records, config, project, id, "").await {
            warning = format!("SPT 已经退回，但{}的存档没有换回：{}", project.name, err.error);
        }
    }
    rmrf(backup.dir(paths)).await;
    Ok(json!({ "version": backup.from, "from": backup.to, "saves": saves.len(), "warning": warning }))
}

pub async fn drop_backup(paths: &Paths, id: &str) -> AppResult<()> {
    let _one = BUSY.try_lock().map_err(|_| AppError::new("正在更新或退回 SPT，等它做完"))?;
    rmrf(backup_of(paths, id).await?.dir(paths)).await;
    Ok(())
}

/// 启动时：上次更新到一半就退出了，按备份还原。要在 `install_tx` 恢复过之后调用
pub async fn recover(paths: &Paths) -> Vec<Notice> {
    let mut out = Vec::new();
    for backup in backups(paths).await.into_iter().filter(|b| b.state == State::Applying) {
        let mut old = 0;
        let mut new = 0;
        for side in &backup.sides {
            match detect_project(&side.path.to_string_lossy()).await.spt_version {
                v if v == backup.to => new += 1,
                v if v == side.from => old += 1,
                _ => {}
            }
        }
        let result = if old == backup.sides.len() {
            Ok(()) // 事务已经还原好了
        } else if new == backup.sides.len() {
            // 都写完了，只差最后一笔记录
            let done = Backup { state: State::Done, ..backup.clone() };
            if let Err(err) = done.save(paths).await {
                crate::applog::warn("spt_update", err.error);
            }
            continue;
        } else {
            let _guard = install_tx::lock().await;
            put_back(paths, &backup).await.map_err(|f| f.why)
        };
        out.push(match result {
            Ok(()) => {
                rmrf(backup.dir(paths)).await;
                Notice { level: "warn", text: format!("上次更新到 SPT {} 时中途退出，已经换回 {}。", backup.to, backup.from) }
            }
            Err(err) => Notice {
                level: "err",
                text: format!("上次更新到 SPT {} 时中途退出，还没能换回 {}：{err}", backup.to, backup.from),
            },
        });
    }
    for n in &out {
        crate::applog::warn("spt_update", &n.text);
    }
    out
}

// ---------------------------------------------------------------- 几套 SPT

/// 用过的一套：主端和它的 Fika 端
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Set {
    main: String,
    fika: String,
    headless: bool,
}

fn sets_file(paths: &Paths) -> PathBuf {
    paths.data_dir.join("spt-sets.json")
}

async fn load_sets(paths: &Paths) -> Vec<Set> {
    let value = read_json_safe(sets_file(paths)).await.unwrap_or_default();
    serde_json::from_value(value).unwrap_or_default()
}

fn same_dir(a: &str, b: &str) -> bool {
    !a.is_empty() && !b.is_empty() && crate::util::same_location(Path::new(a), Path::new(b))
}

/// 主端要换掉了，记住现在这一套，之后能一起换回来
pub async fn remember(paths: &Paths, config: &Config) -> AppResult<()> {
    if config.main_path.is_empty() || config.server_only {
        return Ok(());
    }
    let mut sets = load_sets(paths).await;
    sets.retain(|s| !same_dir(&s.main, &config.main_path));
    sets.insert(
        0,
        Set { main: config.main_path.clone(), fika: config.headless_path.clone(), headless: config.headless_enabled },
    );
    sets.truncate(12);
    write_json_atomic(sets_file(paths), &serde_json::to_value(sets)?).await
}

/// 「版本」页要的：现在这套、用过的几套、更新前的备份
pub async fn overview(paths: &Paths, config: &Config) -> Value {
    let mut sets = Vec::new();
    for set in load_sets(paths).await {
        if same_dir(&set.main, &config.main_path) {
            continue;
        }
        let main = detect_project(&set.main).await;
        if !main.has_server_exe {
            continue; // 已经删掉，或者那个盘没有插上
        }
        let fika = if set.fika.is_empty() { String::new() } else { detect_project(&set.fika).await.spt_version };
        sets.push(json!({
            "main": set.main, "version": main.spt_version,
            "fika": if fika.is_empty() { "" } else { set.fika.as_str() }, "fikaVersion": fika,
        }));
    }
    let mut kept = Vec::new();
    for b in backups(paths).await {
        // 只有还停在更新后的那个版本，才退得回去
        let (mut can, mut any) = (b.state == State::Done, false);
        for side in &b.sides {
            let now = detect_project(&side.path.to_string_lossy()).await.spt_version;
            can &= now == b.to || now == side.from;
            any |= now == b.to;
        }
        can &= any;
        let here = b.sides.iter().any(|s| same_dir(&s.path.to_string_lossy(), &config.main_path));
        kept.push(json!({
            "id": b.id, "from": b.from, "to": b.to, "at": b.at, "bytes": b.bytes, "can": can, "here": here,
            "saves": b.sides.iter().any(|s| !s.saves.is_empty()), "path": b.sides.first().map(|s| s.path.clone()),
        }));
    }
    json!({ "sets": sets, "backups": kept })
}

/// 整套换：主端换成 `main`，Fika 端换成记住的那个，没有就清空。调用前要确认程序都停了
pub async fn switch(paths: &Paths, records: &Records, config: &Config, main: &str) -> AppResult<Value> {
    let _one = BUSY.try_lock().map_err(|_| AppError::new("正在更新或退回 SPT，等它做完"))?;
    if config.server_only {
        return Err(AppError::new("这台电脑只当服务器，在「联机」页更改目录"));
    }
    let path = crate::util::normalize_path(Path::new(main));
    crate::remote::refuse_share(&path)?;
    let found = detect_project(&path.to_string_lossy()).await;
    if let Some(problem) = crate::detect::game_dir_problem(&found, "main") {
        return Err(AppError::new(problem));
    }
    if !found.has_server_exe {
        return Err(AppError::new("这个文件夹里没有找到 SPT 服务端"));
    }
    if same_dir(main, &config.headless_path) {
        return Err(AppError::new("这个目录是现在的 Fika 端，不能同时当主端"));
    }
    let set = load_sets(paths).await.into_iter().find(|s| same_dir(&s.main, main)).unwrap_or_default();
    let fika = if set.fika.is_empty() || !detect_project(&set.fika).await.has_server_exe { "" } else { set.fika.as_str() };
    let mut after = config.clone();
    after.main_path = path.to_string_lossy().to_string();
    after.headless_path = fika.to_string();
    after.headless_enabled = !fika.is_empty() && set.headless;
    remember(paths, config).await?;
    crate::save_sync::leaving(paths, config, &after).await?;
    crate::config::save_config(paths, &after).await?;
    if let Err(err) = crate::save_sync::switched(paths, records, config, &after).await {
        crate::applog::warn("saves", format!("换 SPT 时没能同步好原来两端的存档：{}", err.error));
    }
    let left = if config.headless_path.is_empty() || !fika.is_empty() { "" } else { config.headless_path.as_str() };
    crate::applog::info("spt_update", format!("已换成另一套 SPT {}", found.spt_version));
    Ok(json!({ "version": found.spt_version, "main": after.main_path, "fika": after.headless_path, "left": left }))
}

#[cfg(all(test, windows))]
#[path = "spt_update_tests.rs"]
mod tests;
