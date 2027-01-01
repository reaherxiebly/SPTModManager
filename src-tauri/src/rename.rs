//! 给压缩包改文件名。
//!
//! 文件名在很多地方当线索用：下载记录、分析缓存、安装清单的 `archive`、标签的 `a:` 键。
//! 所以改名要把它们一起改掉，并记住最早的文件名（`library/origin-*.json`）：散装 DLL 的
//! 安装文件夹名、从文件名认出的适配版本，都按最早的名字算，改名前后装出来的结果一样。

use crate::archive::is_archive_name;
use crate::error::{AppError, AppResult};
use crate::library::{Before, Library};
use crate::paths::Paths;
use crate::util::{assert_inside, normalize_path, read_json_safe, win_key, write_json_atomic};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// 文件系统的单个名称上限是 255；留一点给「整理前」之类的后缀
const MAX_NAME: usize = 200;
/// 不能当文件名的保留名称，带扩展名也不行
const RESERVED: &[&str] = &["con", "prn", "aux", "nul"];

#[derive(Debug, Clone, Deserialize)]
pub struct Rename {
    pub from: String,
    pub to: String,
}

/// 压缩包的扩展名，连同点（`.tar.gz` 算一个）。
pub fn archive_ext(name: &str) -> &str {
    let lower = name.to_lowercase();
    let len = if lower.ends_with(".tar.gz") { 7 } else { name.rfind('.').map_or(0, |i| name.len() - i) };
    &name[name.len() - len..]
}

/// 新文件名能不能用。返回整理过的名字。
pub fn check_name(from: &str, to: &str) -> AppResult<String> {
    let ext = archive_ext(from);
    if !is_archive_name(from) || !archive_ext(to).eq_ignore_ascii_case(ext) {
        return Err(AppError::new(format!("「{to}」的扩展名和原来的不一样，不能改")));
    }
    let stem = to[..to.len() - ext.len()].trim().trim_end_matches(['.', ' ']);
    if stem.is_empty() {
        return Err(AppError::new("新名称是空的"));
    }
    if stem.chars().any(|c| "<>:\"/\\|?*".contains(c) || c.is_control()) {
        return Err(AppError::new(format!("「{stem}」里有不能用在文件名里的字符：\\ / : * ? \" < > |")));
    }
    let first = stem.split('.').next().unwrap_or("").trim().to_lowercase();
    let port = |name: &str| first.strip_prefix(name).is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_digit()));
    if RESERVED.contains(&first.as_str()) || port("com") || port("lpt") {
        return Err(AppError::new(format!("「{stem}」是 Windows 的保留名称，不能用")));
    }
    if stem.encode_utf16().count() + ext.len() > MAX_NAME {
        return Err(AppError::new(format!("「{stem}」太长，请缩短一些")));
    }
    Ok(format!("{stem}{ext}"))
}

/// 两端的安装清单里，来自这个压缩包的都改成新名字。
async fn relink_manifests(paths: &Paths, from: &str, to: &str, origin: &str) -> AppResult<()> {
    let Ok(mut sides) = tokio::fs::read_dir(&paths.manifest_root).await else { return Ok(()) };
    while let Ok(Some(side)) = sides.next_entry().await {
        let Ok(mut files) = tokio::fs::read_dir(side.path()).await else { continue };
        while let Ok(Some(entry)) = files.next_entry().await {
            let file = entry.path();
            if file.extension().is_none_or(|e| !e.eq_ignore_ascii_case("json")) {
                continue;
            }
            let Some(mut manifest) = read_json_safe(&file).await else { continue };
            let name = manifest.get("archive").and_then(Value::as_str).unwrap_or("");
            if name.is_empty() || win_key(name) != win_key(from) {
                continue;
            }
            manifest["archive"] = json!(to);
            if let Some(map) = manifest.as_object_mut() {
                if win_key(origin) == win_key(to) {
                    map.remove("archiveOrigin");
                } else {
                    map.insert("archiveOrigin".into(), json!(origin));
                }
            }
            write_json_atomic(&file, &manifest).await?;
        }
    }
    Ok(())
}

