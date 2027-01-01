//! 准备工作：运行库检测与一键安装、官方工具与 Fika 套件直链下载安装、
//! SPT 官方中文语言库更新、以及通用链接（GitHub / Forge / 网盘 / 直链）下载安装。

use crate::archive::{
    analysis_summary, extract_and_analyze, install_to_sides, installed_status, root_parts_of, SidesOutcome,
    tar_extract,
};
use crate::community_loc::CommunityLocalization;
use crate::compat::{compat_level, parse_spt_range, project_family, CompatLevel};
use crate::config::{Config, Project};
use crate::detect::{
    detect_project, find_fika_headless_dll, find_file_recursive, scan_client_mods, scan_server_mods, server_base_name, PLUGINS_REL,
};
use crate::download::{check_sha256, DownloadMode, DownloadRequest, Net};
use crate::error::{AppError, AppResult};
use crate::forge::Forge;
use crate::forge_ops::{download_forge_version, perform_forge_install};
use crate::github::{self, GitHub};
use crate::library::Library;
use crate::paths::Paths;
use crate::server_probe::spawn_detached;
use crate::util::{
    assert_inside, copy_file_retry_dxgi, copy_tree, normalize_path, now_iso,
    read_json_safe, rmrf, sanitize_name, sha256_hex_file, sha512_hex_file, token32, uid,
    write_json,
};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const CATALOG_CACHE_TTL_MS: i64 = 30 * 60 * 1000;

/// 组件的版本是不是跟着 SPT 走：装错了不能用，所以不能只取最新的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SptBound {
    /// 和 SPT 版本无关，取最新的
    No,
    /// 适配哪些 SPT 以 Forge 上这个编号的模组为准
    Forge(&'static str),
    /// Forge 上没有，看发布说明
    Notes,
}

#[derive(Debug, Clone, Copy)]
pub struct CatalogDef {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub repo: &'static str,
    pub kind: &'static str, // "exe" | "mod" | "root-zip"
    pub default_target: &'static str, // "main" | "headless" | "tools"
    pub description: &'static str,
    pub fallback_url: Option<&'static str>,
    pub spt: SptBound,
}

pub const CATALOG: &[CatalogDef] = &[
    CatalogDef {
        id: "spt-installer",
        name: "官方 SPT 安装器",
        category: "spt",
        repo: "SP-Tushonka/installer",
        kind: "exe",
        default_target: "tools",
        description: "从正版 EFT 自动复制游戏、处理降级补丁并安装匹配版本 SPT",
        fallback_url: Some("https://patcher.sp-tushonka.com/SPTInstaller.exe"),
        spt: SptBound::No,
    },
    CatalogDef {
        id: "fika-server",
        name: "Fika 服务端",
        category: "fika",
        repo: "project-fika/Fika-Server-CSharp",
        kind: "mod",
        default_target: "headless",
        description: "Fika 联机服务端模组（按目录结构安装到服务端 user/mods）",
        fallback_url: None,
        spt: SptBound::Forge("2357"),
    },
    CatalogDef {
        id: "fika-plugin",
        name: "Fika 客户端插件",
        category: "fika",
        repo: "project-fika/Fika-Plugin",
        kind: "mod",
        default_target: "main",
        description: "Fika 联机客户端插件（按目录结构安装到 BepInEx/plugins）",
        fallback_url: None,
        spt: SptBound::Forge("2326"),
    },
    CatalogDef {
        id: "fika-headless",
        name: "Fika Headless 插件",
        category: "fika",
        repo: "project-fika/Fika-Headless",
        kind: "mod",
        default_target: "headless",
        description: "无头客户端插件，用于分担 AI 与战局运算（安装到 Fika 端）",
        fallback_url: None,
        spt: SptBound::Notes,
    },
    CatalogDef {
        id: "fika-headless-manager",
        name: "Fika Headless 管理器",
        category: "fika",
        repo: "project-fika/Fika-Headless-Manager",
        kind: "root-zip",
        default_target: "headless",
        description: "FikaHeadlessManager.exe 守护进程（自动解压到 Fika 端根目录）",
        fallback_url: None,
        spt: SptBound::No,
    },
    CatalogDef {
        id: "fika-installer",
        name: "Fika 官方安装器",
        category: "fika",
        repo: "project-fika/Fika-Installer",
        kind: "exe",
        default_target: "tools",
        description: "Fika 社区自动安装程序（下载到本地目录并可直接运行）",
        fallback_url: None,
        spt: SptBound::No,
    },
    CatalogDef {
        id: "suntion-core",
        name: "SuntionCore 核心库",
        category: "library",
        repo: "SunYanbox/SuntionCore",
        kind: "mod",
        default_target: "main",
        description: "SPT 模组 I18N 与公共扩展库（部分社区与汉化模组的前置依赖）",
        fallback_url: None,
        spt: SptBound::No,
    },
];

pub fn find_catalog(id: &str) -> Option<&'static CatalogDef> {
    CATALOG.iter().find(|c| c.id == id)
}

// ---------------------------------------------------------------- .NET 运行库检测与一键安装

fn dotnet_root_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(root) = std::env::var("DOTNET_ROOT") {
        if !root.trim().is_empty() {
            dirs.push(PathBuf::from(root));
        }
    }
    for var in ["ProgramW6432", "ProgramFiles"] {
        if let Ok(base) = std::env::var(var) {
            let candidate = PathBuf::from(base).join("dotnet");
            if !dirs.iter().any(|d| d.eq_ignore_ascii_case(&candidate)) {
                dirs.push(candidate);
            }
        }
    }
    let fallback = PathBuf::from(r"C:\Program Files\dotnet");
    if !dirs.iter().any(|d| d.eq_ignore_ascii_case(&fallback)) {
        dirs.push(fallback);
    }
    dirs
}

trait PathEqCi {
    fn eq_ignore_ascii_case(&self, other: &Path) -> bool;
}
impl PathEqCi for PathBuf {
    fn eq_ignore_ascii_case(&self, other: &Path) -> bool {
        self.to_string_lossy()
            .eq_ignore_ascii_case(&other.to_string_lossy())
    }
}

fn scan_shared_runtime_versions(shared_name: &str) -> Vec<String> {
    let mut versions: Vec<String> = Vec::new();
    for root in dotnet_root_dirs() {
        let dir = root.join("shared").join(shared_name);
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
                    && !versions.contains(&name)
                {
                    versions.push(name);
                }
            }
        }
    }
    if versions.is_empty() {
        if let Ok(out) = crate::util::run_file("dotnet", &["--list-runtimes".to_string()], None, &[]) {
            for line in out.lines() {
                let mut parts = line.split_whitespace();
                let name = parts.next().unwrap_or("");
                let ver = parts.next().unwrap_or("");
                if name.eq_ignore_ascii_case(shared_name) && !ver.is_empty() && !versions.contains(&ver.to_string()) {
                    versions.push(ver.to_string());
                }
            }
        }
    }
    versions.sort_by(|a, b| cmp_semver_str(b, a));
    versions
}

fn cmp_semver_str(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> Vec<u64> {
        s.split(['.', '-'])
            .take(3)
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    };
    parse(a).cmp(&parse(b))
}

/// 检测本机是否已安装指定通道（如 `10.0`）的 .NET Desktop Runtime 与 ASP.NET Core Runtime。
pub fn detect_runtimes(channel: &str) -> Value {
    let ch = if channel.trim().is_empty() { "10.0" } else { channel.trim() };
    let major = ch.split('.').next().unwrap_or("10");
    let prefix = format!("{major}.");
    let desktop_all = scan_shared_runtime_versions("Microsoft.WindowsDesktop.App");
    let asp_all = scan_shared_runtime_versions("Microsoft.AspNetCore.App");
    let desktop_match = desktop_all.iter().find(|v| v.starts_with(&prefix)).cloned();
    let asp_match = asp_all.iter().find(|v| v.starts_with(&prefix)).cloned();
    json!({
        "channel": ch,
        "major": major,
        "desktop": {
            "name": format!(".NET {major} Desktop Runtime"),
            "installed": desktop_match.is_some(),
            "version": desktop_match.unwrap_or_default(),
            "all": desktop_all,
        },
        "aspnetcore": {
            "name": format!("ASP.NET Core {major} Runtime"),
            "installed": asp_match.is_some(),
            "version": asp_match.unwrap_or_default(),
            "all": asp_all,
        },
    })
}

