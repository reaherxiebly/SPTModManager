//! 目录探测与模组扫描（服务端/客户端）。

use crate::error::AppResult;
use crate::util::{dir_size_and_count, norm_key, read_json_safe, read_tail, win_key};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const PLUGINS_REL: &str = "BepInEx\\plugins";
pub const PLUGINS_DISABLED_REL: &str = "BepInEx\\plugins_disabled";
pub const PATCHERS_REL: &str = "BepInEx\\patchers";
pub const PATCHERS_DISABLED_REL: &str = "BepInEx\\patchers_disabled";

/// SPT 自带的客户端插件目录：4.x 为 `BepInEx\plugins\spt`，5.0 起改名为 `BepInEx\plugins\sptushonka`
/// （SPTushonka.Core.dll / SPTushonka.Custom.dll）。
pub fn protected_plugins() -> &'static [&'static str] {
    &["spt", "sptushonka"]
}
/// SPT 自带的预加载补丁：4.x 为 `spt-prepatch.dll`，5.0 起改名为 `sptushonka-prepatch.dll`。
pub fn protected_patchers() -> &'static [&'static str] {
    &["spt-prepatch.dll", "sptushonka-prepatch.dll"]
}
pub fn protected_server() -> &'static [&'static str] {
    &[]
}

/// 名称是否属于 SPT 自带的客户端核心插件（兼容 `.dll` / `.disabled` 后缀）。
pub fn is_protected_plugin(key: &str) -> bool {
    let lower = key.to_lowercase();
    let stem = strip_suffix_ci(&lower, &[".disabled", ".dll"]);
    protected_plugins().iter().any(|p| *p == lower || *p == stem)
}

/// 名称是否属于 SPT 自带的预加载核心补丁（兼容 4.x `spt-prepatch`、5.0 `sptushonka-prepatch` 及文件夹/停用后缀）。
pub fn is_protected_patcher(key: &str) -> bool {
    let lower = key.to_lowercase();
    let stem = strip_suffix_ci(&lower, &[".disabled", ".dll"]);
    protected_patchers().iter().any(|p| {
        *p == lower || *p == stem || strip_suffix_ci(p, &[".dll"]) == stem
    })
}

/// 判断某个扫描出的组件是否属于 SPT 核心组件（强制「核心」标签、不可关闭或删除）。
pub fn is_core_component(component: &str, key: &str) -> bool {
    match component {
        "patcher" => is_protected_patcher(key),
        "client" => is_protected_plugin(key),
        "server" => protected_server().iter().any(|p| *p == key.to_lowercase()),
        _ => false,
    }
}

/// 给定游戏目录相对路径，若该路径指向或位于 SPT 核心组件下，返回 `(component, core_key)`。
pub fn core_owner_of_rel(rel: &str) -> Option<(String, String)> {
    let normalized = rel.replace('/', "\\");
    let trimmed = normalized.trim_start_matches('\\');
    let lower = trimmed.to_lowercase();
    for (prefix, component) in [
        ("bepinex\\patchers\\", "patcher"),
        ("bepinex\\patchers_disabled\\", "patcher"),
        ("bepinex\\plugins\\", "client"),
        ("bepinex\\plugins_disabled\\", "client"),
    ] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let orig_rest = &trimmed[prefix.len()..];
            let first = orig_rest.split('\\').next().unwrap_or("");
            if first.is_empty() || rest.is_empty() {
                return None;
            }
            if is_core_component(component, first) {
                return Some((component.to_string(), first.to_string()));
            }
        }
    }
    None
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Detected {
    pub path: String,
    pub valid: bool,
    #[serde(rename = "hasServer")]
    pub has_server: bool,
    #[serde(rename = "hasClient")]
    pub has_client: bool,
    #[serde(rename = "isFika")]
    pub is_fika: bool,
    #[serde(rename = "isHeadless")]
    pub is_headless: bool,
    #[serde(rename = "serverBase")]
    pub server_base: Option<String>,
    #[serde(rename = "sptVersion")]
    pub spt_version: String,
    #[serde(rename = "versionSource")]
    pub version_source: String,
    /// SPT 构建类型：RELEASE（正式版）/ BLEEDINGEDGE、BLEEDINGEDGEMODS（测试版）/ DEBUG、LOCAL（开发版）；
    /// 取自 SPT.Server.deps.json 里的版本后缀（格式 5.0.0-BLEEDINGEDGE+提交.时间），读不到时为空
    #[serde(rename = "buildType")]
    pub build_type: String,
    pub hints: Vec<String>,
    #[serde(rename = "hasServerExe")]
    pub has_server_exe: bool,
    /// SPT 3.x 布局（服务端在游戏根目录），本管理器不支持
    #[serde(rename = "legacySpt")]
    pub legacy_spt: bool,
}

/// 从 deps.json 的库名（如 `SPT.Server/5.0.0-BLEEDINGEDGE+abc.123`）取出版本号与构建类型。
/// 项目改名为 SPTushonka 后包名可能随之改为 `SPTushonka.Server/…`，两种都接受。
pub fn parse_server_deps_name(name: &str) -> Option<(String, String)> {
    let rest = name
        .strip_prefix("SPT.Server/")
        .or_else(|| name.strip_prefix("SPTushonka.Server/"))?;
    split_spt_version(rest)
}

