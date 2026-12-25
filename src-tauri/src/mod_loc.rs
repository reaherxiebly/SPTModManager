//! 模组汉化：游戏里按 F12 打开的模组设置界面（ConfigurationManager）。
//!
//! 原文来自模组自己生成的 `BepInEx\config\<GUID>.cfg`：进一次游戏后才有。
//! 译文由 F12 中文插件（ConfigurationManager.zh-cn）读取，放在 `BepInEx\plugins\zh-cn\translations\`：
//!
//! | 文件 | 内容 | 优先级 |
//! |---|---|---|
//! | `<GUID>_Manual.overrides.jsonc` | 在游戏里手动改的 | 最高 |
//! | `<GUID>_Manual.jsonc` | 社区汉化 | |
//! | `<GUID>_API.jsonc` | AI 译文，本模块写的就是这一份 | |
//! | `<GUID>_MT.jsonc` | 机器翻译 | 最低 |
//!
//! 所以装 AI 译文不会盖掉社区汉化。旧版插件把文件放在 `zh-cn\` 根目录或子目录，读取时一并兼容。
//! 停用是把这些文件改名加上 `.disabled`，插件只认 `.jsonc`，每秒检查一次变化，游戏开着也能切换。
//!
//! 译文先存在 `<数据目录>\library\mod-loc\<GUID>.json`，两端共用；看过内容再装到某一端。
//! 每条译文都记下当时的原文，模组更新后原文变了，这一条就重新算作没有译文。
//!
//! 译文不一定要靠 AI：`own` 认出模组自带的中文，`find` 查有没有现成的中文，
//! `import` 装别人做好的汉化，`patch` 管理其中带程序文件的那些。

pub mod find;
pub mod import;
mod own;
pub mod patch;

use crate::community_loc::{CommunityLocalization, FileChange};
use crate::detect::{PLUGINS_DISABLED_REL, PLUGINS_REL};
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{load_json, now_iso, strip_json_comments, write_json_atomic};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use tokio::sync::Mutex;

/// 译文库的读改写要排队
static LOCK: Lazy<Mutex<()>> = Lazy::new(|| Mutex::new(()));

const ZH_DIR: &str = "BepInEx/plugins/zh-cn";
const ZH_DIR_OFF: &str = "BepInEx/plugins_disabled/zh-cn";
/// 从这个版本起才读 `translations\<GUID>_API.jsonc`
const MIN_FRONT: &str = "2.0.0";
const MAX_DLL: u64 = 80 * 1024 * 1024;
const MAX_TEXT: usize = 4000;
/// 成员特别多的枚举（例如整个键盘）不翻译
const MAX_MEMBERS: usize = 60;

static GUID: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9._\-]{1,160}$").unwrap());
static VERSION: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\d+(\.\d+){1,3}([-+][0-9A-Za-z.\-+]*)?$").unwrap());
static MEMBER: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*$").unwrap());
static FRONT_DLL: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^ConfigurationManager.*zh.*\.dll$").unwrap());
static LOADED: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)Loading \[(.+?)\]\s*$").unwrap());

// ---------------------------------------------------------------- 插件 DLL

/// DLL 里声明的一个 BepInEx 插件：`[BepInPlugin(guid, name, version)]`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Plugin {
    pub guid: String,
    pub name: String,
    pub version: String,
}

/// 声明的依赖：`[BepInDependency(guid)]`，版本没写时为空。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Dep {
    guid: String,
    version: String,
}

#[derive(Debug, Clone, Default)]
struct DllInfo {
    plugins: Vec<Plugin>,
    deps: Vec<Dep>,
    /// 用到了 BepInEx 的设置，才会有 F12 界面
    config: bool,
    il2cpp: bool,
    /// 自己画的窗口上的英文；没有自己画窗口的为空
    phrases: Vec<String>,
    /// 程序里有多少条文字是中文
    han: usize,
}

fn has(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|w| w == needle)
}

/// 元数据里的字符串：长度（压缩整数）加 UTF-8 正文。插件名不会超过两个字节的长度。
fn ser_string(bytes: &[u8], at: usize) -> Option<(&str, usize)> {
    let first = *bytes.get(at)? as usize;
    let (len, start) = if first < 0x80 {
        (first, at + 1)
    } else if first & 0xC0 == 0x80 {
        (((first & 0x3F) << 8) | *bytes.get(at + 1)? as usize, at + 2)
    } else {
        return None;
    };
    if len > 512 {
        return None;
    }
    let text = std::str::from_utf8(bytes.get(start..start + len)?).ok()?;
    (!text.chars().any(|c| c.is_control())).then_some((text, start + len))
}

/// 不加载程序集，直接在元数据里找特性数据：`01 00`，三个字符串，`00 00`（没有命名参数）。
/// 第一个要像 GUID，第三个要像版本号，两个字符串的 BepInDependency 不会混进来。
fn plugins_in(bytes: &[u8]) -> Vec<Plugin> {
    let mut out: Vec<Plugin> = Vec::new();
    if !has(bytes, b"BepInPlugin") {
        return out;
    }
    for at in 0..bytes.len().saturating_sub(8) {
        if bytes[at] != 1 || bytes[at + 1] != 0 {
            continue;
        }
        let Some((guid, next)) = ser_string(bytes, at + 2) else { continue };
        if guid.len() < 3 || !GUID.is_match(guid) {
            continue;
        }
        let Some((name, next)) = ser_string(bytes, next) else { continue };
        let Some((version, next)) = ser_string(bytes, next) else { continue };
        if !VERSION.is_match(version) || bytes.get(next..next + 2) != Some(&[0, 0]) {
            continue;
        }
        if !out.iter().any(|p| p.guid.eq_ignore_ascii_case(guid)) {
            out.push(Plugin { guid: guid.into(), name: name.into(), version: version.into() });
        }
    }
    out
}

/// 依赖声明有两种写法：`01 00`、标识、依赖方式（1 或 2，四个字节）、`00 00`；
/// 或者 `01 00`、标识、版本、`00 00`。
fn deps_in(bytes: &[u8]) -> Vec<Dep> {
    let mut out: Vec<Dep> = Vec::new();
    if !has(bytes, b"BepInDependency") {
        return out;
    }
    for at in 0..bytes.len().saturating_sub(8) {
        if bytes[at] != 1 || bytes[at + 1] != 0 {
            continue;
        }
        let Some((guid, next)) = ser_string(bytes, at + 2) else { continue };
        if !guid.contains('.') || !GUID.is_match(guid) || VERSION.is_match(guid) {
            continue;
        }
        let flags = matches!(bytes.get(next..next + 6), Some([1 | 2, 0, 0, 0, 0, 0]));
        let version = if flags {
            String::new()
        } else {
            let Some((text, end)) = ser_string(bytes, next) else { continue };
            let text = text.trim_start_matches(['~', '^', '>', '=', ' ']);
            if !VERSION.is_match(text) || bytes.get(end..end + 2) != Some(&[0, 0]) {
                continue;
            }
            text.to_string()
        };
        if !out.iter().any(|d| d.guid.eq_ignore_ascii_case(guid)) {
            out.push(Dep { guid: guid.into(), version });
        }
    }
    out
}

fn read_dll(bytes: &[u8]) -> DllInfo {
    let mut info = DllInfo {
        plugins: plugins_in(bytes),
        deps: deps_in(bytes),
        config: has(bytes, b"ConfigEntry") || has(bytes, b"ConfigFile"),
        il2cpp: has(bytes, b"BepInEx.Unity.IL2CPP"),
        ..DllInfo::default()
    };
    let (phrases, han) = own::window_texts(&own::strings_in(bytes));
    info.han = han;
    if [&b"OnGUI"[..], b"GUILayout", b"Window\0", b"Toggle\0"].iter().all(|name| has(bytes, name)) {
        info.phrases = phrases;
    }
    info
}

type DllCache = HashMap<PathBuf, (u64, i64, Arc<DllInfo>)>;
static DLLS: Lazy<StdMutex<DllCache>> = Lazy::new(Default::default);

fn dll_info(path: &Path) -> Arc<DllInfo> {
    let Ok(meta) = std::fs::metadata(path) else { return Arc::default() };
    let (size, mtime) = (meta.len(), crate::install_tx::mtime_ms(&meta));
    if let Some((s, m, info)) = DLLS.lock().unwrap().get(path) {
        if *s == size && *m == mtime {
            return info.clone();
        }
    }
    let info = if size > MAX_DLL {
        DllInfo::default()
    } else {
        std::fs::read(path)
            .map(|bytes| read_dll(&bytes))
            .unwrap_or_default()
    };
    let info = Arc::new(info);
    DLLS.lock().unwrap().insert(path.to_path_buf(), (size, mtime, info.clone()));
    info
}

struct Dll {
    /// 所属组件：plugins 下的第一层文件或文件夹名，和模组页的组件同名
    key: String,
    enabled: bool,
    /// 改名加了 `.disabled` 的，BepInEx 不加载；只有汉化插件会这样停用
    parked: bool,
    path: PathBuf,
    info: Arc<DllInfo>,
}

/// 模组目录里的一个中文语言文件
struct Lang {
    /// 所属组件，和 `Dll::key` 一样
    key: String,
    /// 给人看的位置，从组件文件夹写起
    rel: String,
    path: PathBuf,
}

#[derive(Default)]
struct Tree {
    dlls: Vec<Dll>,
    langs: Vec<Lang>,
}

/// 客户端组件（小写的文件夹名）→ 同一个模组的服务端文件夹。语言文件常常放在服务端那一半里。
pub type Partners = HashMap<String, Vec<PathBuf>>;

fn scan_dlls(root: &Path) -> Vec<Dll> {
    scan_tree(root, &Partners::new()).dlls
}

