//! 模组的更新来源：Forge 上的一个模组，或 GitHub 项目在 Releases 里的一种文件。
//!
//! 界面把编号当不透明的值，拿到什么就传回什么：Forge 是数字，GitHub 是
//! `github:作者/项目#文件种类`（全小写）。文件种类是去掉版本号、SPT 标记和扩展名后的文件名，
//! 见 `github.rs`；同一个项目可以发布好几个模组，靠它区分。
//!
//! 写进安装清单的字段：
//! - Forge：`forgeId` / `forgeName` / `forgeVersion`；
//! - GitHub：`githubId` / `githubRepo` / `githubFile`（文件名的样子，只用来显示）/ `githubVersion`。

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{json, Value};
use std::fmt;

const PREFIX: &str = "github:";
const FORGE_FIELDS: [&str; 3] = ["forgeId", "forgeName", "forgeVersion"];
const GITHUB_FIELDS: [&str; 4] = ["githubId", "githubRepo", "githubFile", "githubVersion"];

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    Forge(u64),
    /// 完整的编号，包括前面的 `github:`
    GitHub(String),
}

impl Source {
    pub fn github(repo: &str, kind: &str) -> Self {
        Self::GitHub(format!("{PREFIX}{}#{}", repo.to_lowercase(), kind.to_lowercase()))
    }

    pub fn parse(text: &str) -> Option<Self> {
        let Some(rest) = text.strip_prefix(PREFIX) else {
            return text.parse().ok().filter(|id| *id > 0).map(Self::Forge);
        };
        let (repo, kind) = rest.split_once('#')?;
        let valid = is_repo(repo) && kind.len() <= 200 && !kind.contains(|c: char| c.is_control() || "/\\:#".contains(c));
        valid.then(|| Self::github(repo, kind))
    }

    pub fn of_value(value: &Value) -> Option<Self> {
        match value {
            Value::Number(n) => n.as_u64().filter(|id| *id > 0).map(Self::Forge),
            Value::String(text) => Self::parse(text),
            _ => None,
        }
    }

    pub fn forge_id(&self) -> Option<u64> {
        match self {
            Self::Forge(id) => Some(*id),
            Self::GitHub(_) => None,
        }
    }

    /// GitHub 来源的（作者/项目，文件种类），都是小写。
    pub fn github_parts(&self) -> Option<(&str, &str)> {
        match self {
            Self::Forge(_) => None,
            Self::GitHub(id) => id[PREFIX.len()..].split_once('#'),
        }
    }

    /// 清单里记着的来源。只有 `forgeId` 的可能是按名称匹配到的，是否可靠另看 `upgrade::is_confirmed`。
    pub fn of_manifest(manifest: &Value) -> Option<Self> {
        let github = manifest.get("githubId").and_then(Value::as_str).filter(|id| id.starts_with(PREFIX));
        match github {
            Some(id) => Self::parse(id),
            None => manifest.get("forgeId").and_then(Self::of_value).filter(|s| s.forge_id().is_some()),
        }
    }
}

/// `作者/项目`，只含 GitHub 允许的字符。
pub fn is_repo(text: &str) -> bool {
    let part = |s: &str| {
        !s.is_empty() && s.len() <= 100 && s != "." && s != ".." && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    text.split_once('/').is_some_and(|(owner, repo)| part(owner) && part(repo))
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Forge(id) => write!(f, "{id}"),
            Self::GitHub(id) => f.write_str(id),
        }
    }
}

impl From<u64> for Source {
    fn from(id: u64) -> Self {
        Self::Forge(id)
    }
}

impl Serialize for Source {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Forge(id) => serializer.serialize_u64(*id),
            Self::GitHub(id) => serializer.serialize_str(id),
        }
    }
}

impl<'de> Deserialize<'de> for Source {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Self::of_value(&value).ok_or_else(|| serde::de::Error::custom("无效的来源编号"))
    }
}