/// 从微软官方元数据解析最新 Windows x64 运行库直链与 SHA-512，下载并自动启动安装程序。
pub async fn install_runtime(
    paths: &Paths,
    net: &Net,
    channel: &str,
    kind: &str,
    log: impl Fn(String) + Send + Sync,
) -> AppResult<Value> {
    let ch = if channel.trim().is_empty() { "10.0" } else { channel.trim() };
    static CH_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\d+\.\d+$").unwrap());
    if !CH_RE.is_match(ch) {
        return Err(AppError::new(format!("无效的 .NET 版本通道：{ch}")));
    }
    let (section, prefix_name, label_base) = match kind {
        "desktop" => ("windowsdesktop", "windowsdesktop-runtime", format!(".NET {ch} Desktop Runtime")),
        "aspnetcore" => ("aspnetcore-runtime", "aspnetcore-runtime", format!("ASP.NET Core {ch} Runtime")),
        _ => return Err(AppError::new("无效的运行库类型（应为 desktop 或 aspnetcore）")),
    };

    let meta_url = format!("https://builds.dotnet.microsoft.com/dotnet/release-metadata/{ch}/releases.json");
    log(format!("正在从 Microsoft 官方获取 {label_base} 最新下载地址…"));
    let meta = net.fetch_json(&meta_url).await?;
    let (version, dl_url, sha512, file_name) = parse_dotnet_installer(&meta, section, prefix_name)
        .ok_or_else(|| AppError::new(format!("未在 Microsoft 官方元数据中找到 {label_base} (win-x64) 安装包")))?;

    let tools_dir = normalize_path(&paths.data_dir.join("tools"));
    tokio::fs::create_dir_all(&tools_dir).await?;
    let dest = tools_dir.join(&file_name);
    let mut need_download = true;
    if dest.is_file() {
        if let Some(expected) = sha512.as_deref().filter(|s| !s.is_empty()) {
            log(format!("检测到本地已有 {file_name}，正在校验官方 SHA-512…"));
            if sha512_hex_file(&dest).await.map(|h| h.eq_ignore_ascii_case(expected)).unwrap_or(false) {
                log(format!("复用校验通过的安装程序：{file_name}"));
                need_download = false;
            }
        }
    }
    let saved = if need_download {
        log(format!("正在下载 {label_base} v{version}（{file_name}）…"));
        let log_ref: &(dyn Fn(String) + Send + Sync) = &log;
        let path = net
            .download(DownloadRequest {
                key: format!("dotnet-{kind}-{version}"),
                label: format!("{label_base} v{version}"),
                url: dl_url.clone(),
                page_url: format!("https://dotnet.microsoft.com/en-us/download/dotnet/{ch}"),
                dest_dir: tools_dir.clone(),
                fallback_name: file_name.trim_end_matches(".exe").to_string(),
                exact_name: Some(file_name.clone()),
                mode: DownloadMode::Executable,
                log: Some(log_ref),
            })
            .await?;
        if let Some(expected) = sha512.as_deref().filter(|s| !s.is_empty()) {
            log("正在校验 Microsoft 官方 SHA-512…".to_string());
            let actual = sha512_hex_file(&path).await.unwrap_or_default();
            if !actual.eq_ignore_ascii_case(expected) {
                let _ = tokio::fs::remove_file(&path).await;
                return Err(AppError::new("运行库安装程序 SHA-512 校验失败，已删除，请重试下载"));
            }
            log("SHA-512 校验通过。".to_string());
        }
        path
    } else {
        dest
    };

    log(format!("正在启动官方安装程序 {file_name}（请在弹出的系统权限窗口中点击“是”）…"));
    let saved_clone = saved.clone();
    let code = tokio::task::spawn_blocking(move || run_elevated_installer(&saved_clone))
        .await
        .map_err(|e| AppError::new(format!("执行安装程序异常：{e}")))??;

    if code == 1602 || code == 1223 {
        return Err(AppError::new("已取消运行库安装（安装包保留在本地，可随时重试）"));
    }
    if code != 0 && code != 3010 && code != 1638 {
        return Err(AppError::new(format!(
            "运行库安装程序返回退出码 {code}，安装包位于：{}",
            saved.display()
        )));
    }
    let reboot = code == 3010;
    log(if reboot {
        format!("{label_base} v{version} 安装完成（系统建议重启生效）。")
    } else {
        format!("{label_base} v{version} 安装完成。")
    });
    let runtimes = detect_runtimes(ch);
    Ok(json!({
        "ok": true,
        "kind": kind,
        "version": version,
        "path": saved.to_string_lossy(),
        "rebootRequired": reboot,
        "runtimes": runtimes,
    }))
}

pub fn parse_dotnet_installer(
    meta: &Value,
    section: &str,
    prefix_name: &str,
) -> Option<(String, String, Option<String>, String)> {
    let releases = meta.get("releases")?.as_array()?;
    for rel in releases {
        let sec = rel.get(section)?;
        let version = sec.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let files = sec.get("files").and_then(|v| v.as_array())?;
        let picked = files.iter().find(|f| {
            let rid = f.get("rid").and_then(|v| v.as_str()).unwrap_or("");
            let name = f.get("name").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
            rid.eq_ignore_ascii_case("win-x64")
                && name.ends_with(".exe")
                && name.contains(prefix_name)
        });
        if let Some(f) = picked {
            let url = f.get("url").and_then(|v| v.as_str())?.to_string();
            let hash = f.get("hash").and_then(|v| v.as_str()).map(|s| s.to_string());
            let file_name = url
                .rsplit('/')
                .next()
                .filter(|s| s.to_lowercase().ends_with(".exe"))
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("{prefix_name}-{version}-win-x64.exe"));
            return Some((version, url, hash, file_name));
        }
    }
    None
}

fn run_elevated_installer(exe: &Path) -> AppResult<i32> {
    let escaped = exe.to_string_lossy().replace('\'', "''");
    let script = format!(
        "try {{ $p = Start-Process -FilePath '{escaped}' -ArgumentList '/install','/passive','/norestart' -Verb RunAs -Wait -PassThru; if ($null -eq $p) {{ exit 1 }} else {{ exit $p.ExitCode }} }} catch [System.ComponentModel.Win32Exception] {{ if ($_.Exception.NativeErrorCode -eq 1223) {{ exit 1223 }} else {{ throw }} }}"
    );
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| AppError::new(format!("无法启动安装程序：{e}")))?;
    Ok(output.status.code().unwrap_or(1))
}

// ---------------------------------------------------------------- GitHub Release 解析与目录状态

#[derive(Debug, Clone)]
pub struct ResolvedAsset {
    pub tag: String,
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: Option<String>,
    pub published_at: String,
    pub html_url: String,
}

impl ResolvedAsset {
    fn json(&self) -> Value {
        json!({
            "version": self.tag,
            "fileName": self.name,
            "url": self.url,
            "size": self.size,
            "sha256": self.sha256,
            "publishedAt": self.published_at,
            "htmlUrl": self.html_url,
        })
    }
}

pub fn pick_github_asset(release: &Value, mode: &str) -> Option<ResolvedAsset> {
    let tag = release.get("tag_name").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let published_at = release
        .get("published_at")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .chars()
        .take(10)
        .collect::<String>();
    let html_url = release.get("html_url").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let assets = release.get("assets")?.as_array()?;

    let score = |a: &Value| -> i32 {
        let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
        if name.is_empty() || name.ends_with(".sha256") || name.ends_with(".md5") || name.ends_with(".sig") || name.ends_with(".txt") || name.ends_with(".pdb") {
            return -100;
        }
        if name.contains("linux") || name.contains("macos") || name.contains("darwin") || name.contains("arm64") {
            return -50;
        }
        match mode {
            "exe" => {
                // Fika 安装器从 2.0.0 起装在 zip 里
                if name.ends_with(".exe") { 100 } else if name.ends_with(".zip") { 50 } else { -100 }
            }
            "language" => {
                if name.ends_with(".zip") { 90 }
                else if name.ends_with(".7z") { 85 }
                else if name.ends_with(".rar") { 80 }
                else if name.ends_with(".jsonc") || name.ends_with(".json") { 75 }
                else if name.ends_with(".dll") { 70 }
                else { -100 }
            }
            _ => {
                let mut s = if name.ends_with(".zip") { 90 }
                else if name.ends_with(".7z") { 85 }
                else if name.ends_with(".rar") { 80 }
                else if name.ends_with(".dll") { 60 }
                else { -100 };
                if s > 0 && (name.contains("win") || name.contains("release")) {
                    s += 5;
                }
                s
            }
        }
    };

    let best = assets
        .iter()
        .map(|a| (score(a), a))
        .filter(|(s, _)| *s > 0)
        .max_by_key(|(s, _)| *s)
        .map(|(_, a)| a)?;
    let name = best.get("name").and_then(|v| v.as_str())?.to_string();
    let url = best.get("browser_download_url").and_then(|v| v.as_str())?.to_string();
    let size = best.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
    let sha256 = best
        .get("digest")
        .and_then(|v| v.as_str())
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(|s| s.to_string());
    Some(ResolvedAsset { tag, name, url, size, sha256, published_at, html_url })
}

async fn fetch_repo_latest_asset(net: &Net, repo: &str, mode: &str) -> AppResult<ResolvedAsset> {
    let api_url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let rel = net.fetch_json(&api_url).await?;
    pick_github_asset(&rel, mode)
        .ok_or_else(|| AppError::new(format!("仓库 {repo} 最新发布中未找到可下载的 Windows 文件")))
}

