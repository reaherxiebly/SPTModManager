//! 配置读写：固定两端（main / headless），含旧版 projects[] 迁移。
//!
//! 这台电脑只当服务器时（`server_only`）只有一个目录，放在 `main_path` 里：服务端和 Headless 都从那里运行，
//! 界面上叫「服务器」，没有启动器和游戏。

use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DISPLAY_MODES: [(&str, u32); 3] =
    [("fullscreen", 0), ("borderless", 1), ("windowed", 3)];

fn default_headless_policy() -> String {
    "stop".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(rename = "mainPath", default)]
    pub main_path: String,
    #[serde(rename = "headlessEnabled", default)]
    pub headless_enabled: bool,
    #[serde(rename = "headlessPath", default)]
    pub headless_path: String,
    #[serde(rename = "headlessOnGameExit", default = "default_headless_policy")]
    pub headless_on_game_exit: String,
    #[serde(rename = "archiveDir", default)]
    pub archive_dir: String,
    #[serde(rename = "displayMode", default)]
    pub display_mode: String,
    /// 下载代理："" = 跟随系统代理，"direct" = 直连，其余为 HTTP 代理地址。
    #[serde(rename = "downloadProxy", default)]
    pub download_proxy: String,
    /// GitHub 加速镜像前缀（可选）。
    #[serde(rename = "githubMirror", default)]
    pub github_mirror: String,
    /// 启动时检查已关联 Forge 的模组有没有新版本。
    #[serde(rename = "checkModUpdates", default = "default_true")]
    pub check_mod_updates: bool,
    /// 这台电脑只当服务器，不在上面玩：`main_path` 是服务器目录，没有 Fika 端。
    #[serde(rename = "serverOnly", default)]
    pub server_only: bool,
    /// 启动游戏时连别的电脑上的服务端，不在本机启动。
    #[serde(rename = "remoteServer", default)]
    pub remote_server: bool,
    /// 那台服务端的地址（`主机:端口`）。关掉 `remote_server` 后仍留着，下次不用重填。
    #[serde(rename = "remoteAddress", default)]
    pub remote_address: String,
}

fn default_true() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Self {
            main_path: String::new(),
            headless_enabled: false,
            headless_path: String::new(),
            headless_on_game_exit: default_headless_policy(),
            archive_dir: String::new(),
            display_mode: String::new(),
            download_proxy: String::new(),
            github_mirror: String::new(),
            check_mod_updates: true,
            server_only: false,
            remote_server: false,
            remote_address: String::new(),
        }
    }
}

