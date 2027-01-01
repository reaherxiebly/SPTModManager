//! GitHub 项目作为模组来源：读取 Releases，认出版本号、适配的 SPT 版本和每个文件是什么，
//! 判断有没有更新，下载并安装。
//!
//! Releases 是自由填写的，没有 Forge 那样的「适配版本」字段。能从标签、标题、文件名、说明里认出来的
//! 就按它判断；认不出来的不猜，交给用户确认（`Status::Ask`），自动更新也不会装。
//!
//! 匿名访问每小时只能查 60 次（填了访问令牌是 5,000 次，见 gh_token.rs），所以每个项目只发一个请求，结果缓存在
//! `<数据目录>\library\github-cache.json`，被限制时记下恢复时间，到点之前不再请求。

use crate::archive::Analysis;
use crate::compat::{compat_level, parse_spt_range, CompatLevel, Family};
use crate::config::{Config, Project};
use crate::download::{check_sha256, describe_error, DownloadMode, DownloadRequest, Net, APP_UA};
use crate::error::{AppError, AppResult};
use crate::conflicts::{OnConflict, Scan};
use crate::forge_ops::{Fetched, Package};
use crate::gh_token::limited_by;
use crate::library::Library;
use crate::links::UNKNOWN_VERSION;
use crate::paths::Paths;
use crate::source::{is_repo, Link, Source};
use crate::updates::{cmp_mod_version, is_prerelease, Status};
use crate::util::{norm_key, read_json_safe, write_json_atomic};
use futures_util::stream::{self, StreamExt};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

const API: &str = "https://api.github.com";
/// 每个项目看最近多少个发布
const RECENT: usize = 30;
const PARALLEL: usize = 4;
/// 不管怎么重新检查，同一个项目几分钟内只问一次，免得很快用完次数
const MIN_AGE_MS: i64 = 5 * 60_000;
/// 解析规则变了就加一，旧缓存作废
const SCHEMA: u32 = 1;

// ---------------------------------------------------------------- 从名称里认版本

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("内置正则")
}

/// `SPT4.1`、`SPT-4.0.13`、`for SPT 4.0 / 4.1`。只认 3–6 开头的，免得把 `SPT-1.2.0` 里的模组版本当成 SPT 版本
static SPT_MARK: Lazy<Regex> = Lazy::new(|| {
    regex(concat!(
        r"(?i)(^|[^a-z0-9])(?:for[\s_-]*)?(?:spt[\s_-]?aki|sp[\s_-]?tarkov|spt|aki)[\s_.:-]*(?:version[\s_.:-]*)?v?",
        r"([3-6]\.(?:\d{1,2}|x)(?:\.(?:\d{1,2}|x|\*))?",
        r"(?:(?:\s*[/&,]\s*|\s+(?:and|or|to|-|–|~)\s+)(?:spt[\s_-]*)?v?[3-6]\.\d{1,2}(?:\.(?:\d{1,2}|x|\*))?)*)",
    ))
});
/// 游戏本体的版本，与模组版本无关
static EFT_MARK: Lazy<Regex> = Lazy::new(|| regex(r"(?i)(^|[^a-z0-9])(?:eft[\s_.-]*v?\d+|tarkov[\s_.-]*v?0)(?:\.\d+)+"));
static SPT_NUMBER: Lazy<Regex> = Lazy::new(|| regex(r"(?i)([3-6])\.(\d{1,2})(?:\.(\d{1,2}|x|\*))?"));
static NUMBER: Lazy<Regex> = Lazy::new(|| regex(r"(?i)v?\.?(\d+(?:\.\d+){1,4})"));
static STAGE: Lazy<Regex> = Lazy::new(|| {
    regex(r"(?i)^([-_.\s+]{0,4})(alpha|beta|rc|preview|pre|dev|test|nightly|wip|hot-?fix|hf|fix|patch|h)(?:[-_.\s]?(\d+(?:\.\d+)*))?(?:$|[^a-z0-9])")
});
static LETTER: Lazy<Regex> = Lazy::new(|| regex(r"(?i)^([a-z]\d*)(?:$|[^a-z0-9])"));
static PLAIN_TAG: Lazy<Regex> = Lazy::new(|| regex(r"(?i)^v?(\d{1,6})$"));
static DATED: Lazy<Regex> = Lazy::new(|| regex(r"^20\d\d\.\d{1,2}\.\d{1,2}(?:\.\d{1,4})?$"));
/// 说的是哪一次构建，不是模组名字的一部分
static BUILD_WORD: Lazy<Regex> =
    Lazy::new(|| regex(r"^(?:alpha|beta|rc|preview|test|testbuild|nightly|wip|hotfix|release|build)\d*$"));
static STARS: Lazy<Regex> = Lazy::new(|| regex(r"\*(?:[\s_.()\[\]+-]*\*)+"));

/// 一段文字里第一个像模组版本号的地方：（起点，终点，规整后的版本号）。
fn find_version(text: &str) -> Option<(usize, usize, String)> {
    let found = NUMBER.captures(text)?;
    let (whole, digits) = (found.get(0)?, found.get(1)?);
    let tail = &text[whole.end()..];
    let mut end = whole.end();
    let mut version = digits.as_str().to_string();
    if let Some(stage) = STAGE.captures(tail) {
        let word = stage[2].to_lowercase().replace('-', "");
        let number = stage.get(3).map(|m| m.as_str()).unwrap_or("");
        // 单独的 h 要紧跟数字才是热修复：1.2.0-h1；「1.2.0 h」多半是别的意思
        if word != "h" || !number.is_empty() {
            end += stage.get(3).or(stage.get(2)).map(|m| m.end()).unwrap_or(0);
            version = format!("{version}-{word}{number}");
        }
    } else if let Some(letter) = LETTER.captures(tail) {
        end += letter[1].len();
        version.push_str(&letter[1]);
    }
    Some((whole.start(), end, version))
}

/// 去掉 SPT 和游戏本体的版本，剩下的数字才可能是模组自己的版本。
fn without_marks(text: &str) -> String {
    EFT_MARK.replace_all(&SPT_MARK.replace_all(text, "$1 "), "$1 ").to_string()
}

fn version_in(text: &str) -> Option<String> {
    find_version(&without_marks(text)).map(|(_, _, version)| version)
}

fn version_of_tag(tag: &str) -> Option<String> {
    version_in(tag).or_else(|| PLAIN_TAG.captures(tag.trim()).map(|c| c[1].to_string()))
}

/// 发布日期当版本号用的：项目从来不写版本号时才这样
pub fn is_dated(version: &str) -> bool {
    DATED.is_match(version)
}

/// 文字里写明的 SPT 版本，写成与 Forge 相同的约束。
fn spt_versions(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for mark in SPT_MARK.captures_iter(text) {
        for v in SPT_NUMBER.captures_iter(&mark[2]) {
            let patch = v.get(3).map(|m| m.as_str()).filter(|p| p.chars().all(|c| c.is_ascii_digit())).unwrap_or("x");
            let version = format!("{}.{}.{patch}", &v[1], &v[2]);
            if !out.contains(&version) {
                out.push(version);
            }
        }
    }
    out
}

fn constraint_in(text: &str) -> String {
    spt_versions(text).join(" || ")
}

/// 说明文字里常常顺带提到旧版本，只有从头到尾说的是同一个系列时才采信。
fn constraint_in_notes(text: &str) -> String {
    let versions = spt_versions(text);
    let series = |v: &str| v.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or_default();
    match versions.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [first, rest @ ..] if rest.iter().all(|v| series(v) == series(first)) => format!("{}.x", series(first)),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------- 文件

/// 发布里的一个文件。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Asset {
    pub name: String,
    url: String,
    size: u64,
    sha256: String,
    /// 去掉版本号、SPT 标记和扩展名后的文件名：各个版本里同一种文件的共同点
    pub kind: String,
    /// 给人看的样子，例如 `MoreBots-*.zip`
    pattern: String,
    version: String,
    /// 适配的 SPT 版本，作者没写时为空
    constraint: String,
    /// 只适配 Fika 等的附加包，另有主包
    extra: bool,
    /// 不能当模组装的原因
    unusable: String,
}

impl Asset {
    fn usable(&self) -> bool {
        self.unusable.is_empty()
    }

    fn main(&self) -> bool {
        self.usable() && !self.extra
    }

    fn level(&self, family: Option<&Family>) -> Option<CompatLevel> {
        compat_level(parse_spt_range(&self.constraint).as_ref(), family)
    }

    /// 越小越该选：写明适配的在前，没写的其次，只适配别的系列的最后；格式相同时按 zip、7z、其他。
    fn rank(&self, family: Option<&Family>) -> (u8, u8) {
        let fit = match self.level(family) {
            Some(CompatLevel::Exact) => 0,
            Some(CompatLevel::Series) => 1,
            None => 2,
            Some(CompatLevel::Other) => 3,
        };
        let format = match split_ext(&self.name).1.to_lowercase().as_str() {
            ".zip" => 0,
            ".7z" => 1,
            _ => 2,
        };
        (fit, format)
    }
}

fn split_ext(name: &str) -> (&str, &str) {
    let lower = name.to_ascii_lowercase();
    let len = if lower.ends_with(".tar.gz") { 7 } else { Path::new(name).extension().map_or(0, |e| e.len() + 1) };
    name.split_at(name.len() - len)
}

fn is_hash(part: &str) -> bool {
    (7..=64).contains(&part.len())
        && part.chars().all(|c| c.is_ascii_hexdigit())
        && part.chars().any(|c| c.is_ascii_digit())
        && part.chars().any(|c| c.is_ascii_alphabetic())
}

/// 文件名 → （种类，给人看的样子）。
fn shape_of(name: &str) -> (String, String) {
    let (stem, ext) = split_ext(name);
    let mut rest = EFT_MARK.replace_all(&SPT_MARK.replace_all(stem, "$1*"), "$1*").to_string();
    while let Some((start, end, _)) = find_version(&rest) {
        rest.replace_range(start..end, "*");
    }
    let mut stars = String::new();
    let mut word = String::new();
    for c in rest.chars().chain(std::iter::once('\0')) {
        if c.is_alphanumeric() {
            word.push(c);
            continue;
        }
        // 纯数字的多半是没写点的版本号（083），也有当成编译号的
        let varies = is_hash(&word) || (!word.is_empty() && word.chars().all(|c| c.is_ascii_digit()));
        stars.push_str(if varies { "*" } else { &word });
        word.clear();
        if c != '\0' {
            stars.push(c);
        }
    }
    let pattern = STARS.replace_all(&stars, "*").to_string();
    let words: Vec<String> = pattern
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !w.eq_ignore_ascii_case("v"))
        .map(str::to_lowercase)
        .collect();
    let kind: Vec<&str> = words.iter().map(String::as_str).filter(|w| !BUILD_WORD.is_match(w)).collect();
    let kind = if kind.is_empty() { words.join("-") } else { kind.join("-") };
    (kind, format!("{pattern}{ext}"))
}

