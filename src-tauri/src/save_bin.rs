//! 存档回收站：删掉的、被另一份进度替换掉的存档先放在 `<数据目录>\save-bin\`，不会自动清理。
//!
//! 每一份一个文件夹，里面是存档和它成组的文件，外加一份说明。说明最后写，有它才算完整。
//! 放在数据目录而不是 `user\profiles\backups`：那里由服务端管理，所有存档一共只留 15 份。

use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::save_versions::Track;
use crate::savefile::Summary;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io;
use std::path::{Path, PathBuf};

const META: &str = "meta.json";
/// 对局记录，和存档一起放进来
const RECORD: &str = "record.json";

/// 放进回收站的一份存档是怎么来的
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Meta {
    pub id: String,
    /// 原来在哪一端：main / headless
    pub end: String,
    /// del 用户删除的 | rep 被另一份进度替换 | same 给同名存档让位 | gone 从 Fika 端的文件夹里消失了，这是管理器留的副本
    pub why: String,
    pub at: String,
    pub no: u32,
    pub version: String,
    pub raids: i64,
    /// 最近一局开始的时间（秒）
    pub last: i64,
    /// 读不出来的存档没有
    pub summary: Option<Summary>,
    /// 恢复时接上原来的进度编号
    pub track: Track,
}

// ---------------------------------------------------------------- 成组的文件

/// 和存档放在一起、按存档编号命名的其他文件。`user` 是服务端的 `user` 目录。
/// 服务端删除存档时不会清它们，搬存档时漏掉就会丢模组的数据。
fn extras(user: &Path, id: &str) -> [PathBuf; 2] {
    // profileData：模组给每个存档存的数据；story-undo：5.0 网页剧情编辑的撤销记录
    [user.join("profileData").join(id), user.join("story-undo").join(format!("{id}.json"))]
}

/// 先写成临时文件再改名，中途失败不会留下写了一半的文件
pub fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = to.with_file_name(format!(".{}.{}", to.file_name().unwrap_or_default().to_string_lossy(), crate::util::uid()));
    let done = std::fs::copy(from, &temp).and_then(|_| unlock(&temp)).and_then(|_| std::fs::rename(&temp, to));
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done
}

/// 只读属性会跟着复制过来，以后就改不了、删不掉了
#[allow(clippy::permissions_set_readonly_false)]
fn unlock(file: &Path) -> io::Result<()> {
    let mut mode = file.metadata()?.permissions();
    if mode.readonly() {
        mode.set_readonly(false);
        std::fs::set_permissions(file, mode)?;
    }
    Ok(())
}

/// 确保内容已经写到磁盘上：接下来要删原件，这时断电不能两份都没了
fn flush(file: &Path) -> io::Result<()> {
    std::fs::OpenOptions::new().write(true).open(file)?.sync_all()
}

/// 把成组的文件从一个 `user` 目录盖到另一个。目标原来多出来的（只有那边装了的模组）不动。
pub fn copy_extras(from: &Path, to: &Path, id: &str) -> io::Result<()> {
    let ([data, undo], [to_data, to_undo]) = (extras(from, id), extras(to, id));
    if data.is_dir() {
        for entry in walkdir::WalkDir::new(&data).follow_links(true) {
            let entry = entry.map_err(io::Error::other)?;
            if entry.file_type().is_file() {
                let to = to_data.join(entry.path().strip_prefix(&data).map_err(io::Error::other)?);
                // 本来就一样的不碰：它可能正被别的程序占着
                if entry.metadata().is_ok_and(|m| to.metadata().is_ok_and(|t| t.len() == m.len())) && std::fs::read(entry.path())? == std::fs::read(&to)? {
                    continue;
                }
                copy_file(entry.path(), &to)?;
            }
        }
    }
    // 撤销记录对应的是旧内容，存档换了它也要跟着换
    if undo.is_file() { copy_file(&undo, &to_undo) } else { drop_file(&to_undo) }
}

