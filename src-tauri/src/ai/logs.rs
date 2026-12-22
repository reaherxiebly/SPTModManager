//! 给 AI 看的日志：范围与「上报问题」能选的一致，内容用同一套规则脱敏。

use crate::config::Config;
use crate::diagnostics::{read_tail_redacted, scan_candidates, CandidateKind};
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use serde_json::{json, Value};

const TAIL_BYTES: u64 = 2 * 1024 * 1024;
const MAX_CHARS: usize = 24_000;

/// 可以看的日志文件。
pub fn sources(paths: &Paths, config: &Config) -> Value {
    let list: Vec<Value> = scan_candidates(paths, config, 0)
        .into_iter()
        .filter(|c| matches!(c.kind, CandidateKind::File(_)))
        .map(|c| json!({ "id": c.view.id, "name": c.view.label, "end": c.view.group, "size": c.view.size, "modified": c.view.mtime, "note": c.view.note }))
        .collect();
    json!({ "logs": list })
}

/// 读日志末尾，或只取含关键字的行（带前后各 2 行）。
pub fn read(paths: &Paths, config: &Config, id: &str, lines: usize, find: &str) -> AppResult<Value> {
    let item = scan_candidates(paths, config, 0)
        .into_iter()
        .find(|c| c.view.id == id)
        .ok_or_else(|| AppError::new(format!("没有这个日志: {id}")))?;
    let CandidateKind::File(path) = &item.kind else {
        return Err(AppError::new("这一项不是日志文件"));
    };
    let (text, cut) = read_tail_redacted(path, TAIL_BYTES)?;
    let (text, shown) = select(&text, lines.clamp(1, 800), find);
    Ok(json!({ "name": item.view.label, "modified": item.view.mtime, "text": text, "lines": shown, "partial": cut }))
}

fn select(text: &str, lines: usize, find: &str) -> (String, usize) {
    let all: Vec<&str> = text.lines().collect();
    let find = find.trim().to_lowercase();
    let words: Vec<&str> = find.split('|').map(str::trim).filter(|w| !w.is_empty()).collect();
    let picked: Vec<usize> = if words.is_empty() {
        (all.len().saturating_sub(lines)..all.len()).collect()
    } else {
        let mut keep: Vec<usize> = Vec::new();
        // 从后往前找，最近的最有用
        for i in (0..all.len()).rev().filter(|i| {
            let line = all[*i].to_lowercase();
            words.iter().any(|w| line.contains(w))
        }) {
            keep.extend(i.saturating_sub(2)..(i + 3).min(all.len()));
            keep.sort_unstable();
            keep.dedup();
            if keep.len() >= lines {
                break;
            }
        }
        keep
    };
    let mut out: Vec<String> = Vec::new();
    let mut size = 0;
    let mut last = None;
    // 从后往前取，太长时先舍弃更早的
    for i in picked.iter().rev() {
        let mut line: String = all[*i].chars().take(600).collect();
        if last.is_some_and(|l| l != i + 1) {
            line.push_str("\n…");
        }
        size += line.len() + 1;
        if size > MAX_CHARS {
            break;
        }
        last = Some(*i);
        out.push(line);
    }
    out.reverse();
    let shown = out.len();
    (out.join("\n"), shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_lines_are_picked_from_the_end() {
        let text = (1..=100).map(|n| if n % 40 == 0 { format!("{n} ERROR boom") } else { format!("{n} ok") }).collect::<Vec<_>>().join("\n");
        assert_eq!(select(&text, 2, "").0, "99 ok\n100 ok");
        let (hits, count) = select(&text, 50, "error | fail");
        assert_eq!(count, 10);
        assert!(hits.starts_with("38 ok") && hits.contains("42 ok\n…\n78 ok") && hits.ends_with("82 ok"), "{hits}");
        assert_eq!(select(&text, 50, "没有这个词"), (String::new(), 0));
        let long = "x".repeat(5_000) + "\n" + &"行\n".repeat(20_000);
        assert!(select(&long, 800, "").0.len() <= MAX_CHARS);
    }
}
