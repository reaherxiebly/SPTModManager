//! SPT 本地安装向导与官方发布包下载（替代 spt-installer.js / spt-download.js）。

use crate::detect::detect_project;
use crate::download::{DownloadMode, DownloadRequest, Net};
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{
    md5_base64_file, no_links, normalize_path, path_exists, read_json_safe,
    sha256_hex_file, token32, write_json,
};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

const SPT_RELEASES_API: &str = "https://api.github.com/repos/SP-Tushonka/build/releases?per_page=20";
/// 官方安装器（SPTInstaller.exe）使用的版本清单：每个系列一个最新稳定版，附镜像、MD5 与运行库最低版本。
/// GitHub 发布页（SP-Tushonka/build）只有 4.1.3 起的版本，4.0.x 等更早的系列只在这份清单里（2026-12-01 核对）。
const OFFICIAL_MANIFEST: &str = "https://patcher.sp-tushonka.com/release.json";
const RELEASES_CACHE_TTL_MS: i64 = 30 * 60 * 1000;

/// 离线兜底的已核实官方版本（在线时会从 GitHub SP-Tushonka/build 拉取完整列表）。
pub const RELEASES: &[(&str, &str, &str, &str, &str, &str, u64)] = &[
    (
        // 只有镜像地址，GitHub 上没有附件，大小也没有公布
        "5.0.0",
        "1.3.5.1.48982",
        "2026-12-22",
        "https://mirror.sp-tushonka.com/builds/SPT-5.0.0-48982-6f2bddd.7z",
        "",
        "tdxPWhl4TOR+IKXEThnxJg==",
        0,
    ),
    (
        "4.1.7",
        "0.16.9.5.40743",
        "2026-12-18",
        "https://mirror.sp-tushonka.com/builds/SPT-4.1.7-40743-2ef1a5a.7z",
        "https://github.com/SP-Tushonka/build/releases/download/4.1.7/SPT-4.1.7-40743-2ef1a5a.7z",
        "eXiJt2Xcp9ZuTXPfK0jQmw==",
        165529399,
    ),
    (
        "4.1.6",
        "0.16.9.5.40743",
        "2026-09-18",
        "https://mirror.sp-tushonka.com/builds/SPT-4.1.6-40743-731d7a2.7z",
        "https://github.com/SP-Tushonka/build/releases/download/4.1.6/SPT-4.1.6-40743-731d7a2.7z",
        "V0CKc6gSXCehdd5VQwsK3g==",
        154768026,
    ),
    (
        "4.1.5",
        "0.16.9.5.40743",
        "2026-09-08",
        "https://mirror.sp-tushonka.com/builds/SPT-4.1.5-40743-7d7add5.7z",
        "https://github.com/SP-Tushonka/build/releases/download/4.1.5/SPT-4.1.5-40743-7d7add5.7z",
        "YSgw+K4K7aA9aug/GE8RtA==",
        154686006,
    ),
    (
        // 4.0 系列最终版，只在官方安装器清单里提供（大小未公布，按 MD5 校验）
        "4.0.14",
        "0.16.9.0.40087",
        "2026-12-01",
        "https://patcher.sp-tushonka.com/releases/SPT-4.0.14-40087-a675d34.7z",
        "https://mirror.sp-tushonka.com/releases/SPT-4.0.14-40087-a675d34.7z",
        "MPsdISInNCJE1/T/LZJyYA==",
        0,
    ),
];

/// 版本所属系列：4.1.6 → 4.1。
fn series_of(version: &str) -> String {
    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() >= 2 {
        format!("{}.{}", parts[0], parts[1])
    } else {
        String::new()
    }
}

/// 标签看起来像预发布 / 测试构建（alpha、beta、rc、BE 等）。
fn is_test_tag(tag: &str) -> bool {
    static TEST_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)(alpha|beta|bleeding|preview|test|-rc\d*|rc\d+$|\bbe\b|-pre)").unwrap()
    });
    TEST_RE.is_match(tag)
}

