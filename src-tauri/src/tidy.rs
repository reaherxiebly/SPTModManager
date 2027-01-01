//! 按安装规范整理压缩包里的目录结构，免得拖进来识别不了。
//!
//! 分三步，每一步都不碰原来的压缩包：
//! 1. [`scan`] 解压到临时目录。能识别的直接按安装时的位置排好；识别不了或放错位置的列出目录，交给 AI 安排。
//! 2. [`plan`] 检查 AI 给的安排：只能放进模组目录，不能重复、不能越界；排好以后再用安装时的识别流程走一遍，
//!    结果必须是「原样放进游戏目录就对」，否则退回并说明原因。
//! 3. [`apply`] 打包成新的 zip，核对无误后才把原来的移进「整理前的压缩包」文件夹。

use crate::archive::{analyze_extract, file_kind, has_known_root, planned_files, stays_out, strip_archive_ext, tar_extract, Analysis, FileKind};
use crate::error::{AppError, AppResult};
use crate::library::Library;
use crate::paths::Paths;
use crate::rename::{check_name, follow};
use crate::util::{assert_inside, dir_size_and_count, move_path, normalize_path, relative_string, rmrf, sanitize_name, uid, win_key};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

pub const KEPT_DIR: &str = "整理前的压缩包";
const OPTIONAL_DIR: &str = "可选";
/// 服务端目录名：SPT 4.x 的服务端放在 `SPT` 文件夹里，安装时会换成实际的位置
const BASE: &str = "SPT";
const MAX_ARCHIVE: u64 = 2 * 1024 * 1024 * 1024;
const MAX_FILES: u64 = 40_000;
const MAX_TREE: usize = 260;
/// 模组可以放的位置。AI 只能往这些目录里放
const AREAS: &[&str] = &["BepInEx\\plugins", "BepInEx\\patchers", "BepInEx\\config", "SPT\\user\\mods"];

/// 一个文件从哪里到哪里（都是相对压缩包的路径，反斜杠）。
type Moves = Vec<(String, String)>;

#[derive(Debug, Clone, Deserialize)]
pub struct Move {
    pub from: String,
    /// 空的表示不安装，放进「可选」
    #[serde(default)]
    pub to: String,
}

/// 排好的结果，存在临时目录里等用户确认。
#[derive(Debug, Serialize, Deserialize)]
struct Ready {
    /// 从文件名认版本时用的名字
    base: String,
    files: usize,
}

fn root_of(paths: &Paths, id: &str) -> AppResult<PathBuf> {
    let root = assert_inside(&paths.temp_root, &paths.temp_root.join(sanitize_name(id)))?;
    if id.is_empty() || !root.join("extracted").is_dir() {
        return Err(AppError::new("整理的临时文件已经清理了，请重新开始"));
    }
    Ok(root)
}

/// 目录里的全部文件，相对路径，按名称排序。
fn list_files(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| relative_string(dir, e.path()))
        .collect();
    out.sort_by_key(|p| p.to_lowercase());
    out
}

fn top_of(rel: &str) -> (&str, bool) {
    match rel.split_once('\\') {
        Some((top, _)) => (top, true),
        None => (rel, false),
    }
}

/// 不安装的文件放哪里：说明文件留在最外层，其他的放进「可选」，安装时都会跳过。
fn aside(rel: &str) -> String {
    let (top, is_dir) = top_of(rel);
    if stays_out(top, is_dir) { rel.to_string() } else { format!("{OPTIONAL_DIR}\\{rel}") }
}

/// 所有文件共同的外层文件夹（带末尾的反斜杠），没有就是空的。
fn wrapper_of(files: &[String]) -> String {
    let Some(first) = files.first() else { return String::new() };
    let mut end = first.rfind('\\').map_or(0, |i| i + 1);
    while end > 0 && !files.iter().all(|f| f.starts_with(&first[..end])) {
        end = first[..end - 1].rfind('\\').map_or(0, |i| i + 1);
    }
    first[..end].to_string()
}

/// 不安装的文件重名时，按原来的完整路径放进「可选」。
fn place_aside(from: &str, wrapper: &str, taken: &mut HashSet<String>) -> String {
    let inner = if win_key(from).starts_with(&win_key(wrapper)) { from.get(wrapper.len()..).unwrap_or(from) } else { from };
    let to = aside(inner);
    let to = if taken.contains(&win_key(&to)) { format!("{OPTIONAL_DIR}\\{from}") } else { to };
    taken.insert(win_key(&to));
    to
}

/// 有没有哪一类程序文件整个放错了地方，例如插件直接放在 `BepInEx` 里、多套了一层 `BepInEx`。
/// 只要有一个在对的位置就不算：有些模组会把同类文件当资源放在别处。
fn misplaced(files: &[(FileKind, String)]) -> Option<&'static str> {
    let check = |kind: FileKind, areas: &[&str]| {
        let mut of = files.iter().filter(|(k, _)| *k == kind).map(|(_, rel)| rel.to_lowercase()).peekable();
        of.peek().is_some() && !of.any(|rel| areas.iter().any(|a| rel.starts_with(a)))
    };
    if check(FileKind::Client, &["bepinex\\plugins\\"]) {
        return Some("客户端插件没有放在 BepInEx\\plugins 里");
    }
    if check(FileKind::Patcher, &["bepinex\\patchers\\", "bepinex\\plugins\\"]) {
        return Some("补丁没有放在 BepInEx\\patchers 里");
    }
    if check(FileKind::Server, &["spt\\user\\mods\\"]) {
        return Some("服务端模组没有放在 user\\mods 里");
    }
    None
}