/// 这次有没有从 GitHub 查成。没查成时可能还有以前查到的。
#[derive(Default)]
struct Look {
    /// 没查成的原因；查成了为空
    failed: String,
    /// 用的是什么时候查到的，毫秒；没有为 0
    checked: i64,
}

/// 版本跟着 SPT 走的组件：挑 SPT `spt` 能用的发布。`spt` 认不出来时只能取最新的。
async fn asset_for_spt(github: &GitHub, forge: &Forge, def: &CatalogDef, spt: &str, max_age_ms: i64) -> (AppResult<ResolvedAsset>, Look) {
    let key = def.repo.to_lowercase();
    let wanted = BTreeSet::from([key.clone()]);
    // Forge 连不上时，靠发布说明也能判断个大概
    let on_forge = async {
        let SptBound::Forge(id) = def.spt else { return Vec::new() };
        let text = |v: &Value, field: &str| v.get(field).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let list = forge.versions(id).await.unwrap_or_default();
        list.iter().map(|v| (text(v, "version"), text(v, "spt_version_constraint"))).collect()
    };
    let (mut found, known) = tokio::join!(github.repos(&wanted, max_age_ms), on_forge);
    let failed = match found.limited_until {
        0 => found.warning,
        until => github.limit_text(until),
    };
    let Some(repo) = found.repos.remove(&key).filter(|r| !r.releases.is_empty()) else {
        let why = if failed.is_empty() { format!("GitHub 上的 {} 没有可以安装的文件", def.repo) } else { failed.clone() };
        return (Err(AppError::new(why)), Look { failed, checked: 0 });
    };
    let look = Look { failed, checked: repo.time };
    let asset = github::component_for(&repo, &known, project_family(spt).as_ref())
        .map(|pick| ResolvedAsset {
            tag: pick.tag,
            name: pick.name,
            url: pick.url,
            size: pick.size,
            sha256: Some(pick.sha256).filter(|s| !s.is_empty()),
            published_at: pick.published.chars().take(10).collect(),
            html_url: pick.page,
        })
        .ok_or_else(|| AppError::new(format!("「{}」还没有适配 SPT {spt} 的版本", def.name)));
    (asset, look)
}

/// 装着的版本，写法和发布标签一样（2.4.8.0 → 2.4.8）。作者没填版本（1.0.0）时当作不知道。
fn plain_version(raw: &str) -> String {
    let text = if raw.matches('.').count() == 3 { raw.strip_suffix(".0").unwrap_or(raw) } else { raw };
    if matches!(text, "1.0.0" | "0.0.0") { String::new() } else { text.to_string() }
}

fn dll_version(path: &Path) -> String {
    plain_version(&crate::installer::file_version(path).unwrap_or_default())
}

/// 一端装着的 Fika 组件和版本：组件编号 → 版本，读不到版本时为空。没装的不在里面。
async fn fika_here(root: &str, servers: &[crate::detect::ModRow], clients: &[crate::detect::ModRow], headless: bool) -> BTreeMap<&'static str, String> {
    static CORE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^fika\.core\.dll$").unwrap());
    let mut here = BTreeMap::new();
    if root.is_empty() {
        return here;
    }
    let root = Path::new(root);
    let server = servers.iter().find(|m| m.is_fika_server || crate::util::norm_key(&m.key).starts_with("fikaserver"));
    if let Some(row) = server {
        let base = server_base_name(root).await;
        let dir = root.join(crate::detect::server_mods_rel(&base)).join(&row.key);
        let version = dll_version(&dir.join("FikaServer.dll"));
        here.insert("fika-server", if version.is_empty() { plain_version(&row.version) } else { version });
    }
    let plugin = |m: &crate::detect::ModRow| {
        let key = m.key.to_lowercase();
        key.contains("fika.core") || (key.contains("fika") && !key.contains("headless"))
    };
    if clients.iter().any(plugin) {
        let dll = find_file_recursive(&root.join(PLUGINS_REL), &CORE, 3).await;
        here.insert("fika-plugin", dll.map(|p| dll_version(&p)).unwrap_or_default());
    }
    if headless {
        let dll = find_fika_headless_dll(root).await;
        here.insert("fika-headless", dll.map(|p| dll_version(&p)).unwrap_or_default());
    }
    for (id, file) in [("fika-headless-manager", "FikaHeadlessManager.exe"), ("fika-installer", "Fika-Installer.exe")] {
        if root.join(file).is_file() {
            here.insert(id, dll_version(&root.join(file)));
        }
    }
    here
}

/// 还没说装到哪一端时，按平时装它的那一端看 SPT 版本。
async fn usual_spt(config: &Config, def: &CatalogDef) -> String {
    let (main, fika) = (&config.main_path, &config.headless_path);
    let order = if def.default_target == "headless" { [fika, main] } else { [main, fika] };
    for dir in order.into_iter().filter(|d| !d.is_empty()) {
        let spt = detect_project(dir).await.spt_version;
        if !spt.is_empty() {
            return spt;
        }
    }
    String::new()
}