/// 离线兜底：官方清单要求的运行库最低版本（与 release.json 2026-12-01 一致，联网时以清单为准）。
fn known_runtime_min(series: &str) -> &'static str {
    match series {
        "4.1" | "5.0" => "10.0.9",
        "4.0" => "9.0.10",
        _ => "",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SptRelease {
    pub version: String,
    pub name: String,
    #[serde(rename = "gameVersion")]
    pub game_version: String,
    #[serde(rename = "checkedAt")]
    pub checked_at: String,
    pub url: String,
    #[serde(rename = "fallbackUrl", default)]
    pub fallback_url: Option<String>,
    #[serde(rename = "fileName")]
    pub file_name: String,
    #[serde(default)]
    pub md5: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
    pub bytes: u64,
    pub source: String,
    #[serde(default)]
    pub notes: String,
    #[serde(rename = "runtimeChannel")]
    pub runtime_channel: String,
    pub runtimes: Vec<Value>,
    /// 版本来源：official（官方安装器清单）、github（GitHub 发布页）、builtin（随管理器发布的离线记录）；
    /// 同一版本可同时出现在多个来源。旧缓存里没有这些字段，按默认值读取。
    #[serde(default)]
    pub origins: Vec<String>,
    /// stable（正式版）/ test（预发布、测试构建）
    #[serde(default)]
    pub channel: String,
    /// 所属系列，如 4.1
    #[serde(default)]
    pub series: String,
    /// .NET 运行库最低版本（如 10.0.9），来自官方清单或发布说明
    #[serde(rename = "runtimeMin", default)]
    pub runtime_min: String,
    /// 额外下载地址（另一来源的镜像），在 url / fallbackUrl 之后依次尝试
    #[serde(default)]
    pub mirrors: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SourceFiles {
    pub root: PathBuf,
    pub files: Vec<(String, u64, f64)>,
}

#[derive(Debug, Clone)]
pub struct InstallPlan {
    pub sources: Vec<SourceFiles>,
    pub temp: PathBuf,
    pub summary: Value,
}

pub struct Installer {
    paths: Paths,
    pub plans: Mutex<HashMap<String, InstallPlan>>,
    pub installing: Mutex<bool>,
    pub active_downloads: Mutex<HashMap<String, Value>>,
    pub cached_releases: Mutex<Option<(i64, Vec<SptRelease>)>>,
    /// 最近一次拉取时各来源的结果（official / github：ok、count、error）
    pub cached_sources: Mutex<Value>,
}

impl Installer {
    pub fn new(paths: &Paths) -> Arc<Self> {
        Arc::new(Self {
            paths: paths.clone(),
            plans: Mutex::new(HashMap::new()),
            installing: Mutex::new(false),
            active_downloads: Mutex::new(HashMap::new()),
            cached_releases: Mutex::new(None),
            cached_sources: Mutex::new(json!({})),
        })
    }

    pub async fn validate(
        &self,
        source_path: &str,
        target_path: &str,
        spt_path: &str,
    ) -> AppResult<(PathBuf, Vec<PathBuf>)> {
        if source_path.is_empty() || target_path.is_empty() {
            return Err(AppError::new("请选择游戏来源和安装目标"));
        }
        let target = normalize_path(Path::new(target_path));
        crate::remote::refuse_share(&target)?;
        let inputs: Vec<PathBuf> = [Some(source_path), if spt_path.is_empty() { None } else { Some(spt_path) }]
            .into_iter()
            .flatten()
            .map(|p| normalize_path(Path::new(p)))
            .collect();
        if crate::util::contains_real(&target, &self.paths.app_dir) || crate::util::contains_real(&self.paths.app_dir, &target) {
            return Err(AppError::new("安装目标不可与管理器目录重叠"));
        }
        for src in &inputs {
            if crate::util::contains_real(src, &target) || crate::util::contains_real(&target, src) {
                return Err(AppError::new("来源与目标目录不可重叠"));
            }
        }
        no_links(&target).await?;
        if target.exists() && !crate::util::dir_is_empty(&target).await {
            return Err(AppError::new(
                "安装目标必须是空目录。已经装好的 SPT 不需要重装，在「安装 SPT → 已装好 SPT」中选择该目录即可",
            ));
        }
        for src in &inputs {
            // 来源只读取不写入，允许是链接或位于链接目录下（例如自建的共享游戏目录）。
            if !src.exists() {
                return Err(AppError::new(format!(
                    "来源文件或目录不存在：{}",
                    src.display()
                )));
            }
        }
        Ok((target, inputs))
    }

    pub async fn prepare(
        &self,
        source_path: &str,
        target_path: &str,
        spt_path: &str,
        require_verified: bool,
        log: impl Fn(String) + Send + Sync,
    ) -> AppResult<Value> {
        let (target, inputs) = self.validate(source_path, target_path, spt_path).await?;
        let token = token32();
        let temp = self.paths.temp_root.join(format!("spt-{token}"));
        tokio::fs::create_dir_all(&temp).await?;
        let outcome = async {
            let mut roots = Vec::new();
            for (index, input) in inputs.iter().enumerate() {
                let mut root = input.clone();
                let meta = tokio::fs::metadata(&root).await?;
                if meta.is_file() {
                    let lower = root.to_string_lossy().to_lowercase();
                    if !(lower.ends_with(".zip") || lower.ends_with(".7z") || lower.ends_with(".rar")) {
                        return Err(AppError::new("仅支持 ZIP / 7Z / RAR 压缩包或目录"));
                    }
                    log(format!(
                        "正在解压 {}，大型游戏包可能需要数分钟…",
                        root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                    ));
                    let dir = temp.join(index.to_string());
                    crate::archive::tar_extract(&self.paths, &root, &dir).await?;
                    root = dir;
                } else if !meta.is_dir() {
                    return Err(AppError::new("来源不是文件或目录"));
                }
                root = if index == 0 {
                    find_root(&root, |p| p.join("EscapeFromTarkov.exe").exists()).await?
                } else {
                    find_root(&root, |p| {
                        p.join("SPT_Runtime").join("SPT.Server.exe").exists()
                            || p.join("SPT").join("SPT.Server.exe").exists()
                    })
                    .await?
                };
                roots.push(root);
            }
            if !roots[0].join("EscapeFromTarkov_Data").exists() {
                return Err(AppError::new("缺少 EscapeFromTarkov_Data，游戏文件不完整"));
            }
            let last = roots.last().cloned().unwrap_or_default();
            let base = spt_base(&last).await;
            let Some(base) = base else {
                return Err(AppError::new(
                    "缺少 SPT 服务端（SPT_Runtime\\SPT.Server.exe 或 SPT\\SPT.Server.exe）。原版游戏还需选择匹配的 SPT 发布包，或使用官方安装器",
                ));
            };
            if !last.join("BepInEx").exists() {
                return Err(AppError::new("SPT 来源缺少 BepInEx 客户端组件"));
            }
            if roots.len() > 1 && spt_base(&roots[0]).await.is_some() {
                return Err(AppError::new(
                    "游戏来源已包含 SPT，请清空 SPT 发布包字段，避免混合两个版本",
                ));
            }
            let mut required_game_version = String::new();
            if let Ok(text) = tokio::fs::read_to_string(last.join(&base).join("SPT_Data").join("configs").join("core.json")).await {
                if let Ok(value) = serde_json::from_str::<Value>(&text) {
                    required_game_version = value
                        .get("compatibleTarkovVersion")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                }
            }
            let game_root = if last.join("EscapeFromTarkov.exe").exists() { last.clone() } else { roots[0].clone() };
            let game_version = pe_versions(&game_root.join("EscapeFromTarkov.exe"))
                .map(|(file, product)| eft_version(file, product))
                .unwrap_or_default();
            let matched = eft_version_matches(&required_game_version, &game_version);
            if matched == Some(false) {
                return Err(AppError::new(format!(
                    "游戏构建不匹配：SPT 要求 EFT {required_game_version}，来源为 {game_version}。请使用官方安装器处理降级或提供匹配文件"
                )));
            }
            let version_verified = matched == Some(true);
            if require_verified && !version_verified {
                return Err(AppError::new(
                    "无法核验 EFT 构建版本，未执行自动安装。请使用本地检查与预览，或通过官方安装器安装",
                ));
            }
            let mut sources = Vec::new();
            for root in &roots {
                log("检查文件清单…".to_string());
                sources.push(SourceFiles { root: root.clone(), files: files_under(root).await? });
            }
            let mut merged: HashMap<String, (String, u64, f64)> = HashMap::new();
            let mut overwritten = 0usize;
            for source in &sources {
                for (rel, size, mtime) in &source.files {
                    if merged.insert(rel.to_lowercase(), (rel.clone(), *size, *mtime)).is_some() {
                        overwritten += 1;
                    }
                }
            }
            let bytes: u64 = merged.values().map(|(_, size, _)| *size).sum();
            let free_bytes = free_space(&target);
            if let Some(free) = free_bytes {
                if free < bytes + 256 * 1024 * 1024 {
                    return Err(AppError::new("目标磁盘空间不足"));
                }
            }
            let detected = detect_project(&last.to_string_lossy()).await;
            let summary = json!({
                "token": token,
                "target": target.to_string_lossy(),
                "files": merged.len(),
                "bytes": bytes,
                "freeBytes": free_bytes,
                "overwritten": overwritten,
                "sptVersion": detected.spt_version,
                "gameVersion": game_version,
                "requiredGameVersion": required_game_version,
                "versionVerified": version_verified,
                "notes": [
                    "复制到独立空目录；保留来源文件。",
                    if version_verified {
                        format!("EFT 构建版本已匹配：{game_version}")
                    } else {
                        format!("未能完整核验 EFT 构建版本（来源 {}；SPT 要求 {}），请确认版本匹配。本向导不会执行降级补丁。", if game_version.is_empty() { "未知" } else { &game_version }, if required_game_version.is_empty() { "未知" } else { &required_game_version })
                    },
                    "安装完成后自动设为主端，到「概览 / 启动」一键启动；首次进入启动器需要创建档案。",
                ],
            });
            self.plans.lock().await.insert(
                token.clone(),
                InstallPlan { sources, temp: temp.clone(), summary: summary.clone() },
            );
            log("检查完成，请核对安装预览。".to_string());
            Ok(summary)
        }
        .await;
        if outcome.is_err() {
            crate::util::rmrf(&temp).await;
        }
        outcome
    }

    pub async fn install(
        &self,
        token: &str,
        log: impl Fn(String) + Send + Sync,
    ) -> AppResult<Value> {
        let plan = {
            let plans = self.plans.lock().await;
            plans.get(token).cloned()
        };
        let Some(plan) = plan else {
            return Err(AppError::new("预览已过期，请重新检查"));
        };
        {
            let mut installing = self.installing.lock().await;
            if *installing {
                return Err(AppError::new("已有 SPT 安装任务在运行"));
            }
            *installing = true;
        }
        let target = PathBuf::from(
            plan.summary.get("target").and_then(|v| v.as_str()).unwrap_or(""),
        );
        let result = async {
            no_links(&target).await?;
            if target.exists() && !crate::util::dir_is_empty(&target).await {
                return Err(AppError::new("目标目录已变为非空，请重新选择"));
            }
            if let Some(parent) = target.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            let parent = target.parent().unwrap_or(Path::new("."));
            let staging = parent.join(format!(".spt-install-{}", token32()));
            let mut count = 0usize;
            for source in &plan.sources {
                for (rel, size, mtime) in &source.files {
                    let from = source.root.join(rel);
                    let to = staging.join(rel);
                    let meta = tokio::fs::metadata(&from).await?;
                    if meta.len() != *size || filetime_millis(&meta) != *mtime {
                        crate::util::rmrf(&staging).await;
                        return Err(AppError::new(format!("预览后源文件已变化，请重新检查: {rel}")));
                    }
                    if let Some(dir) = to.parent() {
                        tokio::fs::create_dir_all(dir).await?;
                    }
                    tokio::fs::copy(&from, &to).await?;
                    count += 1;
                    if count.is_multiple_of(200) {
                        log(format!("已复制 {count} 个文件"));
                    }
                }
            }
            let detected = detect_project(&staging.to_string_lossy()).await;
            if !detected.has_server_exe || !staging.join("EscapeFromTarkov.exe").exists() {
                crate::util::rmrf(&staging).await;
                return Err(AppError::new("安装后检查失败"));
            }
            no_links(&target).await?;
            if target.exists() {
                let _ = tokio::fs::remove_dir(&target).await;
            }
            tokio::fs::rename(&staging, &target).await?;
            log("文件安装完成。".to_string());
            let mut summary = plan.summary.clone();
            summary["detected"] = serde_json::to_value(detect_project(&target.to_string_lossy()).await)?;
            Ok(summary)
        }
        .await;
        *self.installing.lock().await = false;
        self.plans.lock().await.remove(token);
        crate::util::rmrf(&plan.temp).await;
        result
    }

    pub async fn discard(&self, token: &str) {
        let plan = self.plans.lock().await.remove(token);
        if let Some(plan) = plan {
            crate::util::rmrf(&plan.temp).await;
        }
    }

    fn builtin_releases() -> Vec<SptRelease> {
        RELEASES
            .iter()
            .map(|(version, game, checked, mirror, gh, md5, bytes)| {
                let channel = runtime_channel_for(version, "");
                let series = series_of(version);
                SptRelease {
                    version: (*version).to_string(),
                    name: format!("SPT {version}"),
                    game_version: (*game).to_string(),
                    checked_at: (*checked).to_string(),
                    url: (*mirror).to_string(),
                    fallback_url: (!gh.is_empty()).then(|| (*gh).to_string()),
                    file_name: mirror.rsplit('/').next().unwrap_or("spt.7z").to_string(),
                    md5: Some((*md5).to_string()),
                    sha256: None,
                    bytes: *bytes,
                    source: if mirror.contains("patcher.sp-tushonka.com") {
                        (*mirror).to_string()
                    } else {
                        format!("https://github.com/SP-Tushonka/build/releases/tag/{version}")
                    },
                    notes: String::new(),
                    runtime_channel: channel.clone(),
                    runtimes: runtimes_meta(&channel),
                    origins: vec!["builtin".to_string()],
                    channel: "stable".to_string(),
                    runtime_min: known_runtime_min(&series).to_string(),
                    series,
                    mirrors: Vec::new(),
                }
            })
            .collect()
    }

    pub fn list(&self) -> Value {
        serde_json::to_value(Self::builtin_releases()).unwrap_or_else(|_| json!([]))
    }

    fn releases_cache_path(&self) -> PathBuf {
        self.paths.data_dir.join("spt-releases-cache.json")
    }

    /// 同时拉取官方安装器清单与 GitHub SP-Tushonka/build 发布页，按版本合并（带内存/磁盘缓存与离线回退）。
    /// 每个版本带 origins 标明来自哪些来源，前端按来源筛选。
    pub async fn fetch_releases(&self, net: &Net, force: bool) -> Value {
        let now = chrono::Utc::now().timestamp_millis();
        if !force {
            if let Some((ts, list)) = self.cached_releases.lock().await.clone() {
                if now - ts < RELEASES_CACHE_TTL_MS && !list.is_empty() {
                    let sources = self.cached_sources.lock().await.clone();
                    return json!({ "releases": list, "sources": sources, "source": "cache", "offline": false, "warning": "" });
                }
            }
            if let Some(disk) = read_json_safe(self.releases_cache_path()).await {
                let ts = disk.get("fetchedAt").and_then(|v| v.as_i64()).unwrap_or(0);
                if now - ts < RELEASES_CACHE_TTL_MS {
                    if let Ok(list) = serde_json::from_value::<Vec<SptRelease>>(
                        disk.get("releases").cloned().unwrap_or(Value::Null),
                    ) {
                        // 旧版缓存只有 GitHub 一个来源，没有 origins，直接重新拉取
                        if !list.is_empty() && list.iter().all(|r| !r.origins.is_empty()) {
                            let sources = disk.get("sources").cloned().unwrap_or_else(|| json!({}));
                            *self.cached_releases.lock().await = Some((ts, list.clone()));
                            *self.cached_sources.lock().await = sources.clone();
                            return json!({ "releases": list, "sources": sources, "source": "cache", "offline": false, "warning": "" });
                        }
                    }
                }
            }
        }

        let (official, github) = tokio::join!(net.fetch_json(OFFICIAL_MANIFEST), net.fetch_json(SPT_RELEASES_API));
        let official_list = official.as_ref().map(parse_official_manifest).unwrap_or_default();
        let github_list = github.as_ref().map(parse_github_spt_releases).unwrap_or_default();
        let status = |res: &AppResult<Value>, count: usize| match res {
            Ok(_) => json!({ "ok": count > 0, "count": count, "error": if count == 0 { "列表为空" } else { "" } }),
            Err(err) => json!({ "ok": false, "count": 0, "error": err.error }),
        };
        let sources = json!({
            "official": status(&official, official_list.len()),
            "github": status(&github, github_list.len()),
        });
        let err_of = |key: &str| sources[key]["error"].as_str().unwrap_or("").to_string();
        let official_ok = !official_list.is_empty();
        let github_ok = !github_list.is_empty();
        let merged = merge_releases(official_list, github_list);
        *self.cached_sources.lock().await = sources.clone();
        if !merged.is_empty() {
            *self.cached_releases.lock().await = Some((now, merged.clone()));
            let _ = write_json(
                self.releases_cache_path(),
                &json!({ "fetchedAt": now, "releases": merged, "sources": sources }),
            )
            .await;
            let warning = match (official_ok, github_ok) {
                (true, false) => format!("GitHub 发布页获取失败（{}），只显示官方安装器清单中的版本", err_of("github")),
                (false, true) => format!("官方安装器清单获取失败（{}），只显示 GitHub 发布页的版本", err_of("official")),
                _ => String::new(),
            };
            return json!({ "releases": merged, "sources": sources, "source": "online", "offline": false, "warning": warning });
        }
        let fallback = self.offline_releases().await;
        json!({
            "releases": fallback,
            "sources": sources,
            "source": "fallback",
            "offline": true,
            "warning": format!(
                "无法获取官方版本列表（官方安装器清单：{}；GitHub：{}），已显示缓存/内置版本",
                err_of("official"),
                err_of("github")
            ),
        })
    }

    async fn offline_releases(&self) -> Vec<SptRelease> {
        if let Some((_, list)) = self.cached_releases.lock().await.clone() {
            if !list.is_empty() {
                return list;
            }
        }
        if let Some(disk) = read_json_safe(self.releases_cache_path()).await {
            if let Ok(list) = serde_json::from_value::<Vec<SptRelease>>(
                disk.get("releases").cloned().unwrap_or(Value::Null),
            ) {
                if !list.is_empty() {
                    return list;
                }
            }
        }
        Self::builtin_releases()
    }

    pub(crate) async fn find_release(&self, net: &Net, version: &str) -> AppResult<SptRelease> {
        if let Some((_, list)) = self.cached_releases.lock().await.clone() {
            if let Some(found) = list.into_iter().find(|r| r.version == version) {
                return Ok(found);
            }
        }
        let fetched = self.fetch_releases(net, false).await;
        if let Ok(list) = serde_json::from_value::<Vec<SptRelease>>(
            fetched.get("releases").cloned().unwrap_or(Value::Null),
        ) {
            if let Some(found) = list.into_iter().find(|r| r.version == version) {
                return Ok(found);
            }
        }
        Self::builtin_releases()
            .into_iter()
            .find(|r| r.version == version)
            .ok_or_else(|| AppError::new(format!("未找到官方 SPT 版本：{version}，请先刷新版本列表")))
    }

    /// 核对用户自己下载的包是不是官方的这个版本。只读，不对也不删
    pub(crate) async fn verify_local(&self, net: &Net, version: &str, file: &Path) -> AppResult<()> {
        if !file.is_file() {
            return Err(AppError::new(format!("找不到这个压缩包：{}", file.display())));
        }
        let release = self.find_release(net, version).await?;
        if release.sha256.is_none() && release.md5.is_none() {
            return Err(AppError::new(format!("官方没有公布 SPT {version} 的校验值，核对不了这个包，请改用在线下载")));
        }
        verify_spt_archive(file, &release)
            .await
            .map_err(|_| AppError::new(format!("这个压缩包和官方的 SPT {version} 不一样，可能是别的版本，或者没有下载完整")))
    }

    /// 下载并校验官方 SPT 发布包；已存在且校验通过时复用，支持官方镜像与 GitHub 直链互为回退。
    pub async fn acquire_download(
        &self,
        net: &Net,
        version: &str,
        log: impl Fn(String) + Send + Sync,
    ) -> AppResult<Value> {
        let release = self.find_release(net, version).await?;
        let dir = self.paths.data_dir.join("spt-downloads");
        let dir = normalize_path(&dir);
        tokio::fs::create_dir_all(&dir).await?;
        let file_name = if release.file_name.is_empty() {
            release.url.rsplit('/').next().unwrap_or("spt.7z").to_string()
        } else {
            release.file_name.clone()
        };
        let dest = dir.join(&file_name);
        if path_exists(&dest) {
            log("正在校验已下载的 SPT 发布包…".to_string());
            if verify_spt_archive(&dest, &release).await.is_ok() {
                log(format!("复用校验通过的 SPT {}", release.version));
                return Ok(json!({
                    "path": dest.to_string_lossy(),
                    "reused": true,
                    "release": release,
                }));
            }
            log("已有发布包校验不符，将重新下载。".to_string());
        }
        no_links(&dir).await?;
        let log_ref: &(dyn Fn(String) + Send + Sync) = &log;
        // 主地址 → 备用地址 → 另一来源的镜像，依次尝试（同一文件，校验值相同）
        let mut urls = vec![release.url.clone()];
        for extra in release.fallback_url.iter().chain(release.mirrors.iter()) {
            if !extra.is_empty() && !urls.contains(extra) {
                urls.push(extra.clone());
            }
        }
        let mut saved: Option<PathBuf> = None;
        let mut last_err: Option<AppError> = None;
        for (idx, url) in urls.iter().enumerate() {
            if idx == 0 {
                log(format!("正在下载 SPT {}（不含 EFT 游戏文件）…", release.version));
            } else {
                log(format!("主地址下载失败，自动切换备用下载地址下载 SPT {}…", release.version));
            }
            match net
                .download(DownloadRequest {
                    key: format!("spt-{}", release.version),
                    label: format!("SPT {} 官方发布包", release.version),
                    url: url.clone(),
                    page_url: release.source.clone(),
                    dest_dir: dir.clone(),
                    fallback_name: file_name
                        .trim_end_matches(".7z")
                        .trim_end_matches(".zip")
                        .to_string(),
                    exact_name: Some(file_name.clone()),
                    mode: DownloadMode::ArchiveOrDll,
                    log: Some(log_ref),
                })
                .await
            {
                Ok(path) => {
                    saved = Some(path);
                    break;
                }
                Err(err) => {
                    if err.error.contains("已取消") {
                        return Err(err);
                    }
                    last_err = Some(err);
                }
            }
        }
        let saved = match saved {
            Some(p) => p,
            None => return Err(last_err.unwrap_or_else(|| AppError::new("SPT 发布包下载失败"))),
        };
        log("下载完成，正在校验文件完整性…".to_string());
        if let Err(err) = verify_spt_archive(&saved, &release).await {
            let _ = tokio::fs::remove_file(&saved).await;
            return Err(err);
        }
        log("文件完整性校验通过。".to_string());
        Ok(json!({
            "path": saved.to_string_lossy(),
            "reused": false,
            "release": release,
        }))
    }
}

async fn verify_spt_archive(path: &Path, release: &SptRelease) -> AppResult<()> {
    let size = tokio::fs::metadata(path).await.map(|m| m.len()).unwrap_or(0);
    if release.bytes > 0 && size != release.bytes {
        return Err(AppError::new(format!(
            "SPT 压缩包大小不符（本地 {size} / 官方 {}），已删除，请重试下载",
            release.bytes
        )));
    }
    if let Some(expected_sha256) = release.sha256.as_deref().filter(|s| !s.is_empty()) {
        let actual = sha256_hex_file(path).await.unwrap_or_default();
        if !actual.eq_ignore_ascii_case(expected_sha256) {
            return Err(AppError::new(
                "SPT 压缩包 SHA-256 校验失败，已删除，请重试下载",
            ));
        }
        return Ok(());
    }
    if let Some(expected_md5) = release.md5.as_deref().filter(|s| !s.is_empty()) {
        let actual = md5_base64_file(path).await.unwrap_or_default();
        if actual != expected_md5 {
            return Err(AppError::new(
                "SPT 压缩包 MD5 校验失败，已删除，请重试下载",
            ));
        }
    }
    Ok(())
}

fn runtime_channel_for(version: &str, body: &str) -> String {
    static RT_CH: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)(?:NET Runtime|runtime-desktop-|runtime-aspnetcore-|ASP\.NET)\s*(\d+\.\d+)").unwrap()
    });
    if let Some(cap) = RT_CH.captures(body) {
        return cap[1].to_string();
    }
    if version.starts_with("4.0.") {
        "9.0".to_string()
    } else {
        "10.0".to_string()
    }
}