/// 能识别的压缩包：每个文件按安装时的位置排好。
fn arrange(dir: &Path, analysis: &Analysis) -> AppResult<Moves> {
    let planned = planned_files(dir, BASE, analysis)?;
    let mut target: HashMap<String, String> = HashMap::new();
    let mut taken: HashSet<String> = planned.iter().map(|(_, rel)| win_key(rel)).collect();
    for (src, rel) in planned {
        target.insert(win_key(&relative_string(dir, &src)), rel);
    }
    // 去掉外面多套的文件夹，说明文件跟着提到最外层
    let wrapper = analysis.wrappers.iter().fold(String::new(), |at, w| format!("{at}{w}\\"));
    Ok(list_files(dir)
        .into_iter()
        .map(|from| {
            let to = target.remove(&win_key(&from)).unwrap_or_else(|| place_aside(&from, &wrapper, &mut taken));
            (from, to)
        })
        .collect())
}

/// 把要改的地方合并成给人看的几行：同一个文件夹搬到同一个地方只算一处。
fn summary(moves: &Moves) -> Vec<Value> {
    let mut groups: BTreeMap<(String, String), Vec<&(String, String)>> = BTreeMap::new();
    for item in moves.iter().filter(|(from, to)| win_key(from) != win_key(to)) {
        let (mut from, mut to): (Vec<&str>, Vec<&str>) = (item.0.split('\\').collect(), item.1.split('\\').collect());
        while from.last().zip(to.last()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)) {
            from.pop();
            to.pop();
        }
        groups.entry((from.join("\\"), to.join("\\"))).or_default().push(item);
    }
    let folder = |p: &str| if p.is_empty() { "（最外层）".to_string() } else { format!("{p}\\") };
    groups
        .into_iter()
        .map(|((from, to), list)| match list.as_slice() {
            [one] => json!({ "from": one.0, "to": one.1, "files": 1 }),
            _ => json!({ "from": folder(&from), "to": folder(&to), "files": list.len() }),
        })
        .collect()
}

/// 给 AI 看的目录：程序文件逐个列出并标明用途，其他文件太多时按文件夹合并。
fn tree(dir: &Path, files: &[String]) -> Vec<String> {
    let mut plain: BTreeMap<&str, Vec<&String>> = BTreeMap::new();
    let mut out = Vec::new();
    for rel in files {
        let what = match file_kind(&dir.join(rel)) {
            FileKind::Client => "客户端插件",
            FileKind::Patcher => "BepInEx 补丁",
            FileKind::Server if rel.to_lowercase().ends_with(".dll") => "服务端模组",
            FileKind::Server => "服务端模组的 package.json",
            FileKind::Library => "依赖库",
            FileKind::Other => {
                plain.entry(rel.rsplit_once('\\').map_or("", |(d, _)| d)).or_default().push(rel);
                continue;
            }
        };
        out.push(format!("{rel}  [{what}]"));
    }
    for (folder, list) in plain {
        if list.len() > 6 {
            out.push(format!("{folder}\\  （{} 个文件，例如 {}）", list.len(), list[0].rsplit('\\').next().unwrap_or("")));
        } else {
            out.extend(list.into_iter().cloned());
        }
    }
    out.sort_by_key(|l| l.to_lowercase());
    let more = out.len().saturating_sub(MAX_TREE);
    out.truncate(MAX_TREE);
    if more > 0 {
        out.push(format!("（还有 {more} 行没有列出）"));
    }
    out
}

/// 目标路径：分隔符统一，大小写按规范写，并确认在允许的位置里。
fn clean_target(raw: &str) -> AppResult<String> {
    let bad = || AppError::new(format!("「{raw}」不能作为安装位置"));
    let text = raw.trim().replace('/', "\\");
    let text = text.trim_matches('\\');
    let normal = Path::new(text).components().all(|c| matches!(c, Component::Normal(_)));
    let clean = |p: &str| !p.is_empty() && !p.ends_with(['.', ' ']) && !p.chars().any(|c| "<>:\"|?*".contains(c) || c.is_control());
    if !normal || !text.split('\\').all(clean) {
        return Err(bad());
    }
    let lower = win_key(text);
    // user\mods 和 SPT_Runtime\user\mods 都是服务端模组目录的写法
    for (written, real) in [("user\\mods", AREAS[3]), ("spt_runtime\\user\\mods", AREAS[3])].into_iter().chain(AREAS.iter().map(|a| (*a, *a))) {
        let key = win_key(written);
        if lower == key || lower.starts_with(&(key.clone() + "\\")) {
            return Ok(format!("{real}{}", &text[key.len()..]));
        }
    }
    Err(AppError::new(format!("「{raw}」不在模组可以放的位置里：{}", AREAS.join("、"))))
}

