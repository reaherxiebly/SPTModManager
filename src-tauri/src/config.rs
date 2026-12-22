//! 配置读写：固定两端（main / headless），含旧版 projects[] 迁移。

use crate::error::AppResult;
use crate::paths::Paths;
use serde::{Deserialize, Serialize};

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
        }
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
    if config.archive_dir.is_empty() {
        config.archive_dir = paths.default_archive_dir().to_string_lossy().to_string();
    }
    if !DISPLAY_MODES.iter().any(|(name, _)| *name == config.display_mode) {
        config.display_mode = String::new();
    }
    config.download_proxy = crate::download::normalize_proxy(&config.download_proxy).unwrap_or_default();
    config.github_mirror = crate::download::normalize_mirror(&config.github_mirror).unwrap_or_default();
    config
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
            name: "主端".to_string(),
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