/// 把带构建后缀的 SPT 版本拆成「x.y.z」与大写的构建类型：
/// `5.0.0-BLEEDINGEDGEMODS+提交` / `5.0.0 - BE1` → (`5.0.0`, `BLEEDINGEDGEMODS` / `BE`)，`4.1.6` → (`4.1.6`, "")。
pub fn split_spt_version(text: &str) -> Option<(String, String)> {
    static VER: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^\s*[vV]?(\d+\.\d+\.\d+)(?:\s*-\s*([A-Za-z]+))?").unwrap());
    let caps = VER.captures(text)?;
    Some((
        caps[1].to_string(),
        caps.get(2).map(|m| m.as_str().to_uppercase()).unwrap_or_default(),
    ))
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ModRow {
    pub key: String,
    pub component: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub enabled: bool,
    pub name: String,
    /// 显示名来源: `package` (package.json) / `log` (服务器日志) / `folder` (文件夹名)。
    #[serde(rename = "nameSource")]
    pub name_source: String,
    pub version: String,
    pub author: String,
    #[serde(rename = "logTarget")]
    pub log_target: String,
    pub protected: bool,
    pub core: bool,
    #[serde(rename = "isFikaServer")]
    pub is_fika_server: bool,
    #[serde(rename = "replacedBy", skip_serializing_if = "Vec::is_empty")]
    pub replaced_by: Vec<crate::core_replace::CoreReplacement>,
    #[serde(rename = "replacesCore", skip_serializing_if = "Vec::is_empty")]
    pub replaces_core: Vec<String>,
    pub files: u64,
    pub size: u64,
}

#[derive(Debug, Clone, Default)]
pub struct LogMod {
    pub name: String,
    pub version: String,
    pub guid: String,
    pub target: String,
    pub author: String,
}

/// 两种服务端目录：4.1.x / 5.0 为 `SPT_Runtime`，4.0.x 为 `SPT`。
pub const SERVER_BASES: [&str; 2] = ["SPT_Runtime", "SPT"];

/// 含 `SPT.Server.exe` 的服务端目录名（先看 SPT_Runtime，再看 SPT）；都没有时为 None。
pub fn server_exe_base(root: &Path) -> Option<&'static str> {
    SERVER_BASES.into_iter().find(|base| root.join(base).join("SPT.Server.exe").is_file())
}

/// SPT 3.x 布局：服务端（`SPT.Server.exe`，更早的 `Aki.Server.exe`）在游戏根目录，
/// 且 `SPT_Runtime` / `SPT` 下都没有服务端。本管理器只支持 SPT 4.0 及以上。
pub fn is_legacy_spt_layout(root: &Path) -> bool {
    server_exe_base(root).is_none()
        && (root.join("SPT.Server.exe").is_file() || root.join("Aki.Server.exe").is_file())
}

/// 服务端目录名：优先取含 `SPT.Server.exe` 的目录（4.0 安装里混入空的 `SPT_Runtime` 时不会误判为 4.1），
/// 都没有服务端时按目录是否存在判断，默认 SPT_Runtime。
pub async fn server_base_name(root: &Path) -> String {
    if let Some(base) = server_exe_base(root) {
        return base.to_string();
    }
    SERVER_BASES
        .into_iter()
        .find(|base| root.join(base).exists())
        .unwrap_or(SERVER_BASES[0])
        .to_string()
}

/// 服务端目录以外那个目录（`SPT_Runtime` ↔ `SPT`）的 `user\mods` 里的模组数（文件夹与 DLL）。
/// 这些模组装错了位置，服务端不会加载。
fn stray_server_mods(root: &Path, base: &str) -> Option<(&'static str, usize)> {
    let other = SERVER_BASES.into_iter().find(|b| *b != base)?;
    let dir = root.join(other).join("user").join("mods");
    let count = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let Some(kind) = crate::util::entry_type_sync(e) else { return false };
            kind.is_dir() || (kind.is_file() && e.file_name().to_string_lossy().to_lowercase().ends_with(".dll"))
        })
        .count();
    (count > 0).then_some((other, count))
}

/// 设为主端 / Fika 端前的目录检查；返回给用户看的原因，没问题时为 None。
/// 普通 EFT 目录（只有 EscapeFromTarkov.exe / BepInEx，例如没有服务端的 Fika 客户端目录）照常接受。
pub fn game_dir_problem(detected: &Detected, side: &str) -> Option<String> {
    // 中文与英文之间留空格：「设为主端」「设为 Fika 端」
    let side = if side.starts_with(|c: char| c.is_ascii_alphanumeric()) { format!(" {side}") } else { side.to_string() };
    if detected.legacy_spt {
        return Some(format!(
            "该目录是 SPT 3.x（服务端 SPT.Server.exe 在游戏根目录），不能设为{side}。\
             本管理器只支持 SPT 4.0 及以上：4.0 的服务端在 SPT\\ 目录，4.1 / 5.0 在 SPT_Runtime\\ 目录。\
             3.x 请继续使用旧版工具管理，或升级到 SPT 4.0+ 后再选择。"
        ));
    }
    if !detected.valid {
        return Some(format!(
            "该目录不像 SPT / EFT 游戏目录，不能设为{side}：没有找到 EscapeFromTarkov.exe、BepInEx，\
             也没有 SPT 服务端目录（4.1 / 5.0 为 SPT_Runtime\\，4.0 为 SPT\\）。请选择游戏根目录。"
        ));
    }
    None
}

