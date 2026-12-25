//! 模组自带的中文，以及 F12 译文管不到的文字。
//!
//! 自带中文有两种：设置文件里本来就是中文；模组目录里有中文语言文件，跟着游戏语言走。
//! 另外有些模组的窗口是自己画的，文字写在程序里，F12 的译文对它不起作用，要告诉用户。

use super::{is_han, Cfg, DllInfo, Setting};
use once_cell::sync::Lazy;
use regex::Regex;
use std::io::Read;
use std::path::Path;

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("内置正则")
}

/// 文件名或文件夹名写着是中文：`zh`、`zh-CN`、`Dictionary-zh-CN`、`SAIN.schinese`、`简体中文`
static NAME: Lazy<Regex> = Lazy::new(|| {
    regex(concat!(
        r"(?i)^(?:.*[._\- ])?(?:zh(?:[-_]?(?:cn|hans|hant|chs|cht|sg|tw|hk))*|chs|cht|[st]?chinese",
        r"|chinese[-_ ]?(?:simplified|traditional)|(?:simplified|traditional)[-_ ]?chinese|[简繁][体體]中文|中文)$",
    ))
});
/// 游戏自己用 `ch` 表示中文；单看这两个字母不可靠，要放在语言目录里才算
static SHORT: Lazy<Regex> = Lazy::new(|| regex(r"(?i)^(?:ch|cn)$"));
static PLACE: Lazy<Regex> = Lazy::new(|| regex(r"(?i)locale|locali[sz]|lang|translat|i18n|l10n"));
static TEXT: Lazy<Regex> =
    Lazy::new(|| regex(r"(?i)\.(?:json[c5]?|txt|ini|xml|xaml|lang|[ct]sv|toml|ya?ml|po|resx|properties)$"));
/// 说明文档和代码托管用的文件，不是模组读的
static ASIDE: Lazy<Regex> = Lazy::new(|| regex(r"(?i)^(?:docs?|examples?|\.github|\.vscode|node_modules)$"));

/// 看路径像不像中文语言文件。仓库里的文件清单只有路径，也用这个判断。
pub(super) fn lang_path(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    let Some((file, dirs)) = parts.split_last() else { return false };
    if !TEXT.is_match(file) || dirs.iter().any(|d| ASIDE.is_match(d)) {
        return false;
    }
    let stem = file.rsplit_once('.').map_or(*file, |(stem, _)| stem);
    let placed = dirs.iter().any(|d| PLACE.is_match(d));
    let named = |name: &str| NAME.is_match(name) || (placed && SHORT.is_match(name));
    named(stem) || (placed && dirs.last().is_some_and(|d| named(d)))
}

/// 文件里真的有中文。只看开头一段，够判断了。
pub(super) fn has_chinese(path: &Path) -> bool {
    const LOOK: u64 = 256 * 1024;
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(LOOK).read_to_end(&mut bytes));
    read.is_ok() && String::from_utf8_lossy(&bytes).chars().filter(|c| is_han(*c)).take(8).count() == 8
}

// ---------------------------------------------------------------- 程序里的文字

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn u32_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// .NET 程序集里代码用到的文字（元数据的 `#US` 堆）。读不懂的一律当作没有。
pub(super) fn strings_in(bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let Some(root) = bytes.windows(4).position(|w| w == b"BSJB") else { return out };
    let Some(heap) = heap_of(bytes, root) else { return out };
    let mut at = 1;
    while let Some(first) = heap.get(at).map(|b| *b as usize) {
        let byte = |i: usize| heap.get(at + i).map_or(0, |b| *b as usize);
        let (len, head) = match first {
            _ if first & 0x80 == 0 => (first, 1),
            _ if first & 0xC0 == 0x80 => (((first & 0x3F) << 8) | byte(1), 2),
            _ => (((first & 0x1F) << 24) | (byte(1) << 16) | (byte(2) << 8) | byte(3), 4),
        };
        at += head;
        let Some(text) = heap.get(at..at + len) else { break };
        at += len;
        // 最后一个字节是标记，不是文字
        let units: Vec<u16> = text.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        if !units.is_empty() {
            out.push(String::from_utf16_lossy(&units));
        }
    }
    out
}