/// 按大小写和符号拆成词：`QBFikaSync` → qb、fika、sync。
fn words(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = vec![String::new()];
    for (i, c) in chars.iter().enumerate() {
        if !c.is_alphabetic() {
            out.push(String::new());
            continue;
        }
        let before = i.checked_sub(1).map(|p| chars[p]);
        let after = chars.get(i + 1);
        // 小写后面的大写、连写缩写的最后一个大写，都是新词的开头
        let starts = c.is_uppercase()
            && before.is_some_and(|b| b.is_lowercase() || (b.is_uppercase() && after.is_some_and(|a| a.is_lowercase())));
        if starts {
            out.push(String::new());
        }
        if let Some(word) = out.last_mut() {
            word.extend(c.to_lowercase());
        }
    }
    out.retain(|w| !w.is_empty());
    out
}

/// 为什么不能当模组装。返回 `None` 表示根本不用列出来（校验值、说明文件之类）。
fn unusable_reason(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    let has = |list: &[&str]| words(split_ext(name).0).iter().any(|w| list.contains(&w.as_str()));
    let format = [".zip", ".7z", ".rar", ".tar.gz", ".tgz", ".dll"].iter().any(|e| lower.ends_with(e));
    if lower.ends_with(".pdb") || (format && has(&["debug", "symbols", "pdb", "pdbs"])) {
        return Some("调试用的文件");
    }
    if format && has(&["source", "src"]) {
        return Some("源代码");
    }
    if has(&["linux", "macos", "osx", "darwin"]) {
        return Some("不是 Windows 版");
    }
    match () {
        _ if format => Some(""),
        _ if lower.ends_with(".exe") || lower.ends_with(".msi") => Some("安装程序，不能当模组装"),
        _ if [".tar", ".xz", ".bz2", ".zst"].iter().any(|e| lower.ends_with(e)) => Some("不支持的格式"),
        _ => None,
    }
}

fn is_addon(name: &str) -> bool {
    const WORDS: [&str; 13] = [
        "fika", "sync", "addon", "addons", "optional", "extra", "extras", "patch", "compat", "translation", "locale", "locales",
        "headless",
    ];
    words(split_ext(name).0).iter().any(|w| WORDS.contains(&w.as_str()))
}

// ---------------------------------------------------------------- 发布与项目

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Release {
    pub tag: String,
    version: String,
    published: String,
    prerelease: bool,
    notes: String,
    url: String,
    files: Vec<Asset>,
}

fn text(value: &Value, field: &str) -> String {
    value.get(field).and_then(Value::as_str).unwrap_or("").to_string()
}

impl Release {
    fn of(value: &Value) -> Option<Self> {
        if value.get("draft").and_then(Value::as_bool) == Some(true) {
            return None;
        }
        let (tag, title, notes) = (text(value, "tag_name"), text(value, "name"), text(value, "body"));
        let written = [&tag, &title].into_iter().map(|t| constraint_in(t)).find(|c| !c.is_empty());
        let constraint = written.unwrap_or_else(|| constraint_in_notes(&notes));
        let mut files: Vec<Asset> = value
            .get("assets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|asset| {
                let name = text(asset, "name");
                let unusable = unusable_reason(&name)?.to_string();
                let (kind, pattern) = shape_of(&name);
                let own = constraint_in(split_ext(&name).0);
                Some(Asset {
                    url: text(asset, "browser_download_url"),
                    size: asset.get("size").and_then(Value::as_u64).unwrap_or(0),
                    sha256: text(asset, "digest").strip_prefix("sha256:").unwrap_or("").to_string(),
                    version: version_in(split_ext(&name).0).unwrap_or_default(),
                    constraint: if own.is_empty() { constraint.clone() } else { own },
                    kind,
                    pattern,
                    unusable,
                    name,
                    extra: false,
                })
            })
            .collect();
        // 有别的主文件时，带 Fika、Sync、Addon 字样的才算附加包；整个项目就是给 Fika 用的不算
        if files.iter().any(|f| f.usable() && !is_addon(&f.name)) {
            for file in &mut files {
                file.extra = file.usable() && is_addon(&file.name);
            }
        }
        let named = version_of_tag(&tag).or_else(|| version_in(&title));
        // 一次发布几个模组、各有各的版本号时，用文件自己的；否则以标签为准，文件名里的常常忘了改
        let own: BTreeSet<&str> = files.iter().filter(|f| f.main() && !f.version.is_empty()).map(|f| f.version.as_str()).collect();
        let separate = own.len() > 1 && files.iter().filter(|f| f.main()).map(|f| &f.kind).collect::<HashSet<_>>().len() > 1;
        let version = named.or_else(|| own.first().map(|v| v.to_string())).unwrap_or_default();
        for file in &mut files {
            if !separate || file.version.is_empty() {
                file.version = version.clone();
            }
        }
        Some(Self {
            published: text(value, "published_at"),
            prerelease: value.get("prerelease").and_then(Value::as_bool).unwrap_or(false),
            notes: notes.chars().take(6_000).collect(),
            url: text(value, "html_url"),
            tag,
            version,
            files,
        })
    }

    fn published_at(&self) -> i64 {
        chrono::DateTime::parse_from_rfc3339(&self.published).map(|t| t.timestamp()).unwrap_or(0)
    }

    fn best(&self, family: Option<&Family>, wanted: impl Fn(&Asset) -> bool) -> Option<&Asset> {
        self.files.iter().filter(|f| f.usable() && wanted(f)).min_by_key(|f| f.rank(family))
    }

    fn mains(&self) -> impl Iterator<Item = &Asset> {
        self.files.iter().filter(|f| f.main())
    }
}

/// 一个项目的发布情况。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Repo {
    /// 查询时间，毫秒
    pub time: i64,
    /// `作者/项目`，保留原来的大小写
    pub name: String,
    /// 项目简介；没查过时为空
    about: Option<String>,
    pub missing: bool,
    /// 从新到旧
    pub releases: Vec<Release>,
}

impl Repo {
    fn of(asked: &str, value: &Value, now: i64) -> Self {
        let list = value.as_array().map(Vec::as_slice).unwrap_or_default();
        let mut releases: Vec<Release> =
            list.iter().filter_map(Release::of).filter(|r| r.files.iter().any(Asset::usable)).collect();
        releases.sort_by_key(|r| std::cmp::Reverse(r.published_at()));
        // 从来不写版本号的项目用发布日期，至少能分出新旧
        if releases.iter().all(|r| r.version.is_empty()) {
            let mut seen = HashSet::new();
            for release in releases.iter_mut().rev() {
                let time = chrono::DateTime::parse_from_rfc3339(&release.published).unwrap_or_default();
                let day = time.format("%Y.%-m.%-d").to_string();
                release.version = if seen.insert(day.clone()) { day } else { time.format("%Y.%-m.%-d.%H%M").to_string() };
            }
        }
        for release in &mut releases {
            // 混在里面的「latest」「nightly」这类没有版本号，不参与比较，但仍然可以选来下载
            if release.version.is_empty() {
                release.version = release.tag.clone();
            }
            let version = release.version.clone();
            release.files.iter_mut().filter(|f| f.version.is_empty()).for_each(|f| f.version = version.clone());
        }
        // 项目改过名字时，页面地址里是现在的名字
        let renamed = list.iter().find_map(|r| {
            let url = text(r, "html_url");
            let path = url.strip_prefix("https://github.com/")?.split('/').take(2).collect::<Vec<_>>().join("/");
            is_repo(&path).then_some(path)
        });
        Self { time: now, name: renamed.unwrap_or_else(|| asked.to_string()), releases, ..Default::default() }
    }

    pub fn page(&self) -> String {
        format!("https://github.com/{}", self.name)
    }

    /// 这种文件最近一次发布时叫什么样。
    pub fn pattern_of(&self, kind: &str) -> String {
        self.releases.iter().flat_map(|r| &r.files).find(|f| f.usable() && f.kind == kind).map(|f| f.pattern.clone()).unwrap_or_default()
    }

    /// 给界面看的发布列表。
    fn releases_json(&self) -> Value {
        let list = self.releases.iter().map(|r| {
            let mut constraints: Vec<&str> = Vec::new();
            for f in r.mains().filter(|f| !f.constraint.is_empty()) {
                if !constraints.contains(&f.constraint.as_str()) {
                    constraints.push(&f.constraint);
                }
            }
            json!({
                "tag": r.tag,
                "version": r.version,
                "constraint": constraints.join(" || "),
                "published": r.published,
                "prerelease": r.prerelease,
                "files": r.files.iter().map(|f| json!({
                    "name": f.name,
                    "size": f.size,
                    "id": Source::github(&self.name, &f.kind),
                    "key": f.kind,
                    "pattern": f.pattern,
                    "version": f.version,
                    "constraint": f.constraint,
                    "extra": f.extra,
                    "note": if f.extra { "附加包" } else if f.usable() && f.name.to_lowercase().ends_with(".dll") { "单个 DLL" } else { "" },
                    "no": f.unusable,
                    "task": task_key(&self.name, &r.tag, &f.name),
                })).collect::<Vec<_>>(),
            })
        });
        list.collect()
    }
}

/// 下载任务的键，界面据此显示进度、取消与重试。
fn task_key(repo: &str, tag: &str, file: &str) -> String {
    format!("github-{}-{tag}-{file}", repo.to_lowercase())
}

/// 从链接或 `作者/项目` 里取出项目名。
pub fn repo_in(input: &str) -> Option<String> {
    let input = input.trim();
    let bare = ["https://", "http://"].iter().find_map(|p| input.get(..p.len()).filter(|s| s.eq_ignore_ascii_case(p)).map(|_| &input[p.len()..]));
    let rest = bare.unwrap_or(input);
    let rest = rest.strip_prefix("git@github.com:").or_else(|| {
        let (host, path) = rest.split_once('/')?;
        ["github.com", "www.github.com"].iter().any(|h| host.eq_ignore_ascii_case(h)).then_some(path)
    });
    let path = match rest {
        Some(path) => path.split(['?', '#']).next().unwrap_or(""),
        // 没有网址时只认正好两段的写法，免得把别的网站当成项目名
        None if bare.is_none() && input.matches('/').count() == 1 => input,
        None => return None,
    };
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    let (owner, repo) = (parts.next()?, parts.next()?);
    let name = format!("{owner}/{}", repo.strip_suffix(".git").unwrap_or(repo));
    // GitHub 用户名里没有点和下划线
    (is_repo(&name) && !owner.contains(['.', '_'])).then_some(name)
}