fn runtimes_meta(channel: &str) -> Vec<Value> {
    let major = channel.split('.').next().unwrap_or(channel);
    vec![
        json!({
            "name": format!(".NET {major} Desktop Runtime"),
            "kind": "desktop",
            "channel": channel,
            "url": format!("https://dotnet.microsoft.com/en-us/download/dotnet/{channel}"),
        }),
        json!({
            "name": format!("ASP.NET Core {major} Runtime"),
            "kind": "aspnetcore",
            "channel": channel,
            "url": format!("https://dotnet.microsoft.com/en-us/download/dotnet/{channel}"),
        }),
    ]
}

pub fn parse_github_spt_releases(raw: &Value) -> Vec<SptRelease> {
    static EFT_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)Requires EFT\s*`?(\d+\.\d+\.\d+\.\d+(?:\.\d+)?)`?").unwrap()
    });
    static MIRROR_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"https://mirror\.sp-tushonka\.com/builds/[^\s)\]"']+\.(?:7z|zip)"#).unwrap()
    });
    static MD5_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)md5/b64:\s*([A-Za-z0-9+/=]{20,28})").unwrap()
    });

    let Some(items) = raw.as_array() else { return Vec::new() };
    let mut out = Vec::new();
    for item in items {
        if item.get("draft").and_then(|v| v.as_bool()) == Some(true) {
            continue;
        }
        let tag = item.get("tag_name").and_then(|v| v.as_str()).unwrap_or("").trim();
        if tag.is_empty() {
            continue;
        }
        let version = tag.trim_start_matches(['v', 'V']).to_string();
        let body = item.get("body").and_then(|v| v.as_str()).unwrap_or("");
        let assets = item.get("assets").and_then(|v| v.as_array());
        let asset = assets.and_then(|list| {
            list.iter().find(|a| {
                let n = a.get("name").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
                (n.ends_with(".7z") || n.ends_with(".zip")) && !n.contains("linux")
            })
        });
        let mirror_url = MIRROR_RE.find(body).map(|m| m.as_str().to_string());
        let gh_url = asset
            .and_then(|a| a.get("browser_download_url"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let (url, fallback_url) = match (mirror_url, gh_url) {
            (Some(m), Some(g)) => (m, Some(g)),
            (Some(m), None) => (m, None),
            (None, Some(g)) => (g, None),
            (None, None) => continue,
        };
        let file_name = asset
            .and_then(|a| a.get("name"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| url.rsplit('/').next().unwrap_or("spt.7z").to_string());
        let bytes = asset.and_then(|a| a.get("size")).and_then(|v| v.as_u64()).unwrap_or(0);
        let sha256 = asset
            .and_then(|a| a.get("digest"))
            .and_then(|v| v.as_str())
            .and_then(|d| d.strip_prefix("sha256:"))
            .map(|s| s.to_string());
        let md5 = MD5_RE.captures(body).map(|c| c[1].to_string());
        let game_version = EFT_RE
            .captures(body)
            .map(|c| c[1].to_string())
            .unwrap_or_default();
        let published = item
            .get("published_at")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .chars()
            .take(10)
            .collect::<String>();
        let channel = runtime_channel_for(&version, body);
        let source = item
            .get("html_url")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("https://github.com/SP-Tushonka/build/releases/tag/{tag}"));
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("SPT {version}"));
        static RT_MIN_RE: Lazy<Regex> =
            Lazy::new(|| Regex::new(r"(?i)NET Runtime\s*(\d+\.\d+\.\d+)").unwrap());
        let prerelease = item.get("prerelease").and_then(|v| v.as_bool()) == Some(true);
        let series = series_of(&version);
        out.push(SptRelease {
            name,
            game_version,
            checked_at: published,
            url,
            fallback_url,
            file_name,
            md5,
            sha256,
            bytes,
            source,
            notes: body.chars().take(4000).collect(),
            runtime_channel: channel.clone(),
            runtimes: runtimes_meta(&channel),
            origins: vec!["github".to_string()],
            channel: if prerelease || is_test_tag(tag) { "test" } else { "stable" }.to_string(),
            runtime_min: RT_MIN_RE.captures(body).map(|c| c[1].to_string()).unwrap_or_default(),
            series,
            mirrors: Vec::new(),
            version,
        });
    }
    out
}

