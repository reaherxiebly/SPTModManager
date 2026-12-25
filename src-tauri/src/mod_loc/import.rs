//! 给一个模组导入别人做好的汉化：先认出是哪一种、列清楚会改什么，用户确认后才动游戏目录。
//!
//! | 种类 | 里面有什么 | 怎么装 |
//! |---|---|---|
//! | `text` | F12 译文 | 写成 `<GUID>_Manual.jsonc`，优先级比 AI 译文高，AI 译文留着 |
//! | `plug` | 独立的汉化插件 | 放进 `BepInEx\plugins`，不动模组本体 |
//! | `swap` | 改过的模组本体 | 先备份再替换，可以换回来 |
//! | `other` | 给别的模组的 | 不装，告诉用户是给谁的 |
//! | `web` | 链接是网页 | 不下载，让用户在浏览器里打开 |
//! | `bad` | 都不是 | 说明原因，列出里面有什么 |
//!
//! 认出来的内容先放在临时目录，装的时候按编号取，不重新下载，也不会装成别的东西。

use super::patch::{self, slashed, Now, Patch, OFF};
use super::{
    dll_info, find_in, installed, is_han, items_of, library, own, pretty, run_blocking, scan, scan_dlls, Dll, Found, Installed,
    Item, Layer, Partners, Scan, FRONT_DLL, LAYERS, ZH_DIR,
};
use crate::community_loc::{CommunityLocalization, FileChange};
use crate::config::Project;
use crate::download::{DownloadMode, DownloadRequest, Net};
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{norm_key, now_iso, sha256_hex, token32};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use tokio::sync::Mutex;

/// 同时留着几份认出来的内容；再多就清掉最早的
const KEEP: usize = 4;
const MAX_FILES: usize = 2_000;
const MAX_JSON: u64 = 25 * 1024 * 1024;
/// 会写进安装记录的内容总量
const MAX_BYTES: u64 = 60 * 1024 * 1024;

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("内置正则")
}

static ARCHIVE: Lazy<Regex> = Lazy::new(|| regex(r"(?i)\.(?:zip|7z|rar)$"));
static FILE_LINK: Lazy<Regex> = Lazy::new(|| regex(r"(?i)\.(?:zip|7z|rar|jsonc?|dll)$"));
/// `<GUID>_Manual.jsonc`、`<GUID>.overrides.jsonc` 这些写法
static TEXT_NAME: Lazy<Regex> = Lazy::new(|| regex(r"(?i)^(.+?)(?:_(manual|api|mt))?(\.overrides)?\.jsonc?$"));
/// 给人看的说明，不装进游戏目录
static README: Lazy<Regex> = Lazy::new(|| {
    regex(r"(?i)\.(?:md|pdf|url|lnk|html?|docx?)$|^(?:read ?me|license|licence|changelog|credits|.*(?:说明|更新日志|教程|必读|须知)).*\.(?:txt|rtf)$")
});
static PICTURE: Lazy<Regex> = Lazy::new(|| regex(r"(?i)\.(?:png|jpe?g|gif|webp|bmp)$"));

#[derive(Debug, Clone, PartialEq)]
struct PackFile {
    /// 相对压缩包，用 `/` 分隔
    rel: String,
    path: PathBuf,
    size: u64,
}

impl PackFile {
    fn name(&self) -> &str {
        self.rel.rsplit('/').next().unwrap_or("")
    }

    fn dir(&self) -> &str {
        self.rel.rsplit_once('/').map_or("", |(dir, _)| dir)
    }

    fn is_dll(&self) -> bool {
        self.rel.to_lowercase().ends_with(".dll")
    }
}

/// 要写的一个文件
#[derive(Debug, Clone, PartialEq)]
struct Put {
    /// 相对游戏目录
    to: String,
    from: PathBuf,
    /// 游戏目录里原来就有
    replaces: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Plan {
    Text { body: Vec<u8> },
    Files { swap: bool, name: String, version: String, dll: String, puts: Vec<Put> },
}

struct Pending {
    token: String,
    /// 文件或文件夹
    input: PathBuf,
    name: String,
    temp: Option<PathBuf>,
    root: PathBuf,
    guid: String,
    plan: Option<Plan>,
}

static PENDING: Lazy<Mutex<Vec<Pending>>> = Lazy::new(Default::default);

// ---------------------------------------------------------------- 认出是哪一种

/// 压缩包里的一份 F12 译文
struct Doc<'a> {
    file: &'a PackFile,
    /// 文件名里写的模组标识
    guid: String,
    layer: Layer,
    /// 换成社区汉化的写法：内容直接在最外层
    body: Value,
    /// 原来就是这种写法，可以原样保存
    plain: bool,
}

struct Pack<'a> {
    files: &'a [PackFile],
    dlls: Vec<(&'a PackFile, Dll)>,
    docs: Vec<Doc<'a>>,
    /// 带着中文语言文件
    chinese: bool,
}

fn sections(body: &Value) -> bool {
    ["ConfigEntries", "Setting", "Enum"].iter().any(|name| body.get(name).is_some_and(Value::is_object))
}

fn read_doc(file: &PackFile) -> Option<Doc<'_>> {
    let name = TEXT_NAME.captures(file.name())?;
    if file.size > MAX_JSON {
        return None;
    }
    let doc = super::parse_doc(&std::fs::read_to_string(&file.path).ok()?)?;
    let part = |layer: Layer| layer.body(&doc).map(|m| Value::Object(m.clone())).filter(sections);
    let game = name.get(3).is_some();
    let (layer, body, plain) = if sections(&doc) {
        (if game { Layer::Game } else { Layer::Pack }, doc.clone(), true)
    } else {
        let layer = [Layer::Game, Layer::Ai, Layer::Machine].into_iter().find(|l| part(*l).is_some())?;
        (layer, part(layer)?, false)
    };
    Some(Doc { file, guid: name[1].to_string(), layer, body, plain })
}

fn open_pack(files: &[PackFile]) -> Pack<'_> {
    let dlls = files
        .iter()
        .filter(|f| f.is_dll())
        .map(|f| {
            let dll = Dll { key: String::new(), enabled: true, parked: false, path: f.path.clone(), info: dll_info(&f.path) };
            (f, dll)
        })
        .collect();
    let chinese = files.iter().any(|f| own::lang_path(&f.rel) && own::has_chinese(&f.path));
    Pack { files, dlls, docs: files.iter().filter_map(read_doc).collect(), chinese }
}

/// 一个已经装着的模组
#[derive(Clone, Copy)]
struct Target<'a> {
    guid: &'a str,
    name: &'a str,
    version: &'a str,
    dll: &'a Dll,
}

