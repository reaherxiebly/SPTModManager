//! Forge 官方模组库 (sp-mod.com) 客户端：带磁盘缓存、离线回退与依赖解析。

use crate::compat::{compat_fits, compat_level, parse_spt_range, project_family, CompatLevel};
use crate::download::Net;
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{norm_key as norm_key_util, read_json_safe, write_json};
use once_cell::sync::Lazy;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

pub const DEFAULT_BASE: &str = "https://sp-mod.com/api/v0";

fn network_error(message: &str) -> String {
    let lower = message.to_lowercase();
    let hint = if lower.contains("timed out") || lower.contains("timeout") || lower.contains("deadline") {
        "连接超时"
    } else if lower.contains("dns") || lower.contains("failed to lookup") {
        "DNS 解析失败"
    } else if lower.contains("certificate") || lower.contains("tls") || lower.contains("ssl") {
        "TLS 证书或连接失败"
    } else if lower.contains("connect") || lower.contains("refused") || lower.contains("reset") {
        "连接被中断或阻止"
    } else {
        message
    };
    format!("Forge {hint}。请检查网络或代理设置。")
}

pub fn forge_data(value: &Value) -> Vec<Value> {
    if let Some(list) = value.get("data").and_then(|v| v.as_array()) {
        return list.clone();
    }
    value
        .get("data")
        .and_then(|d| d.get("data"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub struct Forge {
    base: String,
    cache_dir: PathBuf,
    memory: Mutex<HashMap<String, (i64, Value)>>,
    pending: Mutex<HashMap<String, ()>>,
    health: Mutex<Value>,
    filtered: Mutex<HashMap<String, (i64, Vec<Value>)>>,
    installing: Mutex<HashSet<String>>,
    net: Arc<Net>,
}

impl Forge {
    pub fn new(paths: &Paths, net: Arc<Net>) -> Arc<Self> {
        let base = std::env::var("SPT_MM_FORGE_BASE").unwrap_or_else(|_| DEFAULT_BASE.to_string());
        Self::with_base(paths, net, base)
    }

    pub(crate) fn with_base(paths: &Paths, net: Arc<Net>, base: String) -> Arc<Self> {
        Arc::new(Self {
            base,
            cache_dir: paths.data_dir.join("forge-cache"),
            memory: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            health: Mutex::new(json!({ "offline": false, "warning": "", "lastSuccess": Value::Null })),
            filtered: Mutex::new(HashMap::new()),
            installing: Mutex::new(HashSet::new()),
            net,
        })
    }

    pub async fn status(&self) -> Value {
        self.health.lock().await.clone()
    }

    fn cache_file(&self, query: &str) -> PathBuf {
        let key = crate::util::sha256_hex(format!("{}{query}", self.base).as_bytes());
        self.cache_dir.join(format!("{key}.json"))
    }

    /// 带缓存的 GET（ttl 毫秒），网络失败时回退到磁盘缓存。
    pub async fn get(&self, query: &str, ttl_ms: i64) -> AppResult<Value> {
        let file = self.cache_file(query);
        let mut cached: Option<(i64, Value)> = None;
        if let Some(hit) = self.memory.lock().await.get(query).cloned() {
            cached = Some(hit);
        }
        if cached.is_none() {
            if let Some(record) = read_json_safe(&file).await {
                if let (Some(time), Some(value)) = (
                    record.get("time").and_then(|v| v.as_i64()),
                    record.get("json").cloned(),
                ) {
                    cached = Some((time, value));
                }
            }
        }
        if let Some((time, value)) = cached.as_ref() {
            if now_ms() - *time < ttl_ms {
                return Ok(value.clone());
            }
        }
        if self.pending.lock().await.contains_key(query) {
            // 简化：并发请求直接各发一次，避免死锁。
        }
        self.pending.lock().await.insert(query.to_string(), ());

        let url = format!("{}{query}", self.base);
        let mut last_error = String::new();
        let mut result: Option<Value> = None;
        for _ in 0..2 {
            match self
                .net
                .api_client()
                .get(&url)
                .header("Accept", "application/json")
                .timeout(std::time::Duration::from_secs(10))
                .send()
                .await
            {
                Ok(response) => {
                    let status = response.status();
                    if !status.is_success() {
                        last_error = format!("HTTP {}", status.as_u16());
                        if status.as_u16() < 500 {
                            break;
                        }
                        continue;
                    }
                    match response.json::<Value>().await {
                        Ok(value) => {
                            if value.get("success").and_then(|v| v.as_bool()) == Some(false) {
                                last_error = "API 返回失败".to_string();
                                continue;
                            }
                            result = Some(value);
                            break;
                        }
                        Err(err) => last_error = err.to_string(),
                    }
                }
                Err(err) => last_error = err.to_string(),
            }
        }
        self.pending.lock().await.remove(query);

        match result {
            Some(value) => {
                let item = (now_ms(), value.clone());
                let mut memory = self.memory.lock().await;
                if memory.len() > 500 {
                    if let Some(first) = memory.keys().next().cloned() {
                        memory.remove(&first);
                    }
                }
                memory.insert(query.to_string(), item.clone());
                drop(memory);
                let _ = tokio::fs::create_dir_all(&self.cache_dir).await;
                let _ = write_json(&file, &json!({ "time": item.0, "json": item.1 })).await;
                *self.health.lock().await = json!({
                    "offline": false,
                    "warning": "",
                    "lastSuccess": crate::util::now_iso(),
                });
                Ok(value)
            }
            None => {
                let warning = network_error(&last_error);
                {
                    let mut health = self.health.lock().await;
                    health["offline"] = json!(true);
                    health["warning"] = json!(warning.clone());
                }
                if let Some((time, value)) = cached {
                    let mut value = value;
                    if let Some(obj) = value.as_object_mut() {
                        obj.insert("_offline".to_string(), json!(true));
                        obj.insert(
                            "_cachedAt".to_string(),
                            json!(chrono::DateTime::from_timestamp_millis(time)
                                .map(|t| t.to_rfc3339())
                                .unwrap_or_default()),
                        );
                    }
                    return Ok(value);
                }
                Err(AppError::new(warning))
            }
        }
    }

    async fn learn_categories(&self, list: &[Value]) -> AppResult<Map<String, Value>> {
        let cache_path = self.cache_dir.parent().unwrap_or(Path::new(".")).join("forge-categories.json");
        let mut cache = read_json_safe(&cache_path)
            .await
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        let mut changed = false;
        for item in list {
            let category = item.get("category").unwrap_or(&Value::Null);
            if let (Some(id), Some(title)) = (
                category.get("id").and_then(|v| v.as_u64()),
                category.get("title").and_then(|v| v.as_str()),
            ) {
                let key = id.to_string();
                if !cache.contains_key(&key) {
                    cache.insert(key, json!(title));
                    changed = true;
                }
            }
        }
        if changed {
            let _ = write_json(&cache_path, &Value::Object(cache.clone())).await;
        }
        Ok(cache)
    }

    async fn categories_cache_path(&self) -> PathBuf {
        self.cache_dir.parent().unwrap_or(Path::new(".")).join("forge-categories.json")
    }

    pub async fn categories(&self) -> AppResult<Vec<Value>> {
        let fetched = self.get("/mod-categories?per_page=50", 3_600_000).await;
        match fetched {
            Ok(value) => {
                let categories = forge_data(&value);
                let wrapped: Vec<Value> =
                    categories.iter().map(|c| json!({ "category": c })).collect();
                self.learn_categories(&wrapped).await?;
                Ok(category_options(categories.iter().filter_map(|c| {
                    Some((c.get("id")?.as_u64()?, c.get("title")?.as_str()?.to_string()))
                })))
            }
            Err(err) => {
                let cache_path = self.categories_cache_path().await;
                let cached = read_json_safe(&cache_path)
                    .await
                    .and_then(|v| v.as_object().cloned());
                match cached {
                    Some(cache) => Ok(category_options(
                        cache.iter().filter_map(|(id, title)| Some((id.parse().ok()?, title.as_str()?.to_string()))),
                    )),
                    None => Err(err),
                }
            }
        }
    }

    pub async fn versions(&self, id: &str) -> AppResult<Vec<Value>> {
        if !id.chars().all(|c| c.is_ascii_digit()) || id.is_empty() {
            return Err(AppError::new("无效的模组 ID"));
        }
        let mut all = Vec::new();
        let mut page = 1u64;
        loop {
            let value = self
                .get(
                    &format!("/mod/{id}/versions?sort=-published_at&per_page=50&page={page}"),
                    600_000,
                )
                .await?;
            if let Some(current) = value.get("meta").and_then(|m| m.get("current_page")).and_then(|v| v.as_u64()) {
                if current != page {
                    return Err(AppError::new("Forge 返回了错误的版本页码"));
                }
            }
            all.extend(forge_data(&value));
            let last = value
                .get("meta")
                .and_then(|m| m.get("last_page"))
                .and_then(|v| v.as_u64())
                .unwrap_or(1);
            if page >= last.max(1) {
                break;
            }
            page += 1;
        }
        all = sort_forge_versions(all);
        Ok(all)
    }

    pub async fn latest(&self, id: &str) -> AppResult<Value> {
        let versions = self.versions(id).await?;
        Ok(version_summary(versions.first()))
    }

    pub async fn dependencies(
        &self,
        id: &str,
        version: &str,
        spt_version: &str,
    ) -> AppResult<Value> {
        if !id.chars().all(|c| c.is_ascii_digit()) || id.is_empty() {
            return Err(AppError::new("无效的模组 ID"));
        }
        static EXACT: Lazy<regex::Regex> =
            Lazy::new(|| regex::Regex::new(r"^\d+\.\d+\.\d+$").unwrap());
        if !EXACT.is_match(spt_version) {
            return Ok(json!({ "sptVersion": spt_version, "resolvedFor": "", "deps": [] }));
        }
        let versions = self.versions(id).await?;
        let mut used = version.to_string();
        if !versions.iter().any(|v| v.get("version").and_then(|x| x.as_str()) == Some(&used)) {
            used = versions
                .first()
                .and_then(|v| v.get("version"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
        }
        if used.is_empty() {
            return Ok(json!({ "sptVersion": spt_version, "resolvedFor": "", "deps": [] }));
        }
        let key = format!("{id}:{used}");
        let value = self
            .get(
                &format!(
                    "/mods/dependencies?mods={}&spt_version={}",
                    urlencode(&key),
                    urlencode(spt_version)
                ),
                600_000,
            )
            .await?;
        let data = value.get("data").cloned().unwrap_or(Value::Null);
        let tree = if let Some(list) = data.as_array() {
            list.clone()
        } else {
            data.get(&key)
                .or_else(|| data.as_object().and_then(|o| o.values().next()))
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
        };
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        walk_dependencies(&tree, 0, &mut seen, &mut out);
        Ok(json!({ "sptVersion": spt_version, "resolvedFor": used, "deps": out }))
    }

    /// 浏览/搜索（含联合筛选与分页）。
    pub async fn browse(self: &Arc<Self>, params: &HashMap<String, String>) -> AppResult<Value> {
        let page: u64 = params
            .get("page")
            .and_then(|p| p.parse().ok())
            .unwrap_or(1)
            .max(1);
        let sort = match params.get("sort").map(|s| s.as_str()).unwrap_or("") {
            "updated" => "-updated_at",
            "published" => "-published_at",
            "name" => "name",
            "created" => "-created_at",
            _ => "-downloads",
        };
        let query = params.get("q").cloned().unwrap_or_default().trim().to_string();
        let category = params.get("category").cloned().unwrap_or_default();
        let spt = params.get("sptVersion").cloned().unwrap_or_default();
        let fika = params.get("fika").map(|v| v == "1").unwrap_or(false);
        if !category.is_empty() && !category.chars().all(|c| c.is_ascii_digit()) {
            return Err(AppError::new("无效的分类"));
        }
        // 精确版本（4.1.5）或整个系列（4.1.x）。Forge 的 filter[spt_version] 两种都支持：
        // 4.1.x 返回适配任一 4.1 补丁版本的模组（2026-12-01 实测 957 个，只按 4.1.5 筛是 650 个）
        static VERSION_OR_SERIES: Lazy<regex::Regex> =
            Lazy::new(|| regex::Regex::new(r"(?i)^\d+\.\d+\.(\d+|x)$").unwrap());
        if !spt.is_empty() && !VERSION_OR_SERIES.is_match(&spt) {
            return Err(AppError::new("请选择 SPT 版本或系列（如 4.1.x）"));
        }
        let spt = spt.to_lowercase();
        let by_series = spt.ends_with(".x");
        let combined = !spt.is_empty() && fika;
        let mut qs: Vec<(String, String)> = vec![
            ("per_page".into(), if combined { "50".into() } else { "24".into() }),
            ("page".into(), if combined { "1".into() } else { page.to_string() }),
            ("sort".into(), sort.to_string()),
            ("include".into(), "versions,category".into()),
        ];
        if !query.is_empty() {
            qs.push(("query".into(), query));
        }
        if !category.is_empty() {
            qs.push(("filter[category_id]".into(), category));
        }
        if !spt.is_empty() {
            qs.push(("filter[spt_version]".into(), spt.clone()));
        }
        if fika {
            qs.push(("filter[fika_compatibility]".into(), "1".into()));
        }
        let cache_key = qs
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("&");
        if combined {
            if let Some((time, rows)) = self.filtered.lock().await.get(&cache_key).cloned() {
                if now_ms() - time < 600_000 {
                    return Ok(paginate(&rows, page, &spt));
                }
            }
        }
        let value = self.get(&format!("/mods?{cache_key}"), 600_000).await?;
        let expected = if combined { 1 } else { page };
        if let Some(current) = value.get("meta").and_then(|m| m.get("current_page")).and_then(|v| v.as_u64()) {
            if current != expected {
                return Err(AppError::new("Forge 返回页码与请求不一致，请重试"));
            }
        }
        let mut arr = forge_data(&value);
        let cats = self.learn_categories(&arr).await?;
        if combined {
            let last = value
                .get("meta")
                .and_then(|m| m.get("last_page"))
                .and_then(|v| v.as_u64())
                .unwrap_or(1);
            for next in 2..=last.max(1) {
                let mut page_qs = qs.clone();
                for item in page_qs.iter_mut() {
                    if item.0 == "page" {
                        item.1 = next.to_string();
                    }
                }
                let key = page_qs
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join("&");
                let part = self.get(&format!("/mods?{key}"), 600_000).await?;
                if let Some(current) = part.get("meta").and_then(|m| m.get("current_page")).and_then(|v| v.as_u64()) {
                    if current != next {
                        return Err(AppError::new("Forge 返回页码与请求不一致，请重试"));
                    }
                }
                arr.extend(forge_data(&part));
            }
        }

        let mut results: Vec<Option<Value>> = vec![None; arr.len()];
        let mut handles = Vec::new();
        let chunk_size = arr.len().div_ceil(4).max(1);
        let mut offset = 0usize;
        for chunk in arr.chunks(chunk_size) {
            let items = chunk.to_vec();
            let chunk_offset = offset;
            offset += items.len();
            let spt = spt.clone();
            let cats = cats.clone();
            let forge = Arc::clone(self);
            handles.push(tokio::spawn(async move {
                let mut local = Vec::new();
                for (index, item) in items.iter().enumerate() {
                    let id = item.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
                    let mut versions = match item.get("versions").and_then(|v| v.as_array()) {
                        Some(list) => sort_forge_versions(list.clone()),
                        None => forge.versions(&id.to_string()).await.unwrap_or_default(),
                    };
                    let matches = |v: &Value| {
                        let parsed = parse_spt_range(
                            v.get("spt_version_constraint").and_then(|x| x.as_str()).unwrap_or(""),
                        );
                        let target = project_family(&spt);
                        let constraint_ok = spt.is_empty()
                            || if by_series {
                                // 按系列：约束与该系列相交即可
                                compat_level(parsed.as_ref(), target.as_ref()) == Some(CompatLevel::Series)
                            } else {
                                compat_fits(parsed.as_ref(), target.as_ref()) == Some(true)
                            };
                        let fika_ok = !fika || v.get("fika_compatibility").and_then(|x| x.as_str()) == Some("compatible");
                        constraint_ok && fika_ok
                    };
                    let mut matched = versions.iter().find(|v| matches(v)).cloned();
                    if matched.is_none() && (!spt.is_empty() || fika) {
                        versions = forge.versions(&id.to_string()).await.unwrap_or_default();
                        matched = versions.iter().find(|v| matches(v)).cloned();
                    }
                    let category_id = item.get("category_id").and_then(|v| v.as_u64()).unwrap_or(0);
                    local.push((
                        index,
                        json!({
                            "id": item.get("id"),
                            "slug": item.get("slug"),
                            "name": item.get("name"),
                            "teaser": item.get("teaser").cloned().unwrap_or(json!("")),
                            "author": item.get("owner").and_then(|o| o.get("name")).cloned().unwrap_or(json!("")),
                            "downloads": item.get("downloads").cloned().unwrap_or(json!(0)),
                            "fika": item.get("fika_compatibility").map(|v| !v.is_null()).unwrap_or(false),
                            "detailUrl": item.get("detail_url").cloned().unwrap_or(json!("")),
                            "updated": item.get("updated_at").cloned().unwrap_or(json!("")),
                            "published": item.get("published_at").cloned().unwrap_or(json!("")),
                            "categoryId": item.get("category_id"),
                            "category": item.get("category").and_then(|c| c.get("title")).cloned()
                                .unwrap_or_else(|| cats.get(&category_id.to_string()).cloned().unwrap_or(json!(""))),
                            "thumbnail": item.get("thumbnail").cloned().unwrap_or(json!("")),
                            "featured": item.get("featured").map(|v| !v.is_null()).unwrap_or(false),
                            "latest": version_summary(versions.first()),
                            "matchingVersion": if spt.is_empty() && !fika { Value::Null } else { version_summary(matched.as_ref()) },
                        }),
                    ));
                }
                (chunk_offset, local)
            }));
        }
        for handle in handles {
            if let Ok((chunk_offset, local)) = handle.await {
                for (index, value) in local {
                    results[chunk_offset + index] = Some(value);
                }
            }
        }
        let results: Vec<Value> = results.into_iter().flatten().collect();
        if combined {
            let rows: Vec<Value> = results
                .into_iter()
                .filter(|m| !m.get("matchingVersion").map(|v| v.is_null()).unwrap_or(true))
                .collect();
            let mut filtered = self.filtered.lock().await;
            if filtered.len() > 20 {
                if let Some(first) = filtered.keys().next().cloned() {
                    filtered.remove(&first);
                }
            }
            filtered.insert(cache_key, (now_ms(), rows.clone()));
            return Ok(paginate(&rows, page, &spt));
        }
        let total = value
            .get("meta")
            .and_then(|m| m.get("total"))
            .and_then(|v| v.as_u64())
            .unwrap_or(results.len() as u64);
        let last_page = value
            .get("meta")
            .and_then(|m| m.get("last_page"))
            .and_then(|v| v.as_u64())
            .unwrap_or(1);
        Ok(json!({
            "results": results,
            "page": value.get("meta").and_then(|m| m.get("current_page")).and_then(|v| v.as_u64()).unwrap_or(page),
            "total": total,
            "lastPage": last_page,
            "sptVersion": spt,
        }))
    }

    /// 把本地模组匹配到 Forge 模组。
    pub async fn match_mod(&self, name: &str, key: &str) -> AppResult<Option<Value>> {
        let Some(query) = match_query(name, key) else { return Ok(None) };
        let value = self
            .get(
                &format!(
                    "/mods?query={}&per_page=10&include=category",
                    urlencode(&query)
                ),
                600_000,
            )
            .await?;
        let arr = forge_data(&value);
        if arr.is_empty() {
            return Ok(None);
        }
        let nk = norm_key_util(&query);
        let mut best: Option<Value> = None;
        let mut best_score = 0f64;
        for candidate in &arr {
            let candidate_name = candidate.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let cn = norm_key_util(candidate_name);
            let mut score = 0f64;
            if cn == nk {
                score = 3.0;
            } else if cn.contains(&nk) || nk.contains(&cn) {
                score = 2.0;
            } else {
                static TOKENS: Lazy<regex::Regex> =
                    Lazy::new(|| regex::Regex::new(r"[a-z0-9]+").unwrap());
                let ct: HashSet<String> = TOKENS
                    .find_iter(&candidate_name.to_lowercase())
                    .map(|m| m.as_str().to_string())
                    .collect();
                let qt: Vec<String> = TOKENS
                    .find_iter(&query.to_lowercase())
                    .map(|m| m.as_str().to_string())
                    .collect();
                if !qt.is_empty() {
                    let inter = qt.iter().filter(|t| ct.contains(*t)).count();
                    score = inter as f64 / qt.len() as f64;
                }
            }
            if score > best_score {
                best_score = score;
                best = Some(candidate.clone());
            }
        }
        let Some(best) = best else { return Ok(None) };
        if best_score < 0.5 {
            return Ok(None);
        }
        let id = best.get("id").and_then(|v| v.as_u64()).unwrap_or(0).to_string();
        let versions = self.versions(&id).await?;
        let latest = versions.first();
        let constraint = latest
            .and_then(|v| v.get("spt_version_constraint"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        Ok(Some(json!({
            "id": best.get("id"),
            "name": best.get("name"),
            "author": best.get("owner").and_then(|o| o.get("name")).cloned().unwrap_or(json!("")),
            "downloads": best.get("downloads").cloned().unwrap_or(json!(0)),
            "fika": latest.and_then(|v| v.get("fika_compatibility")).and_then(|v| v.as_str()) == Some("compatible"),
            "detailUrl": best.get("detail_url").cloned().unwrap_or(json!("")),
            "latestVersion": latest.and_then(|v| v.get("version")).cloned().unwrap_or(json!("")),
            "constraint": constraint,
            "constraintParsed": parse_spt_range(constraint),
            "latestFika": latest.and_then(|v| v.get("fika_compatibility")).cloned().unwrap_or(json!("")),
            "confidence": if best_score >= 3.0 { "exact" } else if best_score >= 2.0 { "high" } else { "partial" },
        })))
    }

    /// 共享网络层（下载引擎、代理设置）。
    pub fn net(&self) -> &Arc<Net> {
        &self.net
    }

    /// 模组名（取不到时返回 None，用于下载任务标题与文件命名）。
    pub async fn mod_name(&self, id: &str) -> Option<String> {
        let value = self.get(&format!("/mod/{id}"), 3_600_000).await.ok()?;
        let data = value.get("data").unwrap_or(&value);
        data.get("name")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    /// 抓取远程图片（模组图标、简介插图）。
    ///
    /// Forge 图床 (files.sp-mod.com) 有防盗链：只有带 `Referer: https://sp-mod.com/`
    /// 的请求才返回 200，其余（含无 Referer）一律 403。WebView 里直接 `<img src>`
    /// 因此必然失败，改为后端取回并缓存，返回 data URL。
    pub async fn fetch_icon(&self, _paths: &Paths, url: &str) -> AppResult<String> {
        let parsed = reqwest::Url::parse(url).map_err(|_| AppError::new("无效的图片地址"))?;
        if parsed.scheme() != "https" {
            return Err(AppError::new("图片地址必须使用 https"));
        }
        let host = parsed.host_str().unwrap_or("").to_lowercase();
        if host.is_empty() || is_private_host(&host) {
            return Err(AppError::new("不支持加载本地或内网图片地址"));
        }
        let cache_dir = self.cache_dir.join("icons");
        let key = crate::util::sha256_hex(url.as_bytes());
        let data_file = cache_dir.join(format!("{key}.bin"));
        let meta_file = cache_dir.join(format!("{key}.json"));
        if let (Ok(bytes), Some(meta)) = (
            tokio::fs::read(&data_file).await,
            read_json_safe(&meta_file).await,
        ) {
            if !bytes.is_empty() {
                let content_type = meta
                    .get("contentType")
                    .and_then(|v| v.as_str())
                    .unwrap_or("image/jpeg");
                use base64::Engine;
                return Ok(format!(
                    "data:{content_type};base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(&bytes)
                ));
            }
        }
        let response = self
            .net
            .api_client()
            .get(url)
            .header("Referer", "https://sp-mod.com/")
            .header("User-Agent", "Mozilla/5.0")
            .header("Accept", "image/avif,image/webp,image/png,image/jpeg,*/*")
            .timeout(std::time::Duration::from_secs(15))
            .send()
            .await
            .map_err(|e| AppError::new(format!("图标下载失败: {e}")))?;
        if !response.status().is_success() {
            return Err(AppError::new(format!(
                "图标下载失败: HTTP {}",
                response.status().as_u16()
            )));
        }
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("image/jpeg")
            .split(';')
            .next()
            .unwrap_or("image/jpeg")
            .trim()
            .to_string();
        if !content_type.starts_with("image/") {
            return Err(AppError::new(format!("图标响应不是图片: {content_type}")));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|e| AppError::new(format!("图标读取失败: {e}")))?;
        if bytes.is_empty() {
            return Err(AppError::new("图标内容为空"));
        }
        if bytes.len() > 4 * 1024 * 1024 {
            return Err(AppError::new("图标文件过大"));
        }
        let _ = tokio::fs::create_dir_all(&cache_dir).await;
        let _ = tokio::fs::write(&data_file, &bytes).await;
        let _ = write_json(&meta_file, &json!({ "url": url, "contentType": content_type })).await;
        use base64::Engine;
        Ok(format!(
            "data:{content_type};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&bytes)
        ))
    }

    pub async fn begin_install(&self, key: &str) -> AppResult<()> {
        let mut installing = self.installing.lock().await;
        if installing.contains(key) {
            return Err(AppError::new("该模组版本正在下载安装，请等待完成"));
        }
        installing.insert(key.to_string());
        Ok(())
    }

    pub async fn end_install(&self, key: &str) {
        self.installing.lock().await.remove(key);
    }
}

fn paginate(rows: &[Value], page: u64, spt: &str) -> Value {
    let start = ((page - 1) * 24) as usize;
    let end = (page * 24) as usize;
    let slice: Vec<Value> = rows
        .iter()
        .skip(start)
        .take(end.saturating_sub(start))
        .cloned()
        .collect();
    json!({
        "results": slice,
        "page": page,
        "total": rows.len(),
        "lastPage": ((rows.len() as f64 / 24.0).ceil() as u64).max(1),
        "sptVersion": spt,
    })
}

pub fn sort_forge_versions(mut versions: Vec<Value>) -> Vec<Value> {
    versions.sort_by(|a, b| {
        let pa = a.get("published_at").and_then(|v| v.as_str()).unwrap_or("");
        let pb = b.get("published_at").and_then(|v| v.as_str()).unwrap_or("");
        let ta = chrono::DateTime::parse_from_rfc3339(pa).map(|t| t.timestamp()).unwrap_or(0);
        let tb = chrono::DateTime::parse_from_rfc3339(pb).map(|t| t.timestamp()).unwrap_or(0);
        tb.cmp(&ta).then_with(|| {
            let va = a.get("version").and_then(|v| v.as_str()).unwrap_or("");
            let vb = b.get("version").and_then(|v| v.as_str()).unwrap_or("");
            vb.cmp(va)
        })
    });
    versions
}

pub fn version_summary(version: Option<&Value>) -> Value {
    let Some(v) = version else { return Value::Null };
    let constraint = v
        .get("spt_version_constraint")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    json!({
        "id": v.get("id"),
        "version": v.get("version"),
        "constraint": constraint,
        "compat": parse_spt_range(constraint),
        "fika": v.get("fika_compatibility").cloned().unwrap_or(json!("unknown")),
        "size": v.get("content_length").cloned().unwrap_or(json!(0)),
    })
}

/// 前置之间的版本约束有没有冲突。没有冲突时 Forge 写的是 `false`，不是空值。
fn in_conflict(node: &Value) -> bool {
    match node.get("conflict") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(yes)) => *yes,
        Some(_) => true,
    }
}

fn walk_dependencies(nodes: &[Value], depth: u32, seen: &mut HashSet<String>, out: &mut Vec<Value>) {
    for node in nodes {
        let id = node.get("id").map(|v| v.to_string()).unwrap_or_default();
        if seen.contains(&id) {
            continue;
        }
        seen.insert(id);
        // 没有适配这个 SPT 的版本时是空值
        let latest = node.get("latest_compatible_version").filter(|v| !v.is_null()).cloned();
        let version = latest.as_ref().and_then(|v| v.get("version"));
        out.push(json!({
            "id": node.get("id"),
            "guid": node.get("guid").cloned().unwrap_or(json!("")),
            "name": node.get("name").cloned().unwrap_or(json!("")),
            "slug": node.get("slug").cloned().unwrap_or(json!("")),
            "depth": depth,
            "conflict": in_conflict(node),
            "downloadable": latest.is_some(),
            "version": version.cloned().unwrap_or(json!("")),
            "size": latest.as_ref().and_then(|v| v.get("content_length")).cloned().unwrap_or(json!(0)),
            "fika": latest.as_ref().and_then(|v| v.get("fika_compatibility")).cloned().unwrap_or(json!("")),
        }));
        if let Some(children) = node.get("dependencies").and_then(|v| v.as_array()) {
            walk_dependencies(children, depth + 1, seen, out);
        }
    }
}

pub fn urlencode(value: &str) -> String {
    use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

/// 拒绝本地 / 内网主机，避免图片代理被用于 SSRF。
pub fn is_private_host(host: &str) -> bool {
    let host = host.trim_matches(|c| c == '[' || c == ']').to_lowercase();
    if host == "localhost" || host.ends_with(".local") || host.ends_with(".internal") {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
                    || v4.is_documentation()
            }
            std::net::IpAddr::V6(v6) => {
                v6.is_loopback() || v6.is_unspecified() || v6.is_unique_local() || v6.is_unicast_link_local()
            }
        };
    }
    false
}

fn percent_decode(value: &str) -> String {
    use percent_encoding::percent_decode_str;
    percent_decode_str(value).decode_utf8_lossy().to_string()
}

/// 由本地模组名生成 Forge 搜索词：去掉 `.dll`、方括号 / 圆括号 / 点和 `-server` 等后缀，太短时不搜索。
/// 字符类里的 `[` 必须转义：regex 会把未转义的 `[` 当作嵌套字符类，`[[\]().]` 编译失败并在运行时 panic。
fn match_query(name: &str, key: &str) -> Option<String> {
    static CLEAN: Lazy<regex::Regex> =
        Lazy::new(|| regex::Regex::new(r"[-_](server(mod)?|client|plugin|backend)$").unwrap());
    static STRIP: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"[\[\]().]").unwrap());
    let base = if name.is_empty() { key } else { name };
    let query = STRIP.replace_all(base.trim_end_matches(".dll"), " ");
    let query = CLEAN.replace(&query, "").trim().to_string();
    (query.len() >= 3).then_some(query)
}

/// 分类下拉框的选项，按名称排序。联网时按 Forge 返回的顺序、离线时按本地缓存的编号顺序，
/// 两边不一样，断网后选项会换位置，所以统一排一次。
fn category_options(items: impl Iterator<Item = (u64, String)>) -> Vec<Value> {
    let mut list: Vec<(u64, String)> = items.filter(|(_, title)| !title.trim().is_empty()).collect();
    list.sort_by_cached_key(|(id, title)| (title.to_lowercase(), *id));
    list.into_iter().map(|(id, title)| json!({ "id": id, "title": title })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_options_are_the_same_online_and_offline() {
        let row = |id: u64, title: &str| (id, title.to_string());
        let online = category_options([row(9, "Weapons"), row(2, "bots"), row(11, "AI"), row(5, " ")].into_iter());
        let offline = category_options([row(11, "AI"), row(2, "bots"), row(9, "Weapons")].into_iter());
        assert_eq!(online, offline);
        let titles: Vec<&str> = online.iter().filter_map(|c| c["title"].as_str()).collect();
        assert_eq!(titles, ["AI", "bots", "Weapons"]);
        assert_eq!(online[0]["id"], 11);
    }

    /// 按 Forge 的真实返回写：没有冲突是 `false`，没有适配的版本是 `null`
    #[test]
    fn dependencies_are_in_conflict_only_when_forge_says_so() {
        let node = |id: u64, latest: Value, conflict: Value| {
            json!({ "id": id, "name": format!("Dep {id}"), "latest_compatible_version": latest, "conflict": conflict, "dependencies": [] })
        };
        let ready = json!({ "id": 1, "version": "1.5.0", "content_length": 16790, "fika_compatibility": "unknown" });
        let mut parent = node(1, ready.clone(), json!(false));
        parent["dependencies"] = json!([node(2, ready.clone(), json!(true))]);
        let mut bare = node(4, ready, Value::Null);
        bare.as_object_mut().unwrap().remove("conflict");
        let (mut seen, mut out) = (HashSet::new(), Vec::new());
        walk_dependencies(&[parent, node(3, Value::Null, json!(false)), bare], 0, &mut seen, &mut out);
        let rows: Vec<(u64, bool, bool, &str)> = out
            .iter()
            .map(|d| (d["id"].as_u64().unwrap(), d["conflict"] == json!(true), d["downloadable"] == json!(true), d["version"].as_str().unwrap()))
            .collect();
        assert_eq!(rows, [(1, false, true, "1.5.0"), (2, true, true, "1.5.0"), (3, false, false, ""), (4, false, true, "1.5.0")]);
    }

    #[test]
    fn match_query_strips_brackets_dots_and_side_suffixes() {
        assert_eq!(match_query("SAIN.dll", "").as_deref(), Some("SAIN"));
        assert_eq!(match_query("", "Fika.Server").as_deref(), Some("Fika Server"));
        assert_eq!(match_query("morebots-server", "").as_deref(), Some("morebots"));
        assert_eq!(match_query("[SVM] Server Value Modifier (1.6)", "").as_deref(), Some("SVM  Server Value Modifier  1 6"));
        assert_eq!(match_query("ab", "ignored-key"), None);
    }
}