/// 只接受主版本 ≥ 3 的 `SPT.Server.exe` 文件版本（取前三段）；没写版本资源的构建常见 1.0.0.0 / 0.0.0.0。
fn exe_spt_version(raw: &str) -> Option<String> {
    let parts: Vec<&str> = raw.trim().split('.').take(3).collect();
    if parts.len() != 3 || parts.iter().any(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let major: u32 = parts[0].parse().ok()?;
    (major >= 3).then(|| parts.join("."))
}

/// 找 Fika.Headless 插件（可以放在 `BepInEx\plugins` 的任意子目录里）；`plugins_disabled` 里的禁用副本不算。
pub async fn find_fika_headless_dll(root: &Path) -> Option<PathBuf> {
    static FIKA_HEADLESS: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^fika\.headless.*\.dll$").unwrap());
    find_file_recursive(&root.join(PLUGINS_REL), &FIKA_HEADLESS, 3).await
}

pub fn server_mods_rel(base: &str) -> String {
    format!("{base}\\user\\mods")
}

pub fn server_disabled_rels(base: &str) -> Vec<String> {
    vec![
        format!("{base}\\user\\dis_mods"),
        format!("{base}\\user\\mods_disabled"),
    ]
}

pub async fn detect_project(root: &str) -> Detected {
    let mut result = Detected {
        path: root.to_string(),
        server_base: None,
        ..Default::default()
    };
    if root.is_empty() {
        return result;
    }
    let root_path = Path::new(root);
    if !root_path.exists() {
        return result;
    }
    let eft = root_path.join("EscapeFromTarkov.exe").exists();
    let bep = root_path.join("BepInEx").exists();
    let base = server_base_name(root_path).await;
    let spt_dir_exists = root_path.join(&base).exists();
    result.server_base = Some(base.clone());
    result.has_client = bep;
    result.has_server = spt_dir_exists;
    if spt_dir_exists {
        let deps = read_json_safe(root_path.join(&base).join("SPT.Server.deps.json")).await;
        let mut names: Vec<String> = Vec::new();
        if let Some(deps) = deps.as_ref() {
            if let Some(libs) = deps.get("libraries").and_then(|v| v.as_object()) {
                names.extend(libs.keys().cloned());
            }
            if let Some(targets) = deps.get("targets").and_then(|v| v.as_object()) {
                for value in targets.values() {
                    if let Some(obj) = value.as_object() {
                        names.extend(obj.keys().cloned());
                    }
                }
            }
        }
        let parsed = names.iter().find_map(|name| parse_server_deps_name(name));
        match parsed {
            Some((version, build_type)) => {
                result.spt_version = version;
                result.build_type = build_type;
                result.version_source = "SPT.Server.deps.json".to_string();
            }
            None => {
                // 读不到 deps.json 时依次尝试 SPT.Server.exe 的文件版本（官方构建写入 FileVersion = SPT 版本号）
                // 与 SPT_Data\configs\core.json；都没有才按目录结构猜系列。
                // 5.0 测试版的 sptVersion 带构建后缀（如 `5.0.0 - BE…`），要先拆开，否则会被当成读不到而误判为 4.1.x
                let exe = root_path.join(&base).join("SPT.Server.exe");
                let from_exe = if exe.is_file() {
                    crate::installer::file_version(&exe).ok().and_then(|v| exe_spt_version(&v))
                } else {
                    None
                };
                // core.json 即使不用来定版本，也用来补构建类型（exe 文件版本里没有 BLEEDINGEDGE 之类的后缀）
                let from_core =
                    read_json_safe(root_path.join(&base).join("SPT_Data").join("configs").join("core.json"))
                        .await
                        .and_then(|core| core.get("sptVersion").and_then(|v| v.as_str()).and_then(split_spt_version));
                if let Some(version) = from_exe {
                    result.spt_version = version;
                    result.build_type = from_core.map(|(_, build_type)| build_type).unwrap_or_default();
                    result.version_source = "SPT.Server.exe 文件版本".to_string();
                } else if let Some((version, build_type)) = from_core {
                    result.spt_version = version;
                    result.build_type = build_type;
                    result.version_source = "SPT_Data/configs/core.json".to_string();
                } else {
                    // 5.0 与 4.1 的服务端都在 SPT_Runtime；客户端插件目录改名为 sptushonka 的是 5.0
                    result.spt_version = if root_path.join(PLUGINS_REL).join("sptushonka").is_dir() {
                        "5.0.x"
                    } else if base == "SPT_Runtime" {
                        "4.1.x"
                    } else {
                        "4.0.x"
                    }
                    .to_string();
                    result.version_source = "目录结构 (补丁版本未知)".to_string();
                }
            }
        }
        result.hints.push(format!("{base} ({})", result.spt_version));
    }
    if eft {
        result.hints.push("EscapeFromTarkov.exe".to_string());
    }
    if bep {
        result.hints.push("BepInEx".to_string());
    }
    result.has_server_exe = root_path.join(&base).join("SPT.Server.exe").exists();
    if result.has_server_exe {
        result.hints.push("SPT.Server".to_string());
    }
    if root_path.join(&base).join("SPT.Launcher.exe").exists() {
        result.hints.push("SPT.Launcher".to_string());
    }
    let mod_dir = root_path.join(&base).join("user").join("mods");
    static FIKA_SERVER: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?i)^Fika[.-]?Server\.dll$").unwrap());
    if mod_dir.join("fika-server").exists()
        || find_file_recursive(&mod_dir, &FIKA_SERVER, 2).await.is_some()
    {
        result.is_fika = true;
        result.hints.push("Fika 服务端".to_string());
    }
    if root_path.join("FikaHeadlessManager.exe").exists() {
        result.is_headless = true;
        result.hints.push("FikaHeadlessManager".to_string());
    }
    if !result.is_headless && bep && find_fika_headless_dll(root_path).await.is_some() {
        result.is_headless = true;
        result.hints.push("Fika.Headless 插件".to_string());
    }
    if result.has_server_exe {
        if let Some((other, count)) = stray_server_mods(root_path, &base) {
            result.hints.push(format!(
                "{other}\\user\\mods 里还有 {count} 个模组，但服务端在 {base}，这些模组不会被加载"
            ));
        }
    }
    result.legacy_spt = is_legacy_spt_layout(root_path);
    if result.legacy_spt {
        result.hints.push("SPT 3.x（服务端在游戏根目录，不支持）".to_string());
    }
    result.valid = eft || spt_dir_exists || bep;
    result
}

pub async fn find_file_recursive(dir: &Path, pattern: &Regex, depth: i32) -> Option<PathBuf> {
    if depth < 0 {
        return None;
    }
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else { return None };
    let mut dirs = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let Some(kind) = crate::util::entry_type(&entry).await else { continue };
        if kind.is_file() {
            let name = entry.file_name().to_string_lossy().to_string();
            if pattern.is_match(&name) {
                return Some(entry.path());
            }
        } else if kind.is_dir() {
            dirs.push(entry.path());
        }
    }
    drop(entries);
    for sub in dirs {
        if let Some(found) = Box::pin(find_file_recursive(&sub, pattern, depth - 1)).await {
            return Some(found);
        }
    }
    None
}

