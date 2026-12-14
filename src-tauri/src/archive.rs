//! 压缩包解压、结构分析、安装状态与安装写入。

use crate::compat::{compat_json, compat_label, detect_compat, Compat};
use crate::config::{project_from_config, Config, Project};
use crate::detect::{scan_client_mods, scan_server_mods, server_base_name, ModRow};
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{
    assert_inside, copy_tree, norm_key, path_exists, read_json_safe, relative_string, rmrf,
    sanitize_name, uid, write_json,
};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Part {
    pub src: PathBuf,
    pub rel_base: String,
    pub label: String,
    pub folder_name: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Analysis {
    pub parts: Vec<Part>,
    pub wrappers: Vec<String>,
    pub server_keys: Vec<String>,
    pub client_keys: Vec<String>,
    pub patcher_keys: Vec<String>,
    pub name: String,
    pub version: String,
    pub author: String,
    pub compat: Option<Compat>,
    /// 识别过程中的提示（跳过的内容、自动分拣等），显示在安装确认框里。
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallResult {
    #[serde(rename = "filesWritten")]
    pub files_written: usize,
    #[serde(rename = "manifestId")]
    pub manifest_id: String,
    #[serde(rename = "serverKeys")]
    pub server_keys: Vec<String>,
    #[serde(rename = "clientKeys")]
    pub client_keys: Vec<String>,
    #[serde(rename = "patcherKeys")]
    pub patcher_keys: Vec<String>,
    /// 目标目录没有 SPT 服务端（纯客户端的 Fika 端），整体安装时只写入了客户端部分
    #[serde(rename = "skippedServer")]
    pub skipped_server: bool,
}

// ---------------------------------------------------------------- 解压

/// 解压到 `dest_dir`（必须位于临时目录内）。
///
/// 依次尝试：系统自带 bsdtar → 内置 ZIP 解压器（zip，支持 GBK 文件名）→ 7-Zip（已安装时）。
/// 单个 `.dll` 直接复制，便于裸插件拖入安装。
pub async fn tar_extract(paths: &Paths, archive: &Path, dest_dir: &Path) -> AppResult<()> {
    let archive = crate::util::normalize_path(archive);
    let dest = assert_inside(&paths.temp_root, dest_dir)?;
    tokio::fs::create_dir_all(&dest).await?;
    if archive.to_string_lossy().to_lowercase().ends_with(".dll") {
        let name = archive
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_else(|| std::ffi::OsString::from("mod.dll"));
        tokio::fs::copy(&archive, dest.join(name)).await?;
        return Ok(());
    }
    tokio::task::spawn_blocking(move || extract_blocking(&archive, &dest))
        .await
        .map_err(|e| AppError::new(format!("解压任务异常: {e}")))?
}

fn extract_blocking(archive: &Path, dest: &Path) -> AppResult<()> {
    let tar = Paths::tar();
    let archive_arg = archive.to_string_lossy().to_string();
    // bsdtar 3.8 在部分卷/目录下对 zip 条目会用 \\?\ 前缀创建文件并报错，因此 zip 失败后回退内置解压器。
    let tar_result = (|| -> AppResult<()> {
        let listing = crate::util::run_file(&tar, &["-tf".into(), archive_arg.clone()], None, &[])?;
        for name in listing.lines() {
            let trimmed = name.trim();
            if !trimmed.is_empty() && is_unsafe_archive_path(trimmed) {
                return Err(AppError::new(format!("压缩包路径越界: {trimmed}")));
            }
        }
        crate::util::run_file(&tar, &["-xf".into(), archive_arg.clone()], Some(dest), &[])?;
        Ok(())
    })();
    let tar_error = match tar_result {
        Ok(()) => return Ok(()),
        Err(err) if err.error.starts_with("压缩包路径越界") => return Err(err),
        Err(err) => err,
    };
    let mut errors = vec![format!("tar: {}", tar_error.error)];
    let is_zip = archive_arg.to_lowercase().ends_with(".zip") || read_magic(archive).starts_with(b"PK\x03\x04");
    if is_zip {
        reset_dir(dest)?;
        match extract_zip(archive, dest) {
            Ok(()) => return Ok(()),
            Err(err) if err.error.starts_with("压缩包路径越界") => return Err(err),
            Err(err) => errors.push(format!("zip: {}", err.error)),
        }
    }
    let seven = find_7zip();
    if let Some(seven) = &seven {
        reset_dir(dest)?;
        // 占位密码：加密包直接报错而不是等待输入。7-Zip 默认会剔除绝对路径与 ..。
        let args = vec![
            "x".to_string(),
            "-y".to_string(),
            "-bd".to_string(),
            "-pSPTMM-NO-PASSWORD".to_string(),
            format!("-o{}", dest.display()),
            archive_arg.clone(),
        ];
        match crate::util::run_file(seven, &args, None, &[]) {
            Ok(_) => return Ok(()),
            Err(err) => errors.push(format!("7-Zip: {}", err.error)),
        }
    }
    let _ = reset_dir(dest);
    Err(AppError::new(friendly_extract_error(&errors.join("；"), seven.is_some())))
}

fn reset_dir(dir: &Path) -> AppResult<()> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir)?;
    Ok(())
}

fn read_magic(path: &Path) -> Vec<u8> {
    use std::io::Read;
    let mut buf = vec![0u8; 8];
    match std::fs::File::open(path).and_then(|mut f| f.read(&mut buf)) {
        Ok(n) => {
            buf.truncate(n);
            buf
        }
        Err(_) => Vec::new(),
    }
}

/// 查找已安装的 7-Zip（环境变量 SPT_MM_7Z → 注册表 → Program Files）。
pub fn find_7zip() -> Option<String> {
    if let Ok(custom) = std::env::var("SPT_MM_7Z") {
        if Path::new(&custom).is_file() {
            return Some(custom);
        }
    }
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        if let Ok(key) = RegKey::predef(hive).open_subkey("SOFTWARE\\7-Zip") {
            for value in ["Path64", "Path"] {
                if let Ok(dir) = key.get_value::<String, _>(value) {
                    let exe = Path::new(&dir).join("7z.exe");
                    if exe.is_file() {
                        return Some(exe.to_string_lossy().to_string());
                    }
                }
            }
        }
    }
    for var in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(base) = std::env::var(var) {
            let exe = Path::new(&base).join("7-Zip").join("7z.exe");
            if exe.is_file() {
                return Some(exe.to_string_lossy().to_string());
            }
        }
    }
    None
}

fn friendly_extract_error(detail: &str, has_7z: bool) -> String {
    let lower = detail.to_lowercase();
    let short: String = detail.chars().take(500).collect();
    if lower.contains("password") || lower.contains("passphrase") || lower.contains("encrypt") {
        return "压缩包已加密（需要密码），无法自动解压。请用解压软件输入密码解压后，把解压出的文件夹拖进管理器窗口（任意页面）。"
            .to_string();
    }
    let hint_7z = if has_7z { "" } else { "安装 7-Zip（www.7-zip.org）后管理器会自动调用它重试；" };
    if lower.contains("unsupported") || lower.contains("not supported") || lower.contains("unknown compression") {
        return format!(
            "系统自带的解压组件不支持该压缩包的格式或压缩算法。{hint_7z}也可以手动解压后把文件夹拖进管理器窗口（任意页面）。（{short}）"
        );
    }
    if lower.contains("unrecognized archive")
        || lower.contains("can not open")
        || lower.contains("cannot open the file as archive")
        || lower.contains("truncated")
        || lower.contains("unexpected end")
        || lower.contains("damaged")
        || lower.contains("crc")
        || lower.contains("invalid")
    {
        return format!(
            "压缩包无法识别或已损坏（可能下载不完整）。请删除后重新下载；{hint_7z}仍失败可手动解压后把文件夹拖入。（{short}）"
        );
    }
    format!("解压失败：{short}。{hint_7z}也可以手动解压后把文件夹拖进管理器窗口（任意页面）。")
}

fn is_unsafe_archive_path(name: &str) -> bool {
    let normalized = name.replace('/', "\\");
    if normalized.starts_with('\\') {
        return true;
    }
    if normalized.len() >= 2 && normalized.as_bytes()[1] == b':' {
        return true;
    }
    normalized
        .split('\\')
        .any(|segment| segment == "..")
}

fn extract_zip_entry_to_file(
    entry: &mut zip::read::ZipFile<'_>,
    target: &Path,
) -> std::io::Result<()> {
    let mut out = std::fs::File::create(target)?;
    std::io::copy(entry, &mut out)?;
    Ok(())
}

