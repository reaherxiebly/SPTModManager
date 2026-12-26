//! 模组自己的网页：有的服务端模组（ABPS、SAIN 等）在服务端里加了设置页面，服务端运行时能用浏览器打开。
//!
//! - SPT 4.1 起服务端自己知道有哪些：`/launcher/v2/mod-pages`，官方启动器用的也是它，以它为准；
//! - SPT 4.0 没有这个接口，服务端没启动时也问不到，就从模组的 DLL 里读：4.1 的模组写在 `HomePage` 里，
//!   4.0 的模组只有页面自己的路由（`@page "/…"`，编译后是 `RouteAttribute`）。
//!
//! 只读文件，不加载、不运行模组的代码。读不懂的一律当作没有。

use crate::detect::{lookup_mod_log, server_base_name, server_mod_log_info, server_mods_rel};
use crate::remote::ask;
use crate::util::{entry_type_sync, norm_key};
use once_cell::sync::Lazy;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Page {
    /// 服务端模组目录里的文件夹名；对不上是哪个时为空
    pub key: String,
    /// 模组给自己起的名称；只从文件里读到时为空
    pub name: String,
    pub path: String,
    /// 模组作者写的一句说明
    pub about: String,
}

// ---------------------------------------------------------------- 网址

/// 网页在服务端上的位置，一定以一个 `/` 开头。
///
/// 列表可能来自别的电脑，只收普通的路径：`//别的网站`、带空白或引号的都不要，免得点开的不是这个服务端。
fn clean_path(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 300 || raw.chars().any(|c| c.is_whitespace() || c.is_control() || r#"\"'<>`{}"#.contains(c)) {
        return None;
    }
    let path = if raw.starts_with('/') { raw.to_string() } else { format!("/{raw}") };
    (!path.starts_with("//")).then_some(path)
}

fn same_path(a: &str, b: &str) -> bool {
    a.trim_end_matches('/').eq_ignore_ascii_case(b.trim_end_matches('/'))
}

// ---------------------------------------------------------------- 问服务端

/// 服务端对 `/launcher/v2/mod-pages` 的回答；不是这种回答（4.0 没有这个接口）时返回空。
fn pages_in(body: &str) -> Option<Vec<Page>> {
    let value: Value = serde_json::from_str(body).ok()?;
    let rows = ["response", "Response"].iter().find_map(|k| value.get(k))?.as_array()?;
    let text = |row: &Value, key: &str| row.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let page = |row: &Value| Some(Page { path: clean_path(&text(row, "homePage"))?, name: text(row, "name"), about: text(row, "description"), ..Page::default() });
    Some(rows.iter().filter_map(page).collect())
}

/// 服务端就绪时返回网址开头和它给的列表；列表为空（`None`）表示这个版本不提供。没有就绪时返回空。
pub async fn from_server(address: &str) -> Option<(String, Option<Vec<Page>>)> {
    let connect = tokio::time::timeout(std::time::Duration::from_secs(3), tokio::net::TcpStream::connect(address)).await;
    if !matches!(connect, Ok(Ok(_))) {
        return None;
    }
    let base = |scheme: &str| format!("{scheme}://{address}");
    if let Some((scheme, pages)) = ask(address, "/launcher/v2/mod-pages", pages_in).await {
        return Some((base(scheme), Some(pages)));
    }
    let (scheme, _) = ask(address, "/launcher/v2/version", crate::remote::version_in).await?;
    Some((base(scheme), None))
}

/// 服务端给的列表里只有名称，对上是哪个文件夹的：先看网址，再看服务端日志里这个文件夹登记的名称。
pub fn match_up(listed: Vec<Page>, scanned: &[Page], names: &HashMap<String, String>) -> Vec<Page> {
    let folder = |page: &Page| {
        let mut same = scanned.iter().filter(|s| same_path(&s.path, &page.path));
        if let (Some(one), None) = (same.next(), same.next()) {
            return one.key.clone();
        }
        names.get(&norm_key(&page.name)).cloned().unwrap_or_default()
    };
    listed.into_iter().map(|page| Page { key: folder(&page), ..page }).collect()
}

