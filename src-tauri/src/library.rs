//! 下载复用记录与分析缓存（对应 local-library.js）。

use crate::error::AppResult;
use crate::paths::Paths;
use crate::source::{Link, Source};
use crate::util::{read_json_safe, sha256_hex, write_json_atomic};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Library {
    dir: PathBuf,
}

/// 一个压缩包改名或重新打包之前，和它有关的记录。
#[derive(Clone)]
pub struct Before {
    pub path: PathBuf,
    /// 最早的文件名
    pub origin: String,
    pub analysis: Option<Value>,
    pub downloads: Vec<(PathBuf, Value)>,
}

impl Library {
    pub fn new(paths: &Paths) -> Self {
        Self { dir: paths.data_dir.join("library") }
    }

    fn record_file(&self, archive_dir: &str, id: &str, version: &str) -> PathBuf {
        let key = sha256_hex(
            format!(
                "{}:{id}:{version}",
                crate::util::normalize_path(Path::new(archive_dir)).to_string_lossy()
            )
            .as_bytes(),
        );
        self.dir.join(format!("download-{key}.json"))
    }

    fn analysis_file(&self, file: &Path) -> PathBuf {
        let key = sha256_hex(
            crate::util::normalize_path(file)
                .to_string_lossy()
                .as_bytes(),
        );
        self.dir.join(format!("analysis-{key}.json"))
    }

    fn origin_file(&self, file: &Path) -> PathBuf {
        self.dir.join(format!("origin-{}.json", sha256_hex(crate::util::win_key(&crate::util::normalize_path(file).to_string_lossy()).as_bytes())))
    }

    /// 改名前的文件名。没有改过名，或者文件已经换成别的了，返回空。
    pub async fn origin(&self, file: &Path) -> Option<String> {
        let record = read_json_safe(self.origin_file(file)).await?;
        let meta = tokio::fs::metadata(file).await.ok()?;
        let name = record.get("name")?.as_str().filter(|n| !n.is_empty())?.to_string();
        unchanged(&record, &meta).then_some(name)
    }

    /// 记下原来的文件名；改回原名时不用再记。
    pub async fn set_origin(&self, file: &Path, name: &str) -> AppResult<()> {
        if file.file_name().is_some_and(|n| crate::util::win_key(&n.to_string_lossy()) == crate::util::win_key(name)) {
            let _ = tokio::fs::remove_file(self.origin_file(file)).await;
            return Ok(());
        }
        let meta = tokio::fs::metadata(file).await?;
        write_json_atomic(self.origin_file(file), &json!({ "name": name, "size": meta.len(), "mtime": filetime_millis(&meta) })).await
    }

    /// 压缩包换了名字（`to` 已经是新文件）：下载记录、分析缓存、原名记录都跟着改。
    /// `was` 是动文件之前的样子；内容重新打包过时大小和时间都变了，记录要换成新的。
    pub async fn follow(&self, was: Before, to: &Path) -> AppResult<()> {
        let name = to.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let meta = tokio::fs::metadata(to).await?;
        for (file, mut record) in was.downloads {
            record["path"] = json!(crate::util::normalize_path(to).to_string_lossy());
            record["name"] = json!(name);
            record["size"] = json!(meta.len());
            record["mtime"] = json!(filetime_millis(&meta));
            write_json_atomic(file, &record).await?;
        }
        let _ = tokio::fs::remove_file(self.origin_file(&was.path)).await;
        self.set_origin(to, &was.origin).await?;
        let old_cache = self.analysis_file(&was.path);
        if let Some(mut value) = was.analysis {
            value["name"] = json!(name);
            self.analysis(to, Some(value)).await;
        }
        if old_cache != self.analysis_file(to) {
            let _ = tokio::fs::remove_file(old_cache).await;
        }
        Ok(())
    }