/// ZIP 条目名 → 安全的相对路径。未声明 UTF-8 的条目按 GBK 解码（国内打包工具常见）。
/// `Err` = 路径越界；`Ok(None)` = 空名字，跳过。
fn zip_entry_path(raw: &[u8]) -> Result<Option<PathBuf>, ()> {
    let name = match std::str::from_utf8(raw) {
        Ok(text) => text.to_string(),
        Err(_) => encoding_rs::GBK.decode(raw).0.into_owned(),
    };
    let normalized = name.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(());
    }
    let mut out = PathBuf::new();
    for (index, segment) in normalized.split('/').enumerate() {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return Err(());
        }
        if index == 0 && segment.len() >= 2 && segment.as_bytes()[1] == b':' {
            return Err(());
        }
        let cleaned: String = segment
            .chars()
            .map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c })
            .collect();
        let cleaned = cleaned.trim_end_matches(['.', ' ']).to_string();
        if cleaned.is_empty() {
            continue;
        }
        out.push(cleaned);
    }
    Ok(if out.as_os_str().is_empty() { None } else { Some(out) })
}

fn extract_zip(archive: &Path, dest: &Path) -> AppResult<()> {
    let file = std::fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        let rel = match zip_entry_path(entry.name_raw()) {
            Ok(Some(rel)) => rel,
            Ok(None) => continue,
            Err(()) => {
                return Err(AppError::new(format!(
                    "压缩包路径越界: {}",
                    String::from_utf8_lossy(entry.name_raw())
                )))
            }
        };
        let target = assert_inside(dest, &dest.join(rel))?;
        if entry.is_dir() {
            std::fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            // 安全软件可能拦截 dxgi.dll 等文件创建，退避重试。
            let mut last_err: Option<std::io::Error> = None;
            let mut delay = std::time::Duration::from_millis(300);
            let mut written = false;
            for _ in 0..4 {
                match extract_zip_entry_to_file(&mut entry, &target) {
                    Ok(()) => {
                        written = true;
                        break;
                    }
                    Err(err) => {
                        last_err = Some(err);
                        std::thread::sleep(delay);
                        delay *= 2;
                    }
                }
            }
            if !written {
                return Err(AppError::new(format!(
                    "解压写入失败 {}: {}",
                    target.display(),
                    last_err.map(|e| e.to_string()).unwrap_or_default()
                )));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- 结构识别
//
// 覆盖的常见打包方式（参考 SPT Wiki / Forge 模组说明与实际包体抽样）：
// - 标准结构：BepInEx\plugins|patchers|config、SPT(_Runtime)\user\mods、user\mods，可多层外壳目录；
// - 散装目录：plugins\、patchers\、config\、mods\ 直接放在压缩包根部；
// - 裸插件：根部只有 DLL（客户端插件 / 4.x 服务端 DLL / BepInEx 补丁，按程序集引用区分）；
// - 3.x 服务端裸包：根部有 package.json；
// - 根目录类：ReShade（reshade-shaders、dxgi.dll 等代理 DLL、*.ini 预设）；
// - 包中包：解开后只剩 zip/7z/rar 时自动再解一层；
// - 多个子文件夹：分别识别后合并；同名组件出现在多个文件夹时判定为“多选一”的可选版本。
// 说明文档、截图、__MACOSX、.git 等会被忽略。

const KNOWN_ROOTS: &[&str] = &["bepinex", "spt", "spt_runtime", "user", "escapefromtarkov_data"];
const PROXY_DLLS: &[&str] = &[
    "dxgi.dll", "d3d11.dll", "d3d12.dll", "d3d9.dll", "dinput8.dll", "winhttp.dll", "version.dll",
    "opengl32.dll", "winmm.dll", "dsound.dll",
];
const DOC_EXTS: &[&str] = &[
    "txt", "md", "pdf", "html", "htm", "url", "png", "jpg", "jpeg", "gif", "webp", "bmp", "rtf",
    "doc", "docx", "odt", "nfo", "lnk", "mp4", "webm",
];
const DOC_NAMES: &[&str] = &[
    "license", "licence", "readme", "changelog", "changes", "credits", "copying", "notice",
    "authors", "说明", "使用说明", "安装说明", "更新日志",
];
const DOC_DIRS: &[&str] = &[
    "docs", "doc", "documentation", "images", "image", "img", "screenshots", "screenshot",
    "preview", "previews", "说明", "图片", "截图", "预览", "教程",
];

#[derive(Debug, Clone)]
struct Entry {
    name: String,
    lower: String,
    is_dir: bool,
    path: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DllRole {
    Server,
    Patcher,
    Client,
    Library,
    Native,
}

#[derive(Default)]
struct Collect {
    parts: Vec<Part>,
    server_keys: Vec<String>,
    client_keys: Vec<String>,
    patcher_keys: Vec<String>,
    root_names: Vec<String>,
    notes: Vec<String>,
    pkgs: Vec<Value>,
}

impl Collect {
    fn part(&mut self, src: &Path, rel_base: impl Into<String>, label: impl Into<String>, folder_name: Option<String>) {
        self.parts.push(Part {
            src: src.to_path_buf(),
            rel_base: rel_base.into(),
            label: label.into(),
            folder_name,
        });
    }

    fn keys(&self) -> Vec<String> {
        self.server_keys
            .iter()
            .chain(&self.client_keys)
            .chain(&self.patcher_keys)
            .chain(&self.root_names)
            .cloned()
            .collect()
    }

    fn merge(&mut self, other: Collect) {
        self.parts.extend(other.parts);
        self.server_keys.extend(other.server_keys);
        self.client_keys.extend(other.client_keys);
        self.patcher_keys.extend(other.patcher_keys);
        self.root_names.extend(other.root_names);
        self.notes.extend(other.notes);
        self.pkgs.extend(other.pkgs);
    }

    fn skip_note(&mut self, e: &Entry) {
        self.notes.push(if is_nested_archive(e) {
            format!("未安装包内附带的压缩包：{}（需要时请单独拖入）", e.name)
        } else {
            format!("未识别、已跳过：{}", e.name)
        });
    }
}

fn is_junk(lower: &str, is_dir: bool) -> bool {
    if is_dir {
        matches!(lower, "__macosx" | ".git" | ".github" | ".vs" | ".vscode" | ".idea")
    } else {
        matches!(lower, ".ds_store" | "thumbs.db" | "desktop.ini" | ".gitignore" | ".gitattributes" | ".gitmodules")
            || lower.starts_with("._")
    }
}

/// 删除 macOS / Git / IDE 残留（递归）。
async fn clean_junk(dir: &Path) {
    let dir = dir.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || {
        let mut walker = walkdir::WalkDir::new(&dir).min_depth(1).follow_links(false).into_iter();
        loop {
            let entry = match walker.next() {
                None => break,
                Some(Err(_)) => continue,
                Some(Ok(entry)) => entry,
            };
            let lower = entry.file_name().to_string_lossy().to_lowercase();
            let is_dir = entry.file_type().is_dir();
            if is_junk(&lower, is_dir) {
                if is_dir {
                    let _ = std::fs::remove_dir_all(entry.path());
                    walker.skip_current_dir();
                } else {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    })
    .await;
}

async fn list_entries(dir: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    let Ok(mut read) = tokio::fs::read_dir(dir).await else { return out };
    while let Ok(Some(entry)) = read.next_entry().await {
        let Ok(kind) = entry.file_type().await else { continue };
        if !kind.is_dir() && !kind.is_file() {
            continue; // 符号链接等一律忽略
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_lowercase();
        if is_junk(&lower, kind.is_dir()) {
            continue;
        }
        out.push(Entry { name, lower, is_dir: kind.is_dir(), path: entry.path() });
    }
    out.sort_by(|a, b| a.lower.cmp(&b.lower));
    out
}

fn ext_of(lower: &str) -> &str {
    lower.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("")
}

fn stem_of(name: &str) -> &str {
    name.rsplit_once('.').map(|(stem, _)| stem).filter(|s| !s.is_empty()).unwrap_or(name)
}

fn is_doc(e: &Entry) -> bool {
    if e.is_dir {
        return DOC_DIRS.contains(&e.lower.as_str());
    }
    DOC_EXTS.contains(&ext_of(&e.lower)) || DOC_NAMES.contains(&stem_of(&e.lower))
}

fn is_nested_archive(e: &Entry) -> bool {
    !e.is_dir && matches!(ext_of(&e.lower), "zip" | "7z" | "rar")
}

fn is_known_root(e: &Entry) -> bool {
    e.is_dir && KNOWN_ROOTS.contains(&e.lower.as_str())
}

fn is_loose_trigger(e: &Entry) -> bool {
    e.is_dir && matches!(e.lower.as_str(), "plugins" | "patchers" | "mods")
}

fn is_optional_name(lower: &str) -> bool {
    lower.contains("optional") || lower.contains("可选")
}

/// 安装目录名：去掉非法字符、首尾的点和空格，防止 `..`。
fn safe_folder(name: &str) -> String {
    let cleaned = sanitize_name(name);
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        "mod".to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}

/// 去掉名字末尾的版本号（`SAIN-4.1.0` → `SAIN`），避免每次升级都装进新文件夹。
pub fn strip_version_suffix(name: &str) -> String {
    static VERSION: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)^(.+?)[\s._-]+v?\d+(?:\.\d+)+(?:[\s._+-].*)?$").unwrap()
    });
    let trimmed = name.trim();
    if let Some(caps) = VERSION.captures(trimmed) {
        let base = caps[1].trim_end_matches(|c: char| c == '-' || c == '_' || c == '.' || c.is_whitespace());
        let looks_like_version = base.trim_start_matches(['v', 'V']).chars().all(|c| c.is_ascii_digit() || c == '.');
        if !looks_like_version && base.chars().filter(|c| c.is_alphanumeric()).count() >= 2 {
            return base.to_string();
        }
    }
    trimmed.to_string()
}

/// 外壳目录名作为安装目录名的候选（过滤 release / build 之类的通用名）。
fn useful_hint(hint: &Option<String>) -> Option<String> {
    const GENERIC: &[&str] = &[
        "release", "releases", "build", "builds", "bin", "dist", "output", "files", "file", "mod",
        "mods", "new folder", "新建文件夹", "extracted", "download", "downloads", "package", "publish",
    ];
    let stripped = strip_version_suffix(hint.as_ref()?);
    let lower = stripped.to_lowercase();
    if GENERIC.contains(&lower.as_str()) || lower.chars().filter(|c| c.is_alphanumeric()).count() < 2 {
        return None;
    }
    Some(stripped)
}

fn dll_role_of_bytes(bytes: &[u8]) -> DllRole {
    static MANAGED: Lazy<regex::bytes::Regex> = Lazy::new(|| regex::bytes::Regex::new(r"BSJB").unwrap());
    // 服务端程序集：4.x 引用 SPTarkov.*，5.0 起项目改名后引用 SPTushonka.*
    static SERVER: Lazy<regex::bytes::Regex> = Lazy::new(|| {
        regex::bytes::Regex::new(r"(?:SPTarkov|SPTushonka)\.(?:Server\.Core|DI\b)").unwrap()
    });
    // BepInEx 5 补丁：静态 TargetDLLs + Mono.Cecil
    static TARGETS: Lazy<regex::bytes::Regex> = Lazy::new(|| regex::bytes::Regex::new(r"TargetDLLs").unwrap());
    static CECIL: Lazy<regex::bytes::Regex> = Lazy::new(|| regex::bytes::Regex::new(r"Mono\.Cecil").unwrap());
    // BepInEx 6 补丁（5.0 IL2CPP）：引用 BepInEx.Preloader.Core，类继承 BasePatcher，
    // 用 [PatcherPluginInfo] 与 [TargetAssembly] / [TargetType] 声明
    static PRELOADER6: Lazy<regex::bytes::Regex> =
        Lazy::new(|| regex::bytes::Regex::new(r"BepInEx\.Preloader\.Core").unwrap());
    static PATCHER6: Lazy<regex::bytes::Regex> = Lazy::new(|| {
        regex::bytes::Regex::new(r"BasePatcher|PatcherPluginInfoAttribute|TargetAssemblyAttribute|TargetTypeAttribute")
            .unwrap()
    });
    static CLIENT: Lazy<regex::bytes::Regex> =
        Lazy::new(|| regex::bytes::Regex::new(r"BepInEx|UnityEngine|Assembly-CSharp").unwrap());
    if !MANAGED.is_match(bytes) {
        return DllRole::Native;
    }
    if SERVER.is_match(bytes) {
        return DllRole::Server;
    }
    if (TARGETS.is_match(bytes) && CECIL.is_match(bytes)) || (PRELOADER6.is_match(bytes) && PATCHER6.is_match(bytes)) {
        return DllRole::Patcher;
    }
    if CLIENT.is_match(bytes) {
        return DllRole::Client;
    }
    DllRole::Library
}

/// 按程序集引用判断 DLL 类型：SPT 4.x 服务端 / BepInEx 补丁 / 客户端插件 / 普通库 / 原生 DLL。
async fn dll_role(path: &Path) -> DllRole {
    match tokio::fs::read(path).await {
        Ok(bytes) => dll_role_of_bytes(&bytes),
        Err(_) => DllRole::Library,
    }
}

async fn collect_server_mods(mods_dir: &Path, out: &mut Collect) {
    for e in list_entries(mods_dir).await {
        let is_dll = !e.is_dir && e.lower.ends_with(".dll");
        if !e.is_dir && !is_dll {
            continue;
        }
        out.server_keys.push(e.name.clone());
        if e.is_dir {
            if let Some(pkg) = read_json_safe(e.path.join("package.json")).await {
                out.pkgs.push(pkg);
            }
        }
    }
}

async fn collect_plugins(dir: &Path, out: &mut Collect) {
    for e in list_entries(dir).await {
        if !is_doc(&e) {
            out.client_keys.push(e.name);
        }
    }
}

/// 补丁可以是单个 DLL，也可以是文件夹（如 `WTT-ContentBackportPatcher\`），与插件一样整项记录。
async fn collect_patchers(dir: &Path, out: &mut Collect) {
    for e in list_entries(dir).await {
        if !is_doc(&e) {
            out.patcher_keys.push(e.name);
        }
    }
}

/// 散装的 plugins / patchers / config / mods 目录；返回是否已处理。
async fn loose_dir(e: &Entry, bep_loose: bool, out: &mut Collect) -> bool {
    match e.lower.as_str() {
        "plugins" => {
            out.part(&e.path, "BepInEx\\plugins", format!("{}（客户端插件）", e.name), None);
            collect_plugins(&e.path, out).await;
            true
        }
        "patchers" => {
            out.part(&e.path, "BepInEx\\patchers", format!("{}（BepInEx 补丁）", e.name), None);
            collect_patchers(&e.path, out).await;
            true
        }
        "config" if bep_loose => {
            out.part(&e.path, "BepInEx\\config", format!("{}（插件配置）", e.name), None);
            true
        }
        "mods" => {
            out.part(&e.path, "SERVER_MODS", format!("{}（服务端模组）", e.name), None);
            collect_server_mods(&e.path, out).await;
            true
        }
        _ => false,
    }
}

async fn standard_layout(entries: &[Entry], out: &mut Collect) {
    let bep_loose = entries.iter().any(|e| e.is_dir && matches!(e.lower.as_str(), "plugins" | "patchers"));
    for e in entries {
        if e.is_dir {
            match e.lower.as_str() {
                "bepinex" => {
                    out.part(&e.path, "BepInEx", "BepInEx（客户端插件 / 补丁）", None);
                    collect_plugins(&e.path.join("plugins"), out).await;
                    collect_patchers(&e.path.join("patchers"), out).await;
                    continue;
                }
                "spt" | "spt_runtime" => {
                    out.part(&e.path, "SERVER", format!("{}（服务端）", e.name), None);
                    collect_server_mods(&e.path.join("user").join("mods"), out).await;
                    continue;
                }
                "user" => {
                    out.part(&e.path, "SERVER_USER", "user（服务端数据）", None);
                    collect_server_mods(&e.path.join("mods"), out).await;
                    continue;
                }
                _ => {}
            }
            if loose_dir(e, bep_loose, out).await {
                continue;
            }
            if is_optional_name(&e.lower) {
                out.notes.push(format!("可选内容未自动安装：{}（需要时请单独拖入）", e.name));
                continue;
            }
        } else if is_nested_archive(e) {
            out.skip_note(e);
            continue;
        }
        out.part(&e.path, "ROOT", format!("{}（游戏根目录）", e.name), None);
        out.root_names.push(e.name.clone());
    }
}

async fn loose_layout(entries: &[Entry], out: &mut Collect) {
    let bep_loose = entries.iter().any(|e| e.is_dir && matches!(e.lower.as_str(), "plugins" | "patchers"));
    for e in entries {
        if e.is_dir && loose_dir(e, bep_loose, out).await {
            continue;
        }
        out.skip_note(e);
    }
}

fn root_mode(entries: &[Entry], out: &mut Collect) {
    for e in entries {
        if is_nested_archive(e) {
            out.skip_note(e);
            continue;
        }
        out.part(&e.path, "ROOT", format!("{}（游戏根目录）", e.name), None);
        out.root_names.push(e.name.clone());
    }
}

/// 根部有 DLL：按类型整体安装，或在混合时逐个分拣。
fn dll_layout(
    dir: &Path,
    entries: &[Entry],
    dlls: &[(Entry, DllRole)],
    hint: &Option<String>,
    archive_base: &str,
    out: &mut Collect,
) {
    let of = |role: DllRole| -> Vec<&Entry> {
        dlls.iter().filter(|(_, r)| *r == role).map(|(e, _)| e).collect()
    };
    let servers = of(DllRole::Server);
    let patchers = of(DllRole::Patcher);
    let clients = of(DllRole::Client);
    let fallback = useful_hint(hint).unwrap_or_else(|| strip_version_suffix(archive_base));
    // 单个 DLL 时用其文件名（去掉版本号，升级时覆盖同一文件夹）作为安装目录名。
    let dll_folder = |e: &Entry| safe_folder(&strip_version_suffix(stem_of(&e.name)));
    let folder_for = |picked: &[&Entry]| -> String {
        if picked.len() == 1 {
            dll_folder(picked[0])
        } else {
            safe_folder(&fallback)
        }
    };

    if servers.is_empty() && patchers.is_empty() {
        let folder = if clients.len() == 1 {
            folder_for(&clients)
        } else if dlls.len() == 1 {
            dll_folder(&dlls[0].0)
        } else {
            safe_folder(&fallback)
        };
        out.part(dir, "RAW_CLIENT_PLUGIN", format!("客户端插件 {folder}"), Some(folder.clone()));
        out.client_keys.push(folder);
        return;
    }
    if clients.is_empty() && patchers.is_empty() {
        let folder = folder_for(&servers);
        out.part(dir, "RAW_SERVER_MOD", format!("服务端模组 {folder}（SPT 4.x DLL）"), Some(folder.clone()));
        out.server_keys.push(folder);
        return;
    }
    if servers.is_empty() && clients.is_empty() {
        for e in entries {
            if is_nested_archive(e) {
                out.skip_note(e);
                continue;
            }
            let rel = if e.is_dir {
                format!("BepInEx\\patchers\\{}", safe_folder(&e.name))
            } else {
                "BepInEx\\patchers".to_string()
            };
            out.part(&e.path, rel, format!("{}（BepInEx 补丁）", e.name), None);
            if !e.is_dir && e.lower.ends_with(".dll") {
                out.patcher_keys.push(e.name.clone());
            }
        }
        return;
    }

    out.notes.push("同一目录里同时有客户端插件、服务端模组或补丁 DLL，已按程序集引用自动分拣".to_string());
    let client_folder = folder_for(&clients);
    let server_folder = folder_for(&servers);
    let role_of = |e: &Entry| dlls.iter().find(|(d, _)| d.path == e.path).map(|(_, r)| *r);
    let (mut used_client, mut used_server) = (false, false);
    for e in entries {
        if is_nested_archive(e) {
            out.skip_note(e);
            continue;
        }
        match role_of(e) {
            Some(DllRole::Patcher) => {
                out.part(&e.path, "BepInEx\\patchers", format!("{}（BepInEx 补丁）", e.name), None);
                out.patcher_keys.push(e.name.clone());
            }
            Some(DllRole::Server) => {
                out.part(&e.path, "RAW_SERVER_MOD", format!("{}（服务端模组）", e.name), Some(server_folder.clone()));
                used_server = true;
            }
            Some(_) => {
                out.part(&e.path, "RAW_CLIENT_PLUGIN", format!("{}（客户端插件）", e.name), Some(client_folder.clone()));
                used_client = true;
            }
            None => {
                // 非 DLL 文件 / 子目录：有服务端 DLL 时随服务端（配置、db），否则随客户端插件。
                let (rel, base) = if servers.is_empty() {
                    used_client = true;
                    ("RAW_CLIENT_PLUGIN", &client_folder)
                } else {
                    used_server = true;
                    ("RAW_SERVER_MOD", &server_folder)
                };
                let folder = if e.is_dir { format!("{base}\\{}", safe_folder(&e.name)) } else { base.clone() };
                out.part(&e.path, rel, e.name.clone(), Some(folder));
            }
        }
    }
    if used_client {
        out.client_keys.push(client_folder);
    }
    if used_server {
        out.server_keys.push(server_folder);
    }
}

fn unrecognized(all: &[Entry]) -> AppError {
    let top: Vec<String> = all
        .iter()
        .take(40)
        .map(|e| format!("{}{}", if e.is_dir { "📁 " } else { "📄 " }, e.name))
        .collect();
    AppError::with_top_entries(
        "无法识别的压缩包结构：没有找到 BepInEx / SPT / user 目录、插件 DLL 或服务端模组（package.json）。这可能是需要手动安装的模组（请查看作者说明），或压缩包里只有说明文件。",
        top,
    )
}

/// 识别一层目录。无法识别时返回带 topEntries 的错误。
async fn classify(
    dir: &Path,
    hint: Option<String>,
    archive_base: &str,
    depth: usize,
    out: &mut Collect,
) -> AppResult<()> {
    let all = list_entries(dir).await;
    let entries: Vec<Entry> = all.iter().filter(|e| !is_doc(e)).cloned().collect();

    if entries.iter().any(is_known_root) {
        standard_layout(&entries, out).await;
        return Ok(());
    }
    if let Some(pkg_entry) = entries.iter().find(|e| !e.is_dir && e.lower == "package.json") {
        let pkg = read_json_safe(&pkg_entry.path).await;
        let pkg_name = pkg
            .as_ref()
            .map(|p| pkg_str(p, "name"))
            .filter(|s| !s.trim().is_empty());
        let folder = safe_folder(
            &useful_hint(&hint)
                .or(pkg_name)
                .unwrap_or_else(|| strip_version_suffix(archive_base)),
        );
        out.part(dir, "RAW_SERVER_MOD", format!("服务端模组 {folder}"), Some(folder.clone()));
        out.server_keys.push(folder);
        if let Some(pkg) = pkg {
            out.pkgs.push(pkg);
        }
        return Ok(());
    }
    if entries.iter().any(is_loose_trigger) {
        loose_layout(&entries, out).await;
        return Ok(());
    }

    let mut dlls: Vec<(Entry, DllRole)> = Vec::new();
    for e in entries.iter().filter(|e| !e.is_dir && e.lower.ends_with(".dll")) {
        dlls.push((e.clone(), dll_role(&e.path).await));
    }
    let has_mod_dll = dlls
        .iter()
        .any(|(_, r)| matches!(r, DllRole::Server | DllRole::Client | DllRole::Patcher));
    let has_reshade = entries.iter().any(|e| e.is_dir && e.lower == "reshade-shaders");
    let has_proxy = dlls
        .iter()
        .any(|(e, r)| *r == DllRole::Native && PROXY_DLLS.contains(&e.lower.as_str()));
    let has_ini = entries.iter().any(|e| !e.is_dir && e.lower.ends_with(".ini"));
    if has_reshade || has_proxy || (has_ini && !has_mod_dll) {
        root_mode(&entries, out);
        return Ok(());
    }
    if !dlls.is_empty() {
        dll_layout(dir, &entries, &dlls, &hint, archive_base, out);
        return Ok(());
    }

    let dirs: Vec<&Entry> = entries.iter().filter(|e| e.is_dir).collect();
    if !dirs.is_empty() && depth < 2 {
        let mut recognized = 0usize;
        let mut owner: HashMap<String, String> = HashMap::new();
        for d in dirs {
            if is_optional_name(&d.lower) {
                out.notes.push(format!("可选内容未自动安装：{}（需要时请单独拖入）", d.name));
                continue;
            }
            let mut sub = Collect::default();
            match Box::pin(classify(&d.path, Some(d.name.clone()), archive_base, depth + 1, &mut sub)).await {
                Ok(()) => {
                    for key in sub.keys() {
                        let normalized = norm_key(&key);
                        if normalized.is_empty() {
                            continue;
                        }
                        if let Some(previous) = owner.get(&normalized) {
                            if previous != &d.name {
                                return Err(AppError::new(format!(
                                    "压缩包内包含多个可选版本（「{previous}」与「{}」都含有 {key}），无法判断该装哪一个。请先解压，按作者说明选择需要的文件夹，再把它拖进管理器窗口（任意页面）。",
                                    d.name
                                )));
                            }
                        }
                        owner.insert(normalized, d.name.clone());
                    }
                    out.merge(sub);
                    recognized += 1;
                }
                Err(err) if err.top_entries.is_some() => {
                    out.notes.push(format!("未识别、已跳过文件夹：{}", d.name));
                }
                Err(err) => return Err(err),
            }
        }
        for f in entries.iter().filter(|e| !e.is_dir) {
            out.skip_note(f);
        }
        if recognized > 0 {
            return Ok(());
        }
    }
    Err(unrecognized(&all))
}

fn dedup_keys(list: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    list.into_iter()
        .filter(|key| !key.is_empty() && seen.insert(key.to_lowercase()))
        .collect()
}

/// 分析解压目录，识别模组结构（会就地清理垃圾文件、解开包中包）。
pub async fn analyze_extract(paths: &Paths, extract_dir: &Path, archive_base: &str) -> AppResult<Analysis> {
    clean_junk(extract_dir).await;
    let mut root = extract_dir.to_path_buf();
    let mut wrappers: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut nested_budget = 4u32;
    for _ in 0..12 {
        let entries: Vec<Entry> = list_entries(&root).await.into_iter().filter(|e| !is_doc(e)).collect();
        if nested_budget > 0 && !entries.is_empty() && entries.len() <= 6 && entries.iter().all(is_nested_archive) {
            nested_budget -= 1;
            let mut names = Vec::new();
            for e in &entries {
                let stem = safe_folder(&strip_archive_ext(&e.name));
                let mut target = root.join(&stem);
                if target.exists() {
                    target = root.join(format!("{stem}-{}", &uid()[..6]));
                }
                tar_extract(paths, &e.path, &target)
                    .await
                    .map_err(|err| AppError::new(format!("解压内层压缩包「{}」失败：{}", e.name, err.error)))?;
                let _ = tokio::fs::remove_file(&e.path).await;
                names.push(e.name.clone());
            }
            clean_junk(&root).await;
            notes.push(format!("已自动解开内层压缩包：{}", names.join("、")));
            continue;
        }
        if entries.len() == 1
            && entries[0].is_dir
            && !is_known_root(&entries[0])
            && !is_loose_trigger(&entries[0])
            && !is_optional_name(&entries[0].lower)
        {
            wrappers.push(entries[0].name.clone());
            root = entries[0].path.clone();
            continue;
        }
        break;
    }

    let mut out = Collect { notes, ..Default::default() };
    classify(&root, wrappers.last().cloned(), archive_base, 0, &mut out).await?;
    if out.parts.is_empty() {
        return Err(unrecognized(&list_entries(&root).await));
    }

    let server_keys = dedup_keys(out.server_keys);
    let client_keys = dedup_keys(out.client_keys);
    let patcher_keys = dedup_keys(out.patcher_keys);
    let (mut name, mut version, mut author) = (String::new(), String::new(), String::new());
    if let Some(pkg) = out.pkgs.first() {
        name = pkg_str(pkg, "displayName");
        if name.is_empty() {
            name = pkg_str(pkg, "name");
        }
        version = pkg_str(pkg, "version");
        author = pkg_str(pkg, "author");
    }
    if name.is_empty() {
        name = client_keys
            .first()
            .or_else(|| server_keys.first())
            .cloned()
            .unwrap_or_default();
    }
    let compat = detect_compat(archive_base, &out.pkgs);
    Ok(Analysis {
        parts: out.parts,
        wrappers,
        server_keys,
        client_keys,
        patcher_keys,
        name,
        version,
        author,
        compat,
        notes: dedup_keys(out.notes),
    })
}

fn pkg_str(value: &Value, field: &str) -> String {
    match value.get(field) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Object(_)) => value
            .get(field)
            .and_then(|v| v.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        _ => String::new(),
    }
}

fn rel_base_label(part: &Part) -> String {
    match part.rel_base.as_str() {
        "ROOT" => "(游戏根目录)".to_string(),
        "SERVER" => "<服务端目录>\\".to_string(),
        "SERVER_USER" => "<服务端目录>\\user\\".to_string(),
        "SERVER_MODS" => "<服务端目录>\\user\\mods\\".to_string(),
        "RAW_SERVER_MOD" => format!(
            "<服务端目录>\\user\\mods\\{}",
            part.folder_name.clone().unwrap_or_default()
        ),
        "RAW_CLIENT_PLUGIN" => format!(
            "BepInEx\\plugins\\{}",
            part.folder_name.clone().unwrap_or_default()
        ),
        other => format!("{other}\\"),
    }
}

pub fn analysis_summary(analysis: &Analysis) -> Value {
    let parts: Vec<Value> = analysis
        .parts
        .iter()
        .map(|part| json!({ "label": part.label, "relBase": rel_base_label(part) }))
        .collect();
    let compat = analysis
        .compat
        .as_ref()
        .map(|c| compat_json(c).unwrap_or(Value::Null))
        .unwrap_or(Value::Null);
    json!({
        "name": analysis.name,
        "version": analysis.version,
        "author": analysis.author,
        "serverKeys": analysis.server_keys,
        "clientKeys": analysis.client_keys,
        "patcherKeys": analysis.patcher_keys,
        "compat": compat,
        "parts": parts,
        "notes": analysis.notes,
    })
}

type ScanCache = HashMap<String, (Vec<ModRow>, Vec<ModRow>)>;

async fn scans_for(
    cache: &mut ScanCache,
    config: &Config,
    which: &str,
) -> Option<(Vec<ModRow>, Vec<ModRow>)> {
    let project = project_from_config(config, which)?;
    if !cache.contains_key(which) {
        let server = scan_server_mods(&project.path).await;
        let client = scan_client_mods(&project.path).await;
        cache.insert(which.to_string(), (server, client));
    }
    cache.get(which).cloned()
}

/// 各端安装状态。
pub async fn installed_status(
    config: &Config,
    server_keys: &[String],
    client_keys: &[String],
    patcher_keys: &[String],
    root_keys: &[String],
    root_parts: &[(PathBuf, String)],
    cache: &mut ScanCache,
) -> Value {
    let mut out = Map::new();
    for which in ["main", "headless"] {
        let Some(project) = project_from_config(config, which) else { continue };
        let Some((server_mods, client_mods)) = scans_for(cache, config, which).await else { continue };
        let mut server = Map::new();
        for key in server_keys {
            let found = server_mods
                .iter()
                .find(|m| norm_key(&m.key) == norm_key(key));
            server.insert(
                key.clone(),
                match found {
                    Some(m) => Value::String(if m.enabled { "启用" } else { "禁用" }.to_string()),
                    None => Value::Null,
                },
            );
        }
        let mut client = Map::new();
        for key in client_keys {
            let found = client_mods
                .iter()
                .find(|m| m.component == "client" && norm_key(&m.key) == norm_key(key));
            client.insert(
                key.clone(),
                match found {
                    Some(m) => Value::String(if m.enabled { "启用" } else { "禁用" }.to_string()),
                    None => Value::Null,
                },
            );
        }
        let mut patcher = Map::new();
        for key in patcher_keys {
            let found = client_mods
                .iter()
                .find(|m| m.component == "patcher" && norm_key(&m.key) == norm_key(key));
            patcher.insert(
                key.clone(),
                match found {
                    Some(m) => Value::String(if m.enabled { "启用" } else { "禁用" }.to_string()),
                    None => Value::Null,
                },
            );
        }
        let mut root = Map::new();
        for (src, rel) in root_parts {
            collect_root_status(&project.path, src, rel, &mut root).await;
        }
        for rel in root_keys {
            let exists = assert_inside(Path::new(&project.path), &Path::new(&project.path).join(rel))
                .map(|p| p.exists())
                .unwrap_or(false);
            root.insert(
                rel.clone(),
                if exists { Value::String("存在".to_string()) } else { Value::Null },
            );
        }
        out.insert(
            which.to_string(),
            json!({ "server": server, "client": client, "patcher": patcher, "root": root }),
        );
    }
    Value::Object(out)
}

async fn collect_root_status(root: &str, src: &Path, rel: &str, out: &mut Map<String, Value>) {
    let Ok(meta) = tokio::fs::metadata(src).await else { return };
    if meta.is_dir() {
        let Ok(mut entries) = tokio::fs::read_dir(src).await else { return };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let name = entry.file_name().to_string_lossy().to_string();
            let child_rel = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}\\{name}")
            };
            Box::pin(collect_root_status(root, &entry.path(), &child_rel, out)).await;
        }
    } else {
        let target = Path::new(root).join(rel);
        let exists = assert_inside(Path::new(root), &target)
            .map(|p| p.exists())
            .unwrap_or(false);
        out.insert(
            rel.to_string(),
            if exists { Value::String("存在".to_string()) } else { Value::Null },
        );
    }
}

