//! 通用工具：与旧 Node 实现的命名/路径/文件语义保持一致。

use crate::error::{AppError, AppResult};
use md5::Md5;
use sha2::{Digest, Sha256, Sha512};
use std::io::SeekFrom;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

pub const APP_VERSION: &str = "2.24.0";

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

/// 读取用户数据文件。文件不存在时用默认值；内容损坏时先另存一份 `*.bad.json` 再用默认值；
/// 其他读取失败（例如正被别的程序占用）直接报错，免得随后的保存用空数据覆盖原文件。
pub async fn load_json<T: serde::de::DeserializeOwned + Default>(path: &Path, what: &str) -> AppResult<T> {
    let bytes = match tokio::fs::read(path).await {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(err) => return Err(AppError::new(format!("读不到{what}，没有做任何改动，请稍后再试: {err}"))),
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Ok(value),
        Err(err) => {
            let backup = path.with_extension("bad.json");
            crate::applog::warn("data", format!("{what}已损坏，原文件另存为 {}: {err}", backup.display()));
            tokio::fs::copy(path, &backup).await?;
            Ok(T::default())
        }
    }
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

/// 游戏目录里的标准结构目录：卸载后即使变空也保留（BepInEx 与 SPT 依赖它们存在）。
const STRUCTURE_DIRS: &[&str] = &[
    "bepinex",
    "bepinex/plugins",
    "bepinex/patchers",
    "bepinex/plugins_disabled",
    "bepinex/patchers_disabled",
    "bepinex/config",
    "bepinex/core",
    "spt_runtime",
    "spt",
    "user",
    "user/mods",
    "user/dis_mods",
    "user/mods_disabled",
    "spt_runtime/user",
    "spt_runtime/user/mods",
    "spt_runtime/user/dis_mods",
    "spt_runtime/user/mods_disabled",
    "spt/user",
    "spt/user/mods",
    "spt/user/dis_mods",
    "spt/user/mods_disabled",
];

fn is_structure_dir(root: &Path, dir: &Path) -> bool {
    let Ok(rel) = dir.strip_prefix(root) else { return false };
    let key = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect::<Vec<_>>()
        .join("/");
    STRUCTURE_DIRS.contains(&key.as_str())
}

/// 从 file_or_dir 向上删除空目录，直到 stop_dir（不含）。遇到链接（交接点 / 符号链接）
/// 或 BepInEx\plugins、user\mods 等标准结构目录就停下。
pub async fn remove_empty_parents_up_to(file_or_dir: &Path, stop_dir: &Path) {
    let stop = normalize_path(stop_dir);
    let mut cur = normalize_path(file_or_dir);
    while is_under(&stop, &cur) {
        let Some(parent) = cur.parent().map(|p| p.to_path_buf()) else { break };
        if parent == stop || is_link(&parent) || is_structure_dir(&stop, &parent) {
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

/// 递归统计目录大小与文件数（跟随符号链接/交接点，限制深度防止成环）。
pub async fn dir_size_and_count(dir: &Path) -> (u64, u64) {
    let mut size = 0u64;
    let mut count = 0u64;
    let mut stack = vec![(dir.to_path_buf(), 0u32)];
    while let Some((current, depth)) = stack.pop() {
        if depth > MAX_FOLLOW_DEPTH {
            continue;
        }
        let Ok(mut entries) = tokio::fs::read_dir(&current).await else { continue };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let Some(kind) = entry_type(&entry).await else { continue };
            if kind.is_dir() {
                stack.push((entry.path(), depth + 1));
            } else if kind.is_file() {
                if let Ok(meta) = tokio::fs::metadata(entry.path()).await {
                    size += meta.len();
                    count += 1;
                }
            }
        }
    }
    (size, count)
}

/// 递归复制目录，覆盖同名文件，把相对 root 的路径写入 written。
/// 源目录里的符号链接/交接点会被跳过（用于解压出的压缩包等不可信来源）。
pub async fn copy_tree(src: &Path, dst_base: &Path, root_base: &Path, written: &mut Vec<String>) -> AppResult<()> {
    copy_tree_inner(src, dst_base, root_base, written, None).await
}

/// 同 `copy_tree`，但会跟随源目录里的符号链接/交接点，复制其指向的实际内容。
/// 用于用户本地的游戏目录、模组目录（可能用链接共享 BepInEx/plugins 等）。
pub async fn copy_tree_follow(src: &Path, dst_base: &Path, root_base: &Path, written: &mut Vec<String>) -> AppResult<()> {
    copy_tree_inner(src, dst_base, root_base, written, Some(0)).await
}

/// 跟随链接时的最大目录深度，防止链接成环导致无限递归。
const MAX_FOLLOW_DEPTH: u32 = 48;

async fn copy_tree_inner(
    src: &Path,
    dst_base: &Path,
    root_base: &Path,
    written: &mut Vec<String>,
    follow_depth: Option<u32>,
) -> AppResult<()> {
    if let Some(depth) = follow_depth {
        if depth > MAX_FOLLOW_DEPTH {
            return Err(AppError::new(format!("目录层级过深或链接成环: {}", src.display())));
        }
    }
    tokio::fs::create_dir_all(dst_base).await?;
    let mut entries = tokio::fs::read_dir(src).await?;
    while let Some(entry) = entries.next_entry().await? {
        let raw = entry.file_type().await?;
        let kind = if raw.is_symlink() && follow_depth.is_some() {
            match tokio::fs::metadata(entry.path()).await {
                Ok(meta) => meta.file_type(),
                Err(_) => continue, // 断开的链接
            }
        } else {
            raw
        };
        let from = entry.path();
        let to = dst_base.join(entry.file_name());
        if kind.is_dir() {
            Box::pin(copy_tree_inner(&from, &to, root_base, written, follow_depth.map(|d| d + 1))).await?;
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
    // 目标若是与其他目录共享的硬链接，先解除，避免把另一端一起改掉。
    break_hard_link(to);
    let mut last_err: Option<std::io::Error> = None;
    let mut delay_ms = if cfg!(test) { 10u64 } else { 300 };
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

/// 拒绝本身是符号链接/交接点的路径。
///
/// 只检查路径自身：上级目录是链接属于用户的正常布局（例如把 Games、AppData
/// 迁到其他磁盘后留下的交接点），由系统透明解析，不应拦截。
pub async fn no_links(path: &Path) -> AppResult<()> {
    let at = normalize_path(path);
    if let Ok(meta) = tokio::fs::symlink_metadata(&at).await {
        if meta.file_type().is_symlink() {
            return Err(AppError::new(format!(
                "该路径本身是符号链接或交接点，请改选它指向的实际目录: {}",
                at.display()
            )));
        }
    }
    Ok(())
}

/// 目录项的实际类型：符号链接/交接点按其指向解析；断开的链接返回 None。
pub async fn entry_type(entry: &tokio::fs::DirEntry) -> Option<std::fs::FileType> {
    let kind = entry.file_type().await.ok()?;
    if kind.is_symlink() {
        tokio::fs::metadata(entry.path()).await.ok().map(|m| m.file_type())
    } else {
        Some(kind)
    }
}

/// 同步版本的 `entry_type`。
pub fn entry_type_sync(entry: &std::fs::DirEntry) -> Option<std::fs::FileType> {
    let kind = entry.file_type().ok()?;
    if kind.is_symlink() {
        std::fs::metadata(entry.path()).ok().map(|m| m.file_type())
    } else {
        Some(kind)
    }
}

/// 路径本身是否为符号链接或交接点（不跟随）。
pub fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).map(|m| m.file_type().is_symlink()).unwrap_or(false)
}

/// 去掉 `canonicalize` 产生的 `\\?\` 前缀，得到普通 Win32 路径。
fn strip_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path
    }
}

/// 解析符号链接/交接点后的真实路径；路径尚不存在时解析最深的已存在上级再拼回剩余部分。
pub fn real_path(path: &Path) -> PathBuf {
    let abs = normalize_path(path);
    let mut existing = abs.clone();
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if let Ok(real) = std::fs::canonicalize(&existing) {
            let mut out = strip_verbatim(real);
            for part in rest.iter().rev() {
                out.push(part);
            }
            return out;
        }
        let Some(name) = existing.file_name().map(|n| n.to_os_string()) else { return abs };
        rest.push(name);
        if !existing.pop() {
            return abs;
        }
    }
}

/// 两个路径是否指向同一位置（字面相同，或解析链接后相同）。
pub fn same_location(a: &Path, b: &Path) -> bool {
    let (ka, kb) = (win_key(&a.to_string_lossy()), win_key(&b.to_string_lossy()));
    if ka.is_empty() || kb.is_empty() {
        return false;
    }
    let (na, nb) = (normalize_path(a), normalize_path(b));
    na == nb
        || win_key(&na.to_string_lossy()) == win_key(&nb.to_string_lossy())
        || win_key(&real_path(a).to_string_lossy()) == win_key(&real_path(b).to_string_lossy())
}

/// b 是否位于 a 之内或与 a 相同（同时按字面和解析链接后的真实路径判断）。
pub fn contains_real(a: &Path, b: &Path) -> bool {
    contains(a, b) || contains(&real_path(a), &real_path(b))
}

/// 文件在磁盘上的身份：（卷序列号，文件编号）与硬链接数。硬链接的各个名字身份相同。
pub fn file_identity(path: &Path) -> Option<((u32, u64), u32)> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    let file = std::fs::File::open(path).ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.ok()?;
    let index = ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64;
    Some(((info.dwVolumeSerialNumber, index), info.nNumberOfLinks.max(1)))
}