/// 解析官方安装器的版本清单（patcher.sp-tushonka.com/release.json）。
/// 只取 SPT_Runtime / SPT 结构的系列：3.x 旧版（Legacy）的服务端在游戏根目录，本管理器的安装与模组管理不支持。
pub fn parse_official_manifest(raw: &Value) -> Vec<SptRelease> {
    static FILE_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)^SPT-(\d+\.\d+\.\d+)-(\d+)-[0-9a-z]+\.(?:7z|zip)$").unwrap()
    });
    static HASH_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9+/=]{20,28}$").unwrap());
    let Some(items) = raw.get("Releases").and_then(|v| v.as_array()) else { return Vec::new() };
    let mut out = Vec::new();
    for item in items {
        if item.get("Legacy").and_then(|v| v.as_bool()) == Some(true) {
            continue;
        }
        let folder = item.get("RuntimeFolderName").and_then(|v| v.as_str()).unwrap_or("");
        if folder.is_empty() {
            continue;
        }
        let mirrors: Vec<&Value> = item
            .get("Mirrors")
            .and_then(|v| v.as_array())
            .map(|list| {
                list.iter()
                    .filter(|m| m.get("DownloadUrl").and_then(|u| u.as_str()).is_some_and(|u| u.starts_with("https://")))
                    .collect()
            })
            .unwrap_or_default();
        let urls: Vec<String> = mirrors
            .iter()
            .filter_map(|m| m.get("DownloadUrl").and_then(|u| u.as_str()).map(|s| s.to_string()))
            .collect();
        let Some(first) = urls.first().cloned() else { continue };
        let file_name = first.rsplit('/').next().unwrap_or("spt.7z").to_string();
        let Some(caps) = FILE_RE.captures(&file_name) else { continue };
        let version = caps[1].to_string();
        let game_build = item
            .get("ClientVersion")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| caps[2].to_string());
        let md5 = mirrors
            .iter()
            .filter_map(|m| m.get("Hash").and_then(|h| h.as_str()))
            .find(|h| HASH_RE.is_match(h))
            .map(|s| s.to_string());
        let runtimes = item.get("RequiredRuntimes").and_then(|v| v.as_array());
        let runtime_min = runtimes
            .and_then(|list| {
                list.iter()
                    .find(|r| r.get("Identifier").and_then(|v| v.as_str()) == Some("Microsoft.WindowsDesktop.App"))
                    .or_else(|| list.first())
            })
            .and_then(|r| r.get("MinimumVersion"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let channel = match runtime_min.split('.').collect::<Vec<_>>().as_slice() {
            [major, minor, ..] if !major.is_empty() => format!("{major}.{minor}"),
            _ => runtime_channel_for(&version, ""),
        };
        let series = item
            .get("SPTVersion")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| series_of(&version));
        out.push(SptRelease {
            name: format!("SPT {version}"),
            // 清单只给客户端构建号（如 40743），完整版本号以 GitHub 发布说明为准
            game_version: game_build,
            checked_at: String::new(),
            url: first.clone(),
            fallback_url: urls.get(1).cloned(),
            file_name,
            md5,
            sha256: None,
            bytes: 0,
            // 浏览器下载时直接打开发布包地址
            source: first,
            notes: String::new(),
            runtimes: runtimes_meta(&channel),
            runtime_channel: channel,
            origins: vec!["official".to_string()],
            channel: "stable".to_string(),
            series,
            runtime_min,
            mirrors: urls.into_iter().skip(2).collect(),
            version,
        });
    }
    out
}

