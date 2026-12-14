//! 查找本机已安装的 SPT。
//!
//! 官方安装器（SPTInstaller.exe）在安装器界面里让用户自选安装目录（官方推荐 `C:\Games\SPT`），
//! 管理器无从得知装到了哪里；以前只能让用户安装后自己再选一次目录，忘了选就会一直显示「未设置」。
//! 这里按常见位置做有限深度的扫描，找出带 SPT 服务端的游戏目录，供「安装 SPT」页一键设为主端。
//!
//! 识别规则与 `detect.rs` 一致：游戏根目录有 `EscapeFromTarkov.exe`，且服务端在
//! `SPT_Runtime\`（4.1.x、5.0 测试版）或 `SPT\`（4.0.x）下。旧版 3.x 的服务端在游戏根目录，
//! 本管理器不支持，单独标记为 legacy 而不提供「设为主端」。

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// 扫描时跳过的系统目录（小写）。
const SKIP_DIRS: &[&str] = &[
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "$recycle.bin",
    "system volume information",
    "recovery",
    "perflogs",
    "msocache",
    "$windows.~bt",
    "$windows.~ws",
    "$winreagent",
    "config.msi",
    "intel",
    "amd",
    "nvidia",
    "node_modules",
    ".git",
];

/// 名字里带这些词的目录多半是放游戏的上级目录，会再往下找一层。
const CONTAINER_HINTS: &[&str] = &["game", "spt", "tarkov", "eft", "escape", "游戏", "塔科夫", "steam"];

/// 单次扫描最多检查的目录数，避免在超大磁盘上卡住。
const MAX_VISITS: usize = 6000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallKind {
    /// SPT 4.x / 5.0：服务端在 SPT_Runtime 或 SPT 子目录
    Modern,
    /// SPT 3.x：服务端在游戏根目录（管理器不支持）
    Legacy,
}

/// 目录是不是一个 SPT 游戏目录。
pub fn install_kind(dir: &Path) -> Option<InstallKind> {
    if !dir.join("EscapeFromTarkov.exe").is_file() {
        return None;
    }
    if ["SPT_Runtime", "SPT"].iter().any(|base| dir.join(base).join("SPT.Server.exe").is_file()) {
        return Some(InstallKind::Modern);
    }
    if dir.join("SPT.Server.exe").is_file() || dir.join("Aki.Server.exe").is_file() {
        return Some(InstallKind::Legacy);
    }
    None
}

fn is_skipped(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.starts_with('$') || lower.starts_with('.') || SKIP_DIRS.contains(&lower.as_str())
}

fn looks_like_container(name: &str) -> bool {
    let lower = name.to_lowercase();
    CONTAINER_HINTS.iter().any(|h| lower.contains(h))
}

fn child_dirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    read.flatten()
        .filter(|e| crate::util::entry_type_sync(e).map(|t| t.is_dir()).unwrap_or(false))
        .filter(|e| !is_skipped(&e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .collect()
}

/// 要扫描的根：各磁盘根目录，以及用户的桌面、下载、文档目录。
pub fn default_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = (b'A'..=b'Z')
        .map(|c| PathBuf::from(format!("{}:\\", c as char)))
        .filter(|p| p.is_dir())
        .collect();
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for sub in ["Desktop", "Downloads", "Documents", "Games"] {
            let p = home.join(sub);
            if p.is_dir() {
                roots.push(p);
            }
        }
    }
    roots
}

/// 在给定的根下查找 SPT 游戏目录：根的子目录都检查；名字像「游戏 / SPT / 塔科夫」的
/// 容器目录再往下找两层（如 `D:\Games\SPT\4.1`）。返回 (路径, 类型)，按发现顺序去重。
pub fn scan(roots: &[PathBuf]) -> Vec<(PathBuf, InstallKind)> {
    let mut found: Vec<(PathBuf, InstallKind)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut visits = 0usize;
    // (目录, 是否扫描根, 还能往下探的层数)
    let mut stack: Vec<(PathBuf, bool, u8)> = roots.iter().rev().map(|r| (r.clone(), true, 1)).collect();
    while let Some((dir, is_root, remaining)) = stack.pop() {
        if visits >= MAX_VISITS {
            break;
        }
        visits += 1;
        let key = crate::util::win_key(&dir.to_string_lossy());
        if !seen.insert(key) {
            continue;
        }
        if let Some(kind) = install_kind(&dir) {
            found.push((dir, kind));
            continue; // 游戏目录里面不会再嵌一个游戏目录
        }
        if remaining == 0 {
            continue;
        }
        for child in child_dirs(&dir).into_iter().rev() {
            // 根的直接子目录都检查一次；其中像「Games / SPT / 塔科夫」的容器目录再往下两层
            let next = if is_root {
                let name = child.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                if looks_like_container(&name) { 2 } else { 0 }
            } else {
                remaining - 1
            };
            stack.push((child, false, next));
        }
    }
    found
}

/// 目录的创建时间（毫秒）；拿不到时用修改时间。复制安装会保留文件的修改时间，
/// 所以判断「刚装好」看的是目录本身的创建时间。
pub fn created_ms(dir: &Path) -> i64 {
    let Ok(meta) = std::fs::metadata(dir) else { return 0 };
    meta.created()
        .or_else(|_| meta.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("spt-mm-discover-{tag}-{}", crate::util::uid()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn recognises_each_layout() {
        let root = temp_dir("kinds");
        let v41 = root.join("v41");
        touch(&v41.join("EscapeFromTarkov.exe"));
        touch(&v41.join("SPT_Runtime").join("SPT.Server.exe"));
        let v40 = root.join("v40");
        touch(&v40.join("EscapeFromTarkov.exe"));
        touch(&v40.join("SPT").join("SPT.Server.exe"));
        let v311 = root.join("v311");
        touch(&v311.join("EscapeFromTarkov.exe"));
        touch(&v311.join("SPT.Server.exe"));
        let vanilla = root.join("vanilla");
        touch(&vanilla.join("EscapeFromTarkov.exe"));
        assert_eq!(install_kind(&v41), Some(InstallKind::Modern));
        assert_eq!(install_kind(&v40), Some(InstallKind::Modern));
        assert_eq!(install_kind(&v311), Some(InstallKind::Legacy));
        assert_eq!(install_kind(&vanilla), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scans_drive_children_and_game_containers() {
        let root = temp_dir("scan");
        // 根的直接子目录
        let direct = root.join("SPT");
        touch(&direct.join("EscapeFromTarkov.exe"));
        touch(&direct.join("SPT_Runtime").join("SPT.Server.exe"));
        // Games\SPT\4.1：容器目录下两层
        let nested = root.join("Games").join("SPT").join("4.1");
        touch(&nested.join("EscapeFromTarkov.exe"));
        touch(&nested.join("SPT_Runtime").join("SPT.Server.exe"));
        // 普通目录下的深层游戏目录不扫描
        let deep = root.join("Work").join("a").join("b");
        touch(&deep.join("EscapeFromTarkov.exe"));
        touch(&deep.join("SPT_Runtime").join("SPT.Server.exe"));
        let found: Vec<PathBuf> = scan(std::slice::from_ref(&root)).into_iter().map(|(p, _)| p).collect();
        assert!(found.contains(&direct), "{found:?}");
        assert!(found.contains(&nested), "{found:?}");
        assert!(!found.contains(&deep), "{found:?}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
