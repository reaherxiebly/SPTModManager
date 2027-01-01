//! 升级 SPT 之前的检查：装着的模组换到新版 SPT 后还能不能用。
//!
//! 只读取发布信息，不改动任何文件。已关联来源的按来源判断；没关联的按名称找同名模组，
//! 结果标明是猜的。升级本身由用户自己进行（见 `installer.rs`）。

use crate::compat::{cmp_ver, compat_level, parse_spt_range, project_family, series_label, Compat, CompatLevel, Family};
use crate::error::{AppError, AppResult};
use crate::forge::Forge;
use crate::github::{self, GitHub};
use crate::links::UNKNOWN_VERSION;
use crate::paths::Paths;
use crate::source::Source;
use crate::updates::{best_for, cmp_mod_version, is_prerelease, known_releases, suggest, Release};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Arc;

/// 联机组件的来源：升级后能不能联机看它有没有适配的发布
const FIKA_REPO: &str = "project-fika/fika-plugin";
/// Forge 上的 Project Fika。那里写明了每个版本适配哪些 SPT，比发布说明可靠
const FIKA_FORGE: &str = "2326";
/// 这么久以内查过的不再联网，毫秒
const MAX_AGE_MS: i64 = 30 * 60_000;

/// 升级后这个模组怎么样。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Fate {
    /// 装着的版本就能用
    Ok,
    /// 要换成另一个版本
    Up,
    /// 还没有适配的版本
    No,
    /// 判断不了，要用户决定
    Ask,
}

/// 判断的依据，界面据此写说明。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// 作者写明适配
    Written,
    /// 同一系列内升级，照常可用
    Series,
    /// 作者只写了下限，没有提到新系列
    Open,
    /// 有新版，但没写适配哪个 SPT
    Blank,
    /// 作者的发布都只适配别的系列
    Other,
    /// 不知道来源
    Unlinked,
    /// 来源上已经找不到，或这次没能查到
    Unread,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    Yes,
    /// 范围包含新系列，但没有写上限：作者写的时候新系列还没出
    Open,
    No,
    Unknown,
}

fn fit(compat: Option<&Compat>, family: &Family) -> Fit {
    match compat_level(compat, Some(family)) {
        None => Fit::Unknown,
        Some(CompatLevel::Other) => Fit::No,
        Some(_) => {
            let Some(low) = family.version.or(family.min).map(|v| [v[0], v[1], 0]) else { return Fit::Unknown };
            let ranges = compat.map(Compat::all_ranges).unwrap_or_default();
            // 只看确实包含新系列的那几段
            let written = ranges.iter().any(|r| match (r.min, r.max) {
                (min, Some(max)) => {
                    let above = cmp_ver(max, low) > 0 || (cmp_ver(max, low) == 0 && !r.max_exclusive);
                    above && min.is_none_or(|m| cmp_ver(m, [low[0], low[1] + 1, 0]) < 0)
                }
                (Some(min), None) => cmp_ver(min, low) >= 0 && cmp_ver(min, [low[0], low[1] + 1, 0]) < 0,
                (None, None) => false,
            });
            if written {
                Fit::Yes
            } else {
                Fit::Open
            }
        }
    }
}

pub struct Outlook<'a> {
    pub fate: Fate,
    pub why: Why,
    /// 升级后该装哪个版本；`Ok` 时为空
    pub target: Option<&'a Release>,
    /// 来源上最新的版本
    pub newest: Option<&'a Release>,
}

