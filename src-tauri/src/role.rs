//! 这台电脑用来做什么：玩游戏，或者只当服务器。
//!
//! 只当服务器时只有一个目录，服务端和 Headless 都从那里运行（Fika 官方的单目录装法）。换用途只改设置，
//! 不动游戏目录里的文件；但安装清单、来源关联和档案备份是按「端」记的，目录换了端，这些记录要跟着走，
//! 否则已装的模组会变成「不认识」。

use crate::config::{Config, Project};
use crate::detect::{detect_project, find_fika_headless_dll, game_dir_problem, scan_server_mods, Detected};
use crate::error::{AppError, AppResult};
use crate::mods::manifest_matches_project;
use crate::paths::Paths;
use crate::profile_backup;
use crate::remote::{refuse_share, share_of};
use crate::util::{normalize_path, read_json_safe, same_location, win_key};
use serde_json::{json, Value};
use std::path::Path;

/// 看看选的目录能不能当服务器，里面有什么。
pub async fn inspect(path: &str) -> Value {
    let root = normalize_path(Path::new(path));
    let detected = detect_project(&root.to_string_lossy()).await;
    let fika = match detected.is_fika {
        true => Some(fika_version(&root).await),
        false => None,
    };
    let headless = match detected.is_headless {
        true => Some(headless_version(&root).await),
        false => None,
    };
    json!({
        "path": root.to_string_lossy(),
        "share": share_of(&root).unwrap_or_default(),
        "problem": problem(&detected),
        "sptVersion": detected.spt_version,
        "buildType": detected.build_type,
        "fika": fika,
        "headless": headless,
    })
}

/// 不能当服务器的原因；没问题时为空
fn problem(detected: &Detected) -> String {
    if detected.legacy_spt {
        return game_dir_problem(detected, "服务器").unwrap_or_default();
    }
    if detected.has_server_exe { String::new() } else { "没有找到 SPT 服务端".to_string() }
}

/// 识别不到版本时为空字符串
async fn fika_version(root: &Path) -> String {
    let rows = scan_server_mods(&root.to_string_lossy()).await;
    let found = rows.iter().find(|m| m.is_fika_server || crate::util::norm_key(&m.key).starts_with("fikaserver"));
    found.map(|m| m.version.clone()).unwrap_or_default()
}

async fn headless_version(root: &Path) -> String {
    let Some(dll) = find_fika_headless_dll(root).await else { return String::new() };
    let raw = crate::installer::file_version(&dll).unwrap_or_default();
    let version = raw.strip_suffix(".0").unwrap_or(&raw);
    if version.starts_with("0.0.0") { String::new() } else { version.to_string() }
}

/// 改成只当服务器。调用前要确认程序都没在运行。
pub async fn to_server(paths: &Paths, config: &mut Config, path: &str) -> AppResult<()> {
    let root = normalize_path(Path::new(path));
    refuse_share(&root)?;
    let detected = detect_project(&root.to_string_lossy()).await;
    let problem = problem(&detected);
    if !problem.is_empty() {
        return Err(AppError::new(format!("{problem}，不能设为服务器: {}", root.display())));
    }
    if !config.headless_path.is_empty() && same_location(&root, Path::new(&config.headless_path)) {
        move_records(paths, "headless", "main", Path::new(&config.headless_path)).await?;
        // 沿用原来的写法：清单按路径文字对应，换一种写法（例如经过交接点）就对不上了
        config.main_path = config.headless_path.clone();
    } else if config.main_path.is_empty() || !same_location(&root, Path::new(&config.main_path)) {
        config.main_path = root.to_string_lossy().to_string();
    }
    config.server_only = true;
    config.headless_enabled = detected.is_headless;
    config.headless_path.clear();
    config.remote_server = false;
    Ok(())
}

/// 换回玩游戏：`path` 是主端，原来的服务器目录改作 Fika 端。选的就是服务器目录时，仍然只用这一个目录。
pub async fn to_play(paths: &Paths, config: &mut Config, path: &str) -> AppResult<()> {
    let root = normalize_path(Path::new(path));
    refuse_share(&root)?;
    let detected = detect_project(&root.to_string_lossy()).await;
    if let Some(problem) = game_dir_problem(&detected, "主端") {
        return Err(AppError::new(problem));
    }
    let server = config.main_path.clone();
    if server.is_empty() || same_location(&root, Path::new(&server)) {
        config.headless_enabled = false;
        config.main_path = if server.is_empty() { root.to_string_lossy().to_string() } else { server };
    } else {
        move_records(paths, "main", "headless", Path::new(&server)).await?;
        config.headless_path = server;
        config.main_path = root.to_string_lossy().to_string();
    }
    config.server_only = false;
    Ok(())
}