/// 把 AI 的安排（可能是整个文件夹）展开到每个文件。
fn expand(files: &[String], moves: &[Move]) -> AppResult<Moves> {
    let mut rules: Vec<(String, String)> = Vec::new();
    for m in moves {
        let from = win_key(m.from.trim()).trim_matches('\\').trim_start_matches(".\\").to_string();
        let from = if from == "." { String::new() } else { from };
        let to = if m.to.trim().is_empty() { String::new() } else { clean_target(&m.to)? };
        if !from.is_empty() && !files.iter().any(|f| win_key(f) == from || win_key(f).starts_with(&format!("{from}\\"))) {
            return Err(AppError::new(format!("压缩包里没有「{}」", m.from)));
        }
        rules.push((from, to));
    }
    // 写得越具体的越优先
    rules.sort_by_key(|(from, _)| std::cmp::Reverse(from.len()));
    let wrapper = wrapper_of(files);
    let mut taken: HashMap<String, &String> = HashMap::new();
    let mut left: Vec<&String> = Vec::new();
    let mut out = Vec::new();
    for file in files {
        let key = win_key(file);
        let rule = rules.iter().find(|(from, _)| from.is_empty() || key == *from || key.starts_with(&format!("{from}\\")));
        let to = match rule {
            Some((from, to)) if !to.is_empty() => {
                let name = file.rsplit('\\').next().unwrap_or(file);
                if key == *from {
                    // 目标写的是文件夹还是完整文件名，看扩展名是不是一样
                    let ext = |p: &str| p.rsplit('\\').next().and_then(|n| n.rsplit_once('.')).map(|(_, e)| e.to_lowercase());
                    if ext(to).is_some() && ext(to) == ext(file) { to.clone() } else { format!("{to}\\{name}") }
                } else {
                    format!("{to}\\{}", file[from.len()..].trim_start_matches('\\'))
                }
            }
            _ => {
                left.push(file);
                continue;
            }
        };
        if let Some(other) = taken.insert(win_key(&to), file) {
            return Err(AppError::new(format!("「{other}」和「{file}」都要放到「{to}」，会互相覆盖")));
        }
        out.push((file.clone(), to));
    }
    let mut taken: HashSet<String> = taken.into_keys().collect();
    out.extend(left.into_iter().map(|file| (file.clone(), place_aside(file, &wrapper, &mut taken))));
    Ok(out)
}

/// 按安排好的位置摆出来，再用安装时的流程识别一遍。通过后留在 `out` 目录等着打包。
async fn build(paths: &Paths, root: &Path, base: &str, moves: &Moves) -> AppResult<Analysis> {
    let (source, out) = (root.join("extracted"), root.join("out"));
    rmrf(&out).await;
    let (from_dir, to_dir, list) = (source.clone(), out.clone(), moves.clone());
    let placed = tokio::task::spawn_blocking(move || -> AppResult<Vec<(FileKind, String)>> {
        let mut kinds = Vec::new();
        for (from, to) in list {
            let (from, target) = (assert_inside(&from_dir, &from_dir.join(&from))?, assert_inside(&to_dir, &to_dir.join(&to))?);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            if std::fs::hard_link(&from, &target).is_err() {
                std::fs::copy(&from, &target)?;
            }
            kinds.push((file_kind(&target), to));
        }
        Ok(kinds)
    })
    .await
    .map_err(|e| AppError::new(format!("整理任务异常: {e}")))??;

    let analysis = analyze_extract(paths, &out, base).await?;
    if !analysis.wrappers.is_empty() {
        return Err(AppError::new("整理后最外层仍然不是规范的目录"));
    }
    let planned = planned_files(&out, BASE, &analysis)?;
    if let Some((src, rel)) = planned.iter().find(|(src, rel)| win_key(&relative_string(&out, src)) != win_key(rel)) {
        return Err(AppError::new(format!("整理后「{}」仍会被装到「{rel}」", relative_string(&out, src))));
    }
    let installed: HashSet<String> = planned.iter().map(|(_, rel)| win_key(rel)).collect();
    let in_use: Vec<(FileKind, String)> = placed.into_iter().filter(|(_, rel)| installed.contains(&win_key(rel))).collect();
    if in_use.iter().all(|(kind, _)| matches!(kind, FileKind::Other | FileKind::Library)) && analysis.parts.iter().all(|p| p.rel_base != "ROOT") {
        return Err(AppError::new("整理后没有任何会被加载的模组文件"));
    }
    if let Some(why) = misplaced(&in_use) {
        return Err(AppError::new(why));
    }
    let ready = Ready { base: base.to_string(), files: moves.len() };
    crate::util::write_json_atomic(root.join("ready.json"), &serde_json::to_value(ready)?).await?;
    Ok(analysis)
}

async fn answer(paths: &Paths, id: &str, root: &Path, base: &str, moves: &Moves) -> AppResult<Value> {
    let analysis = build(paths, root, base, moves).await?;
    Ok(json!({ "id": id, "state": "fix", "moves": summary(moves), "name": analysis.name, "version": analysis.version }))
}