/// 现在装的是 `current`，升级到 `family` 后怎么样。`releases` 按发布时间从新到旧排列；
/// `local` 是模组文件自己写的适配版本；`same` 表示升级前后是同一系列。
pub fn outlook<'a>(releases: &'a [Release], current: &str, local: Option<&Compat>, family: &Family, same: bool) -> Outlook<'a> {
    let known = current != UNKNOWN_VERSION && !current.is_empty();
    let is_current = |r: &Release| known && cmp_mod_version(&r.version, current).is_eq();
    let fit_of = |r: &Release| fit(parse_spt_range(&r.constraint).as_ref(), family);
    let highest = |wanted: &dyn Fn(&Release) -> bool| -> Option<&'a Release> {
        let all: Vec<&Release> = releases.iter().filter(|r| wanted(r)).collect();
        let stable: Vec<&Release> = all.iter().copied().filter(|r| !is_prerelease(&r.version)).collect();
        let pool = if stable.is_empty() { all } else { stable };
        pool.into_iter().max_by(|a, b| cmp_mod_version(&a.version, &b.version))
    };
    let newest = highest(&|_| true);
    let say = |fate, why, target| Outlook { fate, why, target, newest };

    // 来源上写的比模组文件里的准；两边都没有才算不知道
    let mine = match releases.iter().find(|r| is_current(r)).map(fit_of) {
        Some(f) if f != Fit::Unknown => f,
        _ => fit(local, family),
    };
    if mine == Fit::Yes {
        return say(Fate::Ok, Why::Written, None);
    }
    if same && mine != Fit::No {
        return say(Fate::Ok, Why::Series, None);
    }
    if let Some(target) = highest(&|r| fit_of(r) == Fit::Yes) {
        return say(Fate::Up, Why::Written, Some(target));
    }
    if mine == Fit::Open {
        return say(Fate::Ask, Why::Open, None);
    }
    if let Some(open) = highest(&|r| fit_of(r) == Fit::Open) {
        return say(Fate::Ask, Why::Open, Some(open));
    }
    let newer = |r: &Release| !known || cmp_mod_version(&r.version, current).is_gt();
    if let Some(blank) = highest(&|r| fit_of(r) == Fit::Unknown && (newer(r) || (is_current(r) && mine == Fit::Unknown))) {
        return say(Fate::Ask, Why::Blank, Some(blank).filter(|r| !is_current(r)));
    }
    if releases.is_empty() {
        return say(Fate::Ask, Why::Unread, None);
    }
    say(Fate::No, Why::Other, None)
}

/// 要检查的一个模组。同一个模组装在几个位置的由界面合成一项。
pub struct Installed {
    /// 界面用来对回列表的标识，原样返回
    pub tag: String,
    pub name: String,
    pub key: String,
    pub version: String,
    pub source: Option<Source>,
    pub compat: Option<Compat>,
}

/// Fika 有没有能在这个系列上用的版本，返回最新的那个。
fn fika_for(releases: &[Release], family: &Family) -> Option<String> {
    let best = best_for(releases, Some(family))?;
    (fit(parse_spt_range(&best.constraint).as_ref(), family) == Fit::Yes).then(|| best.version.clone())
}

