//! 通用工具：与旧 Node 实现的命名/路径/文件语义保持一致。

use crate::error::{AppError, AppResult};
use md5::Md5;
use sha2::{Digest, Sha256, Sha512};
use std::io::SeekFrom;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

pub const APP_VERSION: &str = "2.14.3";

/// 16 位十六进制随机 id（对应旧实现 crypto.randomBytes(8).toString('hex')）。
pub fn uid() -> String {
    Uuid::new_v4().simple().to_string()[..16].to_string()
}

/// 32 位十六进制随机 token。
pub fn token32() -> String {
    Uuid::new_v4().simple().to_string()
}

pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// 与前端/旧后端共用的键归一化：小写、去掉 .dll 后缀、只保留字母数字与 CJK。
pub fn norm_key(value: &str) -> String {
    let lower = value.to_lowercase();
    let trimmed = lower.strip_suffix(".dll").unwrap_or(&lower);
    trimmed
        .chars()
        .filter(|c| {
            c.is_ascii_alphanumeric() || {
                let code = *c as u32;
                (0x4e00..=0x9fff).contains(&code)
            }
        })
        .collect()
}

/// 文件名净化：替换 Windows 非法字符。
pub fn sanitize_name(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().to_string();
    if trimmed.is_empty() { "mod".to_string() } else { trimmed }
}

/// Windows 路径比较用的小写形式。
pub fn win_key(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    path.replace('/', "\\").to_lowercase()
}

pub fn path_exists(path: &Path) -> bool {
    path.exists()
}

pub async fn path_exists_async(path: impl AsRef<Path>) -> bool {
    tokio::fs::metadata(path.as_ref()).await.is_ok()
}

/// 目标必须位于 root 内（等于 root 或为其子路径）。
pub fn assert_inside(root: &Path, target: &Path) -> AppResult<PathBuf> {
    let root_abs = normalize_path(root);
    let target_abs = normalize_path(target);
    if target_abs == root_abs || is_under(&root_abs, &target_abs) {
        return Ok(target_abs);
    }
    Err(AppError::new(format!("路径越界: {}", target.display())))
}

/// `child` 是否位于 `root` 之下（大小写不敏感，Windows 语义）。
pub fn is_under(root: &Path, child: &Path) -> bool {
    let r = win_key(&root.to_string_lossy());
    let c = win_key(&child.to_string_lossy());
    c.starts_with(&(r + "\\"))
}

/// 解析为绝对路径，不做符号链接求值。
pub fn normalize_path(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(path)
    };
    let mut out = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// 与旧实现相同的包含判断：b 是否在 a 内（含相等）。
pub fn contains(a: &Path, b: &Path) -> bool {
    let a = normalize_path(a);
    let b = normalize_path(b);
    a == b || is_under(&a, &b)
}

pub async fn read_json_safe(path: impl AsRef<Path>) -> Option<serde_json::Value> {
    let bytes = tokio::fs::read(path.as_ref()).await.ok()?;
    serde_json::from_slice::<serde_json::Value>(&bytes).ok()
}

pub async fn write_json(path: impl AsRef<Path>, value: &serde_json::Value) -> AppResult<()> {
    if let Some(parent) = path.as_ref().parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let text = serde_json::to_string_pretty(value)?;
    tokio::fs::write(path.as_ref(), text).await?;
    Ok(())
}

/// 原子写入：先写临时文件再改名。
pub async fn write_json_atomic(path: impl AsRef<Path>, value: &serde_json::Value) -> AppResult<()> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let temp = path.with_extension(format!("{}.tmp", uid()));
    tokio::fs::write(&temp, serde_json::to_string(value)?).await?;
    tokio::fs::rename(&temp, path).await?;
    Ok(())
}

pub async fn rmrf(path: impl AsRef<Path>) {
    let _ = tokio::fs::remove_dir_all(path.as_ref()).await;
    let _ = tokio::fs::remove_file(path.as_ref()).await;
}

/// 递归删除空目录（只删除完全为空的目录）。
pub async fn prune_empty_dirs(dir: &Path) {
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(e) => e,
        Err(_) => return,
    };
    let mut dirs = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        if entry.file_type().await.map(|t| t.is_dir()).unwrap_or(false) {
            dirs.push(entry.path());
        }
    }
    drop(entries);
    for d in dirs {
        Box::pin(prune_empty_dirs(&d)).await;
    }
    if let Ok(mut again) = tokio::fs::read_dir(dir).await {
        if again.next_entry().await.ok().flatten().is_none() {
            let _ = tokio::fs::remove_dir(dir).await;
        }
    }
}

/// 从 file_or_dir 向上删除空目录，直到 stop_dir（不含）。
pub async fn remove_empty_parents_up_to(file_or_dir: &Path, stop_dir: &Path) {
    let stop = normalize_path(stop_dir);
    let mut cur = normalize_path(file_or_dir);
    while is_under(&stop, &cur) {
        let Some(parent) = cur.parent().map(|p| p.to_path_buf()) else { break };
        if parent == stop {
            break;
        }
        match tokio::fs::read_dir(&parent).await {
            Ok(mut entries) => match entries.next_entry().await {
                Ok(None) => {
                    if tokio::fs::remove_dir(&parent).await.is_err() {
                        break;
                    }
                }
                _ => break,
            },
            Err(_) => break,
        }
        cur = parent;
    }
}

/// 递归统计目录大小与文件数。
pub async fn dir_size_and_count(dir: &Path) -> (u64, u64) {
    let mut size = 0u64;
    let mut count = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(mut entries) = tokio::fs::read_dir(&current).await else { continue };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let Ok(kind) = entry.file_type().await else { continue };
            if kind.is_dir() {
                stack.push(entry.path());
            } else if kind.is_file() {
                if let Ok(meta) = entry.metadata().await {
                    size += meta.len();
                    count += 1;
                }
            }
        }
    }
    (size, count)
}