pub async fn find_newest_file(dir: &Path, pattern: &Regex, depth: i32) -> Option<PathBuf> {
    if depth < 0 || !dir.exists() {
        return None;
    }
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else { return None };
    let mut best: Option<(PathBuf, std::time::SystemTime)> = None;
    let mut dirs = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let Some(kind) = crate::util::entry_type(&entry).await else { continue };
        let path = entry.path();
        if kind.is_file() {
            let name = entry.file_name().to_string_lossy().to_string();
            if pattern.is_match(&name) {
                if let Ok(meta) = tokio::fs::metadata(&path).await {
                    if let Ok(modified) = meta.modified() {
                        if best.as_ref().map(|(_, m)| modified > *m).unwrap_or(true) {
                            best = Some((path, modified));
                        }
                    }
                }
            }
        } else if kind.is_dir() {
            dirs.push(path);
        }
    }
    drop(entries);
    for sub in dirs {
        if let Some(candidate) = Box::pin(find_newest_file(&sub, pattern, depth - 1)).await {
            if let Ok(meta) = tokio::fs::metadata(&candidate).await {
                if let Ok(modified) = meta.modified() {
                    if best.as_ref().map(|(_, m)| modified > *m).unwrap_or(true) {
                        best = Some((candidate, modified));
                    }
                }
            }
        }
    }
    best.map(|(path, _)| path)
}

/// 从服务器最新日志解析每个服务端模组的信息。
///
/// 日志里的 `模组：<名称>` 是被加载程序集自己声明的显示名 (例如 Fika 的 `server`),
/// 可能与文件夹名 (`fika-server`) 不一致。除了名称, 还用 GUID 的末段建立别名
/// (SPT GUID 形如反向域名: `com.tyfon.uifixes`), 供 [`lookup_mod_log`] 回退匹配。
pub async fn server_mod_log_info(root: &Path) -> HashMap<String, LogMod> {
    let base = server_base_name(root).await;
    let logs_dir = root.join(&base).join("user").join("logs");
    let mut candidates: Vec<(PathBuf, std::time::SystemTime)> = Vec::new();
    collect_logs(&logs_dir, 3, &mut candidates).await;
    candidates.sort_by_key(|c| std::cmp::Reverse(c.1));

    static MOD_LINE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(
            r"(?i)(?:模组：|Mod:\s*)(.+?)\s*(?:版本|version:?)\s*([\d.]+)\s*(?:\(\s*GUID:\s*([^|)]+?)\s*\|)?\s*\(?\s*targets SPT:\s*([^)]+?)\s*\)\s*(?:作者：|by:\s*)(\S+)",
        )
        .unwrap()
    });

    for (path, _) in candidates.iter().take(3) {
        let text = read_tail(path, 2 * 1024 * 1024).await;
        let entries: Vec<LogMod> = MOD_LINE
            .captures_iter(&text)
            .map(|caps| LogMod {
                name: caps[1].trim().to_string(),
                version: caps[2].to_string(),
                guid: caps.get(3).map(|m| m.as_str().trim().to_string()).unwrap_or_default(),
                target: caps.get(4).map(|m| m.as_str().trim().to_string()).unwrap_or_default(),
                author: caps.get(5).map(|m| m.as_str().trim().to_string()).unwrap_or_default(),
            })
            .collect();
        if !entries.is_empty() {
            // 取最新一份含模组信息的日志 (由新到旧排列)
            return index_log_mods(&entries);
        }
    }
    HashMap::new()
}

/// 名称与 GUID 末段均可作为索引键；名称键优先于别名键。
fn index_log_mods(entries: &[LogMod]) -> HashMap<String, LogMod> {
    let mut map: HashMap<String, LogMod> = HashMap::new();
    for info in entries {
        let key = norm_key(&info.name);
        if key.len() >= 3 {
            map.entry(key).or_insert_with(|| info.clone());
        }
    }
    for info in entries {
        for alias in guid_aliases(&info.guid) {
            map.entry(alias).or_insert_with(|| info.clone());
        }
    }
    map
}

/// GUID 的末两段作为别名 (`com.tyfon.uifixes` → `uifixes`, `tyfon`)。
/// 跳过 `com` 之类的通用段, 避免误命中无关文件夹。
fn guid_aliases(guid: &str) -> Vec<String> {
    let segments: Vec<&str> = guid.split('.').collect();
    let mut out = Vec::new();
    for seg in segments.iter().rev().take(2) {
        let key = norm_key(seg);
        if key.len() >= 3 && !is_generic_mod_key(&key) {
            out.push(key);
        }
    }
    out
}

async fn collect_logs(dir: &Path, depth: i32, out: &mut Vec<(PathBuf, std::time::SystemTime)>) {
    if depth < 0 {
        return;
    }
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else { return };
    let mut dirs = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let Some(kind) = crate::util::entry_type(&entry).await else { continue };
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if kind.is_file() {
            if name.to_lowercase().ends_with(".log") {
                if let Ok(meta) = tokio::fs::metadata(&path).await {
                    if let Ok(modified) = meta.modified() {
                        out.push((path, modified));
                    }
                }
            }
        } else if kind.is_dir() {
            dirs.push(path);
        }
    }
    drop(entries);
    for sub in dirs {
        Box::pin(collect_logs(&sub, depth - 1, out)).await;
    }
}

/// 依据文件夹名在日志索引中定位模组。
///
/// 匹配顺序: 文件夹名全等 → 去掉通用词后的包含匹配 (要求候选唯一)。
/// 通用词 (`server` / `client` / `mod` …) 不参与包含匹配, 否则 `Haavk.Server`
/// 会被日志里同样叫 `server` 的 Fika 抢先命中。
pub fn lookup_mod_log(map: &HashMap<String, LogMod>, folder_name: &str) -> Option<LogMod> {
    let key = norm_key(folder_name);
    if key.is_empty() {
        return None;
    }
    if let Some(found) = map.get(&key) {
        return Some(found.clone());
    }
    if key.len() < 4 {
        return None;
    }
    let mut best: Option<(&str, &LogMod)> = None;
    let mut tied = false;
    for (k, value) in map {
        if k.len() < 4 || is_generic_mod_key(k) {
            continue;
        }
        if !(key.contains(k.as_str()) || k.contains(key.as_str())) {
            continue;
        }
        match best {
            Some((bk, _)) if bk.len() > k.len() => {}
            Some((bk, _)) if bk.len() == k.len() => tied = true,
            _ => {
                best = Some((k.as_str(), value));
                tied = false;
            }
        }
    }
    match best {
        Some((_, value)) if !tied => Some(value.clone()),
        _ => None,
    }
}