/// 把 `root` 这个目录的安装清单、来源关联和档案备份从一端的名下移到另一端。别的目录留下的记录不动。
async fn move_records(paths: &Paths, from: &'static str, to: &'static str, root: &Path) -> AppResult<()> {
    // 安装过程也会写清单，等它做完
    let _guard = crate::install_tx::lock().await;
    let failed = |e: std::io::Error| AppError::new(format!("移动安装记录失败，用途没有改变: {e}"));
    let (source, target) = (paths.manifest_dir(from), paths.manifest_dir(to));
    let mut moves = Vec::new();
    for (file, manifest) in crate::upgrade::read_dir_manifests(&source).await? {
        // 很早以前的清单没有记目录，分不清是谁的，留在原处
        let known = manifest.get("projectPath").and_then(Value::as_str).is_some_and(|p| !p.is_empty());
        if known && manifest_matches_project(&manifest, root) {
            if let Some(name) = file.file_name() {
                moves.push((file.clone(), target.join(name)));
            }
        }
    }
    let inside = win_key(&normalize_path(root).to_string_lossy()) + "\\";
    let backups = profile_backup::backup_root(paths, from);
    if let Ok(mut entries) = tokio::fs::read_dir(&backups).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let Some(meta) = read_json_safe(entry.path().join(profile_backup::META)).await else { continue };
            if meta.get("source").and_then(Value::as_str).is_some_and(|s| win_key(s).starts_with(&inside)) {
                moves.push((entry.path(), profile_backup::backup_root(paths, to).join(entry.file_name())));
            }
        }
    }
    moves.retain(|(_, to)| !to.exists());
    let mut done: Vec<&(std::path::PathBuf, std::path::PathBuf)> = Vec::new();
    let mut result = Ok(());
    for step in &moves {
        let parent = step.1.parent().unwrap_or(&target);
        result = match tokio::fs::create_dir_all(parent).await {
            Ok(()) => tokio::fs::rename(&step.0, &step.1).await,
            Err(e) => Err(e),
        };
        if result.is_err() {
            break;
        }
        done.push(step);
    }
    let result = match result {
        Ok(()) => crate::links::change_end(paths, from, to, root).await,
        Err(e) => Err(failed(e)),
    };
    if result.is_err() {
        for (old, new) in done.into_iter().rev() {
            let _ = tokio::fs::rename(new, old).await;
        }
    }
    result
}