/// 判断一个分析片段属于服务端 (`"server"`) 还是客户端 (`"client"`)。
pub fn part_side(rel_base: &str) -> &'static str {
    match rel_base {
        "SERVER" | "SERVER_USER" | "SERVER_MODS" | "RAW_SERVER_MOD" => "server",
        _ => "client",
    }
}

/// 目标目录必须有 SPT 服务端（`SPT_Runtime\SPT.Server.exe` 或 `SPT\SPT.Server.exe`）才能安装服务端组件。
pub fn require_server_dir(root: &Path, side_name: &str) -> AppResult<()> {
    if crate::detect::server_exe_base(root).is_some() {
        return Ok(());
    }
    let side = if side_name.is_empty() { "目标目录" } else { side_name };
    Err(AppError::new(format!(
        "{side}（{}）没有 SPT 服务端（未找到 SPT_Runtime\\SPT.Server.exe 或 SPT\\SPT.Server.exe），不能安装服务端组件。\
         只用于联机的客户端目录请只安装客户端部分，服务端模组装到有服务端的那一端。",
        root.display()
    )))
}

/// 安装分析结果到指定端，写入安装清单。
pub async fn install_to_project(
    paths: &Paths,
    analysis: &Analysis,
    project: &Project,
    mod_name: &str,
    archive_name: &str,
    extra: &Value,
) -> AppResult<InstallResult> {
    install_to_project_filtered(paths, analysis, project, mod_name, archive_name, extra, None).await
}