/// 通用词: 单独出现时不足以定位具体模组。
fn is_generic_mod_key(key: &str) -> bool {
    const GENERIC: &[&str] = &["server", "client", "mod", "plugin", "core", "main", "spt", "com", "net", "org"];
    GENERIC.contains(&key)
}

pub async fn scan_server_mods(root: &str) -> Vec<ModRow> {
    let mut out = Vec::new();
    let root_path = Path::new(root);
    let base = server_base_name(root_path).await;
    let log_map = server_mod_log_info(root_path).await;
    let mut dirs: Vec<(String, bool)> = vec![(server_mods_rel(&base), true)];
    for rel in server_disabled_rels(&base) {
        dirs.push((rel, false));
    }
    for (rel, enabled) in dirs {
        let dir = root_path.join(&rel);
        let Ok(mut entries) = tokio::fs::read_dir(&dir).await else { continue };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let Some(kind) = crate::util::entry_type(&entry).await else { continue };
            let name = entry.file_name().to_string_lossy().to_string();
            let is_dll = kind.is_file() && name.to_lowercase().ends_with(".dll");
            if !kind.is_dir() && !is_dll {
                continue;
            }
            let path = entry.path();
            let pkg = if kind.is_dir() {
                read_json_safe(path.join("package.json")).await
            } else {
                None
            };
            let log_info = lookup_mod_log(&log_map, &name);
            let (size, files) = if kind.is_dir() {
                dir_size_and_count(&path).await
            } else {
                (tokio::fs::metadata(&path).await.map(|m| m.len()).unwrap_or(0), 1)
            };
            let pkg_str = |field: &str| {
                pkg.as_ref()
                    .and_then(|p| p.get(field))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let display = {
                let a = pkg_str("displayName");
                if a.is_empty() { pkg_str("name") } else { a }
            };
            // 显示名优先级: package.json 声明 > 服务器日志声明的名称 > 文件夹名。
            // 日志名称过于泛化 (如 Fika 的 "server") 时回退到文件夹名, 否则多行同名无法区分。
            let log_name = log_info
                .as_ref()
                .map(|i| i.name.clone())
                .filter(|n| !is_generic_log_name(n));
            let (display_name, name_source) = if !display.is_empty() {
                (display, "package")
            } else if let Some(log_name) = log_name {
                (log_name, "log")
            } else {
                (name.clone(), "folder")
            };
            out.push(ModRow {
                key: name.clone(),
                component: "server".to_string(),
                kind: None,
                enabled,
                name: display_name,
                name_source: name_source.to_string(),
                version: {
                    let v = pkg_str("version");
                    if !v.is_empty() {
                        v
                    } else {
                        log_info.as_ref().map(|i| i.version.clone()).unwrap_or_default()
                    }
                },
                author: {
                    let v = pkg_str("author");
                    if !v.is_empty() {
                        v
                    } else {
                        log_info.as_ref().map(|i| i.author.clone()).unwrap_or_default()
                    }
                },
                log_target: log_info.as_ref().map(|i| i.target.clone()).unwrap_or_default(),
                protected: is_core_component("server", &name),
                core: is_core_component("server", &name),
                is_fika_server: name.to_lowercase() == "fika-server",
                replaced_by: Vec::new(),
                replaces_core: Vec::new(),
                files,
                size,
            });
        }
    }
    sort_mods(&mut out);
    out
}

/// 判断日志声明的名称是否过于泛化, 不适合直接作为显示名。
///
/// 例如 Fika 在日志里把自己注册成 `server` 而文件夹名是 `fika-server`;
/// 这类通用词会让多行模组同名, 因此回退到文件夹名。
fn is_generic_log_name(log_name: &str) -> bool {
    let key = norm_key(log_name);
    key.is_empty() || is_generic_mod_key(&key)
}

fn sort_mods(rows: &mut [ModRow]) {
    rows.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.key.cmp(&b.key))
    });
}