fn drop_file(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// 让 `to` 的成组文件变得和 `from` 一样。先补齐再去掉多余的：中途有文件被占用时，原来的内容不会先没了
pub fn mirror_extras(from: &Path, to: &Path, id: &str) -> io::Result<()> {
    copy_extras(from, to, id)?;
    let ([data, _], [to_data, _]) = (extras(from, id), extras(to, id));
    let mut failed = None;
    for entry in walkdir::WalkDir::new(&to_data).contents_first(true).into_iter().flatten() {
        let there = data.join(entry.path().strip_prefix(&to_data).map_err(io::Error::other)?);
        if entry.file_type().is_file() && !there.is_file() {
            failed = drop_file(entry.path()).err().or(failed);
        } else if entry.file_type().is_dir() && !there.is_dir() {
            // 还有东西的文件夹删不掉，正好留着
            let _ = std::fs::remove_dir(entry.path());
        }
    }
    failed.map_or(Ok(()), Err)
}

/// 去掉一个存档的成组文件。`others`：别处也有这个存档的 `user` 目录；文件夹是链接、和它们共用时不能删
pub fn clear_extras(user: &Path, id: &str, others: &[PathBuf]) -> io::Result<()> {
    let [data, undo] = extras(user, id);
    let shared = |file: &Path, i: usize| others.iter().any(|o| crate::util::same_location(file, &extras(o, id)[i]));
    if !shared(&data, 0) {
        // 文件夹是链接时只去掉链接本身
        let gone = if crate::util::is_link(&data) { std::fs::remove_dir(&data) } else { std::fs::remove_dir_all(&data) };
        match gone {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    if shared(&undo, 1) { Ok(()) } else { drop_file(&undo) }
}

// ---------------------------------------------------------------- 存取

fn root(paths: &Paths) -> PathBuf {
    paths.data_dir.join("save-bin")
}

fn save_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.json"))
}

/// 把 `user` 目录里的一份存档复制进回收站，核对无误后返回它在回收站里的名字。原来的文件不动。
/// `record`：它的对局记录
pub async fn put(paths: &Paths, file: &Path, user: &Path, record: PathBuf, meta: Meta) -> AppResult<String> {
    let key = format!("{}-{}", chrono::Local::now().format("%Y%m%d-%H%M%S-%3f"), &crate::util::uid()[..6]);
    let dir = root(paths).join(&key);
    let (file, user) = (file.to_path_buf(), user.to_path_buf());
    tokio::task::spawn_blocking(move || {
        let work = || -> AppResult<()> {
            let copy = save_file(&dir, &meta.id);
            copy_file(&file, &copy)?;
            if std::fs::read(&copy)? != std::fs::read(&file)? {
                return Err(AppError::new("复制出来的内容和原来的不一样"));
            }
            flush(&copy)?;
            copy_extras(&user, &dir, &meta.id)?;
            if record.is_file() {
                copy_file(&record, &dir.join(RECORD))?;
            }
            std::fs::write(dir.join(META), serde_json::to_vec(&meta)?)?;
            flush(&dir.join(META))?;
            Ok(())
        };
        work().map_err(|e| {
            let _ = std::fs::remove_dir_all(&dir);
            AppError::new(format!("放进回收站时失败，没有改动存档：{}", e.error))
        })
    })
    .await
    .map_err(|e| AppError::new(e.to_string()))??;
    Ok(key)
}

/// 名字只能是单纯的文件夹名，不能带路径
fn folder(paths: &Paths, key: &str) -> AppResult<PathBuf> {
    let dir = root(paths).join(key);
    if !crate::profile_backup::plain_name(key) || !dir.join(META).is_file() {
        return Err(AppError::new("回收站里没有这一份，可能已经恢复或删除了"));
    }
    Ok(dir)
}

/// 取出一份：（文件夹, 存档文件, 说明）
pub fn find(paths: &Paths, key: &str) -> AppResult<(PathBuf, PathBuf, Meta)> {
    let dir = folder(paths, key)?;
    let meta: Meta = serde_json::from_slice(&std::fs::read(dir.join(META))?)?;
    if !crate::savefile::is_id(&meta.id) {
        return Err(AppError::new("回收站里这一份的说明坏了"));
    }
    let file = save_file(&dir, &meta.id);
    Ok((dir, file, meta))
}

/// 一份存档的对局记录，可能没有
pub fn record(dir: &Path) -> PathBuf {
    dir.join(RECORD)
}

/// 回收站里的全部存档，最近放进来的在前
pub fn list(paths: &Paths) -> Vec<Value> {
    let mut keys: Vec<String> = std::fs::read_dir(root(paths))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    keys.sort_by(|a, b| b.cmp(a));
    keys.into_iter()
        .filter_map(|key| {
            let (_, file, meta) = find(paths, &key).ok()?;
            Some(json!({
                "key": key, "id": meta.id, "end": meta.end, "why": meta.why, "at": meta.at, "no": meta.no, "version": meta.version,
                "raids": meta.raids, "lastRaid": meta.last, "summary": meta.summary, "size": file.metadata().ok()?.len(),
            }))
        })
        .collect()
}

/// 回收站里已经有这一版的全部进度了。读不出来的坏存档不算，它的轨迹是坏掉以前的
pub fn holds(paths: &Paths, id: &str, print: &str) -> bool {
    let all = std::fs::read_dir(root(paths)).into_iter().flatten().flatten();
    let metas = all.filter_map(|e| find(paths, &e.file_name().to_string_lossy()).ok()).map(|(_, _, meta)| meta);
    metas.into_iter().any(|m| m.summary.is_some() && m.id.eq_ignore_ascii_case(id) && m.track.holds(print))
}

/// 从磁盘上彻底删除一份
pub async fn purge(paths: &Paths, key: &str) -> AppResult<()> {
    let dir = folder(paths, key)?;
    // 先去掉说明：删到一半失败时，剩下的不会再当成一份完整的存档
    tokio::fs::remove_file(dir.join(META)).await?;
    tokio::fs::remove_dir_all(&dir).await.map_err(|e| AppError::new(format!("没能删干净，剩下的在 {}：{e}", dir.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "6a0000000000000000000a01";

    #[tokio::test]
    async fn keeps_the_save_together_with_its_mod_data() {
        let base = std::env::temp_dir().join(format!("spt-bin-{}", crate::util::uid()));
        let paths = Paths::new(base.clone(), base.join("data"));
        let user = base.join("user");
        let put_file = |p: PathBuf, s: &str| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, s).unwrap();
        };
        let file = user.join("profiles").join(format!("{ID}.json"));
        put_file(file.clone(), "{}");
        put_file(user.join("profileData").join(ID).join("deep").join("mod.json"), "1");
        put_file(user.join("story-undo").join(format!("{ID}.json")), "2");
        let mut mode = file.metadata().unwrap().permissions();
        mode.set_readonly(true);
        std::fs::set_permissions(&file, mode).unwrap();
        put_file(base.join("r.json"), "{}");
        let key = put(&paths, &file, &user, base.join("r.json"), Meta { id: ID.into(), end: "main".into(), why: "del".into(), ..Meta::default() }).await.unwrap();
        assert_eq!(list(&paths)[0]["key"], json!(key));

        clear_extras(&user, ID, std::slice::from_ref(&user)).unwrap();
        assert!(user.join("profileData").join(ID).is_dir(), "和别处共用时不删");
        clear_extras(&user, ID, &[]).unwrap();
        clear_extras(&user, ID, &[]).unwrap();
        assert!(!user.join("profileData").join(ID).exists());
        // 目标自己多出来的模组数据不动，撤销记录跟着换
        put_file(user.join("profileData").join(ID).join("only-here.json"), "3");
        let (dir, _, meta) = find(&paths, &key).unwrap();
        copy_extras(&dir, &user, &meta.id).unwrap();
        assert_eq!(std::fs::read_to_string(user.join("profileData").join(ID).join("deep").join("mod.json")).unwrap(), "1");
        assert!(user.join("profileData").join(ID).join("only-here.json").is_file());
        assert!(user.join("story-undo").join(format!("{ID}.json")).is_file());
        assert!(record(&dir).is_file() && !find(&paths, &key).unwrap().1.metadata().unwrap().permissions().readonly());
        // 完全换成那一份：多出来的去掉
        put_file(user.join("profileData").join(ID).join("more").join("x.json"), "4");
        mirror_extras(&dir, &user, ID).unwrap();
        let left: Vec<_> = walkdir::WalkDir::new(user.join("profileData").join(ID)).into_iter().flatten().filter(|e| e.depth() > 0).map(|e| e.file_name().to_string_lossy().to_string()).collect();
        assert_eq!(left, ["deep", "mod.json"]);

        #[allow(clippy::permissions_set_readonly_false)]
        {
            let mut mode = file.metadata().unwrap().permissions();
            mode.set_readonly(false);
            std::fs::set_permissions(&file, mode).unwrap();
        }
        for bad in ["", "..", r"..\data", "nope"] {
            assert!(find(&paths, bad).is_err() && purge(&paths, bad).await.is_err(), "{bad}");
        }
        purge(&paths, &key).await.unwrap();
        assert!(list(&paths).is_empty());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