fn targets(dlls: &[Dll]) -> Vec<Target<'_>> {
    dlls.iter()
        .filter(|d| !d.parked && patch::target_of(d, dlls).is_none())
        .flat_map(|dll| dll.info.plugins.iter().map(move |p| Target { guid: &p.guid, name: &p.name, version: &p.version, dll }))
        .collect()
}

fn declares(dll: &Dll, guid: &str) -> bool {
    dll.info.plugins.iter().any(|p| p.guid.eq_ignore_ascii_case(guid))
}

fn depends(dll: &Dll, guid: &str) -> bool {
    dll.info.deps.iter().any(|d| d.guid.eq_ignore_ascii_case(guid))
}

/// 名字里带着模组的名字
fn named_after(file: &PackFile, dll: &Dll, target: &Target) -> bool {
    let plugins = dll.info.plugins.iter().flat_map(|p| [p.guid.as_str(), p.name.as_str()]);
    let names: Vec<String> = plugins.chain([file.name()]).map(norm_key).collect();
    let last = target.guid.rsplit('.').next().unwrap_or("");
    let own = [norm_key(last), norm_key(target.name)];
    own.iter().any(|o| o.len() >= 4 && names.iter().any(|n| n.contains(o.as_str())))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Swap,
    Plug,
    Text,
}

impl Pack<'_> {
    /// 这个 DLL 是汉化插件：名字写着，或者里面有中文、旁边有中文译文
    fn is_chinese(&self, dll: &Dll) -> bool {
        patch::is_marked(dll) || dll.info.han > 0 || self.chinese
    }

    /// 是模组本体：声明的就是它，或者没有声明、但和它的文件同名
    fn is_body(&self, file: &PackFile, dll: &Dll, target: &Target) -> bool {
        let same_file = target.dll.path.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(file.name()));
        declares(dll, target.guid) || (dll.info.plugins.is_empty() && same_file)
    }

    /// 能不能给这个模组用，是哪一种。`by_name` 表示没写明时按名字认。
    fn kind_for(&self, target: &Target, by_name: bool) -> Option<Kind> {
        if self.dlls.iter().any(|(f, d)| self.is_body(f, d, target)) {
            return Some(Kind::Swap);
        }
        let helper = |(f, d): &(&PackFile, Dll)| {
            !d.info.plugins.is_empty()
                && self.is_chinese(d)
                && if by_name { named_after(f, d, target) } else { depends(d, target.guid) }
        };
        if self.dlls.iter().any(helper) {
            return Some(Kind::Plug);
        }
        (!by_name && self.docs.iter().any(|d| d.guid.eq_ignore_ascii_case(target.guid))).then_some(Kind::Text)
    }
}

fn bad(why: &str, files: &[PackFile]) -> Value {
    const SHOW: usize = 8;
    let names: Vec<&str> = files.iter().take(SHOW).map(|f| f.rel.as_str()).collect();
    json!({ "kind": "bad", "why": why, "files": names, "more": files.len().saturating_sub(SHOW) })
}

/// 判断的依据和结果。`guid` 为空时由内容决定是给谁的。
struct Judge<'a> {
    root: &'a Path,
    scan: &'a Scan,
    base: Option<&'static str>,
    il2cpp: bool,
}

type Verdict = (Value, Option<Plan>);

