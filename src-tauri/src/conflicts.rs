//! 安装前的跨模组文件冲突预览：写入任何文件之前，找出这次会覆盖的、属于其他模组的文件。
//!
//! 「属于其他模组」以安装清单为准。以下情况不算冲突，不打扰用户：
//! - 目标位置现在没有文件，或内容和要写入的完全相同（很多模组附带同一个公共库）；
//! - 文件属于同一个模组的旧版本或上一次安装；
//! - 文件不在任何清单里（手动放进去的，不知道归谁）。

use crate::archive::{stage, Analysis, Staged};
use crate::config::Project;
use crate::error::AppResult;
use crate::paths::Paths;
use crate::upgrade::{all_owners, real_key, ModId};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// 用户对冲突文件的选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnConflict {
    /// 换成这次安装的版本
    Overwrite,
    /// 保留原来的文件，只装其余部分
    Skip,
}

impl OnConflict {
    /// 界面传来的 `onConflict`；没有或不认识时返回 `None`，也就是先问用户。
    pub fn from_body(body: &Value) -> Option<Self> {
        match body.get("onConflict").and_then(Value::as_str) {
            Some("overwrite") => Some(Self::Overwrite),
            Some("skip") => Some(Self::Skip),
            _ => None,
        }
    }
}

/// 一个会被覆盖的文件。
#[derive(Debug, Clone)]
pub struct FileConflict {
    pub rel: String,
    pub target: PathBuf,
    pub owners: Vec<String>,
}

/// 内容是否完全相同。读不出来时按不同处理，宁可多问一次。
fn same_content(a: &Path, b: &Path) -> bool {
    let compare = || -> std::io::Result<bool> {
        let (a, b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
        let len = a.metadata()?.len();
        if len != b.metadata()?.len() {
            return Ok(false);
        }
        let (mut a, mut b) = (std::io::BufReader::new(a), std::io::BufReader::new(b));
        let (mut left, mut right) = (vec![0u8; 64 * 1024], vec![0u8; 64 * 1024]);
        let mut rest = len;
        while rest > 0 {
            let n = rest.min(left.len() as u64) as usize;
            a.read_exact(&mut left[..n])?;
            b.read_exact(&mut right[..n])?;
            if left[..n] != right[..n] {
                return Ok(false);
            }
            rest -= n as u64;
        }
        Ok(true)
    };
    compare().unwrap_or(false)
}

/// 找出计划写入的文件里，会改掉其他模组文件的那些。只读取，不改动。
pub async fn find(paths: &Paths, project: &Project, staged: &Staged, me: &ModId) -> AppResult<Vec<FileConflict>> {
    let rels = staged.files().map(|(_, rel, _)| rel);
    let owners = all_owners(paths, project, &staged.old, staged.forge_id, Some(me), rels).await?;
    let mut out = Vec::new();
    for (src, rel, target) in staged.files() {
        let Some(names) = owners.get(&real_key(target)) else { continue };
        if std::fs::symlink_metadata(target).is_err() || same_content(src, target) {
            continue;
        }
        out.push(FileConflict { rel: rel.to_string(), target: target.to_path_buf(), owners: names.clone() });
    }
    Ok(out)
}

/// 本次还要一起安装的文件
struct Planned {
    src: PathBuf,
    id: ModId,
    name: String,
}

/// 汇总一次操作里全部模组、全部端的冲突。同一批里互相覆盖的文件也算。
/// 比较内容要用到解压出来的文件，扫描完之前不能删掉它们。
#[derive(Default)]
pub struct Scan {
    /// 给界面显示的冲突，按压缩包、端和所属模组分组：
    /// `{ archive, modName, project, projectName, owner, files }`
    pub groups: Vec<Value>,
    planned: HashMap<String, Planned>,
}

impl Scan {
    /// 检查一个模组装到各端会覆盖什么。某一端算不出计划（例如没有服务端）时跳过，由安装步骤报告原因。
    #[allow(clippy::too_many_arguments)]
    pub async fn add(
        &mut self,
        paths: &Paths,
        analysis: &Analysis,
        targets: &[Project],
        mod_name: &str,
        archive_name: &str,
        extra: &Value,
        component_filter: Option<&str>,
    ) {
        let name = if mod_name.is_empty() { &analysis.name } else { mod_name };
        let label = if name.is_empty() { archive_name } else { name };
        for project in targets {
            // 等正在进行的安装写完，否则看到的是装了一半的状态
            let _guard = crate::install_tx::lock().await;
            let Ok(staged) = stage(paths, analysis, project, extra, component_filter).await else { continue };
            let me = ModId::new(staged.forge_id, name, archive_name);
            let mut found = match find(paths, project, &staged, &me).await {
                Ok(found) => found,
                Err(err) => {
                    crate::applog::warn("conflicts", format!("检查「{label}」的文件冲突失败: {}", err.error));
                    continue;
                }
            };
            for (src, rel, target) in staged.files() {
                let key = real_key(target);
                if let Some(other) = self.planned.get(&key) {
                    if !other.id.same(&me) && !same_content(src, &other.src) {
                        match found.iter_mut().find(|c| c.target == target) {
                            Some(known) if known.owners.contains(&other.name) => {}
                            Some(known) => known.owners.push(other.name.clone()),
                            None => found.push(FileConflict {
                                rel: rel.to_string(),
                                target: target.to_path_buf(),
                                owners: vec![other.name.clone()],
                            }),
                        }
                    }
                }
                self.planned.insert(key, Planned { src: src.to_path_buf(), id: me.clone(), name: label.to_string() });
            }
            let mut by_owner: Vec<(String, Vec<String>)> = Vec::new();
            for conflict in found {
                let owner = conflict.owners.join("、");
                match by_owner.iter_mut().find(|(known, _)| *known == owner) {
                    Some((_, files)) => files.push(conflict.rel),
                    None => by_owner.push((owner, vec![conflict.rel])),
                }
            }
            self.groups.extend(by_owner.into_iter().map(|(owner, files)| {
                json!({
                    "archive": archive_name,
                    "modName": label,
                    "project": project.id,
                    "projectName": project.name,
                    "owner": owner,
                    "files": files,
                })
            }));
        }
    }
}