    /// 动文件之前，先把和它有关的记录读出来。
    pub async fn before(&self, file: &Path) -> Before {
        let path = crate::util::normalize_path(file);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let mut downloads = Vec::new();
        if let Ok(mut entries) = tokio::fs::read_dir(&self.dir).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let file_name = entry.file_name().to_string_lossy().to_string();
                if !file_name.starts_with("download-") || !file_name.ends_with(".json") {
                    continue;
                }
                let Some(record) = self.valid(read_json_safe(entry.path()).await).await else { continue };
                let at = record.get("path").and_then(Value::as_str).unwrap_or("");
                if crate::util::win_key(at) == crate::util::win_key(&path.to_string_lossy()) {
                    downloads.push((entry.path(), record));
                }
            }
        }
        Before {
            origin: self.origin(&path).await.unwrap_or(name),
            analysis: self.analysis(&path, None).await,
            downloads,
            path,
        }
    }

    /// 记录仍然有效（文件存在、大小与 mtime 未变）才返回。
    async fn valid(&self, record: Option<Value>) -> Option<Value> {
        let record = record?;
        let path = record.get("path")?.as_str()?;
        let meta = tokio::fs::metadata(path).await.ok()?;
        if !meta.is_file() || meta.len() == 0 {
            return None;
        }
        unchanged(&record, &meta).then_some(record)
    }

    pub async fn downloaded(&self, archive_dir: &str, id: &str, version: &str) -> Option<Value> {
        if archive_dir.trim().is_empty() {
            return None;
        }
        let record = read_json_safe(self.record_file(archive_dir, id, version)).await;
        self.valid(record).await
    }

    /// 同一个来源的同一个版本可能有几个文件（例如按 SPT 版本分开上传），所以按文件名分别记。
    pub async fn downloaded_file(&self, archive_dir: &str, id: &Source, version: &str, asset: &str) -> Option<Value> {
        self.downloaded(archive_dir, &format!("{id}|{asset}"), version).await
    }

    /// 记下从 GitHub 下载（或手动关联）的文件，连同它的来源。
    pub async fn remember_file(&self, archive_dir: &str, link: &Link, asset: &str, file: &Path) -> AppResult<()> {
        let key = format!("{}|{asset}", link.id);
        let mut record = self.remember(archive_dir, &key, &link.version, file).await?;
        record["id"] = json!(link.id);
        record["repo"] = json!(link.name);
        record["pattern"] = json!(link.file);
        write_json_atomic(self.record_file(archive_dir, &key, &link.version), &record).await
    }

    pub async fn downloads(&self, archive_dir: &str) -> Vec<Value> {
        let mut out = Vec::new();
        if archive_dir.trim().is_empty() {
            return out;
        }
        let Ok(mut entries) = tokio::fs::read_dir(&self.dir).await else { return out };
        let target = crate::util::normalize_path(Path::new(archive_dir));
        while let Ok(Some(entry)) = entries.next_entry().await {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("download-") || !name.ends_with(".json") {
                continue;
            }
            let record = read_json_safe(entry.path()).await;
            if let Some(record) = self.valid(record).await {
                let path = record.get("path").and_then(|v| v.as_str()).unwrap_or("");
                if crate::util::normalize_path(Path::new(path)).parent() == Some(target.as_path()) {
                    out.push(record);
                }
            }
        }
        out
    }

    /// 压缩包里有哪些模组项（来自分析缓存，文件变过则视为没有）。
    pub async fn archive_keys(&self, file: &Path) -> Option<HashSet<String>> {
        let cached = self.analysis(file, None).await?;
        Some(mod_keys(cached.get("analysis")?))
    }

    pub async fn remember(
        &self,
        archive_dir: &str,
        id: &str,
        version: &str,
        file: &Path,
    ) -> AppResult<Value> {
        if archive_dir.trim().is_empty() {
            return Err(crate::error::AppError::new("尚未设置模组压缩包目录"));
        }
        let meta = tokio::fs::metadata(file).await?;
        let record = json!({
            "id": id,
            "version": version,
            "path": crate::util::normalize_path(file).to_string_lossy(),
            "name": file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            "size": meta.len(),
            "mtime": filetime_millis(&meta),
            "completedAt": crate::util::now_iso(),
        });
        write_json_atomic(self.record_file(archive_dir, id, version), &record).await?;
        Ok(record)
    }

    pub async fn analysis(&self, file: &Path, value: Option<Value>) -> Option<Value> {
        let cache_file = self.analysis_file(file);
        let meta = tokio::fs::metadata(file).await.ok()?;
        match value {
            Some(value) => {
                let payload = json!({
                    "size": meta.len(),
                    "mtime": filetime_millis(&meta),
                    "value": value,
                });
                let _ = write_json_atomic(&cache_file, &payload).await;
                Some(payload.get("value").cloned().unwrap_or(Value::Null))
            }
            None => {
                let cached = read_json_safe(&cache_file).await?;
                if unchanged(&cached, &meta) {
                    cached.get("value").cloned()
                } else {
                    None
                }
            }
        }
    }
}