/// 文件的硬链接数（读取失败时返回 1）。
pub fn hard_link_count(path: &Path) -> u32 {
    file_identity(path).map(|(_, links)| links).unwrap_or(1)
}

/// 同一文件在本卷上的全部硬链接路径（含 `path` 自己）；文件系统不支持时为空。
pub fn hard_link_names(path: &Path) -> Vec<PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileNameW, FindNextFileNameW};
    let real = real_path(path);
    // 系统返回的是不带盘符的路径（`\Games\SPT\x.ini`），按真实路径的盘符拼回
    let Some(Component::Prefix(prefix)) = real.components().next() else { return Vec::new() };
    let volume = prefix.as_os_str().to_os_string();
    let wide: Vec<u16> = real.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut out = Vec::new();
    let mut push = |buf: &[u16], len: u32| {
        let end = buf.iter().take(len as usize).position(|c| *c == 0).unwrap_or(len as usize);
        let mut full = volume.clone();
        full.push(std::ffi::OsString::from_wide(&buf[..end]));
        out.push(PathBuf::from(full));
    };
    const CAP: usize = 32_768;
    let mut buf = vec![0u16; CAP];
    unsafe {
        let mut len = CAP as u32;
        let Ok(find) = FindFirstFileNameW(PCWSTR(wide.as_ptr()), 0, &mut len, PWSTR(buf.as_mut_ptr())) else {
            return Vec::new();
        };
        loop {
            push(&buf, len.min(CAP as u32));
            len = CAP as u32;
            if FindNextFileNameW(find, &mut len, PWSTR(buf.as_mut_ptr())).is_err() {
                break;
            }
        }
        let _ = FindClose(find);
    }
    out
}