// ---------------------------------------------------------------- 有没有更新

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// 作者没写适配哪个 SPT
    Spt,
    /// 新发布里找不到现在用的这种文件
    File,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ask {
    pub why: Why,
    /// 上一个写明适配版本的发布
    pub was: String,
    pub spt: String,
}

pub struct Verdict<'a> {
    pub status: Status,
    pub target: Option<Pick<'a>>,
    pub newest: Option<(String, String)>,
    pub ask: Option<Ask>,
}

/// 某个发布里对应的文件。`file` 为空时表示作者换了文件名，要用户选。
#[derive(Clone, Copy)]
pub struct Pick<'a> {
    pub release: &'a Release,
    pub file: Option<&'a Asset>,
}

impl<'a> Pick<'a> {
    fn version(&self) -> &'a str {
        self.file.map_or(&self.release.version, |f| &f.version)
    }

    fn constraint(&self) -> &'a str {
        self.file.map_or("", |f| &f.constraint)
    }

    fn level(&self, family: &Family) -> Option<CompatLevel> {
        self.file.and_then(|f| f.level(Some(family)))
    }

    fn fits(&self, family: &Family) -> bool {
        matches!(self.level(family), Some(CompatLevel::Exact | CompatLevel::Series))
    }

    fn prerelease(&self) -> bool {
        self.release.prerelease || is_prerelease(self.version())
    }
}

/// 两个文件种类是不是同一个名字换了写法：`questingbots` 与 `danw-sptquestingbots-full`。
fn alike(a: &str, b: &str) -> bool {
    let (a, b) = (norm_key(a), norm_key(b));
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    short.len() >= 5 && long.contains(&short)
}

/// 每个发布里属于这种文件的那一个；以及最近一个换了文件名、要用户确认的发布。
fn candidates<'a>(repo: &'a Repo, kind: &str, family: Option<&Family>) -> (Vec<Pick<'a>>, Option<Pick<'a>>) {
    let same = |r: &'a Release| r.best(family, |f| f.kind == kind).map(|file| Pick { release: r, file: Some(file) });
    let list = &repo.releases;
    let mut found: Vec<Pick> = list.iter().filter_map(same).collect();
    let last = list.iter().position(|r| same(r).is_some());
    // 更早的发布里也有不含这种文件的：多半是同一个项目发布好几个模组
    let earlier = last.map(|i| &list[i + 1..]).unwrap_or_default();
    let several = earlier.iter().any(|r| same(r).is_none() && r.mains().next().is_some());
    // 附加包只和附加包比：主包出了新版、附加包没跟着出，不算换了文件名
    let addon = last.and_then(|i| same(&list[i])).and_then(|p| p.file).is_some_and(|f| is_addon(&f.name));
    // 曾经和它放在同一个发布里的，是另外的东西
    let beside: HashSet<&str> =
        list.iter().filter(|r| same(r).is_some()).flat_map(|r| &r.files).map(|f| f.kind.as_str()).collect();
    let mut renamed = None;
    for release in &list[..last.unwrap_or(list.len())] {
        let others: Vec<&Asset> =
            release.files.iter().filter(|f| f.usable() && is_addon(&f.name) == addon && !beside.contains(f.kind.as_str())).collect();
        let Some(first) = others.first().copied() else { continue };
        let single = others.len() == 1;
        let near = others.iter().any(|f| alike(&f.kind, kind));
        let known = earlier.iter().flat_map(|r| &r.files).any(|f| f.kind == first.kind);
        if !near && (known || several) {
            continue; // 别的模组的发布
        }
        let was_single = last.is_some_and(|i| list[i].mains().count() == 1);
        if single && was_single && near && !known && !several {
            found.push(Pick { release, file: Some(first) });
        } else if renamed.is_none() {
            renamed = Some(Pick { release, file: None });
        }
    }
    (found, renamed)
}

/// 约束里最早的 SPT 系列，例如 `4.0.13 || 4.1.x` → (4, 0)。
fn series(constraint: &str) -> Option<(u32, u32)> {
    let found = SPT_NUMBER.captures(constraint)?;
    Some((found[1].parse().ok()?, found[2].parse().ok()?))
}

/// 作者没写适配版本时，按前后写明的发布推断它肯定不适配这个系列：SPT 版本只会越来越新。
/// 返回据以推断的那个发布；推断不出来返回 `None`，由用户决定。
fn surely_other<'a>(list: &[Pick<'a>], open: &Pick<'a>, family: (u32, u32)) -> Option<Pick<'a>> {
    let at = open.release.published_at();
    let written = || list.iter().copied().filter_map(|p| Some((p, series(p.constraint())?)));
    // 之后发布的还在适配更旧的系列
    let after = written().filter(|(p, s)| p.release.published_at() > at && *s < family).max_by_key(|(p, _)| p.release.published_at());
    let before = last_written(list, open).and_then(|p| Some((p, series(p.constraint())?)));
    // 之前发布的已经在适配更新的系列；或者只是更旧系列上的一次小修
    let line = |v: &str| v.split(['.', '-']).take(2).collect::<Vec<_>>().join(".");
    let before = before.filter(|(p, s)| *s > family || (*s < family && line(p.version()) == line(open.version())));
    after.or(before).map(|(p, _)| p)
}

/// 在它之前最近一个写明适配版本的发布。
fn last_written<'a>(list: &[Pick<'a>], open: &Pick<'a>) -> Option<Pick<'a>> {
    let at = open.release.published_at();
    list.iter().copied().filter(|p| !p.constraint().is_empty() && p.release.published_at() <= at).max_by_key(|p| p.release.published_at())
}

/// 现在装的是 `current`，这一端该更新到哪个版本。
pub fn judge<'a>(repo: &'a Repo, kind: &str, current: &str, family: Option<&Family>) -> Verdict<'a> {
    let (list, renamed) = candidates(repo, kind, family);
    let unknown = current == UNKNOWN_VERSION || current.is_empty();
    let installed = list.iter().find(|p| !unknown && cmp_mod_version(p.version(), current).is_eq());
    let newer = |p: &Pick| {
        if unknown {
            return true;
        }
        if is_dated(current) && !is_dated(p.version()) {
            // 作者后来改用版本号了：只能比发布日期
            let day: Vec<i32> = current.split('.').take(3).filter_map(|n| n.parse().ok()).collect();
            let published: Vec<i32> = p.release.published.split(['-', 'T']).take(3).filter_map(|n| n.parse().ok()).collect();
            return published > day;
        }
        cmp_mod_version(p.version(), current) == Ordering::Greater
    };
    // 装的是正式版时，只有没有别的正式版可用才考虑预发布版
    let keep_pre = !unknown && (is_prerelease(current) || installed.is_some_and(|p| p.release.prerelease));
    let highest = |wanted: &dyn Fn(&Pick<'a>) -> bool| -> Option<Pick<'a>> {
        let all: Vec<Pick> = list.iter().copied().filter(|p| wanted(p)).collect();
        let stable: Vec<Pick> = all.iter().copied().filter(|p| !p.prerelease()).collect();
        let pool = if stable.is_empty() || keep_pre { all } else { stable };
        pool.into_iter().max_by(|a, b| cmp_mod_version(a.version(), b.version()))
    };
    let label = |p: Pick| (p.version().to_string(), p.constraint().to_string());
    let newest = highest(&|_| true).map(label);
    let Some(family) = family else { return Verdict { status: Status::Unknown, target: None, newest, ask: None } };

    let target = highest(&|p| p.fits(family)).filter(|t| {
        // 换系列时作者可能重新从小版本号编起，与 Forge 的判断一致
        newer(t) || installed.is_some_and(|i| i.level(family) == Some(CompatLevel::Other) && t.release.published_at() > i.release.published_at())
    });
    if target.is_some() {
        return Verdict { status: Status::Update, target, newest, ask: None };
    }
    // 没有写明适配的，就要看发布时间：版本号大却比装着的发布得早，是作者换过编号方式，不是新版
    let later = |p: &Pick| newer(p) && installed.is_none_or(|i| p.release.published_at() > i.release.published_at());
    let far = highest(&|p| later(p) && p.level(family) == Some(CompatLevel::Other));
    if let Some(open) = highest(&|p| p.constraint().is_empty() && later(p)) {
        let Some(other) = family.version.or(family.min).and_then(|v| surely_other(&list, &open, (v[0], v[1]))) else {
            let (was, spt) = last_written(&list, &open).map(label).unwrap_or_default();
            return Verdict { status: Status::Ask, target: Some(open), newest, ask: Some(Ask { why: Why::Spt, was, spt }) };
        };
        // 有写明的更高版本时显示那个，否则借用推断的依据
        let newest = match far.filter(|f| cmp_mod_version(f.version(), open.version()).is_ge()) {
            Some(far) => label(far),
            None => (open.version().to_string(), other.constraint().to_string()),
        };
        return Verdict { status: Status::Far, target: None, newest: Some(newest), ask: None };
    }
    if let Some(renamed) = renamed.filter(|p| later(p) && (keep_pre || !p.prerelease())) {
        let ask = Ask { why: Why::File, was: String::new(), spt: String::new() };
        return Verdict { status: Status::Ask, target: Some(renamed), newest, ask: Some(ask) };
    }
    match far {
        Some(far) => Verdict { status: Status::Far, target: None, newest: Some(label(far)), ask: None },
        None => Verdict { status: Status::Latest, target: None, newest, ask: None },
    }
}

/// 这种文件的全部发布，换成和 Forge 一样的形式，给升级 SPT 前的检查用。
pub fn plain_releases(repo: &Repo, kind: &str, family: &Family) -> Vec<crate::updates::Release> {
    let (list, _) = candidates(repo, kind, Some(family));
    list.iter()
        .map(|p| crate::updates::Release {
            version: p.version().to_string(),
            constraint: p.constraint().to_string(),
            published: p.release.published.clone(),
            ..Default::default()
        })
        .collect()
}

/// 这个项目有没有适配这个系列的发布：`Some(Some(版本))` 有，`Some(None)` 没有，`None` 看不出来。
pub fn supports(repo: &Repo, family: &Family) -> Option<Option<String>> {
    let fits = |r: &&Release| r.mains().any(|f| matches!(f.level(Some(family)), Some(CompatLevel::Exact | CompatLevel::Series)));
    if let Some(release) = repo.releases.iter().find(fits) {
        return Some(Some(release.version.clone()));
    }
    // 最新的发布没写适配哪个版本时，不能说没有
    repo.releases.first()?.mains().all(|f| !f.constraint.is_empty()).then_some(None)
}

