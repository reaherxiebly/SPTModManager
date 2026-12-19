//! 数据目录解析：便携模式优先，其次用户数据目录。

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Paths {
    pub app_dir: PathBuf,
    pub data_dir: PathBuf,
    pub config_path: PathBuf,
    pub temp_root: PathBuf,
    pub manifest_root: PathBuf,
    /// 进行中的模组安装：日志与被覆盖文件的备份。不放在 temp 里，避免没恢复就被当作过期文件清掉。
    pub transaction_root: PathBuf,
    /// 持久化应用日志与崩溃日志目录（仅本地保存，不主动上传）。
    pub log_root: PathBuf,
}

impl Paths {
    pub fn new(app_dir: PathBuf, data_dir: PathBuf) -> Self {
        let config_path = data_dir.join("config.json");
        let temp_root = data_dir.join("temp");
        let manifest_root = data_dir.join("manifests");
        let transaction_root = data_dir.join("transactions");
        let log_root = data_dir.join("logs");
        Self { app_dir, data_dir, config_path, temp_root, manifest_root, transaction_root, log_root }
    }

    pub fn manifest_dir(&self, project: &str) -> PathBuf {
        self.manifest_root.join(project)
    }

    pub fn default_archive_dir(&self) -> PathBuf {
        self.app_dir.join("downloads")
    }

    /// 解压时使用的 bsdtar：Windows 10+ 自带。
    pub fn tar() -> String {
        std::env::var("SPT_MM_TAR").unwrap_or_else(|_| "tar.exe".to_string())
    }

    pub async fn ensure(&self) {
        let _ = tokio::fs::create_dir_all(&self.data_dir).await;
        let _ = tokio::fs::create_dir_all(&self.temp_root).await;
        let _ = tokio::fs::create_dir_all(&self.manifest_root).await;
        let _ = tokio::fs::create_dir_all(&self.log_root).await;
    }

    /// 清理超过 24 小时的临时文件。
    pub async fn cleanup_temp(&self) {
        let Ok(mut entries) = tokio::fs::read_dir(&self.temp_root).await else { return };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let Ok(meta) = entry.metadata().await else { continue };
            let Ok(modified) = meta.modified() else { continue };
            if let Ok(elapsed) = modified.elapsed() {
                if elapsed.as_secs() > 24 * 3600 {
                    crate::util::rmrf(entry.path()).await;
                }
            }
        }
    }
}

/// 决定数据目录：环境变量 > 便携 data 目录 > 用户数据目录。
pub fn resolve_data_dir(app_dir: &Path, fallback: &Path) -> PathBuf {
    if let Ok(custom) = std::env::var("SPT_MM_DATA_DIR") {
        if !custom.trim().is_empty() {
            return crate::util::normalize_path(Path::new(&custom));
        }
    }
    let portable = app_dir.join("data");
    if portable.is_dir() {
        return portable;
    }
    fallback.to_path_buf()
}