/// 某个压缩包的下载记录：从 Forge 下载或手动关联时写入，来源可靠。
/// 同一个文件关联过多次时，以最近一次为准。
pub fn record_of<'a>(downloads: &'a [Value], archive: &str) -> Option<&'a Value> {
    let field = |r: &'a Value, name: &str| r.get(name).and_then(Value::as_str).unwrap_or("");
    downloads
        .iter()
        .filter(|r| !archive.is_empty() && field(r, "name").to_lowercase() == archive.to_lowercase())
        .max_by_key(|r| field(r, "completedAt"))
}

/// 下载记录里的来源。
pub fn link_of(record: &Value) -> Option<Link> {
    let text = |field: &str| record.get(field).and_then(Value::as_str).unwrap_or("").to_string();
    let id = Source::parse(&text("id"))?;
    Some(Link { id, name: text("repo"), version: text("version"), file: text("pattern") }).filter(|l| !l.version.is_empty())
}

/// 清单或分析结果里的模组项，带上所属类别以免服务端与客户端同名时混淆。
pub fn mod_keys(value: &Value) -> HashSet<String> {
    ["serverKeys", "clientKeys", "patcherKeys"]
        .into_iter()
        .flat_map(|field| {
            let list = value.get(field).and_then(Value::as_array).into_iter().flatten();
            list.filter_map(Value::as_str).map(move |key| format!("{field}:{}", key.to_lowercase()))
        })
        .collect()
}

/// 文件的大小和修改时间是否与记录一致。修改时间以小数毫秒写进 JSON，
/// 读回来时最后一位可能差一点，所以按 1 毫秒以内比较，不能用相等。
fn unchanged(record: &Value, meta: &std::fs::Metadata) -> bool {
    let size = record.get("size").and_then(Value::as_u64);
    let mtime = record.get("mtime").and_then(Value::as_f64);
    size == Some(meta.len()) && mtime.is_some_and(|saved| (saved - filetime_millis(meta)).abs() < 1.0)
}

fn filetime_millis(meta: &std::fs::Metadata) -> f64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(-1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    /// 修改时间带 100 纳秒精度的小数，写进 JSON 再读回来仍要算作同一个文件
    #[tokio::test]
    async fn records_survive_the_json_round_trip() {
        let root = std::env::temp_dir().join(format!("spt-library-{}", crate::util::uid()));
        let library = Library::new(&Paths::new(root.clone(), root.join("data")));
        let dir = root.to_string_lossy().to_string();
        let file = root.join("mod.zip");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(&file, b"zip").unwrap();
        let touch = |time| std::fs::File::options().write(true).open(&file).unwrap().set_modified(time).unwrap();

        let base = UNIX_EPOCH + Duration::from_secs(1_797_000_000);
        for i in 0..200u32 {
            let time = base + Duration::from_nanos(u64::from(i) * 7_919_300);
            touch(time);
            library.remember(&dir, "1", "1.0.0", &file).await.unwrap();
            library.analysis(&file, Some(json!({ "n": i }))).await.unwrap();
            assert!(library.downloaded(&dir, "1", "1.0.0").await.is_some(), "第 {i} 次下载记录失效");
            assert!(library.analysis(&file, None).await.is_some(), "第 {i} 次分析缓存失效");
        }
        // 真正改过的文件仍然要判为失效
        touch(base + Duration::from_secs(60));
        assert!(library.downloaded(&dir, "1", "1.0.0").await.is_none());
        assert!(library.analysis(&file, None).await.is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