// ---------------------------------------------------------------- 读模组文件

/// 当前服务端启用的模组里，带网页的有哪些。第二项是名称 → 文件夹。
pub async fn scan(root: &Path) -> (Vec<Page>, HashMap<String, String>) {
    let mods = root.join(server_mods_rel(&server_base_name(root).await));
    let logs = server_mod_log_info(root).await;
    let folders = tokio::task::spawn_blocking(move || {
        let dirs: Vec<PathBuf> = std::fs::read_dir(mods)
            .map(|list| list.flatten().filter(|e| entry_type_sync(e).is_some_and(|t| t.is_dir())).map(|e| e.path()).collect())
            .unwrap_or_default();
        dirs.iter().map(|dir| (dir.file_name().unwrap_or_default().to_string_lossy().to_string(), folder_page(dir))).collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    let mut names = HashMap::new();
    for (key, _) in &folders {
        if let Some(info) = lookup_mod_log(&logs, key) {
            names.entry(norm_key(&info.name)).or_insert_with(|| key.clone());
        }
    }
    let mut pages: Vec<Page> =
        folders.into_iter().filter_map(|(key, path)| Some(Page { key, path: path?, ..Page::default() })).collect();
    pages.sort_by_key(|p| p.key.to_lowercase());
    (pages, names)
}

/// 一个 DLL 里和网页有关的内容
#[derive(Debug, Clone, Default, PartialEq)]
struct Web {
    /// 登记了要用服务端的网页功能
    joined: bool,
    /// 有 `HomePage` 这一项（4.1 的写法）
    has_home: bool,
    home: Option<String>,
    routes: Vec<String>,
}

fn folder_page(dir: &Path) -> Option<String> {
    let list = std::fs::read_dir(dir).ok()?;
    let dll = |p: &PathBuf| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dll"));
    let mut files: Vec<PathBuf> = list.flatten().map(|e| e.path()).filter(dll).collect();
    files.sort();
    home_of(&files.iter().map(|f| web_of(f)).collect::<Vec<_>>())
}

/// 从一个模组的全部 DLL 里定出它的首页。页面和登记可以分在两个 DLL 里。
fn home_of(webs: &[Web]) -> Option<String> {
    if !webs.iter().any(|w| w.joined) {
        return None;
    }
    if let Some(home) = webs.iter().find_map(|w| w.home.as_deref()) {
        return clean_path(home);
    }
    // 写了 `HomePage` 却没有填，是作者不想让它出现在列表里
    if webs.iter().any(|w| w.has_home) {
        return None;
    }
    // 带参数的页面打不开；剩下的里面层数最少、最短的那个当首页
    let mut routes: Vec<String> = webs.iter().flat_map(|w| &w.routes).filter_map(|r| clean_path(r)).filter(|r| r != "/").collect();
    routes.sort_by_key(|r| (r.trim_end_matches('/').matches('/').count(), r.len(), r.clone()));
    routes.into_iter().next()
}

/// 读过的 DLL 先记着，文件没变就不再读。
fn web_of(file: &Path) -> Web {
    type Seen = HashMap<PathBuf, (u64, Option<SystemTime>, Web)>;
    static SEEN: Lazy<Mutex<Seen>> = Lazy::new(|| Mutex::new(HashMap::new()));
    const BIG: u64 = 64 * 1024 * 1024;
    let Ok(meta) = std::fs::metadata(file) else { return Web::default() };
    let mark = (meta.len(), meta.modified().ok());
    if let Some((len, at, web)) = SEEN.lock().ok().and_then(|seen| seen.get(file).cloned()) {
        if (len, at) == mark {
            return web;
        }
    }
    if mark.0 > BIG {
        return Web::default();
    }
    let Ok(bytes) = std::fs::read(file) else { return Web::default() };
    let web = Assembly::open(&bytes).map(|a| a.web()).unwrap_or_default();
    if let Ok(mut seen) = SEEN.lock() {
        seen.insert(file.to_path_buf(), (mark.0, mark.1, web.clone()));
    }
    web
}

// ---------------------------------------------------------------- .NET 元数据（ECMA-335 第二部分 22～24 节）

const TYPE_REF: usize = 0x01;
const FIELD: usize = 0x04;
const MEMBER_REF: usize = 0x0A;
const CUSTOM_ATTRIBUTE: usize = 0x0C;

struct Assembly<'a> {
    bytes: &'a [u8],
    strings: &'a [u8],
    user: &'a [u8],
    blobs: &'a [u8],
    tables: &'a [u8],
    rows: [usize; 64],
    /// 前面几张表的开头和一行的长度
    at: [(usize, usize); CUSTOM_ATTRIBUTE + 1],
    /// 三种堆的编号各占几个字节：文字、GUID、二进制
    wide: [usize; 3],
}

fn number(bytes: &[u8], at: usize, len: usize) -> Option<usize> {
    Some(bytes.get(at..at.checked_add(len)?)?.iter().rev().fold(0, |sum, b| (sum << 8) | *b as usize))
}

/// 压缩过的长度：返回数值和它自己占的字节数
fn packed(bytes: &[u8], at: usize) -> Option<(usize, usize)> {
    let byte = |i: usize| bytes.get(at + i).map(|b| *b as usize);
    let first = byte(0)?;
    Some(match first {
        _ if first & 0x80 == 0 => (first, 1),
        _ if first & 0xC0 == 0x80 => (((first & 0x3F) << 8) | byte(1)?, 2),
        _ => (((first & 0x1F) << 24) | (byte(1)? << 16) | (byte(2)? << 8) | byte(3)?, 4),
    })
}

fn chunk(bytes: &[u8], at: usize) -> Option<&[u8]> {
    let (len, head) = packed(bytes, at)?;
    bytes.get(at + head..(at + head).checked_add(len)?)
}

impl<'a> Assembly<'a> {
    fn open(bytes: &'a [u8]) -> Option<Self> {
        let root = bytes.windows(4).position(|w| w == b"BSJB")?;
        let mut at = (root + 16).checked_add(number(bytes, root + 12, 4)?)? + 2;
        let count = number(bytes, at, 2)?;
        at += 2;
        let mut heaps: HashMap<&[u8], &[u8]> = HashMap::new();
        for _ in 0..count.min(16) {
            let start = root.checked_add(number(bytes, at, 4)?)?;
            let heap = bytes.get(start..start.checked_add(number(bytes, at + 4, 4)?)?)?;
            let name = bytes.get(at + 8..)?.iter().take(32).position(|b| *b == 0)?;
            heaps.insert(&bytes[at + 8..at + 8 + name], heap);
            at += 8 + (name / 4 + 1) * 4;
        }
        let heap = |name: &[u8]| heaps.get(name).copied().unwrap_or_default();
        let tables = heap(b"#~");
        let sizes = number(tables, 6, 1)?;
        let valid = number(tables, 8, 8)?;
        let mut rows = [0; 64];
        let mut next = 24;
        for (i, n) in rows.iter_mut().enumerate() {
            if valid >> i & 1 == 1 {
                *n = number(tables, next, 4)?;
                next += 4;
            }
        }
        let wide = [0, 1, 2].map(|bit| if sizes >> bit & 1 == 1 { 4 } else { 2 });
        let mut at = [(0, 0); CUSTOM_ATTRIBUTE + 1];
        for (i, spot) in at.iter_mut().enumerate() {
            *spot = (next, row_len(i, &rows, &wide));
            next = next.checked_add(rows[i].checked_mul(spot.1)?)?;
        }
        // 行数写坏了会是几十亿，放不下就是坏文件，不然后面要一行行数到头
        if next > tables.len() {
            return None;
        }
        Some(Self { bytes, strings: heap(b"#Strings"), user: heap(b"#US"), blobs: heap(b"#Blob"), tables, rows, at, wide })
    }

    /// 某张表第 `row` 行（从 1 数起）从第 `skip` 个字节起的数
    fn cell(&self, table: usize, row: usize, skip: usize, len: usize) -> Option<usize> {
        if row == 0 || row > self.rows[table] {
            return None;
        }
        let (start, size) = self.at[table];
        number(self.tables, start + (row - 1) * size + skip, len)
    }

    fn string(&self, at: usize) -> Option<&'a str> {
        let rest = self.strings.get(at..)?;
        std::str::from_utf8(&rest[..rest.iter().position(|b| *b == 0)?]).ok()
    }

    /// 引用的外部类型：名称和命名空间
    fn type_ref(&self, row: usize) -> Option<(&'a str, &'a str)> {
        let scope = coded(2, &[0x00, 0x1A, 0x23, 0x01], &self.rows);
        let name = self.cell(TYPE_REF, row, scope, self.wide[0])?;
        let space = self.cell(TYPE_REF, row, scope + self.wide[0], self.wide[0])?;
        Some((self.string(name)?, self.string(space)?))
    }

    fn web(&self) -> Web {
        let joined = (1..=self.rows[TYPE_REF])
            .any(|r| self.type_ref(r).is_some_and(|(name, _)| matches!(name, "IModBlazorMetadata" | "IModWebMetadata")));
        let homes: Vec<usize> = (1..=self.rows[FIELD])
            .filter(|r| {
                let name = self.cell(FIELD, *r, 2, self.wide[0]).and_then(|at| self.string(at));
                // 显式实现接口时，前面还带着接口的全名
                name.and_then(|n| n.strip_suffix(">k__BackingField")).is_some_and(|n| n == "<HomePage" || n.ends_with(".HomePage"))
            })
            .collect();
        Web { joined, has_home: !homes.is_empty(), home: homes.iter().find_map(|row| self.text_set(*row)), routes: self.routes() }
    }

    /// 构造函数里给某个字段填的固定文字：`ldstr 文字`，紧接着 `stfld 字段`
    fn text_set(&self, field: usize) -> Option<String> {
        const LDSTR: u8 = 0x72;
        const STFLD: u8 = 0x7D;
        let token = ((FIELD << 24 | field) as u32).to_le_bytes();
        let found = self.bytes.windows(10).find(|w| w[0] == LDSTR && w[4] == 0x70 && w[5] == STFLD && w[6..] == token)?;
        let text = chunk(self.user, number(found, 1, 3)?)?;
        // 最后一个字节是标记，不是文字
        let units: Vec<u16> = text.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        Some(String::from_utf16_lossy(&units)).filter(|t| !t.trim().is_empty())
    }

    /// 页面的路由。接口用的是 MVC 的同名标记，命名空间不同，不算
    fn routes(&self) -> Vec<String> {
        let owner = coded(5, HAS_ATTRIBUTE, &self.rows);
        let kind = coded(3, &[0x06, MEMBER_REF], &self.rows);
        let parent = coded(3, &[0x02, 0x01, 0x1A, 0x06, 0x1B], &self.rows);
        let route = |row: usize| {
            let by = self.cell(CUSTOM_ATTRIBUTE, row, owner, kind)?;
            let class = self.cell(MEMBER_REF, (by & 7 == 3).then_some(by >> 3)?, 0, parent)?;
            let (name, space) = self.type_ref((class & 7 == 1).then_some(class >> 3)?)?;
            if name != "RouteAttribute" || space != "Microsoft.AspNetCore.Components" {
                return None;
            }
            let value = chunk(self.blobs, self.cell(CUSTOM_ATTRIBUTE, row, owner + kind, self.wide[2])?)?;
            let text = value.strip_prefix(&[1, 0])?;
            Some(std::str::from_utf8(chunk(text, 0)?).ok()?.to_string())
        };
        (1..=self.rows[CUSTOM_ATTRIBUTE]).filter_map(route).collect()
    }
}