/// 目标文件若与其他目录共享硬链接，先删除本目录这一份链接再写入，
/// 否则原地覆盖会同时改掉另一端（例如 Headless 实例与主端共享的根目录文件）。
/// 返回是否解除了硬链接。
pub fn break_hard_link(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return false };
    if !meta.is_file() || hard_link_count(path) <= 1 {
        return false;
    }
    std::fs::remove_file(path).is_ok()
}

/// 只删除链接本身（交接点、目录/文件符号链接），不触碰它指向的内容。
pub async fn remove_link(path: &Path) -> AppResult<()> {
    if tokio::fs::remove_dir(path).await.is_ok() {
        return Ok(());
    }
    tokio::fs::remove_file(path).await?;
    Ok(())
}

/// 移动文件或目录；跨磁盘（例如目录经交接点指向另一块盘）时改为复制后删除。
pub async fn move_path(src: &Path, dst: &Path) -> AppResult<()> {
    const ERROR_NOT_SAME_DEVICE: i32 = 17;
    match tokio::fs::rename(src, dst).await {
        Ok(()) => Ok(()),
        Err(err) if err.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE) => {
            if is_link(src) {
                return Err(AppError::new(format!(
                    "{} 是符号链接/交接点，且源与目标位于不同磁盘，无法移动；请手动处理该链接",
                    src.display()
                )));
            }
            let meta = tokio::fs::metadata(src).await?;
            if meta.is_dir() {
                let mut written = Vec::new();
                if let Err(err) = copy_tree_follow(src, dst, dst, &mut written).await {
                    let _ = tokio::fs::remove_dir_all(dst).await;
                    return Err(err);
                }
                tokio::fs::remove_dir_all(src).await?;
            } else {
                copy_file_retry_dxgi(src, dst).await?;
                tokio::fs::remove_file(src).await?;
            }
            Ok(())
        }
        Err(err) => Err(err.into()),
    }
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

#[cfg(all(test, windows))]
mod link_tests {
    use super::*;
    use crate::instances::create_junction;