/// 给某个 SPT 版本挑出来的发布，以及要下载的文件。
#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    pub tag: String,
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    pub published: String,
    pub page: String,
}

/// 版本跟着 SPT 走的组件（Fika）：挑这个 SPT 能用的发布里最新的。GitHub 上「最新」的那个可能是给别的系列的，
/// 例如 5.0 用的 3.0.0 出来以后，又给 4.1 出了 2.4.8。`known` 是 Forge 上写明的（版本号，适配的 SPT），比发布说明可靠。
///
/// 都没写的，先沿用同一个大版本里前一个写明的；前面也没有写明的，就按「SPT 版本只会越来越新」推断。
/// 确定没有能用的返回 `None`。
pub fn component_for(repo: &Repo, known: &[(String, String)], family: Option<&Family>) -> Option<Component> {
    let mut list: Vec<(&Release, &Asset)> =
        repo.releases.iter().filter_map(|r| Some((r, r.best(family, Asset::main)?))).collect();
    if list.iter().any(|(r, _)| !r.prerelease && !is_prerelease(&r.version)) {
        list.retain(|(r, _)| !r.prerelease && !is_prerelease(&r.version));
    }
    list.sort_by(|(a, _), (b, _)| cmp_mod_version(&b.version, &a.version));
    let pick = |i: usize| {
        let (release, file): (&Release, &Asset) = *list.get(i)?;
        Some(Component {
            tag: release.tag.clone(),
            name: file.name.clone(),
            url: file.url.clone(),
            size: file.size,
            sha256: file.sha256.clone(),
            published: release.published.clone(),
            page: release.url.clone(),
        })
    };
    let Some((family, target)) = family.and_then(|f| Some((f, f.version.or(f.min)?))) else { return pick(0) };

    let written = |(release, file): &(&Release, &Asset)| -> Option<String> {
        let on_forge = known.iter().find(|(v, _)| cmp_mod_version(v, &release.version).is_eq()).map(|(_, c)| c);
        on_forge.into_iter().chain([&file.constraint]).find(|c| !c.is_empty()).cloned()
    };
    let major = |r: &Release| r.version.split(['.', '-']).next().unwrap_or("").to_string();
    let constraints: Vec<Option<String>> = (0..list.len())
        .map(|i| list[i..].iter().take_while(|(r, _)| major(r) == major(list[i].0)).find_map(written))
        .collect();

    // 只写了同系列别的补丁时，选离得最近的：4.1.0 上用写 4.1.1 的，不用写 4.1.7 的
    let fits = constraints.iter().enumerate().filter_map(|(i, constraint)| {
        let range = parse_spt_range(constraint.as_deref()?)?;
        let gap = range.min.filter(|m| m[..2] == target[..2]).map_or(u32::MAX, |m| m[2].abs_diff(target[2]));
        match compat_level(Some(&range), Some(family))? {
            CompatLevel::Exact => Some((0, 0, i)),
            CompatLevel::Series => Some((1, gap, i)),
            CompatLevel::Other => None,
        }
    });
    if let Some((_, _, i)) = fits.min() {
        return pick(i);
    }
    let line = (target[0], target[1]);
    let about: Vec<Option<(u32, u32)>> = constraints.iter().map(|c| series(c.as_deref()?)).collect();
    let open = (0..list.len()).find(|&i| {
        constraints[i].is_none()
            && about[..i].iter().flatten().all(|s| *s > line)
            && about[i + 1..].iter().flatten().all(|s| *s < line)
    });
    pick(open?)
}

/// 检查结果里 `target` 一项。
pub fn target_json(repo: &Repo, pick: &Pick, family: Option<&Family>) -> Value {
    json!({
        "version": pick.version(),
        "constraint": pick.constraint(),
        "level": pick.file.and_then(|f| f.level(family)).map(CompatLevel::as_str),
        "published": pick.release.published,
        "size": pick.file.map_or(0, |f| f.size),
        "fika": "",
        "notes": pick.release.notes,
        "task": pick.file.map(|f| task_key(&repo.name, &pick.release.tag, &f.name)).unwrap_or_default(),
    })
}

// ---------------------------------------------------------------- 查询

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Cache {
    schema: u32,
    /// 被限制访问时，到这个时间（毫秒）之前不再请求
    limited_until: i64,
    repos: BTreeMap<String, Repo>,
}

enum Answer {
    Ok(Value),
    Missing,
    Limited(i64),
    Failed(String),
}

/// 一次查询的结果。没能查到的项目沿用缓存。
#[derive(Default)]
pub struct Found {
    /// 项目名（小写）→ 发布情况
    pub repos: BTreeMap<String, Repo>,
    /// 还在限制中时的恢复时间，毫秒；没有限制为 0
    pub limited_until: i64,
    pub warning: String,
}

/// 问一次的结果。没查成和没有要分开说。
pub enum Asked<T> {
    Ok(T),
    Missing,
    /// 到这个时间（毫秒）才能再查
    Limited(i64),
    Failed(String),
}

/// 一个发布写了什么
pub struct Note {
    pub tag: String,
    pub version: String,
    pub text: String,
    /// 不是给别的 SPT 版本的；作者没写时也算
    pub fits: bool,
}

pub struct GitHub {
    net: Arc<Net>,
    base: String,
    file: PathBuf,
    /// 读改写缓存时用
    lock: Mutex<()>,
}

impl GitHub {
    pub fn new(paths: &Paths, net: Arc<Net>) -> Arc<Self> {
        // 与 Forge 的 SPT_MM_FORGE_BASE 一样，只给 scripts/smoke-updates.js 换成本机的假接口用
        Self::with_base(paths, net, std::env::var("SPT_MM_GITHUB_BASE").unwrap_or_else(|_| API.to_string()))
    }

    pub fn with_base(paths: &Paths, net: Arc<Net>, base: String) -> Arc<Self> {
        let file = paths.data_dir.join("library").join("github-cache.json");
        Arc::new(Self { net, base, file, lock: Mutex::new(()) })
    }

    async fn load(&self) -> Cache {
        let cache: Option<Cache> = read_json_safe(&self.file).await.and_then(|v| serde_json::from_value(v).ok());
        cache.filter(|c| c.schema == SCHEMA).unwrap_or(Cache { schema: SCHEMA, ..Default::default() })
    }

    fn request(&self, path: &str) -> reqwest::RequestBuilder {
        self.net
            .api_client()
            .get(format!("{}{path}", self.base))
            .header("User-Agent", APP_UA)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .timeout(std::time::Duration::from_secs(20))
    }

    async fn get(&self, path: &str) -> Answer {
        let response = loop {
            let (request, used) = self.net.github.attach(self.request(path));
            let response = match request.send().await {
                Ok(response) => response,
                Err(err) => return Answer::Failed(describe_error(&err, "api.github.com")),
            };
            // 令牌失效了：不带令牌再查一次
            if !self.net.github.note(response.status().as_u16(), response.headers(), &used) {
                break response;
            }
        };
        let status = response.status().as_u16();
        if response.status().is_success() {
            return match response.json().await {
                Ok(value) => Answer::Ok(value),
                Err(err) => Answer::Failed(format!("GitHub 返回的内容不完整: {err}")),
            };
        }
        match (status, limited_by(status, response.headers())) {
            (404 | 451, _) => Answer::Missing,
            (_, Some(until)) => Answer::Limited(until),
            (403, _) => Answer::Failed("GitHub 拒绝了访问（HTTP 403）".into()),
            _ => Answer::Failed(format!("GitHub 返回 HTTP {status}")),
        }
    }

    /// 问 GitHub 认不认这个令牌。认的话返回（每小时次数，还剩，恢复时间毫秒）。这一问不占次数。
    pub async fn check_token(&self, token: &str) -> AppResult<(i64, i64, i64)> {
        let response = self
            .request("/rate_limit")
            .bearer_auth(token)
            .send()
            .await
            .map_err(|err| AppError::new(format!("没能连上 GitHub，令牌没有保存：{}", describe_error(&err, "api.github.com"))))?;
        match response.status().as_u16() {
            200 => {}
            401 => return Err(AppError::new(crate::gh_token::REJECTED)),
            code => return Err(AppError::new(format!("GitHub 返回 HTTP {code}，令牌没有保存，请稍后再试"))),
        }
        let value: Value = response.json().await.map_err(|err| AppError::new(format!("GitHub 返回的内容不完整: {err}")))?;
        let core = |name: &str| value["resources"]["core"][name].as_i64().unwrap_or(0);
        Ok((core("limit"), core("remaining"), core("reset").saturating_mul(1000)))
    }

    pub fn limit_text(&self, until: i64) -> String {
        self.net.github.limit_text(until)
    }

    /// 换了令牌后次数重新算，之前记下的限制作废。
    pub async fn forget_limit(&self) {
        let _guard = self.lock.lock().await;
        let mut cache = self.load().await;
        if cache.limited_until == 0 {
            return;
        }
        cache.limited_until = 0;
        if let Ok(value) = serde_json::to_value(&cache) {
            let _ = write_json_atomic(&self.file, &value).await;
        }
    }

    /// 按名称找项目，或者读已知项目的简介，给 AI 起名时参考。只用搜索接口：它的次数单独算，
    /// 不占用检查更新的那 60 次。被限制时停下，已经查到的照样返回。
    pub async fn about(&self, queries: &[String]) -> Value {
        let mut out = serde_json::Map::new();
        let mut warning = String::new();
        for query in queries.iter().map(|q| q.trim()).filter(|q| !q.is_empty()).take(8) {
            let words = if is_repo(query) { format!("repo:{query}") } else { format!("\"{}\" spt in:name,description,readme", query.replace('"', " ")) };
            let path = format!("/search/repositories?per_page=4&q={}", crate::forge::urlencode(&words));
            match self.get(&path).await {
                Answer::Ok(value) => {
                    let field = |r: &Value, name: &str| r.get(name).and_then(Value::as_str).unwrap_or("").chars().take(300).collect::<String>();
                    let list = value.get("items").and_then(Value::as_array).into_iter().flatten();
                    let found: Vec<Value> = list
                        .map(|r| json!({ "name": field(r, "full_name"), "description": field(r, "description"), "stars": r.get("stargazers_count") }))
                        .collect();
                    out.insert(query.to_string(), json!(found));
                }
                Answer::Missing => {
                    out.insert(query.to_string(), json!([]));
                }
                Answer::Limited(_) => {
                    warning = "GitHub 暂时限制了搜索次数，有些没有查到".into();
                    break;
                }
                Answer::Failed(why) => {
                    warning = why;
                    break;
                }
            }
        }
        json!({ "results": out, "warning": warning })
    }