/// 获取准备工作与社区工具目录的在线最新版本和本地安装状态。
pub async fn catalog_status(
    paths: &Paths,
    config: &Config,
    net: &Arc<Net>,
    github: &GitHub,
    forge: &Forge,
    refresh: bool,
) -> AppResult<Value> {
    let cache_path = paths.data_dir.join("prep-catalog-cache.json");
    let now = chrono::Utc::now().timestamp_millis();
    let mut cached_map: HashMap<String, Value> = HashMap::new();
    let mut cache_fresh = false;
    // 和 SPT 版本无关的几个：什么时候查到的
    let mut latest_look = Look::default();
    if let Some(disk) = read_json_safe(&cache_path).await {
        let ts = disk.get("fetchedAt").and_then(|v| v.as_i64()).unwrap_or(0);
        latest_look.checked = ts;
        if !refresh && now - ts < CATALOG_CACHE_TTL_MS {
            cache_fresh = true;
        }
        if let Some(obj) = disk.get("items").and_then(|v| v.as_object()) {
            for (k, v) in obj {
                cached_map.insert(k.clone(), v.clone());
            }
        }
    }

    // 换了 SPT 版本要重新挑，所以这几个不进上面的缓存；发布列表和 Forge 的约束各有自己的缓存
    let max_age = if refresh { 0 } else { CATALOG_CACHE_TTL_MS };
    let bound = CATALOG.iter().filter(|def| def.spt != SptBound::No).map(|def| async move {
        let spt = usual_spt(config, def).await;
        (def.id, asset_for_spt(github, forge, def, &spt, max_age).await, spt)
    });
    let latest = async {
        if cache_fresh {
            return;
        }
        let mut handles = Vec::new();
        for def in CATALOG.iter().filter(|def| def.spt == SptBound::No) {
            let net = Arc::clone(net);
            let id = def.id.to_string();
            let repo = def.repo.to_string();
            let kind = def.kind.to_string();
            handles.push(tokio::spawn(async move {
                let mode = if kind == "exe" { "exe" } else { "mod" };
                let res = fetch_repo_latest_asset(&net, &repo, mode).await;
                (id, res)
            }));
        }
        let mut any_ok = false;
        for h in handles {
            match h.await {
                Ok((id, Ok(asset))) => {
                    any_ok = true;
                    cached_map.insert(id, asset.json());
                }
                Ok((_, Err(err))) => latest_look.failed = err.error,
                Err(_) => {}
            }
        }
        if any_ok {
            latest_look.checked = now;
            let _ = write_json(&cache_path, &json!({ "fetchedAt": now, "items": cached_map })).await;
        }
    };
    let (_, bound) = tokio::join!(latest, futures_util::future::join_all(bound));
    let mut looks = vec![latest_look];
    let mut asked_for: BTreeMap<&str, Option<crate::compat::Family>> = BTreeMap::new();
    let mut remotes: BTreeMap<&str, Value> = BTreeMap::new();
    for (id, (asset, look), spt) in bound {
        looks.push(look);
        asked_for.insert(id, project_family(&spt));
        let asset = asset.map_err(|err| crate::applog::warn("prep", format!("没有读到组件 {id} 的版本：{}", err.error)));
        remotes.insert(id, asset.map_or(Value::Null, |a| a.json()));
    }
    let bound = remotes;
    // 有一个没查成就说明原因；时间取最早的那个，不往新了说
    let failed = looks.iter().map(|l| l.failed.clone()).find(|f| !f.is_empty()).unwrap_or_default();
    let checked = looks.iter().map(|l| l.checked).filter(|t| *t > 0).min().unwrap_or(0);

    // 本地安装状态检测
    let main_det = if config.main_path.is_empty() {
        None
    } else {
        Some(detect_project(&config.main_path).await)
    };
    let headless_det = if config.headless_path.is_empty() {
        None
    } else {
        Some(detect_project(&config.headless_path).await)
    };
    let main_srv = if config.main_path.is_empty() { Vec::new() } else { scan_server_mods(&config.main_path).await };
    let main_cli = if config.main_path.is_empty() { Vec::new() } else { scan_client_mods(&config.main_path).await };
    let head_srv = if config.headless_path.is_empty() { Vec::new() } else { scan_server_mods(&config.headless_path).await };
    let head_cli = if config.headless_path.is_empty() { Vec::new() } else { scan_client_mods(&config.headless_path).await };
    let tools_dir = paths.data_dir.join("tools");
    // 只当服务器时只有一个目录，Headless 也装在那里
    let one = config.server_only;
    let (host_det, host_path) = if one { (&main_det, &config.main_path) } else { (&headless_det, &config.headless_path) };
    let installed = |main: bool, fika: bool| -> String {
        let sides: Vec<&str> = [(main, "主端"), (fika, "Fika 端")].into_iter().filter(|(on, _)| *on).map(|(_, name)| name).collect();
        match sides.is_empty() {
            true => "未安装".to_string(),
            false if one => "已安装".to_string(),
            false => format!("已安装（{}）", sides.join(" / ")),
        }
    };
    let on_host = |on: bool| if !on { "未安装" } else if one { "已安装" } else { "已在 Fika 端安装" }.to_string();

    let has_mod = |list: &[crate::detect::ModRow], needle: &str| -> bool {
        let n = needle.to_lowercase();
        list.iter().any(|m| m.key.to_lowercase().contains(&n) || m.name.to_lowercase().contains(&n))
    };

    let in_main = fika_here(&config.main_path, &main_srv, &main_cli, main_det.as_ref().is_some_and(|d| d.is_headless)).await;
    let in_fika = fika_here(&config.headless_path, &head_srv, &head_cli, headless_det.as_ref().is_some_and(|d| d.is_headless)).await;
    let family = |det: &Option<crate::detect::Detected>| det.as_ref().and_then(|d| project_family(&d.spt_version));
    let (main_family, fika_family) = (family(&main_det), family(&headless_det));

    let items: Vec<Value> = CATALOG
        .iter()
        .map(|def| {
            let remote = bound.get(def.id).or_else(|| cached_map.get(def.id)).cloned().unwrap_or(Value::Null);
            let local_status = match def.id {
                "spt-installer" => {
                    let p = tools_dir.join("SPTInstaller.exe");
                    if p.is_file() { "已下载到本地工具目录" } else { "未下载" }.to_string()
                }
                "fika-installer" => {
                    // 前端把 Fika-Installer 下载到 Fika 端（没有时为主端）目录，旧版本下载到工具目录
                    let in_dir = |dir: &str| !dir.is_empty() && Path::new(dir).join("Fika-Installer.exe").is_file();
                    if in_dir(&config.headless_path) {
                        "已下载到 Fika 端目录".to_string()
                    } else if in_dir(&config.main_path) {
                        if one { "已下载到服务器目录" } else { "已下载到主端目录" }.to_string()
                    } else if tools_dir.join("Fika-Installer.exe").is_file() {
                        "已下载到本地工具目录".to_string()
                    } else {
                        "未下载".to_string()
                    }
                }
                "fika-server" => {
                    let is_fika = |d: &Option<crate::detect::Detected>| d.as_ref().is_some_and(|d| d.is_fika);
                    installed(is_fika(&main_det), is_fika(&headless_det))
                }
                "fika-plugin" => {
                    let has_fika_plugin = |list: &[crate::detect::ModRow]| -> bool {
                        list.iter().any(|m| {
                            let k = m.key.to_lowercase();
                            k.contains("fika.core") || (k.contains("fika") && !k.contains("headless"))
                        })
                    };
                    installed(has_fika_plugin(&main_cli), has_fika_plugin(&head_cli))
                }
                "fika-headless" => on_host(host_det.as_ref().is_some_and(|d| d.is_headless)),
                "fika-headless-manager" => {
                    on_host(!host_path.is_empty() && Path::new(host_path).join("FikaHeadlessManager.exe").is_file())
                }
                "suntion-core" => installed(has_mod(&main_srv, "suntion"), has_mod(&head_srv, "suntion")),
                _ => String::new(),
            };
            json!({
                "id": def.id,
                "name": def.name,
                "category": def.category,
                "repo": def.repo,
                "kind": def.kind,
                "defaultTarget": def.default_target,
                "description": def.description,
                "repoUrl": format!("https://github.com/{}", def.repo),
                "remote": remote,
                "local": {
                    "main": local(def, &in_main, &main_family, &asked_for, &remote),
                    "headless": local(def, &in_fika, &fika_family, &asked_for, &remote),
                },
                "localStatus": local_status,
            })
        })
        .collect();

    Ok(json!({
        "items": items,
        "runtimes": detect_runtimes("10.0"),
        "github": {
            "failed": failed,
            "limitedUntil": if failed.is_empty() { 0 } else { net.github.limited_until() },
            "checkedAt": checked,
        },
    }))
}

/// 一端装着的版本，以及是不是比能用的旧。两端 SPT 版本不同时，查到的只适用于其中一端，另一端不比。
fn local(
    def: &CatalogDef,
    here: &BTreeMap<&str, String>,
    family: &Option<crate::compat::Family>,
    asked_for: &BTreeMap<&str, Option<crate::compat::Family>>,
    remote: &Value,
) -> Value {
    let Some(version) = here.get(def.id) else { return json!({ "on": false, "version": "", "newer": false }) };
    let wanted = remote.get("version").and_then(Value::as_str).unwrap_or("");
    let comparable = match asked_for.get(def.id) {
        Some(asked) => asked == family,
        None => true,
    };
    let newer = comparable
        && !version.is_empty()
        && !wanted.is_empty()
        && crate::updates::cmp_mod_version(version, wanted) == std::cmp::Ordering::Less;
    json!({ "on": true, "version": version, "newer": newer })
}

/// 装到这些端该用哪个发布，以及是按哪个 SPT 版本挑的。两端的 SPT 不同、要用的发布也不同时不能一起装。
async fn asset_for_targets(
    config: &Config,
    github: &GitHub,
    forge: &Forge,
    def: &CatalogDef,
    targets: &[Project],
) -> AppResult<(ResolvedAsset, String)> {
    let mut spts: Vec<String> = Vec::new();
    for project in targets {
        let spt = detect_project(&project.path).await.spt_version;
        if !spts.contains(&spt) {
            spts.push(spt);
        }
    }
    if spts.is_empty() {
        spts.push(usual_spt(config, def).await);
    }
    let mut picked: Option<(ResolvedAsset, String)> = None;
    for spt in spts {
        let asset = asset_for_spt(github, forge, def, &spt, CATALOG_CACHE_TTL_MS).await.0?;
        match &picked {
            Some((first, other)) if first.tag != asset.tag => {
                return Err(AppError::new(format!(
                    "两端的 SPT 版本不同，要用的「{}」也不同：SPT {other} 用 {}，SPT {spt} 用 {}。请一端一端地装",
                    def.name, first.tag, asset.tag
                )));
            }
            Some(_) => {}
            None => picked = Some((asset, spt)),
        }
    }
    picked.ok_or_else(|| AppError::new("没有选择要安装到哪一端"))
}