/// 按版本合并两个来源：同一版本以 GitHub 的记录为主（有发布说明、SHA-256 与完整 EFT 版本号），
/// 补上官方清单的运行库最低版本与镜像地址；只在官方清单里的版本（如 4.0.14）直接加入。按版本号从新到旧排序。
pub fn merge_releases(official: Vec<SptRelease>, github: Vec<SptRelease>) -> Vec<SptRelease> {
    let mut out = github;
    for o in official {
        if let Some(existing) = out.iter_mut().find(|r| r.version == o.version) {
            if !existing.origins.iter().any(|x| x == "official") {
                existing.origins.insert(0, "official".to_string());
            }
            if !o.runtime_min.is_empty() {
                existing.runtime_min = o.runtime_min.clone();
                existing.runtime_channel = o.runtime_channel.clone();
                existing.runtimes = o.runtimes.clone();
            }
            if existing.md5.is_none() {
                existing.md5 = o.md5.clone();
            }
            if existing.series.is_empty() {
                existing.series = o.series.clone();
            }
            for url in std::iter::once(o.url.clone()).chain(o.fallback_url.clone()).chain(o.mirrors.clone()) {
                if url != existing.url
                    && existing.fallback_url.as_deref() != Some(url.as_str())
                    && !existing.mirrors.contains(&url)
                {
                    existing.mirrors.push(url);
                }
            }
        } else {
            out.push(o);
        }
    }
    out.sort_by(|a, b| match (crate::compat::norm_ver(&a.version), crate::compat::norm_ver(&b.version)) {
        (Some(va), Some(vb)) => crate::compat::cmp_ver(vb, va).cmp(&0),
        _ => std::cmp::Ordering::Equal,
    });
    out
}