    /// 取得这些项目的发布。`max_age_ms` 以内查过的直接用缓存。
    pub async fn repos(&self, names: &BTreeSet<String>, max_age_ms: i64) -> Found {
        let now = chrono::Utc::now().timestamp_millis();
        let cache = self.load().await;
        let old = |name: &str| cache.repos.get(name).cloned();
        let max_age = max_age_ms.max(MIN_AGE_MS);
        let stale: Vec<String> = names.iter().filter(|n| old(n).is_none_or(|r| now - r.time >= max_age)).cloned().collect();
        let mut found = Found::default();
        for name in names {
            if let Some(repo) = old(name) {
                found.repos.insert(name.clone(), repo);
            }
        }
        if cache.limited_until > now {
            // 都还新鲜时不用提醒
            found.limited_until = if stale.is_empty() { 0 } else { cache.limited_until };
            return found;
        }
        if stale.is_empty() {
            return found;
        }
        let limited = std::sync::atomic::AtomicI64::new(0);
        let seen = &limited;
        let answers: Vec<(String, Option<Answer>)> = stream::iter(stale)
            .map(|name| async move {
                // 已经被限制了，后面的不用再问
                if seen.load(std::sync::atomic::Ordering::Relaxed) > 0 {
                    return (name, None);
                }
                let answer = self.get(&format!("/repos/{name}/releases?per_page={RECENT}")).await;
                if let Answer::Limited(until) = &answer {
                    seen.store(*until, std::sync::atomic::Ordering::Relaxed);
                }
                (name, Some(answer))
            })
            .buffer_unordered(PARALLEL)
            .collect()
            .await;
        for (name, answer) in answers {
            let about = found.repos.get(&name).and_then(|r| r.about.clone());
            let repo = match answer {
                Some(Answer::Ok(value)) => Repo { about, ..Repo::of(&name, &value, now) },
                Some(Answer::Missing) => {
                    let name = found.repos.get(&name).map_or(&name, |r| &r.name).clone();
                    Repo { time: now, name, about, missing: true, releases: Vec::new() }
                }
                Some(Answer::Failed(reason)) => {
                    found.warning = reason;
                    continue;
                }
                Some(Answer::Limited(_)) | None => continue,
            };
            found.repos.insert(name, repo);
        }
        found.limited_until = limited.into_inner();
        self.save(&found).await;
        found
    }

    async fn save(&self, found: &Found) {
        let _guard = self.lock.lock().await;
        let mut cache = self.load().await;
        cache.limited_until = cache.limited_until.max(found.limited_until);
        for (name, repo) in &found.repos {
            let newer = cache.repos.get(name).is_none_or(|old| old.time <= repo.time);
            if newer {
                cache.repos.insert(name.clone(), repo.clone());
            }
        }
        if let Ok(value) = serde_json::to_value(&cache) {
            let _ = write_json_atomic(&self.file, &value).await;
        }
    }

    /// 不再关联的项目，缓存过了一个月就清掉。
    pub async fn forget_unused(&self, used: &BTreeSet<String>) {
        let _guard = self.lock.lock().await;
        let mut cache = self.load().await;
        let (before, now) = (cache.repos.len(), chrono::Utc::now().timestamp_millis());
        cache.repos.retain(|name, repo| used.contains(name) || now - repo.time < 30 * 86_400_000);
        if cache.repos.len() != before {
            if let Ok(value) = serde_json::to_value(&cache) {
                let _ = write_json_atomic(&self.file, &value).await;
            }
        }
    }

    async fn repo(&self, name: &str, max_age_ms: i64) -> (Option<Repo>, Found) {
        let key = name.to_lowercase();
        let mut found = self.repos(&BTreeSet::from([key.clone()]), max_age_ms).await;
        (found.repos.remove(&key), found)
    }

    /// 界面里粘贴了一个地址：看看这个项目发布过什么。
    pub async fn project(&self, input: &str) -> Value {
        let Some(name) = repo_in(input) else { return json!({ "status": "bad" }) };
        let (repo, found) = self.repo(&name, 0).await;
        let Some(mut repo) = repo else {
            return match found.limited_until {
                0 => json!({ "status": "error", "repo": name, "error": found.warning }),
                until => json!({ "status": "limited", "repo": name, "until": until }),
            };
        };
        if repo.missing {
            return json!({ "status": "missing", "repo": name });
        }
        // 简介只是帮用户确认没认错项目，查过一次就记着，查不到也不影响
        if repo.about.is_none() && found.limited_until == 0 {
            if let Answer::Ok(value) = self.get(&format!("/repos/{}", repo.name)).await {
                repo.about = Some(text(&value, "description").chars().take(200).collect());
                let repos = BTreeMap::from([(name.to_lowercase(), repo.clone())]);
                self.save(&Found { repos, ..Default::default() }).await;
            }
        }
        json!({
            "status": if repo.releases.is_empty() { "none" } else { "ok" },
            "repo": repo.name,
            "url": repo.page(),
            "description": repo.about.clone().unwrap_or_default(),
            "releases": repo.releases_json(),
        })
    }

    // ------------------------------------------------------------ 发布说明和文件清单

    /// 每个发布的说明，从新到旧。`family` 用来判断它是不是给别的 SPT 版本的。
    pub async fn notes(&self, name: &str, family: Option<&Family>) -> Asked<Vec<Note>> {
        let (repo, found) = self.repo(name, 3_600_000).await;
        let Some(repo) = repo else {
            return if found.limited_until > 0 { Asked::Limited(found.limited_until) } else { Asked::Failed(found.warning) };
        };
        if repo.missing {
            return Asked::Missing;
        }
        let notes = repo.releases.iter().map(|r| Note {
            tag: r.tag.clone(),
            version: r.version.clone(),
            text: r.notes.clone(),
            fits: r.mains().next().is_none() || r.mains().any(|f| f.level(family) != Some(CompatLevel::Other)),
        });
        Asked::Ok(notes.collect())
    }

    /// 仓库里的全部文件路径。`at` 是标签名，`HEAD` 是现在的。
    pub async fn files_at(&self, name: &str, at: &str) -> Asked<Vec<String>> {
        let now = chrono::Utc::now().timestamp_millis();
        let until = self.load().await.limited_until;
        if until > now {
            return Asked::Limited(until);
        }
        match self.get(&format!("/repos/{name}/git/trees/{}?recursive=1", crate::forge::urlencode(at))).await {
            Answer::Ok(value) => {
                let list = value.get("tree").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
                Asked::Ok(list.iter().filter(|f| text(f, "type") == "blob").map(|f| text(f, "path")).collect())
            }
            Answer::Missing => Asked::Missing,
            Answer::Limited(until) => {
                self.save(&Found { limited_until: until, ..Default::default() }).await;
                Asked::Limited(until)
            }
            Answer::Failed(reason) => Asked::Failed(reason),
        }
    }

    // ------------------------------------------------------------ 下载与安装

    /// 下载一个文件；同一个文件下载过、又没被改动时直接用。
    async fn fetch(
        &self,
        config: &Config,
        library: &Library,
        repo: &Repo,
        release: &Release,
        file: &Asset,
        link: &Link,
    ) -> AppResult<(PathBuf, bool)> {
        if let Some(record) = library.downloaded_file(&config.archive_dir, &link.id, &link.version, &file.name).await {
            return Ok((PathBuf::from(text(&record, "path")), true));
        }
        let dest_dir = PathBuf::from(&config.archive_dir);
        tokio::fs::create_dir_all(&dest_dir).await?;
        let saved = self
            .net
            .download(DownloadRequest {
                key: task_key(&repo.name, &release.tag, &file.name),
                label: file.name.clone(),
                url: file.url.clone(),
                page_url: release.url.clone(),
                dest_dir,
                fallback_name: split_ext(&file.name).0.to_string(),
                exact_name: None,
                mode: DownloadMode::ArchiveOrDll,
                log: None,
            })
            .await?;
        check_sha256(&saved, &file.name, &file.sha256).await?;
        let _ = library.remember_file(&config.archive_dir, link, &file.name, &saved).await;
        Ok((saved, false))
    }

    /// 下载、解压并分析一个文件，不改动游戏目录；装好后关联到这个项目。`check` 检查包里的内容。
    #[allow(clippy::too_many_arguments)]
    async fn prepare(
        &self,
        paths: &Paths,
        config: &Config,
        library: &Library,
        repo: &Repo,
        release: &Release,
        file: &Asset,
        link: &Link,
        targets: &[(Project, Option<&str>)],
        force: bool,
        check: &(dyn Fn(&Analysis) -> AppResult<()> + Send + Sync),
    ) -> AppResult<Package> {
        let (saved, reused) = self.fetch(config, library, repo, release, file, link).await?;
        let mut compat = parse_spt_range(&file.constraint);
        if let Some(compat) = &mut compat {
            compat.source = Some("GitHub 发布说明".to_string());
        }
        let fetched = Fetched {
            file: &saved,
            reused,
            version: &file.version,
            compat,
            // 包里自己写明的比发布说明准
            prefer_own_compat: true,
            cache: json!({ "forge": Value::Null, "github": { "id": link.id, "name": link.name, "version": link.version, "file": link.file } }),
            extra: link.fields(),
        };
        Package::prepare(paths, config, library, fetched, targets, force, check).await
    }