/// 一键下载并（可选）安装目录中的官方工具、Fika 组件或核心库。
#[allow(clippy::too_many_arguments)]
pub async fn install_catalog_item(
    paths: &Paths,
    config: &Config,
    net: &Net,
    github: &GitHub,
    forge: &Forge,
    library: &Library,
    item_id: &str,
    targets: &[Project],
    target_dir: Option<&str>,
    launch: bool,
    do_install: bool,
    log: impl Fn(String) + Send + Sync,
) -> AppResult<Value> {
    let def = find_catalog(item_id).ok_or_else(|| AppError::new(format!("未知工具项：{item_id}")))?;
    let mode = if def.kind == "exe" { "exe" } else { "mod" };
    log(format!("正在从 GitHub（{}）获取「{}」最新版本信息…", def.repo, def.name));

    let found = if def.spt == SptBound::No {
        fetch_repo_latest_asset(net, def.repo, mode).await
    } else {
        let (asset, spt) = asset_for_targets(config, github, forge, def, targets).await?;
        if !spt.is_empty() {
            log(format!("SPT {spt} 用的是「{}」{}", def.name, asset.tag));
        }
        Ok(asset)
    };
    let resolved = match found {
        Ok(asset) => asset,
        Err(err) => {
            if let Some(fb) = def.fallback_url {
                log(format!("GitHub 获取失败（{}），切换到官方直链…", err.error));
                ResolvedAsset {
                    tag: "latest".to_string(),
                    name: fb.rsplit('/').next().unwrap_or("installer.exe").to_string(),
                    url: fb.to_string(),
                    size: 0,
                    sha256: None,
                    published_at: String::new(),
                    html_url: format!("https://github.com/{}/releases", def.repo),
                }
            } else {
                return Err(err);
            }
        }
    };

    let log_ref: &(dyn Fn(String) + Send + Sync) = &log;

    if def.kind == "exe" {
        let dest_dir = match target_dir.map(|s| s.trim()).filter(|s| !s.is_empty()) {
            Some(dir) => {
                // Fika 端可以是交接点 / 符号链接目录（软连接实例、迁移到其他盘），按它指向的真实目录写入
                let p = crate::util::real_path(&normalize_path(Path::new(dir)));
                tokio::fs::create_dir_all(&p).await?;
                p
            }
            None => {
                let p = normalize_path(&paths.data_dir.join("tools"));
                tokio::fs::create_dir_all(&p).await?;
                p
            }
        };
        let exact = sanitize_name(&resolved.name);
        // 装在 zip 里的：压缩包放到工具目录，只把里面的程序放到要运行的目录
        let zipped = exact.to_lowercase().ends_with(".zip");
        let save_dir = if zipped { normalize_path(&paths.data_dir.join("tools")) } else { dest_dir.clone() };
        tokio::fs::create_dir_all(&save_dir).await?;
        let dest = save_dir.join(&exact);
        let mut reused = false;
        if dest.is_file() {
            if let Some(expected) = resolved.sha256.as_deref() {
                if sha256_hex_file(&dest).await.map(|h| h.eq_ignore_ascii_case(expected)).unwrap_or(false) {
                    reused = true;
                    log(format!("复用本地已校验的 {}（{}）", exact, resolved.tag));
                }
            }
        }
        let saved = if reused {
            dest
        } else {
            let mut urls = vec![resolved.url.clone()];
            if let Some(fb) = def.fallback_url.filter(|_| !zipped) {
                if fb != resolved.url {
                    urls.push(fb.to_string());
                }
            }
            let mut got = None;
            let mut last_err = None;
            for url in urls {
                match net
                    .download(DownloadRequest {
                        key: format!("tool-{}-{}", def.id, resolved.tag),
                        label: format!("{} {}", def.name, resolved.tag),
                        url,
                        page_url: resolved.html_url.clone(),
                        dest_dir: save_dir.clone(),
                        fallback_name: exact.trim_end_matches(".exe").trim_end_matches(".zip").to_string(),
                        exact_name: Some(exact.clone()),
                        mode: if zipped { DownloadMode::ArchiveOrDll } else { DownloadMode::Executable },
                        log: Some(log_ref),
                    })
                    .await
                {
                    Ok(p) => {
                        got = Some(p);
                        break;
                    }
                    Err(e) => {
                        if e.error.contains("已取消") {
                            return Err(e);
                        }
                        last_err = Some(e);
                    }
                }
            }
            let path = got.ok_or_else(|| last_err.unwrap_or_else(|| AppError::new("下载失败")))?;
            if let Some(expected) = resolved.sha256.as_deref() {
                let actual = sha256_hex_file(&path).await.unwrap_or_default();
                if !actual.eq_ignore_ascii_case(expected) {
                    let _ = tokio::fs::remove_file(&path).await;
                    return Err(AppError::new("文件 SHA-256 校验失败，已删除，请重试下载"));
                }
            }
            path
        };
        let saved = if zipped { unpack_program(paths, &saved, &dest_dir).await? } else { saved };
        if launch {
            log(format!("正在启动 {}…", saved.display()));
            spawn_detached(&saved.to_string_lossy(), saved.parent().unwrap_or(&dest_dir))?;
        }
        return Ok(json!({
            "ok": true,
            "id": def.id,
            "name": def.name,
            "version": resolved.tag,
            "path": saved.to_string_lossy(),
            "launched": launch,
            "reused": reused,
        }));
    }

    // 压缩包类（mod 或 root-zip）下载到 archive_dir
    let dl_dir = PathBuf::from(&config.archive_dir);
    tokio::fs::create_dir_all(&dl_dir).await?;
    let saved = net
        .download(DownloadRequest {
            key: format!("prep-{}-{}", def.id, resolved.tag),
            label: format!("{} {}", def.name, resolved.tag),
            url: resolved.url.clone(),
            page_url: resolved.html_url.clone(),
            dest_dir: dl_dir.clone(),
            fallback_name: format!("{}-{}", def.id, resolved.tag),
            exact_name: Some(sanitize_name(&resolved.name)),
            mode: DownloadMode::ArchiveOrDll,
            log: Some(log_ref),
        })
        .await?;
    if let Some(expected) = resolved.sha256.as_deref() {
        let actual = sha256_hex_file(&saved).await.unwrap_or_default();
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = tokio::fs::remove_file(&saved).await;
            return Err(AppError::new("压缩包 SHA-256 校验失败，已删除，请重试下载"));
        }
    }
    let file_name = saved
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    if !do_install || targets.is_empty() {
        return Ok(json!({
            "ok": true,
            "id": def.id,
            "name": def.name,
            "version": resolved.tag,
            "file": file_name,
            "path": saved.to_string_lossy(),
            "installed": [],
        }));
    }

    if def.kind == "root-zip" {
        let mut installed = Vec::new();
        for project in targets {
            log(format!("正在解压安装「{}」到 {} 根目录…", def.name, project.name));
            let count = extract_archive_to_root(paths, &saved, project, def.name, &resolved.tag, &file_name).await?;
            installed.push(json!({ "project": project.id, "projectName": project.name, "filesWritten": count }));
        }
        return Ok(json!({
            "ok": true,
            "id": def.id,
            "name": def.name,
            "version": resolved.tag,
            "file": file_name,
            "path": saved.to_string_lossy(),
            "installed": installed,
        }));
    }

    // 标准模组压缩包：分析并按现有目录结构安装
    log(format!("正在分析并安装 {}…", file_name));
    let (tmp_id, _dir, analysis) = extract_and_analyze(paths, &saved, &file_name).await?;
    let outcome = async {
        let mod_name = if analysis.name.is_empty() { def.name } else { &analysis.name };
        let outcome =
            install_to_sides(paths, &analysis, targets, mod_name, &file_name, &json!({}), None, None).await;
        let report = match outcome {
            SidesOutcome::Conflicts(groups) => {
                log(format!("{file_name} 会覆盖其他模组的文件，等待确认，还没有安装"));
                return Ok(json!({
                    "ok": false,
                    "conflicts": groups,
                    "id": def.id,
                    "name": def.name,
                    "version": resolved.tag,
                    "file": file_name,
                    "path": saved.to_string_lossy(),
                }));
            }
            SidesOutcome::Done(report) => report,
        };
        if let Some(error) = report.error {
            return Err(AppError::new(error));
        }
        let installed = report.rows;
        let root_parts = root_parts_of(&analysis).await;
        let status = installed_status(
            config,
            &analysis.server_keys,
            &analysis.client_keys,
            &analysis.patcher_keys,
            &[],
            &root_parts,
            &mut HashMap::new(),
        )
        .await;
        let summary = analysis_summary(&analysis);
        let _ = library
            .analysis(
                &saved,
                Some(json!({ "name": file_name, "analysis": summary, "installed": status, "forge": Value::Null })),
            )
            .await;
        Ok::<Value, AppError>(json!({
            "ok": true,
            "id": def.id,
            "name": def.name,
            "version": resolved.tag,
            "file": file_name,
            "path": saved.to_string_lossy(),
            "installed": installed,
        }))
    }
    .await;
    rmrf(paths.temp_root.join(&tmp_id)).await;
    outcome
}

/// 把压缩包里的程序放到 `dest_dir`，返回放好的路径。已有同名的会换成新的。
async fn unpack_program(paths: &Paths, archive: &Path, dest_dir: &Path) -> AppResult<PathBuf> {
    let tmp = paths.temp_root.join(format!("tool-{}", uid()));
    let result = async {
        tar_extract(paths, archive, &tmp).await?;
        let mut programs: Vec<PathBuf> = walkdir::WalkDir::new(&tmp)
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
            .map(|e| e.into_path())
            .collect();
        let program = match programs.len() {
            1 => programs.remove(0),
            0 => return Err(AppError::new("压缩包里没有可以运行的程序")),
            _ => return Err(AppError::new("压缩包里有好几个程序，分不清要运行哪个")),
        };
        let name = program.file_name().map(|n| n.to_os_string()).unwrap_or_default();
        let dest = dest_dir.join(&name);
        tokio::fs::copy(&program, &dest).await.map_err(|e| {
            AppError::new(format!("写不进 {}：{e}。如果它正在运行，先关掉再试", dest.display()))
        })?;
        Ok(dest)
    }
    .await;
    rmrf(&tmp).await;
    result
}