pub async fn scan_client_mods(root: &str) -> Vec<ModRow> {
    let mut out = Vec::new();
    let root_path = Path::new(root);
    for (rel, enabled, kind) in [
        (PLUGINS_REL, true, "plugins"),
        (PLUGINS_DISABLED_REL, false, "plugins"),
        (PATCHERS_REL, true, "patchers"),
        (PATCHERS_DISABLED_REL, false, "patchers"),
    ] {
        let dir = root_path.join(rel);
        let Ok(mut entries) = tokio::fs::read_dir(&dir).await else { continue };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let Some(file_type) = crate::util::entry_type(&entry).await else { continue };
            let name = entry.file_name().to_string_lossy().to_string();
            let path = entry.path();
            if kind == "plugins" {
                let is_core = is_protected_plugin(&name);
                if enabled && is_core {
                    continue;
                }
                if file_type.is_dir() {
                    let (size, files) = dir_size_and_count(&path).await;
                    out.push(ModRow {
                        key: name.clone(),
                        component: "client".to_string(),
                        kind: Some("folder".to_string()),
                        enabled,
                        name: name.clone(),
                        name_source: "folder".to_string(),
                        version: String::new(),
                        author: if is_core { "SPT 核心".to_string() } else { String::new() },
                        log_target: String::new(),
                        protected: is_core,
                        core: is_core,
                        is_fika_server: false,
                        replaced_by: Vec::new(),
                        replaces_core: Vec::new(),
                        files,
                        size,
                    });
                } else if file_type.is_file() {
                    let size = tokio::fs::metadata(&path).await.map(|m| m.len()).unwrap_or(0);
                    let stripped = strip_suffix_ci(&name, &[".dll", ".disabled"]);
                    out.push(ModRow {
                        key: name.clone(),
                        component: "client".to_string(),
                        kind: Some("file".to_string()),
                        enabled,
                        name: stripped.clone(),
                        name_source: "file".to_string(),
                        version: String::new(),
                        author: if is_core { "SPT 核心".to_string() } else { String::new() },
                        log_target: String::new(),
                        protected: is_core,
                        core: is_core,
                        is_fika_server: false,
                        replaced_by: Vec::new(),
                        replaces_core: Vec::new(),
                        files: 1,
                        size,
                    });
                }
            } else {
                // 补丁可以是单个 DLL，也可以是文件夹（如 WTT-ContentBackportPatcher\），两种都列出
                let is_core = is_protected_patcher(&name);
                let (kind_name, display, size, files) = if file_type.is_dir() {
                    let (size, files) = dir_size_and_count(&path).await;
                    ("folder", name.clone(), size, files)
                } else if file_type.is_file() {
                    let size = tokio::fs::metadata(&path).await.map(|m| m.len()).unwrap_or(0);
                    ("file", strip_suffix_ci(&name, &[".dll"]), size, 1)
                } else {
                    continue;
                };
                out.push(ModRow {
                    key: name.clone(),
                    component: "patcher".to_string(),
                    kind: Some(kind_name.to_string()),
                    enabled,
                    name: display,
                    name_source: if kind_name == "folder" { "folder" } else { "file" }.to_string(),
                    version: String::new(),
                    author: if is_core { "SPT 核心".to_string() } else { String::new() },
                    log_target: String::new(),
                    protected: is_core,
                    core: is_core,
                    is_fika_server: false,
                    replaced_by: Vec::new(),
                    replaces_core: Vec::new(),
                    files,
                    size,
                });
            }
        }
    }
    sort_mods(&mut out);
    out
}

pub fn strip_suffix_ci(value: &str, suffixes: &[&str]) -> String {
    let lower = value.to_lowercase();
    for suffix in suffixes {
        if lower.ends_with(suffix) {
            return value[..value.len() - suffix.len()].to_string();
        }
    }
    value.to_string()
}

/// 记录 Headless 端各模组目录；返回 key -> 行。
pub fn mod_index(rows: &[ModRow]) -> HashMap<String, ModRow> {
    let mut map = HashMap::new();
    for row in rows {
        map.insert(format!("{}:{}", row.component, norm_key(&row.key)), row.clone());
    }
    map
}

pub fn same_path(a: &str, b: &str) -> bool {
    !a.is_empty() && win_key(a) == win_key(b)
}

