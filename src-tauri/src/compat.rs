//! SPT 版本兼容判断 —— 与 public/compat.js 保持逐行等价。

use crate::error::AppResult;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Range {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<[u32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<[u32; 3]>,
    #[serde(rename = "minExclusive", default)]
    pub min_exclusive: bool,
    #[serde(rename = "maxExclusive", default)]
    pub max_exclusive: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Compat {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<[u32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<[u32; 3]>,
    #[serde(rename = "minExclusive", default)]
    pub min_exclusive: bool,
    #[serde(rename = "maxExclusive", default)]
    pub max_exclusive: bool,
    #[serde(default)]
    pub ranges: Vec<Range>,
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl Compat {
    pub fn as_range(&self) -> Range {
        Range {
            min: self.min,
            max: self.max,
            min_exclusive: self.min_exclusive,
            max_exclusive: self.max_exclusive,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Family {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<[u32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<[u32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<[u32; 3]>,
}

pub fn cmp_ver(a: [u32; 3], b: [u32; 3]) -> i64 {
    for i in 0..3 {
        if a[i] != b[i] {
            return a[i] as i64 - b[i] as i64;
        }
    }
    0
}

static DASH_RANGE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(\d+(?:\.\d+){0,2})\s+-\s+(\d+(?:\.\d+){0,2})").unwrap());
/// 预发布 / 构建后缀（5.0.0-beta、5.0.0-BE1、>=5.0.0-0、+构建号）按同号正式版处理：已安装的测试构建也只识别到 x.y.z。
static TOKEN: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"([~^]|>=|<=|>|<|=)?\s*[vV]?(\d+|[xX*])(?:\.(\d+|[xX*]))?(?:\.(\d+|[xX*]))?(?:-(?:[A-Za-z][0-9A-Za-z-]*|0)(?:\.[0-9A-Za-z-]+)*)?(?:\+[0-9A-Za-z.-]+)?").unwrap()
});
static EXACT: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^(\d+)\.(\d+)\.(\d+)(?:\s*-\s*[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]*)?$").unwrap());
static FAMILY: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^(\d+)\.(\d+)\.x$").unwrap());
static NUM: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\d+$").unwrap());
static WILD: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[xX*]$").unwrap());

/// 解析 SPT 版本约束字符串，无法解析时返回 None。
pub fn parse_spt_range(text: &str) -> Option<Compat> {
    let label = text.trim().to_string();
    if label.is_empty() {
        return None;
    }
    let mut ranges: Vec<Range> = Vec::new();
    for raw_branch in label.split("||") {
        let mut range = Range::default();
        let branch = DASH_RANGE.replace_all(raw_branch.trim(), ">=$1 <=$2").to_string();
        let mut end = 0usize;
        let mut count = 0usize;
        for caps in TOKEN.captures_iter(&branch) {
            let whole = caps.get(0).unwrap();
            if !branch[end..whole.start()].chars().all(|c| c.is_whitespace() || c == ',') {
                return None;
            }
            end = whole.end();
            count += 1;
            let parts: [Option<&str>; 3] = [
                caps.get(2).map(|m| m.as_str()),
                caps.get(3).map(|m| m.as_str()),
                caps.get(4).map(|m| m.as_str()),
            ];
            let mut length = 3usize;
            for (i, part) in parts.iter().enumerate() {
                if part.is_none() || WILD.is_match(part.unwrap()) {
                    length = i;
                    break;
                }
            }
            for value in parts.iter().skip(length).flatten() {
                if !WILD.is_match(value) {
                    return None;
                }
            }
            let v: [u32; 3] = [
                parts[0].filter(|x| NUM.is_match(x)).and_then(|x| x.parse().ok()).unwrap_or(0),
                parts[1].filter(|x| NUM.is_match(x)).and_then(|x| x.parse().ok()).unwrap_or(0),
                parts[2].filter(|x| NUM.is_match(x)).and_then(|x| x.parse().ok()).unwrap_or(0),
            ];
            let op = caps.get(1).map(|m| m.as_str()).unwrap_or("=");
            if length == 0 {
                if op != "=" {
                    return None;
                }
                continue;
            }
            let next: [u32; 3] = if length < 2 {
                [v[0] + 1, 0, 0]
            } else {
                [v[0], v[1] + 1, 0]
            };
            let lower = |range: &mut Range, value: [u32; 3], exclusive: bool| {
                let c = match range.min {
                    Some(cur) => cmp_ver(value, cur),
                    None => 1,
                };
                if c > 0 {
                    range.min = Some(value);
                    range.min_exclusive = exclusive;
                } else if c == 0 && exclusive {
                    range.min_exclusive = true;
                }
            };
            let upper = |range: &mut Range, value: [u32; 3], exclusive: bool| {
                let c = match range.max {
                    Some(cur) => cmp_ver(value, cur),
                    None => -1,
                };
                if c < 0 {
                    range.max = Some(value);
                    range.max_exclusive = exclusive;
                } else if c == 0 && exclusive {
                    range.max_exclusive = true;
                }
            };
            match op {
                "~" | "^" => {
                    lower(&mut range, v, false);
                    if op == "~" {
                        upper(&mut range, next, true);
                    } else {
                        let i = if v[0] != 0 {
                            0
                        } else if v[1] != 0 {
                            1
                        } else {
                            length.saturating_sub(1)
                        };
                        let mut hi = v;
                        hi[i] += 1;
                        for part in hi.iter_mut().skip(i + 1) {
                            *part = 0;
                        }
                        upper(&mut range, hi, true);
                    }
                }
                ">=" => lower(&mut range, v, false),
                ">" => {
                    if length < 3 {
                        lower(&mut range, next, false);
                    } else {
                        lower(&mut range, v, true);
                    }
                }
                "<" => upper(&mut range, v, true),
                "<=" => {
                    if length < 3 {
                        upper(&mut range, next, true);
                    } else {
                        upper(&mut range, v, false);
                    }
                }
                _ => {
                    lower(&mut range, v, false);
                    if length < 3 {
                        upper(&mut range, next, true);
                    } else {
                        upper(&mut range, v, false);
                    }
                }
            }
        }
        if count == 0 || !branch[end..].trim().is_empty() {
            return None;
        }
        ranges.push(range);
    }
    if ranges.is_empty() {
        return None;
    }
    let first = ranges[0].clone();
    Some(Compat {
        min: first.min,
        max: first.max,
        min_exclusive: first.min_exclusive,
        max_exclusive: first.max_exclusive,
        ranges,
        label,
        source: None,
    })
}

/// 探测到的 SPT 版本 / 系列。
pub fn project_family(text: &str) -> Option<Family> {
    if let Some(caps) = EXACT.captures(text) {
        return Some(Family {
            version: Some([
                caps[1].parse().ok()?,
                caps[2].parse().ok()?,
                caps[3].parse().ok()?,
            ]),
            min: None,
            max: None,
        });
    }
    if let Some(caps) = FAMILY.captures(text) {
        let major: u32 = caps[1].parse().ok()?;
        let minor: u32 = caps[2].parse().ok()?;
        return Some(Family {
            version: None,
            min: Some([major, minor, 0]),
            max: Some([major, minor + 1, 0]),
        });
    }
    None
}

fn range_fits(target_version: [u32; 3], r: &Range) -> bool {
    let lower_ok = match r.min {
        None => true,
        Some(min) => {
            let c = cmp_ver(target_version, min);
            c > 0 || (c == 0 && !r.min_exclusive)
        }
    };
    let upper_ok = match r.max {
        None => true,
        Some(max) => {
            let c = cmp_ver(target_version, max);
            c < 0 || (c == 0 && !r.max_exclusive)
        }
    };
    lower_ok && upper_ok
}

/// None = 无法判定，Some(false) = 明确不兼容。
pub fn compat_fits(compat: Option<&Compat>, target: Option<&Family>) -> Option<bool> {
    let (compat, target) = (compat?, target?);
    let ranges: Vec<Range> = if compat.ranges.is_empty() {
        vec![compat.as_range()]
    } else {
        compat.ranges.clone()
    };
    if target.version.is_none() {
        let t_min = target.min?;
        let t_max = target.max?;
        let possible = ranges.iter().any(|r| {
            let upper_ok = match r.max {
                None => true,
                Some(max) => cmp_ver(max, t_min) > 0 || (!r.max_exclusive && cmp_ver(max, t_min) == 0),
            };
            let lower_ok = match r.min {
                None => true,
                Some(min) => cmp_ver(min, t_max) < 0,
            };
            upper_ok && lower_ok
        });
        return if possible { None } else { Some(false) };
    }
    let version = target.version?;
    Some(ranges.iter().any(|r| range_fits(version, r)))
}

/// 同系列兼容级别。SPT 同一 x.y 系列内的补丁版本通常互相兼容（如 4.1.0 ~ 4.1.6、4.0.0 ~ 4.0.14），
/// Forge 的 `filter[spt_version]=4.1.x` 也按系列返回模组，所以只有跨系列才算真正不兼容。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CompatLevel {
    /// 约束覆盖目标的具体补丁版本
    Exact,
    /// 不覆盖目标补丁版本，但覆盖同一 x.y 系列的其它补丁；目标只知道系列（如 4.1.x）时也归为此级
    Series,
    /// 与目标所在系列完全不相交（跨系列，如 4.0.x / 5.0.x 的模组装到 4.1）
    Other,
}

impl CompatLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            CompatLevel::Exact => "exact",
            CompatLevel::Series => "series",
            CompatLevel::Other => "other",
        }
    }
}

/// 目标所在系列的半开区间 [x.y.0, x.(y+1).0)。
fn series_bounds(target: &Family) -> Option<([u32; 3], [u32; 3])> {
    match target.version {
        Some(v) => Some(([v[0], v[1], 0], [v[0], v[1] + 1, 0])),
        None => Some((target.min?, target.max?)),
    }
}

/// 约束区间与半开区间 [lo, hi) 是否相交。
fn range_intersects(r: &Range, lo: [u32; 3], hi: [u32; 3]) -> bool {
    let upper_ok = match r.max {
        None => true,
        Some(max) => cmp_ver(max, lo) > 0 || (!r.max_exclusive && cmp_ver(max, lo) == 0),
    };
    let lower_ok = match r.min {
        None => true,
        Some(min) => cmp_ver(min, hi) < 0,
    };
    upper_ok && lower_ok
}

/// 按「同系列即可用」判断兼容级别；None = 约束或目标版本未知。
pub fn compat_level(compat: Option<&Compat>, target: Option<&Family>) -> Option<CompatLevel> {
    let (compat, target) = (compat?, target?);
    let ranges: Vec<Range> = if compat.ranges.is_empty() {
        vec![compat.as_range()]
    } else {
        compat.ranges.clone()
    };
    if let Some(version) = target.version {
        if ranges.iter().any(|r| range_fits(version, r)) {
            return Some(CompatLevel::Exact);
        }
    }
    let (lo, hi) = series_bounds(target)?;
    if ranges.iter().any(|r| range_intersects(r, lo, hi)) {
        Some(CompatLevel::Series)
    } else {
        Some(CompatLevel::Other)
    }
}

/// "4.1.5" / "4.1.x" / "4.1" → "4.1.x"。
pub fn series_label(version: &str) -> Option<String> {
    let v = norm_ver(version)?;
    Some(format!("{}.{}.x", v[0], v[1]))
}

impl Compat {
    /// 全部区间；只有一段时 `ranges` 可能是空的。
    pub fn all_ranges(&self) -> Vec<Range> {
        if self.ranges.is_empty() {
            vec![self.as_range()]
        } else {
            self.ranges.clone()
        }
    }
}

pub fn compat_label(compat: Option<&Compat>) -> String {
    let Some(c) = compat else { return "未知".to_string() };
    if !c.label.is_empty() {
        return c.label.clone();
    }
    match (c.min, c.max) {
        (Some(min), Some(max)) => format!("{} ~ {}", join(min), join(max)),
        (Some(min), None) => format!("≥{}", join(min)),
        _ => "未知".to_string(),
    }
}

pub fn join(v: [u32; 3]) -> String {
    format!("{}.{}.{}", v[0], v[1], v[2])
}

pub fn norm_ver(value: &str) -> Option<[u32; 3]> {
    static VER: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(\d+)\.(\d+)(?:\.(\d+))?").unwrap());
    let caps = VER.captures(value)?;
    Some([
        caps[1].parse().ok()?,
        caps[2].parse().ok()?,
        caps.get(3).and_then(|m| m.as_str().parse().ok()).unwrap_or(0),
    ])
}

/// 从 package.json 列表或压缩包文件名推断兼容版本。
pub fn detect_compat(archive_name: &str, pkgs: &[serde_json::Value]) -> Option<Compat> {
    for pkg in pkgs {
        let candidate = pkg
            .get("sptVersion")
            .or_else(|| pkg.get("spt"))
            .or_else(|| pkg.get("tarkovVersion"));
        let Some(candidate) = candidate else { continue };
        let text = match candidate {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Object(_) => candidate
                .get("version")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            _ => String::new(),
        };
        if let Some(mut parsed) = parse_spt_range(&text) {
            parsed.source = Some("package.json".to_string());
            return Some(parsed);
        }
    }
    static FILE_VER: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)spt[\s_\-]*?(\d+)\.(\d+)(?:\.(\d+))?").unwrap()
    });
    let caps = FILE_VER.captures(archive_name)?;
    let major: u32 = caps[1].parse().ok()?;
    let minor: u32 = caps[2].parse().ok()?;
    if let Some(patch) = caps.get(3) {
        let patch: u32 = patch.as_str().parse().ok()?;
        let value = [major, minor, patch];
        return Some(Compat {
            min: Some(value),
            max: Some(value),
            min_exclusive: false,
            max_exclusive: false,
            ranges: vec![Range { min: Some(value), max: Some(value), min_exclusive: false, max_exclusive: false }],
            label: join(value),
            source: Some("文件名".to_string()),
        });
    }
    let min = [major, minor, 0];
    let max = [major, minor + 1, 0];
    Some(Compat {
        min: Some(min),
        max: Some(max),
        min_exclusive: false,
        max_exclusive: true,
        ranges: vec![Range { min: Some(min), max: Some(max), min_exclusive: false, max_exclusive: true }],
        label: format!("{major}.{minor}.x"),
        source: Some("文件名".to_string()),
    })
}