/// 文件已经改好名（或重新打包好），让所有记录指向新文件。
pub async fn follow(paths: &Paths, library: &Library, was: Before, to: &Path) -> AppResult<()> {
    let name_of = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let (from, new, origin) = (name_of(&was.path), name_of(to), was.origin.clone());
    library.follow(was, to).await?;
    relink_manifests(paths, &from, &new, &origin).await?;
    crate::mod_meta::rename_archive(paths, &from, &new).await
}

async fn rename_one(paths: &Paths, library: &Library, dir: &Path, item: &Rename) -> AppResult<String> {
    let to = check_name(&item.from, &item.to)?;
    let source = assert_inside(dir, &dir.join(&item.from))?;
    let target = assert_inside(dir, &dir.join(&to))?;
    if source.parent() != Some(dir) || target.parent() != Some(dir) {
        return Err(AppError::new("只能给压缩包目录里的文件改名"));
    }
    if !source.is_file() {
        return Err(AppError::new(format!("文件不存在: {}", item.from)));
    }
    if source == target {
        return Ok(to);
    }
    // 只改大小写时，新旧是同一个文件
    if win_key(&item.from) != win_key(&to) && target.exists() {
        return Err(AppError::new(format!("目录里已经有「{to}」了")));
    }
    let was = library.before(&source).await;
    tokio::fs::rename(&source, &target)
        .await
        .map_err(|err| AppError::new(format!("「{}」改名失败，可能正被别的程序使用: {err}", item.from)))?;
    if let Err(err) = follow(paths, library, was, &target).await {
        // 记录没改全就退回去，免得安装记录找不到压缩包
        let half = library.before(&target).await;
        if tokio::fs::rename(&target, &source).await.is_ok() {
            let _ = follow(paths, library, half, &source).await;
        }
        return Err(AppError::new(format!("「{}」的记录没有更新成功，已改回原名: {}", item.from, err.error)));
    }
    Ok(to)
}