pub(crate) async fn find_root<F>(root: &Path, marker: F) -> AppResult<PathBuf>
where
    F: Fn(&Path) -> bool,
{
    let mut at = root.to_path_buf();
    for _ in 0..6 {
        if marker(&at) {
            return Ok(at);
        }
        let Ok(mut entries) = tokio::fs::read_dir(&at).await else { break };
        let mut dirs = Vec::new();
        while let Ok(Some(entry)) = entries.next_entry().await {
            if entry.file_type().await.map(|t| t.is_dir()).unwrap_or(false) {
                dirs.push(entry.path());
            }
        }
        if dirs.len() != 1 {
            break;
        }
        at = dirs.remove(0);
    }
    Err(AppError::new("无法识别目录结构，请选择包含游戏或 SPT 文件的根目录"))
}

/// SPT 发布包的服务端目录：只要求 `SPT.Server.exe`（5.0 测试包可能不带启动器 SPT.Launcher.exe）。
async fn spt_base(root: &Path) -> Option<String> {
    crate::detect::server_exe_base(root).map(str::to_string)
}

/// 列出来源目录下的全部文件。来源里的交接点/符号链接（例如用软连接模式创建的
/// Headless 实例共享的 EscapeFromTarkov_Data）会被跟随，安装结果是完整的实体副本。
async fn files_under(root: &Path) -> AppResult<Vec<(String, u64, f64)>> {
    const MAX_DEPTH: u32 = 48;
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0u32)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > MAX_DEPTH {
            return Err(AppError::new(format!("来源目录层级过深或链接成环: {}", dir.display())));
        }
        let Ok(mut entries) = tokio::fs::read_dir(&dir).await else { continue };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let Some(kind) = crate::util::entry_type(&entry).await else {
                return Err(AppError::new(format!(
                    "来源中有断开的链接，请修复或删除后重试: {}",
                    entry.path().display()
                )));
            };
            if kind.is_dir() {
                stack.push((entry.path(), depth + 1));
            } else if kind.is_file() {
                let meta = tokio::fs::metadata(entry.path()).await?;
                out.push((
                    crate::util::relative_string(root, &entry.path()),
                    meta.len(),
                    filetime_millis(&meta),
                ));
            }
        }
    }
    Ok(out)
}

fn filetime_millis(meta: &std::fs::Metadata) -> f64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(-1.0)
}

pub(crate) fn free_space(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut ancestor = normalize_path(path);
    while !ancestor.exists() {
        ancestor = ancestor.parent()?.to_path_buf();
    }
    let wide: Vec<u16> = ancestor
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free = 0u64;
    unsafe {
        GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free), None, None).ok()?;
    }
    Some(free)
}

/// 目录里游戏的 EFT 版本，读不出来时为空
pub(crate) fn game_version(root: &Path) -> String {
    pe_versions(&root.join("EscapeFromTarkov.exe")).map(|(file, product)| eft_version(file, product)).unwrap_or_default()
}

/// 游戏版本 `have` 合不合 `need` 的要求，看不出来时为 None。官方清单只写构建号（如 40743）
pub(crate) fn game_fits(need: &str, have: &str) -> Option<bool> {
    if !need.is_empty() && !need.contains('.') {
        return have.rsplit('.').next().filter(|b| !b.is_empty()).map(|build| build == need);
    }
    eft_version_matches(need, have)
}

/// `base`（SPT_Runtime 或 SPT）里的服务端要求哪个 EFT 版本
pub(crate) async fn required_game(base: &Path) -> String {
    let core = read_json_safe(base.join("SPT_Data").join("configs").join("core.json")).await.unwrap_or_default();
    core.get("compatibleTarkovVersion").and_then(Value::as_str).unwrap_or("").trim().to_string()
}

/// EFT 的 FileVersion 末段是构建号，ProductVersion 末段是修订号。
/// 只有前三段一致且有独立的产品版本时，才能还原五段版本号。
fn eft_version(file: [u32; 4], product: [u32; 4]) -> String {
    let [major, minor, patch, build] = file;
    if file[..3] == product[..3] && product != file {
        format!("{major}.{minor}.{patch}.{}.{build}", product[3])
    } else {
        format!("{major}.{minor}.{patch}.{build}")
    }
}