/// 检查升级到 `version` 后这些模组的情况。`from` 是现在的 SPT 版本，`fika` 表示正在使用 Fika。
pub async fn check(
    paths: &Paths,
    forge: &Arc<Forge>,
    github: &GitHub,
    version: &str,
    from: &str,
    mods: Vec<Installed>,
    fika: bool,
) -> AppResult<Value> {
    let family = project_family(version).ok_or_else(|| AppError::new(format!("无法识别的 SPT 版本：{version}")))?;
    let same = series_label(version).is_some_and(|s| series_label(from).as_deref() == Some(s.as_str()));

    // 没关联的按名称找。同一系列内升级不需要，免得白白联网
    let lost: Vec<(String, String, String)> = mods
        .iter()
        .filter(|m| !same && m.source.is_none())
        .map(|m| (m.tag.clone(), m.name.clone(), m.key.clone()))
        .collect();
    let guesses = if lost.is_empty() { json!({}) } else { suggest(forge, lost).await };
    let source_of = |m: &Installed| -> Option<(Source, bool)> {
        if let Some(source) = &m.source {
            return Some((source.clone(), false));
        }
        Some((Source::Forge(guesses.get(&m.tag)?.get("id")?.as_u64()?), true))
    };
    let sources: Vec<Option<(Source, bool)>> = mods.iter().map(source_of).collect();

    let ids: BTreeSet<u64> = sources.iter().flatten().filter_map(|(s, _)| s.forge_id()).collect();
    let mut repos: BTreeSet<String> =
        sources.iter().flatten().filter_map(|(s, _)| Some(s.github_parts()?.0.to_string())).collect();
    let on_forge: Vec<Release> = match fika {
        true => {
            let list = forge.versions(FIKA_FORGE).await.unwrap_or_default();
            list.iter().map(Release::of).filter(|r| !r.version.is_empty()).collect()
        }
        false => Vec::new(),
    };
    // Forge 上查不到时才问 GitHub，省下有限的次数
    if fika && on_forge.is_empty() {
        repos.insert(FIKA_REPO.to_string());
    }
    // 最近几个版本里没有适配新系列的，或看不到现在装的那个版本时，取全部版本再判断
    let deeper = |id: u64, list: &[Release]| {
        let fits = list.iter().any(|r| fit(parse_spt_range(&r.constraint).as_ref(), &family) == Fit::Yes);
        let seen = mods.iter().zip(&sources).filter(|(_, s)| matches!(s, Some((Source::Forge(x), _)) if *x == id)).all(|(m, _)| {
            m.compat.is_some() || list.iter().any(|r| cmp_mod_version(&r.version, &m.version).is_eq())
        });
        !fits || !seen
    };
    let ((known, warning), found) =
        tokio::join!(known_releases(paths, forge, &ids, MAX_AGE_MS, &deeper), github.repos(&repos, MAX_AGE_MS));

    let rows: Vec<Value> = mods
        .iter()
        .zip(&sources)
        .map(|(m, source)| {
            let mut row = json!({ "tag": m.tag });
            let from_github: Vec<Release>;
            let mut releases: &[Release] = &[];
            if let Some((source, guess)) = source {
                row["id"] = json!(source);
                row["guess"] = json!(guess);
                if let Some(k) = source.forge_id().and_then(|id| known.get(&id)) {
                    releases = &k.releases;
                    row["name"] = json!(k.name);
                    row["url"] = json!(k.url);
                    row["category"] = json!(k.category);
                } else if let Some((repo, kind)) = source.github_parts() {
                    if let Some(repo) = found.repos.get(repo) {
                        from_github = github::plain_releases(repo, kind, &family);
                        releases = &from_github;
                        row["name"] = json!(repo.name);
                        row["url"] = json!(repo.page());
                    }
                }
            }
            let mut out = outlook(releases, &m.version, m.compat.as_ref(), &family, same);
            // 说不准的原因是压根不知道来源，而不是来源上没有
            if out.why == Why::Unread && source.is_none() {
                out.why = Why::Unlinked;
            }
            let brief = |r: &Release| json!({ "version": r.version, "constraint": r.constraint, "published": r.published, "fika": r.fika });
            row["fate"] = json!(out.fate);
            row["why"] = json!(out.why);
            row["target"] = json!(out.target.map(brief));
            row["newest"] = json!(out.newest.map(brief));
            let current = releases.iter().find(|r| cmp_mod_version(&r.version, &m.version).is_eq()).map(|r| r.constraint.clone());
            row["constraint"] = json!(current.filter(|c| !c.is_empty()).or_else(|| m.compat.as_ref().map(|c| c.label.clone())).unwrap_or_default());
            row
        })
        .collect();
    let fika = fika.then(|| {
        let state = match on_forge.is_empty() {
            true => found.repos.get(FIKA_REPO).and_then(|repo| github::supports(repo, &family)),
            false => Some(fika_for(&on_forge, &family)),
        };
        json!({ "ok": state.as_ref().map(|s| s.is_some()), "version": state.flatten() })
    });
    let limited = found.limited_until > 0;
    let notes: Vec<String> = [warning, found.warning].into_iter().filter(|w| !w.is_empty()).collect();
    Ok(json!({
        "version": version,
        "from": from,
        "same": same,
        "mods": rows,
        "fika": fika,
        "warning": notes.join("；"),
        "githubLimited": limited,
        "checkedAt": chrono::Utc::now().timestamp_millis(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(version: &str, constraint: &str) -> Release {
        Release { version: version.into(), constraint: constraint.into(), ..Default::default() }
    }

    /// 2026-12-31 Forge 上的真实约束
    #[test]
    fn fika_support_is_read_from_forge() {
        let list = [release("2.4.8", "~4.1.0"), release("3.0.0", "~5.0.0"), release("2.4.7", "~4.1.7"), release("2.3.9", "~4.0.13")];
        let at = |spt: &str| fika_for(&list, &project_family(spt).unwrap());
        assert_eq!((at("4.1.7"), at("5.0.1")), (Some("2.4.8".to_string()), Some("3.0.0".to_string())));
        assert_eq!(at("5.1.0"), None);
    }

    fn seen(list: &[Release], current: &str, local: &str, to: &str, same: bool) -> (Fate, Why, String) {
        let (family, local) = (project_family(to).unwrap(), parse_spt_range(local));
        let o = outlook(list, current, local.as_ref(), &family, same);
        (o.fate, o.why, o.target.map(|r| r.version.clone()).unwrap_or_default())
    }

    #[test]
    fn written_constraints_decide() {
        let list = [release("2.0.0", "~5.0.0"), release("1.1.0", "~4.1.0"), release("1.0.0", "4.1.0 - 5.0.9")];
        assert_eq!(seen(&list, "1.1.0", "", "5.0.0", false), (Fate::Up, Why::Written, "2.0.0".into()));
        assert_eq!(seen(&list, "1.0.0", "", "5.0.0", false), (Fate::Ok, Why::Written, String::new()));
        assert_eq!(seen(&list, "2.0.0", "", "5.0.0", false).0, Fate::Ok);
        assert_eq!(seen(&list[1..2], "1.1.0", "", "5.0.0", false), (Fate::No, Why::Other, String::new()));
        // 装着的版本不明时，有适配的就换上
        assert_eq!(seen(&list, "?", "", "5.0.0", false), (Fate::Up, Why::Written, "2.0.0".into()));
    }

    #[test]
    fn an_open_lower_bound_is_not_a_promise() {
        let list = [release("1.1.0", ">=4.1.0")];
        assert_eq!(seen(&list, "1.1.0", "", "5.0.0", false), (Fate::Ask, Why::Open, String::new()));
        assert_eq!(seen(&list, "1.1.0", "", "4.1.6", true).0, Fate::Ok);
        // 下限就是新系列的，算写明
        assert_eq!(seen(&[release("2.0.0", ">=5.0.0")], "1.0.0", "4.1.5", "5.0.0", false).0, Fate::Up);
        // 写了上限、包含新系列的，也算写明
        assert_eq!(seen(&[release("1.1.0", ">=4.1.0 <6.0.0")], "1.1.0", "", "5.0.0", false).0, Fate::Ok);
        assert_eq!(seen(&[release("1.1.0", "*")], "1.1.0", "", "5.0.0", false).1, Why::Open);
    }

    #[test]
    fn same_series_keeps_working() {
        assert_eq!(seen(&[], "1.0.0", "4.1.3", "4.1.6", true).0, Fate::Ok);
        assert_eq!(seen(&[], "", "", "4.1.6", true), (Fate::Ok, Why::Series, String::new()));
        // 本来就不适配这个系列的，升级补丁版本也不会变好
        assert_eq!(seen(&[release("0.9.0", "~4.0.0")], "0.9.0", "", "4.1.6", true).0, Fate::No);
    }

    #[test]
    fn unknown_is_left_to_the_user() {
        assert_eq!(seen(&[], "1.0.0", "4.1.5", "5.0.0", false), (Fate::Ask, Why::Unread, String::new()));
        let list = [release("1.2.0", ""), release("1.1.0", "~4.1.0")];
        assert_eq!(seen(&list, "1.1.0", "", "5.0.0", false), (Fate::Ask, Why::Blank, "1.2.0".into()));
        // 没写适配的就是现在装的这个：没有可以换的版本
        assert_eq!(seen(&list, "1.2.0", "", "5.0.0", false), (Fate::Ask, Why::Blank, String::new()));
        // 模组文件里写明只适配旧系列，来源上也没有更新的
        assert_eq!(seen(&list, "1.2.0", "4.1.5", "5.0.0", false).0, Fate::No);
    }

    #[test]
    fn prereleases_only_when_nothing_else_fits() {
        let list = [release("2.1.0-beta", "~5.0.0"), release("2.0.0", "~5.0.0"), release("1.0.0", "~4.1.0")];
        assert_eq!(seen(&list, "1.0.0", "", "5.0.0", false).2, "2.0.0");
        assert_eq!(seen(&[list[0].clone(), list[2].clone()], "1.0.0", "", "5.0.0", false).2, "2.1.0-beta");
    }
}