impl Config {
    /// 正在连的别的电脑上的服务端；服务端在本机时为空
    pub fn remote(&self) -> &str {
        if self.remote_server { &self.remote_address } else { "" }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
}

pub async fn load_config(paths: &Paths) -> Config {
    let raw = crate::util::read_json_safe(&paths.config_path).await;
    let mut config = match raw {
        Some(value) => {
            // 旧版 projects[] 迁移
            if let Some(projects) = value.get("projects").and_then(|p| p.as_array()) {
                let main = projects.iter().find(|p| {
                    p.get("type").and_then(|t| t.as_str()).unwrap_or("") != "headless"
                });
                let head = projects.iter().find(|p| {
                    p.get("type").and_then(|t| t.as_str()).unwrap_or("") == "headless"
                });
                Config {
                    main_path: main
                        .and_then(|p| p.get("path"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    headless_enabled: head.is_some(),
                    headless_path: head
                        .and_then(|p| p.get("path"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    headless_on_game_exit: default_headless_policy(),
                    archive_dir: value
                        .get("archiveDir")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    display_mode: String::new(),
                    download_proxy: String::new(),
                    github_mirror: String::new(),
                    check_mod_updates: true,
                    ..Config::default()
                }
            } else {
                serde_json::from_value(value).unwrap_or_default()
            }
        }
        None => Config::default(),
    };
    if !["stop", "pause", "none"].contains(&config.headless_on_game_exit.as_str()) {
        config.headless_on_game_exit = default_headless_policy();
    }
    config.archive_dir = config.archive_dir.trim().to_string();
    // 旧版本会自动把不存在的 <app_dir>\downloads 写进配置；若目录从未创建则自动清空，已存在则保留。
    if !config.archive_dir.is_empty() {
        let configured = crate::util::normalize_path(Path::new(&config.archive_dir));
        let legacy_default = crate::util::normalize_path(&paths.app_dir.join("downloads"));
        if crate::util::win_key(&configured.to_string_lossy())
            == crate::util::win_key(&legacy_default.to_string_lossy())
            && !configured.is_dir()
        {
            config.archive_dir.clear();
        }
    }
    if !DISPLAY_MODES.iter().any(|(name, _)| *name == config.display_mode) {
        config.display_mode = String::new();
    }
    config.download_proxy = crate::download::normalize_proxy(&config.download_proxy).unwrap_or_default();
    config.github_mirror = crate::download::normalize_mirror(&config.github_mirror).unwrap_or_default();
    config.remote_address = crate::remote::parse_address(&config.remote_address).unwrap_or_default();
    settle_role(&mut config);
    config
}

/// 压缩包目录是否已设置且在磁盘上实际存在。
pub fn archive_dir_exists(config: &Config) -> bool {
    let trimmed = config.archive_dir.trim();
    !trimmed.is_empty() && Path::new(trimmed).is_dir()
}

/// 校验并取出可用的模组压缩包目录（未设置或失效时返回明确中文错误）。
pub fn require_archive_dir(config: &Config) -> AppResult<PathBuf> {
    let trimmed = config.archive_dir.trim();
    if trimmed.is_empty() {
        return Err(AppError::new("尚未设置模组压缩包目录，请先在「模组 → 压缩包」选择一个文件夹"));
    }
    let dir = crate::util::normalize_path(Path::new(trimmed));
    if dir.is_file() {
        return Err(AppError::new(format!("模组压缩包路径不是文件夹: {}", dir.display())));
    }
    if !dir.is_dir() {
        return Err(AppError::new(format!("模组压缩包目录不存在: {}，请重新选择目录", dir.display())));
    }
    Ok(dir)
}

/// 几个互斥的设置只留一个：只当服务器时没有 Fika 端，也不会去连别的服务端
fn settle_role(config: &mut Config) {
    config.server_only &= !config.main_path.is_empty();
    if config.server_only {
        config.headless_path.clear();
        config.remote_server = false;
    }
}

pub async fn save_config(paths: &Paths, config: &Config) -> AppResult<()> {
    tokio::fs::create_dir_all(&paths.data_dir).await?;
    let text = serde_json::to_string_pretty(config)?;
    tokio::fs::write(&paths.config_path, text).await?;
    Ok(())
}

/// 从配置中取出某一端（未设置时返回 None）。
pub fn project_from_config(config: &Config, which: &str) -> Option<Project> {
    if which == "main" && !config.main_path.is_empty() {
        return Some(Project {
            id: "main".to_string(),
            name: if config.server_only { "服务器" } else { "主端" }.to_string(),
            path: config.main_path.clone(),
            kind: "main".to_string(),
        });
    }
    if which == "headless" && !config.headless_path.is_empty() {
        return Some(Project {
            id: "headless".to_string(),
            name: "Fika 端".to_string(),
            path: config.headless_path.clone(),
            kind: "headless".to_string(),
        });
    }
    None
}

pub fn list_projects(config: &Config) -> Vec<Project> {
    ["main", "headless"]
        .iter()
        .filter_map(|which| project_from_config(config, which))
        .collect()
}

pub fn require_project(config: &Config, which: &str) -> AppResult<Project> {
    project_from_config(config, which).ok_or_else(|| {
        if which == "main" {
            crate::error::AppError::new("未设置主端目录")
        } else {
            crate::error::AppError::new("Headless 端未启用或未设置")
        }
    })
}

/// Headless 从哪个目录运行：只当服务器时就是服务器目录，否则是 Fika 端。
pub fn headless_host(config: &Config) -> AppResult<Project> {
    require_project(config, if config.server_only { "main" } else { "headless" })
}

pub fn display_mode_value(config: &Config) -> Option<u32> {
    DISPLAY_MODES
        .iter()
        .find(|(name, _)| *name == config.display_mode)
        .map(|(_, value)| *value)
}

pub fn other_which(which: &str) -> &'static str {
    if which == "main" {
        "headless"
    } else {
        "main"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_only_computer_has_one_directory() {
        let mut config = Config {
            main_path: r"D:\SPT-Server".into(),
            headless_path: r"D:\Fika".into(),
            server_only: true,
            remote_server: true,
            remote_address: "192.168.1.20:6969".into(),
            ..Default::default()
        };
        settle_role(&mut config);
        assert_eq!((config.headless_path.as_str(), config.remote()), ("", ""));
        assert_eq!(list_projects(&config).iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["服务器"]);
        assert_eq!(headless_host(&config).unwrap().path, r"D:\SPT-Server");
        // 目录没设好就不算只当服务器，否则首次使用的界面出不来
        config.main_path.clear();
        settle_role(&mut config);
        assert!(!config.server_only);
        assert!(headless_host(&config).is_err());
    }

    #[tokio::test]
    async fn archive_dir_has_no_preset_and_clears_missing_legacy_default() {
        let root = std::env::temp_dir().join(format!("spt-config-{}", crate::util::uid()));
        let paths = Paths::new(root.join("app"), root.join("data"));

        // 无配置文件时为空
        let fresh = load_config(&paths).await;
        assert_eq!(fresh.archive_dir, "");
        assert!(!archive_dir_exists(&fresh));
        assert!(require_archive_dir(&fresh).unwrap_err().error.contains("尚未设置"));

        // 旧配置写入了不存在的 <app_dir>\downloads：读取时自动清空
        let legacy = paths.app_dir.join("downloads");
        save_config(&paths, &Config { archive_dir: legacy.to_string_lossy().to_string(), ..Default::default() }).await.unwrap();
        let cleaned = load_config(&paths).await;
        assert_eq!(cleaned.archive_dir, "");
        assert!(!archive_dir_exists(&cleaned));

        // 若 <app_dir>\downloads 实际存在：完整保留
        std::fs::create_dir_all(&legacy).unwrap();
        save_config(&paths, &Config { archive_dir: legacy.to_string_lossy().to_string(), ..Default::default() }).await.unwrap();
        let kept = load_config(&paths).await;
        assert_eq!(kept.archive_dir, legacy.to_string_lossy());
        assert!(archive_dir_exists(&kept));
        assert!(require_archive_dir(&kept).is_ok());

        // 用户自选但已被删除的目录：保留原字符串以提示重选，且 require_archive_dir 明确报错
        let custom_missing = root.join("custom-missing");
        save_config(&paths, &Config { archive_dir: custom_missing.to_string_lossy().to_string(), ..Default::default() }).await.unwrap();
        let missing = load_config(&paths).await;
        assert_eq!(missing.archive_dir, custom_missing.to_string_lossy());
        assert!(!archive_dir_exists(&missing));
        assert!(require_archive_dir(&missing).unwrap_err().error.contains("不存在"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
