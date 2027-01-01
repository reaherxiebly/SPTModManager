//! 压缩包解压、结构分析、安装状态与安装写入。

use crate::compat::{compat_json, compat_label, detect_compat, Compat};
use crate::conflicts::{self, OnConflict, Scan};
use crate::config::{project_from_config, Config, Project};
use crate::detect::{scan_client_mods, scan_server_mods, server_base_name, ModRow};
use crate::error::{AppError, AppResult};
use crate::install_tx::{self, brief, InstallTx};
use crate::paths::Paths;
use crate::source::Source;
use crate::upgrade::{self, ModLayout, RetainedFile, StaleInput};
use crate::util::{
    assert_inside, norm_key, path_exists, read_json_safe, relative_string, rmrf, sanitize_name, uid,
    win_key,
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
    /// 升级时清理掉的旧版遗留文件
    #[serde(rename = "removedFiles")]
    pub removed_files: Vec<String>,
    /// 新版不再包含、但这次决定保留的旧文件及原因
    #[serde(rename = "retainedFiles")]
    pub retained_files: Vec<RetainedFile>,
    /// 给用户看的补充说明（清理、保留、停用状态），没有时为空
    pub note: String,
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

/// 参数写成任意 `Read`，不绑定 zip 库的条目类型（新版 zip 的 `ZipFile` 多了读取器类型参数，旧写法编译不过）
fn extract_zip_entry_to_file(entry: &mut impl std::io::Read, target: &Path) -> std::io::Result<()> {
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
        let (rel, is_dir) = {
            let entry = zip.by_index(index)?;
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
            (rel, entry.is_dir())
        };
        let target = assert_inside(dest, &dest.join(rel))?;
        if is_dir {
            std::fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            // 安全软件可能拦截 dxgi.dll 等文件创建，退避重试。
            // 每次重试都重新打开条目：上一次可能已经读走了一部分数据，接着读只会写出缺了开头的文件。
            let mut last_err: Option<std::io::Error> = None;
            let mut delay = std::time::Duration::from_millis(300);
            let mut written = false;
            for attempt in 0..4 {
                if attempt > 0 {
                    std::thread::sleep(delay);
                    delay *= 2;
                }
                let result = zip
                    .by_index(index)
                    .map_err(std::io::Error::other)
                    .and_then(|mut entry| extract_zip_entry_to_file(&mut entry, &target));
                match result {
                    Ok(()) => {
                        written = true;
                        break;
                    }
                    Err(err) => last_err = Some(err),
                }
            }
            if !written {
                // 不留下写了一半的文件，免得后面的结构识别把它当成完整文件
                let _ = std::fs::remove_file(&target);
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
pub fn useful_hint(hint: &Option<String>) -> Option<String> {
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
    install_to_project_filtered(paths, analysis, project, mod_name, archive_name, extra, None, OnConflict::Overwrite)
        .await
}

/// 安装前算好的写入计划，还没有改动任何文件。安装和冲突预览共用，保证预览列出的就是要写的文件。
pub struct Staged {
    filter: Option<&'static str>,
    skipped_server: bool,
    sides: HashSet<&'static str>,
    incoming: Incoming,
    layout: ModLayout,
    placement: upgrade::Placement,
    /// 与 `incoming.files` 一一对应的写入位置
    targets: Vec<PathBuf>,
    pub old: Vec<upgrade::OldVersion>,
    other_half: bool,
    pub source: Option<Source>,
    confirmed: bool,
}

impl Staged {
    /// 要写入的文件：（来源，清单路径，写入位置）
    pub fn files(&self) -> impl Iterator<Item = (&Path, &str, &Path)> {
        self.incoming.files.iter().zip(&self.targets).map(|((src, rel), dst)| (src.as_path(), rel.as_str(), dst.as_path()))
    }

    /// 这次安装的模组身份，组件按实际要装的那一侧计算，和写进清单的一致
    pub fn mod_id(&self, analysis: &Analysis, name: &str, archive: &str) -> upgrade::ModId {
        let none: &[String] = &[];
        let (client, server) = (self.filter != Some("server"), self.filter != Some("client"));
        let keys = crate::library::mod_keys(&json!({
            "serverKeys": if server { &analysis.server_keys } else { none },
            "clientKeys": if client { &analysis.client_keys } else { none },
            "patcherKeys": if client { &analysis.patcher_keys } else { none },
        }));
        upgrade::ModId::new(self.source.clone(), name, archive, keys)
    }

    /// 去掉这些写入位置，返回去掉的清单路径
    fn skip(&mut self, skip: &HashSet<PathBuf>) -> Vec<String> {
        let files = std::mem::take(&mut self.incoming.files);
        let targets = std::mem::take(&mut self.targets);
        let mut skipped = Vec::new();
        for ((src, rel), target) in files.into_iter().zip(targets) {
            if skip.contains(&target) {
                skipped.push(rel);
            } else {
                self.incoming.files.push((src, rel));
                self.targets.push(target);
            }
        }
        skipped
    }
}

/// 算出要写哪些文件、写到哪里、取代哪些旧清单。只读取，不改动任何文件。
pub async fn stage(
    paths: &Paths,
    analysis: &Analysis,
    project: &Project,
    extra: &Value,
    component_filter: Option<&str>,
) -> AppResult<Staged> {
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
    let incoming = collect_incoming(&root, &base, &selected_parts)?;
    // 来源字段与清单里的同名，规则也一样
    let source = Source::of_manifest(extra);
    let confirmed = upgrade::is_confirmed(extra);
    let layout = ModLayout::new(&root);
    let sides: HashSet<&'static str> = selected_parts.iter().map(|part| part_side(&part.rel_base)).collect();
    let scope = match (filter, sides.iter().next()) {
        (Some(side), _) => upgrade::Scope::Selected(side),
        (None, Some(side)) if sides.len() == 1 => upgrade::Scope::Archive(side),
        _ => upgrade::Scope::Both,
    };
    let upgrade::Installed { old, other_half } = upgrade::old_versions(paths, project, source.as_ref(), scope).await?;
    let old_files: Vec<&str> =
        if confirmed { old.iter().flat_map(|o| o.own_files()).collect() } else { Vec::new() };
    let placement =
        layout.placement(incoming.files.iter().map(|(_, rel)| rel.as_str()), old_files.into_iter());
    let mut targets = Vec::with_capacity(incoming.files.len());
    for (_, rel) in &incoming.files {
        targets.push(assert_inside(&root, &layout.target(&placement, rel))?);
    }
    Ok(Staged {
        filter,
        skipped_server,
        sides,
        incoming,
        layout,
        placement,
        targets,
        old,
        other_half,
        source,
        confirmed,
    })
}

/// 安装分析结果到指定端，可按组件（`Some("server")` / `Some("client")` / `None`=全部）筛选写入。
/// `on_conflict` 决定别的模组也在用的文件是覆盖还是跳过；先问用户由 [`install_to_sides`] 负责。
#[allow(clippy::too_many_arguments)]
pub async fn install_to_project_filtered(
    paths: &Paths,
    analysis: &Analysis,
    project: &Project,
    mod_name: &str,
    archive_name: &str,
    extra: &Value,
    component_filter: Option<&str>,
    on_conflict: OnConflict,
) -> AppResult<InstallResult> {
    let root = PathBuf::from(&project.path);
    // 从这里开始到提交或回滚，其他安装与中断恢复都要等待
    let _guard = install_tx::lock().await;
    let mut staged = stage(paths, analysis, project, extra, component_filter).await?;
    let mut skip_note = None;
    let mut skipped = Vec::new();
    if on_conflict == OnConflict::Skip {
        let name = if mod_name.is_empty() { &analysis.name } else { mod_name };
        let me = staged.mod_id(analysis, name, archive_name);
        let found = conflicts::find(paths, project, &staged, &me).await?;
        skipped = staged.skip(&found.iter().map(|c| c.target.clone()).collect());
        if !skipped.is_empty() {
            skip_note = Some(format!("跳过了 {} 个其他模组也在用的文件，保留原来的版本：{}", skipped.len(), brief(&skipped)));
        }
        if staged.incoming.files.is_empty() && !skipped.is_empty() {
            return Ok(InstallResult {
                files_written: 0,
                manifest_id: String::new(),
                server_keys: Vec::new(),
                client_keys: Vec::new(),
                patcher_keys: Vec::new(),
                skipped_server: staged.skipped_server,
                removed_files: Vec::new(),
                retained_files: Vec::new(),
                note: "要写入的文件都和其他模组冲突，已全部跳过，没有安装".to_string(),
            });
        }
    }
    let Staged {
        filter,
        skipped_server,
        sides,
        incoming,
        layout,
        placement,
        targets,
        old,
        other_half,
        source,
        confirmed,
    } = staged;
    for ((_, rel), target) in incoming.files.iter().zip(&targets) {
        let readonly = std::fs::metadata(target).map(|m| m.permissions().readonly()).unwrap_or(false);
        if readonly && upgrade::is_user_config(rel) {
            return Err(AppError::new(format!(
                "{} 被设为只读，安装会覆盖它。请先取消只读（需要的话先备份）再安装",
                target.display()
            )));
        }
    }
    // 装服务端模组前先备份档案；备份失败不拦着安装，只在结果里提醒
    let profile_note = if sides.contains("server") {
        let label = if mod_name.is_empty() { archive_name } else { mod_name };
        let backup =
            crate::profile_backup::backup_profiles(paths, &project.id, &root, &format!("安装「{label}」前")).await;
        crate::profile_backup::describe(&backup)
    } else {
        None
    };

    let mut manifest_server_keys = if filter == Some("client") {
        Vec::new()
    } else {
        analysis.server_keys.clone()
    };
    let mut manifest_client_keys = if filter == Some("server") {
        Vec::new()
    } else {
        analysis.client_keys.clone()
    };
    let mut manifest_patcher_keys = if filter == Some("server") {
        Vec::new()
    } else {
        analysis.patcher_keys.clone()
    };
    let written: Vec<String> = incoming.files.iter().map(|(_, rel)| rel.clone()).collect();
    layout.drop_skipped_keys(
        &skipped,
        &written,
        &mut manifest_server_keys,
        &mut manifest_client_keys,
        &mut manifest_patcher_keys,
    );
    // SPT 核心组件始终保留独立身份，不并入其他模组的组件列表
    manifest_server_keys.retain(|k| !crate::detect::is_core_component("server", k));
    manifest_client_keys.retain(|k| !crate::detect::is_core_component("client", k));
    manifest_patcher_keys.retain(|k| !crate::detect::is_core_component("patcher", k));

    let manifest_id = uid();
    let effective_name = if !mod_name.is_empty() {
        mod_name.to_string()
    } else if !analysis.name.is_empty() {
        analysis.name.clone()
    } else {
        strip_archive_ext(archive_name)
    };
    let core_prepared = crate::core_replace::prepare_install(
        paths,
        project,
        &incoming.files,
        &targets,
        &manifest_id,
        &effective_name,
        archive_name,
    )
    .await?;
    let mut manifest = json!({
        "id": manifest_id,
        "name": effective_name,
        "version": analysis.version,
        "author": analysis.author,
        "archive": archive_name,
        "installedAt": crate::util::now_iso(),
        "compat": analysis.compat.as_ref().map(|c| compat_json(c).unwrap_or(Value::Null)),
        "serverKeys": manifest_server_keys,
        "clientKeys": manifest_client_keys,
        "patcherKeys": manifest_patcher_keys,
    });
    if !core_prepared.rels.is_empty() {
        manifest["replacedCoreFiles"] = json!(core_prepared.rels);
    }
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
    if extra.get("githubId").is_some() {
        for field in ["githubId", "githubRepo", "githubFile", "githubVersion"] {
            manifest[field] = extra.get(field).cloned().unwrap_or(json!(""));
        }
        // 用发布日期当版本号的项目，包里认出来的版本更像样
        let version = manifest["githubVersion"].as_str().unwrap_or("").to_string();
        if analysis.version.is_empty() || !crate::github::is_dated(&version) {
            manifest["version"] = json!(version);
        }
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

    // 这次安装没有提供的来源信息沿用旧清单，否则列表里会丢掉「前置 → 某模组」的标记
    for field in ["forgeName", "depFor", "dependencies"] {
        if extra.get(field).is_none() {
            if let Some(value) = old.iter().filter(|_| confirmed).find_map(|o| o.manifest.get(field)) {
                manifest[field] = value.clone();
            }
        }
    }
    // 别的模组清单里也有、这次会被覆盖的文件，装完后告诉用户（只用于提示，读不到清单不影响安装）
    let overlaps = {
        let owners = upgrade::owners_of(paths, project, &old, source.as_ref(), written.iter().map(String::as_str))
            .await
            .unwrap_or_default();
        let mut by_owner: Vec<(String, Vec<String>)> = Vec::new();
        for (rel, target) in written.iter().zip(&targets) {
            let Some(owner) = owners.get(&upgrade::real_key(target)) else { continue };
            match by_owner.iter_mut().find(|(name, _)| name == owner) {
                Some((_, files)) => files.push(rel.clone()),
                None => by_owner.push((owner.clone(), vec![rel.clone()])),
            }
        }
        by_owner
    };
    let stale = upgrade::plan_stale(StaleInput {
        paths,
        project,
        layout: &layout,
        old: &old,
        source: source.as_ref(),
        confirmed,
        new_rels: &written,
        new_targets: &targets,
    })
    .await?;

    let config_note = keep_replaced_configs(paths, project, &manifest, &old, &incoming, &targets).await?;

    let mut tx = InstallTx::begin(
        paths,
        install_tx::Plan {
            project_name: project.name.clone(),
            mod_name: manifest["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(archive_name).to_string(),
            root: root.clone(),
            copies: incoming.files.iter().map(|(src, _)| src.clone()).zip(targets).collect(),
            dirs: incoming.dirs.iter().map(|rel| layout.target(&placement, rel)).collect(),
            removals: stale.remove.iter().map(|(_, path)| path.clone()).collect(),
            prune: stale.prune.clone(),
            manifest: paths.manifest_dir(&project.id).join(format!("{manifest_id}.json")),
            old_manifests: old.iter().map(|o| o.file.clone()).filter(|f| !f.as_os_str().is_empty()).collect(),
        },
    )
    .await?;

    let outcome: AppResult<(Vec<String>, Vec<RetainedFile>)> = async {
        tx.copy_files().await?;
        let busy: HashSet<PathBuf> = tx.remove_stale().await.into_iter().collect();
        let mut retained = stale.retained.clone();
        let mut keep = stale.keep_in_manifest.clone();
        let mut removed = Vec::new();
        for (rel, path) in &stale.remove {
            if busy.contains(path) {
                retained.push(RetainedFile { path: rel.clone(), reason: "正被占用，没能删除".into() });
                keep.push(rel.clone());
            } else {
                removed.push(rel.clone());
            }
        }
        // 保留下来的旧文件仍归本模组，写进清单，卸载时才完整；SPT 核心文件单独走 core-backups 恢复，不放进可删文件清单
        let owned_files: Vec<&String> = written
            .iter()
            .chain(&keep)
            .filter(|rel| crate::detect::core_owner_of_rel(rel).is_none())
            .collect();
        manifest["files"] = json!(owned_files);
        if !stale.settled.is_empty() {
            manifest["retainedFiles"] = json!(stale.settled);
        }
        tx.write_manifest(&manifest).await?;
        tx.commit().await?;
        Ok((removed, retained))
    }
    .await;
    let (removed_files, retained_files) = match outcome {
        Ok(value) => value,
        Err(err) => {
            let problems = tx.rollback().await;
            return Err(AppError::new(if problems.is_empty() {
                format!("{}。已恢复到安装前的状态", err.error)
            } else {
                format!(
                    "{}。恢复时有 {} 个文件没能还原：{}。请关闭游戏和服务端后重启管理器，会自动再试",
                    err.error,
                    problems.len(),
                    brief(&problems)
                )
            }));
        }
    };

    if let Err(err) = crate::core_replace::commit_prepared(&core_prepared, &root).await {
        crate::applog::warn("core", format!("记录核心文件替换状态失败: {}", err.error));
    }

    // 这些模组项有清单了，不再需要单独记录的关联
    let mut settled = crate::library::mod_keys(&manifest);
    settled.extend(old.iter().filter(|o| o.file.as_os_str().is_empty()).flat_map(|o| crate::library::mod_keys(&o.manifest)));
    crate::links::forget(paths, project, &settled).await;

    let mut notes = Vec::new();
    if !placement.kept_disabled.is_empty() {
        notes.push(format!("{} 当前是停用状态，已更新停用的文件，没有自动启用", brief(&placement.kept_disabled)));
    }
    if !placement.duplicates.is_empty() {
        notes.push(format!("停用目录里还有同名的旧副本没有处理：{}", brief(&placement.duplicates)));
    }
    if other_half {
        let side = if sides.contains("server") { "客户端" } else { "服务端" };
        notes.push(format!("这个压缩包不含{side}部分，之前单独安装的{side}部分没有改动"));
    }
    notes.extend(skip_note);
    if !core_prepared.rels.is_empty() {
        notes.push(format!(
            "已按模组替换方式覆盖 {} 个 SPT 核心文件并自动备份原版：{}",
            core_prepared.rels.len(),
            brief(&core_prepared.rels)
        ));
    }
    for (owner, files) in &overlaps {
        notes.push(format!(
            "{} 个文件「{owner}」也装在同一位置，已换成这次安装的版本：{}",
            files.len(),
            brief(files)
        ));
    }
    if !removed_files.is_empty() {
        notes.push(format!("清理了 {} 个旧版遗留文件", removed_files.len()));
    }
    if !retained_files.is_empty() {
        let list: Vec<String> = retained_files.iter().map(|f| format!("{}（{}）", f.path, f.reason)).collect();
        notes.push(format!("保留了 {} 个新版不再包含的旧文件：{}", list.len(), brief(&list)));
    }
    notes.extend(config_note);
    if let Some(note) = profile_note {
        notes.push(note);
    }
    let hollow: Vec<String> = stale
        .prune
        .iter()
        .filter(|dir| dir.is_dir() && win_key(&dir.to_string_lossy()).contains("\\user\\mods\\"))
        .map(|dir| relative_string(&root, dir))
        .collect();
    if !hollow.is_empty() {
        notes.push(format!(
            "{} 里只剩保留的文件，服务端启动时会提示找不到 DLL 并跳过它，确认不需要后可以手动删除",
            brief(&hollow)
        ));
    }
    Ok(InstallResult {
        files_written: written.len(),
        manifest_id,
        server_keys: manifest_server_keys,
        client_keys: manifest_client_keys,
        patcher_keys: manifest_patcher_keys,
        skipped_server,
        removed_files,
        retained_files,
        note: notes.join("；"),
    })
}

/// 新版会覆盖同名的配置文件。用户改过的先复制一份到数据目录的 `config-backups\<端>\`，返回给用户看的说明。
/// 备份不了就不安装：自动更新时没人盯着，不能悄悄丢掉用户的设置。
async fn keep_replaced_configs(
    paths: &Paths,
    project: &Project,
    manifest: &Value,
    old: &[upgrade::OldVersion],
    incoming: &Incoming,
    targets: &[PathBuf],
) -> AppResult<Option<String>> {
    // 有安装记录的文件：安装时间之后没动过，说明还是模组自带的内容
    let mut installed: HashMap<String, i64> = HashMap::new();
    for version in old {
        let time = version.manifest.get("installedAt").and_then(Value::as_str);
        let Some(time) = time.and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()) else { continue };
        for rel in version.files() {
            let at = installed.entry(win_key(rel)).or_insert(0);
            *at = (*at).max(time.timestamp_millis());
        }
    }
    let dir = paths.data_dir.join("config-backups").join(&project.id).join(format!(
        "{}-{}",
        chrono::Local::now().format("%Y%m%d-%H%M%S"),
        crate::util::sanitize_name(manifest["name"].as_str().unwrap_or(""))
    ));
    let mut kept = Vec::new();
    for ((src, rel), target) in incoming.files.iter().zip(targets) {
        if !upgrade::is_user_config(rel) {
            continue;
        }
        let Ok(meta) = std::fs::metadata(target) else { continue };
        let untouched = installed.get(&win_key(rel)).is_some_and(|at| install_tx::mtime_ms(&meta) <= at + 2_000);
        if untouched || tokio::fs::read(target).await? == tokio::fs::read(src).await? {
            continue;
        }
        let copy = dir.join(rel);
        if let Some(parent) = copy.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::copy(target, &copy)
            .await
            .map_err(|err| AppError::new(format!("备份你改过的配置 {rel} 失败，没有安装: {err}")))?;
        kept.push(rel.clone());
    }
    Ok((!kept.is_empty())
        .then(|| format!("{} 个你改过的配置被新版覆盖，原文件已备份到 {}：{}", kept.len(), dir.display(), brief(&kept))))
}

/// 要写入的文件（来源，清单路径）与目录。清单路径相对游戏目录，按启用时的位置记录。
#[derive(Default)]
struct Incoming {
    files: Vec<(PathBuf, String)>,
    dirs: Vec<String>,
    index: HashMap<String, usize>,
}

impl Incoming {
    fn add_file(&mut self, src: PathBuf, rel: String) {
        match self.index.get(&win_key(&rel)) {
            Some(&at) => self.files[at] = (src, rel), // 同一目标出现多次时以后面的为准
            None => {
                self.index.insert(win_key(&rel), self.files.len());
                self.files.push((src, rel));
            }
        }
    }

    /// 与 `copy_tree` 一致：跳过压缩包里的链接，空目录也会建立。
    fn add_tree(&mut self, src: &Path, rel: &str) -> AppResult<()> {
        self.dirs.push(rel.to_string());
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let child = format!("{rel}\\{}", entry.file_name().to_string_lossy());
            if kind.is_dir() {
                self.add_tree(&entry.path(), &child)?;
            } else if kind.is_file() {
                self.add_file(entry.path(), child);
            }
        }
        Ok(())
    }
}

fn collect_incoming(root: &Path, base: &str, parts: &[&Part]) -> AppResult<Incoming> {
    let mut out = Incoming::default();
    for part in parts {
        let folder = part.folder_name.clone().unwrap_or_default();
        let mods = root.join(base).join("user").join("mods");
        let base_dir = match part.rel_base.as_str() {
            "ROOT" => root.to_path_buf(),
            "SERVER" => root.join(base),
            "SERVER_USER" => root.join(base).join("user"),
            "SERVER_MODS" => mods,
            "RAW_SERVER_MOD" => mods.join(folder),
            "RAW_CLIENT_PLUGIN" => root.join("BepInEx").join("plugins").join(folder),
            other => root.join(other),
        };
        let name = part.src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let is_dir = std::fs::metadata(&part.src)?.is_dir();
        // 根目录组件的文件夹连同名称一起放进游戏目录，其他组件只放文件夹里的内容
        let target = if is_dir && part.rel_base != "ROOT" { base_dir } else { base_dir.join(&name) };
        let rel = relative_string(root, &assert_inside(root, &target)?);
        if is_dir {
            out.add_tree(&part.src, &rel)?;
        } else {
            out.add_file(part.src.clone(), rel);
        }
    }
    Ok(out)
}

/// 这份分析结果装进游戏目录后，每个文件在哪里：（来源，相对路径）。`base` 是服务端目录名。
/// 整理压缩包目录结构时，用它算出规范的位置，和真正安装时完全一致。
pub(crate) fn planned_files(root: &Path, base: &str, analysis: &Analysis) -> AppResult<Vec<(PathBuf, String)>> {
    let parts: Vec<&Part> = analysis.parts.iter().collect();
    Ok(collect_incoming(root, base, &parts)?.files)
}

/// 文件在模组里的用途，给整理目录用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileKind {
    Client,
    Patcher,
    Server,
    Library,
    Other,
}

pub(crate) fn file_kind(path: &Path) -> FileKind {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if name == "package.json" {
        // 别的工具也用这个文件名；服务端模组的会写明入口或适配的 SPT 版本
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let server = ["\"sptVersion\"", "\"akiVersion\"", "\"main\""].iter().any(|k| text.contains(k));
        return if server { FileKind::Server } else { FileKind::Other };
    }
    if !name.ends_with(".dll") {
        return FileKind::Other;
    }
    match std::fs::read(path).map(|bytes| dll_role_of_bytes(&bytes)) {
        Ok(DllRole::Client) => FileKind::Client,
        Ok(DllRole::Patcher) => FileKind::Patcher,
        Ok(DllRole::Server) => FileKind::Server,
        _ => FileKind::Library,
    }
}

/// 放在压缩包最外层时，安装会不会跳过它（说明文件、说明目录、可选内容）。
pub(crate) fn stays_out(top: &str, is_dir: bool) -> bool {
    let lower = top.to_lowercase();
    is_optional_name(&lower) || is_doc(&Entry { name: top.to_string(), lower, is_dir, path: PathBuf::new() })
}

/// 最外层有没有规范的目录（BepInEx、SPT、user…）。
pub(crate) fn has_known_root(tops: &[String]) -> bool {
    tops.iter().any(|t| KNOWN_ROOTS.contains(&t.to_lowercase().as_str()))
}

/// 安装到多个端的结果：每一端一行，`error` 为有任何一端没装上时给用户看的总说明。
pub struct SidesReport {
    pub rows: Vec<Value>,
    pub error: Option<String>,
}

/// 安装到多个端的结果：发现冲突、需要先问用户，或者已经装完。
pub enum SidesOutcome {
    /// 会覆盖其他模组的文件（格式见 [`Scan::groups`]）。所有端都还没有改动
    Conflicts(Vec<Value>),
    Done(SidesReport),
}

/// 每一端都装同样的组件，见 [`install_to_each`]。
#[allow(clippy::too_many_arguments)]
pub async fn install_to_sides(
    paths: &Paths,
    analysis: &Analysis,
    targets: &[Project],
    mod_name: &str,
    archive_name: &str,
    extra: &Value,
    component_filter: Option<&str>,
    on_conflict: Option<OnConflict>,
) -> SidesOutcome {
    let targets = same_side(targets, component_filter);
    install_to_each(paths, analysis, &targets, mod_name, archive_name, extra, on_conflict).await
}

/// 各端都只装 `component_filter` 这一侧（`None` 为全部）。
pub fn same_side<'a>(targets: &[Project], component_filter: Option<&'a str>) -> Vec<(Project, Option<&'a str>)> {
    targets.iter().map(|project| (project.clone(), component_filter)).collect()
}

/// 依次安装到各端，`targets` 为（端，只装哪一侧）。
/// `on_conflict` 为 `None` 时先检查全部端，发现会覆盖其他模组的文件就原样返回，不写任何文件。
///
/// 某一端失败时它自己会恢复原样，后面的端不再安装，避免两端版本越差越远；
/// 每一端装没装上都写进结果。
pub async fn install_to_each(
    paths: &Paths,
    analysis: &Analysis,
    targets: &[(Project, Option<&str>)],
    mod_name: &str,
    archive_name: &str,
    extra: &Value,
    on_conflict: Option<OnConflict>,
) -> SidesOutcome {
    if on_conflict.is_none() {
        let mut scan = Scan::default();
        scan.add(paths, analysis, targets, mod_name, archive_name, extra).await;
        if !scan.groups.is_empty() {
            return SidesOutcome::Conflicts(scan.groups);
        }
    }
    let on_conflict = on_conflict.unwrap_or(OnConflict::Overwrite);
    let mut rows = Vec::new();
    let mut lines = Vec::new();
    let mut first_error: Option<String> = None;
    for (project, component_filter) in targets {
        let mut row = json!({ "project": project.id, "projectId": project.id, "projectName": project.name });
        if first_error.is_some() {
            row["ok"] = json!(false);
            row["skipped"] = json!(true);
            row["error"] = json!("前面的端安装失败，这一端没有安装，保持原样");
            lines.push(format!("{}没有安装，保持原样", project.name));
            rows.push(row);
            continue;
        }
        let installed = install_to_project_filtered(
            paths,
            analysis,
            project,
            mod_name,
            archive_name,
            extra,
            *component_filter,
            on_conflict,
        )
        .await;
        match installed {
            Ok(result) => {
                let note = if result.note.is_empty() { String::new() } else { format!("（{}）", result.note) };
                lines.push(format!("{}已安装 {} 个文件{note}", project.name, result.files_written));
                row["ok"] = json!(true);
                if let (Some(row), Ok(Value::Object(fields))) = (row.as_object_mut(), serde_json::to_value(&result)) {
                    row.extend(fields);
                }
            }
            Err(err) => {
                lines.push(format!("{}安装失败：{}", project.name, err.error));
                row["ok"] = json!(false);
                row["error"] = json!(err.error);
                first_error = Some(err.error);
            }
        }
        rows.push(row);
    }
    let error = first_error.map(|err| if targets.len() > 1 { lines.join("；") } else { err });
    SidesOutcome::Done(SidesReport { rows, error })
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
            // 改过名的压缩包按原来的文件名识别：安装文件夹名和适配版本都可能取自它，不能因为改名变样
            let origin = crate::library::Library::new(paths).origin(archive_path).await;
            let base = strip_archive_ext(origin.as_deref().unwrap_or(archive_name));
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
        let err = install_to_project_filtered(&paths, &analysis, &project, "", "Foo.zip", &json!({}), Some("server"), OnConflict::Overwrite).await.unwrap_err();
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

    #[test]
    fn builtin_zip_extracts_full_contents() {
        use std::io::Write;
        let paths = test_paths();
        let dir = layout(&paths, &[]);
        let archive = dir.join("Demo-1.0.zip");
        // 足够大的内容，让解压分多次读写，任何截断都会体现在长度和内容上
        let big: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        {
            let file = std::fs::File::create(&archive).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zip.add_directory("BepInEx/config/", opts).unwrap();
            zip.start_file("BepInEx/plugins/Demo/Demo.dll", opts).unwrap();
            zip.write_all(&big).unwrap();
            zip.start_file("BepInEx/plugins/Demo/说明.txt", opts).unwrap();
            zip.write_all("中文".as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        let dest = dir.join("out");
        std::fs::create_dir_all(&dest).unwrap();
        let result = extract_zip(&archive, &dest);
        let dll = std::fs::read(dest.join("BepInEx/plugins/Demo/Demo.dll"));
        let txt = std::fs::read_to_string(dest.join("BepInEx/plugins/Demo/说明.txt"));
        let config_dir = dest.join("BepInEx/config").is_dir();
        let _ = std::fs::remove_dir_all(&paths.app_dir);
        result.unwrap();
        assert_eq!(dll.unwrap(), big);
        assert_eq!(txt.unwrap(), "中文");
        assert!(config_dir);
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

#[cfg(all(test, windows))]
mod upgrade_tests {
    use super::*;
    use crate::forge_ops::archive_source;
    use crate::install_tx::tests::{put, snapshot};
    use crate::instances::create_junction;
    use crate::library::Library;
    use crate::mods::{toggle_mod, uninstall_component};
    use crate::util::{file_identity, is_link, read_json_safe, remove_link, write_json};
    use std::os::windows::fs::OpenOptionsExt;

    const CLIENT: &[u8] = b"MZ....BSJB....BepInEx....UnityEngine";
    const SERVER: &[u8] = b"MZ....BSJB....SPTarkov.Server.Core....SPTarkov.DI";

    struct Env {
        paths: Paths,
        main: Project,
        fika: Project,
    }

    impl Env {
        /// `base` 为服务端目录名（SPT / SPT_Runtime），空字符串表示没有服务端
        fn new(tag: &str, base: &str) -> Self {
            let root = std::env::temp_dir().join(format!("spt-upg-{tag}-{}", uid()));
            let project = |id: &str, name: &str| Project {
                id: id.into(),
                name: name.into(),
                kind: id.into(),
                path: root.join(id).to_string_lossy().into(),
            };
            let env = Self {
                paths: Paths::new(root.clone(), root.join("data")),
                main: project("main", "主端"),
                fika: project("headless", "Fika 端"),
            };
            for side in [&env.main, &env.fika] {
                std::fs::create_dir_all(Path::new(&side.path).join(r"BepInEx\plugins")).unwrap();
                if !base.is_empty() {
                    put(Path::new(&side.path), &format!("{base}\\SPT.Server.exe"), b"");
                }
            }
            env
        }

        fn game(&self) -> PathBuf {
            PathBuf::from(&self.main.path)
        }

        async fn package(&self, files: &[(&str, &[u8])]) -> Analysis {
            let dir = self.paths.temp_root.join(uid());
            for (rel, data) in files {
                put(&dir, rel, data);
            }
            analyze_extract(&self.paths, &dir, "Demo").await.unwrap()
        }

        async fn install(&self, files: &[(&str, &[u8])], extra: Value) -> AppResult<InstallResult> {
            let analysis = self.package(files).await;
            install_to_project(&self.paths, &analysis, &self.main, "Demo", "Demo.zip", &extra).await
        }

        async fn manifests(&self) -> Vec<Value> {
            crate::mods::read_manifests(&self.paths, "main").await
        }

        fn assert_no_transactions(&self) {
            let count = std::fs::read_dir(&self.paths.transaction_root).map(|d| d.count()).unwrap_or(0);
            assert_eq!(count, 0, "事务目录应已清理");
        }
    }

    impl Drop for Env {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.paths.app_dir);
        }
    }

    fn forge(version: &str) -> Value {
        json!({ "forgeId": "77", "forgeVersion": version })
    }

    fn files_of(manifest: &Value) -> Vec<&str> {
        manifest["files"].as_array().unwrap().iter().filter_map(Value::as_str).collect()
    }

    /// 让压缩包里的某个文件读不出来，复制到它时失败
    fn lock_source(analysis: &Analysis, name: &str) -> std::fs::File {
        let path = analysis
            .parts
            .iter()
            .flat_map(|p| walkdir::WalkDir::new(&p.src).into_iter().flatten())
            .find(|e| e.file_name() == name)
            .unwrap()
            .into_path();
        std::fs::OpenOptions::new().read(true).share_mode(0).open(path).unwrap()
    }

    #[tokio::test]
    async fn failure_half_way_leaves_everything_as_it_was() {
        let env = Env::new("half", "SPT_Runtime");
        env.install(
            &[
                ("BepInEx/plugins/Demo/Demo.dll", CLIENT),
                ("BepInEx/plugins/Demo/gone-in-v2.dll", CLIENT),
                ("SPT/user/mods/Demo/Demo.Server.dll", SERVER),
            ],
            forge("1.0.0"),
        )
        .await
        .unwrap();
        put(&env.game(), r"BepInEx\config\demo.cfg", b"user setting");
        let game = snapshot(&env.game());
        let manifests = snapshot(&env.paths.manifest_root);

        let v2 = env
            .package(&[
                ("BepInEx/config/demo.cfg", b"default"),
                ("BepInEx/plugins/Demo/Demo.dll", b"MZ..BSJB..BepInEx..UnityEngine..v2"),
                ("BepInEx/plugins/Demo/new/extra.dll", CLIENT),
                ("SPT/user/mods/Demo/Demo.Server.dll", b"MZ..BSJB..SPTarkov.Server.Core..v2"),
                ("SPT/user/mods/Demo/z-last.json", b"{}"),
            ])
            .await;
        let held = lock_source(&v2, "z-last.json");
        let err = install_to_project(&env.paths, &v2, &env.main, "Demo", "Demo.zip", &forge("2.0.0")).await.unwrap_err();
        drop(held);
        assert!(err.error.contains("已恢复到安装前的状态"), "{}", err.error);
        assert_eq!(snapshot(&env.game()), game);
        assert_eq!(snapshot(&env.paths.manifest_root), manifests);
        env.assert_no_transactions();

        // 排除问题后可以正常升级
        let done = install_to_project(&env.paths, &v2, &env.main, "Demo", "Demo.zip", &forge("2.0.0")).await.unwrap();
        assert_eq!(done.removed_files, vec![r"BepInEx\plugins\Demo\gone-in-v2.dll"]);
        assert!(env.game().join(r"SPT_Runtime\user\mods\Demo\z-last.json").exists());
    }

    #[tokio::test]
    async fn manifest_write_failure_rolls_back() {
        let env = Env::new("manifest", "SPT");
        put(&env.game(), r"BepInEx\plugins\Demo\Demo.dll", b"installed by hand");
        // 清单目录的位置被一个文件占住：复制能完成，写清单必然失败
        put(&env.paths.manifest_root, "main", b"not a directory");
        let before = snapshot(&env.game());
        let err = env
            .install(
                &[("BepInEx/plugins/Demo/Demo.dll", CLIENT), ("SPT/user/mods/Demo/Demo.Server.dll", SERVER)],
                forge("1.0.0"),
            )
            .await
            .unwrap_err();
        assert!(err.error.contains("安装清单") && err.error.contains("已恢复"), "{}", err.error);
        assert_eq!(snapshot(&env.game()), before);
        env.assert_no_transactions();
    }

    #[tokio::test]
    async fn renamed_files_are_cleaned_and_user_config_is_kept() {
        for base in ["SPT", "SPT_Runtime"] {
            let env = Env::new("rename", base);
            let game = env.game();
            env.install(
                &[
                    ("BepInEx/plugins/OldName/OldName.dll", CLIENT),
                    ("BepInEx/plugins/OldName/assets/a.bundle", b"x"),
                    ("BepInEx/config/oldname.cfg", b"x"),
                    ("BepInEx/plugins/Single.dll", CLIENT),
                    ("SPT/user/mods/OldServer/OldServer.dll", SERVER),
                    ("SPT/user/mods/OldServer/db/items.json", b"{}"),
                    ("SPT/user/mods/OldServer/config/config.json", b"{}"),
                ],
                forge("1.0.0"),
            )
            .await
            .unwrap();
            put(&game, r"BepInEx\plugins\Unrelated.dll", b"someone else");
            let v2: &[(&str, &[u8])] = &[
                ("BepInEx/plugins/NewName/NewName.dll", CLIENT),
                ("SPT/user/mods/NewServer/NewServer.dll", SERVER),
            ];
            let done = env.install(v2, forge("2.0.0")).await.unwrap();

            assert!(!game.join(r"BepInEx\plugins\OldName").exists(), "旧文件夹应整个清掉");
            assert!(!game.join(r"BepInEx\plugins\Single.dll").exists());
            assert!(game.join(r"BepInEx\plugins\Unrelated.dll").exists());
            let server = game.join(base).join(r"user\mods");
            assert!(!server.join(r"OldServer\OldServer.dll").exists() && !server.join(r"OldServer\db").exists());
            assert!(server.join(r"OldServer\config\config.json").exists(), "用户配置默认保留");
            assert!(game.join(r"BepInEx\config\oldname.cfg").exists());
            assert!(server.join(r"NewServer\NewServer.dll").exists());

            let mut kept: Vec<&str> = done.retained_files.iter().map(|f| f.path.as_str()).collect();
            kept.sort();
            let server_config = format!(r"{base}\user\mods\OldServer\config\config.json");
            assert_eq!(kept, vec![r"BepInEx\config\oldname.cfg", server_config.as_str()]);
            assert!(done.retained_files.iter().all(|f| f.reason == "用户配置"));
            assert!(done.note.contains("清理了 5 个") && done.note.contains("找不到 DLL"), "{}", done.note);

            let manifests = env.manifests().await;
            assert_eq!(manifests.len(), 1, "旧清单应被取代");
            let files = files_of(&manifests[0]);
            assert!(files.contains(&server_config.as_str()) && !files.iter().any(|f| f.contains("OldName.dll")));

            // 再次升级：保留过的配置继续保留，不重复提示
            let again = env.install(v2, forge("2.1.0")).await.unwrap();
            assert!(again.retained_files.is_empty() && again.note.is_empty(), "{}", again.note);
            assert!(server.join(r"OldServer\config\config.json").exists());
            assert!(files_of(&env.manifests().await[0]).contains(&server_config.as_str()));
            env.assert_no_transactions();
        }
    }

    #[tokio::test]
    async fn files_used_by_other_mods_are_not_removed() {
        let env = Env::new("shared", "SPT");
        let lib = r"BepInEx\plugins\Common\lib.dll";
        env.install(
            &[("BepInEx/plugins/Demo.dll", CLIENT), ("BepInEx/plugins/Common/lib.dll", CLIENT)],
            forge("1.0.0"),
        )
        .await
        .unwrap();
        write_json(
            env.paths.manifest_dir("main").join("other.json"),
            &json!({ "id": "other", "name": "另一个模组", "clientKeys": ["Common"], "files": [lib.to_uppercase()], "projectPath": env.main.path }),
        )
        .await
        .unwrap();
        let done = env.install(&[("BepInEx/plugins/Demo2.dll", CLIENT)], forge("2.0.0")).await.unwrap();
        assert!(env.game().join(lib).exists());
        assert!(!env.game().join(r"BepInEx\plugins\Demo.dll").exists());
        assert_eq!(done.retained_files.len(), 1);
        assert!(done.retained_files[0].reason.contains("另一个模组"));
        let manifests = env.manifests().await;
        let mine = manifests.iter().find(|m| m["id"] != "other").unwrap();
        assert!(!files_of(mine).contains(&lib), "归别的模组的文件不应留在本模组清单里");
    }

    #[tokio::test]
    async fn overwriting_another_mods_file_is_reported() {
        let env = Env::new("overlap", "SPT");
        let lib = r"BepInEx\plugins\Common\lib.dll";
        put(&env.game(), lib, b"from other mod");
        write_json(
            env.paths.manifest_dir("main").join("other.json"),
            &json!({ "id": "other", "name": "另一个模组", "clientKeys": ["Common"], "files": [lib.to_uppercase().replace('\\', "/")], "projectPath": env.main.path }),
        )
        .await
        .unwrap();
        let done = env
            .install(&[("BepInEx/plugins/Demo.dll", CLIENT), ("BepInEx/plugins/Common/lib.dll", CLIENT)], forge("1.0.0"))
            .await
            .unwrap();
        assert!(done.note.contains("1 个文件「另一个模组」也装在同一位置"), "{}", done.note);
        assert!(done.note.contains(lib), "{}", done.note);
        assert_eq!(std::fs::read(env.game().join(lib)).unwrap(), CLIENT);

        // 升级自己时，旧版本的文件不算「别的模组」
        let again = env.install(&[("BepInEx/plugins/Demo.dll", CLIENT)], forge("2.0.0")).await.unwrap();
        assert!(!again.note.contains("Demo.dll"), "{}", again.note);
    }

    #[tokio::test]
    async fn linked_folders_never_lose_files_of_the_other_end() {
        let env = Env::new("junction", "SPT");
        let game = env.game();
        let other = PathBuf::from(&env.fika.path).join(r"BepInEx\plugins\Linked");
        put(&other, "Linked.dll", b"other end v1");
        put(&other, "old-helper.dll", b"other end helper");
        let link = game.join(r"BepInEx\plugins\Linked");
        std::fs::create_dir_all(&link).unwrap();
        create_junction(&other, &link).unwrap();
        write_json(
            env.paths.manifest_dir("main").join("v1.json"),
            &json!({
                "id": "v1", "forgeId": 77, "forgeVersion": "1.0.0", "installedAt": crate::util::now_iso(),
                "clientKeys": ["Linked"], "projectPath": env.main.path,
                "files": [r"BepInEx\plugins\Linked\Linked.dll", r"BepInEx\plugins\Linked\old-helper.dll"],
            }),
        )
        .await
        .unwrap();

        // 经链接写入后失败：另一端的文件也要还原，链接本身不变
        let before = snapshot(&other);
        let v2 = env.package(&[("BepInEx/plugins/Linked/Linked.dll", CLIENT), ("BepInEx/plugins/Linked/z.dll", CLIENT)]).await;
        let held = lock_source(&v2, "z.dll");
        install_to_project(&env.paths, &v2, &env.main, "Linked", "Linked.zip", &forge("2.0.0")).await.unwrap_err();
        drop(held);
        assert_eq!(snapshot(&other), before);
        assert!(is_link(&link));

        // 升级改名：旧文件夹是链接，另一端的文件一个都不删
        let done = env.install(&[("BepInEx/plugins/Renamed/Renamed.dll", CLIENT)], forge("2.0.0")).await.unwrap();
        assert_eq!(snapshot(&other), before);
        assert!(done.removed_files.is_empty() && is_link(&link));
        assert_eq!(done.retained_files.len(), 2);
        assert!(done.retained_files.iter().all(|f| f.reason.contains("链接")), "{:?}", done.retained_files);
        remove_link(&link).await.unwrap();
    }

    #[tokio::test]
    async fn hard_linked_files_of_the_other_end_stay_untouched() {
        let env = Env::new("hardlink", "SPT");
        let mine = put(&env.game(), "ReShade.ini", b"shared");
        let other = PathBuf::from(&env.fika.path).join("ReShade.ini");
        std::fs::hard_link(&mine, &other).unwrap();
        let files: &[(&str, &[u8])] = &[("dxgi.dll", b"MZ native"), ("ReShade.ini", b"preset")];
        let pack = env.package(files).await;
        let held = lock_source(&pack, "ReShade.ini");
        install_to_project(&env.paths, &pack, &env.main, "ReShade", "r.zip", &json!({})).await.unwrap_err();
        drop(held);
        assert_eq!(file_identity(&mine).unwrap(), file_identity(&other).unwrap(), "失败后仍是同一个硬链接文件");
        assert!(!env.game().join("dxgi.dll").exists());
        env.install(files, json!({})).await.unwrap();
        assert_eq!(std::fs::read(&mine).unwrap(), b"preset");
        assert_eq!(std::fs::read(&other).unwrap(), b"shared");
    }

    /// `SPT_Runtime` 是指向 `SPT` 的交接点时，新旧清单路径不同但指向同一个文件，不能当旧文件删掉
    #[tokio::test]
    async fn aliased_server_dir_does_not_delete_the_new_files() {
        let env = Env::new("alias", "SPT");
        let game = env.game();
        env.install(&[("SPT/user/mods/Demo/Demo.dll", SERVER)], forge("1.0.0")).await.unwrap();
        let alias = game.join("SPT_Runtime");
        std::fs::create_dir_all(&alias).unwrap();
        create_junction(&game.join("SPT"), &alias).unwrap();
        let done = env.install(&[("SPT/user/mods/Demo/Demo.dll", b"MZ..BSJB..SPTarkov.DI..v2")], forge("2.0.0")).await.unwrap();
        assert!(done.removed_files.is_empty());
        assert_eq!(std::fs::read(game.join(r"SPT\user\mods\Demo\Demo.dll")).unwrap(), b"MZ..BSJB..SPTarkov.DI..v2");
        remove_link(&alias).await.unwrap();
    }

    #[tokio::test]
    async fn disabled_mods_are_upgraded_in_place_and_stay_disabled() {
        for base in ["SPT", "SPT_Runtime"] {
            let env = Env::new("disabled", base);
            let game = env.game();
            env.install(
                &[
                    ("BepInEx/plugins/Demo/Demo.dll", CLIENT),
                    ("BepInEx/plugins/Demo/old.dll", CLIENT),
                    ("SPT/user/mods/OldServer/OldServer.dll", SERVER),
                ],
                forge("1.0.0"),
            )
            .await
            .unwrap();
            toggle_mod(&env.main, "client", "Demo", false).await.unwrap();
            toggle_mod(&env.main, "server", "OldServer", false).await.unwrap();

            let v2: &[(&str, &[u8])] = &[
                ("BepInEx/plugins/Demo/Demo.dll", b"MZ..BSJB..BepInEx..UnityEngine..v2"),
                ("SPT/user/mods/NewServer/NewServer.dll", SERVER),
            ];
            // 失败时停用目录同样还原
            let before = snapshot(&game);
            let pack = env.package(v2).await;
            let held = lock_source(&pack, "NewServer.dll");
            install_to_project(&env.paths, &pack, &env.main, "Demo", "Demo.zip", &forge("2.0.0")).await.unwrap_err();
            drop(held);
            assert_eq!(snapshot(&game), before);

            let done = env.install(v2, forge("2.0.0")).await.unwrap();
            let disabled = game.join(r"BepInEx\plugins_disabled\Demo");
            assert_eq!(std::fs::read(disabled.join("Demo.dll")).unwrap(), b"MZ..BSJB..BepInEx..UnityEngine..v2");
            assert!(!disabled.join("old.dll").exists());
            assert!(!game.join(r"BepInEx\plugins\Demo").exists(), "不能在启用目录里多出一份");
            // 服务端改了名：新文件夹跟随旧版的停用状态
            let dis_mods = game.join(base).join(r"user\dis_mods");
            assert!(dis_mods.join(r"NewServer\NewServer.dll").exists() && !dis_mods.join("OldServer").exists());
            assert!(!game.join(base).join(r"user\mods\NewServer").exists());
            assert!(done.note.contains("停用状态"), "{}", done.note);

            // 清单仍记录启用时的路径，之后可以正常启用和卸载
            assert!(files_of(&env.manifests().await[0]).contains(&r"BepInEx\plugins\Demo\Demo.dll"));
            toggle_mod(&env.main, "client", "Demo", true).await.unwrap();
            uninstall_component(&env.paths, &env.main, "client", "Demo", true, true).await.unwrap();
            uninstall_component(&env.paths, &env.main, "server", "NewServer", false, true).await.unwrap();
            assert!(env.manifests().await.is_empty());
        }
    }

    #[tokio::test]
    async fn uncertain_files_are_kept_and_listed() {
        let env = Env::new("unsure", "SPT");
        let game = env.game();
        env.install(
            &[
                ("BepInEx/plugins/Demo/Demo.dll", CLIENT),
                ("BepInEx/plugins/Demo/data.json", b"{}"),
                ("BepInEx/plugins/Demo/untouched.json", b"{}"),
                ("BepInEx/core/tool.dll", CLIENT),
            ],
            forge("1.0.0"),
        )
        .await
        .unwrap();
        let edited = put(&game, r"BepInEx\plugins\Demo\data.json", b"{\"mine\":1}");
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        std::fs::File::options().write(true).open(&edited).unwrap().set_modified(later).unwrap();
        let done = env.install(&[("BepInEx/plugins/Demo/Demo.dll", CLIENT)], forge("2.0.0")).await.unwrap();
        assert_eq!(done.removed_files, vec![r"BepInEx\plugins\Demo\untouched.json"]);
        assert!(edited.exists() && game.join(r"BepInEx\core\tool.dll").exists());
        let reason = |path: &str| done.retained_files.iter().find(|f| f.path == path).unwrap().reason.clone();
        assert_eq!(reason(r"BepInEx\plugins\Demo\data.json"), "安装后改动过");
        assert!(reason(r"BepInEx\core\tool.dll").contains("不在模组目录"));
        // 下一次升级时安装时间已经更新，仍然要记得这个文件是用户改过的
        env.install(&[("BepInEx/plugins/Demo/Demo.dll", CLIENT)], forge("3.0.0")).await.unwrap();
        assert!(edited.exists());
    }

    /// 只按名称匹配到的 Forge 编号可能是别的模组，不能据此删文件，也不能据此判断停用状态
    #[tokio::test]
    async fn name_matched_mods_never_delete_files() {
        let env = Env::new("fuzzy", "SPT");
        env.install(&[("BepInEx/plugins/SAIN/SAIN.dll", CLIENT)], forge("1.0.0")).await.unwrap();
        toggle_mod(&env.main, "client", "SAIN", false).await.unwrap();
        let done = env.install(&[("BepInEx/plugins/Addon.dll", CLIENT)], json!({ "forgeId": "77" })).await.unwrap();
        assert!(done.removed_files.is_empty());
        assert!(env.game().join(r"BepInEx\plugins_disabled\SAIN\SAIN.dll").exists());
        assert!(env.game().join(r"BepInEx\plugins\Addon.dll").exists());
        assert!(done.note.contains("无法确认"), "{}", done.note);
    }

    #[tokio::test]
    async fn patch_only_archives_do_not_wipe_the_mod() {
        let env = Env::new("patch", "SPT");
        env.install(&[("BepInEx/plugins/Demo/Demo.dll", CLIENT)], forge("1.0.0")).await.unwrap();
        let done = env
            .install(&[("BepInEx/plugins/Demo/fix.bundle", b"asset")], forge("1.0.1"))
            .await
            .unwrap();
        assert!(env.game().join(r"BepInEx\plugins\Demo\Demo.dll").exists());
        assert!(done.retained_files[0].reason.contains("补丁包"), "{}", done.note);
        // 之后装完整的新版本时照常清理
        let full = env.install(&[("BepInEx/plugins/Demo2.dll", CLIENT)], forge("2.0.0")).await.unwrap();
        assert_eq!(full.removed_files.len(), 2, "{}", full.note);
        assert!(!env.game().join(r"BepInEx\plugins\Demo").exists());
    }

    #[tokio::test]
    async fn locked_old_files_do_not_fail_the_upgrade() {
        let env = Env::new("locked", "SPT");
        env.install(&[("BepInEx/plugins/Old.dll", CLIENT)], forge("1.0.0")).await.unwrap();
        let old = env.game().join(r"BepInEx\plugins\Old.dll");
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&old).unwrap();
        let done = env.install(&[("BepInEx/plugins/New.dll", CLIENT)], forge("2.0.0")).await.unwrap();
        assert!(old.exists() && done.removed_files.is_empty());
        assert!(done.retained_files[0].reason.contains("正被占用"));
        drop(held);
        // 下次升级会再试一次
        let again = env.install(&[("BepInEx/plugins/New.dll", CLIENT)], forge("2.1.0")).await.unwrap();
        assert_eq!(again.removed_files, vec![r"BepInEx\plugins\Old.dll"]);
        assert!(!old.exists());
        env.assert_no_transactions();
    }

    #[tokio::test]
    async fn client_only_side_is_cleaned_too() {
        let env = Env::new("clientonly", "");
        let v1: &[(&str, &[u8])] =
            &[("BepInEx/plugins/Old.dll", CLIENT), ("SPT/user/mods/Demo/Demo.dll", SERVER)];
        let v2: &[(&str, &[u8])] =
            &[("BepInEx/plugins/New.dll", CLIENT), ("SPT/user/mods/Demo/Demo.dll", SERVER)];
        assert!(env.install(v1, forge("1.0.0")).await.unwrap().skipped_server);
        let done = env.install(v2, forge("2.0.0")).await.unwrap();
        assert!(done.skipped_server);
        assert_eq!(done.removed_files, vec![r"BepInEx\plugins\Old.dll"]);
        assert_eq!(env.manifests().await.len(), 1);
    }

    impl Env {
        /// 在压缩包目录里放一个包，并像列表页那样缓存分析结果
        async fn archive(&self, name: &str, files: &[(&str, &[u8])]) -> Analysis {
            let analysis = self.package(files).await;
            let file = put(&self.paths.app_dir.join("downloads"), name, name.as_bytes());
            let cache = json!({ "name": name, "analysis": analysis_summary(&analysis) });
            Library::new(&self.paths).analysis(&file, Some(cache)).await.unwrap();
            analysis
        }

        /// 记下这个包来自 Forge（从 Forge 下载或手动关联时都会写）
        async fn record(&self, name: &str, id: &str, version: &str) {
            let dir = self.paths.app_dir.join("downloads");
            let text = dir.to_string_lossy().to_string();
            Library::new(&self.paths).remember(&text, id, version, &dir.join(name)).await.unwrap();
            let config = crate::config::Config { archive_dir: text, ..Default::default() };
            let _ = crate::config::save_config(&self.paths, &config).await;
        }

        /// 与压缩包列表的安装命令相同：来源只看下载记录
        async fn install_listed(&self, name: &str, analysis: &Analysis, hint: Value) -> AppResult<InstallResult> {
            let dir = self.paths.app_dir.join("downloads").to_string_lossy().to_string();
            let extra = archive_source(&Library::new(&self.paths).downloads(&dir).await, name, Some(&hint));
            install_to_project(&self.paths, analysis, &self.main, "Demo", name, &extra).await
        }
    }

    #[tokio::test]
    async fn list_installs_take_the_source_from_the_download_record() {
        let env = Env::new("listed", "SPT");
        let old = env.game().join(r"BepInEx\plugins\Demo.dll");
        let v1 = env.archive("demo-1.zip", &[("BepInEx/plugins/Demo.dll", CLIENT)]).await;
        let v2 = env.archive("Demo-2.zip", &[("BepInEx/plugins/Demo2.dll", CLIENT)]).await;
        let v3 = env.archive("Demo-3.zip", &[("BepInEx/plugins/Demo3.dll", CLIENT)]).await;
        env.record("demo-1.zip", "77", "1.0.0").await;
        env.record("Demo-2.zip", "77", "2.0.0").await;

        // 界面按名称猜的编号与记录不同：以记录为准，也不借用它的名称
        env.install_listed("demo-1.zip", &v1, json!({ "id": 5, "name": "别的模组" })).await.unwrap();
        let m = &env.manifests().await[0];
        assert_eq!((&m["forgeId"], &m["forgeVersion"], &m["forgeName"]), (&json!(77), &json!("1.0.0"), &Value::Null));

        let done = env.install_listed("Demo-2.zip", &v2, json!({ "id": 77, "name": "Demo Mod" })).await.unwrap();
        assert_eq!(done.removed_files, vec![r"BepInEx\plugins\Demo.dll"]);
        assert!(!old.exists());
        let manifests = env.manifests().await;
        assert_eq!((manifests.len(), &manifests[0]["forgeName"]), (1, &json!("Demo Mod")));

        // 没有下载记录的包：名称匹配到的编号不可靠，不记编号也不删文件
        let done = env.install_listed("Demo-3.zip", &v3, json!({ "id": 77, "name": "Demo Mod" })).await.unwrap();
        assert!(done.removed_files.is_empty() && env.game().join(r"BepInEx\plugins\Demo2.dll").exists());
        let manifests = env.manifests().await;
        assert!(manifests.iter().any(|m| m["archive"] == "Demo-3.zip" && m["forgeId"].is_null()));

        // 下载后文件被换过：记录失效
        put(&env.paths.app_dir.join("downloads"), "Demo-2.zip", b"replaced by another file");
        let dir = env.paths.app_dir.join("downloads").to_string_lossy().to_string();
        assert_eq!(archive_source(&Library::new(&env.paths).downloads(&dir).await, "Demo-2.zip", None), json!({}));
    }

    /// 以前从列表安装的清单没有编号，升级时按下载记录补认；任何一处对不上都不补认
    #[tokio::test]
    async fn unmarked_installs_are_recognised_by_the_download_record() {
        for case in ["ok", "recorded later", "file changed", "other mod", "not analysed"] {
            let env = Env::new("unmarked", "SPT");
            let files: &[(&str, &[u8])] = &[("BepInEx/plugins/Demo.dll", CLIENT)];
            let v1 = env.archive("Demo-1.zip", files).await;
            if case != "recorded later" {
                env.record("Demo-1.zip", "77", "1.0.0").await;
            }
            install_to_project(&env.paths, &v1, &env.main, "Demo", "Demo-1.zip", &json!({})).await.unwrap();
            match case {
                "recorded later" => {
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                    env.record("Demo-1.zip", "77", "1.0.0").await;
                }
                "file changed" => {
                    put(&env.paths.app_dir.join("downloads"), "Demo-1.zip", b"replaced by another file");
                }
                // 另一个同名的包：里面的模组项和清单对不上
                "other mod" => {
                    env.archive("Demo-1.zip", &[("BepInEx/plugins/Unrelated.dll", CLIENT)]).await;
                    env.record("Demo-1.zip", "77", "1.0.0").await;
                    let file = env.paths.manifest_dir("main").join(format!("{}.json", env.manifests().await[0]["id"].as_str().unwrap()));
                    let mut manifest = env.manifests().await.remove(0);
                    manifest["installedAt"] = json!("2999-01-01T00:00:00.000Z");
                    write_json(file, &manifest).await.unwrap();
                }
                "not analysed" => {
                    for entry in std::fs::read_dir(env.paths.data_dir.join("library")).unwrap().flatten() {
                        if entry.file_name().to_string_lossy().starts_with("analysis-") {
                            std::fs::remove_file(entry.path()).unwrap();
                        }
                    }
                }
                _ => {}
            }

            // 失败时旧清单原样不动，不会留下补认的编号
            let v2 = env.package(&[("BepInEx/plugins/Demo2.dll", CLIENT)]).await;
            let before = (snapshot(&env.game()), snapshot(&env.paths.manifest_root));
            let held = lock_source(&v2, "Demo2.dll");
            install_to_project(&env.paths, &v2, &env.main, "Demo", "Demo-2.zip", &forge("2.0.0")).await.unwrap_err();
            drop(held);
            assert_eq!((snapshot(&env.game()), snapshot(&env.paths.manifest_root)), before, "{case}");

            let done = install_to_project(&env.paths, &v2, &env.main, "Demo", "Demo-2.zip", &forge("2.0.0")).await.unwrap();
            let cleaned = case == "ok";
            assert_eq!(env.game().join(r"BepInEx\plugins\Demo.dll").exists(), !cleaned, "{case}");
            assert_eq!(done.removed_files.len(), usize::from(cleaned), "{case}");
            assert_eq!(env.manifests().await.len(), if cleaned { 1 } else { 2 }, "{case}");
        }
    }

    /// 某次升级没认出来源（例如下载记录当时失效），旧文件留了下来：重新安装当前版本可以补清理
    #[tokio::test]
    async fn reinstalling_cleans_up_after_a_missed_upgrade() {
        let env = Env::new("missed", "SPT");
        let v1 = env.archive("Demo-1.zip", &[("BepInEx/plugins/Demo.dll", CLIENT)]).await;
        let v2 = env.archive("Demo-2.zip", &[("BepInEx/plugins/Demo2.dll", CLIENT)]).await;
        env.record("Demo-1.zip", "77", "1.0.0").await;
        env.record("Demo-2.zip", "77", "2.0.0").await;
        for (name, pack) in [("Demo-1.zip", &v1), ("Demo-2.zip", &v2)] {
            install_to_project(&env.paths, pack, &env.main, "Demo", name, &json!({})).await.unwrap();
        }
        assert_eq!(env.manifests().await.len(), 2);

        let done = env.install_listed("Demo-2.zip", &v2, json!({})).await.unwrap();
        assert_eq!(done.removed_files, vec![r"BepInEx\plugins\Demo.dll"]);
        assert!(env.game().join(r"BepInEx\plugins\Demo2.dll").exists());
        assert_eq!(env.manifests().await.len(), 1);
    }

    /// 同一个 Forge 模组把客户端和服务端分成两个包发布：后装的不能把先装的当旧版删掉
    #[tokio::test]
    async fn separately_published_halves_do_not_replace_each_other() {
        let env = Env::new("halves", "SPT");
        let game = env.game();
        env.install(&[("BepInEx/plugins/Demo.dll", CLIENT)], forge("1.0.0")).await.unwrap();
        let done = env.install(&[("SPT/user/mods/Demo/Demo.dll", SERVER)], forge("1.0.0")).await.unwrap();
        assert!(done.removed_files.is_empty() && done.retained_files.is_empty());
        assert!(done.note.contains("客户端部分没有改动"), "{}", done.note);
        assert!(game.join(r"BepInEx\plugins\Demo.dll").exists());
        assert_eq!(env.manifests().await.len(), 2);

        // 升级其中一半：只清理这一半的旧文件
        let done = env.install(&[("BepInEx/plugins/Demo2.dll", CLIENT)], forge("2.0.0")).await.unwrap();
        assert_eq!(done.removed_files, vec![r"BepInEx\plugins\Demo.dll"]);
        assert!(game.join(r"SPT\user\mods\Demo\Demo.dll").exists());
        // 之后合成一个包发布：两半都被取代
        let both: &[(&str, &[u8])] = &[("BepInEx/plugins/Demo3.dll", CLIENT), ("SPT/user/mods/Demo3/Demo3.dll", SERVER)];
        assert_eq!(env.install(both, forge("3.0.0")).await.unwrap().removed_files.len(), 2);
        assert_eq!(env.manifests().await.len(), 1);
    }

    #[tokio::test]
    async fn upgrades_keep_the_dependency_mark() {
        let env = Env::new("depfor", "SPT");
        let mut extra = forge("1.0.0");
        extra["depFor"] = json!({ "id": "9", "name": "Parent" });
        env.install(&[("BepInEx/plugins/Demo.dll", CLIENT)], extra).await.unwrap();
        env.install(&[("BepInEx/plugins/Demo.dll", CLIENT)], forge("2.0.0")).await.unwrap();
        let manifests = env.manifests().await;
        assert_eq!((manifests.len(), &manifests[0]["depFor"]["name"]), (1, &json!("Parent")));
    }

    #[tokio::test]
    async fn every_side_reports_its_own_result() {
        let env = Env::new("sides", "SPT");
        let pack = env.package(&[("BepInEx/plugins/Demo.dll", CLIENT)]).await;
        let both = [env.main.clone(), env.fika.clone()];
        let fika_dll = put(Path::new(&env.fika.path), r"BepInEx\plugins\Demo.dll", b"old");
        let run = |targets: Vec<Project>| {
            let (paths, pack) = (env.paths.clone(), pack.clone());
            async move {
                match install_to_sides(&paths, &pack, &targets, "Demo", "Demo.zip", &json!({}), None, None).await {
                    SidesOutcome::Done(report) => report,
                    SidesOutcome::Conflicts(groups) => panic!("不应有冲突: {groups:?}"),
                }
            }
        };

        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&fika_dll).unwrap();
        let report = run(both.to_vec()).await;
        let text = report.error.unwrap();
        assert!(text.contains("主端已安装 1 个文件") && text.contains("Fika 端安装失败"), "{text}");
        assert_eq!((report.rows[0]["ok"].clone(), report.rows[1]["ok"].clone()), (json!(true), json!(false)));

        // 前面的端失败：后面的端不动
        let report = run(vec![env.fika.clone(), env.main.clone()]).await;
        assert!(report.error.unwrap().contains("主端没有安装，保持原样"));
        assert_eq!(report.rows[1]["skipped"], json!(true));

        // 只装一端时不提另一端
        let report = run(vec![env.fika.clone()]).await;
        let text = report.error.unwrap();
        assert!(!text.contains("主端") && !text.contains("Fika 端"), "{text}");
        drop(held);

        let report = run(both.to_vec()).await;
        assert!(report.error.is_none());
        assert!(report.rows.iter().all(|r| r["ok"] == json!(true) && r["filesWritten"] == json!(1)));
        assert_eq!(report.rows[1]["projectName"], json!("Fika 端"));
        assert!(read_json_safe(env.paths.manifest_dir("headless").join(format!("{}.json", report.rows[1]["manifestId"].as_str().unwrap()))).await.is_some());
    }

    // ---------------- 安装前的冲突预览 ----------------

    const LIB: &str = r"BepInEx\plugins\Common\lib.dll";
    const DEMO: &[(&str, &[u8])] =
        &[("BepInEx/plugins/Demo.dll", CLIENT), ("BepInEx/plugins/Common/lib.dll", CLIENT)];

    impl Env {
        /// 游戏目录、清单、事务目录和档案备份的全部内容：没有写入时应当原样不变
        fn everything(&self) -> impl PartialEq + std::fmt::Debug {
            let data = &self.paths.data_dir;
            (
                snapshot(&self.game()),
                snapshot(Path::new(&self.fika.path)),
                snapshot(&self.paths.manifest_root),
                snapshot(&self.paths.transaction_root),
                snapshot(&data.join("profile-backups")),
            )
        }

        /// 已经装好的另一个模组，占用 `Common\lib.dll`
        async fn other_mod(&self, project: &Project, data: &[u8]) {
            put(Path::new(&project.path), LIB, data);
            write_json(
                self.paths.manifest_dir(&project.id).join("other.json"),
                &json!({ "id": "other", "name": "另一个模组", "clientKeys": ["Common"], "files": [LIB], "projectPath": project.path }),
            )
            .await
            .unwrap();
        }

        async fn sides(&self, pack: &Analysis, targets: &[Project], choice: Option<OnConflict>) -> SidesOutcome {
            install_to_sides(&self.paths, pack, targets, "Demo", "Demo.zip", &json!({}), None, choice).await
        }
    }

    fn groups(outcome: SidesOutcome) -> Vec<Value> {
        match outcome {
            SidesOutcome::Conflicts(groups) => groups,
            SidesOutcome::Done(report) => panic!("应当先询问: {:?} {:?}", report.rows, report.error),
        }
    }

    fn done(outcome: SidesOutcome) -> Vec<Value> {
        match outcome {
            SidesOutcome::Done(SidesReport { rows, error: None }) => rows,
            SidesOutcome::Done(report) => panic!("安装失败: {:?}", report.error),
            SidesOutcome::Conflicts(groups) => panic!("不应有冲突: {groups:?}"),
        }
    }

    /// 只有第二端有冲突时，第一端也不能先写。取消就是到此为止，不再调用安装。
    #[tokio::test]
    async fn conflicts_are_listed_before_anything_is_written() {
        let env = Env::new("preview", "SPT");
        put(&env.game(), r"SPT\user\profiles\p.json", b"{}");
        env.other_mod(&env.fika, b"from other mod").await;
        let pack = env.package(&[DEMO[0], DEMO[1], ("SPT/user/mods/Demo/Demo.dll", SERVER)]).await;
        let before = env.everything();
        let found = groups(env.sides(&pack, &[env.main.clone(), env.fika.clone()], None).await);
        assert_eq!(env.everything(), before, "询问之前不能改动任何文件");
        assert_eq!(
            found,
            vec![json!({
                "archive": "Demo.zip", "modName": "Demo", "project": "headless", "projectName": "Fika 端",
                "owner": "另一个模组", "files": [LIB],
            })]
        );
    }

    #[tokio::test]
    async fn overwrite_replaces_the_conflicting_files() {
        let env = Env::new("overwrite", "SPT");
        env.other_mod(&env.main, b"from other mod").await;
        let pack = env.package(DEMO).await;
        let rows = done(env.sides(&pack, std::slice::from_ref(&env.main), Some(OnConflict::Overwrite)).await);
        assert_eq!(rows[0]["filesWritten"], json!(2));
        assert_eq!(std::fs::read(env.game().join(LIB)).unwrap(), CLIENT);
    }

    #[tokio::test]
    async fn core_file_replacement_conflicts_backs_up_and_restores_on_uninstall() {
        let env = Env::new("core-replace", "SPT_Runtime");
        let core_rel = r"BepInEx\patchers\sptushonka-prepatch.dll";
        let core_path = env.game().join(core_rel);
        put(&env.game(), core_rel, b"ORIGINAL_SPTUSHONKA_PREPATCH");

        // 构造一个同时带普通插件和替换 sptushonka-prepatch.dll 的模组包
        let patcher_bytes: &[u8] = b"MZ....BSJB....TargetDLLs....Mono.Cecil";
        let pack = env
            .package(&[
                ("BepInEx/plugins/PatchHelper/Helper.dll", CLIENT),
                ("BepInEx/patchers/sptushonka-prepatch.dll", patcher_bytes),
            ])
            .await;

        // 1. 安装前必须报核心文件冲突，且不改磁盘
        let found = groups(env.sides(&pack, std::slice::from_ref(&env.main), None).await);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["isCore"], json!(true));
        assert!(found[0]["owner"].as_str().unwrap_or("").contains("sptushonka-prepatch.dll"));
        assert_eq!(std::fs::read(&core_path).unwrap(), b"ORIGINAL_SPTUSHONKA_PREPATCH");

        // 2. 选择覆盖安装：按模组替换方式处理，自动备份原版、核心键不并入模组清单
        let rows = done(env.sides(&pack, std::slice::from_ref(&env.main), Some(OnConflict::Overwrite)).await);
        assert_eq!(std::fs::read(&core_path).unwrap(), patcher_bytes);
        assert!(rows[0]["patcherKeys"].as_array().unwrap().is_empty(), "核心预补丁不应并入替换模组组件键");
        let active = crate::core_replace::active_for_project(&env.paths, &env.main);
        let reps = active.by_core.get(&("patcher".into(), "sptushonka-prepatch.dll".into())).unwrap();
        assert_eq!(reps[0].mod_name, "Demo");
        assert!(reps[0].can_restore);

        // 3. 卸载该替换模组时：删除模组自身文件，绝不删除核心文件，而是自动还原原版备份
        let un = crate::mods::uninstall_mod(&env.paths, &env.main, "client", "PatchHelper")
            .await
            .expect("卸载替换模组应成功");
        assert_eq!(un["restoredCore"], json!([core_rel]));
        assert!(!env.game().join(r"BepInEx\plugins\PatchHelper\Helper.dll").exists());
        assert_eq!(std::fs::read(&core_path).unwrap(), b"ORIGINAL_SPTUSHONKA_PREPATCH");
        assert!(crate::core_replace::active_for_project(&env.paths, &env.main).by_core.is_empty());
    }

    /// 跳过的文件不写入，也不记进清单：卸载这个模组时不会动它
    #[tokio::test]
    async fn skip_keeps_the_other_mods_files() {
        let env = Env::new("skip", "SPT");
        env.other_mod(&env.main, b"from other mod").await;
        let pack = env.package(DEMO).await;
        let rows = done(env.sides(&pack, std::slice::from_ref(&env.main), Some(OnConflict::Skip)).await);
        assert_eq!(rows[0]["filesWritten"], json!(1));
        assert!(rows[0]["note"].as_str().unwrap().contains(LIB), "{rows:?}");
        assert_eq!(std::fs::read(env.game().join(LIB)).unwrap(), b"from other mod");
        let manifests = env.manifests().await;
        let mine = manifests.iter().find(|m| m["id"] != "other").unwrap();
        assert_eq!(files_of(mine), vec![r"BepInEx\plugins\Demo.dll"]);
        assert_eq!(mine["clientKeys"], json!(["Demo.dll"]), "全部跳过的组件不算装上了");
        env.assert_no_transactions();
    }

    #[tokio::test]
    async fn skipping_every_file_installs_nothing() {
        let env = Env::new("skipall", "SPT");
        env.other_mod(&env.main, b"from other mod").await;
        let pack = env.package(&DEMO[1..]).await;
        let before = env.everything();
        let rows = done(env.sides(&pack, std::slice::from_ref(&env.main), Some(OnConflict::Skip)).await);
        assert_eq!((&rows[0]["filesWritten"], env.everything() == before), (&json!(0), true));
        assert!(rows[0]["note"].as_str().unwrap().contains("没有安装"));
    }

    /// 内容相同、文件已经不在、同一个模组重装或升级，都不需要问
    #[tokio::test]
    async fn harmless_overlaps_do_not_ask() {
        let env = Env::new("harmless", "SPT");
        let main = [env.main.clone()];
        env.other_mod(&env.main, CLIENT).await;
        let pack = env.package(DEMO).await;
        done(env.sides(&pack, &main, None).await);

        std::fs::remove_file(env.game().join(LIB)).unwrap();
        write_json(
            env.paths.manifest_dir("main").join("gone.json"),
            &json!({ "id": "gone", "name": "文件已删的模组", "files": [r"BepInEx\plugins\Gone.dll"], "projectPath": env.main.path }),
        )
        .await
        .unwrap();
        let gone = env.package(&[("BepInEx/plugins/Gone.dll", CLIENT)]).await;
        done(env.sides(&gone, &main, None).await);

        // 没有 Forge 编号的本地包：靠压缩包名，或名称加组件认出是自己
        for (name, archive) in [("Demo", "renamed.zip"), ("改过的名字", "Demo-2.0.zip")] {
            let env = Env::new("self", "SPT");
            let main = [env.main.clone()];
            env.install(&DEMO[..1], json!({})).await.unwrap();
            let v2 = env.package(&[("BepInEx/plugins/Demo.dll", b"MZ..BSJB..BepInEx..v2")]).await;
            done(install_to_sides(&env.paths, &v2, &main, name, archive, &json!({}), None, None).await);
        }
        // 真正的另一个模组仍然要问
        let v3 = env.package(&[("BepInEx/plugins/Demo.dll", b"MZ..BSJB..BepInEx..other")]).await;
        let outcome = install_to_sides(&env.paths, &v3, &main, "Unrelated", "Unrelated.zip", &json!({}), None, None).await;
        assert_eq!(groups(outcome).len(), 1);
    }

    /// 没有元数据的包，名称取自第一个组件。两个模组都附带 `Common` 时名称相同，不能当成同一个模组
    #[tokio::test]
    async fn mods_named_after_a_shared_folder_are_still_different() {
        let env = Env::new("samename", "SPT");
        let zeta = env.package(&[DEMO[1], ("BepInEx/plugins/Zeta.dll", CLIENT)]).await;
        let lib: (&str, &[u8]) = ("BepInEx/plugins/Common/lib.dll", b"MZ..BSJB..BepInEx..other build");
        let yankee = env.package(&[lib, ("BepInEx/plugins/Yankee.dll", CLIENT)]).await;
        assert_eq!((zeta.name.as_str(), yankee.name.as_str()), ("Common", "Common"));
        let main = [env.main.clone()];
        done(install_to_sides(&env.paths, &zeta, &main, "", "Zeta.zip", &json!({}), None, None).await);
        let outcome = install_to_sides(&env.paths, &yankee, &main, "", "Yankee.zip", &json!({}), None, None).await;
        assert_eq!(groups(outcome)[0]["files"], json!([LIB]));
    }

    /// 同一批里互相覆盖的文件，装之前也要列出来
    #[tokio::test]
    async fn conflicts_inside_one_batch_are_listed() {
        let env = Env::new("batch", "SPT");
        let main = [env.main.clone()];
        let first = env.package(DEMO).await;
        let same = env.package(&[("BepInEx/plugins/Same.dll", CLIENT), DEMO[1]]).await;
        let differs =
            env.package(&[("BepInEx/plugins/Common/lib.dll", b"MZ..BSJB..BepInEx..other build")]).await;
        let mut scan = Scan::default();
        scan.add(&env.paths, &first, &same_side(&main, None), "First", "First.zip", &json!({})).await;
        scan.add(&env.paths, &same, &same_side(&main, None), "Same", "Same.zip", &json!({})).await;
        assert!(scan.groups.is_empty(), "{:?}", scan.groups);
        scan.add(&env.paths, &differs, &same_side(&main, None), "Third", "Third.zip", &json!({})).await;
        assert_eq!(scan.groups.len(), 1);
        assert_eq!((&scan.groups[0]["modName"], &scan.groups[0]["owner"]), (&json!("Third"), &json!("Same")));
    }

    /// 文件同时归几个模组时全部列出；对方停用时比较的是停用目录里的那份
    #[tokio::test]
    async fn every_owner_is_named_even_when_disabled() {
        let env = Env::new("owners", "SPT");
        env.other_mod(&env.main, b"from other mod").await;
        write_json(
            env.paths.manifest_dir("main").join("third.json"),
            &json!({ "id": "third", "name": "第三个模组", "files": [LIB], "projectPath": env.main.path }),
        )
        .await
        .unwrap();
        toggle_mod(&env.main, "client", "Common", false).await.unwrap();
        let pack = env.package(DEMO).await;
        let found = groups(env.sides(&pack, std::slice::from_ref(&env.main), None).await);
        let owner = found[0]["owner"].as_str().unwrap();
        assert!(owner.contains("另一个模组") && owner.contains("第三个模组"), "{owner}");
    }
}