impl Judge<'_> {
    fn found(&self, guid: &str) -> Option<&Found> {
        self.scan.found.iter().find(|f| f.plugin.guid.eq_ignore_ascii_case(guid))
    }

    fn judge(&self, pack: &Pack, guid: &str, now: impl Fn(&str) -> Option<Now>) -> AppResult<Verdict> {
        let all = targets(&self.scan.tree.dlls);
        let mine = all.iter().find(|t| t.guid.eq_ignore_ascii_case(guid)).copied();
        if !guid.is_empty() && mine.is_none() {
            return Err(AppError::new("没有找到这个模组，请刷新列表"));
        }
        if pack.dlls.iter().any(|(f, _)| FRONT_DLL.is_match(f.name())) {
            return Ok((bad("这是 F12 中文插件本身，不是某个模组的汉化。请在「添加汉化」里安装。", pack.files), None));
        }
        let fits = |t: &Target| [false, true].into_iter().find_map(|by_name| pack.kind_for(t, by_name));
        // 先看写明的，再看名字：自己的名字对得上，也可能写明了是给别人的
        let stated = || all.iter().find(|t| pack.kind_for(t, false).is_some()).copied();
        let named = || all.iter().find(|t| pack.kind_for(t, true).is_some()).copied();
        let (target, kind) = match mine {
            Some(me) => match pack.kind_for(&me, false) {
                Some(kind) => (me, Some(kind)),
                None => match stated() {
                    Some(other) => return Ok((self.other(&other, &pack.docs), None)),
                    None => match (pack.kind_for(&me, true), named()) {
                        (None, Some(other)) => return Ok((self.other(&other, &pack.docs), None)),
                        (kind, _) => (me, kind),
                    },
                },
            },
            None => match stated().or_else(&named) {
                Some(t) => (t, fits(&t)),
                None => return Ok((bad("", pack.files), None)),
            },
        };
        let kind = kind.or_else(|| self.guess(pack, &target));
        let Some(kind) = kind else { return Ok((bad(&self.why(pack), pack.files), None)) };
        let (mut value, plan) = match kind {
            Kind::Text => self.text(pack, &target),
            Kind::Plug | Kind::Swap => {
                if let Some(wrong) = pack.dlls.iter().find(|(_, d)| !d.info.plugins.is_empty() && d.info.il2cpp != self.il2cpp) {
                    let (theirs, ours) = if wrong.1.info.il2cpp { ("SPT 5", "SPT 4") } else { ("SPT 4", "SPT 5") };
                    return Ok((bad(&format!("这是给 {theirs} 做的，和现在的 {ours} 用的插件不通用。"), pack.files), None));
                }
                if kind == Kind::Swap { self.swap(pack, &target)? } else { self.plug(pack, &target, now(target.guid))? }
            }
        };
        value["guid"] = json!(target.guid);
        value["name"] = json!(target.name);
        value["version"] = json!(target.version);
        Ok((value, plan))
    }

    fn other(&self, target: &Target, docs: &[Doc]) -> Value {
        json!({ "kind": "other", "guid": target.guid, "name": target.name, "docs": docs.len() })
    }

    /// 没写明是给谁的：内容对得上就算
    fn guess(&self, pack: &Pack, target: &Target) -> Option<Kind> {
        if pack.dlls.iter().any(|(_, d)| !d.info.plugins.is_empty() && pack.is_chinese(d)) {
            return Some(Kind::Plug);
        }
        let items = self.found(target.guid)?.cfg.as_ref().map(items_of)?;
        let need = items.iter().filter(|i| i.needed()).count();
        let hits = |doc: &Doc| hit_count(&doc.body, &items);
        pack.docs.iter().any(|d| hits(d) > 0 && hits(d) * 5 >= need).then_some(Kind::Text)
    }

    /// 认不出来时，能说清楚的说清楚
    fn why(&self, pack: &Pack) -> String {
        if let Some(doc) = pack.docs.iter().find(|d| d.guid.contains('.')) {
            return format!("这是给 {} 的译文，没有安装这个模组。", doc.guid);
        }
        if pack.dlls.iter().any(|(_, d)| !d.info.plugins.is_empty()) {
            return "里面是模组，没有找到中文。要安装模组，请到「模组」页。".into();
        }
        if pack.chinese && pack.files.iter().any(|f| place(&f.rel, self.base).is_some()) {
            return "里面是放进游戏目录的语言文件，请在「添加汉化」里安装。".into();
        }
        String::new()
    }

    // ------------------------------------------------------------ F12 译文

    fn text(&self, pack: &Pack, target: &Target) -> Verdict {
        let items = self.found(target.guid).and_then(|f| f.cfg.as_ref()).map(items_of).unwrap_or_default();
        let named = |d: &&Doc| d.guid.eq_ignore_ascii_case(target.guid);
        let mut docs: Vec<&Doc> = pack.docs.iter().filter(named).collect();
        if docs.is_empty() {
            docs.extend(pack.docs.iter().max_by_key(|d| hit_count(&d.body, &items)));
        }
        // 优先级低的在前，后面的盖上去
        docs.sort_by_key(|d| std::cmp::Reverse(LAYERS.iter().position(|l| *l == d.layer)));
        let mut body = Value::Null;
        for doc in &docs {
            lay_over(&mut body, &doc.body);
        }
        // 只有一份、写法也对时原样保存，留住作者写的注释
        let whole = match docs.as_slice() {
            [only] if only.plain => std::fs::read(&only.file.path).ok(),
            _ => None,
        };
        let bytes = whole.unwrap_or_else(|| pretty(&body).unwrap_or_default());
        let empty = Map::new();
        let map = body.as_object().unwrap_or(&empty);
        let rows: Vec<Value> = items
            .iter()
            .filter(|i| i.needed())
            .map(|i| {
                let (z, dz) = find_in(map, i, &items);
                json!({ "kind": i.kind, "cat": i.cat, "a": i.a, "da": i.da, "z": z, "dz": dz, "ok": !z.is_empty() || !dz.is_empty() })
            })
            .collect();
        let hit = rows.iter().filter(|r| r["ok"] == true).count();
        let value = json!({
            "kind": "text", "n": rows.len(), "hit": hit, "cfg": !items.is_empty(), "rows": rows,
            "file": slashed(&format!("{ZH_DIR}/{}", Layer::Pack.files(target.guid)[0])),
            "others": pack.docs.len() - docs.len(),
        });
        (value, Some(Plan::Text { body: bytes }))
    }

    // ------------------------------------------------------------ 独立插件

    fn plug(&self, pack: &Pack, target: &Target, now: Option<Now>) -> AppResult<Verdict> {
        let real = |(_, d): &&(&PackFile, Dll)| !d.info.plugins.is_empty() && pack.is_chinese(d);
        let mains: Vec<&(&PackFile, Dll)> = pack.dlls.iter().filter(real).collect();
        let main = mains.iter().find(|(_, d)| depends(d, target.guid)).or(mains.first());
        let Some((file, dll)) = main.map(|m| (m.0, &m.1)) else { return Ok((bad("", pack.files), None)) };
        let plugin = &dll.info.plugins[0];
        let own_dir = format!("BepInEx/plugins/{}", crate::util::sanitize_name(file.name().trim_end_matches(".dll")));
        let mut puts = Vec::new();
        for f in pack.files {
            let to = match place(&f.rel, self.base) {
                Some(to) => to,
                // 没有目录结构：和插件放在一起的都放进它自己的文件夹
                None => match f.rel.strip_prefix(file.dir()).map(|r| r.trim_start_matches('/')) {
                    Some(rest) if place(&file.rel, self.base).is_none() && !PICTURE.is_match(f.name()) => format!("{own_dir}/{rest}"),
                    _ => continue,
                },
            };
            self.add(&mut puts, f, to)?;
        }
        let Some(to) = puts.iter().find(|p| p.from == file.path).map(|p| p.to.clone()) else {
            return Ok((bad("", pack.files), None));
        };
        let asked = dll.info.deps.iter().find(|d| d.guid.eq_ignore_ascii_case(target.guid));
        let needs = asked.map(|d| d.version.clone()).unwrap_or_default();
        let value = json!({
            "kind": "plug", "title": plugin.name, "patch": plugin.version,
            // 写明了是给这个模组的；写了最低版本时，现在装的够不够
            "stated": asked.is_some(), "needs": needs,
            "enough": needs.is_empty() || crate::updates::cmp_mod_version(target.version, &needs) != Ordering::Less,
            "files": self.listed(&puts), "old": now.filter(|n| !n.patch.swap).map(|n| n.patch.name),
        });
        let plan = Plan::Files { swap: false, name: plugin.name.clone(), version: plugin.version.clone(), dll: to, puts };
        Ok((value, Some(plan)))
    }

    // ------------------------------------------------------------ 替换本体

    fn swap(&self, pack: &Pack, target: &Target) -> AppResult<Verdict> {
        let Some((file, dll)) = pack.dlls.iter().find(|(f, d)| pack.is_body(f, d, target)).map(|m| (m.0, &m.1)) else {
            return Ok((bad("", pack.files), None));
        };
        let plugin = dll.info.plugins.iter().find(|p| p.guid.eq_ignore_ascii_case(target.guid));
        let theirs = plugin.map(|p| p.version.clone()).unwrap_or_default();
        if dll.info.han <= target.dll.info.han && !pack.chinese {
            let why = format!("这是 {} 本体{}，里面没有找到中文。要安装或更新模组，请到「模组」页。", target.name, spaced(&theirs));
            return Ok((bad(&why, pack.files), None));
        }
        if !target.dll.enabled {
            return Err(AppError::new(format!("{} 已停用，先启用它再换成汉化版", target.name)));
        }
        let at = slashed(&crate::util::relative_string(self.root, &target.dll.path));
        let home = at.rsplit_once('/').map_or("", |(dir, _)| dir);
        // 插件直接放在 plugins 里时，旁边的可能是别的模组，只有它自己对应过去
        let alone = file.dir().to_lowercase().ends_with("plugins");
        let mut puts = Vec::new();
        for f in pack.files {
            let near = f.rel.strip_prefix(file.dir()).map(|r| r.trim_start_matches('/'));
            let to = match near {
                _ if f.path == file.path => at.clone(),
                Some(rest) if !alone && !PICTURE.is_match(f.name()) => format!("{home}/{rest}"),
                _ => match place(&f.rel, self.base) {
                    Some(to) => to,
                    None => continue,
                },
            };
            self.add(&mut puts, f, to)?;
        }
        if puts.is_empty() {
            return Ok((bad("里面的文件和已经安装的完全一样。", pack.files), None));
        }
        let value = json!({
            "kind": "swap", "theirs": theirs, "same": theirs == target.version, "files": self.listed(&puts),
        });
        let plan = Plan::Files { swap: true, name: format!("{} 汉化版", target.name), version: theirs, dll: at, puts };
        Ok((value, Some(plan)))
    }

    /// 加一个要写的文件；内容一样的不用写，说明文档不装
    fn add(&self, puts: &mut Vec<Put>, file: &PackFile, to: String) -> AppResult<()> {
        if README.is_match(file.name()) || puts.iter().any(|p| p.to.eq_ignore_ascii_case(&to)) {
            return Ok(());
        }
        if to.to_lowercase().starts_with("bepinex/patchers/") {
            return Err(AppError::new("里面有要放进 patchers 的程序，不能当作汉化安装。请到「模组」页安装。"));
        }
        let now = self.root.join(&to);
        let replaces = now.is_file();
        if replaces && now.metadata().is_ok_and(|m| m.len() == file.size) && std::fs::read(&now).ok() == std::fs::read(&file.path).ok() {
            return Ok(());
        }
        puts.push(Put { to, from: file.path.clone(), replaces });
        if puts.iter().map(|p| p.from.metadata().map_or(0, |m| m.len())).sum::<u64>() > MAX_BYTES {
            return Err(AppError::new("里面的文件太大，超过了 60 MB。请到「模组」页当作模组安装。"));
        }
        Ok(())
    }

    fn listed(&self, puts: &[Put]) -> Vec<Value> {
        puts.iter()
            .map(|p| json!({ "name": p.to.rsplit('/').next(), "path": p.to.replace('/', "\\"), "add": !p.replaces }))
            .collect()
    }
}