    fn temp_root(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("spt-links-{tag}-{}", uid()))
    }

    #[tokio::test]
    async fn junction_ancestors_resolve_and_are_allowed() -> AppResult<()> {
        let root = temp_root("anc");
        let real = root.join("real");
        let link = root.join("link");
        tokio::fs::create_dir_all(real.join("SPT")).await?;
        tokio::fs::create_dir_all(&link).await?;
        create_junction(&real, &link)?;
        // 上级是交接点：允许；路径自身是交接点：拒绝
        assert!(no_links(&link.join("SPT")).await.is_ok());
        assert!(no_links(&link).await.is_err());
        assert!(is_link(&link) && !is_link(&real));
        // 真实路径解析（含尚不存在的子路径）
        let resolved = win_key(&real_path(&link.join("SPT").join("missing")).to_string_lossy());
        assert_eq!(resolved, win_key(&real_path(&real).join("SPT").join("missing").to_string_lossy()));
        assert!(!resolved.starts_with(r"\\?\"));
        assert!(same_location(&link, &real));
        assert!(!same_location(&link, &root));
        assert!(contains_real(&real, &link.join("SPT")));
        remove_link(&link).await?;
        assert!(real.join("SPT").exists(), "删除交接点不能删到真实目录");
        tokio::fs::remove_dir_all(root).await?;
        Ok(())
    }

    #[tokio::test]
    async fn copy_breaks_shared_hard_link() -> AppResult<()> {
        let root = temp_root("hard");
        tokio::fs::create_dir_all(&root).await?;
        let main = root.join("main.ini");
        let headless = root.join("headless.ini");
        let incoming = root.join("incoming.ini");
        tokio::fs::write(&main, b"main").await?;
        std::fs::hard_link(&main, &headless)?;
        tokio::fs::write(&incoming, b"new").await?;
        assert_eq!(hard_link_count(&headless), 2);
        copy_file_retry_dxgi(&incoming, &headless).await?;
        assert_eq!(tokio::fs::read(&headless).await?, b"new");
        assert_eq!(tokio::fs::read(&main).await?, b"main", "另一端的硬链接文件不应被改动");
        assert_eq!(hard_link_count(&main), 1);
        tokio::fs::remove_dir_all(root).await?;
        Ok(())
    }

    #[tokio::test]
    async fn copy_tree_follow_copies_linked_dirs() -> AppResult<()> {
        let root = temp_root("tree");
        let shared = root.join("shared");
        let src = root.join("src");
        tokio::fs::create_dir_all(shared.join("Sub")).await?;
        tokio::fs::write(shared.join("Sub").join("a.dll"), b"a").await?;
        tokio::fs::create_dir_all(src.join("plugins")).await?;
        create_junction(&shared, &src.join("plugins"))?;
        let dst = root.join("dst");
        let mut plain = Vec::new();
        copy_tree(&src, &dst, &dst, &mut plain).await?;
        assert!(plain.is_empty(), "copy_tree 不跟随链接（用于不可信的解压内容）");
        let mut written = Vec::new();
        copy_tree_follow(&src, &dst, &dst, &mut written).await?;
        assert_eq!(written, vec![r"plugins\Sub\a.dll".to_string()]);
        assert!(!is_link(&dst.join("plugins")), "复制结果应是实体目录");
        let (size, count) = dir_size_and_count(&src).await;
        assert_eq!((size, count), (1, 1));
        remove_link(&src.join("plugins")).await?;
        tokio::fs::remove_dir_all(root).await?;
        Ok(())
    }
}

#[cfg(test)]
mod structure_tests {
    use super::*;

    /// 卸载最后一个插件后，BepInEx\plugins、SPT_Runtime\user\mods 这类结构目录保留，模组自己的空文件夹删除
    #[tokio::test]
    async fn empty_parent_cleanup_keeps_game_structure() {
        let root = std::env::temp_dir().join(format!("spt-mm-structure-{}", uid()));
        let plugin_dir = root.join("BepInEx").join("plugins").join("SomeMod");
        let server_dir = root.join("SPT_Runtime").join("user").join("mods").join("SomeMod").join("res");
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::create_dir_all(&server_dir).unwrap();
        remove_empty_parents_up_to(&plugin_dir.join("SomeMod.dll"), &root).await;
        remove_empty_parents_up_to(&server_dir.join("x.json"), &root).await;
        assert!(!plugin_dir.exists());
        assert!(root.join("BepInEx").join("plugins").is_dir());
        assert!(!root.join("SPT_Runtime").join("user").join("mods").join("SomeMod").exists());
        assert!(root.join("SPT_Runtime").join("user").join("mods").is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }
}