/// SPT 的 core.json 有四段和五段两种写法。前三段和构建号必须相同，
/// 两边都有修订号时也必须相同。无法解析时保留“未核验”状态。
fn eft_version_matches(required: &str, actual: &str) -> Option<bool> {
    static EFT: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"^([0-9]+\.[0-9]+\.[0-9]+)(?:\.([0-9]+))?\.([0-9]+)$").unwrap()
    });
    let required = EFT.captures(required)?;
    let actual = EFT.captures(actual)?;
    let revision_matches = match (required.get(2), actual.get(2)) {
        (Some(a), Some(b)) => a.as_str() == b.as_str(),
        _ => true,
    };
    Some(required[1] == actual[1] && required[3] == actual[3] && revision_matches)
}

/// SPT.Server.exe 仍按原始四段 FileVersion 识别。
pub fn file_version(path: &Path) -> AppResult<String> {
    let ([major, minor, patch, build], _) = pe_versions(path)?;
    Ok(format!("{major}.{minor}.{patch}.{build}"))
}

fn pe_versions(path: &Path) -> AppResult<([u32; 4], [u32; 4])> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
    };
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(wide.as_ptr()), None) };
    if size == 0 {
        return Err(AppError::new("无法读取文件版本信息"));
    }
    let mut buffer = vec![0u8; size as usize];
    unsafe {
        GetFileVersionInfoW(PCWSTR(wide.as_ptr()), 0, size, buffer.as_mut_ptr() as *mut core::ffi::c_void)
            .map_err(|e| AppError::new(e.to_string()))?;
    }
    let sub: Vec<u16> = "\\\0".encode_utf16().collect();
    let mut pointer: *mut core::ffi::c_void = std::ptr::null_mut();
    let mut length = 0u32;
    unsafe {
        VerQueryValueW(
            buffer.as_ptr() as *const core::ffi::c_void,
            PCWSTR(sub.as_ptr()),
            &mut pointer,
            &mut length,
        )
        .ok()
        .map_err(|e| AppError::new(e.to_string()))?;
    }
    if pointer.is_null() || (length as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>() {
        return Err(AppError::new("无法读取文件版本信息"));
    }
    let fixed = unsafe { pointer.cast::<VS_FIXEDFILEINFO>().read_unaligned() };
    let parts = |ms: u32, ls: u32| [ms >> 16, ms & 0xffff, ls >> 16, ls & 0xffff];
    Ok((
        parts(fixed.dwFileVersionMS, fixed.dwFileVersionLS),
        parts(fixed.dwProductVersionMS, fixed.dwProductVersionLS),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eft_matches_short_and_full_versions_across_spt_series() {
        for (file, product, full, short) in [
            ([0, 16, 9, 40087], [0, 16, 9, 0], "0.16.9.0.40087", "0.16.9.40087"),
            ([0, 16, 9, 40743], [0, 16, 9, 5], "0.16.9.5.40743", "0.16.9.40743"),
            ([1, 3, 5, 48982], [1, 3, 5, 1], "1.3.5.1.48982", "1.3.5.48982"),
        ] {
            assert_eq!(eft_version(file, product), full);
            assert_eq!(eft_version(file, file), short);
            assert_eq!(eft_version(file, [0; 4]), short);
            for required in [short, full] {
                for actual in [short, full] {
                    assert_eq!(eft_version_matches(required, actual), Some(true));
                }
            }
        }
    }

    #[test]
    fn eft_rejects_conflicting_versions_and_leaves_unknowns_unverified() {
        let actual = "1.3.5.1.48982";
        for required in ["1.3.5.48981", "1.3.5.1.48983", "1.3.4.48982", "1.3.5.2.48982"] {
            assert_eq!(eft_version_matches(required, actual), Some(false));
        }
        for invalid in ["", "48982", "1.3.5", "1.3.5..48982", "1.3.5.x.48982", "1.3.5.1.2.48982"] {
            assert_eq!(eft_version_matches(invalid, actual), None);
            assert_eq!(eft_version_matches(actual, invalid), None);
        }
    }

    #[tokio::test]
    async fn preview_game_and_spt_archives_inside_temp_root() {
        let root = std::env::temp_dir().join(format!("spt-preview-{}", token32()));
        let app = root.join("manager");
        let paths = Paths::new(app.clone(), app.join("data"));
        paths.ensure().await;
        let game = root.join("game.zip");
        let spt = root.join("spt.zip");
        let pack = |path: &Path, names: &[&str]| {
            let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
            for name in names {
                zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            }
            zip.finish().unwrap();
        };
        pack(&game, &["EscapeFromTarkov.exe", "EscapeFromTarkov_Data/globalgamemanagers"]);
        pack(&spt, &[
            "SPT_Runtime/SPT.Server.exe",
            "SPT_Runtime/SPT.Launcher.exe",
            "BepInEx/plugins/sptushonka/SPTushonka.Custom.dll",
        ]);
        let installer = Installer::new(&paths);
        let target = root.join("target");
        // 占位 EXE 没有版本资源，自动安装应停止，本地仍可手动预览。
        let error = installer.prepare(
            &game.to_string_lossy(), &target.to_string_lossy(), &spt.to_string_lossy(),
            true, |_| {},
        ).await.unwrap_err();
        assert!(error.error.contains("无法核验 EFT 构建版本"));
        let preview = installer.prepare(
            &game.to_string_lossy(), &target.to_string_lossy(), &spt.to_string_lossy(),
            false, |_| {},
        ).await.unwrap();
        assert_eq!(preview["versionVerified"], false);
        let plans = installer.plans.lock().await;
        let plan = &plans[preview["token"].as_str().unwrap()];
        assert_eq!(plan.temp.parent(), Some(paths.temp_root.as_path()));
        assert_eq!(plan.sources[0].root, plan.temp.join("0"));
        assert_eq!(plan.sources[1].root, plan.temp.join("1"));
        assert!(crate::archive::tar_extract(&paths, &game, &target).await.is_err());
        assert!(!target.exists());
        crate::util::rmrf(&root).await;
    }

    #[tokio::test]
    async fn spt_base_only_needs_server_exe() {
        let root = std::env::temp_dir().join(format!("spt-base-{}", token32()));
        let touch = |rel: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        };
        // 只有启动器、没有服务端：不算 SPT 发布包
        touch("SPT/SPT.Launcher.exe");
        assert_eq!(spt_base(&root).await, None);
        // 5.0 测试包：只有服务端、没有启动器
        touch("SPT_Runtime/SPT.Server.exe");
        assert_eq!(spt_base(&root).await.as_deref(), Some("SPT_Runtime"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parse_github_spt_release_body_and_assets() {
        let raw = json!([{
            "draft": false,
            "tag_name": "4.1.6",
            "name": "SPT 4.1.6 (40743)",
            "published_at": "2026-09-18T15:45:30Z",
            "html_url": "https://github.com/SP-Tushonka/build/releases/tag/4.1.6",
            "body": "#### Requires EFT `0.16.9.5.40743`\n[NET Runtime 10.0.9](https://dotnet.microsoft.com/x)\n## Direct Download\nhttps://mirror.sp-tushonka.com/builds/SPT-4.1.6-40743-731d7a2.7z\nmd5/b64:  V0CKc6gSXCehdd5VQwsK3g==",
            "assets": [{
                "name": "SPT-4.1.6-40743-731d7a2.7z",
                "size": 154768026,
                "digest": "sha256:a0713f6e5f3dbaf5c1cad16c550f28ec9241a8353262d900cea1ca2261adbc3c",
                "browser_download_url": "https://github.com/SP-Tushonka/build/releases/download/4.1.6/SPT-4.1.6-40743-731d7a2.7z"
            }]
        }]);
        let parsed = parse_github_spt_releases(&raw);
        assert_eq!(parsed.len(), 1);
        let r = &parsed[0];
        assert_eq!(r.version, "4.1.6");
        assert_eq!(r.game_version, "0.16.9.5.40743");
        assert_eq!(r.checked_at, "2026-09-18");
        assert_eq!(r.url, "https://mirror.sp-tushonka.com/builds/SPT-4.1.6-40743-731d7a2.7z");
        assert_eq!(r.fallback_url.as_deref(), Some("https://github.com/SP-Tushonka/build/releases/download/4.1.6/SPT-4.1.6-40743-731d7a2.7z"));
        assert_eq!(r.md5.as_deref(), Some("V0CKc6gSXCehdd5VQwsK3g=="));
        assert_eq!(r.sha256.as_deref(), Some("a0713f6e5f3dbaf5c1cad16c550f28ec9241a8353262d900cea1ca2261adbc3c"));
        assert_eq!(r.runtime_channel, "10.0");
        assert_eq!(r.origins, vec!["github".to_string()]);
        assert_eq!(r.channel, "stable");
        assert_eq!(r.series, "4.1");
        assert_eq!(r.runtime_min, "10.0.9");
    }

    /// 摘自 patcher.sp-tushonka.com/release.json（2026-12-01），3.11 为旧版
    fn sample_manifest() -> Value {
        json!({ "Releases": [
            { "SPTVersion": "4.1", "ClientVersion": "40743", "RuntimeFolderName": "SPT_Runtime", "LinuxCompatible": true,
              "RequiredRuntimes": [
                { "DisplayName": ".Net 10 Desktop Runtime", "Identifier": "Microsoft.WindowsDesktop.App", "MinimumVersion": "10.0.9" },
                { "DisplayName": "ASP.Net Core 10 Runtime", "Identifier": "Microsoft.AspNetCore.App", "MinimumVersion": "10.0.9" } ],
              "Mirrors": [
                { "Name": "Main", "DownloadUrl": "https://patcher.sp-tushonka.com/releases/SPT-4.1.6-40743-731d7a2.7z", "Hash": "V0CKc6gSXCehdd5VQwsK3g==" },
                { "Name": "Mirror", "DownloadUrl": "https://mirror.sp-tushonka.com/releases/SPT-4.1.6-40743-731d7a2.7z", "Hash": "V0CKc6gSXCehdd5VQwsK3g==" } ] },
            { "SPTVersion": "4.0", "ClientVersion": "40087", "RuntimeFolderName": "SPT", "Legacy": false,
              "RequiredRuntimes": [ { "Identifier": "Microsoft.WindowsDesktop.App", "MinimumVersion": "9.0.10" } ],
              "Mirrors": [ { "Name": "Main", "DownloadUrl": "https://patcher.sp-tushonka.com/releases/SPT-4.0.14-40087-a675d34.7z", "Hash": "MPsdISInNCJE1/T/LZJyYA==" } ] },
            { "SPTVersion": "3.11", "ClientVersion": "35392", "RuntimeFolderName": "", "Legacy": true,
              "RequiredRuntimes": [ { "Identifier": "Microsoft.NETCore.App", "MinimumVersion": "8.0.0" } ],
              "Mirrors": [ { "Name": "Main", "DownloadUrl": "https://patcher.sp-tushonka.com/releases/SPT-3.11.5-35392-9887e9d.7z", "Hash": "k/RiSk0yjWbBwE4x4bvyow==" } ] }
        ] })
    }

    #[test]
    fn parse_official_manifest_skips_legacy_and_reads_runtimes() {
        let list = parse_official_manifest(&sample_manifest());
        assert_eq!(list.iter().map(|r| r.version.as_str()).collect::<Vec<_>>(), vec!["4.1.6", "4.0.14"]);
        let r41 = &list[0];
        assert_eq!(r41.game_version, "40743");
        assert_eq!(r41.series, "4.1");
        assert_eq!(r41.runtime_min, "10.0.9");
        assert_eq!(r41.runtime_channel, "10.0");
        assert_eq!(r41.md5.as_deref(), Some("V0CKc6gSXCehdd5VQwsK3g=="));
        assert_eq!(r41.fallback_url.as_deref(), Some("https://mirror.sp-tushonka.com/releases/SPT-4.1.6-40743-731d7a2.7z"));
        let r40 = &list[1];
        assert_eq!(r40.runtime_channel, "9.0");
        assert_eq!(r40.runtime_min, "9.0.10");
        assert_eq!(r40.origins, vec!["official".to_string()]);
    }

    #[test]
    fn merge_keeps_github_details_and_adds_official_only_series() {
        let github = parse_github_spt_releases(&json!([{
            "draft": false, "prerelease": false, "tag_name": "4.1.6", "published_at": "2026-09-18T15:45:30Z",
            "body": "#### Requires EFT `0.16.9.5.40743`\nhttps://mirror.sp-tushonka.com/builds/SPT-4.1.6-40743-731d7a2.7z",
            "assets": [{ "name": "SPT-4.1.6-40743-731d7a2.7z", "size": 154768026,
                "browser_download_url": "https://github.com/SP-Tushonka/build/releases/download/4.1.6/SPT-4.1.6-40743-731d7a2.7z" }]
        }, {
            "draft": false, "prerelease": true, "tag_name": "5.0.0-BE1", "published_at": "2026-11-30T00:00:00Z", "body": "",
            "assets": [{ "name": "SPT-5.0.0-BE1.7z", "size": 1,
                "browser_download_url": "https://github.com/SP-Tushonka/build/releases/download/5.0.0-BE1/SPT-5.0.0-BE1.7z" }]
        }]));
        let merged = merge_releases(parse_official_manifest(&sample_manifest()), github);
        let versions: Vec<&str> = merged.iter().map(|r| r.version.as_str()).collect();
        assert_eq!(versions, vec!["5.0.0-BE1", "4.1.6", "4.0.14"]);
        assert_eq!(merged[0].channel, "test");
        let r41 = &merged[1];
        assert_eq!(r41.origins, vec!["official".to_string(), "github".to_string()]);
        assert_eq!(r41.game_version, "0.16.9.5.40743");
        assert_eq!(r41.runtime_min, "10.0.9");
        assert_eq!(r41.mirrors.len(), 2);
        assert_eq!(merged[2].origins, vec!["official".to_string()]);
    }
}