/// 能挂标记的表
const HAS_ATTRIBUTE: &[usize] = &[
    0x06, 0x04, 0x01, 0x02, 0x08, 0x09, 0x0A, 0x00, 0x0E, 0x17, 0x14, 0x11, 0x1A, 0x1B, 0x20, 0x23, 0x26, 0x27, 0x28, 0x2A, 0x2C, 0x2B,
];

/// 能指向几张表的编号占几个字节：低位用来区分是哪张表，剩下的位数不够时用 4 个字节
fn coded(bits: u32, tables: &[usize], rows: &[usize; 64]) -> usize {
    if tables.iter().any(|t| rows[*t] >= 1 << (16 - bits)) { 4 } else { 2 }
}

/// 一行的长度。只需要排在 `CustomAttribute` 和它前面的表
fn row_len(table: usize, rows: &[usize; 64], wide: &[usize; 3]) -> usize {
    let [text, guid, blob] = *wide;
    let to = |t: usize| if rows[t] >= 1 << 16 { 4 } else { 2 };
    let type_or_ref = coded(2, &[0x02, 0x01, 0x1B], rows);
    match table {
        0x00 => 2 + text + guid * 3,
        0x01 => coded(2, &[0x00, 0x1A, 0x23, 0x01], rows) + text * 2,
        0x02 => 4 + text * 2 + type_or_ref + to(0x04) + to(0x06),
        0x03 => to(0x04),
        0x04 => 2 + text + blob,
        0x05 => to(0x06),
        0x06 => 8 + text + blob + to(0x08),
        0x07 => to(0x08),
        0x08 => 4 + text,
        0x09 => to(0x02) + type_or_ref,
        0x0A => coded(3, &[0x02, 0x01, 0x1A, 0x06, 0x1B], rows) + text + blob,
        0x0B => 2 + coded(2, &[0x04, 0x08, 0x17], rows) + blob,
        _ => coded(5, HAS_ATTRIBUTE, rows) + coded(3, &[0x06, 0x0A], rows) + blob,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 用真的 C# 编译器编出来的小程序集，源码在 fixtures/pages.md
    const NEW: &[u8] = include_bytes!("fixtures/pages-41.dll");
    const OLD: &[u8] = include_bytes!("fixtures/pages-40.dll");
    const HIDDEN: &[u8] = include_bytes!("fixtures/pages-hidden.dll");

    fn read(bytes: &[u8]) -> Web {
        Assembly::open(bytes).expect("认得出 .NET 程序集").web()
    }

    fn page(key: &str, name: &str, path: &str) -> Page {
        Page { key: key.into(), name: name.into(), path: path.into(), ..Page::default() }
    }

    #[test]
    fn reads_the_home_page_from_an_assembly() {
        let new = read(NEW);
        assert!(new.joined && new.has_home);
        assert_eq!(new.home.as_deref(), Some("/demopages"));
        assert_eq!(home_of(&[new]).as_deref(), Some("/demopages"), "写了首页就以它为准，不看更短的 /a");

        let old = read(OLD);
        assert!(old.joined && !old.has_home);
        assert_eq!(old.routes, ["/oldpages/items/{Id}", "/oldpages/items", "/oldpages"], "MVC 接口的 /api 不算");
        assert_eq!(home_of(&[old]).as_deref(), Some("/oldpages"));

        assert_eq!(home_of(&[read(HIDDEN)]), None, "首页留空就是不想列出来");
    }

    #[test]
    fn pages_and_registration_may_be_in_two_files() {
        let meta = Web { joined: true, ..Web::default() };
        let pages = Web { routes: vec!["/coti/riser".into(), "/coti/rings".into(), "/".into()], ..Web::default() };
        assert_eq!(home_of(&[meta, pages.clone()]).as_deref(), Some("/coti/rings"), "一样长时按字母排，每次结果都相同");
        assert_eq!(home_of(&[pages]), None, "没有登记的，服务端不会带上它的页面");
        assert_eq!(home_of(&[]), None);
    }

    #[test]
    fn broken_files_are_ignored() {
        assert!(Assembly::open(b"MZ....BSJB....SPTarkov.Server.Core").is_none());
        for bytes in [NEW, OLD, HIDDEN] {
            for cut in (0..bytes.len()).step_by(7) {
                let _ = Assembly::open(&bytes[..cut]).map(|a| a.web());
            }
            let root = bytes.windows(4).position(|w| w == b"BSJB").unwrap();
            for at in root..(root + 900).min(bytes.len()) {
                let mut bad = bytes.to_vec();
                bad[at] ^= 0xFF;
                let _ = Assembly::open(&bad).map(|a| a.web());
            }
        }
    }

    #[test]
    fn only_plain_paths_on_this_server() {
        assert_eq!(clean_path(" botplacementsystem ").as_deref(), Some("/botplacementsystem"));
        assert_eq!(clean_path("/sain/editor?tab=1#top").as_deref(), Some("/sain/editor?tab=1#top"));
        for bad in ["", "  ", "//evil.example", "/\\evil.example", "/a b", "/a\"b", "/items/{Id}", "/a\nb"] {
            assert_eq!(clean_path(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn understands_the_answer_of_the_server() {
        let body = r#"{"response":[{"name":"Acid's Bot Placement System","homePage":"/botplacementsystem","description":"Configure ABPS"},{"name":"Bad","homePage":"//evil.example","description":null},{"name":"SAIN","homePage":"/sain","description":null}]}"#;
        let pages = pages_in(body).unwrap();
        assert_eq!(pages.iter().map(|p| p.path.as_str()).collect::<Vec<_>>(), ["/botplacementsystem", "/sain"]);
        assert_eq!((pages[0].about.as_str(), pages[1].about.as_str()), ("Configure ABPS", ""));
        assert_eq!(pages_in(r#"{"response":[]}"#), Some(vec![]), "没有模组带网页");
        for other in ["", "<h1>404</h1>", r#"{"response":"4.0.13"}"#, r#"{"err":404,"errmsg":"UNHANDLED RESPONSE"}"#] {
            assert_eq!(pages_in(other), None, "{other}");
        }
    }

    #[test]
    fn tells_which_mod_a_page_belongs_to() {
        let scanned = [page("acidphantasm-botplacementsystem", "", "/BotPlacementSystem/"), page("One", "", "/same"), page("Two", "", "/same")];
        let names = HashMap::from([(norm_key("SAIN Server"), "Solarint-SAIN-ServerMod".to_string())]);
        let listed = vec![page("", "Acid's", "/botplacementsystem"), page("", "SAIN Server", "/sain"), page("", "Both", "/same"), page("", "Unknown", "/x")];
        let keys: Vec<String> = match_up(listed, &scanned, &names).into_iter().map(|p| p.key).collect();
        assert_eq!(keys, ["acidphantasm-botplacementsystem", "Solarint-SAIN-ServerMod", "", ""], "两个模组写了同一个网址时不猜");
    }

    #[tokio::test]
    async fn scans_enabled_mods_and_follows_links() {
        let root = std::env::temp_dir().join(format!("spt-pages-{}", crate::util::uid()));
        let put = |rel: &str, bytes: &[u8]| {
            let file = root.join(rel);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, bytes).unwrap();
        };
        put("SPT_Runtime/SPT.Server.exe", b"");
        put("SPT_Runtime/user/mods/New/New.dll", NEW);
        put("SPT_Runtime/user/mods/Hidden/Hidden.dll", HIDDEN);
        put("SPT_Runtime/user/mods/Plain/Plain.dll", b"MZ....BSJB....SPTarkov.Server.Core");
        put("SPT_Runtime/user/mods_disabled/Off/Off.dll", NEW);
        put("elsewhere/Linked/Old.dll", OLD);
        let link = root.join("SPT_Runtime/user/mods/Linked");
        let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(link.as_os_str().to_string_lossy().replace('/', "\\")).arg(root.join("elsewhere/Linked").to_string_lossy().replace('/', "\\")).output();
        assert!(made.is_ok_and(|o| o.status.success()), "建交接点失败");
        let (pages, _) = scan(&root).await;
        assert_eq!(pages, [page("Linked", "", "/oldpages"), page("New", "", "/demopages")]);
        // 文件换了要重新读
        put("SPT_Runtime/user/mods/New/New.dll", OLD);
        assert_eq!(scan(&root).await.0[1].path, "/oldpages");
        std::fs::remove_dir(&link).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert!(scan(&root).await.0.is_empty(), "目录不在时当作没有");
    }
}