/// 供命令层直接调用：把约束对象序列化为前端期望的形状（含 label）。
pub fn compat_json(compat: &Compat) -> AppResult<serde_json::Value> {
    let mut value = serde_json::to_value(compat)?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "label".to_string(),
            serde_json::Value::String(compat_label(Some(compat))),
        );
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(constraint: &str, target: &str) -> Option<CompatLevel> {
        compat_level(parse_spt_range(constraint).as_ref(), project_family(target).as_ref())
    }

    #[test]
    fn compat_level_treats_same_series_as_usable() {
        assert_eq!(level("~4.1.0", "4.1.5"), Some(CompatLevel::Exact));
        // 文件名或约束写死了别的补丁版本：同系列，通常可用
        assert_eq!(level("4.1.3", "4.1.5"), Some(CompatLevel::Series));
        assert_eq!(level(">=4.1.6", "4.1.5"), Some(CompatLevel::Series));
        assert_eq!(level("4.0.0 - 4.0.14", "4.0.13"), Some(CompatLevel::Exact));
        // 跨系列：4.0 / 5.0 的模组装到 4.1
        assert_eq!(level("~4.0.0", "4.1.5"), Some(CompatLevel::Other));
        assert_eq!(level("~5.0.0", "4.1.5"), Some(CompatLevel::Other));
        assert_eq!(level("<4.1.0", "4.1.5"), Some(CompatLevel::Other));
        assert_eq!(level("~5.0.0", "5.0.0"), Some(CompatLevel::Exact));
        // 目标只知道系列
        assert_eq!(level("4.1.3", "4.1.x"), Some(CompatLevel::Series));
        assert_eq!(level("4.1.3", "4.0.x"), Some(CompatLevel::Other));
        assert_eq!(level("", "4.1.5"), None);
        assert_eq!(level("~4.1.0", "未知"), None);
    }

    #[test]
    fn prerelease_constraints_and_versions() {
        assert_eq!(level("~5.0.0-beta", "5.0.0"), Some(CompatLevel::Exact));
        assert_eq!(level(">=5.0.0-0", "5.0.0"), Some(CompatLevel::Exact));
        assert_eq!(level("5.0.0-BE1", "5.0.0"), Some(CompatLevel::Exact));
        assert_eq!(level("^5.0.0-alpha.3+build.7", "5.0.0"), Some(CompatLevel::Exact));
        assert_eq!(level("~5.0.0-beta", "4.1.6"), Some(CompatLevel::Other));
        assert_eq!(level("5.0.0-BLEEDINGEDGEMODS", "5.0.0 - BE1"), Some(CompatLevel::Exact));
        // 不带空格的连字符区间仍然无法解析，不能被当成预发布吞掉
        assert!(parse_spt_range("4.0.0-4.0.14").is_none());
        assert!(parse_spt_range("4.0.0 - 4.0.14").is_some());
        assert_eq!(project_family("5.0.0-BLEEDINGEDGE").and_then(|f| f.version), Some([5, 0, 0]));
    }

    #[test]
    fn series_label_from_versions() {
        assert_eq!(series_label("4.1.5").as_deref(), Some("4.1.x"));
        assert_eq!(series_label("5.0.x").as_deref(), Some("5.0.x"));
        assert_eq!(series_label("abc"), None);
    }

    #[test]
    fn filename_tag_for_5_0_is_parsed() {
        let c = detect_compat("SomeMod-spt5.0.0.zip", &[]).expect("spt5.0.0 tag");
        assert_eq!(c.label, "5.0.0");
        assert_eq!(compat_level(Some(&c), project_family("5.0.0").as_ref()), Some(CompatLevel::Exact));
        assert_eq!(compat_level(Some(&c), project_family("4.1.6").as_ref()), Some(CompatLevel::Other));
    }
}