/// 递归复制目录，覆盖同名文件，把相对 root 的路径写入 written。
pub async fn copy_tree(src: &Path, dst_base: &Path, root_base: &Path, written: &mut Vec<String>) -> AppResult<()> {
    tokio::fs::create_dir_all(dst_base).await?;
    let mut entries = tokio::fs::read_dir(src).await?;
    while let Some(entry) = entries.next_entry().await? {
        let kind = entry.file_type().await?;
        let from = entry.path();
        let to = dst_base.join(entry.file_name());
        if kind.is_dir() {
            Box::pin(copy_tree(&from, &to, root_base, written)).await?;
        } else if kind.is_file() {
            if let Some(parent) = to.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            copy_file_retry_dxgi(&from, &to).await?;
            written.push(relative_string(root_base, &to));
        }
    }
    Ok(())
}

/// 安全软件（360 等）可能短暂拦截 dxgi.dll 等 DLL 劫持注入点文件的创建/写入。
/// 失败时按 300ms/600ms/1200ms 退避重试，之后把错误原样返回。
pub async fn copy_file_retry_dxgi(from: &Path, to: &Path) -> AppResult<()> {
    let mut last_err: Option<std::io::Error> = None;
    let mut delay_ms = 300u64;
    for _ in 0..4 {
        match tokio::fs::copy(&from, &to).await {
            Ok(_) => return Ok(()),
            Err(err) => {
                last_err = Some(err);
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                delay_ms *= 2;
            }
        }
    }
    Err(AppError::new(format!(
        "复制文件失败 {}: {}",
        to.display(),
        last_err.map(|e| e.to_string()).unwrap_or_default()
    )))
}

/// 相对路径字符串（与 Node path.relative 一致，使用反斜杠）。
pub fn relative_string(root: &Path, target: &Path) -> String {
    let root = normalize_path(root);
    let target = normalize_path(target);
    match target.strip_prefix(&root) {
        Ok(rel) => rel.to_string_lossy().to_string(),
        Err(_) => target.to_string_lossy().to_string(),
    }
}

/// 读取文件末尾 n 字节并按 UTF-8 解码（容错）。
pub async fn read_tail(path: &Path, n: usize) -> String {
    let Ok(mut file) = tokio::fs::File::open(path).await else { return String::new() };
    let Ok(meta) = file.metadata().await else { return String::new() };
    let size = meta.len();
    let start = size.saturating_sub(n as u64);
    if file.seek(SeekFrom::Start(start)).await.is_err() {
        return String::new();
    }
    let mut buf = Vec::with_capacity((size - start) as usize);
    if file.read_to_end(&mut buf).await.is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&buf).to_string()
}

/// 运行外部程序并返回 stdout（失败时把 stderr 当作错误消息）。
pub fn run_file(exe: &str, args: &[String], cwd: Option<&Path>, envs: &[(String, String)]) -> AppResult<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new(exe);
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.creation_flags(CREATE_NO_WINDOW);
    let output = cmd.output().map_err(|e| AppError::new(format!("无法运行 {exe}: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let message = if stderr.is_empty() {
            format!("{exe} 退出码 {:?}", output.status.code())
        } else {
            stderr.chars().take(1500).collect()
        };
        return Err(AppError::new(message));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn md5_base64(bytes: &[u8]) -> String {
    use base64::Engine;
    let mut hasher = Md5::new();
    hasher.update(bytes);
    base64::engine::general_purpose::STANDARD.encode(hasher.finalize())
}

pub async fn md5_base64_file(path: &Path) -> AppResult<String> {
    use base64::Engine;
    let mut file = tokio::fs::File::open(path).await?;
    let mut hasher = Md5::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(base64::engine::general_purpose::STANDARD.encode(hasher.finalize()))
}

pub async fn sha256_hex_file(path: &Path) -> AppResult<String> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub async fn sha512_hex_file(path: &Path) -> AppResult<String> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut hasher = Sha512::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// 去除 JSON 中的 // 与 /* */ 注释（保留字符串内容）。
pub fn strip_json_comments(input: &str) -> String {
    let bytes: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    let len = bytes.len();
    while i < len {
        let c = bytes[i];
        if c == '"' {
            out.push(c);
            i += 1;
            while i < len {
                let ch = bytes[i];
                out.push(ch);
                if ch == '\\' {
                    if i + 1 < len {
                        out.push(bytes[i + 1]);
                        i += 2;
                        continue;
                    }
                } else if ch == '"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < len && bytes[i + 1] == '/' {
            while i < len && bytes[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < len && bytes[i + 1] == '*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == '*' && bytes[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// 拒绝经过符号链接/交接点的路径。
pub async fn no_links(path: &Path) -> AppResult<()> {
    let mut at = normalize_path(path);
    loop {
        if let Ok(meta) = tokio::fs::symlink_metadata(&at).await {
            if meta.file_type().is_symlink() {
                return Err(AppError::new(format!("安装路径不可经过符号链接或交接点: {}", at.display())));
            }
        }
        match at.parent() {
            Some(parent) if parent != at => at = parent.to_path_buf(),
            _ => break,
        }
    }
    Ok(())
}

/// 判断是否为 Windows 目录交接点/重解析点。
pub fn is_reparse_point(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    match std::fs::symlink_metadata(path) {
        Ok(meta) => meta.file_attributes() & 0x400 != 0,
        Err(_) => false,
    }
}

/// 目录是否为空。
pub async fn dir_is_empty(path: &Path) -> bool {
    match tokio::fs::read_dir(path).await {
        Ok(mut entries) => matches!(entries.next_entry().await, Ok(None)),
        Err(_) => true,
    }
}