async fn extract_archive_to_root(
    paths: &Paths,
    archive: &Path,
    project: &Project,
    name: &str,
    version: &str,
    archive_name: &str,
) -> AppResult<usize> {
    let tmp = paths.temp_root.join(format!("rootzip-{}", uid()));
    tokio::fs::create_dir_all(&tmp).await?;
    let res = async {
        tar_extract(paths, archive, &tmp).await?;
        let mut src = tmp.clone();
        // 剥离单层外壳目录
        for _ in 0..3 {
            let mut dirs = Vec::new();
            let mut files = 0usize;
            if let Ok(mut rd) = tokio::fs::read_dir(&src).await {
                while let Ok(Some(e)) = rd.next_entry().await {
                    if e.file_type().await.map(|t| t.is_dir()).unwrap_or(false) {
                        dirs.push(e.path());
                    } else {
                        files += 1;
                    }
                }
            }
            if files == 0 && dirs.len() == 1 {
                src = dirs.remove(0);
            } else {
                break;
            }
        }
        let root = PathBuf::from(&project.path);
        let mut written = Vec::new();
        copy_tree(&src, &root, &root, &mut written).await?;
        let manifest_id = uid();
        let manifest = json!({
            "id": manifest_id,
            "name": name,
            "version": version,
            "author": "Project Fika",
            "archive": archive_name,
            "installedAt": now_iso(),
            "compat": Value::Null,
            "serverKeys": [],
            "clientKeys": [],
            "patcherKeys": [],
            "files": written,
            "projectPath": normalize_path(&root).to_string_lossy(),
        });
        let mdir = paths.manifest_dir(&project.id);
        tokio::fs::create_dir_all(&mdir).await?;
        write_json(mdir.join(format!("{manifest_id}.json")), &manifest).await?;
        Ok::<usize, AppError>(written.len())
    }
    .await;
    rmrf(&tmp).await;
    res
}

// ---------------------------------------------------------------- SPT 官方中文语言库一键下载更新

/// 按探测到的 SPT 版本决定从 server-csharp 的哪些分支拉语言库（依次尝试）。
/// 4.x 的旧系列可以退回 4.1；5.0 起只用本系列的开发分支（如 `5.0x-dev`），
/// 退回 4.1 会用旧版文本覆盖新物品的翻译。
fn locale_branches(spt_version: &str) -> Vec<String> {
    let series = crate::compat::norm_ver(spt_version);
    match series {
        Some([major, minor, _]) if major >= 5 => vec![format!("{major}.{minor}x-dev")],
        Some([4, 0, _]) => vec!["4.0x-dev".into(), "4.1x-dev".into(), "main".into()],
        _ => vec!["4.1x-dev".into(), "main".into()],
    }
}

/// 从 GitHub `SP-Tushonka/server-csharp` 直接拉取官方中文语言库，通过社区汉化机制备份并写入（支持一键撤销）。
pub async fn install_official_zh_locales(
    paths: &Paths,
    net: &Net,
    community: &CommunityLocalization,
    project: &Project,
    include_tw: bool,
    log: impl Fn(String) + Send + Sync,
) -> AppResult<Value> {
    let root = PathBuf::from(&project.path);
    let base = server_base_name(&root).await;
    let detected = detect_project(&project.path).await;
    let branches = locale_branches(&detected.spt_version);
    let branch = branches[0].clone();

    let mut targets: Vec<(&str, String)> = vec![
        (
            "Libraries/SPTushonka.Server.Assets/SPT_Data/database/locales/global/ch.json",
            format!("{base}/SPT_Data/database/locales/global/ch.json"),
        ),
        (
            "Libraries/SPTushonka.Server.Assets/SPT_Data/database/locales/menu/ch.json",
            format!("{base}/SPT_Data/database/locales/menu/ch.json"),
        ),
        (
            "Libraries/SPTushonka.Server.Assets/SPT_Data/database/locales/server/zh-cn.json",
            format!("{base}/SPT_Data/database/locales/server/zh-cn.json"),
        ),
    ];
    if include_tw {
        targets.push((
            "Libraries/SPTushonka.Server.Assets/SPT_Data/database/locales/server/zh-TW.json",
            format!("{base}/SPT_Data/database/locales/server/zh-TW.json"),
        ));
    }

    let stage = paths.temp_root.join(format!("spt-zh-{}", token32()));
    tokio::fs::create_dir_all(&stage).await?;
    let outcome = async {
        let mut downloaded_count = 0usize;
        for (repo_rel, game_rel) in &targets {
            let mut bytes_opt = None;
            let mut last_err = String::new();
            for try_branch in &branches {
                let raw_url = format!(
                    "https://raw.githubusercontent.com/SP-Tushonka/server-csharp/{try_branch}/{repo_rel}"
                );
                log(format!("正在拉取官方中文语言文件：{game_rel}（分支 {try_branch}）…"));
                match net.fetch_bytes(&raw_url, 25 * 1024 * 1024).await {
                    Ok(bytes) => {
                        if serde_json::from_slice::<Value>(&bytes).is_ok() {
                            bytes_opt = Some(bytes);
                            break;
                        } else {
                            last_err = "下载到的内容不是有效的 JSON 语言文件".to_string();
                        }
                    }
                    Err(e) => last_err = e.error,
                }
            }
            let Some(bytes) = bytes_opt else {
                return Err(AppError::new(format!("拉取 {game_rel} 失败：{last_err}")));
            };
            let dst = assert_inside(&stage, &stage.join(game_rel))?;
            if let Some(p) = dst.parent() {
                tokio::fs::create_dir_all(p).await?;
            }
            tokio::fs::write(&dst, &bytes).await?;
            downloaded_count += 1;
        }

        log(format!("已拉取 {downloaded_count} 个语言文件，正在生成备份并写入 {}…", project.name));
        let preview = community
            .preview(
                &project.path,
                &json!({
                    "sourcePath": stage.to_string_lossy(),
                    "mode": "structured",
                    "sourceLabel": format!("SPT 官方中文语言库 ({branch})"),
                }),
            )
            .await;
        match preview {
            Ok(plan) => {
                let token = plan.get("token").and_then(|v| v.as_str()).unwrap_or("");
                let applied = community.apply(&project.path, token).await?;
                log("SPT 官方中文语言库已更新并保存原文备份（可在记录中一键撤销）。".to_string());
                Ok(json!({
                    "ok": true,
                    "upToDate": false,
                    "files": applied.get("files"),
                    "id": applied.get("id"),
                    "branch": branch,
                }))
            }
            Err(err) if err.error.contains("已是相同内容") => {
                log("本地 SPT 中文语言库已与官方最新版本完全一致，无需覆盖。".to_string());
                Ok(json!({
                    "ok": true,
                    "upToDate": true,
                    "files": 0,
                    "branch": branch,
                }))
            }
            Err(err) => Err(err),
        }
    }
    .await;
    rmrf(&stage).await;
    outcome
}

// ---------------------------------------------------------------- 通用链接直连下载并自动安装

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    ForgeMod(String),
    GitHubRepo { owner: String, repo: String, tag: Option<String> },
    Direct(String),
}

/// 识别用户粘贴的下载链接类型：Forge 模组页 / GitHub 仓库或 Release 页 / 普通直链（含网盘、raw、release asset）。
pub fn classify_link(raw: &str) -> AppResult<LinkTarget> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::new("请输入要下载的链接"));
    }
    let url = reqwest::Url::parse(trimmed).map_err(|_| AppError::new("链接格式不正确，请输入完整的 https:// 网址"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::new("仅支持 http / https 下载链接"));
    }
    let host = url.host_str().unwrap_or("").to_lowercase();
    let segs: Vec<&str> = url
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).collect())
        .unwrap_or_default();

    // Forge 模组页：https://sp-mod.com/mod/1234/... 或 https://forge.sp-tarkov.com/mod/1234/...
    if (host == "sp-mod.com" || host.ends_with(".sp-mod.com") || host.ends_with("sp-tarkov.com"))
        && segs.len() >= 2
        && segs[0].eq_ignore_ascii_case("mod")
        && segs[1].chars().all(|c| c.is_ascii_digit())
    {
        return Ok(LinkTarget::ForgeMod(segs[1].to_string()));
    }

    // GitHub 仓库首页或 Release 页（排除已经是 /releases/download/ 或 /raw/ 或 /blob/ 的直链）
    if (host == "github.com" || host == "www.github.com") && segs.len() >= 2 {
        let owner = segs[0].to_string();
        let repo = segs[1].trim_end_matches(".git").to_string();
        if segs.len() == 2 {
            return Ok(LinkTarget::GitHubRepo { owner, repo, tag: None });
        }
        if segs[2] == "releases" {
            if segs.len() == 3 || (segs.len() == 4 && segs[3] == "latest") {
                return Ok(LinkTarget::GitHubRepo { owner, repo, tag: None });
            }
            if segs.len() >= 5 && segs[3] == "tag" {
                return Ok(LinkTarget::GitHubRepo { owner, repo, tag: Some(segs[4].to_string()) });
            }
        }
    }

    Ok(LinkTarget::Direct(trimmed.to_string()))
}