/// 记录在界面和日志里用的说法
pub fn describe(config: &Config) -> String {
    let name = |p: Option<Project>| p.map(|p| p.path).unwrap_or_default();
    let main = name(crate::config::project_from_config(config, "main"));
    if config.server_only {
        return format!("只当服务器: {main}");
    }
    format!("玩游戏: 主端 {main}，Fika 端 {}", if config.headless_path.is_empty() { "未设置" } else { &config.headless_path })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{Link, Source};
    use std::path::PathBuf;

    struct Env {
        base: PathBuf,
        paths: Paths,
    }

    impl Env {
        fn new() -> Self {
            let base = std::env::temp_dir().join(format!("spt-role-{}", crate::util::uid()));
            let paths = Paths::new(base.clone(), base.join("data"));
            Self { base, paths }
        }

        /// 建一个装有 SPT 的目录，里面有一个手动放进去的服务端模组
        fn spt(&self, name: &str, headless: bool) -> String {
            let root = self.base.join(name);
            for dir in ["BepInEx/plugins", "SPT_Runtime/user/mods/Hand", "SPT_Runtime/user/profiles"] {
                std::fs::create_dir_all(root.join(dir)).unwrap();
            }
            std::fs::write(root.join("EscapeFromTarkov.exe"), b"").unwrap();
            std::fs::write(root.join("SPT_Runtime/SPT.Server.exe"), b"").unwrap();
            std::fs::write(root.join("SPT_Runtime/user/mods/Hand/Hand.dll"), b"x").unwrap();
            std::fs::write(root.join("SPT_Runtime/user/profiles/a.json"), b"{}").unwrap();
            if headless {
                std::fs::write(root.join("FikaHeadlessManager.exe"), b"").unwrap();
            }
            root.to_string_lossy().to_string()
        }

        fn manifest(&self, end: &str, id: &str, root: &str) {
            let dir = self.paths.manifest_dir(end);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(format!("{id}.json")), json!({ "id": id, "projectPath": root }).to_string()).unwrap();
        }

        fn ids(&self, end: &str) -> Vec<String> {
            let Ok(entries) = std::fs::read_dir(self.paths.manifest_dir(end)) else { return Vec::new() };
            let mut out: Vec<_> = entries.flatten().map(|e| e.file_name().to_string_lossy().replace(".json", "")).collect();
            out.sort();
            out
        }
    }

    impl Drop for Env {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    #[tokio::test]
    async fn records_follow_the_directory_when_the_role_changes() {
        let env = Env::new();
        let (play, fika) = (env.spt("Play", false), env.spt("Fika", true));
        env.manifest("main", "m1", &play);
        env.manifest("headless", "f1", &fika);
        env.manifest("headless", "gone", r"X:\Old");
        profile_backup::backup_profiles(&env.paths, "headless", Path::new(&fika), "测试").await.unwrap().unwrap();
        let mut config = Config { main_path: play.clone(), headless_path: fika.clone(), remote_server: true, remote_address: "10.0.0.2:6969".into(), ..Default::default() };
        let fika_end = crate::config::require_project(&config, "headless").unwrap();
        let link = Link { id: Source::Forge(7), name: "Hand".into(), version: "1.0.0".into(), file: String::new() };
        crate::links::link(&env.paths, &[crate::links::Target { project: fika_end, component: "server".into(), key: "Hand".into() }], &link).await.unwrap();

        to_server(&env.paths, &mut config, &fika).await.unwrap();
        assert_eq!((config.main_path.as_str(), config.headless_path.as_str()), (fika.as_str(), ""));
        assert!(config.server_only && config.headless_enabled && !config.remote_server);
        assert_eq!((env.ids("main"), env.ids("headless")), (vec!["f1".to_string(), "m1".into()], vec!["gone".to_string()]));
        assert_eq!(profile_backup::list(&env.paths, "main").await.len(), 1);
        let server = crate::config::require_project(&config, "main").unwrap();
        assert!(crate::links::read_end(&env.paths, &server).await.unwrap().find("server", "Hand", "").is_some());

        to_play(&env.paths, &mut config, &play).await.unwrap();
        assert_eq!((config.main_path.as_str(), config.headless_path.as_str(), config.server_only), (play.as_str(), fika.as_str(), false));
        assert_eq!((env.ids("main"), env.ids("headless")), (vec!["m1".to_string()], vec!["f1".to_string(), "gone".into()]));
        assert_eq!((profile_backup::list(&env.paths, "main").await.len(), profile_backup::list(&env.paths, "headless").await.len()), (0, 1));
        let fika_end = crate::config::require_project(&config, "headless").unwrap();
        assert!(crate::links::read_end(&env.paths, &fika_end).await.unwrap().find("server", "Hand", "").is_some());
    }

    #[tokio::test]
    async fn one_directory_can_go_both_ways() {
        let env = Env::new();
        let only = env.spt("SPT", true);
        env.manifest("main", "m1", &only);
        let mut config = Config { main_path: only.clone(), ..Default::default() };
        to_server(&env.paths, &mut config, &only).await.unwrap();
        assert!(config.server_only);
        // 换回来时选的还是它：仍然是一个目录，记录不动
        to_play(&env.paths, &mut config, &only).await.unwrap();
        assert_eq!((config.main_path.as_str(), config.headless_path.as_str()), (only.as_str(), ""));
        assert!(!config.server_only && !config.headless_enabled);
        assert_eq!(env.ids("main"), ["m1"]);
    }

    #[tokio::test]
    async fn only_directories_with_a_server_are_accepted() {
        let env = Env::new();
        let full = env.spt("SPT", false);
        let bare = env.base.join("Client");
        std::fs::create_dir_all(bare.join("BepInEx")).unwrap();
        let mut config = Config::default();
        assert!(to_server(&env.paths, &mut config, &bare.to_string_lossy()).await.unwrap_err().error.contains("没有找到 SPT 服务端"));
        assert!(to_server(&env.paths, &mut config, r"\\203.0.113.7\Games\SPT").await.unwrap_err().error.contains("别的电脑"));
        assert!(!config.server_only && config.main_path.is_empty());
        let seen = inspect(&full).await;
        assert_eq!((seen["problem"].as_str(), seen["share"].as_str()), (Some(""), Some("")));
        assert!(seen["fika"].is_null() && seen["headless"].is_null());
        assert_ne!(inspect(&bare.to_string_lossy()).await["problem"], "");
        // 没有 Headless 也能当服务器，只是不启动它
        to_server(&env.paths, &mut config, &full).await.unwrap();
        assert!(config.server_only && !config.headless_enabled);
        assert!(describe(&config).starts_with("只当服务器"));
    }
}