/// 扫描两个插件目录。目录和里面的模组都可以是链接，跟随读取。
fn scan_tree(root: &Path, partners: &Partners) -> Tree {
    let mut out = Tree::default();
    let langs_in = |key: &str, dir: &Path, file: &Path| {
        let name = dir.file_name()?.to_string_lossy().to_string();
        let rel = format!("{name}/{}", patch::slashed(&file.strip_prefix(dir).ok()?.to_string_lossy()));
        own::lang_path(&rel).then(|| Lang { key: key.into(), rel, path: file.to_path_buf() })
    };
    for (rel, enabled) in [(PLUGINS_REL, true), (PLUGINS_DISABLED_REL, false)] {
        let Ok(entries) = std::fs::read_dir(root.join(rel)) else { continue };
        for entry in entries.flatten() {
            let key = entry.file_name().to_string_lossy().to_string();
            if crate::detect::protected_plugins().contains(&key.to_lowercase().trim_end_matches(".dll")) {
                continue;
            }
            for file in walkdir::WalkDir::new(entry.path()).follow_links(true).max_depth(6).into_iter().flatten() {
                if !file.file_type().is_file() {
                    continue;
                }
                let name = file.file_name().to_string_lossy().to_lowercase();
                let parked = name.ends_with(".dll.disabled");
                if parked || name.ends_with(".dll") {
                    out.dlls.push(Dll { key: key.clone(), enabled, parked, info: dll_info(file.path()), path: file.into_path() });
                } else if !key.eq_ignore_ascii_case("zh-cn") {
                    out.langs.extend(langs_in(&key, &entry.path(), file.path()));
                }
            }
            for dir in partners.get(&key.to_lowercase()).into_iter().flatten() {
                for file in walkdir::WalkDir::new(dir).follow_links(true).max_depth(8).into_iter().flatten() {
                    if file.file_type().is_file() {
                        out.langs.extend(langs_in(&key, dir, file.path()));
                    }
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- F12 中文插件

/// 译文目录。关闭 F12 中文插件时它会跟着移到停用目录，那时仍然要能看到、能卸载。
fn zh_dir(root: &Path) -> &'static str {
    if !root.join(ZH_DIR).is_dir() && root.join(ZH_DIR_OFF).is_dir() {
        ZH_DIR_OFF
    } else {
        ZH_DIR
    }
}

fn version_of(text: &str) -> Vec<u64> {
    text.split(|c: char| !c.is_ascii_digit()).map_while(|p| p.parse().ok()).collect()
}

/// `ok` 可用、`none` 没装、`off` 被关闭、`old` 太旧、`bad` 装的是另一种运行时的包。
fn front_state(root: &Path, dlls: &[Dll]) -> Value {
    let il2cpp = root.join("GameAssembly.dll").exists();
    let want = if il2cpp { "IL2CPP" } else { "Mono" };
    let mut found: Vec<&Dll> =
        dlls.iter().filter(|d| !d.parked && d.path.file_name().is_some_and(|n| FRONT_DLL.is_match(&n.to_string_lossy()))).collect();
    found.sort_by_key(|d| !d.enabled);
    let Some(dll) = found.first() else { return json!({ "state": "none", "want": want, "version": "", "key": "" }) };
    let version = dll.info.plugins.first().map(|p| p.version.clone()).unwrap_or_default();
    let state = if !dll.enabled {
        "off"
    } else if dll.info.il2cpp != il2cpp {
        "bad"
    } else if !version.is_empty() && version_of(&version) < version_of(MIN_FRONT) {
        "old"
    } else {
        "ok"
    };
    json!({ "state": state, "want": want, "version": version, "key": dll.key })
}

// ---------------------------------------------------------------- 设置文件

#[derive(Debug, Clone, Default, PartialEq)]
struct Setting {
    category: String,
    key: String,
    about: String,
    kind: String,
    /// 现在的值
    value: String,
    values: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Cfg {
    guid: String,
    settings: Vec<Setting>,
}

/// BepInEx 的设置文件。没有 `# Setting type` 的是模组已经不用的旧设置，跳过。
fn parse_cfg(text: &str, file_stem: &str) -> Cfg {
    let mut cfg = Cfg { guid: file_stem.to_string(), settings: Vec::new() };
    let mut section: Option<String> = None;
    let mut next = Setting::default();
    let mut about: Vec<&str> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim_end();
        if let Some(rest) = line.strip_prefix("##") {
            let rest = rest.strip_prefix(' ').unwrap_or(rest);
            if section.is_some() {
                about.push(rest);
            } else if let Some(guid) = rest.strip_prefix("Plugin GUID:").map(str::trim).filter(|g| GUID.is_match(g)) {
                cfg.guid = guid.to_string();
            }
        } else if let Some(rest) = line.strip_prefix('#') {
            let rest = rest.trim();
            if let Some(kind) = rest.strip_prefix("Setting type:") {
                next.kind = kind.trim().to_string();
            } else if let Some(values) = rest.strip_prefix("Acceptable values:") {
                next.values = values.split(',').map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).collect();
            }
        } else if line.starts_with('[') && line.ends_with(']') {
            section = Some(line[1..line.len() - 1].trim().to_string());
            (next, about) = Default::default();
        } else if let Some((key, value)) = line.split_once('=') {
            let setting = std::mem::take(&mut next);
            let about = std::mem::take(&mut about).join("\n");
            if let Some(category) = section.as_ref().filter(|_| !setting.kind.is_empty()) {
                cfg.settings.push(Setting {
                    category: category.clone(),
                    key: key.trim().to_string(),
                    about: about.trim().to_string(),
                    value: value.trim().to_string(),
                    ..setting
                });
            }
        }
    }
    cfg
}

/// 只有枚举的选项能翻译；文字、数字、按键的可选值原样显示。
fn is_enum(setting: &Setting) -> bool {
    const PLAIN: [&str; 14] = [
        "String", "Boolean", "Int32", "Int64", "UInt16", "UInt32", "Single", "Double", "Byte", "Char", "KeyCode",
        "KeyboardShortcut", "Color", "LogLevel",
    ];
    !PLAIN.contains(&setting.kind.as_str())
        && !setting.values.is_empty()
        && setting.values.len() <= MAX_MEMBERS
        && setting.values.iter().all(|v| MEMBER.is_match(v))
}

// ---------------------------------------------------------------- 条目

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Cat,
    Set,
    Opt,
}

/// 一条要翻译的内容。
#[derive(Debug, Clone, PartialEq, Serialize)]
struct Item {
    id: String,
    kind: Kind,
    /// 分类名；选项是枚举类型名
    cat: String,
    a: String,
    da: String,
}

impl Item {
    /// 有英文单词、又不含汉字的才需要翻译
    fn needed(&self) -> bool {
        foreign(&self.a) || foreign(&self.da)
    }

    /// 模组自己就写了中文
    fn chinese(&self) -> bool {
        self.a.chars().chain(self.da.chars()).any(is_han)
    }
}

fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
}

fn foreign(text: &str) -> bool {
    !text.chars().any(is_han) && text.chars().filter(|c| c.is_alphabetic()).count() >= 2
}

fn items_of(cfg: &Cfg) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |out: &mut Vec<Item>, item: Item| {
        if seen.insert(item.id.clone()) {
            out.push(item);
        }
    };
    let mut cats: Vec<&str> = Vec::new();
    for s in &cfg.settings {
        if !cats.contains(&s.category.as_str()) {
            cats.push(&s.category);
        }
    }
    for cat in cats {
        push(&mut out, Item { id: format!("c:{cat}"), kind: Kind::Cat, cat: cat.into(), a: cat.into(), da: String::new() });
        for s in cfg.settings.iter().filter(|s| s.category == cat) {
            let id = format!("s:[{cat}]{}", s.key);
            push(&mut out, Item { id, kind: Kind::Set, cat: cat.into(), a: s.key.clone(), da: s.about.clone() });
        }
    }
    for s in cfg.settings.iter().filter(|s| is_enum(s)) {
        for v in &s.values {
            let id = format!("o:{}.{v}", s.kind);
            push(&mut out, Item { id, kind: Kind::Opt, cat: s.kind.clone(), a: v.clone(), da: String::new() });
        }
    }
    out
}

// ---------------------------------------------------------------- 译文文件

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layer {
    /// 在游戏里手动改的
    Game,
    Pack,
    Ai,
    Machine,
}

const LAYERS: [Layer; 4] = [Layer::Game, Layer::Pack, Layer::Ai, Layer::Machine];

impl Layer {
    /// 相对 `zh-cn` 的位置，靠前的优先，第一个是现在的写法
    fn files(self, guid: &str) -> [String; 3] {
        match self {
            Layer::Game => [
                format!("translations/{guid}_Manual.overrides.jsonc"),
                format!("translations/Manual/{guid}.overrides.jsonc"),
                format!("{guid}.overrides.jsonc"),
            ],
            Layer::Pack => [
                format!("translations/{guid}_Manual.jsonc"),
                format!("translations/Manual/{guid}.jsonc"),
                format!("{guid}.jsonc"),
            ],
            Layer::Ai => [
                format!("translations/{guid}_API.jsonc"),
                format!("translations/API/{guid}.jsonc"),
                format!("API/{guid}.jsonc"),
            ],
            Layer::Machine => [
                format!("translations/{guid}_MT.jsonc"),
                format!("translations/MT/{guid}.jsonc"),
                format!("MT/{guid}.jsonc"),
            ],
        }
    }

    /// 译文在文件里的哪一段；社区汉化直接写在最外层
    fn body(self, doc: &Value) -> Option<&Map<String, Value>> {
        match self {
            Layer::Game => doc.get("Manual"),
            Layer::Pack => Some(doc),
            Layer::Ai => doc.get("AI"),
            Layer::Machine => doc.get("Machine"),
        }?
        .as_object()
    }

    fn by(self) -> &'static str {
        match self {
            Layer::Game => "game",
            Layer::Pack => "pack",
            Layer::Ai => "ai",
            Layer::Machine => "mt",
        }
    }
}

/// 某一端里一个模组的译文文件。
#[derive(Debug, Default)]
struct Installed {
    on: bool,
    /// （哪一层，内容），每层只取生效的那一份
    docs: Vec<(Layer, Value)>,
    /// 磁盘上的全部文件，相对 `zh-cn`
    files: Vec<String>,
    time: i64,
}