/// 安装分析结果到指定端，可按组件（`Some("server")` / `Some("client")` / `None`=全部）筛选写入。
pub async fn install_to_project_filtered(
    paths: &Paths,
    analysis: &Analysis,
    project: &Project,
    mod_name: &str,
    archive_name: &str,
    extra: &Value,
    component_filter: Option<&str>,
) -> AppResult<InstallResult> {
    let mut filter = match component_filter {
        Some("server") => Some("server"),
        Some("client") => Some("client"),
        _ => None,
    };
    let root = PathBuf::from(&project.path);
    // 整体安装到没有服务端的目录（只用于联机的 Fika 客户端）时，自动只装客户端部分，
    // 避免多端安装时主端写完、Fika 端报错留下半装状态。
    let mut skipped_server = false;
    if filter.is_none()
        && crate::detect::server_exe_base(&root).is_none()
        && analysis.parts.iter().any(|part| part_side(&part.rel_base) == "server")
        && analysis.parts.iter().any(|part| part_side(&part.rel_base) == "client")
    {
        filter = Some("client");
        skipped_server = true;
    }
    let selected_parts: Vec<&Part> = analysis
        .parts
        .iter()
        .filter(|part| match filter {
            Some(side) => part_side(&part.rel_base) == side,
            None => true,
        })
        .collect();
    if selected_parts.is_empty() {
        return Err(AppError::new(match filter {
            Some("server") => "该压缩包不包含服务端模组组件",
            Some("client") => "该压缩包不包含客户端插件组件",
            _ => "压缩包没有可安装的组件",
        }));
    }
    // 服务端组件只能装进已有服务端的目录；否则会凭空建出没人读取的 SPT_Runtime\user\mods，之后版本也会被误判
    if selected_parts.iter().any(|part| part_side(&part.rel_base) == "server") {
        require_server_dir(&root, &project.name)?;
    }
    let base = server_base_name(&root).await;
    let mut written: Vec<String> = Vec::new();
    for part in selected_parts {
        let base_dir = match part.rel_base.as_str() {
            "ROOT" => root.clone(),
            "SERVER" => root.join(&base),
            "SERVER_USER" => root.join(&base).join("user"),
            "SERVER_MODS" => root.join(&base).join("user").join("mods"),
            "RAW_SERVER_MOD" => root
                .join(&base)
                .join("user")
                .join("mods")
                .join(part.folder_name.clone().unwrap_or_default()),
            "RAW_CLIENT_PLUGIN" => root
                .join("BepInEx")
                .join("plugins")
                .join(part.folder_name.clone().unwrap_or_default()),
            other => root.join(other),
        };
        assert_inside(&root, &base_dir)?;
        let meta = tokio::fs::metadata(&part.src).await?;
        if part.rel_base == "ROOT" {
            let name = part
                .src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let dst = assert_inside(&root, &root.join(&name))?;
            if meta.is_dir() {
                tokio::fs::create_dir_all(&dst).await?;
                copy_tree(&part.src, &dst, &root, &mut written).await?;
            } else {
                crate::util::copy_file_retry_dxgi(&part.src, &dst).await?;
                written.push(relative_string(&root, &dst));
            }
        } else if meta.is_dir() {
            tokio::fs::create_dir_all(&base_dir).await?;
            copy_tree(&part.src, &base_dir, &root, &mut written).await?;
        } else {
            let name = part
                .src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let dst = assert_inside(&root, &base_dir.join(&name))?;
            if let Some(parent) = dst.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            crate::util::copy_file_retry_dxgi(&part.src, &dst).await?;
            written.push(relative_string(&root, &dst));
        }
    }

    let manifest_server_keys = if filter == Some("client") {
        Vec::new()
    } else {
        analysis.server_keys.clone()
    };
    let manifest_client_keys = if filter == Some("server") {
        Vec::new()
    } else {
        analysis.client_keys.clone()
    };
    let manifest_patcher_keys = if filter == Some("server") {
        Vec::new()
    } else {
        analysis.patcher_keys.clone()
    };

    let manifest_id = uid();
    let mut manifest = json!({
        "id": manifest_id,
        "name": if mod_name.is_empty() { analysis.name.clone() } else { mod_name.to_string() },
        "version": analysis.version,
        "author": analysis.author,
        "archive": archive_name,
        "installedAt": crate::util::now_iso(),
        "compat": analysis.compat.as_ref().map(|c| compat_json(c).unwrap_or(Value::Null)),
        "serverKeys": manifest_server_keys,
        "clientKeys": manifest_client_keys,
        "patcherKeys": manifest_patcher_keys,
        "files": written,
    });
    if let Some(obj) = manifest.as_object_mut() {
        obj.insert(
            "projectPath".to_string(),
            Value::String(crate::util::normalize_path(&root).to_string_lossy().to_string()),
        );
    }
    if let Some(forge_id) = extra.get("forgeId").and_then(|v| v.as_str()) {
        if !forge_id.is_empty() && forge_id.chars().all(|c| c.is_ascii_digit()) {
            manifest["forgeId"] = json!(forge_id.parse::<u64>().unwrap_or(0));
        }
    }
    if let Some(forge_version) = extra.get("forgeVersion").and_then(|v| v.as_str()) {
        manifest["forgeVersion"] = json!(forge_version);
        manifest["version"] = json!(forge_version);
    }
    if let Some(forge_name) = extra.get("forgeName").and_then(|v| v.as_str()) {
        manifest["forgeName"] = json!(forge_name.chars().take(200).collect::<String>());
    }
    if let Some(dep_for) = extra.get("depFor") {
        let id = dep_for.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) {
            manifest["depFor"] = json!({
                "id": id,
                "name": dep_for.get("name").and_then(|v| v.as_str()).unwrap_or("").chars().take(200).collect::<String>(),
            });
        }
    }
    if let Some(deps) = extra.get("dependencies").and_then(|v| v.as_array()) {
        if !deps.is_empty() {
            let list: Vec<Value> = deps
                .iter()
                .take(100)
                .map(|dep| {
                    json!({
                        "id": dep.get("id").and_then(|v| v.as_str()).unwrap_or("0").parse::<u64>().unwrap_or(0),
                        "name": dep.get("name").and_then(|v| v.as_str()).unwrap_or("").chars().take(200).collect::<String>(),
                        "version": dep.get("version").and_then(|v| v.as_str()).unwrap_or("").chars().take(50).collect::<String>(),
                    })
                })
                .collect();
            manifest["dependencies"] = Value::Array(list);
        }
    }

    let manifest_dir = paths.manifest_dir(&project.id);
    tokio::fs::create_dir_all(&manifest_dir).await?;
    let manifest_file = manifest_dir.join(format!("{manifest_id}.json"));
    write_json(&manifest_file, &manifest).await?;

    // 仅当整体安装（非单侧筛选）时合并旧 Forge 清单，避免服务端与客户端分别安装时互相合并后误删。
    if filter.is_none() && manifest.get("forgeId").and_then(|v| v.as_u64()).is_some() {
        let forge_id = manifest["forgeId"].clone();
        let Ok(mut entries) = tokio::fs::read_dir(&manifest_dir).await else {
            return Ok(result_from_keys(manifest_id, written, manifest_server_keys, manifest_client_keys, manifest_patcher_keys, skipped_server));
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.ends_with(".json") || name == format!("{manifest_id}.json") {
                continue;
            }
            let Some(old) = read_json_safe(entry.path()).await else { continue };
            if old.get("forgeId") != Some(&forge_id) {
                continue;
            }
            let old_path = old.get("projectPath").and_then(|v| v.as_str()).unwrap_or("");
            if !old_path.is_empty()
                && crate::util::normalize_path(Path::new(old_path))
                    != crate::util::normalize_path(&root)
            {
                continue;
            }
            // 保留旧版本仍属该模组的文件，确保卸载完整。
            let mut files: Vec<Value> = manifest
                .get("files")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            if let Some(old_files) = old.get("files").and_then(|v| v.as_array()) {
                for file in old_files {
                    if !files.contains(file) {
                        files.push(file.clone());
                    }
                }
            }
            manifest["files"] = Value::Array(files);
            write_json(&manifest_file, &manifest).await?;
            let _ = tokio::fs::remove_file(entry.path()).await;
        }
    }
    Ok(result_from_keys(manifest_id, written, manifest_server_keys, manifest_client_keys, manifest_patcher_keys, skipped_server))
}