fn heap_of(bytes: &[u8], root: usize) -> Option<&[u8]> {
    let mut at = root + 16 + u32_at(bytes, root + 12)? + 2;
    let count = u16_at(bytes, at)?;
    at += 2;
    for _ in 0..count.min(16) {
        let (offset, size) = (u32_at(bytes, at)?, u32_at(bytes, at + 4)?);
        let name = bytes.get(at + 8..)?.iter().take(32).position(|b| *b == 0)?;
        if &bytes[at + 8..at + 8 + name] == b"#US" {
            return bytes.get(root + offset..root + offset + size);
        }
        at += 8 + (name / 4 + 1) * 4;
    }
    None
}

/// 像是写在窗口上给人看的一句英文，不是日志、类型名或路径
fn is_phrase(text: &str) -> bool {
    static LINE: Lazy<Regex> = Lazy::new(|| regex(r"^[A-Z][A-Za-z0-9 ,.'()%:+&!?-]{2,60}$"));
    static LOG: Lazy<Regex> = Lazy::new(|| {
        regex(r"(?i)fail|null|error|exception|n't|not found|patch|detected|load(?:ing|ed)|warning|, [a-z]\w*\.|: ?$")
    });
    let text = text.trim_end();
    text.contains(' ') && text.chars().any(|c| c.is_ascii_lowercase()) && LINE.is_match(text) && !LOG.is_match(text)
}

/// 窗口上的英文，以及全部文字里有多少条是中文。
pub(super) fn window_texts(strings: &[String]) -> (Vec<String>, usize) {
    let mut phrases: Vec<String> = strings.iter().filter(|s| is_phrase(s)).cloned().collect();
    phrases.sort();
    phrases.dedup();
    (phrases, strings.iter().filter(|s| s.chars().any(is_han)).count())
}

/// 少于这么多句就当作只是零星提示，不值得提醒
const MIN_PHRASES: usize = 40;

/// 打开模组自己那个英文窗口的按键；没有这种窗口时返回 `None`。
///
/// 宁可漏掉也不误报：要有自己画的窗口、有打开它的快捷键，并且去掉 F12 里已有的文字以后还剩很多英文。
pub(super) fn window_key(info: &DllInfo, cfg: &Cfg) -> Option<String> {
    static OPENS: Lazy<Regex> =
        Lazy::new(|| regex(r"(?i)\b(?:editor|menu|window|gui|panel|interface|overlay|config(?:uration)?)\b"));
    if info.phrases.len() < MIN_PHRASES {
        return None;
    }
    let known: Vec<&str> = cfg.settings.iter().flat_map(|s| [s.category.as_str(), &s.key, &s.about]).collect();
    let left = info.phrases.iter().filter(|p| !known.iter().any(|k| k.contains(p.trim()))).count();
    if left < MIN_PHRASES || info.han * 3 > left {
        return None;
    }
    let shortcut = |s: &&Setting| {
        matches!(s.kind.as_str(), "KeyboardShortcut" | "KeyCode") && (OPENS.is_match(&s.key) || OPENS.is_match(&s.about))
    };
    cfg.settings.iter().filter(shortcut).find_map(|s| key_name(&s.value))
}