fn parse_doc(text: &str) -> Option<Value> {
    let text = strip_json_comments(text.trim_start_matches('\u{feff}'));
    serde_json::from_str(&text).ok().or_else(|| {
        // 手写的汉化文件常有多余的逗号，插件用的解析器允许
        static COMMA: Lazy<Regex> = Lazy::new(|| Regex::new(r",(\s*[}\]])").unwrap());
        serde_json::from_str(&COMMA.replace_all(&text, "$1")).ok()
    })
}

fn installed(zh: &Path, guid: &str) -> Installed {
    let mut out = Installed::default();
    let mut found: Vec<(Layer, String, bool)> = Vec::new();
    for layer in LAYERS {
        for rel in layer.files(guid) {
            for (rel, on) in [(rel.clone(), true), (format!("{rel}.disabled"), false)] {
                if zh.join(&rel).is_file() {
                    found.push((layer, rel, on));
                }
            }
        }
    }
    out.on = found.iter().any(|(_, _, on)| *on);
    for (layer, rel, on) in &found {
        let path = zh.join(rel);
        if *on == out.on && !out.docs.iter().any(|(l, _)| l == layer) {
            // 坏掉的文件插件会忽略，这里也当作没有内容，但仍然算装了，才能停用和卸载
            let doc = std::fs::read_to_string(&path).ok().and_then(|t| parse_doc(&t)).unwrap_or(Value::Null);
            if let Ok(meta) = std::fs::metadata(&path) {
                out.time = out.time.max(crate::install_tx::mtime_ms(&meta));
            }
            out.docs.push((*layer, doc));
        }
    }
    out.files = found.into_iter().map(|(_, rel, _)| rel).collect();
    out
}

fn text_at(map: Option<&Value>, field: &str) -> Option<String> {
    let text = map?.get(field)?.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// 在一份译文里找一条，返回（译文，说明译文）。键的写法和插件一致：`设置名` 优先，再找 `[分类]设置名`；
/// 不同分类里有同名设置时，只认带分类的写法。
fn find_in(body: &Map<String, Value>, item: &Item, items: &[Item]) -> (String, String) {
    let entries = body.get("ConfigEntries").or_else(|| body.get("Setting"));
    let entry = |i: &Item, field: &str| {
        let full = format!("[{}]{}", i.cat, i.a);
        let same = items.iter().filter(|x| x.kind == Kind::Set && x.a == i.a).count() > 1;
        let short = (!same).then(|| text_at(entries.and_then(|e| e.get(&i.a)), field)).flatten();
        short.or_else(|| text_at(entries.and_then(|e| e.get(&full)), field))
    };
    match item.kind {
        Kind::Set => (entry(item, "DispName").unwrap_or_default(), entry(item, "Description").unwrap_or_default()),
        Kind::Cat => {
            let text = items.iter().filter(|x| x.kind == Kind::Set && x.cat == item.cat).find_map(|x| entry(x, "Category"));
            (text.unwrap_or_default(), String::new())
        }
        Kind::Opt => {
            let types = body.get("Enum").and_then(Value::as_object);
            let text = types.and_then(|types| {
                types.iter().filter(|(name, _)| same_type(name, &item.cat)).find_map(|(_, v)| text_at(Some(v), &item.a))
            });
            (text.unwrap_or_default(), String::new())
        }
    }
}

/// 设置文件里只有类型的短名，译文文件里可能是完整名称（`Namespace.Outer+Type`）。
fn same_type(name: &str, short: &str) -> bool {
    name == short || name.strip_suffix(short).is_some_and(|head| head.ends_with(['.', '+']))
}

// ---------------------------------------------------------------- 译文库

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    a: String,
    da: String,
    z: String,
    dz: String,
    /// `ai` 或 `me`（自己改的）
    by: String,
    at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Library {
    guid: String,
    name: String,
    model: String,
    at: String,
    items: BTreeMap<String, Saved>,
    /// 上次保存时有哪些条目，用来认出模组更新后新增的
    seen: BTreeSet<String>,
}

impl Library {
    /// 原文没变过的译文；说明变了就只留名称
    fn get(&self, item: &Item) -> Option<Saved> {
        let saved = self.items.get(&item.id).filter(|s| s.a == item.a)?;
        let mut saved = saved.clone();
        if saved.da != item.da {
            saved.dz.clear();
        }
        Some(saved)
    }

    /// 模组更新后才有的，或者说明变了的
    fn is_new(&self, item: &Item) -> bool {
        !self.seen.is_empty() && (!self.seen.contains(&item.id) || self.items.get(&item.id).is_some_and(|s| s.da != item.da))
    }

    /// 已装的说明译文是照着旧说明翻的
    fn stale_about(&self, item: &Item, installed: &str) -> bool {
        self.items.get(&item.id).is_some_and(|s| s.da != item.da && !s.dz.is_empty() && s.dz == installed)
    }
}

fn library_file(paths: &Paths, guid: &str) -> PathBuf {
    paths.data_dir.join("library").join("mod-loc").join(format!("{}.json", guid.to_lowercase()))
}

async fn library(paths: &Paths, guid: &str) -> AppResult<Library> {
    load_json(&library_file(paths, guid), "模组译文").await
}

/// 一条内容现在的译文和来源。
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
struct Shown {
    z: String,
    dz: String,
    by: String,
}

fn done(item: &Item, shown: &Shown) -> bool {
    (!foreign(&item.a) || !shown.z.is_empty()) && (!foreign(&item.da) || !shown.dz.is_empty())
}

/// 和游戏里的显示顺序一致：游戏里改的、社区汉化、AI 译文（管理器里的比已装的新）、机器翻译。
/// 名称和说明分开取：社区汉化只译了名称时，说明仍用 AI 的。
fn show(item: &Item, items: &[Item], lib: &Library, inst: &Installed) -> Shown {
    let mut out = Shown::default();
    let mut take = |z: String, dz: String, by: &str| {
        if out.z.is_empty() && !z.is_empty() {
            (out.z, out.by) = (z, by.to_string());
        }
        if out.dz.is_empty() && !dz.is_empty() {
            out.dz = dz;
            if out.by.is_empty() {
                out.by = by.to_string();
            }
        }
    };
    for layer in LAYERS {
        let saved = if layer == Layer::Ai { lib.get(item) } else { None };
        // 自己改过的以管理器里的为准，清空了就是不要译文，不再拿已装的那份来补
        let mine = saved.as_ref().is_some_and(|s| s.by == "me");
        if let Some(saved) = saved {
            take(saved.z, saved.dz, &saved.by);
        }
        if mine {
            continue;
        }
        if let Some(body) = inst.docs.iter().find(|(l, _)| *l == layer).and_then(|(_, doc)| layer.body(doc)) {
            let (z, mut dz) = find_in(body, item, items);
            if layer == Layer::Ai && lib.stale_about(item, &dz) {
                dz.clear();
            }
            take(z, dz, layer.by());
        }
    }
    out
}

/// 管理器里的译文和已装的不一样，需要更新到游戏里。
fn is_dirty(items: &[Item], lib: &Library, inst: &Installed) -> bool {
    let body = |layer: Layer| inst.docs.iter().find(|(l, _)| *l == layer).and_then(|(_, doc)| layer.body(doc));
    items.iter().any(|item| {
        let Some(saved) = lib.get(item) else { return false };
        let above: Vec<(String, String)> =
            [Layer::Game, Layer::Pack].into_iter().filter_map(body).map(|b| find_in(b, item, items)).collect();
        let now = body(Layer::Ai).map(|b| find_in(b, item, items)).unwrap_or_default();
        // 和原文一样的译文不写进文件；自己清空的要从文件里拿掉
        let mine = saved.by == "me";
        let differs = |want: &str, source: &str, have: &str, hidden: bool| {
            let want = if want == source { "" } else { want };
            !hidden && want != have && (mine || !want.is_empty())
        };
        differs(&saved.z, &item.a, &now.0, above.iter().any(|x| !x.0.is_empty()))
            || differs(&saved.dz, &item.da, &now.1, above.iter().any(|x| !x.1.is_empty()))
    })
}

// ---------------------------------------------------------------- 写入

fn object<'a>(parent: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    let slot = parent.entry(key.to_string()).or_insert_with(|| json!({}));
    if !slot.is_object() {
        *slot = json!({});
    }
    slot.as_object_mut().unwrap()
}

/// 把译文并进 `_API.jsonc`。文件里原有的、这次没有的条目保留（可能是在游戏里用插件自带的 AI 译的）。
/// 不写插件的跟踪字段：没有跟踪记录的译文会直接显示；留着旧记录反而会因为对不上而不显示。
fn merge_doc(old: Option<Value>, title: &str, items: &[Item], lib: &Library) -> Value {
    let mut root = old.and_then(|v| if let Value::Object(m) = v { Some(m) } else { None }).unwrap_or_default();
    root.remove("LayerTrackingVersion");
    root.remove("Tracking");
    root.insert("SchemaVersion".into(), json!(2));
    let ai = object(&mut root, "AI");
    if !title.is_empty() {
        object(ai, "PluginInfo").insert("PluginName".into(), json!(title));
    }
    let cats: HashMap<&str, String> = items
        .iter()
        .filter(|i| i.kind == Kind::Cat)
        .filter_map(|i| lib.get(i).filter(|s| !s.z.is_empty() && s.z != i.a).map(|s| (i.cat.as_str(), s.z)))
        .collect();
    for item in items {
        let saved = lib.get(item).unwrap_or_default();
        match item.kind {
            Kind::Cat => {}
            Kind::Set => {
                let mut fields: Vec<(&str, String)> = Vec::new();
                if let Some(cat) = cats.get(item.cat.as_str()) {
                    fields.push(("Category", cat.clone()));
                }
                if !saved.z.is_empty() && saved.z != item.a {
                    fields.push(("DispName", saved.z));
                }
                if !saved.dz.is_empty() && saved.dz != item.da {
                    fields.push(("Description", saved.dz));
                }
                let mine = saved.by == "me";
                let gone: Vec<&str> = ["DispName", "Description"]
                    .into_iter()
                    .filter(|f| !fields.iter().any(|(x, _)| x == f))
                    .filter(|_| mine)
                    .collect();
                if fields.is_empty() && gone.is_empty() {
                    continue;
                }
                let same = items.iter().filter(|x| x.kind == Kind::Set && x.a == item.a).count() > 1;
                let entries = object(ai, "ConfigEntries");
                if !same {
                    // 插件先找不带分类的写法，旧内容不拿掉会盖住新的
                    if let Some(short) = entries.get_mut(&item.a).and_then(Value::as_object_mut) {
                        for field in fields.iter().map(|(f, _)| f).chain(&gone) {
                            short.remove(*field);
                        }
                        if short.is_empty() {
                            entries.remove(&item.a);
                        }
                    }
                }
                let key = format!("[{}]{}", item.cat, item.a);
                let entry = object(entries, &key);
                for field in gone {
                    entry.remove(field);
                }
                for (field, text) in fields {
                    entry.insert(field.into(), json!(text));
                }
                if entry.is_empty() {
                    entries.remove(&key);
                }
            }
            Kind::Opt => {
                let empty = saved.z.is_empty() || saved.z == item.a;
                if empty && saved.by != "me" {
                    continue;
                }
                let types = object(ai, "Enum");
                let known = types.keys().find(|name| same_type(name, &item.cat)).cloned();
                let members = object(types, &known.unwrap_or_else(|| item.cat.clone()));
                if empty {
                    members.remove(&item.a);
                } else {
                    members.insert(item.a.clone(), json!(saved.z));
                }
            }
        }
    }
    Value::Object(root)
}