/// 通过任意链接（GitHub / Forge / 网盘 / 直链）在软件内直接下载，并按目录结构安装或交由汉化预览。
#[allow(clippy::too_many_arguments)]
pub async fn download_from_url(
    paths: &Paths,
    config: &Config,
    net: &Net,
    forge: &Arc<Forge>,
    library: &Library,
    raw_url: &str,
    mode: &str, // "mod" | "language"
    targets: &[Project],
    auto_install: bool,
    log: impl Fn(String) + Send + Sync,
) -> AppResult<Value> {
    let target = classify_link(raw_url)?;
    let log_ref: &(dyn Fn(String) + Send + Sync) = &log;

    // 1. Forge 模组页链接：自动挑选匹配当前 SPT 版本的最新版本下载安装
    if let LinkTarget::ForgeMod(mod_id) = target {
        log(format!("识别为 Forge 模组 #{mod_id}，正在查询兼容版本…"));
        let versions = forge.versions(&mod_id).await?;
        if versions.is_empty() {
            return Err(AppError::new(format!("Forge 模组 #{mod_id} 没有可下载的版本")));
        }
        let spt = if let Some(first) = targets.first() {
            detect_project(&first.path).await.spt_version
        } else if !config.main_path.is_empty() {
            detect_project(&config.main_path).await.spt_version
        } else {
            String::new()
        };
        let fam = project_family(&spt);
        // 优先选覆盖当前补丁版本的，其次同系列的（SPT 同一 x.y 系列通常互相兼容），都没有再用最新版
        let level_of = |v: &Value| {
            let c = v.get("spt_version_constraint").and_then(|x| x.as_str()).unwrap_or("");
            compat_level(parse_spt_range(c).as_ref(), fam.as_ref())
        };
        let picked = versions
            .iter()
            .find(|v| level_of(v) == Some(CompatLevel::Exact))
            .or_else(|| versions.iter().find(|v| level_of(v) == Some(CompatLevel::Series)))
            .or_else(|| versions.first())
            .cloned()
            .ok_or_else(|| AppError::new("未找到可用版本"))?;
        let ver = picked.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if auto_install && !targets.is_empty() {
            log(format!("正在从 Forge 下载并安装 #{mod_id} v{ver}…"));
            let res = perform_forge_install(paths, config, forge, library, &mod_id, &ver, targets, false, &json!({}), None).await?;
            if res.get("conflicts").is_some() {
                log(format!("#{mod_id} v{ver} 会覆盖其他模组的文件，等待确认，还没有安装"));
            }
            return Ok(json!({
                "ok": true,
                "kind": "mod",
                "source": "forge",
                "forgeId": mod_id,
                "version": ver,
                "result": res,
            }));
        } else {
            let dl_dir = PathBuf::from(&config.archive_dir);
            tokio::fs::create_dir_all(&dl_dir).await?;
            log(format!("正在从 Forge 下载 #{mod_id} v{ver} 到压缩包目录…"));
            let file = download_forge_version(forge, &dl_dir, &mod_id, &ver, &picked).await?;
            let _ = library.remember(&config.archive_dir, &mod_id, &ver, &file).await;
            return Ok(json!({
                "ok": true,
                "kind": "mod",
                "source": "forge",
                "file": file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                "path": file.to_string_lossy(),
                "installed": [],
            }));
        }
    }

    // 2. GitHub 仓库 / Release 页链接解析实际下载 URL
    let (dl_url, page_url, fallback_name, source_name, sha256) = match target {
        LinkTarget::GitHubRepo { owner, repo, tag } => {
            let api = match &tag {
                Some(t) => format!("https://api.github.com/repos/{owner}/{repo}/releases/tags/{t}"),
                None => format!("https://api.github.com/repos/{owner}/{repo}/releases/latest"),
            };
            log(format!("正在从 GitHub 仓库 {owner}/{repo} 解析发布文件…"));
            let rel = net.fetch_json(&api).await?;
            let asset = pick_github_asset(&rel, mode)
                .ok_or_else(|| AppError::new(format!("仓库 {owner}/{repo} 的 Release 中未找到可下载的压缩包 / DLL / 汉化文件")))?;
            log(format!("找到发布文件：{}（{}）", asset.name, asset.tag));
            (asset.url, asset.html_url, format!("{repo}-{}", asset.tag), asset.name, asset.sha256)
        }
        LinkTarget::Direct(u) => (u.clone(), u, format!("download-{}", &uid()[..6]), String::new(), None),
        LinkTarget::ForgeMod(_) => unreachable!(),
    };

    let dl_mode = if mode == "language" {
        DownloadMode::LocalizationOrMod
    } else {
        DownloadMode::ArchiveOrDll
    };
    let dest_dir = if mode == "language" {
        normalize_path(&paths.data_dir.join("language-downloads"))
    } else {
        PathBuf::from(&config.archive_dir)
    };
    tokio::fs::create_dir_all(&dest_dir).await?;

    let saved = net
        .download(DownloadRequest {
            key: format!("url-{}", &crate::util::sha256_hex(dl_url.as_bytes())[..12]),
            label: format!("链接下载：{}", fallback_name),
            url: dl_url,
            page_url,
            dest_dir: dest_dir.clone(),
            fallback_name,
            exact_name: None,
            mode: dl_mode,
            log: Some(log_ref),
        })
        .await?;

    check_sha256(&saved, &source_name, sha256.as_deref().unwrap_or("")).await?;

    let file_name = saved
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let lower = file_name.to_lowercase();

    // 汉化模式：智能区分「纯文本汉化包」与「含 DLL / 模组前置包」
    if mode == "language" {
        if lower.ends_with(".json") || lower.ends_with(".jsonc") {
            log(format!("已下载汉化文本文件：{file_name}，正在自动预览安装位置…"));
            return Ok(json!({
                "ok": true,
                "kind": "text",
                "file": file_name,
                "path": saved.to_string_lossy(),
            }));
        }
        // 压缩包：检查里面是纯文本汉化还是含 DLL/package.json 的模组前置
        let is_text_only = check_archive_is_text_localization(paths, &saved).await;
        if is_text_only {
            log(format!("已下载社区汉化文本包：{file_name}，正在自动预览安装位置…"));
            return Ok(json!({
                "ok": true,
                "kind": "text",
                "file": file_name,
                "path": saved.to_string_lossy(),
            }));
        }
        // 含 DLL/模组结构 → 移入模组压缩包目录并按模组安装
        let archive_dir = PathBuf::from(&config.archive_dir);
        tokio::fs::create_dir_all(&archive_dir).await?;
        let final_archive = archive_dir.join(&file_name);
        if final_archive != saved {
            copy_file_retry_dxgi(&saved, &final_archive).await?;
            let _ = tokio::fs::remove_file(&saved).await;
        }
        return finish_mod_archive_install(paths, config, library, &final_archive, &file_name, targets, auto_install, log).await;
    }

    finish_mod_archive_install(paths, config, library, &saved, &file_name, targets, auto_install, log).await
}

async fn check_archive_is_text_localization(paths: &Paths, archive: &Path) -> bool {
    let tmp = paths.temp_root.join(format!("langpeek-{}", uid()));
    if tokio::fs::create_dir_all(&tmp).await.is_err() {
        return false;
    }
    let ok = tar_extract(paths, archive, &tmp).await.is_ok();
    let mut has_json = false;
    let mut has_binary_or_pkg = false;
    if ok {
        let mut stack = vec![tmp.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(mut rd) = tokio::fs::read_dir(&dir).await else { continue };
            while let Ok(Some(e)) = rd.next_entry().await {
                let Ok(ft) = e.file_type().await else { continue };
                if ft.is_dir() {
                    stack.push(e.path());
                } else if ft.is_file() {
                    let n = e.file_name().to_string_lossy().to_lowercase();
                    if n.ends_with(".dll") || n.ends_with(".exe") || n == "package.json" {
                        has_binary_or_pkg = true;
                        break;
                    }
                    if n.ends_with(".json") || n.ends_with(".jsonc") {
                        has_json = true;
                    }
                }
            }
            if has_binary_or_pkg {
                break;
            }
        }
    }
    rmrf(&tmp).await;
    has_json && !has_binary_or_pkg
}