fn result_from_keys(
    manifest_id: String,
    written: Vec<String>,
    server_keys: Vec<String>,
    client_keys: Vec<String>,
    patcher_keys: Vec<String>,
    skipped_server: bool,
) -> InstallResult {
    InstallResult {
        files_written: written.len(),
        manifest_id,
        server_keys,
        client_keys,
        patcher_keys,
        skipped_server,
    }
}

/// 解压并分析一个本地压缩包（调用方负责清理 tmp 目录）。
pub async fn extract_and_analyze(
    paths: &Paths,
    archive_path: &Path,
    archive_name: &str,
) -> AppResult<(String, PathBuf, Analysis)> {
    let id = uid();
    let tmp_id = format!("local_{id}");
    let ex_dir = paths.temp_root.join(&tmp_id);
    tokio::fs::create_dir_all(&ex_dir).await?;
    match tar_extract(paths, archive_path, &ex_dir).await {
        Ok(()) => {
            let base = strip_archive_ext(archive_name);
            match analyze_extract(paths, &ex_dir, &base).await {
                Ok(analysis) => Ok((tmp_id, ex_dir, analysis)),
                Err(err) => {
                    rmrf(&ex_dir).await;
                    Err(err)
                }
            }
        }
        Err(err) => {
            rmrf(&ex_dir).await;
            Err(err)
        }
    }
}