    /// 界面里选好了文件：下载，需要时接着安装。每个文件各有结果，一个失败不影响别的。
    /// `on_conflict` 为 `None` 时先查完全部文件，会覆盖其他模组的文件就返回冲突列表，一个也不装。
    #[allow(clippy::too_many_arguments)]
    pub async fn download_files(
        &self,
        paths: &Paths,
        config: &Config,
        library: &Library,
        repo: &str,
        tag: &str,
        names: &[String],
        targets: &[Project],
        force: bool,
        on_conflict: Option<OnConflict>,
    ) -> AppResult<Value> {
        // 界面刚查过，正常都在缓存里
        let (repo, _) = self.repo(repo, 3_600_000).await;
        let repo = repo.ok_or_else(|| AppError::new("没能读到这个项目的发布，请稍后重试"))?;
        let release =
            repo.releases.iter().find(|r| r.tag == tag).ok_or_else(|| AppError::new("这个版本已经不在 GitHub 上了，请重新查看"))?;
        let mut files: Vec<&Asset> = release.files.iter().filter(|f| f.usable() && names.contains(&f.name)).collect();
        if files.is_empty() {
            return Err(AppError::new("没有选择要下载的文件"));
        }
        // 附加包可能和主包装在同一个文件夹：主包最后装，这个文件夹才算主包的
        files.sort_by_key(|f| !f.extra);
        let targets: Vec<(Project, Option<&str>)> = targets.iter().map(|p| (p.clone(), None)).collect();
        let mut ready = Vec::new();
        for file in files {
            let link = Link {
                id: Source::github(&repo.name, &file.kind),
                name: repo.name.clone(),
                version: file.version.clone(),
                file: file.pattern.clone(),
            };
            let step = if targets.is_empty() {
                self.fetch(config, library, &repo, release, file, &link).await.map(|(saved, reused)| {
                    let name = saved.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    Step::Done(json!({ "ok": true, "file": name, "reused": reused }))
                })
            } else {
                self.prepare(paths, config, library, &repo, release, file, &link, &targets, force, &|_| Ok(())).await.map(|p| Step::Install(Box::new(p)))
            };
            ready.push((file, link, step));
        }
        let packages = || ready.iter().filter_map(|(.., step)| if let Ok(Step::Install(package)) = step { Some(package) } else { None });
        if on_conflict.is_none() {
            let mut scan = Scan::default();
            for package in packages().filter(|p| p.mismatch().is_none()) {
                package.scan(&mut scan, paths, &targets).await;
            }
            if !scan.groups.is_empty() {
                for package in packages() {
                    package.cleanup().await;
                }
                return Ok(json!({ "results": [], "conflicts": scan.groups }));
            }
        }
        let decided = Some(on_conflict.unwrap_or(OnConflict::Overwrite));
        let mut results = Vec::new();
        for (file, link, step) in ready {
            let outcome = match step {
                Ok(Step::Done(value)) => Ok(value),
                Ok(Step::Install(package)) => {
                    let outcome = package.install(paths, &targets, &json!({}), decided).await;
                    package.cleanup().await;
                    outcome
                }
                Err(err) => Err(err),
            };
            let mut result = outcome.unwrap_or_else(|err| json!({ "ok": false, "file": file.name, "error": err.error }));
            result["name"] = json!(file.name);
            result["id"] = json!(link.id);
            results.push(result);
        }
        results.reverse();
        Ok(json!({ "results": results }))
    }

    /// 准备好更新到指定版本要装的包，连同（端，只装哪一侧）加进 `out`；还没有改动游戏目录。
    /// 出错时已经加进去的由调用方清理。
    #[allow(clippy::too_many_arguments)]
    pub async fn prepare_update(
        &self,
        paths: &Paths,
        config: &Config,
        library: &Library,
        link: &Link,
        version: &str,
        targets: Vec<Target>,
        out: &mut Vec<(Package, Sides)>,
    ) -> AppResult<()> {
        let (name, kind) = link.id.github_parts().ok_or_else(|| AppError::new("不是 GitHub 来源"))?;
        let (repo, found) = self.repo(name, 3_600_000).await;
        let repo = repo.filter(|r| !r.missing).ok_or_else(|| {
            AppError::new(if found.limited_until > 0 { "GitHub 暂时不让查了，请稍后重试" } else { "GitHub 上找不到这个项目了" })
        })?;
        // 各端的 SPT 版本可能不同，同一个版本里要装的文件也就不同
        let mut groups: Vec<(Pick, Vec<Target>)> = Vec::new();
        for target in targets {
            let (list, _) = candidates(&repo, kind, target.family.as_ref());
            let pick = list
                .into_iter()
                .find(|p| cmp_mod_version(p.version(), version).is_eq())
                .ok_or_else(|| AppError::new(format!("GitHub 上找不到 {version} 了，请重新检查更新")))?;
            match groups.iter_mut().find(|(p, _)| p.file.map(|f| &f.name) == pick.file.map(|f| &f.name)) {
                Some((_, list)) => list.push(target),
                None => groups.push((pick, vec![target])),
            }
        }
        for (pick, targets) in groups {
            let Some(file) = pick.file else { continue };
            let next = Link {
                version: file.version.clone(),
                // 作者改了文件名、但明显是同一个：编号不变，显示新的样子
                file: file.pattern.clone(),
                name: repo.name.clone(),
                id: link.id.clone(),
            };
            let sides: Sides = targets.iter().map(|t| (t.project.clone(), t.only)).collect();
            let check = |analysis: &Analysis| keeps_both_sides(analysis, &targets);
            let package = self.prepare(paths, config, library, &repo, pick.release, file, &next, &sides, false, &check).await?;
            let mismatch = package.mismatch();
            out.push((package, sides));
            if let Some(mismatch) = mismatch {
                let fits = mismatch["modCompat"].as_str().unwrap_or("未知");
                return Err(AppError::new(format!("没有更新：压缩包里写着 {version} 适配 SPT {fits}")));
            }
        }
        Ok(())
    }
}

/// 选好的一个文件：只下载，或者已经解压好、等着安装。
enum Step {
    Done(Value),
    Install(Box<Package>),
}