/// 插件另外存着一份「上次看到的原文」。模组更新后原文变了，对不上的译文会被它藏起来，
/// 所以把这次写入的条目里过期的记录去掉，插件下次会自己补上。没有这份文件时不用管。
///
/// `written` 是这次写了译文的条目；`ai` 表示写的是 AI 那一层，它自己的记录也要去掉。
fn refresh_baseline(doc: &mut Value, items: &[Item], written: &dyn Fn(&Item) -> bool, ai: bool) -> bool {
    let Some(tracking) = doc.get_mut("Tracking").and_then(Value::as_object_mut) else { return false };
    let mut sources: HashMap<String, &str> = HashMap::new();
    for item in items.iter().filter(|i| written(i)) {
        match item.kind {
            Kind::Cat => {
                for set in items.iter().filter(|x| x.kind == Kind::Set && x.cat == item.cat) {
                    sources.insert(format!("setting|{}|Category", set.a), &item.a);
                    sources.insert(format!("setting|[{}]{}|Category", set.cat, set.a), &item.a);
                }
            }
            Kind::Set => {
                for key in [item.a.clone(), format!("[{}]{}", item.cat, item.a)] {
                    sources.insert(format!("setting|{key}|DispName"), &item.a);
                    sources.insert(format!("setting|{key}|Description"), &item.da);
                }
            }
            Kind::Opt => {
                sources.insert(format!("enum|{}|{}", item.cat, item.a), &item.a);
            }
        }
    }
    let ours = |id: &str| -> Option<&str> {
        sources.get(id).copied().or_else(|| {
            let mut parts = id.strip_prefix("enum|")?.splitn(2, '|');
            let (name, member) = (parts.next()?, parts.next()?);
            items
                .iter()
                .find(|i| i.kind == Kind::Opt && i.a == member && same_type(name, &i.cat) && written(i))
                .map(|i| i.a.as_str())
        })
    };
    let mut changed = false;
    for part in ["AI", "Baseline", "Removed"].into_iter().filter(|p| ai || *p != "AI") {
        let Some(records) = tracking.get_mut(part).and_then(Value::as_object_mut) else { continue };
        let before = records.len();
        records.retain(|id, record| match ours(id) {
            None => true,
            Some(_) if part == "AI" => false,
            Some(source) => {
                let old = record.get("Source").and_then(Value::as_str).unwrap_or("");
                old.replace("\r\n", "\n").trim() == source.trim()
            }
        });
        changed |= records.len() != before;
    }
    changed
}

async fn fresh_baseline(
    zh: &Path,
    guid: &str,
    items: &[Item],
    written: &(dyn Fn(&Item) -> bool + Sync),
    ai: bool,
) -> AppResult<Option<FileChange>> {
    let cache = format!("cache/baselines/{guid}.translations.jsonc");
    let Some(mut doc) = tokio::fs::read_to_string(zh.join(&cache)).await.ok().and_then(|t| parse_doc(&t)) else { return Ok(None) };
    let changed = refresh_baseline(&mut doc, items, written, ai);
    Ok(if changed { Some(FileChange { path: format!("{ZH_DIR}/{cache}"), after: Some(pretty(&doc)?) }) } else { None })
}

// ---------------------------------------------------------------- 一个模组的情况

struct Found {
    plugin: Plugin,
    key: String,
    enabled: bool,
    cfg: Option<Cfg>,
    /// 模组目录里的中文语言文件
    langs: Vec<String>,
    /// 打开模组自己那个英文窗口的按键，见 `own::window_key`
    window: String,
}

struct Scan {
    front: Value,
    tree: Tree,
    found: Vec<Found>,
    /// 有几个组件没有 F12 设置
    plain: Vec<String>,
}

fn read_cfgs(root: &Path) -> HashMap<String, Cfg> {
    let mut out = HashMap::new();
    let Ok(entries) = std::fs::read_dir(root.join("BepInEx").join("config")) else { return out };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cfg")) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let cfg = parse_cfg(&String::from_utf8_lossy(&bytes), &stem);
        out.insert(cfg.guid.to_lowercase(), cfg);
    }
    out
}

/// 上次进游戏时真的加载过的插件：`名称 版本`。加载过却没有设置文件，说明它没有设置项。
fn loaded_plugins(root: &Path) -> HashSet<String> {
    let text = std::fs::read(root.join("BepInEx").join("LogOutput.log")).unwrap_or_default();
    LOADED.captures_iter(&String::from_utf8_lossy(&text)).map(|c| c[1].to_string()).collect()
}

fn scan(root: &Path, partners: &Partners) -> Scan {
    let tree = scan_tree(root, partners);
    let dlls = &tree.dlls;
    let front = front_state(root, dlls);
    let mut cfgs = read_cfgs(root);
    let loaded = loaded_plugins(root);
    let mut found: Vec<Found> = Vec::new();
    let mut plain: Vec<String> = Vec::new();
    // 汉化插件旁边的译文文件是它自己的，不能算成模组自带中文
    let patches: Vec<&Dll> = dlls.iter().filter(|d| patch::target_of(d, dlls).is_some()).collect();
    let of_patch = |path: &Path| patches.iter().any(|p| p.path.parent() == path.parent());
    for dll in dlls {
        let name = dll.path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        if dll.parked || name.starts_with("configurationmanager") || patches.iter().any(|p| p.path == dll.path) {
            continue;
        }
        for plugin in &dll.info.plugins {
            let id = plugin.guid.to_lowercase();
            if found.iter().any(|f| f.plugin.guid.to_lowercase() == id) {
                continue;
            }
            let cfg = cfgs.remove(&id).filter(|c| !c.settings.is_empty());
            let ran = loaded.contains(&format!("{} {}", plugin.name, plugin.version));
            if cfg.is_none() && (!dll.info.config || ran) {
                plain.push(dll.key.clone());
                continue;
            }
            let mine = tree.langs.iter().filter(|l| l.key == dll.key && !of_patch(&l.path) && own::has_chinese(&l.path));
            let langs = mine.map(|l| l.rel.clone()).collect();
            let window = cfg.as_ref().and_then(|c| own::window_key(&dll.info, c)).unwrap_or_default();
            found.push(Found { plugin: plugin.clone(), key: dll.key.clone(), enabled: dll.enabled, cfg, langs, window });
        }
    }
    plain.retain(|key| !found.iter().any(|f| &f.key == key));
    plain.sort();
    plain.dedup();
    Scan { front, tree, found, plain }
}

/// 设置文件里本来就是中文：英文只占零星几条
fn is_own(items: &[Item]) -> bool {
    !items.is_empty() && items.iter().filter(|i| i.needed()).count() * 5 <= items.len()
}

/// 一部分设置是中文，剩下的还要翻译
fn is_part(items: &[Item]) -> bool {
    !is_own(items) && items.iter().filter(|i| i.chinese()).count() * 10 >= items.len().max(1)
}

fn describe(found: &Found, lib: &Library, inst: &Installed) -> Value {
    let base = json!({
        "guid": found.plugin.guid, "name": found.plugin.name, "version": found.plugin.version,
        "key": found.key, "enabled": found.enabled, "cfg": found.cfg.is_some(),
    });
    let Value::Object(mut out) = base else { unreachable!() };
    let items = found.cfg.as_ref().map(items_of).unwrap_or_default();
    let need: Vec<&Item> = items.iter().filter(|i| i.needed()).collect();
    let shown: HashMap<&str, Shown> = items.iter().map(|i| (i.id.as_str(), show(i, &items, lib, inst))).collect();
    let count = need.iter().filter(|i| done(i, &shown[i.id.as_str()])).count();
    let chars: usize = need.iter().filter(|i| !done(i, &shown[i.id.as_str()])).map(|i| i.a.chars().count() + i.da.chars().count()).sum();
    let fresh = need.iter().filter(|i| !done(i, &shown[i.id.as_str()]) && lib.is_new(i)).count();
    let mut by: Vec<&str> = shown.values().map(|s| s.by.as_str()).filter(|b| !b.is_empty()).collect();
    by.sort();
    by.dedup();
    let cats: Vec<Value> = items
        .iter()
        .filter(|i| i.kind == Kind::Cat)
        .map(|c| {
            let n = items.iter().filter(|i| i.kind == Kind::Set && i.cat == c.cat).count();
            json!({ "a": c.a, "z": shown[c.id.as_str()].z, "ok": done(c, &shown[c.id.as_str()]), "n": n })
        })
        .collect();
    let fields = [
        ("self", json!(is_own(&items))),
        ("part", json!(is_part(&items))),
        // 模组自己写的中文有几条
        ("zh", json!(items.iter().filter(|i| i.chinese() && !i.needed()).count())),
        ("langs", json!(found.langs)),
        ("window", json!(found.window)),
        ("n", json!(need.len())),
        ("done", json!(count)),
        // 有译文的，哪怕只译了名称
        ("some", json!(need.iter().filter(|i| !shown[i.id.as_str()].by.is_empty()).count())),
        ("fresh", json!(fresh)),
        ("chars", json!(chars)),
        ("sets", json!(items.iter().filter(|i| i.kind == Kind::Set).count())),
        ("opts", json!(items.iter().filter(|i| i.kind == Kind::Opt).count())),
        ("cats", json!(cats)),
        ("by", json!(by)),
        ("model", json!(lib.model)),
        ("savedAt", json!(lib.at)),
        // 重译时不动的：自己改过的，社区汉化里有的
        ("fixed", json!(need.iter().filter(|i| matches!(shown[i.id.as_str()].by.as_str(), "me" | "pack" | "game")).count())),
        ("installed", json!(!inst.files.is_empty())),
        ("on", json!(inst.on)),
        ("installedAt", json!(inst.time)),
        ("dirty", json!(!inst.files.is_empty() && is_dirty(&items, lib, inst))),
        ("files", json!(inst.files)),
    ];
    out.extend(fields.map(|(k, v)| (k.to_string(), v)));
    Value::Object(out)
}