/// 看一个压缩包要不要整理。`base` 是从文件名认版本时用的名字（不带扩展名）。
/// 返回 `state`：ok 已经规范；fix 已经排好等确认；ask 要 AI 安排（带 `tree`、`reason`）；none 里面没有模组。
pub async fn scan(paths: &Paths, file: &Path, base: &str) -> AppResult<Value> {
    let meta = tokio::fs::metadata(file).await.map_err(|_| AppError::new(format!("找不到文件: {}", file.display())))?;
    if meta.len() > MAX_ARCHIVE {
        return Err(AppError::new("压缩包超过 2 GB，没有整理"));
    }
    let id = uid();
    let root = paths.temp_root.join(&id);
    let result = scan_in(paths, file, base, &id, &root).await;
    let keep = result.as_ref().is_ok_and(|v| v["state"] == "fix" || v["state"] == "ask");
    if !keep {
        rmrf(&root).await;
    }
    result
}

async fn scan_in(paths: &Paths, file: &Path, base: &str, id: &str, root: &Path) -> AppResult<Value> {
    let dir = root.join("extracted");
    tokio::fs::create_dir_all(&dir).await?;
    tar_extract(paths, file, &dir).await?;
    let (size, count) = dir_size_and_count(&dir).await;
    if size > MAX_ARCHIVE * 2 || count > MAX_FILES {
        return Err(AppError::new("里面的文件太多，不像单个模组，没有整理"));
    }
    let analyzed = analyze_extract(paths, &dir, base).await;
    let files = list_files(&dir);
    crate::util::write_json_atomic(root.join("base.json"), &json!(base)).await?;
    let ask = |reason: String| json!({ "id": id, "state": "ask", "reason": reason, "tree": tree(&dir, &files) });
    let analysis = match analyzed {
        Ok(analysis) => analysis,
        // 没有任何程序文件，AI 也整理不出来
        Err(_) if files.iter().all(|f| matches!(file_kind(&dir.join(f)), FileKind::Other)) => return Ok(json!({ "id": id, "state": "none" })),
        Err(err) => return Ok(ask(err.error)),
    };
    let moves = arrange(&dir, &analysis)?;
    let tops: Vec<String> = files.iter().map(|f| top_of(f).0.to_string()).collect();
    let kinds: Vec<(FileKind, String)> = moves.iter().map(|(from, to)| (file_kind(&dir.join(from)), to.clone())).collect();
    if let Some(why) = misplaced(&kinds) {
        return Ok(ask(why.to_string()));
    }
    let at_root = analysis.parts.iter().all(|p| p.rel_base == "ROOT");
    if analysis.wrappers.is_empty() && (has_known_root(&tops) || at_root) && !unpacked(&analysis) {
        return Ok(json!({ "id": id, "state": "ok" }));
    }
    match answer(paths, id, root, base, &moves).await {
        Ok(value) => Ok(value),
        Err(err) => Ok(ask(err.error)),
    }
}

/// 压缩包里套着压缩包：解开过就要重新打包，不然里面的内容装不上。
fn unpacked(analysis: &Analysis) -> bool {
    analysis.notes.iter().any(|n| n.starts_with("已自动解开内层压缩包"))
}

/// 检查 AI 的安排，通过后返回要改的地方。
pub async fn plan(paths: &Paths, id: &str, moves: &[Move]) -> AppResult<Value> {
    let root = root_of(paths, id)?;
    let base = crate::util::read_json_safe(root.join("base.json")).await;
    let base = base.as_ref().and_then(Value::as_str).unwrap_or("");
    let moves = expand(&list_files(&root.join("extracted")), moves)?;
    answer(paths, id, &root, base, &moves).await
}

fn zip_time(meta: &std::fs::Metadata) -> Option<zip::DateTime> {
    use chrono::{Datelike, Timelike};
    let at = chrono::DateTime::<chrono::Local>::from(meta.modified().ok()?);
    zip::DateTime::from_date_and_time(at.year().try_into().ok()?, at.month() as u8, at.day() as u8, at.hour() as u8, at.minute() as u8, at.second() as u8).ok()
}

/// 打包 `dir` 里的全部文件，再重新打开核对数量和大小。
fn pack(dir: &Path, dest: &Path) -> AppResult<usize> {
    let files = list_files(dir);
    let mut writer = zip::ZipWriter::new(std::io::BufWriter::new(std::fs::File::create_new(dest)?));
    let mut total = 0u64;
    for rel in &files {
        let mut input = std::fs::File::open(dir.join(rel))?;
        let meta = input.metadata()?;
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip_time(&meta).unwrap_or_default())
            .large_file(meta.len() >= u64::from(u32::MAX));
        writer.start_file(rel.replace('\\', "/"), options)?;
        total += std::io::copy(&mut input, &mut writer)?;
    }
    use std::io::Write;
    writer.finish()?.flush()?;
    let mut check = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(dest)?))?;
    let mut size = 0u64;
    for i in 0..check.len() {
        size += std::io::copy(&mut check.by_index(i)?, &mut std::io::sink())?;
    }
    if check.len() != files.len() || size != total {
        return Err(AppError::new("新压缩包核对没有通过，没有改动原来的文件"));
    }
    Ok(files.len())
}