#[allow(clippy::too_many_arguments)]
async fn finish_mod_archive_install(
    paths: &Paths,
    config: &Config,
    library: &Library,
    archive: &Path,
    file_name: &str,
    targets: &[Project],
    auto_install: bool,
    log: impl Fn(String) + Send + Sync,
) -> AppResult<Value> {
    if !auto_install || targets.is_empty() {
        log(format!("已下载到压缩包目录：{file_name}"));
        return Ok(json!({
            "ok": true,
            "kind": "mod",
            "file": file_name,
            "path": archive.to_string_lossy(),
            "installed": [],
        }));
    }
    log(format!("正在分析并安装 {file_name}…"));
    let (tmp_id, _dir, analysis) = extract_and_analyze(paths, archive, file_name).await?;
    let outcome = async {
        let outcome =
            install_to_sides(paths, &analysis, targets, &analysis.name, file_name, &json!({}), None, None).await;
        let report = match outcome {
            SidesOutcome::Conflicts(groups) => {
                log(format!("{file_name} 会覆盖其他模组的文件，等待确认，还没有安装"));
                return Ok(json!({
                    "ok": false,
                    "kind": "mod",
                    "conflicts": groups,
                    "file": file_name,
                    "path": archive.to_string_lossy(),
                }));
            }
            SidesOutcome::Done(report) => report,
        };
        if let Some(error) = report.error {
            return Err(AppError::new(error));
        }
        let installed = report.rows;
        let root_parts = root_parts_of(&analysis).await;
        let status = installed_status(
            config,
            &analysis.server_keys,
            &analysis.client_keys,
            &analysis.patcher_keys,
            &[],
            &root_parts,
            &mut HashMap::new(),
        )
        .await;
        let summary = analysis_summary(&analysis);
        let _ = library
            .analysis(
                archive,
                Some(json!({ "name": file_name, "analysis": summary, "installed": status, "forge": Value::Null })),
            )
            .await;
        log(format!("安装完成：{file_name}"));
        Ok::<Value, AppError>(json!({
            "ok": true,
            "kind": "mod",
            "file": file_name,
            "path": archive.to_string_lossy(),
            "modName": analysis.name,
            "installed": installed,
        }))
    }
    .await;
    rmrf(paths.temp_root.join(&tmp_id)).await;
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_versions_read_like_release_tags() {
        for (raw, want) in [("2.4.8.0", "2.4.8"), ("1.5.4.1", "1.5.4.1"), ("3.0.0.0", "3.0.0"), ("1.0.0.0", ""), ("1.0.0", ""), ("", ""), ("2.1.0", "2.1.0")] {
            assert_eq!(plain_version(raw), want, "{raw}");
        }
    }

    #[test]
    fn an_end_on_another_spt_is_not_told_to_update() {
        let def = find_catalog("fika-plugin").unwrap();
        let here = BTreeMap::from([("fika-plugin", "2.4.2".to_string())]);
        let (four, five) = (project_family("4.0.13"), project_family("5.0.0"));
        let asked = BTreeMap::from([("fika-plugin", four.clone())]);
        let remote = json!({ "version": "v2.4.8" });
        assert_eq!(local(def, &here, &four, &asked, &remote), json!({ "on": true, "version": "2.4.2", "newer": true }));
        assert_eq!(local(def, &here, &five, &asked, &remote)["newer"], false);
        assert_eq!(local(def, &here, &four, &asked, &Value::Null)["newer"], false);
        assert_eq!(local(def, &BTreeMap::new(), &four, &asked, &remote)["on"], false);
    }

    #[test]
    fn classify_links() {
        assert_eq!(
            classify_link("https://github.com/project-fika/Fika-Server-CSharp").unwrap(),
            LinkTarget::GitHubRepo {
                owner: "project-fika".into(),
                repo: "Fika-Server-CSharp".into(),
                tag: None,
            }
        );
        assert_eq!(
            classify_link("https://github.com/SunYanbox/SuntionCore/releases/tag/v1.2.0").unwrap(),
            LinkTarget::GitHubRepo {
                owner: "SunYanbox".into(),
                repo: "SuntionCore".into(),
                tag: Some("v1.2.0".into()),
            }
        );
        assert_eq!(
            classify_link("https://github.com/a/b/releases/download/v1/mod.zip").unwrap(),
            LinkTarget::Direct("https://github.com/a/b/releases/download/v1/mod.zip".into())
        );
        assert_eq!(
            classify_link("https://sp-mod.com/mod/2600/suntioncore").unwrap(),
            LinkTarget::ForgeMod("2600".into())
        );
    }

    #[test]
    fn pick_windows_asset_skips_linux() {
        let rel = json!({
            "tag_name": "v1.5.1",
            "published_at": "2026-09-01T00:00:00Z",
            "html_url": "https://github.com/project-fika/Fika-Headless-Manager/releases/tag/v1.5.1",
            "assets": [
                { "name": "Fika.Headless.Manager.1.5.1-linux-x64.tar.gz", "size": 100, "browser_download_url": "https://example.com/linux.tar.gz" },
                { "name": "Fika.Headless.Manager.1.5.1.zip", "size": 200, "browser_download_url": "https://example.com/win.zip", "digest": "sha256:abcd" }
            ]
        });
        let picked = pick_github_asset(&rel, "mod").unwrap();
        assert_eq!(picked.name, "Fika.Headless.Manager.1.5.1.zip");
        assert_eq!(picked.sha256.as_deref(), Some("abcd"));
    }

    /// Fika 安装器 2.0.0 起只有 zip 和 Linux 包；还有 exe 时优先用 exe
    #[test]
    fn program_can_come_in_a_zip() {
        let pick = |names: &[&str]| {
            let assets: Vec<Value> = names.iter().map(|n| json!({ "name": n, "size": 1, "browser_download_url": "https://example.com/x" })).collect();
            pick_github_asset(&json!({ "tag_name": "v2.0.0", "assets": assets }), "exe").map(|a| a.name)
        };
        let zip = "Fika-Installer-windows-x64.zip";
        assert_eq!(pick(&["Fika-Installer-linux-x64.tar.gz", zip]).as_deref(), Some(zip));
        assert_eq!(pick(&[zip, "Fika-Installer.exe"]).as_deref(), Some("Fika-Installer.exe"));
        assert_eq!(pick(&["Fika-Installer-linux-x64.tar.gz"]), None);
    }

    #[tokio::test]
    async fn program_is_taken_out_of_the_zip() {
        use std::io::Write;
        let home = std::env::temp_dir().join(format!("sptmm-prep-{}", uid()));
        let paths = Paths::new(home.clone(), home.join("data"));
        let game = home.join("game");
        std::fs::create_dir_all(&game).unwrap();
        let pack = |name: &str, files: &[(&str, &str)]| {
            let path = home.join(name);
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
            for (file, text) in files {
                zip.start_file(*file, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(text.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
            path
        };
        // 旧版的同名程序会换成新的，说明文件不放进游戏目录
        std::fs::write(game.join("Fika-Installer.exe"), "old").unwrap();
        let archive = pack("a.zip", &[("Fika-Installer.exe", "new"), ("README.md", "x")]);
        let saved = unpack_program(&paths, &archive, &game).await.unwrap();
        assert_eq!((saved.clone(), std::fs::read_to_string(&saved).unwrap()), (game.join("Fika-Installer.exe"), "new".to_string()));
        assert_eq!(std::fs::read_dir(&game).unwrap().count(), 1);

        let none = pack("b.zip", &[("README.md", "x")]);
        assert!(unpack_program(&paths, &none, &game).await.unwrap_err().error.contains("没有可以运行的程序"));
        let many = pack("c.zip", &[("a.exe", "x"), ("b.exe", "x")]);
        assert!(unpack_program(&paths, &many, &game).await.unwrap_err().error.contains("好几个程序"));
        assert_eq!(std::fs::read_dir(&paths.temp_root).map(|d| d.count()).unwrap_or(0), 0, "临时目录要清干净");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn locale_branch_follows_series() {
        assert_eq!(locale_branches("5.0.0"), vec!["5.0x-dev"]);
        assert_eq!(locale_branches("5.0.x"), vec!["5.0x-dev"]);
        assert_eq!(locale_branches("4.0.14"), vec!["4.0x-dev", "4.1x-dev", "main"]);
        assert_eq!(locale_branches("4.1.6"), vec!["4.1x-dev", "main"]);
        assert_eq!(locale_branches(""), vec!["4.1x-dev", "main"]);
    }

    #[test]
    fn parse_dotnet_metadata() {
        let meta = json!({
            "releases": [{
                "windowsdesktop": {
                    "version": "10.0.15",
                    "files": [
                        { "name": "windowsdesktop-runtime-win-x86.exe", "rid": "win-x86", "url": "https://x/x86.exe", "hash": "111" },
                        { "name": "windowsdesktop-runtime-win-x64.exe", "rid": "win-x64", "url": "https://builds.dotnet.microsoft.com/dotnet/WindowsDesktop/10.0.15/windowsdesktop-runtime-10.0.15-win-x64.exe", "hash": "abc" }
                    ]
                }
            }]
        });
        let (v, u, h, f) = parse_dotnet_installer(&meta, "windowsdesktop", "windowsdesktop-runtime").unwrap();
        assert_eq!(v, "10.0.15");
        assert!(u.ends_with("windowsdesktop-runtime-10.0.15-win-x64.exe"));
        assert_eq!(h.as_deref(), Some("abc"));
        assert_eq!(f, "windowsdesktop-runtime-10.0.15-win-x64.exe");
    }
}