/// 批量改名。逐个处理，某一个失败不影响其他的。
pub async fn rename_archives(paths: &Paths, library: &Library, archive_dir: &str, items: &[Rename]) -> AppResult<Value> {
    if archive_dir.trim().is_empty() {
        return Err(AppError::new("尚未设置模组压缩包目录，请先在「模组 → 压缩包」选择一个文件夹"));
    }
    let dir: PathBuf = normalize_path(Path::new(archive_dir.trim()));
    if !dir.is_dir() {
        return Err(AppError::new(format!("模组压缩包目录不存在: {}，请重新选择目录", dir.display())));
    }
    let _guard = crate::install_tx::lock().await;
    let (mut renamed, mut failed) = (Vec::new(), Vec::new());
    for item in items.iter().take(1000) {
        match rename_one(paths, library, &dir, item).await {
            Ok(to) => renamed.push(json!({ "from": item.from, "to": to })),
            Err(err) => failed.push(json!({ "from": item.from, "error": err.error })),
        }
    }
    Ok(json!({ "renamed": renamed, "failed": failed }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{Link, Source};

    #[test]
    fn names_are_checked_before_touching_files() {
        assert_eq!(check_name("a.zip", " AI 战斗系统-SAIN v4.5.1 .zip").unwrap(), "AI 战斗系统-SAIN v4.5.1.zip");
        assert_eq!(check_name("a.tar.gz", "新 .tar.gz").unwrap(), "新.tar.gz");
        assert_eq!(check_name("A.ZIP", "b.zip").unwrap(), "b.ZIP");
        for bad in ["b.7z", "b", ".zip", " . .zip", "a/b.zip", "a:b.zip", "a?.zip", "con.zip", "COM1.v2.zip", "..\\x.zip"] {
            assert!(check_name("a.zip", bad).is_err(), "{bad} 不该通过");
        }
        assert!(check_name("a.zip", &format!("{}.zip", "长".repeat(MAX_NAME))).is_err());
        assert!(check_name("a.dll", "b.dll").is_err());
        assert!(check_name("a.zip", "common.zip").is_ok());
    }

    #[tokio::test]
    async fn every_record_follows_the_file_and_comes_back() {
        let root = std::env::temp_dir().join(format!("spt-rename-{}", crate::util::uid()));
        let paths = Paths::new(root.clone(), root.join("data"));
        let library = Library::new(&paths);
        let dir = root.join("压缩包");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("SAIN-4.5.1.7z"), b"one").unwrap();
        std::fs::write(dir.join("Other.zip"), b"two").unwrap();
        let at = dir.to_string_lossy().to_string();
        let link = Link { id: Source::Forge(791), name: "SAIN".into(), version: "4.5.1".into(), file: String::new() };
        library.remember(&at, "791", &link.version, &dir.join("SAIN-4.5.1.7z")).await.unwrap();
        library.analysis(&dir.join("SAIN-4.5.1.7z"), Some(json!({ "name": "SAIN-4.5.1.7z", "analysis": {} }))).await.unwrap();
        for side in ["main", "headless"] {
            write_json_atomic(paths.manifest_root.join(side).join("m.json"), &json!({ "id": "m", "archive": "sain-4.5.1.7Z", "name": "SAIN" })).await.unwrap();
        }
        crate::mod_meta::tags_apply(&paths, &json!({ "op": "create", "name": "AI", "items": [{ "keys": ["a:SAIN-4.5.1.7z"] }] })).await.unwrap();

        let go = |from: &str, to: &str| vec![Rename { from: from.into(), to: to.into() }];
        let new = "AI 战斗系统-SAIN v4.5.1.7z";
        let done = rename_archives(&paths, &library, &at, &go("SAIN-4.5.1.7z", new)).await.unwrap();
        assert_eq!(done, json!({ "renamed": [{ "from": "SAIN-4.5.1.7z", "to": new }], "failed": [] }));
        let file = dir.join(new);
        assert!(file.exists() && !dir.join("SAIN-4.5.1.7z").exists());
        assert_eq!(library.origin(&file).await.as_deref(), Some("SAIN-4.5.1.7z"));
        assert_eq!(library.analysis(&file, None).await.unwrap()["name"], new);
        assert_eq!(library.downloaded(&at, "791", "4.5.1").await.unwrap()["name"], new);
        let manifest = |side: &str| std::fs::read_to_string(paths.manifest_root.join(side).join("m.json")).map(|t| serde_json::from_str::<Value>(&t).unwrap()).unwrap();
        for side in ["main", "headless"] {
            assert_eq!((manifest(side)["archive"].as_str(), manifest(side)["archiveOrigin"].as_str()), (Some(new), Some("SAIN-4.5.1.7z")));
        }
        assert_eq!(crate::mod_meta::tags(&paths).await.unwrap()["mods"][0]["keys"], json!([format!("a:{}", new.to_lowercase())]));

        // 再改一次，最早的名字不变；只改大小写也可以
        rename_archives(&paths, &library, &at, &go(new, "ai 战斗系统-sain v4.5.1.7z")).await.unwrap();
        assert_eq!(library.origin(&dir.join("ai 战斗系统-sain v4.5.1.7z")).await.as_deref(), Some("SAIN-4.5.1.7z"));
        // 已经有的名字、不存在的文件、想改到别的目录：说明原因，什么都不动
        for (from, to) in [("ai 战斗系统-sain v4.5.1.7z", "Other.zip"), ("没有.zip", "x.zip"), ("..\\data\\x.zip", "x.zip")] {
            let out = rename_archives(&paths, &library, &at, &go(from, to)).await.unwrap();
            assert_eq!((out["renamed"].as_array().unwrap().len(), out["failed"].as_array().unwrap().len()), (0, 1), "{from}");
        }
        std::fs::write(dir.join("Same.7z"), b"three").unwrap();
        let out = rename_archives(&paths, &library, &at, &go("Same.7z", "AI 战斗系统-SAIN v4.5.1.7z")).await.unwrap();
        assert!(out["failed"][0]["error"].as_str().unwrap().contains("已经有"));

        // 改回去：和没改过一样
        rename_archives(&paths, &library, &at, &go("ai 战斗系统-sain v4.5.1.7z", "SAIN-4.5.1.7z")).await.unwrap();
        assert_eq!(library.origin(&dir.join("SAIN-4.5.1.7z")).await, None);
        assert!(manifest("main").get("archiveOrigin").is_none());
        assert_eq!(library.downloads(&at).await.len(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