/// 目录里没有用过的名字：`x.zip`、`x (2).zip`…
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let stem = strip_archive_ext(name);
    let ext = &name[stem.len()..];
    (1..).map(|n| if n == 1 { dir.join(name) } else { dir.join(format!("{stem} ({n}){ext}")) }).find(|p| !p.exists()).unwrap_or_else(|| dir.join(name))
}

/// 打包并换上。`source` 在压缩包目录里时，原来的移进「整理前的压缩包」；从别处拖进来的不动。
/// 返回（新文件，原来的压缩包移到了哪里）。
pub async fn apply(paths: &Paths, library: &Library, archive_dir: &str, id: &str, source: &Path, to: &str) -> AppResult<(PathBuf, String)> {
    let root = root_of(paths, id)?;
    let ready = crate::util::read_json_safe(root.join("ready.json")).await.and_then(|v| serde_json::from_value::<Ready>(v).ok());
    let ready = ready.ok_or_else(|| AppError::new("还没有排好目录，请重新开始"))?;
    if archive_dir.trim().is_empty() {
        return Err(AppError::new("尚未设置模组压缩包目录，请先在「模组 → 压缩包」选择一个文件夹"));
    }
    let dir = normalize_path(Path::new(archive_dir.trim()));
    if !dir.is_dir() {
        return Err(AppError::new(format!("模组压缩包目录不存在: {}，请重新选择目录", dir.display())));
    }
    let name = check_name("a.zip", to)?;
    let (source, target) = (normalize_path(source), assert_inside(&dir, &dir.join(&name))?);
    let inside = source.parent().is_some_and(|p| win_key(&p.to_string_lossy()) == win_key(&dir.to_string_lossy()));
    let replaces = inside && win_key(&source.to_string_lossy()) == win_key(&target.to_string_lossy());
    let _guard = crate::install_tx::lock().await;
    if target.exists() && !replaces {
        return Err(AppError::new(format!("目录里已经有「{name}」了")));
    }
    let draft = dir.join(format!(".{}.tmp", uid()));
    let (from, dest) = (root.join("out"), draft.clone());
    let packed = tokio::task::spawn_blocking(move || pack(&from, &dest)).await.map_err(|e| AppError::new(format!("打包任务异常: {e}")))?;
    let result = async {
        if packed? != ready.files {
            return Err(AppError::new("新压缩包里的文件数量不对，没有改动原来的文件"));
        }
        let meta = tokio::fs::metadata(&source).await.map_err(|_| AppError::new("原来的压缩包不见了，没有改动"))?;
        // 沿用原来的时间，列表里的位置不变
        if let (Ok(time), Ok(file)) = (meta.modified(), std::fs::File::options().write(true).open(&draft)) {
            let _ = file.set_modified(time);
        }
        if !inside {
            tokio::fs::rename(&draft, &target).await?;
            let origin = source.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            library.set_origin(&target, &origin).await?;
            return Ok(String::new());
        }
        let mut was = library.before(&source).await;
        was.analysis = None;
        let kept_dir = dir.join(KEPT_DIR);
        tokio::fs::create_dir_all(&kept_dir).await?;
        let kept = free_name(&kept_dir, &source.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
        move_path(&source, &kept).await.map_err(|err| AppError::new(format!("原来的压缩包可能正被别的程序使用，没有改动: {}", err.error)))?;
        let done = async {
            tokio::fs::rename(&draft, &target).await?;
            follow(paths, library, was.clone(), &target).await
        };
        if let Err(err) = done.await {
            let half = library.before(&target).await;
            let _ = tokio::fs::remove_file(&target).await;
            if move_path(&kept, &source).await.is_ok() {
                let _ = follow(paths, library, crate::library::Before { downloads: was.downloads, origin: was.origin, ..half }, &source).await;
            }
            return Err(AppError::new(format!("记录没有更新成功，已换回原来的压缩包: {}", err.error)));
        }
        Ok(relative_string(&dir, &kept))
    }
    .await;
    let _ = tokio::fs::remove_file(&draft).await;
    let kept = result?;
    rmrf(&root).await;
    Ok((target, kept))
}

/// 撤销整理：删掉新打包的，把原来的压缩包放回去。`name` 是整理后的文件名，`old` 是原来的文件名。
pub async fn undo(paths: &Paths, library: &Library, archive_dir: &str, name: &str, kept: &str, old: &str) -> AppResult<PathBuf> {
    if archive_dir.trim().is_empty() {
        return Err(AppError::new("尚未设置模组压缩包目录，请先在「模组 → 压缩包」选择一个文件夹"));
    }
    let dir = normalize_path(Path::new(archive_dir.trim()));
    if !dir.is_dir() {
        return Err(AppError::new(format!("模组压缩包目录不存在: {}，请重新选择目录", dir.display())));
    }
    let kept_dir = dir.join(KEPT_DIR);
    let kept = assert_inside(&kept_dir, &dir.join(kept))?;
    let (new, old_name) = (assert_inside(&dir, &dir.join(check_name("a.zip", name)?))?, check_name(old, old)?);
    let target = dir.join(&old_name);
    let _guard = crate::install_tx::lock().await;
    if !kept.is_file() || !new.is_file() {
        return Err(AppError::new("原来的压缩包已经不在「整理前的压缩包」里，不能撤销"));
    }
    let same = win_key(&new.to_string_lossy()) == win_key(&target.to_string_lossy());
    if target.exists() && !same {
        return Err(AppError::new(format!("目录里已经有「{old_name}」了")));
    }
    let mut was = library.before(&new).await;
    was.analysis = None;
    // 先把新打包的挪开，原来的放回去以后才删
    let aside = dir.join(format!(".{}.tmp", uid()));
    tokio::fs::rename(&new, &aside).await?;
    if let Err(err) = move_path(&kept, &target).await {
        let _ = tokio::fs::rename(&aside, &new).await;
        return Err(err);
    }
    follow(paths, library, was, &target).await?;
    let _ = tokio::fs::remove_file(&aside).await;
    let _ = tokio::fs::remove_dir(&kept_dir).await; // 空了才删得掉
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    const CLIENT: &[u8] = b"MZ....BSJB....BepInEx....UnityEngine";
    const SERVER: &[u8] = b"MZ....BSJB....SPTarkov.Server.Core....SPTarkov.DI";
    const PATCHER: &[u8] = b"MZ....BSJB....TargetDLLs....Mono.Cecil";
    const LIBRARY: &[u8] = b"MZ....BSJB....System.Runtime";

    type Files<'a> = &'a [(&'a str, &'a [u8])];

    fn zip_bytes(files: Files) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    /// 压缩包里的文件名，排好序。
    fn names(file: &Path) -> Vec<String> {
        let zip = zip::ZipArchive::new(std::fs::File::open(file).unwrap()).unwrap();
        let mut out: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        out.sort();
        out
    }

    fn mv(list: &[(&str, &str)]) -> Vec<Move> {
        list.iter().map(|(from, to)| Move { from: (*from).into(), to: (*to).into() }).collect()
    }

    struct Bench {
        paths: Paths,
        library: Library,
        dir: PathBuf,
    }

    impl Bench {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("spt-tidy-{}", uid()));
            let paths = Paths::new(root.clone(), root.join("data"));
            let (library, dir) = (Library::new(&paths), root.join("压缩包"));
            std::fs::create_dir_all(&dir).unwrap();
            Self { paths, library, dir }
        }

        fn at(&self) -> String {
            self.dir.to_string_lossy().to_string()
        }

        fn file(&self, name: &str, files: Files) -> PathBuf {
            let path = self.dir.join(name);
            std::fs::write(&path, zip_bytes(files)).unwrap();
            path
        }

        async fn scan(&self, name: &str, files: Files<'_>) -> Value {
            let file = self.file(name, files);
            scan(&self.paths, &file, &strip_archive_ext(name)).await.unwrap()
        }

        /// 压缩包目录里的压缩包，不带临时文件。
        fn listed(&self) -> Vec<String> {
            let mut out: Vec<String> = std::fs::read_dir(&self.dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
            out.sort();
            out
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.paths.app_dir);
        }
    }

    #[tokio::test]
    async fn tidy_archives_are_left_alone() {
        let b = Bench::new();
        for (name, files) in [
            ("ok.zip", &[("BepInEx/plugins/A/A.dll", CLIENT), ("SPT/user/mods/A/A.dll", SERVER), ("README.md", b"x")] as Files),
            ("old.zip", &[("user/mods/B/package.json", b"{\"sptVersion\":\"3.11\"}")]),
            ("reshade.zip", &[("dxgi.dll", b"MZ native"), ("ReShade.ini", b"x"), ("reshade-shaders/Shaders/a.fx", b"x")]),
        ] {
            assert_eq!(b.scan(name, files).await["state"], "ok", "{name}");
        }
        assert_eq!(b.scan("docs.zip", &[("readme.txt", b"x"), ("preview.png", b"x")]).await["state"], "none");
        assert_eq!(std::fs::read_dir(&b.paths.temp_root).map(|d| d.count()).unwrap_or(0), 0, "不用整理的不留临时文件");
    }

    #[tokio::test]
    async fn known_layouts_are_rearranged_without_ai_and_can_be_undone() {
        let b = Bench::new();
        let files: Files = &[
            ("MyMod-1.2.0/BepInEx/plugins/MyMod.dll", CLIENT),
            ("MyMod-1.2.0/BepInEx/plugins/data/a.json", b"{}"),
            ("MyMod-1.2.0/README.md", b"x"),
        ];
        let seen = b.scan("MyMod-1.2.0.zip", files).await;
        assert_eq!(seen["state"], "fix", "{seen}");
        assert_eq!(seen["moves"], json!([{ "from": "MyMod-1.2.0\\", "to": "（最外层）", "files": 3 }]));
        let source = b.dir.join("MyMod-1.2.0.zip");
        let before = std::fs::read(&source).unwrap();
        b.library.remember(&b.at(), "9", "1.2.0", &source).await.unwrap();
        let id = seen["id"].as_str().unwrap();

        // 名字被占用时不动任何东西
        b.file("Other.zip", &[("x.txt", b"x")]);
        assert!(apply(&b.paths, &b.library, &b.at(), id, &source, "Other.zip").await.unwrap_err().error.contains("已经有"));
        assert_eq!(std::fs::read(&source).unwrap(), before);

        let (saved, kept) = apply(&b.paths, &b.library, &b.at(), id, &source, "我的模组-MyMod v1.2.0.zip").await.unwrap();
        assert_eq!(names(&saved), ["BepInEx/plugins/MyMod.dll", "BepInEx/plugins/data/a.json", "README.md"]);
        assert_eq!(kept, "整理前的压缩包\\MyMod-1.2.0.zip");
        assert_eq!(std::fs::read(b.dir.join(&kept)).unwrap(), before, "原来的压缩包原样保留");
        assert_eq!(b.listed(), ["Other.zip", "我的模组-MyMod v1.2.0.zip", KEPT_DIR]);
        assert_eq!(b.library.origin(&saved).await.as_deref(), Some("MyMod-1.2.0.zip"));
        assert_eq!(b.library.downloaded(&b.at(), "9", "1.2.0").await.unwrap()["name"], "我的模组-MyMod v1.2.0.zip");
        assert!(root_of(&b.paths, id).is_err(), "临时文件已清理");
        assert_eq!(b.scan("again.zip", &[("BepInEx/plugins/MyMod.dll", CLIENT)]).await["state"], "ok");

        let back = undo(&b.paths, &b.library, &b.at(), "我的模组-MyMod v1.2.0.zip", &kept, "MyMod-1.2.0.zip").await.unwrap();
        assert_eq!((back.clone(), std::fs::read(&back).unwrap()), (source.clone(), before));
        assert_eq!(b.listed(), ["MyMod-1.2.0.zip", "Other.zip", "again.zip"], "空了的文件夹一起删掉");
        assert_eq!(b.library.origin(&source).await, None);
        assert_eq!(b.library.downloaded(&b.at(), "9", "1.2.0").await.unwrap()["name"], "MyMod-1.2.0.zip");
    }

    #[tokio::test]
    async fn loose_files_and_nested_archives_get_a_proper_place() {
        let b = Bench::new();
        let loose = b.scan("Cool-Plugin-v2.0.1.zip", &[("Release/Cool.Plugin.dll", CLIENT), ("Release/readme.txt", b"x")]).await;
        assert_eq!(loose["state"], "fix", "{loose}");
        let source = b.dir.join("Cool-Plugin-v2.0.1.zip");
        // 用原来的名字保存：原来的移走，新的顶上
        let (saved, kept) = apply(&b.paths, &b.library, &b.at(), loose["id"].as_str().unwrap(), &source, "Cool-Plugin-v2.0.1.zip").await.unwrap();
        assert_eq!(saved, source);
        assert!(names(&saved).iter().any(|n| n.starts_with("BepInEx/plugins/") && n.ends_with("Cool.Plugin.dll")), "{:?}", names(&saved));
        let again = scan(&b.paths, &saved, "Cool-Plugin-v2.0.1").await.unwrap();
        assert_eq!(again["state"], "ok", "整理过的不用再整理: {again}");
        undo(&b.paths, &b.library, &b.at(), "Cool-Plugin-v2.0.1.zip", &kept, "Cool-Plugin-v2.0.1.zip").await.unwrap();
        assert_eq!(names(&source), ["Release/Cool.Plugin.dll", "Release/readme.txt"]);

        let inner = zip_bytes(&[("BepInEx/plugins/Inner.dll", CLIENT)]);
        let nested = b.scan("Outer.zip", &[("Inner-1.0.zip", &inner), ("readme.txt", b"x")]).await;
        assert_eq!(nested["state"], "fix", "{nested}");
        let source = b.dir.join("Outer.zip");
        let (saved, _) = apply(&b.paths, &b.library, &b.at(), nested["id"].as_str().unwrap(), &source, "Outer.zip").await.unwrap();
        assert!(names(&saved).contains(&"BepInEx/plugins/Inner.dll".to_string()), "{:?}", names(&saved));
    }

    #[tokio::test]
    async fn unknown_layouts_are_listed_for_the_ai_and_its_plan_is_checked() {
        let b = Bench::new();
        // 两个可选版本：规则分不出装哪个
        let files: Files = &[
            ("Pack/Low/BepInEx/plugins/V.dll", CLIENT),
            ("Pack/High/BepInEx/plugins/V.dll", CLIENT),
            ("Pack/High/BepInEx/plugins/tex/1.png", b"x"),
            ("Pack/说明.txt", b"x"),
        ];
        let seen = b.scan("Pack.zip", files).await;
        assert_eq!(seen["state"], "ask", "{seen}");
        assert!(seen["reason"].as_str().unwrap().contains("多个可选版本"));
        let tree = seen["tree"].as_array().unwrap();
        assert!(tree.iter().any(|l| l.as_str().unwrap() == "Pack\\High\\BepInEx\\plugins\\V.dll  [客户端插件]"), "{tree:?}");
        let id = seen["id"].as_str().unwrap();
        let source = b.dir.join("Pack.zip");
        assert!(apply(&b.paths, &b.library, &b.at(), id, &source, "Pack.zip").await.is_err(), "没有排好不能保存");

        let bad: &[(&str, &[(&str, &str)])] = &[
            ("不在模组可以放的位置", &[("Pack/High", "EscapeFromTarkov_Data")]),
            ("不能作为安装位置", &[("Pack/High", "BepInEx/plugins/../../x")]),
            ("不能作为安装位置", &[("Pack/High", "C:\\Windows")]),
            ("压缩包里没有", &[("Pack/Middle", "BepInEx/plugins")]),
            ("会互相覆盖", &[("Pack/High/BepInEx/plugins/V.dll", "BepInEx/plugins/V.dll"), ("Pack/Low/BepInEx/plugins/V.dll", "BepInEx/plugins/V.dll")]),
            ("没有任何会被加载", &[("Pack/High/BepInEx/plugins/tex", "BepInEx/plugins/tex")]),
            ("user\\mods", &[("Pack/High/BepInEx/plugins", "user/mods/V")]),
        ];
        for (why, moves) in bad {
            let err = plan(&b.paths, id, &mv(moves)).await.unwrap_err();
            assert!(err.error.contains(why) || (*why == "user\\mods" && !err.error.is_empty()), "{why}: {}", err.error);
        }

        // 大小写和分隔符随便写都行；没提到的放进「可选」，说明文件留在最外层
        let done = plan(&b.paths, id, &mv(&[("pack\\high\\BepInEx", "bepinex"), ("Pack/High/BepInEx/plugins", "bepinex/Plugins"), ("Pack/Low", "")])).await;
        assert!(done.is_err(), "BepInEx 本身不是可以放的位置");
        let done = plan(&b.paths, id, &mv(&[("pack/high/bepinex/PLUGINS/", "bepinex/Plugins/V"), ("Pack/Low", "")])).await.unwrap();
        assert_eq!(done["state"], "fix", "{done}");
        let (saved, kept) = apply(&b.paths, &b.library, &b.at(), id, &source, "Pack.zip").await.unwrap();
        assert_eq!(names(&saved), ["BepInEx/plugins/V/V.dll", "BepInEx/plugins/V/tex/1.png", "可选/Low/BepInEx/plugins/V.dll", "说明.txt"]);
        assert!(b.dir.join(kept).is_file());
    }

    #[tokio::test]
    async fn misplaced_programs_are_not_called_tidy() {
        let b = Bench::new();
        let seen = b.scan("Wrong.zip", &[("BepInEx/Wrong.dll", CLIENT)]).await;
        assert_ne!(seen["state"], "ok", "{seen}");
        // 资源里带着别类的程序文件，但主程序在对的位置：不算放错
        let mixed = b.scan("Mixed.zip", &[("BepInEx/plugins/M/M.dll", CLIENT), ("BepInEx/plugins/M/lib/L.dll", LIBRARY), ("BepInEx/patchers/P.dll", PATCHER)]).await;
        assert_eq!(mixed["state"], "ok", "{mixed}");
    }

    #[tokio::test]
    async fn files_from_elsewhere_are_copied_in_and_stay_where_they_are() {
        let b = Bench::new();
        let outside = b.paths.app_dir.join("下载");
        std::fs::create_dir_all(&outside).unwrap();
        let file = outside.join("Drop-1.0.zip");
        std::fs::write(&file, zip_bytes(&[("Drop-1.0/BepInEx/plugins/Drop.dll", CLIENT)])).unwrap();
        let seen = scan(&b.paths, &file, "Drop-1.0").await.unwrap();
        let (saved, kept) = apply(&b.paths, &b.library, &b.at(), seen["id"].as_str().unwrap(), &file, "Drop-1.0.zip").await.unwrap();
        assert_eq!((saved.clone(), kept.as_str()), (b.dir.join("Drop-1.0.zip"), ""));
        assert!(file.is_file() && !b.dir.join(KEPT_DIR).exists());
        let mut text = Vec::new();
        zip::ZipArchive::new(std::fs::File::open(&saved).unwrap()).unwrap().by_index(0).unwrap().read_to_end(&mut text).unwrap();
        assert_eq!(text, CLIENT);
    }

    #[test]
    fn file_groups_read_like_folder_moves() {
        let moves: Moves = [("A\\x\\1.txt", "B\\x\\1.txt"), ("A\\x\\2.txt", "B\\x\\2.txt"), ("same.txt", "same.txt"), ("one.dll", "BepInEx\\plugins\\one.dll")]
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        assert_eq!(summary(&moves), [json!({ "from": "one.dll", "to": "BepInEx\\plugins\\one.dll", "files": 1 }), json!({ "from": "A\\", "to": "B\\", "files": 2 })]);
    }
}