/// 设置文件里主键写在前面（`F6 + LeftControl`），给人看时修饰键在前。
fn key_name(value: &str) -> Option<String> {
    let mut keys: Vec<&str> = value.split('+').map(str::trim).filter(|k| !k.is_empty()).collect();
    if keys.is_empty() || keys[0].eq_ignore_ascii_case("none") || keys.iter().any(|k| k.len() > 20) {
        return None;
    }
    keys.rotate_left(1);
    let plain = |k: &str| match k {
        "LeftControl" | "RightControl" => "Ctrl".to_string(),
        "LeftShift" | "RightShift" => "Shift".to_string(),
        "LeftAlt" | "RightAlt" => "Alt".to_string(),
        _ => k.to_string(),
    };
    Some(keys.into_iter().map(plain).collect::<Vec<_>>().join(" + "))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// 只有 `#US` 堆的假程序集
    pub fn heap(strings: &[&str]) -> Vec<u8> {
        let mut us = vec![0u8];
        for text in strings {
            let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let len = units.len() + 1;
            if len < 0x80 {
                us.push(len as u8);
            } else {
                us.extend([0x80 | (len >> 8) as u8, len as u8]);
            }
            us.extend(units);
            us.push(0);
        }
        let mut out = b"BSJB\x01\x00\x01\x00\0\0\0\0\x04\0\0\0v4.0\0\0\x01\0".to_vec();
        out.extend(36u32.to_le_bytes());
        out.extend((us.len() as u32).to_le_bytes());
        out.extend(b"#US\0");
        assert_eq!(out.len(), 36);
        out.extend(us);
        out
    }

    #[test]
    fn language_files_are_told_by_path() {
        for yes in [
            "localized/zh.json",
            "db/CustomLocales/ch.json",
            "assets/database/locales/global/ch.json",
            "Languages/Chinese/Dictionary-zh-CN.xaml",
            "locales/zh-CN/strings.txt",
            "SAIN.zh_CN.json",
            "ZhCN.tsv",
            "lang/简体中文.ini",
            r"Localization\schinese.json",
        ] {
            assert!(lang_path(yes), "{yes}");
        }
        for no in [
            "localized/en.json",
            "locales/global/cz.json",
            "ch.json",
            "bundles/cn/a.json",
            "README.zh-CN.md",
            "docs/zh.json",
            "chair.json",
            "zh.dll",
            "",
        ] {
            assert!(!lang_path(no), "{no}");
        }
    }

    #[test]
    fn reads_the_text_inside_an_assembly() {
        let long = "很长的一句".repeat(40);
        let bytes = [b"MZ....".to_vec(), heap(&["Clear Bot Types", "清空", &long])].concat();
        assert_eq!(strings_in(&bytes), vec!["Clear Bot Types".to_string(), "清空".into(), long]);
        assert!(strings_in(b"MZ no metadata").is_empty());
        assert!(strings_in(&bytes[..30]).is_empty(), "截断的文件不能崩溃");
    }

    #[test]
    fn a_window_needs_text_and_a_key() {
        let words: Vec<String> = (0..60).map(|n| format!("Window option number {n}")).collect();
        let (phrases, han) = window_texts(&words);
        let info = DllInfo { phrases, han, ..DllInfo::default() };
        let set = |key: &str, about: &str, value: &str| Setting {
            key: key.into(),
            about: about.into(),
            kind: "KeyboardShortcut".into(),
            value: value.into(),
            ..Setting::default()
        };
        let cfg = |settings: Vec<Setting>| Cfg { guid: "g".into(), settings };
        assert_eq!(window_key(&info, &cfg(vec![set("Open Editor Shortcut", "", "F6")])).as_deref(), Some("F6"));
        assert_eq!(window_key(&info, &cfg(vec![set("Toggle", "Opens the menu", "F6 + LeftControl")])).as_deref(), Some("Ctrl + F6"));
        assert_eq!(window_key(&info, &cfg(vec![set("Aim", "Hold to aim", "F6")])), None, "没有说会打开窗口");
        assert_eq!(window_key(&info, &cfg(vec![set("Open Editor", "", "None")])), None, "没有设按键");
        let known = words.join("\n");
        assert_eq!(window_key(&info, &cfg(vec![set("Open Editor", &known, "F6")])), None, "F12 里已有的文字不算");
        let mixed = DllInfo { han: 100, ..info.clone() };
        assert_eq!(window_key(&mixed, &cfg(vec![set("Open Editor", "", "F6")])), None, "已经是中文窗口");
    }

    #[test]
    fn logs_are_not_window_text() {
        assert!(is_phrase("Clear Bot Types") && is_phrase("Max Bots - Customs"));
        for no in ["Failed to save data", "Loading: SPT.Custom", "UnityEngine.UI, UnityEngine.X", "Player was null", "Window/Content", "Enabled"] {
            assert!(!is_phrase(no), "{no}");
        }
    }
}