pub fn project_exists(path: &str) -> AppResult<()> {
    if path.is_empty() {
        return Err(crate::error::AppError::new("目录未设置"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log_mod(name: &str, version: &str, author: &str) -> LogMod {
        LogMod {
            name: name.to_string(),
            version: version.to_string(),
            author: author.to_string(),
            ..Default::default()
        }
    }

    /// 取自真实服务器日志的模组行 (名称 / 版本 / GUID / 作者)。
    fn real_log_entries() -> Vec<LogMod> {
        [
            ("LootNet", "1.1.2", "com.20fpsguy.LootNet", "20fpsguy"),
            ("Haavk.Server", "0.1.3", "com.haavk.server", "Leo3306"),
            ("Dynamic Maps", "1.2.1", "com.mpstark.dynamicmaps", "mpstark"),
            ("UI Fixes", "6.0.2", "com.tyfon.uifixes", "Tyfon"),
            ("WTT-ServerCommonLib", "3.0.6", "com.wtt.commonlib", "GrooveypenguinX"),
            ("server", "2.4.0", "Fika", "Fika"),
            ("SAIN", "4.5.1", "me.sol.sain", "Solarint"),
        ]
        .iter()
        .map(|(n, v, g, a)| LogMod {
            name: n.to_string(),
            version: v.to_string(),
            guid: g.to_string(),
            author: a.to_string(),
            target: String::new(),
        })
        .collect()
    }

    #[test]
    fn lookup_prefers_exact_folder_match() {
        let map = index_log_mods(&real_log_entries());
        let sain = lookup_mod_log(&map, "SAIN").expect("SAIN 应命中");
        assert_eq!(sain.version, "4.5.1");
        assert_eq!(sain.author, "Solarint");
    }

    #[test]
    fn lookup_handles_spacing_and_case_differences() {
        let map = index_log_mods(&real_log_entries());
        assert_eq!(
            lookup_mod_log(&map, "mpstark-dynamicmaps").map(|m| m.author),
            Some("mpstark".to_string())
        );
        assert_eq!(
            lookup_mod_log(&map, "Solarint-SAIN-ServerMod").map(|m| m.author),
            Some("Solarint".to_string())
        );
        assert_eq!(
            lookup_mod_log(&map, "Tyfon.UIFixes.Server").map(|m| m.author),
            Some("Tyfon".to_string())
        );
    }

    #[test]
    fn lookup_resolves_generic_log_names_via_guid() {
        let map = index_log_mods(&real_log_entries());
        // Fika 在日志里注册成 "server", 只能靠 GUID 末段 (fika) 关联到文件夹
        let fika = lookup_mod_log(&map, "fika-server").expect("fika-server 应命中");
        assert_eq!(fika.author, "Fika");
        assert_eq!(fika.version, "2.4.0");
    }

    #[test]
    fn lookup_does_not_confuse_generic_names() {
        let map = index_log_mods(&real_log_entries());
        // "Haavk.Server" 独立于 Fika 的 "server", 必须命中自己的条目或留空, 不能张冠李戴
        if let Some(m) = lookup_mod_log(&map, "Haavk.Server") {
            assert_eq!(m.author, "Leo3306", "Haavk.Server 命中了错误的日志条目");
        }
        assert!(lookup_mod_log(&map, "完全不存在的模组").is_none());
    }

    #[test]
    fn generic_names_fall_back_to_folder() {
        assert!(is_generic_log_name("server"));
        assert!(is_generic_log_name("Core"));
        assert!(is_generic_log_name("  "));
        assert!(!is_generic_log_name("UI Fixes"));
        assert!(!is_generic_log_name("SAIN"));
        assert!(!is_generic_log_name("Dynamic Maps"));
        assert!(!is_generic_log_name("Haavk.Server"));
    }

    #[test]
    fn server_deps_name_gives_version_and_build_type() {
        // 官方构建：版本号-构建类型+提交.时间（见 server-csharp 的 Build.props）
        assert_eq!(
            parse_server_deps_name("SPT.Server/5.0.0-BLEEDINGEDGE+T13MBY.1764547200"),
            Some(("5.0.0".to_string(), "BLEEDINGEDGE".to_string()))
        );
        assert_eq!(
            parse_server_deps_name("SPT.Server/4.1.6-RELEASE+731d7a2.1758200000"),
            Some(("4.1.6".to_string(), "RELEASE".to_string()))
        );
        // 演示环境与旧格式没有后缀
        assert_eq!(parse_server_deps_name("SPT.Server/4.1.5"), Some(("4.1.5".to_string(), String::new())));
        assert_eq!(parse_server_deps_name("SPT.Server.Linux/4.1.5"), None);
        assert_eq!(parse_server_deps_name("Microsoft.Extensions.Logging/10.0.0"), None);
        // 改名后的包名
        assert_eq!(
            parse_server_deps_name("SPTushonka.Server/5.0.0-BLEEDINGEDGEMODS+abc.1"),
            Some(("5.0.0".to_string(), "BLEEDINGEDGEMODS".to_string()))
        );
        assert_eq!(parse_server_deps_name("SPTushonka.Server.Linux/5.0.0"), None);
    }

    #[test]
    fn split_version_with_build_suffix() {
        let s = |v: &str| split_spt_version(v);
        assert_eq!(s("5.0.0 - BE1"), Some(("5.0.0".into(), "BE".into())));
        assert_eq!(s("5.0.0-bleedingedgemods"), Some(("5.0.0".into(), "BLEEDINGEDGEMODS".into())));
        assert_eq!(s("4.1.6"), Some(("4.1.6".into(), String::new())));
        assert_eq!(s("4.1"), None);
        assert_eq!(s("未知"), None);
    }

    async fn temp_project(files: &[(&str, &str)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("spt-detect-{}", crate::util::uid()));
        for (rel, body) in files {
            let path = root.join(rel);
            tokio::fs::create_dir_all(path.parent().unwrap()).await.unwrap();
            tokio::fs::write(path, body).await.unwrap();
        }
        root
    }

    #[tokio::test]
    async fn detects_5_0_test_build_from_core_json() {
        let root = temp_project(&[
            ("EscapeFromTarkov.exe", ""),
            ("SPT_Runtime/SPT_Data/configs/core.json", r#"{"sptVersion":"5.0.0 - BLEEDINGEDGEMODS"}"#),
            ("BepInEx/plugins/sptushonka/SPTushonka.Core.dll", "x"),
            ("BepInEx/plugins/SAIN.dll", "x"),
        ])
        .await;
        let d = detect_project(&root.to_string_lossy()).await;
        assert_eq!(d.spt_version, "5.0.0");
        assert_eq!(d.build_type, "BLEEDINGEDGEMODS");
        // SPT 核心插件目录不能出现在可操作的模组列表里
        let rows = scan_client_mods(&root.to_string_lossy()).await;
        assert_eq!(rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), vec!["SAIN.dll"]);
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn structure_fallback_tells_5_0_from_4_1() {
        let five = temp_project(&[("SPT_Runtime/user/mods/.keep", ""), ("BepInEx/plugins/sptushonka/a.dll", "")]).await;
        let four = temp_project(&[("SPT_Runtime/user/mods/.keep", ""), ("BepInEx/plugins/spt/spt-core.dll", "")]).await;
        assert_eq!(detect_project(&five.to_string_lossy()).await.spt_version, "5.0.x");
        assert_eq!(detect_project(&four.to_string_lossy()).await.spt_version, "4.1.x");
        tokio::fs::remove_dir_all(five).await.unwrap();
        tokio::fs::remove_dir_all(four).await.unwrap();
    }

    #[tokio::test]
    async fn spt3_layout_is_rejected_but_plain_eft_dirs_are_accepted() {
        let v311 = temp_project(&[("EscapeFromTarkov.exe", ""), ("SPT.Server.exe", ""), ("BepInEx/plugins/spt/spt-core.dll", "")]).await;
        let aki = temp_project(&[("EscapeFromTarkov.exe", ""), ("Aki.Server.exe", "")]).await;
        let v41 = temp_project(&[("EscapeFromTarkov.exe", ""), ("SPT_Runtime/SPT.Server.exe", "")]).await;
        let v40 = temp_project(&[("EscapeFromTarkov.exe", ""), ("SPT/SPT.Server.exe", "")]).await;
        // 没有服务端的 Fika 客户端目录：只有游戏与 BepInEx
        let client_only = temp_project(&[("EscapeFromTarkov.exe", ""), ("BepInEx/plugins/Fika/Fika.Core.dll", "")]).await;
        let empty = temp_project(&[("readme.txt", "")]).await;

        assert!(is_legacy_spt_layout(&v311));
        assert!(is_legacy_spt_layout(&aki));
        assert!(!is_legacy_spt_layout(&v41));
        assert!(!is_legacy_spt_layout(&v40));
        assert!(!is_legacy_spt_layout(&client_only));

        async fn problem(root: &Path) -> Option<String> {
            game_dir_problem(&detect_project(&root.to_string_lossy()).await, "主端")
        }
        let legacy = problem(&v311).await.expect("3.x 应被拒绝");
        assert!(legacy.contains("SPT 4.0 及以上") && legacy.contains("SPT_Runtime") && legacy.contains("SPT\\"), "{legacy}");
        assert!(problem(&aki).await.is_some());
        assert!(problem(&v41).await.is_none());
        assert!(problem(&v40).await.is_none());
        assert!(problem(&client_only).await.is_none());
        let invalid = problem(&empty).await.expect("非游戏目录应被拒绝");
        assert!(invalid.contains("SPT_Runtime") && invalid.contains("SPT\\"), "{invalid}");
        for dir in [v311, aki, v41, v40, client_only, empty] {
            tokio::fs::remove_dir_all(dir).await.unwrap();
        }
    }

    #[tokio::test]
    async fn server_base_prefers_dir_with_server_exe_and_warns_about_stray_mods() {
        // 4.0 安装里混入了空的 SPT_Runtime：仍按 SPT（含 SPT.Server.exe）识别
        let v40 = temp_project(&[("SPT/SPT.Server.exe", ""), ("SPT_Runtime/user/.keep", "")]).await;
        assert_eq!(server_base_name(&v40).await, "SPT");
        assert_eq!(detect_project(&v40.to_string_lossy()).await.server_base.as_deref(), Some("SPT"));
        // 4.1 安装里有模组装到了 SPT\user\mods：服务端不会加载，要提醒
        let v41 = temp_project(&[
            ("SPT_Runtime/SPT.Server.exe", ""),
            ("SPT/user/mods/MoreCheckmarksBackend/package.json", "{}"),
            ("SPT/user/mods/readme.txt", ""),
        ])
        .await;
        assert_eq!(server_base_name(&v41).await, "SPT_Runtime");
        let d = detect_project(&v41.to_string_lossy()).await;
        assert!(
            d.hints.iter().any(|h| h.contains("SPT\\user\\mods 里还有 1 个模组") && h.contains("服务端在 SPT_Runtime")),
            "{:?}",
            d.hints
        );
        // 没有服务端时沿用目录判断
        let bare = temp_project(&[("SPT/user/mods/.keep", "")]).await;
        assert_eq!(server_base_name(&bare).await, "SPT");
        assert!(!detect_project(&bare.to_string_lossy()).await.hints.iter().any(|h| h.contains("不会被加载")));
        for dir in [v40, v41, bare] {
            tokio::fs::remove_dir_all(dir).await.unwrap();
        }
    }

    #[test]
    fn exe_file_version_needs_major_3_or_above() {
        assert_eq!(exe_spt_version("4.1.6.0").as_deref(), Some("4.1.6"));
        assert_eq!(exe_spt_version("5.0.0.12345").as_deref(), Some("5.0.0"));
        assert_eq!(exe_spt_version("1.0.0.0"), None);
        assert_eq!(exe_spt_version("0.0.0.0"), None);
        assert_eq!(exe_spt_version("4.1"), None);
        assert_eq!(exe_spt_version(""), None);
    }

    #[tokio::test]
    async fn disabled_headless_plugin_does_not_mark_headless() {
        let disabled = temp_project(&[("EscapeFromTarkov.exe", ""), ("BepInEx/plugins_disabled/Fika/Fika.Headless.dll", "")]).await;
        let enabled = temp_project(&[("EscapeFromTarkov.exe", ""), ("BepInEx/plugins/Fika/Sub/Fika.Headless.dll", "")]).await;
        assert!(!detect_project(&disabled.to_string_lossy()).await.is_headless);
        assert!(detect_project(&enabled.to_string_lossy()).await.is_headless);
        tokio::fs::remove_dir_all(disabled).await.unwrap();
        tokio::fs::remove_dir_all(enabled).await.unwrap();
    }

    #[tokio::test]
    async fn patcher_folders_are_listed() {
        let root = temp_project(&[
            ("BepInEx/patchers/spt-prepatch.dll", "x"),
            ("BepInEx/patchers/WTT-ContentBackportPatcher/WTT.Patcher.dll", "xx"),
            ("BepInEx/patchers_disabled/Old.Patcher/a.dll", "x"),
        ])
        .await;
        let rows = scan_client_mods(&root.to_string_lossy()).await;
        let wtt = rows.iter().find(|r| r.key == "WTT-ContentBackportPatcher").expect("补丁文件夹应列出");
        assert_eq!((wtt.component.as_str(), wtt.kind.as_deref(), wtt.enabled, wtt.files), ("patcher", Some("folder"), true, 1));
        let old = rows.iter().find(|r| r.key == "Old.Patcher").expect("禁用的补丁文件夹应列出");
        assert!(!old.enabled);
        assert!(rows.iter().any(|r| r.key == "spt-prepatch.dll" && r.protected && r.core));
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn sptushonka_prepatch_is_protected_core_and_rel_mapping_works() {
        let root = temp_project(&[
            ("BepInEx/patchers/sptushonka-prepatch.dll", "core"),
            ("BepInEx/plugins/sptushonka/SPTushonka.Core.dll", "core"),
        ])
        .await;
        let rows = scan_client_mods(&root.to_string_lossy()).await;
        let prepatch = rows.iter().find(|r| r.key == "sptushonka-prepatch.dll").expect("5.0 预补丁应列出");
        assert!(prepatch.protected && prepatch.core);
        assert_eq!(prepatch.author, "SPT 核心");
        assert!(!rows.iter().any(|r| r.key == "sptushonka"), "正常启用的核心插件目录默认隐藏");
        assert_eq!(
            core_owner_of_rel(r"BepInEx\patchers\sptushonka-prepatch.dll"),
            Some(("patcher".into(), "sptushonka-prepatch.dll".into()))
        );
        assert_eq!(
            core_owner_of_rel("BepInEx/plugins/sptushonka/SPTushonka.Core.dll"),
            Some(("client".into(), "sptushonka".into()))
        );
        assert_eq!(core_owner_of_rel(r"BepInEx\patchers\WTT-ContentBackportPatcher\a.dll"), None);
        tokio::fs::remove_dir_all(root).await.unwrap();
    }
}
