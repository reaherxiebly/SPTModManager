//! Forge 安装编排与本地状态汇总。

use crate::archive::{
    analysis_summary, extract_and_analyze, install_to_each, installed_status, root_parts_of, same_side,
    Analysis, SidesOutcome, StatusKeys,
};
use crate::compat::{compat_fits, compat_label, compat_level, parse_spt_range, project_family, Compat, CompatLevel};
use crate::config::{list_projects, Config, Project};
use crate::conflicts::{OnConflict, Scan};
use crate::detect::detect_project;
use crate::download::{DownloadMode, DownloadRequest};
use crate::error::{AppError, AppResult};
use crate::forge::Forge;
use crate::library::{link_of, record_of, Library};
use crate::links::UNKNOWN_VERSION;
use crate::mods::read_manifests;
use crate::paths::Paths;
use crate::updates::{best_for, Release};
use crate::util::rmrf;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Forge 版本下载任务键（前端据此显示进度、取消与重试）。
pub fn forge_task_key(id: &str, version: &str) -> String {
    format!("forge-{id}-{version}")
}

/// 用共享下载引擎下载 Forge 版本（重试、续传、代理、格式校验）。
pub async fn download_forge_version(
    forge: &Forge,
    dest_dir: &Path,
    id: &str,
    version: &str,
    found: &Value,
) -> AppResult<PathBuf> {
    let link = found
        .get("link")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| AppError::new("该版本没有可用下载地址"))?;
    let name = forge.mod_name(id).await;
    let label = match &name {
        Some(name) => format!("{name} v{version}"),
        None => format!("Forge 模组 #{id} v{version}"),
    };
    let fallback = match &name {
        Some(name) => format!("{name}-{version}"),
        None => forge_task_key(id, version),
    };
    forge
        .net()
        .download(DownloadRequest {
            key: forge_task_key(id, version),
            label,
            url: link.to_string(),
            page_url: link.to_string(),
            dest_dir: dest_dir.to_path_buf(),
            fallback_name: fallback,
            exact_name: None,
            mode: DownloadMode::ArchiveOrDll,
            log: None,
        })
        .await
}

/// 从压缩包列表安装时要记进清单的来源。只认下载记录；
/// 界面传来的 `{id, name}` 可能只是按名称匹配到的，编号与记录一致时才借用它的名称。
pub fn archive_source(downloads: &[Value], archive: &str, hint: Option<&Value>) -> Value {
    let text = |field: &str| {
        record_of(downloads, archive).and_then(|r| r.get(field)).and_then(Value::as_str).filter(|s| !s.is_empty())
    };
    if let Some(link) = record_of(downloads, archive).and_then(link_of).filter(|l| l.id.forge_id().is_none()) {
        return link.fields();
    }
    let (Some(id), Some(version)) = (text("id"), text("version")) else { return json!({}) };
    let mut out = json!({ "forgeId": id, "forgeVersion": version });
    let same = hint.and_then(|h| h.get("id")).is_some_and(|v| v.as_str() == Some(id) || matches!(v, Value::Number(n) if n.to_string() == id));
    if let Some(name) = hint.filter(|_| same).and_then(|h| h.get("name")).and_then(Value::as_str) {
        out["forgeName"] = json!(name);
    }
    out
}

/// 从 Forge 或 GitHub 下载好的文件，连同它的来源。
pub struct Fetched<'a> {
    pub file: &'a Path,
    pub reused: bool,
    pub version: &'a str,
    /// 来源上写明的适配版本
    pub compat: Option<Compat>,
    /// 包里自己写了适配版本时，以包里的为准
    pub prefer_own_compat: bool,
    /// 写进分析缓存的来源，压缩包列表据此显示
    pub cache: Value,
    /// 写进安装清单的来源
    pub extra: Value,
}

/// 已经下载、解压和分析好，还没有安装的模组。用完要调用 [`Package::cleanup`]。
pub struct Package {
    version: String,
    file_name: String,
    reused: bool,
    analysis: Analysis,
    tmp_dir: PathBuf,
    /// 写进安装清单的来源
    extra: Value,
    /// 跨系列、需要用户确认才能装的端
    mismatches: Vec<String>,
}