async fn run_blocking<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> AppResult<T> {
    tokio::task::spawn_blocking(job).await.map_err(|e| AppError::new(format!("读取模组设置失败：{e}")))
}

fn check_guid(guid: &str) -> AppResult<()> {
    if !GUID.is_match(guid) || guid.chars().all(|c| c == '.') {
        return Err(AppError::new("无效的模组标识"));
    }
    Ok(())
}

// ---------------------------------------------------------------- 对外

/// 某一端全部带 F12 设置的模组。
pub async fn list(paths: &Paths, root: &str, partners: Partners) -> AppResult<Value> {
    let root = PathBuf::from(root);
    let scan = { let root = root.clone(); run_blocking(move || scan(&root, &partners)).await? };
    let patches = patch::saved(paths, &root).await?;
    let finds = find::saved(paths).await?;
    let mut libs = Vec::new();
    for found in &scan.found {
        libs.push(library(paths, &found.plugin.guid).await?);
    }
    let zh = root.join(zh_dir(&root));
    run_blocking(move || {
        let items: Vec<Value> = scan
            .found
            .iter()
            .zip(&libs)
            .map(|(found, lib)| {
                let guid = &found.plugin.guid;
                let mut item = describe(found, lib, &installed(&zh, guid));
                let now = patch::now(&root, guid, patches.get(&guid.to_lowercase()), &scan.tree.dlls);
                item["plug"] = now.map_or(Value::Null, |n| n.json());
                item["find"] = finds.get(&guid.to_lowercase()).and_then(|f| f.json(&found.plugin.version)).unwrap_or(Value::Null);
                item
            })
            .collect();
        json!({ "front": scan.front, "items": items, "plain": scan.plain })
    })
    .await
}

/// 按标识取出原文；没有设置文件时报错。
async fn source(root: &Path, guid: &str) -> AppResult<(Cfg, Installed)> {
    check_guid(guid)?;
    let (at, id) = (root.to_path_buf(), guid.to_string());
    let (cfg, inst) = run_blocking(move || (read_cfgs(&at).remove(&id.to_lowercase()), installed(&at.join(zh_dir(&at)), &id))).await?;
    let cfg = cfg.ok_or_else(|| AppError::new("还没有这个模组的设置文件，先进一次游戏"))?;
    Ok((cfg, inst))
}