/// 压缩包目录里列出的文件类型。
pub fn is_archive_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".zip", ".7z", ".rar", ".tgz", ".tar.gz", ".tar"].iter().any(|ext| lower.ends_with(ext))
}

pub fn strip_archive_ext(name: &str) -> String {
    let lower = name.to_lowercase();
    for ext in [".tar.gz", ".zip", ".7z", ".rar", ".tar", ".gz", ".tgz", ".dll"] {
        if lower.ends_with(ext) {
            return name[..name.len() - ext.len()].to_string();
        }
    }
    name.to_string()
}

/// 供 frontend /api/archives/status 使用的最小分析视图。
#[derive(Debug, Clone, Default)]
pub struct StatusKeys {
    pub server_keys: Vec<String>,
    pub client_keys: Vec<String>,
    pub patcher_keys: Vec<String>,
    pub root_keys: Vec<String>,
}

pub fn status_keys_from_value(value: &Value) -> StatusKeys {
    let read = |key: &str| -> Vec<String> {
        value
            .get(key)
            .and_then(|v| v.as_array())
            .map(|list| {
                list.iter()
                    .take(10_000)
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default()
    };
    StatusKeys {
        server_keys: read("serverKeys"),
        client_keys: read("clientKeys"),
        patcher_keys: read("patcherKeys"),
        root_keys: read("rootKeys"),
    }
}

pub fn compat_display(analysis: &Analysis) -> String {
    compat_label(analysis.compat.as_ref())
}

/// 计算根目录组件（供分析结果补充 rootKeys）。
pub async fn root_parts_of(analysis: &Analysis) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    for part in &analysis.parts {
        if part.rel_base == "ROOT" {
            let name = part
                .src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            out.push((part.src.clone(), name));
        }
    }
    out
}

pub fn path_exists_sync(path: &Path) -> bool {
    path_exists(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIENT: &[u8] = b"MZ....BSJB....BepInEx....UnityEngine";
    const SERVER: &[u8] = b"MZ....BSJB....SPTarkov.Server.Core....SPTarkov.DI";
    const PATCHER: &[u8] = b"MZ....BSJB....TargetDLLs....Mono.Cecil";

    fn test_paths() -> Paths {
        let base = std::env::temp_dir().join(format!("spt-mm-layout-{}", uid()));
        Paths::new(base.clone(), base.join("data"))
    }

    /// 在临时目录里按 (相对路径, 内容) 造一个解压结果。
    fn layout(paths: &Paths, files: &[(&str, &[u8])]) -> PathBuf {
        let dir = paths.temp_root.join(uid());
        for (rel, data) in files {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, data).unwrap();
        }
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn rels(a: &Analysis) -> Vec<String> {
        a.parts.iter().map(|p| format!("{}|{}", p.rel_base, p.folder_name.clone().unwrap_or_default())).collect()
    }

    async fn run(files: &[(&str, &[u8])], base: &str) -> AppResult<Analysis> {
        let paths = test_paths();
        let dir = layout(&paths, files);
        let result = analyze_extract(&paths, &dir, base).await;
        let _ = std::fs::remove_dir_all(&paths.app_dir);
        result
    }

    #[tokio::test]
    async fn standard_layout_with_wrapper_and_junk() {
        let a = run(
            &[
                ("MyMod-1.2.0/BepInEx/plugins/MyMod.dll", CLIENT),
                ("MyMod-1.2.0/README.md", b"x"),
                ("MyMod-1.2.0/screenshots/1.png", b"x"),
                ("__MACOSX/MyMod-1.2.0/._MyMod.dll", b"x"),
            ],
            "MyMod-1.2.0",
        )
        .await
        .unwrap();
        assert_eq!(rels(&a), vec!["BepInEx|"]);
        assert_eq!(a.client_keys, vec!["MyMod.dll"]);
        assert_eq!(a.wrappers, vec!["MyMod-1.2.0"]);
    }

    #[tokio::test]
    async fn spt4_server_and_client_together() {
        let a = run(
            &[
                ("SPT/user/mods/Foo/Foo.dll", SERVER),
                ("BepInEx/plugins/Foo/Foo.Client.dll", CLIENT),
                ("LICENSE", b"x"),
            ],
            "Foo",
        )
        .await
        .unwrap();
        assert_eq!(rels(&a), vec!["BepInEx|", "SERVER|"]);
        assert_eq!(a.server_keys, vec!["Foo"]);
        assert_eq!(a.client_keys, vec!["Foo"]);
    }

    #[tokio::test]
    async fn loose_plugins_and_config_dirs() {
        let a = run(&[("plugins/Bar.dll", CLIENT), ("config/bar.cfg", b"x"), ("patchers/BarPatch.dll", PATCHER)], "Bar")
            .await
            .unwrap();
        assert_eq!(rels(&a), vec!["BepInEx\\config|", "BepInEx\\patchers|", "BepInEx\\plugins|"]);
        assert_eq!(a.client_keys, vec!["Bar.dll"]);
        assert_eq!(a.patcher_keys, vec!["BarPatch.dll"]);
    }

    #[tokio::test]
    async fn bare_dlls_by_role() {
        let client = run(&[("Release/Cool.Plugin.dll", CLIENT)], "Cool-Plugin-v2.0.1").await.unwrap();
        assert_eq!(rels(&client), vec!["RAW_CLIENT_PLUGIN|Cool.Plugin"]);

        let server = run(&[("Srv.dll", SERVER), ("config.json", b"{}")], "Srv-1.0.0").await.unwrap();
        assert_eq!(rels(&server), vec!["RAW_SERVER_MOD|Srv"]);
        assert_eq!(server.server_keys, vec!["Srv"]);

        let versioned = run(&[("Lone.Server-2.1.0.dll", SERVER)], "Lone.Server-2.1.0").await.unwrap();
        assert_eq!(rels(&versioned), vec!["RAW_SERVER_MOD|Lone.Server"]);

        let patcher = run(&[("Pre.dll", PATCHER)], "Pre").await.unwrap();
        assert_eq!(rels(&patcher), vec!["BepInEx\\patchers|"]);
        assert_eq!(patcher.patcher_keys, vec!["Pre.dll"]);
    }

    #[tokio::test]
    async fn mixed_dlls_are_split() {
        let a = run(
            &[("Combo/Combo.Server.dll", SERVER), ("Combo/Combo.Client.dll", CLIENT), ("Combo/db/items.json", b"{}")],
            "Combo-1.0",
        )
        .await
        .unwrap();
        let r = rels(&a);
        assert!(r.contains(&"RAW_CLIENT_PLUGIN|Combo.Client".to_string()), "{r:?}");
        assert!(r.contains(&"RAW_SERVER_MOD|Combo.Server".to_string()), "{r:?}");
        assert!(r.contains(&"RAW_SERVER_MOD|Combo.Server\\db".to_string()), "{r:?}");
        assert!(!a.notes.is_empty());
    }

    #[tokio::test]
    async fn spt3_package_json_uses_wrapper_name() {
        let a = run(
            &[("Realism-1.4.2/package.json", br#"{"name":"realism","version":"1.4.2","author":"x"}"#), ("Realism-1.4.2/src/mod.js", b"x")],
            "Realism-1.4.2",
        )
        .await
        .unwrap();
        assert_eq!(rels(&a), vec!["RAW_SERVER_MOD|Realism"]);
        assert_eq!(a.version, "1.4.2");
    }

    #[tokio::test]
    async fn reshade_goes_to_game_root() {
        let a = run(&[("dxgi.dll", b"MZ native"), ("ReShade.ini", b"x"), ("reshade-shaders/Shaders/a.fx", b"x")], "Preset")
            .await
            .unwrap();
        assert!(a.parts.iter().all(|p| p.rel_base == "ROOT"));
        assert_eq!(a.parts.len(), 3);
    }

    #[tokio::test]
    async fn multiple_components_merge_and_variants_error() {
        let merged = run(
            &[("Pack/ModA/BepInEx/plugins/A.dll", CLIENT), ("Pack/ModB/user/mods/B/package.json", b"{}")],
            "Pack",
        )
        .await
        .unwrap();
        assert_eq!(merged.client_keys, vec!["A.dll"]);
        assert_eq!(merged.server_keys, vec!["B"]);

        let err = run(
            &[("Variants/Low/BepInEx/plugins/V.dll", CLIENT), ("Variants/High/BepInEx/plugins/V.dll", CLIENT)],
            "Variants",
        )
        .await
        .unwrap_err();
        assert!(err.error.contains("多个可选版本"), "{}", err.error);
    }

    #[tokio::test]
    async fn optional_folder_is_noted_not_installed() {
        let a = run(&[("BepInEx/plugins/X.dll", CLIENT), ("Optional/BepInEx/plugins/Extra.dll", CLIENT)], "X")
            .await
            .unwrap();
        assert_eq!(a.client_keys, vec!["X.dll"]);
        assert!(a.notes.iter().any(|n| n.contains("Optional")));
    }

    #[tokio::test]
    async fn docs_only_is_unrecognized() {
        let err = run(&[("readme.txt", b"x"), ("preview.png", b"x")], "Nothing").await.unwrap_err();
        assert!(err.top_entries.is_some());
    }

    #[tokio::test]
    async fn nested_zip_is_unpacked() {
        use std::io::Write;
        let paths = test_paths();
        let dir = layout(&paths, &[]);
        let inner = dir.join("Inner-1.0.zip");
        {
            let file = std::fs::File::create(&inner).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("BepInEx/plugins/Inner.dll", opts).unwrap();
            zip.write_all(CLIENT).unwrap();
            zip.finish().unwrap();
        }
        std::fs::write(dir.join("readme.txt"), b"x").unwrap();
        let a = analyze_extract(&paths, &dir, "Outer").await.unwrap();
        let _ = std::fs::remove_dir_all(&paths.app_dir);
        assert_eq!(a.client_keys, vec!["Inner.dll"]);
        assert!(a.notes.iter().any(|n| n.contains("Inner-1.0.zip")));
    }

    #[test]
    fn dll_roles_for_spt_5_and_bepinex_6() {
        // 5.0 改名后的服务端引用
        assert_eq!(dll_role_of_bytes(b"MZ..BSJB..SPTushonka.Server.Core\0..."), DllRole::Server);
        assert_eq!(dll_role_of_bytes(b"MZ..BSJB..SPTushonka.DI\0..."), DllRole::Server);
        // 5.0 客户端插件引用 SPTushonka.Core / Custom，仍是插件
        assert_eq!(dll_role_of_bytes(b"MZ..BSJB..SPTushonka.Core\0BepInEx\0UnityEngine"), DllRole::Client);
        // BepInEx 6 补丁
        assert_eq!(
            dll_role_of_bytes(b"MZ..BSJB..BepInEx.Preloader.Core\0BasePatcher\0TargetAssemblyAttribute\0BepInEx.Core"),
            DllRole::Patcher
        );
        // BepInEx 6 插件（不引用 Preloader.Core）不能当成补丁
        assert_eq!(dll_role_of_bytes(b"MZ..BSJB..BepInEx.Unity.IL2CPP\0BasePlugin\0UnityEngine"), DllRole::Client);
        assert_eq!(dll_role_of_bytes(PATCHER), DllRole::Patcher);
        assert_eq!(dll_role_of_bytes(SERVER), DllRole::Server);
    }

    #[tokio::test]
    async fn patcher_folders_are_collected() {
        let a = run(
            &[
                ("BepInEx/patchers/WTT-ContentBackportPatcher/WTT.Patcher.dll", PATCHER),
                ("BepInEx/patchers/Single.dll", PATCHER),
                ("BepInEx/plugins/WTT.dll", CLIENT),
            ],
            "WTT",
        )
        .await
        .unwrap();
        assert_eq!(a.patcher_keys, vec!["Single.dll", "WTT-ContentBackportPatcher"]);
        assert_eq!(a.client_keys, vec!["WTT.dll"]);
    }

    #[tokio::test]
    async fn server_parts_need_a_server_dir() {
        let paths = test_paths();
        let dir = layout(&paths, &[("SPT/user/mods/Foo/Foo.dll", SERVER), ("BepInEx/plugins/Foo.Client.dll", CLIENT)]);
        let analysis = analyze_extract(&paths, &dir, "Foo").await.unwrap();
        let target = paths.app_dir.join("game");
        std::fs::create_dir_all(target.join("BepInEx")).unwrap();
        let project = Project {
            id: "headless".into(),
            path: target.to_string_lossy().into(),
            name: "Fika 端".into(),
            kind: "headless".into(),
        };
        // 明确只装服务端：拒绝
        let err = install_to_project_filtered(&paths, &analysis, &project, "", "Foo.zip", &json!({}), Some("server")).await.unwrap_err();
        assert!(err.error.contains("没有 SPT 服务端"), "{}", err.error);
        assert!(!target.join("SPT_Runtime").exists(), "不能凭空创建 SPT_Runtime");
        // 整包安装：自动只装客户端部分，并在结果里标记
        let res = install_to_project(&paths, &analysis, &project, "", "Foo.zip", &json!({})).await.unwrap();
        assert!(res.skipped_server);
        assert!(target.join("BepInEx/plugins/Foo.Client.dll").exists());
        assert!(!target.join("SPT_Runtime").exists() && !target.join("SPT").exists());
        // 有服务端后可以整包安装，服务端模组进 SPT\user\mods
        std::fs::create_dir_all(target.join("SPT")).unwrap();
        std::fs::write(target.join("SPT/SPT.Server.exe"), b"").unwrap();
        install_to_project(&paths, &analysis, &project, "", "Foo.zip", &json!({})).await.unwrap();
        assert!(target.join("SPT/user/mods/Foo/Foo.dll").exists());
        assert!(!target.join("SPT_Runtime").exists());
        let _ = std::fs::remove_dir_all(&paths.app_dir);
    }

    #[test]
    fn zip_names_and_versions() {
        let (gbk, _, _) = encoding_rs::GBK.encode("模组/说明.dll");
        assert_eq!(zip_entry_path(&gbk).unwrap().unwrap(), PathBuf::from("模组").join("说明.dll"));
        assert!(zip_entry_path(b"../evil.dll").is_err());
        assert!(zip_entry_path(b"C:/evil.dll").is_err());
        assert!(zip_entry_path(b"/abs.dll").is_err());
        assert_eq!(zip_entry_path(b"a/b?c.dll").unwrap().unwrap(), PathBuf::from("a").join("b_c.dll"));
        assert_eq!(strip_version_suffix("SAIN-4.1.0"), "SAIN");
        assert_eq!(strip_version_suffix("Realism Mod v1.4.2 (SPT 4.0)"), "Realism Mod");
        assert_eq!(strip_version_suffix("Waypoints"), "Waypoints");
        assert_eq!(strip_version_suffix("v1.2.3"), "v1.2.3");
    }

    #[tokio::test]
    async fn odt_filmlook_analysis() {
        let paths = crate::paths::Paths::new(
            std::env::temp_dir().join("spt-mm-test"),
            std::env::temp_dir().join("spt-mm-test").join("data"),
        );
        let Some(input) = std::env::var_os("SPT_MM_TEST_FILMLOOK_ARCHIVE") else { return };
        let archive = std::path::Path::new(&input);
        if !archive.exists() {
            eprintln!("skip: archive missing");
            return;
        }
        let name = archive.file_name().unwrap().to_string_lossy().to_string();
        match extract_and_analyze(&paths, archive, &name).await {
            Ok((tmp_id, _dir, analysis)) => {
                eprintln!(
                    "OK parts={:?} server={:?} client={:?} name={:?} compat={:?}",
                    analysis.parts.iter().map(|p| (&p.rel_base, &p.label)).collect::<Vec<_>>(),
                    analysis.server_keys,
                    analysis.client_keys,
                    analysis.name,
                    analysis.compat.as_ref().map(|c| c.label.clone()),
                );
                rmrf(paths.temp_root.join(&tmp_id)).await;
            }
            Err(err) => {
                panic!(
                    "FAIL: {} topEntries={:?}",
                    err.error,
                    err.top_entries.unwrap_or_default()
                );
            }
        }
    }
}