/// 模组项的关联：来源，加上现在装的是它的哪个版本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub id: Source,
    /// Forge 上的模组名，或 `作者/项目`
    pub name: String,
    pub version: String,
    /// GitHub 来源：更新时用的文件长什么样，例如 `MoreBots-*.zip`
    pub file: String,
}

impl Link {
    pub fn of_manifest(manifest: &Value) -> Option<Self> {
        let text = |field: &str| manifest.get(field).and_then(Value::as_str).unwrap_or("").to_string();
        let id = Source::of_manifest(manifest)?;
        Some(match id {
            Source::Forge(_) => Self { id, name: text("forgeName"), version: text("forgeVersion"), file: String::new() },
            Source::GitHub(_) => {
                Self { id, name: text("githubRepo"), version: text("githubVersion"), file: text("githubFile") }
            }
        })
    }

    /// 要写进清单（或安装时附带）的字段。
    pub fn fields(&self) -> Value {
        match &self.id {
            Source::Forge(id) => json!({ "forgeId": id, "forgeName": self.name, "forgeVersion": self.version }),
            Source::GitHub(id) => json!({
                "githubId": id, "githubRepo": self.name, "githubFile": self.file, "githubVersion": self.version,
            }),
        }
    }

    /// 写进清单，并去掉原来的来源：一个模组只从一个地方更新。
    pub fn write(&self, manifest: &mut Value) {
        clear(manifest);
        if let (Some(target), Value::Object(fields)) = (manifest.as_object_mut(), self.fields()) {
            target.remove("forgeUnlinked");
            target.extend(fields);
        }
    }
}

/// 去掉清单里的来源。
pub fn clear(manifest: &mut Value) {
    if let Some(fields) = manifest.as_object_mut() {
        for field in FORGE_FIELDS.iter().chain(&GITHUB_FIELDS) {
            fields.remove(*field);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_survive_the_round_trip() {
        for (value, expected) in [
            (json!(77), Some(Source::Forge(77))),
            (json!("77"), Some(Source::Forge(77))),
            (json!("github:Owner/Repo#More-Bots"), Some(Source::GitHub("github:owner/repo#more-bots".into()))),
            (json!("github:owner/repo#"), Some(Source::GitHub("github:owner/repo#".into()))),
        ] {
            assert_eq!(Source::of_value(&value), expected, "{value}");
        }
        for bad in [
            json!(0), json!(""), json!("77a"), json!(-1), Value::Null, json!("github:owner"), json!("github:owner/repo"),
            json!("github:../..#x"), json!("github:owner/repo/x#y"), json!("github:owner/repo#a/b"), json!("owner/repo"),
        ] {
            assert_eq!(Source::of_value(&bad), None, "{bad}");
        }
        let id = Source::github("Owner/Repo", "Foo");
        assert_eq!(id.github_parts(), Some(("owner/repo", "foo")));
        assert_eq!(serde_json::to_value(&id).unwrap(), json!("github:owner/repo#foo"));
        assert_eq!(serde_json::from_value::<Source>(json!(7)).unwrap(), Source::Forge(7));
    }

    #[test]
    fn a_manifest_has_one_source() {
        let mut manifest = json!({ "name": "Foo", "forgeId": 7, "forgeName": "Foo", "forgeVersion": "1.0", "forgeUnlinked": true });
        let link = Link { id: Source::github("a/b", "foo"), name: "A/B".into(), version: "1.2.0".into(), file: "Foo-*.zip".into() };
        link.write(&mut manifest);
        assert_eq!(Link::of_manifest(&manifest).unwrap(), link);
        assert_eq!((manifest.get("forgeId"), manifest.get("forgeUnlinked")), (None, None));
        Link { id: Source::Forge(9), name: "Bar".into(), version: "2".into(), file: String::new() }.write(&mut manifest);
        assert_eq!(manifest, json!({ "name": "Foo", "forgeId": 9, "forgeName": "Bar", "forgeVersion": "2" }));
        clear(&mut manifest);
        assert_eq!(Source::of_manifest(&manifest), None);
    }
}