fn spaced(version: &str) -> String {
    if version.is_empty() { String::new() } else { format!(" {version}") }
}

fn hit_count(body: &Value, items: &[Item]) -> usize {
    let Some(map) = body.as_object() else { return 0 };
    let hit = |i: &&Item| {
        let (z, dz) = find_in(map, i, items);
        z.chars().chain(dz.chars()).any(is_han)
    };
    items.iter().filter(|i| i.needed()).filter(hit).count()
}

/// 逐层盖上去，两边都有时用上面那份
fn lay_over(base: &mut Value, top: &Value) {
    match (base, top) {
        (Value::Object(a), Value::Object(b)) => {
            for (key, value) in b {
                lay_over(a.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
        (base, top) => *base = top.clone(),
    }
}

/// 压缩包带着游戏目录结构时，这个文件该放到哪里。
fn place(rel: &str, base: Option<&str>) -> Option<String> {
    let parts: Vec<&str> = rel.split('/').collect();
    let at = |name: &str| parts[..parts.len() - 1].iter().position(|p| p.eq_ignore_ascii_case(name));
    if let Some(i) = at("BepInEx") {
        let rest = parts[i + 1..].join("/");
        // 目录名统一成实际的写法，下面的判断才对得上
        let lower = rest.to_lowercase();
        let known = ["plugins", "config", "patchers"].iter().find(|d| lower.starts_with(&format!("{d}/")));
        return known.map(|d| format!("BepInEx/{d}{}", &rest[d.len()..]));
    }
    if let Some(i) = at("user").filter(|i| parts.get(i + 1).is_some_and(|p| p.eq_ignore_ascii_case("mods"))) {
        return Some(format!("{}/user/mods/{}", base?, parts[i + 2..].join("/")));
    }
    // 只从 plugins 开始打包的
    let i = at("plugins").filter(|i| *i <= 1)?;
    Some(format!("BepInEx/plugins/{}", parts[i + 1..].join("/")))
}

// ---------------------------------------------------------------- 读取

fn collect(input: &Path) -> AppResult<Vec<PackFile>> {
    let mut out = Vec::new();
    if input.is_file() {
        let name = input.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        out.push(PackFile { rel: name, path: input.to_path_buf(), size: input.metadata()?.len() });
        return Ok(out);
    }
    // 不跟随链接：压缩包里的链接可能指向别处
    for entry in walkdir::WalkDir::new(input).max_depth(16).sort_by_file_name().into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        if out.len() >= MAX_FILES {
            return Err(AppError::new("里面的文件太多，不像是一个模组的汉化"));
        }
        let rel = entry.path().strip_prefix(input).map(|r| slashed(&r.to_string_lossy())).unwrap_or_default();
        out.push(PackFile { rel, path: entry.path().to_path_buf(), size: entry.metadata().map_or(0, |m| m.len()) });
    }
    Ok(out)
}

enum Opened {
    Input { input: PathBuf, name: String, temp: Option<PathBuf> },
    Web { host: String, url: String },
}

async fn open(paths: &Paths, net: &Net, source: &str) -> AppResult<Opened> {
    let source = source.trim().trim_matches('"').trim();
    if source.is_empty() {
        return Err(AppError::new("先粘贴下载链接，或选择文件"));
    }
    let lower = source.to_lowercase();
    let file = if lower.starts_with("http://") || lower.starts_with("https://") {
        let url = reqwest::Url::parse(source).map_err(|_| AppError::new("链接格式不对，要以 https:// 开头"))?;
        let web = || Opened::Web { host: url.host_str().unwrap_or("").to_string(), url: source.to_string() };
        if !FILE_LINK.is_match(url.path()) {
            return Ok(web());
        }
        match fetch(paths, net, source, &url).await {
            Ok(file) => file,
            Err(err) if err.error.contains("网页") => return Ok(web()),
            Err(err) => return Err(err),
        }
    } else {
        crate::util::normalize_path(Path::new(source))
    };
    let meta = tokio::fs::metadata(&file).await.map_err(|_| AppError::new(format!("找不到文件：{}", file.display())))?;
    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if meta.is_dir() || !ARCHIVE.is_match(&name) {
        return Ok(Opened::Input { input: file, name, temp: None });
    }
    let dir = paths.temp_root.join(format!("modloc-{}", token32()));
    tokio::fs::create_dir_all(&dir).await?;
    if let Err(err) = crate::archive::tar_extract(paths, &file, &dir).await {
        crate::util::rmrf(&dir).await;
        return Err(err);
    }
    Ok(Opened::Input { input: dir.clone(), name, temp: Some(dir) })
}

async fn fetch(paths: &Paths, net: &Net, source: &str, url: &reqwest::Url) -> AppResult<PathBuf> {
    let dir = crate::util::normalize_path(&paths.data_dir.join("language-downloads"));
    tokio::fs::create_dir_all(&dir).await?;
    let name = url.path_segments().and_then(|mut s| s.next_back()).unwrap_or("汉化").to_string();
    net.download(DownloadRequest {
        key: format!("url-{}", &sha256_hex(source.as_bytes())[..12]),
        label: format!("汉化：{name}"),
        url: source.to_string(),
        page_url: source.to_string(),
        dest_dir: dir,
        fallback_name: name,
        exact_name: None,
        mode: DownloadMode::LocalizationOrMod,
        log: None,
    })
    .await
}

/// 看看这个文件是什么。`token` 是上次读过的，换一个模组再看时不用重新下载、解压。
pub async fn read(paths: &Paths, net: &Net, project: &Project, guid: &str, source: &str, token: &str) -> AppResult<Value> {
    if !guid.is_empty() {
        super::check_guid(guid)?;
    }
    let reused = {
        let mut list = PENDING.lock().await;
        list.iter().position(|p| !token.is_empty() && p.token == token).map(|i| list.remove(i))
    };
    let (input, name, temp) = match reused {
        Some(p) => (p.input, p.name, p.temp),
        None => match open(paths, net, source).await? {
            Opened::Web { host, url } => return Ok(json!({ "kind": "web", "host": host, "url": url })),
            Opened::Input { input, name, temp } => (input, name, temp),
        },
    };
    let root = PathBuf::from(&project.path);
    let saved = patch::saved(paths, &root).await?;
    let job = {
        let (input, root, guid) = (input.clone(), root.clone(), guid.to_string());
        move || {
            let files = collect(&input)?;
            let scan = scan(&root, &Partners::new());
            let judge = Judge {
                root: &root,
                scan: &scan,
                base: crate::detect::server_exe_base(&root),
                il2cpp: root.join("GameAssembly.dll").exists(),
            };
            let now = |guid: &str| patch::now(&root, guid, saved.get(&guid.to_lowercase()), &scan.tree.dlls);
            judge.judge(&open_pack(&files), &guid, now)
        }
    };
    let (mut value, plan) = match run_blocking(job).await.and_then(|r| r) {
        Ok(done) => done,
        Err(err) => {
            if let Some(dir) = temp {
                crate::util::rmrf(dir).await;
            }
            return Err(err);
        }
    };
    let guid = value["guid"].as_str().unwrap_or(guid).to_string();
    if value["kind"] == "text" {
        value["keep"] = json!(has_ai(paths, &root, &guid).await?);
    }
    let token = token32();
    value["token"] = json!(token);
    value["source"] = json!(name);
    let mut list = PENDING.lock().await;
    list.push(Pending { token, input, name, temp, root, guid, plan });
    while list.len() > KEEP {
        if let Some(dir) = list.remove(0).temp {
            crate::util::rmrf(dir).await;
        }
    }
    Ok(value)
}

/// 已经有 AI 译文，或者自己填的
async fn has_ai(paths: &Paths, root: &Path, guid: &str) -> AppResult<bool> {
    let lib = library(paths, guid).await?;
    let (zh, id) = (root.join(super::zh_dir(root)), guid.to_string());
    let inst = run_blocking(move || installed(&zh, &id)).await?;
    Ok(!lib.items.is_empty() || inst.docs.iter().any(|(l, _)| *l == Layer::Ai))
}

// ---------------------------------------------------------------- 安装

/// 要不要先退出游戏：带程序文件的才要。
pub async fn needs_stop(token: &str) -> bool {
    let list = PENDING.lock().await;
    !matches!(list.iter().find(|p| p.token == token).and_then(|p| p.plan.as_ref()), Some(Plan::Text { .. }) | None)
}

pub async fn install(paths: &Paths, community: &CommunityLocalization, project: &Project, token: &str, label: &str) -> AppResult<Value> {
    let root = PathBuf::from(&project.path);
    let gone = || AppError::new("识别的结果已经失效，请重新选择文件");
    let (guid, plan) = {
        let list = PENDING.lock().await;
        let pending = list.iter().find(|p| p.token == token && p.root == root).ok_or_else(gone)?;
        (pending.guid.clone(), pending.plan.clone().ok_or_else(gone)?)
    };
    let id = match plan {
        Plan::Text { body } => install_text(community, &root, &guid, body, label).await?,
        Plan::Files { swap, name, version, dll, puts } => {
            let mut changes = Vec::new();
            for put in &puts {
                let bytes = tokio::fs::read(&put.from).await.map_err(|_| gone())?;
                changes.push(FileChange { path: put.to.clone(), after: Some(bytes) });
            }
            let hash = match changes.iter().find(|c| c.path == dll).and_then(|c| c.after.as_ref()) {
                Some(bytes) => sha256_hex(bytes),
                None => sha256_hex(&tokio::fs::read(root.join(&dll)).await?),
            };
            let mut old: Vec<PathBuf> = Vec::new();
            if !swap {
                // 换新版时先拿掉旧的，两份一起加载会冲突；同名的直接盖掉
                let (at, id) = (root.clone(), guid.clone());
                let saved = patch::saved(paths, &root).await?.remove(&guid.to_lowercase());
                let gone = run_blocking(move || {
                    patch::now(&at, &id, saved.as_ref(), &scan_dlls(&at)).filter(|n| !n.patch.swap).map(|n| patch::leftovers(&at, &n))
                })
                .await?;
                for change in gone.unwrap_or_default() {
                    if !puts.iter().any(|p| p.to.eq_ignore_ascii_case(&change.path)) {
                        old.push(root.join(&change.path));
                        changes.push(change);
                    }
                }
            }
            let id = community.change(&project.path, label, if swap { "swap" } else { "patch" }, changes).await?;
            for file in old {
                crate::util::remove_empty_parents_up_to(&file, &root).await;
            }
            let files = puts.into_iter().map(|p| p.to).collect();
            let patch = Patch { name, version, swap, dll, files, record: id.clone(), hash, at: now_iso() };
            patch::remember(paths, &root, &guid, patch).await?;
            id
        }
    };
    let mut list = PENDING.lock().await;
    if let Some(i) = list.iter().position(|p| p.token == token) {
        if let Some(dir) = list.remove(i).temp {
            crate::util::rmrf(dir).await;
        }
    }
    Ok(json!({ "id": id, "guid": guid }))
}

async fn install_text(community: &CommunityLocalization, root: &Path, guid: &str, body: Vec<u8>, label: &str) -> AppResult<String> {
    let at = root.to_path_buf();
    let front = run_blocking(move || super::front_state(&at, &scan_dlls(&at))).await?;
    if front["state"] == "off" {
        return Err(AppError::new("F12 中文插件已关闭，先开启它再安装译文"));
    }
    let zh = root.join(ZH_DIR);
    let (dir, id) = (zh.clone(), guid.to_string());
    let inst = run_blocking(move || installed(&dir, &id)).await?;
    let file = &Layer::Pack.files(guid)[0];
    let mut changes = revive(&zh, &inst, file).await?;
    // 旧位置的社区汉化优先级更低，留着也不显示；游戏里自己改过的比它高，不动
    changes.push(FileChange { path: format!("{ZH_DIR}/{file}"), after: Some(body.clone()) });
    if let Ok((cfg, _)) = super::source(root, guid).await {
        let items = items_of(&cfg);
        let doc = std::str::from_utf8(&body).ok().and_then(super::parse_doc).unwrap_or(Value::Null);
        let map = doc.as_object().cloned().unwrap_or_default();
        let has = |i: &Item| find_in(&map, i, &items) != Default::default();
        changes.extend(super::fresh_baseline(&zh, guid, &items, &has, false).await?);
    }
    community.change(&root.to_string_lossy(), label, "mods", changes).await
}

/// 停用着的译文一起恢复，否则装了也不显示。`file` 是这次要写的，不用恢复旧的。
pub(super) async fn revive(zh: &Path, inst: &Installed, file: &str) -> AppResult<Vec<FileChange>> {
    let mut changes = Vec::new();
    for rel in inst.files.iter().filter(|rel| rel.ends_with(OFF) && !inst.on) {
        let name = rel.trim_end_matches(OFF);
        if name != file {
            changes.push(FileChange { path: format!("{ZH_DIR}/{name}"), after: Some(tokio::fs::read(zh.join(rel)).await?) });
        }
        changes.push(FileChange { path: format!("{ZH_DIR}/{rel}"), after: None });
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{dll, helper, World};
    use super::*;

    const PACK: &str = "BepInEx/plugins/zh-cn/translations/com.demo.mod_Manual.jsonc";
    const DLL: &str = "BepInEx/plugins/DemoMod/Demo.dll";
    const PLUG: &str = "BepInEx/plugins/DemoZh/DemoZh.dll";
    const TEXT: &str = "{\n  // 作者写的注释\n  \"ConfigEntries\": {\n    \"Enabled\": { \"DispName\": \"启用\", \"Description\": \"显示面板\", \"Category\": \"常规\" },\n  }\n}\n";

    impl World {
        /// 放一份要导入的文件，返回它的位置
        fn pack(&self, files: &[(&str, &[u8])]) -> String {
            let dir = self.base.join(format!("pack-{}", crate::util::uid()));
            for (rel, data) in files {
                let path = dir.join(rel);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, data).unwrap();
            }
            dir.to_string_lossy().to_string()
        }
        async fn look(&self, guid: &str, files: &[(&str, &[u8])]) -> Value {
            read(&self.paths, &Net::new(), &self.project(), guid, &self.pack(files), "").await.unwrap()
        }
        async fn put_in(&self, seen: &Value) -> AppResult<Value> {
            install(&self.paths, &self.community, &self.project(), seen["token"].as_str().unwrap(), "测试").await
        }
        async fn undo(&self, id: &Value) {
            self.community.restore(self.at(), id.as_str().unwrap()).await.unwrap();
        }
        async fn plug(&self) -> Value {
            self.list().await["items"].as_array().unwrap().iter().find(|i| i["guid"] == "com.demo.mod").unwrap()["plug"].clone()
        }
    }

    fn zh(version: &str) -> Vec<u8> {
        helper("com.someone.demo.zhcn", "Demo 汉化", version, "com.demo.mod", &["清空", "Reset All"])
    }

    fn body(version: &str, texts: &[&str]) -> Vec<u8> {
        let mut out = dll("com.demo.mod", "Demo Mod", version, "");
        out.extend(own::tests::heap(texts));
        out
    }

    #[test]
    fn places_follow_the_folders_in_the_pack() {
        let at = |rel: &str| place(rel, Some("SPT_Runtime"));
        assert_eq!(at("某个文件夹/bepinex/Plugins/A/a.dll").as_deref(), Some("BepInEx/plugins/A/a.dll"));
        assert_eq!(at("plugins/A/a.dll").as_deref(), Some("BepInEx/plugins/A/a.dll"));
        assert_eq!(at("SPT/user/mods/A/zh.json").as_deref(), Some("SPT_Runtime/user/mods/A/zh.json"));
        assert_eq!(place("user/mods/A/zh.json", None), None, "没有服务端就不知道放哪里");
        assert_eq!(at("a.dll"), None);
        assert_eq!(at("BepInEx/core/a.dll"), None, "不碰 BepInEx 本体");
    }

    #[tokio::test]
    async fn text_keeps_the_ai_part_and_can_be_undone() {
        let w = World::new("import-text");
        w.put("ai", &[("s:[1. General]Anchor", "位置", "")]).await;
        w.install().await.unwrap();
        let seen = w.look("com.demo.mod", &[("com.demo.mod_Manual.jsonc", TEXT.as_bytes()), ("other.mod.x_Manual.jsonc", TEXT.as_bytes())]).await;
        assert_eq!((seen["kind"].as_str(), seen["n"].as_u64(), seen["hit"].as_u64()), (Some("text"), Some(7), Some(2)));
        assert_eq!((seen["keep"].as_bool(), seen["others"].as_u64(), seen["cfg"].as_bool()), (Some(true), Some(1), Some(true)));
        assert!(!needs_stop(seen["token"].as_str().unwrap()).await, "译文游戏开着也能装");
        assert_eq!(w.read(PACK), None, "只是看看，还没动游戏目录");
        let done = w.put_in(&seen).await.unwrap();
        assert_eq!(w.read(PACK).as_deref(), Some(TEXT), "原样保存，留住注释");
        assert_eq!(w.row("s:[1. General]Enabled").await["by"], "pack");
        assert_eq!(w.row("s:[1. General]Anchor").await["by"], "ai", "这份里没有的继续用 AI 译文");
        assert!(w.put_in(&seen).await.is_err(), "装过的不能再装一次");
        assert!(w.community.is_mods(done["id"].as_str().unwrap()).await);
        w.undo(&done["id"]).await;
        assert_eq!(w.read(PACK), None);
    }

    #[tokio::test]
    async fn text_from_other_layers_is_rewritten() {
        let w = World::new("import-layers");
        let ai = json!({ "SchemaVersion": 2, "AI": { "ConfigEntries": { "Enabled": { "DispName": "甲" }, "Toggle": { "DispName": "切换" } } } });
        let hand = json!({ "Manual": { "ConfigEntries": { "Enabled": { "DispName": "乙" } } } });
        let files = [("com.demo.mod_API.jsonc", ai.to_string()), ("com.demo.mod_Manual.overrides.jsonc", hand.to_string())];
        let files: Vec<(&str, &[u8])> = files.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
        let seen = w.look("com.demo.mod", &files).await;
        w.put_in(&seen).await.unwrap();
        let doc = w.json(PACK);
        assert_eq!(doc["ConfigEntries"]["Enabled"]["DispName"], "乙", "手动改的盖住 AI 的");
        assert_eq!(doc["ConfigEntries"]["Toggle"]["DispName"], "切换");
    }

    #[tokio::test]
    async fn text_named_by_nobody_is_told_by_its_content() {
        let w = World::new("import-guess");
        assert_eq!(w.look("com.demo.mod", &[("汉化.json", TEXT.as_bytes())]).await["kind"], "text");
        let strange = json!({ "ConfigEntries": { "Nothing alike": { "DispName": "无关" } } }).to_string();
        let seen = w.look("com.demo.mod", &[("com.not.here_Manual.jsonc", strange.as_bytes())]).await;
        assert_eq!(seen["kind"], "bad");
        assert!(seen["why"].as_str().unwrap().contains("com.not.here"));
        // 没进过游戏也能先装
        std::fs::remove_file(w.root.join("BepInEx/config/com.demo.mod.cfg")).unwrap();
        let seen = w.look("com.demo.mod", &[("com.demo.mod_Manual.jsonc", TEXT.as_bytes())]).await;
        assert_eq!((seen["kind"].as_str(), seen["cfg"].as_bool()), (Some("text"), Some(false)));
        w.put_in(&seen).await.unwrap();
        assert!(w.read(PACK).is_some());
    }

    #[tokio::test]
    async fn a_plugin_goes_beside_the_mod_and_comes_off_again() {
        let w = World::new("import-plug");
        let v1 = zh("1.0.0");
        let seen = w.look("com.demo.mod", &[("DemoZh.dll", &v1), ("ZhCN.tsv", "Reset All\t全部重置".as_bytes()), ("说明.txt", b"x"), ("图.png", b"x")]).await;
        assert_eq!((seen["kind"].as_str(), seen["title"].as_str(), seen["stated"].as_bool()), (Some("plug"), Some("Demo 汉化"), Some(true)));
        assert_eq!(seen["files"].as_array().unwrap().len(), 2, "说明和截图不装：{}", seen["files"]);
        assert!(needs_stop(seen["token"].as_str().unwrap()).await);
        let first = w.put_in(&seen).await.unwrap();
        assert!(w.read("BepInEx/plugins/DemoZh/ZhCN.tsv").is_some());
        let plug = w.plug().await;
        assert_eq!((plug["on"].as_bool(), plug["swap"].as_bool(), plug["seen"].as_bool()), (Some(true), Some(false), Some(false)));
        assert_eq!(w.list().await["items"].as_array().unwrap().len(), 1, "汉化插件自己不列成要翻译的模组");
        assert!(w.first().await["langs"].as_array().unwrap().is_empty(), "汉化插件带的译文不算模组自带");
        assert!(!w.community.is_mods(first["id"].as_str().unwrap()).await, "带程序文件的，撤销也要先退出游戏");

        let (paths, community, project) = (&w.paths, &w.community, w.project());
        patch::toggle(paths, community, &project, "com.demo.mod", false).await.unwrap();
        assert!(!w.root.join(PLUG).exists() && w.plug().await["on"] == false);
        patch::toggle(paths, community, &project, "com.demo.mod", true).await.unwrap();
        assert!(w.root.join(PLUG).exists() && w.plug().await["on"] == true);
        // 在模组页停用了整个文件夹，这里也能打开
        crate::mods::toggle_mod(&project, "client", "DemoZh", false).await.unwrap();
        assert_eq!(w.plug().await["on"], false);
        patch::toggle(paths, community, &project, "com.demo.mod", true).await.unwrap();
        assert_eq!(w.plug().await["on"], true);

        // 换成新版，文件名变了也不留两份
        patch::toggle(paths, community, &project, "com.demo.mod", false).await.unwrap();
        let v2 = zh("2.0.0");
        let seen = w.look("com.demo.mod", &[("plugins/DemoChinese/New.dll", &v2)]).await;
        assert_eq!(seen["old"], "Demo 汉化");
        let second = w.put_in(&seen).await.unwrap();
        assert!(!w.root.join("BepInEx/plugins/DemoZh").exists(), "旧的连文件夹一起拿掉");
        assert_eq!((w.plug().await["version"].as_str(), w.plug().await["on"].as_bool()), (Some("2.0.0"), Some(true)));
        w.undo(&second["id"]).await;
        assert!(w.root.join(format!("{PLUG}{OFF}")).exists() && !w.root.join("BepInEx/plugins/DemoChinese").exists());

        let gone = patch::remove(paths, community, w.at(), "com.demo.mod", "卸载").await.unwrap();
        assert!(!w.root.join("BepInEx/plugins/DemoZh").exists() && w.plug().await.is_null());
        assert!(w.root.join(DLL).exists(), "模组本体不动");
        w.undo(&gone["id"]).await;
        assert_eq!(w.plug().await["on"], false, "撤销卸载后和原来一样");
    }

    #[tokio::test]
    async fn plugins_installed_by_hand_are_recognised() {
        let w = World::new("import-seen");
        w.write("BepInEx/plugins/DemoMod/DemoMod.ZhCN.dll", zh("1.0.0"));
        w.write("BepInEx/plugins/DemoMod/ZhCN.tsv", "Reset All\t全部重置，这里有足够多的中文");
        let plug = w.plug().await;
        assert_eq!((plug["seen"].as_bool(), plug["on"].as_bool()), (Some(true), Some(true)));
        let project = w.project();
        patch::toggle(&w.paths, &w.community, &project, "com.demo.mod", false).await.unwrap();
        assert_eq!(w.plug().await["on"], false);
        patch::remove(&w.paths, &w.community, w.at(), "com.demo.mod", "卸载").await.unwrap();
        assert!(!w.root.join("BepInEx/plugins/DemoMod/ZhCN.tsv").exists() && w.root.join(DLL).exists());
        // 模组整个停用了，汉化不能单独打开
        w.write("BepInEx/plugins/DemoMod/DemoMod.ZhCN.dll", zh("1.0.0"));
        crate::mods::toggle_mod(&project, "client", "DemoMod", false).await.unwrap();
        let err = patch::toggle(&w.paths, &w.community, &project, "com.demo.mod", true).await.unwrap_err();
        assert!(err.error.contains("模组本身已停用"));
    }

    #[tokio::test]
    async fn a_changed_mod_is_backed_up_and_can_be_put_back() {
        let w = World::new("import-swap");
        let old = std::fs::read(w.root.join(DLL)).unwrap();
        let same = body("1.1.0", &["Reset All"]);
        let seen = w.look("com.demo.mod", &[("Demo.dll", &same)]).await;
        assert_eq!(seen["kind"], "bad", "没有中文的本体不是汉化版");
        let new = body("1.1.0", &["全部重置"]);
        let seen = w.look("com.demo.mod", &[("BepInEx/plugins/Renamed/Demo.dll", &new), ("BepInEx/plugins/Renamed/data.txt", b"1")]).await;
        assert_eq!((seen["kind"].as_str(), seen["theirs"].as_str(), seen["same"].as_bool()), (Some("swap"), Some("1.1.0"), Some(false)));
        assert_eq!(seen["files"][0]["path"], DLL.replace('/', "\\"), "文件夹改过名也要对应到现在的位置");
        let done = w.put_in(&seen).await.unwrap();
        assert_eq!(std::fs::read(w.root.join(DLL)).unwrap(), new);
        assert_eq!(w.plug().await["swap"], true);
        let project = w.project();
        assert!(patch::toggle(&w.paths, &w.community, &project, "com.demo.mod", false).await.is_err());

        let back = patch::remove(&w.paths, &w.community, w.at(), "com.demo.mod", "换回").await.unwrap();
        assert_eq!((back["id"].clone(), back["redo"].as_bool()), (done["id"].clone(), Some(true)));
        assert_eq!(std::fs::read(w.root.join(DLL)).unwrap(), old);
        assert!(w.plug().await.is_null() && !w.root.join("BepInEx/plugins/DemoMod/data.txt").exists());
        assert!(w.community.restore(w.at(), back["id"].as_str().unwrap()).await.is_err(), "不能撤销两次");
        w.community.redo(w.at(), back["id"].as_str().unwrap()).await.unwrap();
        assert_eq!(w.plug().await["swap"], true, "撤销换回后又是汉化版");
        // 模组更新后就不再是汉化版了
        w.write(DLL, body("1.3.0", &["Reset All"]));
        assert!(w.plug().await.is_null());
    }

    #[tokio::test]
    async fn packs_for_others_and_junk_are_named() {
        let w = World::new("import-other");
        w.write("BepInEx/plugins/Other/Other.dll", dll("com.other.mod", "Other Mod", "3.0.0", ""));
        let seen = w.look("com.demo.mod", &[("com.other.mod_Manual.jsonc", TEXT.as_bytes())]).await;
        assert_eq!((seen["kind"].as_str(), seen["name"].as_str()), (Some("other"), Some("Other Mod")));
        // 换一个模组再看，用原来读过的，不用再选文件
        let again = read(&w.paths, &Net::new(), &w.project(), "com.other.mod", "", seen["token"].as_str().unwrap()).await.unwrap();
        assert_eq!((again["kind"].as_str(), again["guid"].as_str()), (Some("text"), Some("com.other.mod")));
        let plug = helper("com.x.other.zh-cn", "Other 汉化", "1.0", "com.other.mod", &["清空"]);
        assert_eq!(w.look("com.demo.mod", &[("a.dll", &plug)]).await["kind"], "other");
        // 不说是给谁的，按内容认
        assert_eq!(w.look("", &[("a.dll", &plug)]).await["guid"], "com.other.mod");
        assert_eq!(w.look("", &[("读我.txt", b"x")]).await["kind"], "bad");

        let seen = w.look("com.demo.mod", &[("说明.txt", b"x"), ("截图 1.png", b"x")]).await;
        assert_eq!((seen["kind"].as_str(), seen["files"].as_array().unwrap().len()), (Some("bad"), 2));
        let front = dll("com.bepis.configurationmanager.zh", "CM", "2.14.2", "");
        let seen = w.look("com.demo.mod", &[("ConfigurationManager.zh-cn.dll", &front)]).await;
        assert!(seen["why"].as_str().unwrap().contains("F12 中文插件本身"));
        let five = [zh("1.0.0"), b"BepInEx.Unity.IL2CPP".to_vec()].concat();
        let seen = w.look("com.demo.mod", &[("Zh.dll", &five)]).await;
        assert!(seen["why"].as_str().unwrap().contains("SPT 5"), "另一种运行时的插件装了会报错：{seen}");
    }

    #[tokio::test]
    async fn pages_are_not_downloaded() {
        let w = World::new("import-web");
        let seen = read(&w.paths, &Net::new(), &w.project(), "com.demo.mod", " https://sns.example/article/1 ", "").await.unwrap();
        assert_eq!((seen["kind"].as_str(), seen["host"].as_str()), (Some("web"), Some("sns.example")));
        let err = read(&w.paths, &Net::new(), &w.project(), "com.demo.mod", r"C:\没有这个\a.zip", "").await.unwrap_err();
        assert!(err.error.contains("找不到文件"));
    }

    #[tokio::test]
    async fn linked_folders_work_and_stay_linked() {
        let w = World::new("import-link");
        let real = w.base.join("shared");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::rename(w.root.join("BepInEx/plugins/DemoMod"), real.join("DemoMod")).unwrap();
        let link = w.root.join("BepInEx").join("plugins").join("DemoMod");
        std::fs::create_dir(&link).unwrap();
        crate::instances::create_junction(&real.join("DemoMod"), &link).unwrap();
        let new = body("1.2.0", &["全部重置"]);
        let seen = w.look("com.demo.mod", &[("Demo.dll", &new)]).await;
        assert_eq!((seen["kind"].as_str(), seen["same"].as_bool()), (Some("swap"), Some(true)));
        w.put_in(&seen).await.unwrap();
        assert_eq!(std::fs::read(real.join("DemoMod/Demo.dll")).unwrap(), new);
        patch::remove(&w.paths, &w.community, w.at(), "com.demo.mod", "换回").await.unwrap();
        assert!(crate::util::is_link(&w.root.join("BepInEx/plugins/DemoMod")), "链接还在");
        assert_eq!(w.first().await["version"], "1.2.0");
    }
}