impl Package {
    /// 分析下载好的文件，记下来源，不改动游戏目录。
    /// `targets` 为（端，只装哪一侧）；`check` 检查包里的内容，不通过就不能安装。
    pub async fn prepare(
        paths: &Paths,
        config: &Config,
        library: &Library,
        fetched: Fetched<'_>,
        targets: &[(Project, Option<&str>)],
        force: bool,
        check: &(dyn Fn(&Analysis) -> AppResult<()> + Send + Sync),
    ) -> AppResult<Self> {
        let file_name = fetched.file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let (_, tmp_dir, mut analysis) = extract_and_analyze(paths, fetched.file, &file_name).await?;
        if fetched.compat.is_some() && !(fetched.prefer_own_compat && analysis.compat.is_some()) {
            analysis.compat = fetched.compat;
        }
        let mut cache = std::collections::HashMap::new();
        let root_parts = root_parts_of(&analysis).await;
        let installed = installed_status(
            config,
            &analysis.server_keys,
            &analysis.client_keys,
            &analysis.patcher_keys,
            &[],
            &root_parts,
            &mut cache,
        )
        .await;
        let mut summary = analysis_summary(&analysis);
        let root_keys: Vec<String> = installed
            .as_object()
            .map(|states| {
                states
                    .values()
                    .filter_map(|st| st.get("root").and_then(|r| r.as_object()))
                    .flat_map(|r| r.keys().cloned())
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default();
        summary["rootKeys"] = json!(root_keys);
        let mut record = json!({ "name": file_name, "analysis": summary, "installed": installed });
        if let (Some(record), Some(source)) = (record.as_object_mut(), fetched.cache.as_object()) {
            record.extend(source.clone());
        }
        if record.pointer("/forge/name") == Some(&Value::Null) {
            record["forge"]["name"] = json!(analysis.name);
        }
        let _ = library.analysis(fetched.file, Some(record)).await;
        if let Err(err) = check(&analysis) {
            rmrf(&tmp_dir).await;
            return Err(err);
        }

        let mut mismatches: Vec<String> = Vec::new();
        if !force {
            if let Some(compat) = analysis.compat.as_ref() {
                for (project, _) in targets {
                    let detected = detect_project(&project.path).await;
                    let family = project_family(&detected.spt_version);
                    // 同系列视为可用，只拦截跨系列
                    if compat_level(Some(compat), family.as_ref()) == Some(CompatLevel::Other) {
                        mismatches.push(project.id.clone());
                    }
                }
            }
        }
        Ok(Self {
            version: fetched.version.to_string(),
            file_name,
            reused: fetched.reused,
            analysis,
            tmp_dir,
            extra: fetched.extra,
            mismatches,
        })
    }

    pub async fn cleanup(&self) {
        rmrf(&self.tmp_dir).await;
    }

    /// 与目标端不是同一系列时，返回给界面确认用的结果
    pub fn mismatch(&self) -> Option<Value> {
        (!self.mismatches.is_empty()).then(|| {
            json!({
                "ok": false,
                "compatMismatch": true,
                "file": self.file_name,
                "modCompat": compat_label(self.analysis.compat.as_ref()),
                "targets": self.mismatches,
                "version": self.version,
            })
        })
    }

    /// 检查装到各端会覆盖其他模组的哪些文件
    pub async fn scan(&self, scan: &mut Scan, paths: &Paths, targets: &[(Project, Option<&str>)]) {
        scan.add(paths, &self.analysis, targets, &self.analysis.name, &self.file_name, &self.extra).await;
    }

    /// 需要用户决定怎么处理冲突时的结果。还没有写入任何文件
    pub fn conflicts(&self, groups: Vec<Value>) -> Value {
        json!({ "ok": false, "conflicts": groups, "file": self.file_name, "version": self.version })
    }

    /// 安装到各端；跨系列时停下来问用户。`more` 是另外要写进清单的字段。
    pub async fn install(
        &self,
        paths: &Paths,
        targets: &[(Project, Option<&str>)],
        more: &Value,
        on_conflict: Option<OnConflict>,
    ) -> AppResult<Value> {
        if let Some(mismatch) = self.mismatch() {
            return Ok(mismatch);
        }
        let analysis = &self.analysis;
        let mut extra = self.extra.clone();
        if let (Some(extra), Some(more)) = (extra.as_object_mut(), more.as_object()) {
            extra.extend(more.clone());
        }
        let outcome =
            install_to_each(paths, analysis, targets, &analysis.name, &self.file_name, &extra, on_conflict).await;
        let report = match outcome {
            SidesOutcome::Conflicts(groups) => return Ok(self.conflicts(groups)),
            SidesOutcome::Done(report) => report,
        };
        if let Some(error) = report.error {
            return Err(AppError::new(error));
        }
        Ok(json!({
            "ok": true,
            "reused": self.reused,
            "file": self.file_name,
            "version": self.version,
            "modName": analysis.name,
            "compat": if analysis.compat.is_some() { compat_label(analysis.compat.as_ref()) } else { String::new() },
            "serverKeys": analysis.server_keys,
            "clientKeys": analysis.client_keys,
            "installed": report.rows,
        }))
    }
}

/// 下载（或复用本地包）并安装指定 Forge 版本到各目标端。
/// `on_conflict` 为 `None` 时，会覆盖其他模组的文件就先返回冲突列表，不安装。
#[allow(clippy::too_many_arguments)]
pub async fn perform_forge_install(
    paths: &Paths,
    config: &Config,
    forge: &Arc<Forge>,
    library: &Library,
    id: &str,
    version: &str,
    targets: &[Project],
    force: bool,
    extra: &Value,
    on_conflict: Option<OnConflict>,
) -> AppResult<Value> {
    let targets = same_side(targets, None);
    perform_forge_install_each(paths, config, forge, library, id, version, &targets, force, extra, on_conflict).await
}

/// 同上，`targets` 为（端，只装哪一侧）。
#[allow(clippy::too_many_arguments)]
pub async fn perform_forge_install_each(
    paths: &Paths,
    config: &Config,
    forge: &Arc<Forge>,
    library: &Library,
    id: &str,
    version: &str,
    targets: &[(Project, Option<&str>)],
    force: bool,
    extra: &Value,
    on_conflict: Option<OnConflict>,
) -> AppResult<Value> {
    let package = prepare_forge(paths, config, forge, library, id, version, targets, force, extra).await?;
    let outcome = package.install(paths, targets, &json!({}), on_conflict).await;
    package.cleanup().await;
    outcome
}

/// 下载（或复用本地包）、解压并分析指定 Forge 版本，不改动游戏目录。
#[allow(clippy::too_many_arguments)]
pub async fn prepare_forge(
    paths: &Paths,
    config: &Config,
    forge: &Arc<Forge>,
    library: &Library,
    id: &str,
    version: &str,
    targets: &[(Project, Option<&str>)],
    force: bool,
    extra: &Value,
) -> AppResult<Package> {
    let versions = forge.versions(id).await?;
    let found = versions
        .iter()
        .find(|v| v.get("version").and_then(|x| x.as_str()) == Some(version))
        .cloned()
        .ok_or_else(|| AppError::new(format!("未找到该版本: {version}")))?;

    let dl_dir = std::path::PathBuf::from(&config.archive_dir);
    tokio::fs::create_dir_all(&dl_dir).await?;
    let (dest, reused) = match library.downloaded(&config.archive_dir, id, version).await {
        Some(record) => (
            std::path::PathBuf::from(record.get("path").and_then(|v| v.as_str()).unwrap_or("")),
            true,
        ),
        None => {
            let file = download_forge_version(forge, &dl_dir, id, version, &found).await?;
            let _ = library.remember(&config.archive_dir, id, version, &file).await;
            (file, false)
        }
    };
    let mut compat = found.get("spt_version_constraint").and_then(|v| v.as_str()).and_then(parse_spt_range);
    if let Some(compat) = &mut compat {
        compat.source = Some("Forge 官方".to_string());
    }
    let mut install_extra = extra.clone();
    if let Some(obj) = install_extra.as_object_mut() {
        obj.insert("forgeId".to_string(), json!(id));
        obj.insert("forgeVersion".to_string(), json!(version));
    }
    let fetched = Fetched {
        file: &dest,
        reused,
        version,
        compat,
        prefer_own_compat: false,
        cache: json!({ "forge": {
            "id": id.parse::<u64>().unwrap_or(0),
            "name": extra.get("forgeName"),
            "latestVersion": version,
        } }),
        extra: install_extra,
    };
    Package::prepare(paths, config, library, fetched, targets, force, &|_| Ok(())).await
}

/// 本地下载/安装状态汇总（对应 forgeLocalState）。
pub async fn forge_local_state(
    paths: &Paths,
    config: &Config,
    library: &Library,
) -> AppResult<Value> {
    let mut out: Map<String, Value> = Map::new();
    let mut cache: std::collections::HashMap<String, (Vec<crate::detect::ModRow>, Vec<crate::detect::ModRow>)> =
        std::collections::HashMap::new();

    let entry = |out: &mut Map<String, Value>, id: &str| {
        if !out.contains_key(id) {
            out.insert(id.to_string(), json!({ "downloads": [], "installations": [] }));
        }
    };

    for record in library.downloads(&config.archive_dir).await {
        let id = record.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        // 从 GitHub 下载的不属于 Forge 上的任何模组
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        entry(&mut out, &id);
        let version = record.get("version").and_then(|v| v.as_str()).unwrap_or("");
        let name = record.get("name").and_then(|v| v.as_str()).unwrap_or("");
        if let Some(list) = out
            .get_mut(&id)
            .and_then(|v| v.get_mut("downloads"))
            .and_then(|v| v.as_array_mut())
        {
            list.push(json!({ "version": version, "file": name }));
        }
        let path = record.get("path").and_then(|v| v.as_str()).unwrap_or("");
        if let Some(cached) = library.analysis(Path::new(path), None).await {
            if let Some(analysis) = cached.get("analysis") {
                let keys = StatusKeys {
                    server_keys: string_list(analysis, "serverKeys"),
                    client_keys: string_list(analysis, "clientKeys"),
                    patcher_keys: string_list(analysis, "patcherKeys"),
                    root_keys: string_list(analysis, "rootKeys"),
                };
                let states = installed_status(
                    config,
                    &keys.server_keys,
                    &keys.client_keys,
                    &keys.patcher_keys,
                    &keys.root_keys,
                    &[],
                    &mut cache,
                )
                .await;
                if let Some(map) = states.as_object() {
                    for (project, status) in map {
                        let values: Vec<&Value> = status
                            .as_object()
                            .map(|o| o.values().flat_map(|v| v.as_object().map(|x| x.values().collect::<Vec<_>>()).unwrap_or_default()).collect())
                            .unwrap_or_default();
                        let present: Vec<&&Value> = values.iter().filter(|v| !v.is_null()).collect();
                        let state = if values.is_empty() {
                            "unknown"
                        } else if present.is_empty() {
                            "absent"
                        } else if present.len() < values.len() {
                            "partial"
                        } else if present.iter().any(|v| v.as_str() == Some("禁用")) {
                            "disabled"
                        } else {
                            "installed"
                        };
                        push_installation(&mut out, &id, project, "", state);
                    }
                }
            }
        }
    }

    for project in list_projects(config) {
        let manifests = read_manifests(paths, &project.id).await;
        for manifest in manifests {
            let Some(forge_id) = manifest.get("forgeId").and_then(|v| v.as_u64()) else { continue };
            let project_path = manifest.get("projectPath").and_then(|v| v.as_str()).unwrap_or("");
            if !project_path.is_empty()
                && crate::util::normalize_path(Path::new(project_path))
                    != crate::util::normalize_path(Path::new(&project.path))
            {
                continue;
            }
            let keys = StatusKeys {
                server_keys: string_list(&manifest, "serverKeys"),
                client_keys: string_list(&manifest, "clientKeys"),
                patcher_keys: string_list(&manifest, "patcherKeys"),
                root_keys: manifest
                    .get("files")
                    .and_then(|v| v.as_array())
                    .map(|files| {
                        files
                            .iter()
                            .filter_map(|f| f.as_str())
                            .filter(|f| {
                                let lower = f.to_lowercase();
                                !(lower.starts_with("spt\\") || lower.starts_with("spt_runtime\\") || lower.starts_with("bepinex\\"))
                            })
                            .map(|f| f.to_string())
                            .collect()
                    })
                    .unwrap_or_default(),
            };
            let states = installed_status(
                config,
                &keys.server_keys,
                &keys.client_keys,
                &keys.patcher_keys,
                &keys.root_keys,
                &[],
                &mut cache,
            )
            .await;
            let status = states.get(&project.id).cloned().unwrap_or(Value::Null);
            let values: Vec<Value> = status
                .as_object()
                .map(|o| {
                    o.values()
                        .flat_map(|v| v.as_object().map(|x| x.values().cloned().collect::<Vec<_>>()).unwrap_or_default())
                        .collect()
                })
                .unwrap_or_default();
            let present: Vec<&Value> = values.iter().filter(|v| !v.is_null()).collect();
            let state = if values.is_empty() {
                "unknown"
            } else if present.is_empty() {
                "absent"
            } else if present.len() < values.len() {
                "partial"
            } else if present.iter().any(|v| v.as_str() == Some("禁用")) {
                "disabled"
            } else {
                "installed"
            };
            let version = manifest
                .get("forgeVersion")
                .filter(|v| v.as_str() != Some(UNKNOWN_VERSION))
                .or_else(|| manifest.get("version"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            entry(&mut out, &forge_id.to_string());
            if let Some(list) = out
                .get_mut(&forge_id.to_string())
                .and_then(|v| v.get_mut("installations"))
                .and_then(|v| v.as_array_mut())
            {
                list.retain(|item| {
                    !(item.get("project").and_then(|v| v.as_str()) == Some(&project.id)
                        && item.get("version").and_then(|v| v.as_str()).unwrap_or("").is_empty())
                });
                if !list.iter().any(|item| {
                    item.get("project").and_then(|v| v.as_str()) == Some(&project.id)
                        && item.get("version").and_then(|v| v.as_str()) == Some(&version)
                }) {
                    list.push(json!({
                        "project": project.id,
                        "version": version,
                        "state": state,
                    }));
                }
            }
        }
    }
    Ok(Value::Object(out))
}

fn push_installation(out: &mut Map<String, Value>, id: &str, project: &str, version: &str, state: &str) {
    entry(out, id);
    if let Some(list) = out
        .get_mut(id)
        .and_then(|v| v.get_mut("installations"))
        .and_then(|v| v.as_array_mut())
    {
        list.push(json!({ "project": project, "version": version, "state": state }));
    }
}

fn entry(out: &mut Map<String, Value>, id: &str) {
    if !out.contains_key(id) {
        out.insert(id.to_string(), json!({ "downloads": [], "installations": [] }));
    }
}

fn string_list(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(|v| v.as_array())
        .map(|list| list.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default()
}

/// 已安装模组的 Forge 兼容性检查。
pub async fn forge_compat_check(
    config: &Config,
    forge: &Arc<Forge>,
) -> AppResult<Value> {
    let projects = list_projects(config);
    if projects.is_empty() {
        return Err(AppError::new("尚未设置项目"));
    }
    let mut out = Vec::new();
    for project in projects {
        let detected = detect_project(&project.path).await;
        let family = project_family(&detected.spt_version);
        let mut mods = crate::detect::scan_server_mods(&project.path).await;
        mods.extend(crate::detect::scan_client_mods(&project.path).await);
        for row in mods {
            if row.protected {
                continue;
            }
            let found = forge.match_mod(&row.name, &row.key).await.unwrap_or(None);
            let forge_value = match found {
                Some(mut found) => {
                    // 最新的发布可能是给别的 SPT 系列的，要看适配这一端的那个
                    let id = found.get("id").map(|v| v.to_string()).unwrap_or_default();
                    let releases: Vec<Release> =
                        forge.versions(&id).await.unwrap_or_default().iter().map(Release::of).collect();
                    if let Some(best) = best_for(&releases, family.as_ref()) {
                        found["latestVersion"] = json!(best.version);
                        found["constraint"] = json!(best.constraint);
                        found["latestFika"] = json!(best.fika);
                        found["fika"] = json!(best.fika == "compatible");
                    }
                    let parsed = found
                        .get("constraint")
                        .and_then(|v| v.as_str())
                        .and_then(parse_spt_range);
                    json!({
                        "id": found.get("id"),
                        "name": found.get("name"),
                        "author": found.get("author"),
                        "downloads": found.get("downloads"),
                        "fika": found.get("fika"),
                        "latestFika": found.get("latestFika"),
                        "detailUrl": found.get("detailUrl"),
                        "latestVersion": found.get("latestVersion"),
                        "constraint": found.get("constraint"),
                        "fits": compat_fits(parsed.as_ref(), family.as_ref()),
                        // exact / series / other：前端按「同系列即可用」显示
                        "level": compat_level(parsed.as_ref(), family.as_ref()).map(|l| l.as_str()),
                        "endVersion": detected.spt_version.clone(),
                        "confidence": found.get("confidence"),
                    })
                }
                None => Value::Null,
            };
            out.push(json!({
                "end": project.id,
                "endName": project.name,
                "component": row.component,
                "key": row.key,
                "name": row.name,
                "version": row.version,
                "enabled": row.enabled,
                "forge": forge_value,
            }));
        }
    }
    Ok(json!({ "results": out }))
}