/// 一个包要装到的（端，只装哪一侧）。
pub type Sides = Vec<(Project, Option<&'static str>)>;

/// 更新时的一端。
pub struct Target {
    pub project: Project,
    pub family: Option<Family>,
    /// 只装哪一侧，见 `updates::side_filter`
    pub only: Option<&'static str>,
    pub server: bool,
    pub client: bool,
}

/// 作者把一个包拆成几个时，新文件可能少了一侧。这时停下来让用户重新选，不要装成一半新一半旧。
fn keeps_both_sides(analysis: &Analysis, targets: &[Target]) -> AppResult<()> {
    let server = !analysis.server_keys.is_empty();
    let client = !analysis.client_keys.is_empty() || !analysis.patcher_keys.is_empty();
    for target in targets {
        for (had, has, side, label) in [(target.server, server, "server", "服务端"), (target.client, client, "client", "客户端")] {
            if had && !has && target.only.is_none_or(|only| only == side) {
                return Err(AppError::new(format!("新版的文件里没有{label}部分，和现在装的对不上。点「更改」重新选一下用哪个文件")));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- 模组文件里写着的项目地址

/// 框架、示例和常用库的地址：很多模组里都有，不代表模组自己的来源
const NOT_MODS: [&str; 22] = [
    "bepinex", "neighth", "pardeike", "dotnet", "monomod", "sp-tarkov", "sp-tushonka", "icsharpcode", "cysharp", "app-vnext",
    "jamesnk", "microsoft", "unity-technologies", "project-fika", "jbevain", "0xd4d", "nuget", "xunit", "serilog", "google",
    "actions", "aspnet",
];

/// 在模组自己的文件里找 GitHub 项目地址，找到唯一一个（或名称对得上的那个）才返回。
pub fn hint_in(files: &[PathBuf], names: &[String]) -> Option<String> {
    let mut seen: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for file in files {
        let Ok(bytes) = std::fs::read(file) else { continue };
        for repo in repos_in_bytes(&bytes) {
            seen.entry(repo.to_lowercase()).or_insert((repo, 0)).1 += 1;
        }
    }
    let mut list: Vec<(String, usize)> = seen.into_values().collect();
    if list.len() > 1 {
        list.retain(|(repo, _)| names.iter().any(|n| alike(repo.split('/').nth(1).unwrap_or(""), n)));
    }
    match list.as_slice() {
        [(repo, _)] => Some(repo.clone()),
        _ => None,
    }
}

/// .NET 程序集里，代码中的文字是 UTF-16，程序集信息里的是 UTF-8，两种都要找。
fn repos_in_bytes(bytes: &[u8]) -> Vec<String> {
    static ADDRESS: Lazy<regex::bytes::Regex> = Lazy::new(|| {
        let hosts = ["github.com/", "raw.githubusercontent.com/"];
        let wide = |host: &str| host.chars().map(|c| format!(r"{}\x00", regex::escape(&c.to_string()))).collect::<String>();
        let list: Vec<String> = hosts.iter().flat_map(|h| [regex::escape(h), wide(h)]).collect();
        regex::bytes::Regex::new(&format!("(?-u){}", list.join("|"))).expect("内置正则")
    });
    let mut out = Vec::new();
    for found in ADDRESS.find_iter(bytes) {
        let step = if found.as_bytes().ends_with(&[0]) { 2 } else { 1 };
        let path: String = bytes[found.end()..]
            .chunks_exact(step)
            .take(140)
            .take_while(|c| c.iter().skip(1).all(|b| *b == 0))
            .map(|c| char::from(c[0]))
            .take_while(|c| c.is_ascii_alphanumeric() || "-_./".contains(*c))
            .collect();
        let mut parts = path.split('/');
        let (Some(owner), Some(repo)) = (parts.next(), parts.next()) else { continue };
        let name = format!("{owner}/{}", repo.trim_end_matches('.').trim_end_matches(".git"));
        if is_repo(&name) && !owner.contains(['.', '_']) && !NOT_MODS.contains(&owner.to_lowercase().as_str()) {
            out.push(name);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat::project_family;

    /// （标签，说明，发布日期，文件名）；日期越靠后越新
    fn repo(name: &str, releases: &[(&str, &str, &str, &[&str])]) -> Repo {
        let list: Vec<Value> = releases
            .iter()
            .map(|(tag, body, day, files)| {
                json!({
                    "tag_name": tag, "name": "", "body": body, "published_at": format!("{day}T00:00:00Z"),
                    "html_url": format!("https://github.com/{name}/releases/tag/{tag}"),
                    "assets": files.iter().map(|f| json!({ "name": f, "size": 10, "browser_download_url": "" })).collect::<Vec<_>>(),
                })
            })
            .collect();
        Repo::of(name, &Value::Array(list), 0)
    }

    fn verdict(repo: &Repo, kind: &str, current: &str, spt: &str) -> (Status, String, String) {
        let v = judge(repo, kind, current, project_family(spt).as_ref());
        let target = v.target.map(|p| p.file.map_or(format!("{}?", p.version()), |f| f.name.clone())).unwrap_or_default();
        (v.status, target, v.newest.map(|(version, spt)| format!("{version} {spt}")).unwrap_or_default())
    }

    /// 2026-12-31 的真实情况：5.0 用的 3.0.0 出来以后，又给 4.1 出了 2.4.8，「最新」的并不适合 5.0
    #[test]
    fn components_follow_the_spt_version() {
        let plugin = repo("project-fika/Fika-Plugin", &[
            ("v2.4.8", "# Compatible with EFT 0.16.9.40743", "2026-12-31", &["Fika.Release.2.4.8.zip"]),
            ("v3.0.0", "- Updated to SPT 5.0.0", "2026-12-22", &["Fika.Release.3.0.0.zip"]),
            ("v2.4.7", "# Compatible with EFT 0.16.9.40743", "2026-12-19", &["Fika.Release.2.4.7.zip"]),
            ("v2.4.6", "", "2026-10-15", &["Fika.Release.2.4.6.zip"]),
            ("v2.4.0", "- Updated to SPT 4.1.X", "2026-08-03", &["Fika.Release.2.4.0.zip"]),
            ("v2.3.9", "", "2026-07-28", &["Fika.Release.2.3.9.zip"]),
        ]);
        let known: Vec<(String, String)> = [("2.4.8", "~4.1.0"), ("3.0.0", "~5.0.0"), ("2.4.7", "~4.1.7"), ("2.4.6", "~4.1.3"), ("2.4.0", "~4.1.1"), ("2.3.9", "~4.0.13")]
            .map(|(v, c)| (v.to_string(), c.to_string()))
            .to_vec();
        let pick = |repo: &Repo, known: &[(String, String)], spt: &str| {
            component_for(repo, known, project_family(spt).as_ref()).map(|c| c.tag).unwrap_or_default()
        };
        for (spt, tag) in [("4.1.5", "v2.4.8"), ("4.1.0", "v2.4.8"), ("5.0.1", "v3.0.0"), ("4.0.13", "v2.3.9"), ("5.1.0", ""), ("", "v3.0.0")] {
            assert_eq!(pick(&plugin, &known, spt), tag, "SPT {spt}");
        }
        // 2.4.8 还没登记到 Forge 时，沿用 2.4.7 的约束：4.1.5 用 2.4.6，4.1.7 才用它
        assert_eq!((pick(&plugin, &known[1..], "4.1.5"), pick(&plugin, &known[1..], "4.1.7")), ("v2.4.6".into(), "v2.4.8".into()));
        // 只写了同系列别的补丁：选离得最近的
        assert_eq!(pick(&plugin, &known[1..], "4.1.0"), "v2.4.0");
        // 连不上 Forge 时靠发布说明
        for (spt, tag) in [("4.1.5", "v2.4.8"), ("5.0.1", "v3.0.0"), ("4.0.13", "v2.3.9"), ("5.1.0", "")] {
            assert_eq!(pick(&plugin, &[], spt), tag, "没有 Forge，SPT {spt}");
        }

        // Headless 不在 Forge 上，4.0 时的发布从没写过 SPT
        let headless = repo("project-fika/Fika-Headless", &[
            ("v2.0.0", "- Updated to SPT 5.0.0\r\n- Requires Fika 3.0.0", "2026-12-22", &["Fika.Headless.2.0.0.zip"]),
            ("v1.5.4", "- Cleaned up references", "2026-12-19", &["Fika.Headless.1.5.4.zip"]),
            ("v1.5.0", "- Updated to SPT 4.1.X", "2026-08-03", &["Fika.Headless.1.5.0.zip"]),
            ("v1.4.15", "- less CPU usage", "2026-07-15", &["Fika.Headless.1.4.15.zip"]),
            ("v1.4.14", "", "2026-07-05", &["Fika.Headless.1.4.14.zip"]),
        ]);
        for (spt, tag) in [("5.0.1", "v2.0.0"), ("4.1.7", "v1.5.4"), ("4.0.13", "v1.4.15"), ("5.1.0", "")] {
            assert_eq!(pick(&headless, &[], spt), tag, "Headless，SPT {spt}");
        }
        // 换了大版本却没写适配哪个：不沿用旧大版本的，按先后推断是给更新的 SPT 的
        let silent = repo("a/b", &[("v2.0.0", "", "2026-12-22", &["b-2.0.0.zip"]), ("v1.5.0", "SPT 4.1", "2026-08-03", &["b-1.5.0.zip"])]);
        assert_eq!((pick(&silent, &[], "5.0.0"), pick(&silent, &[], "4.1.5")), ("v2.0.0".into(), "v1.5.0".into()));
        // 有正式版时不选预发布版
        let beta = repo("a/c", &[("v2.0.0-beta1", "SPT 4.1", "2026-12-22", &["c-2.0.0.zip"]), ("v1.5.0", "SPT 4.1", "2026-08-03", &["c-1.5.0.zip"])]);
        assert_eq!(pick(&beta, &[], "4.1.5"), "v1.5.0");
    }

    /// 都取自真实项目的标签
    #[test]
    fn versions_are_found_in_tags() {
        for (tag, version) in [
            ("v1.7.0-spt-4.0", "1.7.0"),
            ("v1.0.1-SPT.4.0.13-StorageBands", "1.0.1"),
            ("SPT-RamCleanerInterval-v1.0.0-SPT.4.0.13", "1.0.0"),
            ("v.1.10.1H1", "1.10.1-h1"),
            ("v1.10-H4", "1.10-h4"),
            ("1.2.0-rc2", "1.2.0-rc2"),
            ("v4.1.0-Test4", "4.1.0-test4"),
            ("v4.1.0-hotfix", "4.1.0-hotfix"),
            ("1.6.2a", "1.6.2a"),
            ("311.3.1", "311.3.1"),
            ("0.3.1.3", "0.3.1.3"),
            ("v7", "7"),
        ] {
            assert_eq!(version_of_tag(tag).as_deref(), Some(version), "{tag}");
        }
        for tag in ["latest", "nightly", "SPT-4.0.13", "2025-05-01"] {
            assert_eq!(version_of_tag(tag), None, "{tag}");
        }
        assert!(cmp_mod_version("4.1.0-hotfix", "4.1.0").is_gt() && cmp_mod_version("1.10.1-h1", "1.10.1").is_gt());
        assert!(!is_prerelease("4.1.0-hotfix") && is_prerelease("4.1.0-test4"));
    }

    #[test]
    fn spt_versions_are_found_and_mod_versions_are_not_mistaken_for_them() {
        for (text, constraint) in [
            ("v1.7.0-spt-4.0", "4.0.x"),
            ("Blackout_3.2.1_SPT4.0.13", "4.0.13"),
            ("Realism-Mod-1.6.4-SPT-3.11.0", "3.11.0"),
            ("Fontaine-FOV-Fix-v4.1.0-SPT-v4.1.x", "4.1.x"),
            ("1.2.0 for SPT 4.0 / 4.1", "4.0.x || 4.1.x"),
            ("Compatible with SPT 4.1.0 - 4.1.6", "4.1.0 || 4.1.6"),
            // 模组自己的版本、只写了大版本的，都不算
            ("SPT-LootingBots-1.4.2", ""),
            ("SPT-1.2.0", ""),
            ("Fix-v4.0.1-SPT-v4.x.x", ""),
            ("MoreBots-4.1.0", ""),
        ] {
            assert_eq!(constraint_in(text), constraint, "{text}");
            assert!(constraint.is_empty() || parse_spt_range(constraint).is_some(), "{constraint}");
        }
        assert_eq!(constraint_in_notes("Updated for SPT 4.1.3. Tested on SPT 4.1.5"), "4.1.x");
        assert_eq!(constraint_in_notes("Updated for SPT 4.1. If you are on SPT 4.0 use 1.2.0"), "", "提到两个系列时不猜");
    }

    #[test]
    fn the_same_file_is_recognised_across_versions() {
        let kinds = |names: &[&str]| names.iter().map(|n| shape_of(n).0).collect::<BTreeSet<_>>();
        for same in [
            &["Blackout_4.1.1.zip", "Blackout_3.2.1_SPT4.0.13.zip", "Blackout_3.0.0.7z"][..],
            &["DynamicMaps-0.3.4-b6d8bf85.zip", "DynamicMaps-0.3.2-55669364.zip"],
            &["SVM.Server.Value.Modifier1.11.1.zip", "SVM.Server.Value.Modifier1.10H4.zip"],
            &["SAIN-4.1.3.zip", "SAIN-4.1.0-Hotfix.zip", "SAIN-4.1.0-TestBuild4.zip"],
            &["Realism-Mod-1.6.0-SPT-3.11.0-Test-5.zip", "Realism-Mod-1.6.4-SPT-3.11.0.zip"],
            &["spt-vagabond_083_release.zip", "spt-vagabond_071.zip"],
            &["StorageBands-v1.0.1-SPT.4.0.13.zip", "StorageBands-SPT.4.1.6-v1.2.0.zip"],
        ] {
            assert_eq!(kinds(same).len(), 1, "{same:?} → {:?}", kinds(same));
        }
        assert_eq!(kinds(&["MoreBots-1.2.1.zip", "MoreBots-FikaSync-1.2.1.zip"]).len(), 2);
        assert_eq!(shape_of("MoreBots-1.2.1-SPT4.1.zip"), ("morebots".into(), "MoreBots-*.zip".into()));
        assert_eq!(shape_of("1.2.0.zip").0, "");
        assert_eq!(words("QBFikaSync-Debug.DLL"), ["qb", "fika", "sync", "debug", "dll"]);
    }

    #[test]
    fn files_are_sorted_into_usable_extra_and_unusable() {
        let r = repo("a/b", &[("1.2.1", "", "2026-12-01", &[
            "MoreBots-1.2.1.zip", "MoreBotsFikaSync-1.2.1.zip", "MoreBots-Debug.dll", "MoreBots-src.zip", "Setup.exe", "SHA256SUMS.txt",
            "MoreBots-1.2.1-linux.zip",
        ])]);
        let list = &r.releases_json()[0]["files"];
        let seen: Vec<(&str, bool, &str)> =
            list.as_array().unwrap().iter().map(|f| (f["key"].as_str().unwrap(), f["extra"] == json!(true), f["no"].as_str().unwrap())).collect();
        assert_eq!(seen, [
            ("morebots", false, ""),
            ("morebotsfikasync", true, ""),
            ("morebots-debug", false, "调试用的文件"),
            ("morebots-src", false, "源代码"),
            ("setup", false, "安装程序，不能当模组装"),
            ("morebots-linux", false, "不是 Windows 版"),
        ]);
        // 整个项目就是给 Fika 用的：不能全算成附加包
        let fika = repo("a/b", &[("1.0.0", "", "2026-12-01", &["FikaDynamicAI-1.0.0.zip"])]);
        assert!(fika.releases[0].files[0].main());
        // 只有源码的发布不列出来
        assert!(repo("a/b", &[("1.0.0", "", "2026-12-01", &["notes.txt"])]).releases.is_empty());
    }

    #[test]
    fn written_versions_update_and_unwritten_ones_ask() {
        let r = repo("a/b", &[
            ("1.5.0", "", "2026-12-20", &["Big-1.5.0.zip"]),
            ("1.4.0", "For SPT 4.1", "2026-08-01", &["Big-1.4.0.zip"]),
            ("1.3.0", "For SPT 4.0", "2026-02-01", &["Big-1.3.0.zip"]),
        ]);
        assert_eq!(verdict(&r, "big", "1.3.0", "4.1.5").1, "Big-1.4.0.zip", "先更新到写明适配的");
        assert_eq!(verdict(&r, "big", "1.4.0", "4.1.5").0, Status::Ask);
        let ask = judge(&r, "big", "1.4.0", project_family("4.1.5").as_ref()).ask.unwrap();
        assert_eq!((ask.why, ask.was.as_str(), ask.spt.as_str()), (Why::Spt, "1.4.0", "4.1.x"));
        // 之前的发布已经在适配更新的系列，后面没写的也不会回头适配旧的
        assert_eq!(verdict(&r, "big", "1.3.0", "4.0.13"), (Status::Far, String::new(), "1.5.0 4.1.x".into()));
        assert_eq!(verdict(&r, "big", "1.5.0", "4.1.5").0, Status::Latest);
        assert_eq!(verdict(&r, "big", UNKNOWN_VERSION, "4.1.5").1, "Big-1.4.0.zip");
        assert_eq!(verdict(&r, "big", "1.3.0", "").0, Status::Unknown);
    }

    #[test]
    fn silence_after_an_older_series_is_not_taken_as_an_answer() {
        // 1.8.0 其实是给 4.0 的，作者没写：上一个写明的还是 3.11，不能就此说它不适配
        let r = repo("a/b", &[
            ("1.8.0", "", "2025-11-03", &["Way-1.8.0.zip"]),
            ("1.7.1", "", "2025-06-19", &["Way-1.7.1.zip"]),
            ("1.7.0", "SPT 3.11", "2025-04-04", &["Way-1.7.0.zip"]),
        ]);
        assert_eq!(verdict(&r, "way", "1.7.1", "4.0.13").0, Status::Ask);
        // 只是 1.7.0 的小修，肯定还是 3.11 的
        let r = repo("a/b", &[("1.7.1", "", "2025-06-19", &["Way-1.7.1.zip"]), ("1.7.0", "SPT 3.11", "2025-04-04", &["Way-1.7.0.zip"])]);
        assert_eq!(verdict(&r, "way", "1.7.0", "4.0.13"), (Status::Far, String::new(), "1.7.1 3.11.x".into()));
        // 很早以前按 SPT 版本编号的包，版本号大也不是新版
        let r = repo("a/b", &[("3.0.0", "SPT 4.0", "2026-03-15", &["Quick-3.0.0.zip"]), ("old", "", "2024-09-01", &["Quick-3.9.8.zip"])]);
        assert_eq!(verdict(&r, "quick", "3.0.0", "4.0.13").0, Status::Latest);
    }

    #[test]
    fn parallel_series_and_variants_pick_the_right_file() {
        let r = repo("a/b", &[
            ("v4.1.1", "SPT 4.1", "2026-08-30", &["Blackout_4.1.1.zip"]),
            ("v3.2.1", "", "2026-08-27", &["Blackout_3.2.1_SPT4.0.13.zip"]),
        ]);
        assert_eq!(verdict(&r, "blackout", "3.0.0", "4.0.13").1, "Blackout_3.2.1_SPT4.0.13.zip");
        assert_eq!(verdict(&r, "blackout", "3.0.0", "4.1.5").1, "Blackout_4.1.1.zip");
        let r = repo("a/b", &[("2.0.0", "", "2026-08-30", &["Foo-2.0.0-SPT4.0.zip", "Foo-2.0.0-SPT4.1.zip"])]);
        assert_eq!(verdict(&r, "foo", "1.0.0", "4.0.13").1, "Foo-2.0.0-SPT4.0.zip");
        assert_eq!(verdict(&r, "foo", "1.0.0", "4.1.5").1, "Foo-2.0.0-SPT4.1.zip");
    }

    #[test]
    fn renamed_files_are_followed_only_when_it_is_obvious() {
        let old = ("1.2.0", "SPT 4.1", "2026-10-24", &["QuestingBots-1.2.0.7z"][..]);
        // 都只有一个文件，名字也对得上
        let r = repo("a/b", &[("1.3.0", "SPT 4.1", "2026-12-21", &["DanW-SPTQuestingBots-1.3.0.zip"]), old]);
        assert_eq!(verdict(&r, "questingbots", "1.2.0", "4.1.5"), (Status::Update, "DanW-SPTQuestingBots-1.3.0.zip".into(), "1.3.0 4.1.x".into()));
        // 拆成了几个：让用户选
        let r = repo("a/b", &[("1.3.0", "SPT 4.1", "2026-12-21", &["DanW-QuestingBots-Full-1.3.0.zip", "DanW-QuestingBots-Lite-1.3.0.zip"]), old]);
        assert_eq!((verdict(&r, "questingbots", "1.2.0", "4.1.5").0, verdict(&r, "questingbots", "1.2.0", "4.1.5").1), (Status::Ask, "1.3.0?".into()));
        // 名字对不上，但项目里一直只有这一个模组
        let r = repo("a/b", &[("1.3.0", "SPT 4.1", "2026-12-21", &["Brainy-1.3.0.zip"]), old]);
        assert_eq!(verdict(&r, "questingbots", "1.2.0", "4.1.5").1, "1.3.0?");
        // 附加包没跟着主包出新版
        let r = repo("a/b", &[
            ("1.3.0", "SPT 4.1", "2026-12-21", &["QuestingBots-1.3.0.7z"]),
            ("1.2.0", "SPT 4.1", "2026-10-24", &["QuestingBots-1.2.0.7z", "QuestingBotsFikaSync-1.2.0.7z"]),
        ]);
        assert_eq!(verdict(&r, "questingbotsfikasync", "1.2.0", "4.1.5").0, Status::Latest);
    }

    #[test]
    fn other_mods_of_the_same_project_are_left_alone() {
        let r = repo("a/b", &[
            ("v1.1.0-SPT.4.0.13-Store", "", "2026-12-06", &["CornerStore-v1.1.0-SPT.4.0.13.zip"]),
            ("v3.0.0-SPT.4.0.13-Brand", "", "2026-11-06", &["BrandNew-v3.0.0-SPT.4.0.13.zip"]),
            ("v1.0.0-SPT.4.0.13-Fov", "", "2026-09-21", &["SamFov-v1.0.0-SPT.4.0.13.zip"]),
            ("v1.0.0-SPT.4.0.13-Store", "", "2026-09-08", &["CornerStore-v1.0.0-SPT.4.0.13.zip"]),
        ]);
        assert_eq!(verdict(&r, "samfov", "1.0.0", "4.0.13").0, Status::Latest);
        assert_eq!(verdict(&r, "cornerstore", "1.0.0", "4.0.13").1, "CornerStore-v1.1.0-SPT.4.0.13.zip");
        // 一次发布两个模组，各有各的版本号
        let r = repo("a/b", &[("release-9", "SPT 4.1", "2026-12-06", &["Alpha-1.2.0.zip", "Bravo-3.4.0.zip"])]);
        let versions: Vec<&str> = r.releases[0].files.iter().map(|f| f.version.as_str()).collect();
        assert_eq!(versions, ["1.2.0", "3.4.0"]);
    }

    #[test]
    fn projects_without_versions_use_the_release_date() {
        let r = repo("a/b", &[
            ("latest", "SPT 4.1", "2026-12-20", &["Foo.zip"]),
            ("build", "SPT 4.1", "2026-11-02", &["Foo.zip"]),
        ]);
        assert_eq!(r.releases[0].version, "2026.12.20");
        assert_eq!(verdict(&r, "foo", "2026.11.2", "4.1.5").0, Status::Update);
        // 后来改用版本号了，按发布日期比
        let r = repo("a/b", &[("1.0.0", "SPT 4.1", "2026-12-24", &["Foo-1.0.0.zip"])]);
        assert_eq!(verdict(&r, "foo", "2026.12.20", "4.1.5").0, Status::Update);
        assert_eq!(verdict(&r, "foo", "2026.12.24", "4.1.5").0, Status::Latest);
    }

    #[test]
    fn prereleases_stay_opt_in() {
        let mut r = repo("a/b", &[("2.0.0", "SPT 4.1", "2026-12-20", &["Foo-2.0.0.zip"]), ("1.0.0", "SPT 4.1", "2026-11-02", &["Foo-1.0.0.zip"])]);
        r.releases[0].prerelease = true;
        assert_eq!(verdict(&r, "foo", "1.0.0", "4.1.5").0, Status::Latest);
        r.releases[1].prerelease = true;
        assert_eq!(verdict(&r, "foo", "1.0.0", "4.1.5").0, Status::Update, "装着的就是预发布版");
    }

    #[test]
    fn project_addresses_are_read_from_many_forms() {
        for input in [
            "https://github.com/Owner/Repo.Name", "github.com/Owner/Repo.Name/", "http://www.github.com/Owner/Repo.Name.git",
            "https://GitHub.com/Owner/Repo.Name/releases/tag/v1#x", "Owner/Repo.Name", "git@github.com:Owner/Repo.Name.git",
            " https://github.com/Owner/Repo.Name?tab=readme ",
        ] {
            assert_eq!(repo_in(input).as_deref(), Some("Owner/Repo.Name"), "{input}");
        }
        for input in ["", "hello", "github.com/Owner", "https://gitlab.com/a/b", "gitlab.com/a", "https://forge.sp-tarkov.com/mod/791", "a/b/c", "../.."] {
            assert_eq!(repo_in(input), None, "{input}");
        }
    }

    #[test]
    fn a_project_address_inside_mod_files_is_found() {
        let dir = std::env::temp_dir().join(format!("spt-github-hint-{}", crate::util::uid()));
        std::fs::create_dir_all(&dir).unwrap();
        let put = |name: &str, data: Vec<u8>| {
            std::fs::write(dir.join(name), data).unwrap();
            dir.join(name)
        };
        let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let names = ["More Bots".to_string()];
        let one = put("a.dll", [b"MZ..".to_vec(), wide("https://github.com/Tac/MoreBotsAPI.git"), b"\0Khttps://github.com/BepInEx/BepInEx\0".to_vec()].concat());
        assert_eq!(hint_in(std::slice::from_ref(&one), &names).as_deref(), Some("Tac/MoreBotsAPI"));
        // 还提到别的项目时，只认名称对得上的
        let two = put("package.json", br#"{"url":"https://github.com/Someone/Library"}"#.to_vec());
        assert_eq!(hint_in(&[one, two.clone()], &names).as_deref(), Some("Tac/MoreBotsAPI"));
        assert_eq!(hint_in(&[two], &names).as_deref(), Some("Someone/Library"));
        assert_eq!(hint_in(&[put("b.dll", b"MZ github.com/sp-tarkov/server-mod-examples".to_vec())], &names), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