/// 一个模组的全部内容：原文、现在的译文、来自哪里。
pub async fn content(paths: &Paths, root: &str, guid: &str) -> AppResult<Value> {
    let (cfg, inst) = source(Path::new(root), guid).await?;
    let lib = library(paths, guid).await?;
    let items = items_of(&cfg);
    let rows: Vec<Value> = items
        .iter()
        .map(|item| {
            let shown = show(item, &items, &lib, &inst);
            json!({
                "id": item.id, "kind": item.kind, "cat": item.cat, "a": item.a, "da": item.da,
                "z": shown.z, "dz": shown.dz, "by": shown.by, "need": item.needed(), "ok": done(item, &shown),
                "own": item.chinese(),
            })
        })
        .collect();
    Ok(json!({ "guid": guid, "items": rows }))
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Translated {
    pub id: String,
    pub z: String,
    pub dz: String,
}

fn put(lib: &mut Library, items: &[Item], list: &[Translated], by: &str, now: &str) -> usize {
    let known: HashMap<&str, &Item> = items.iter().map(|i| (i.id.as_str(), i)).collect();
    let clip = |text: &str| text.trim().chars().take(MAX_TEXT).collect::<String>();
    let mut count = 0;
    for t in list {
        let Some(item) = known.get(t.id.as_str()) else { continue };
        let (z, dz) = (clip(&t.z), if item.da.is_empty() { String::new() } else { clip(&t.dz) });
        let old = lib.get(item);
        // 自己改过的不让后面的 AI 翻译盖掉，只补空着的那一段
        if let Some(old) = old.as_ref().filter(|o| by == "ai" && o.by == "me" && !(o.z.is_empty() && o.dz.is_empty())) {
            let pick = |mine: &str, new: String| if mine.is_empty() { new } else { mine.to_string() };
            let next = Saved { da: item.da.clone(), z: pick(&old.z, z), dz: pick(&old.dz, dz), ..old.clone() };
            if next != *old {
                lib.items.insert(item.id.clone(), next);
                count += 1;
            }
            continue;
        }
        if by == "ai" && z.is_empty() && dz.is_empty() {
            continue;
        }
        count += 1;
        // AI 只补了其中一段时，另一段沿用原来的
        let keep = |new: String, was: Option<String>| if by == "ai" && new.is_empty() { was.unwrap_or_default() } else { new };
        let z = keep(z, old.as_ref().map(|o| o.z.clone()));
        let dz = keep(dz, old.as_ref().map(|o| o.dz.clone()));
        let saved = Saved { a: item.a.clone(), da: item.da.clone(), z, dz, by: by.into(), at: now.into() };
        lib.items.insert(item.id.clone(), saved);
    }
    count
}

/// 存进译文库，不动游戏目录。`by` 是 `ai` 或 `me`。
pub async fn save(paths: &Paths, root: &str, guid: &str, list: &[Translated], by: &str, model: &str) -> AppResult<Value> {
    let (cfg, _) = source(Path::new(root), guid).await?;
    let items = items_of(&cfg);
    let _guard = LOCK.lock().await;
    let mut lib = library(paths, guid).await?;
    let by = if by == "me" { "me" } else { "ai" };
    let now = now_iso();
    let count = put(&mut lib, &items, list, by, &now);
    if count > 0 {
        lib.guid = guid.to_string();
        lib.at = now;
        lib.seen = items.iter().map(|i| i.id.clone()).collect();
        if by == "ai" && !model.is_empty() {
            lib.model = model.chars().take(120).collect();
        }
        store(paths, guid, &lib).await?;
    }
    Ok(json!({ "saved": count }))
}

async fn store(paths: &Paths, guid: &str, lib: &Library) -> AppResult<()> {
    write_json_atomic(library_file(paths, guid), &serde_json::to_value(lib)?).await
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Target {
    pub guid: String,
    /// 显示在英文名后面的中文名，来自管理器里的模组名称；没有就不写
    pub title: String,
}

fn pretty(doc: &Value) -> AppResult<Vec<u8>> {
    Ok(serde_json::to_vec_pretty(doc)?)
}

/// 把译文库里的内容装到某一端。原文件先备份，可以在安装记录里撤销。
pub async fn install(paths: &Paths, community: &CommunityLocalization, root: &str, targets: &[Target], label: &str) -> AppResult<Value> {
    let at = Path::new(root);
    let front = { let at = at.to_path_buf(); run_blocking(move || front_state(&at, &scan_dlls(&at))).await? };
    if front["state"] == "off" {
        // 关闭插件时 zh-cn 会一起移走，这时写进去会和移走的那份撞名
        return Err(AppError::new("F12 中文插件已关闭，先开启它再安装译文"));
    }
    let zh = at.join(ZH_DIR);
    let mut changes: Vec<FileChange> = Vec::new();
    let mut done = 0;
    for target in targets {
        let (cfg, inst) = source(at, &target.guid).await?;
        let lib = library(paths, &target.guid).await?;
        let items = items_of(&cfg);
        if !items.iter().any(|i| lib.get(i).is_some()) {
            continue;
        }
        done += 1;
        let old = inst.docs.iter().find(|(l, _)| *l == Layer::Ai).map(|(_, doc)| doc.clone());
        let doc = merge_doc(old, target.title.trim(), &items, &lib);
        let file = &Layer::Ai.files(&target.guid)[0];
        changes.extend(import::revive(&zh, &inst, file).await?);
        changes.push(FileChange { path: format!("{ZH_DIR}/{file}"), after: Some(pretty(&doc)?) });
        changes.extend(fresh_baseline(&zh, &target.guid, &items, &|i| lib.get(i).is_some(), true).await?);
    }
    if done == 0 {
        return Err(AppError::new("还没有可以安装的译文，先翻译或自己填写"));
    }
    let id = community.change(root, label, "mods", changes).await?;
    Ok(json!({ "id": id, "count": done }))
}

/// 卸载某一端的译文。先把文件里的 AI 译文收进译文库，之后可以直接再装。
pub async fn remove(paths: &Paths, community: &CommunityLocalization, root: &str, guids: &[String], label: &str) -> AppResult<Value> {
    let at = Path::new(root);
    let zh = zh_dir(at);
    let mut changes: Vec<FileChange> = Vec::new();
    for guid in guids {
        check_guid(guid)?;
        let (dir, id) = (at.join(zh), guid.clone());
        let inst = run_blocking(move || installed(&dir, &id)).await?;
        if let Ok((cfg, _)) = source(at, guid).await {
            keep_ai(paths, guid, &items_of(&cfg), &inst).await?;
        }
        changes.extend(inst.files.iter().map(|rel| FileChange { path: format!("{zh}/{rel}"), after: None }));
    }
    if changes.is_empty() {
        return Err(AppError::new("没有找到要卸载的汉化文件，请刷新列表"));
    }
    let id = community.change(root, label, "mods-remove", changes).await?;
    Ok(json!({ "id": id, "count": guids.len() }))
}

async fn keep_ai(paths: &Paths, guid: &str, items: &[Item], inst: &Installed) -> AppResult<()> {
    let Some(body) = inst.docs.iter().find(|(l, _)| *l == Layer::Ai).and_then(|(l, doc)| l.body(doc)) else { return Ok(()) };
    let _guard = LOCK.lock().await;
    let mut lib = library(paths, guid).await?;
    let list: Vec<Translated> = items
        .iter()
        .filter(|i| lib.get(i).is_none())
        .map(|i| { let (z, dz) = find_in(body, i, items); Translated { id: i.id.clone(), z, dz } })
        .filter(|t| !t.z.is_empty() || !t.dz.is_empty())
        .collect();
    if list.is_empty() {
        return Ok(());
    }
    let now = now_iso();
    put(&mut lib, items, &list, "ai", &now);
    lib.guid = guid.to_string();
    lib.seen = items.iter().map(|i| i.id.clone()).collect();
    if lib.at.is_empty() {
        lib.at = now;
    }
    store(paths, guid, &lib).await
}

/// 停用或启用：给译文文件加上或去掉 `.disabled`。
pub async fn toggle(community: &CommunityLocalization, root: &str, guids: &[String], on: bool) -> AppResult<Value> {
    let zh = Path::new(root).join(zh_dir(Path::new(root)));
    let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
    for guid in guids {
        check_guid(guid)?;
        let (dir, id) = (zh.clone(), guid.clone());
        let inst = run_blocking(move || installed(&dir, &id)).await?;
        for rel in &inst.files {
            let off = rel.ends_with(".disabled");
            if off == on {
                let to = if on { rel.trim_end_matches(".disabled").to_string() } else { format!("{rel}.disabled") };
                moves.push((zh.join(rel), zh.join(to)));
            }
        }
    }
    if moves.is_empty() {
        return Err(AppError::new("没有找到汉化文件，请刷新列表"));
    }
    community.rename_all(&moves).await?;
    Ok(json!({ "count": guids.len(), "on": on }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Project;

    pub(super) fn attr(guid: &str, name: &str, version: &str) -> Vec<u8> {
        let mut out = vec![1, 0];
        for text in [guid, name, version] {
            out.push(text.len() as u8);
            out.extend(text.as_bytes());
        }
        out.extend([0, 0]);
        out
    }

    /// 只有特性数据的假 DLL
    pub(super) fn dll(guid: &str, name: &str, version: &str, extra: &str) -> Vec<u8> {
        let mut out = b"MZ....BepInPlugin....ConfigEntry....".to_vec();
        out.extend(extra.as_bytes());
        out.extend(attr(guid, name, version));
        out.extend([0; 16]);
        out
    }

    /// 依赖某个模组的插件，里面带着这些文字
    pub(super) fn helper(guid: &str, name: &str, version: &str, dep: &str, texts: &[&str]) -> Vec<u8> {
        let mut out = dll(guid, name, version, "BepInDependency");
        out.extend([1, 0, dep.len() as u8]);
        out.extend(dep.as_bytes());
        out.extend([1, 0, 0, 0, 0, 0]);
        out.extend(own::tests::heap(texts));
        out
    }

    const CFG: &str = "## Settings file was created by plugin Demo Mod v1.2.0\n## Plugin GUID: com.demo.mod\n\n[1. General]\n\n\
        ## Show the panel.\n## Second line.\n# Setting type: Boolean\n# Default value: true\nEnabled = true\n\n\
        ## Where to show it.\n# Setting type: PanelAnchor\n# Default value: TopLeft\n# Acceptable values: TopLeft, BottomRight\nAnchor = TopLeft\n\n\
        [2. Keys]\n\n# Setting type: KeyboardShortcut\n# Default value: \nToggle = F9\n\n\
        ## 中文说明\n# Setting type: Boolean\n# Default value: true\n启用 = true\n\n\
        Old setting = 1\n";

    pub(super) struct World {
        pub base: PathBuf,
        pub root: PathBuf,
        pub paths: Paths,
        pub community: Arc<CommunityLocalization>,
    }

    impl World {
        pub fn new(tag: &str) -> Self {
            let base = std::env::temp_dir().join(format!("spt-modloc-{tag}-{}", crate::util::uid()));
            let root = base.join("game");
            for dir in ["BepInEx/plugins/zh-cn", "BepInEx/config"] {
                std::fs::create_dir_all(root.join(dir)).unwrap();
            }
            let paths = Paths::new(base.join("app"), base.join("data"));
            let world = Self { community: CommunityLocalization::new(&paths), base, root, paths };
            world.write("BepInEx/plugins/DemoMod/Demo.dll", dll("com.demo.mod", "Demo Mod", "1.2.0", ""));
            world.write("BepInEx/plugins/ConfigurationManager.zh-cn.dll", dll("com.bepis.configurationmanager.zh", "CM", "2.14.2", ""));
            world.write("BepInEx/config/com.demo.mod.cfg", CFG);
            world
        }
        pub fn write(&self, rel: &str, data: impl AsRef<[u8]>) {
            let path = self.root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, data).unwrap();
        }
        pub fn read(&self, rel: &str) -> Option<String> {
            std::fs::read_to_string(self.root.join(rel)).ok()
        }
        pub fn json(&self, rel: &str) -> Value {
            serde_json::from_str(&self.read(rel).unwrap()).unwrap()
        }
        pub fn at(&self) -> &str {
            self.root.to_str().unwrap()
        }
        pub fn project(&self) -> Project {
            Project { id: "main".into(), name: "主端".into(), path: self.at().into(), kind: "main".into() }
        }
        pub async fn list(&self) -> Value {
            list(&self.paths, self.at(), Partners::new()).await.unwrap()
        }
        pub async fn first(&self) -> Value {
            self.list().await["items"][0].clone()
        }
        pub async fn put(&self, by: &str, rows: &[(&str, &str, &str)]) -> u64 {
            let rows: Vec<Translated> =
                rows.iter().map(|(id, z, dz)| Translated { id: id.to_string(), z: z.to_string(), dz: dz.to_string() }).collect();
            save(&self.paths, self.at(), "com.demo.mod", &rows, by, "test-model").await.unwrap()["saved"].as_u64().unwrap()
        }
        pub async fn install(&self) -> AppResult<Value> {
            let target = Target { guid: "com.demo.mod".into(), title: "演示模组".into() };
            install(&self.paths, &self.community, self.at(), &[target], "测试").await
        }
        pub async fn row(&self, id: &str) -> Value {
            let all = content(&self.paths, self.at(), "com.demo.mod").await.unwrap();
            all["items"].as_array().unwrap().iter().find(|r| r["id"] == id).cloned().unwrap()
        }
    }

    impl Drop for World {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    const API: &str = "BepInEx/plugins/zh-cn/translations/com.demo.mod_API.jsonc";
    const ALL: [(&str, &str, &str); 7] = [
        ("c:1. General", "1. 常规", ""),
        ("s:[1. General]Enabled", "启用面板", "显示面板。\n第二行。"),
        ("s:[1. General]Anchor", "位置", "显示在哪里。"),
        ("c:2. Keys", "2. 按键", ""),
        ("s:[2. Keys]Toggle", "切换", ""),
        ("o:PanelAnchor.TopLeft", "左上", ""),
        ("o:PanelAnchor.BottomRight", "右下", ""),
    ];

    fn sample() -> (Cfg, Vec<Item>) {
        let cfg = parse_cfg(CFG, "x");
        let items = items_of(&cfg);
        (cfg, items)
    }

    fn body(doc: Value) -> Installed {
        Installed { on: true, docs: vec![(Layer::Ai, doc)], files: vec!["x".into()], time: 0 }
    }

    #[test]
    fn reads_plugin_attributes() {
        let mut bytes = dll("com.a.one", "One", "1.0.0", "");
        // 依赖声明只有两个字符串，不能当成插件
        bytes.extend([1, 0, 9]);
        bytes.extend(b"com.a.dep");
        bytes.push(5);
        bytes.extend(b"1.0.0");
        bytes.extend([0, 0]);
        bytes.extend(attr("com.a.two", "名字 Two", "2.1.0-beta.1"));
        bytes.extend(attr("COM.A.ONE", "One again", "1.0.0"));
        let found = plugins_in(&bytes);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].guid.as_str(), found[0].version.as_str()), ("com.a.one", "1.0.0"));
        assert_eq!(found[1].name, "名字 Two");
        assert!(plugins_in(&attr("com.a.one", "One", "1.0.0")).is_empty(), "没有引用 BepInPlugin 的不算");
    }

    #[test]
    fn parses_settings_file() {
        let (cfg, items) = sample();
        assert_eq!(cfg.guid, "com.demo.mod", "以文件头里的标识为准");
        assert_eq!(cfg.settings.len(), 4, "没有类型的旧设置要跳过");
        assert_eq!(cfg.settings[0].about, "Show the panel.\nSecond line.");
        assert!(cfg.settings[2].about.is_empty(), "上一条的说明不能串过来");
        let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(items.iter().filter(|i| i.needed()).count(), ALL.len());
        for (id, _, _) in ALL {
            assert!(ids.contains(&id), "{id}");
        }
        assert!(!items.iter().find(|i| i.a == "启用").unwrap().needed(), "本来就是中文的不用翻");
        assert_eq!(parse_cfg("[A]\r\n# Setting type: Int32\r\nB = 1\r\n", "stem").guid, "stem");
    }

    #[test]
    fn skips_choices_that_are_not_words() {
        let make = |kind: &str, values: &[&str]| Setting {
            kind: kind.into(),
            values: values.iter().map(|v| v.to_string()).collect(),
            ..Setting::default()
        };
        assert!(is_enum(&make("Mode", &["Off", "OnlyMe"])));
        assert!(!is_enum(&make("String", &["en", "zh"])));
        assert!(!is_enum(&make("KeyCode", &["A", "B"])));
        assert!(!is_enum(&make("Mode", &[])));
        assert!(!is_enum(&make("Mode", &["1x", "2x"])));
        let many: Vec<String> = (0..MAX_MEMBERS + 1).map(|n| format!("M{n}")).collect();
        assert!(!is_enum(&make("Mode", &many.iter().map(String::as_str).collect::<Vec<_>>())));
    }

    #[test]
    fn layers_follow_the_plugin_order() {
        let (_, items) = sample();
        let item = items.iter().find(|i| i.a == "Enabled").unwrap();
        let doc = |z: &str, dz: &str| json!({ "ConfigEntries": { "Enabled": { "DispName": z, "Description": dz } } });
        let mut inst = Installed {
            on: true,
            docs: vec![(Layer::Pack, doc("社区", "")), (Layer::Ai, json!({ "AI": doc("智能", "智能说明") }))],
            ..Installed::default()
        };
        let shown = show(item, &items, &Library::default(), &inst);
        assert_eq!((shown.z.as_str(), shown.dz.as_str(), shown.by.as_str()), ("社区", "智能说明", "pack"));
        inst.docs.push((Layer::Game, json!({ "Manual": doc("手动", "") })));
        assert_eq!(show(item, &items, &Library::default(), &inst).z, "手动");
    }

    #[test]
    fn same_name_needs_its_category() {
        let cfg = parse_cfg("[A]\n# Setting type: Boolean\nOn = true\n[B]\n# Setting type: Boolean\nOn = true\n", "g");
        let items = items_of(&cfg);
        let doc = json!({ "On": { "DispName": "不该用" }, "[B]On": { "DispName": "开启" } });
        let doc = json!({ "ConfigEntries": doc });
        let find = |id: &str| find_in(doc.as_object().unwrap(), items.iter().find(|i| i.id == id).unwrap(), &items).0;
        assert_eq!(find("s:[A]On"), "");
        assert_eq!(find("s:[B]On"), "开启");
    }

    #[test]
    fn choices_match_full_type_names() {
        assert!(same_type("Mode", "Mode") && same_type("Demo.Plugin+Mode", "Mode") && same_type("Demo.Mode", "Mode"));
        assert!(!same_type("Demo.OtherMode", "Mode"));
    }

    #[test]
    fn merging_keeps_others_and_drops_tracking() {
        let (_, items) = sample();
        let mut lib = Library::default();
        put(&mut lib, &items, &[Translated { id: "s:[1. General]Enabled".into(), z: "新".into(), dz: "新说明".into() }], "ai", "t");
        put(&mut lib, &items, &[Translated { id: "o:PanelAnchor.TopLeft".into(), z: "左上".into(), dz: String::new() }], "ai", "t");
        let old = json!({
            "LayerTrackingVersion": 1, "Tracking": { "AI": {} }, "Other": 5,
            "AI": {
                "ConfigEntries": { "Enabled": { "DispName": "旧", "Extra": 1 }, "[9]Gone": { "DispName": "留着" } },
                "Enum": { "Demo.PanelAnchor": { "BottomRight": "右下" } }
            }
        });
        let doc = merge_doc(Some(old), "演示", &items, &lib);
        assert!(doc.get("LayerTrackingVersion").is_none() && doc.get("Tracking").is_none());
        assert_eq!(doc["Other"], 5);
        assert_eq!(doc["AI"]["PluginInfo"]["PluginName"], "演示");
        let entries = &doc["AI"]["ConfigEntries"];
        assert_eq!(entries["Enabled"], json!({ "Extra": 1 }), "不带分类的旧写法会盖住新的");
        assert_eq!(entries["[1. General]Enabled"]["DispName"], "新");
        assert_eq!(entries["[9]Gone"]["DispName"], "留着");
        assert_eq!(doc["AI"]["Enum"]["Demo.PanelAnchor"], json!({ "BottomRight": "右下", "TopLeft": "左上" }));
        assert!(!is_dirty(&items, &lib, &body(doc)));
    }

    #[test]
    fn baseline_drops_only_stale_records() {
        let (_, items) = sample();
        let mut lib = Library::default();
        put(&mut lib, &items, &[Translated { id: "s:[1. General]Enabled".into(), z: "新".into(), dz: "说明".into() }], "ai", "t");
        let mut doc = json!({ "Tracking": {
            "AI": { "setting|[1. General]Enabled|DispName": { "Source": "Enabled" }, "setting|Anchor|DispName": { "Source": "Anchor" } },
            "Baseline": {
                "setting|[1. General]Enabled|DispName": { "Source": "Enabled" },
                "setting|[1. General]Enabled|Description": { "Source": "Old text." }
            }
        } });
        let written = |i: &Item| lib.get(i).is_some();
        assert!(refresh_baseline(&mut doc, &items, &written, true));
        assert_eq!(doc["Tracking"]["AI"], json!({ "setting|Anchor|DispName": { "Source": "Anchor" } }));
        assert_eq!(doc["Tracking"]["Baseline"], json!({ "setting|[1. General]Enabled|DispName": { "Source": "Enabled" } }));
        assert!(!refresh_baseline(&mut doc, &items, &written, true));
        assert!(!refresh_baseline(&mut json!({}), &items, &written, true));
    }

    #[test]
    fn own_edits_survive_ai() {
        let (_, items) = sample();
        let id = "s:[1. General]Enabled";
        let row = |z: &str, dz: &str| [Translated { id: id.into(), z: z.into(), dz: dz.into() }];
        let mut lib = Library::default();
        put(&mut lib, &items, &row("我的", ""), "me", "t");
        assert_eq!(put(&mut lib, &items, &row("机器", "机器说明"), "ai", "t"), 1);
        assert_eq!((lib.items[id].z.as_str(), lib.items[id].dz.as_str(), lib.items[id].by.as_str()), ("我的", "机器说明", "me"));
        assert_eq!(put(&mut lib, &items, &row("机器", "再来"), "ai", "t"), 0);
        // 清空就是不要译文：已装的那份不再补上，更新后从文件里拿掉，AI 可以重新翻
        let inst = body(merge_doc(None, "", &items, &lib));
        put(&mut lib, &items, &row("", ""), "me", "t");
        let item = items.iter().find(|i| i.id == id).unwrap();
        assert_eq!(show(item, &items, &lib, &inst).z, "");
        assert!(is_dirty(&items, &lib, &inst));
        let cleared = body(merge_doc(Some(inst.docs[0].1.clone()), "", &items, &lib));
        assert!(!is_dirty(&items, &lib, &cleared));
        assert_eq!(cleared.docs[0].1["AI"]["ConfigEntries"], json!({}));
        put(&mut lib, &items, &row("机器", ""), "ai", "t");
        assert_eq!((lib.items[id].z.as_str(), lib.items[id].by.as_str()), ("机器", "ai"));
    }

    #[test]
    fn tolerates_hand_written_files() {
        assert_eq!(parse_doc("\u{feff}{ // 注释\n \"a\": [1, 2,],\n}").unwrap()["a"], json!([1, 2]));
        assert!(parse_doc("{ 坏的").is_none());
    }

    #[tokio::test]
    async fn whole_round() {
        let w = World::new("round");
        let start = w.first().await;
        assert_eq!((start["key"].as_str(), start["cfg"].as_bool()), (Some("DemoMod"), Some(true)));
        assert_eq!((start["n"].as_u64(), start["done"].as_u64()), (Some(7), Some(0)));
        assert!(w.install().await.is_err(), "没有译文时不能装");
        w.put("me", &[("s:[1. General]Anchor", "位置", "")]).await;
        let half = w.first().await;
        assert_eq!((half["some"].as_u64(), half["done"].as_u64()), (Some(1), Some(0)), "说明还没译");
        w.put("me", &[("s:[1. General]Anchor", "", "")]).await;
        assert_eq!(w.put("ai", &ALL).await, 7);
        assert_eq!(w.put("ai", &[("s:[9]No", "x", "")]).await, 0);
        let saved = w.first().await;
        assert_eq!((saved["fresh"].as_u64(), saved["some"].as_u64()), (Some(0), Some(7)));
        assert_eq!((saved["done"].as_u64(), saved["installed"].as_bool(), saved["model"].as_str()), (Some(7), Some(false), Some("test-model")));
        assert!(w.read(API).is_none(), "翻译不会动游戏目录");

        let id = w.install().await.unwrap()["id"].as_str().unwrap().to_string();
        let doc = w.json(API);
        assert_eq!(doc["AI"]["PluginInfo"]["PluginName"], "演示模组");
        assert_eq!(doc["AI"]["ConfigEntries"]["[1. General]Anchor"], json!({ "Category": "1. 常规", "DispName": "位置", "Description": "显示在哪里。" }));
        assert!(w.community.is_mods(&id).await);
        let now = w.first().await;
        assert_eq!((now["installed"].as_bool(), now["on"].as_bool(), now["dirty"].as_bool()), (Some(true), Some(true), Some(false)));

        // 改一条：要更新；更新后一致
        w.put("me", &[("s:[2. Keys]Toggle", "开关", "")]).await;
        assert_eq!(w.first().await["dirty"], true);
        w.install().await.unwrap();
        assert_eq!(w.first().await["dirty"], false);
        assert_eq!(w.row("s:[2. Keys]Toggle").await["by"], "me");

        // 停用、启用
        let guids = ["com.demo.mod".to_string()];
        toggle(&w.community, w.at(), &guids, false).await.unwrap();
        assert!(w.read(API).is_none() && w.read(&format!("{API}.disabled")).is_some());
        assert_eq!((w.first().await["installed"].as_bool(), w.first().await["on"].as_bool()), (Some(true), Some(false)));
        toggle(&w.community, w.at(), &guids, true).await.unwrap();
        assert!(w.read(API).is_some());
        toggle(&w.community, w.at(), &guids, false).await.unwrap();
        w.install().await.unwrap();
        assert!(w.read(API).is_some() && w.read(&format!("{API}.disabled")).is_none(), "停用着重新安装会一起恢复");

        // 卸载、撤销卸载
        let before = w.read(API);
        let id = remove(&w.paths, &w.community, w.at(), &guids, "卸载").await.unwrap()["id"].as_str().unwrap().to_string();
        assert!(w.read(API).is_none());
        assert_eq!((w.first().await["installed"].as_bool(), w.first().await["done"].as_u64()), (Some(false), Some(7)));
        w.community.restore(w.at(), &id).await.unwrap();
        assert_eq!(w.read(API), before);
        let history = w.community.history(w.at()).await.unwrap();
        assert!(history["records"].as_array().unwrap().iter().any(|r| r["kind"] == "mods-remove"));
        assert!(remove(&w.paths, &w.community, w.at(), &["com.none".to_string()], "").await.is_err());
    }

    #[tokio::test]
    async fn changed_source_asks_again() {
        let w = World::new("changed");
        w.put("ai", &ALL).await;
        w.install().await.unwrap();
        w.write("BepInEx/config/com.demo.mod.cfg", CFG.replace("Where to show it.", "Where to put it.").replace("Toggle =", "Toggle panel ="));
        let now = w.first().await;
        assert_eq!((now["n"].as_u64(), now["done"].as_u64(), now["fresh"].as_u64()), (Some(7), Some(5), Some(2)));
        let row = w.row("s:[1. General]Anchor").await;
        assert_eq!((row["z"].as_str(), row["dz"].as_str()), (Some("位置"), Some("")), "说明变了，只有说明要重翻");
    }

    #[tokio::test]
    async fn pack_stays_and_ai_is_kept_on_removal() {
        let w = World::new("pack");
        let pack = "BepInEx/plugins/zh-cn/com.demo.mod.jsonc";
        let text = "{ // 社区\n \"ConfigEntries\": { \"Enabled\": { \"DispName\": \"社区译名\" } } }";
        w.write(pack, text);
        w.write(API, r#"{"AI":{"ConfigEntries":{"Anchor":{"DispName":"锚点"}}}}"#);
        assert_eq!(w.row("s:[1. General]Enabled").await["by"], "pack");
        w.put("ai", &ALL).await;
        w.install().await.unwrap();
        assert_eq!(w.read(pack).unwrap(), text, "不动社区汉化");
        assert_eq!(w.row("s:[1. General]Enabled").await["z"], "社区译名");
        // 只有插件自己译过的，卸载前先收进管理器
        let w = World::new("keep");
        w.write(API, r#"{"AI":{"ConfigEntries":{"Anchor":{"DispName":"锚点"}}}}"#);
        remove(&w.paths, &w.community, w.at(), &["com.demo.mod".to_string()], "").await.unwrap();
        assert_eq!(w.row("s:[1. General]Anchor").await["z"], "锚点");
    }

    #[tokio::test]
    async fn front_states() {
        let w = World::new("front");
        let dll_at = "BepInEx/plugins/ConfigurationManager.zh-cn.dll";
        let state = |v: &Value| (v["front"]["state"].as_str().unwrap().to_string(), v["front"]["want"].as_str().unwrap().to_string());
        assert_eq!(state(&w.list().await), ("ok".into(), "Mono".into()));
        w.write("GameAssembly.dll", "x");
        assert_eq!(state(&w.list().await), ("bad".into(), "IL2CPP".into()));
        w.write(dll_at, dll("com.bepis.zh", "CM", "2.14.2", "BepInEx.Unity.IL2CPP"));
        assert_eq!(state(&w.list().await).0, "ok");
        std::fs::remove_file(w.root.join("GameAssembly.dll")).unwrap();
        w.write(dll_at, dll("com.bepis.zh", "CM", "1.9.10", ""));
        assert_eq!(state(&w.list().await).0, "old");

        // 关闭插件会把译文一起移走：还能看到、能卸载，但不能安装
        w.write(dll_at, dll("com.bepis.zh", "CM", "2.14.2", "x"));
        w.put("ai", &ALL).await;
        w.install().await.unwrap();
        let off = w.root.join("BepInEx/plugins_disabled");
        std::fs::create_dir_all(&off).unwrap();
        for name in ["ConfigurationManager.zh-cn.dll", "zh-cn"] {
            std::fs::rename(w.root.join("BepInEx/plugins").join(name), off.join(name)).unwrap();
        }
        let now = w.list().await;
        assert_eq!((state(&now).0.as_str(), now["items"][0]["installed"].as_bool()), ("off", Some(true)));
        assert!(w.install().await.unwrap_err().to_string().contains("已关闭"));
        let id = remove(&w.paths, &w.community, w.at(), &["com.demo.mod".to_string()], "").await.unwrap()["id"].as_str().unwrap().to_string();
        assert_eq!(w.first().await["installed"], false);
        w.community.restore(w.at(), &id).await.unwrap();
        std::fs::remove_file(off.join("ConfigurationManager.zh-cn.dll")).unwrap();
        assert_eq!(state(&w.list().await).0, "none");
    }

    #[tokio::test]
    async fn mods_without_settings_are_counted_apart() {
        let w = World::new("plain");
        let mut quiet = b"BepInPlugin".to_vec();
        quiet.extend(attr("com.quiet", "Quiet", "1.0.0"));
        w.write("BepInEx/plugins/Quiet.dll", quiet);
        w.write("BepInEx/plugins/New.dll", dll("com.new", "New", "1.0.0", ""));
        w.write("BepInEx/plugins/spt/spt.dll", dll("com.spt", "SPT", "4.0.0", ""));
        let now = w.list().await;
        let find = |v: &Value, guid: &str| v["items"].as_array().unwrap().iter().find(|i| i["guid"] == guid).cloned();
        assert_eq!(now["plain"], json!(["Quiet.dll"]));
        assert_eq!(find(&now, "com.new").unwrap()["cfg"], false);
        assert!(find(&now, "com.spt").is_none());
        // 进过游戏仍然没有设置文件，说明它没有设置项
        w.write("BepInEx/LogOutput.log", "[Info   :   BepInEx] Loading [New 1.0.0]\r\n");
        assert_eq!(w.list().await["plain"], json!(["New.dll", "Quiet.dll"]));
    }

    #[tokio::test]
    async fn failed_write_changes_nothing() {
        let w = World::new("fail");
        w.write("BepInEx/config/a.txt", "1");
        // 第二个目标是目录，写不进去
        std::fs::create_dir_all(w.root.join("BepInEx/config/dir/sub")).unwrap();
        let change = |path: &str| FileChange { path: path.into(), after: Some(b"2".to_vec()) };
        let list = vec![change("BepInEx/config/a.txt"), change("BepInEx/config/dir")];
        assert!(w.community.change(w.at(), "x", "mods", list).await.is_err());
        assert_eq!(w.read("BepInEx/config/a.txt").unwrap(), "1");
        assert!(w.community.change(w.at(), "x", "mods", vec![change("BepInEx/../../x")]).await.is_err());
        // 失败后能继续用，内容一样时不留记录
        let same = FileChange { path: "BepInEx/config/a.txt".into(), after: Some(b"1".to_vec()) };
        assert_eq!(w.community.change(w.at(), "x", "mods", vec![same]).await.unwrap(), "");
        let gone = w.root.join("none.txt");
        let moves = [(w.root.join("BepInEx/config/a.txt"), w.root.join("BepInEx/config/b.txt")), (gone.clone(), gone)];
        assert!(w.community.rename_all(&moves).await.is_err());
        assert_eq!(w.read("BepInEx/config/a.txt").unwrap(), "1");
    }

    #[tokio::test]
    async fn works_through_links() {
        let w = World::new("links");
        let real = w.base.join("shared");
        let link = w.root.join("BepInEx").join("plugins");
        std::fs::rename(&link, &real).unwrap();
        std::fs::create_dir(&link).unwrap();
        crate::instances::create_junction(&real, &link).unwrap();
        assert_eq!(w.first().await["key"], "DemoMod");
        w.put("ai", &ALL).await;
        w.install().await.unwrap();
        assert!(real.join("zh-cn/translations/com.demo.mod_API.jsonc").is_file());
        assert_eq!(w.first().await["on"], true);
        toggle(&w.community, w.at(), &["com.demo.mod".to_string()], false).await.unwrap();
        remove(&w.paths, &w.community, w.at(), &["com.demo.mod".to_string()], "").await.unwrap();
        assert_eq!(w.first().await["installed"], false);
    }

    #[tokio::test]
    async fn rejects_bad_ids() {
        let w = World::new("ids");
        for guid in ["", "..", "a/b", "a\\b", "C:x"] {
            assert!(content(&w.paths, w.at(), guid).await.is_err(), "{guid}");
            assert!(toggle(&w.community, w.at(), &[guid.to_string()], true).await.is_err(), "{guid}");
        }
    }

    /// 只读核对真实目录：`SPT_LOC_ROOT=<游戏目录> cargo test real_root -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn real_root() {
        let Ok(root) = std::env::var("SPT_LOC_ROOT") else { return };
        let data = std::env::temp_dir().join(format!("spt-modloc-real-{}", crate::util::uid()));
        let paths = Paths::new(data.clone(), data);
        let start = std::time::Instant::now();
        let all = list(&paths, &root, Partners::new()).await.unwrap();
        let first = start.elapsed();
        let items = all["items"].as_array().unwrap();
        let sum = |key: &str| items.iter().filter_map(|i| i[key].as_u64()).sum::<u64>();
        let own = items.iter().filter(|i| i["self"] == true).count();
        let waiting = items.iter().filter(|i| i["cfg"] == false).count();
        println!(
            "{} 个插件，{waiting} 个没有设置文件，{own} 个自带中文，{} 条要翻译，{} 个设置，{} 个没有设置界面，插件 {}，用时 {first:?}",
            items.len(), sum("n"), sum("sets"), all["plain"].as_array().unwrap().len(), all["front"]
        );
        let again = std::time::Instant::now();
        list(&paths, &root, Partners::new()).await.unwrap();
        println!("第二次 {:?}", again.elapsed());
        for i in items {
            println!(
                "  {} | {} {} | cfg {} | {}/{} 条，{} 字符 | 分类 {} | 自带 {} 部分 {}（{} 条）语言文件 {} | 窗口 {} | 插件 {}",
                i["key"], i["guid"], i["version"], i["cfg"], i["done"], i["n"], i["chars"], i["cats"].as_array().map_or(0, Vec::len),
                i["self"], i["part"], i["zh"], i["langs"], i["window"], i["plug"]
            );
        }
        println!("  没有设置界面：{}", all["plain"]);
    }
}
