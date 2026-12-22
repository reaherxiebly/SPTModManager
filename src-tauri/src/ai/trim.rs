//! 上下文裁剪：对话太长时先收起较早的工具结果，再丢掉最早的几轮，保证请求不超出模型的上下文。

use super::types::{Msg, Part};

const DROPPED: &str = "（较早的结果已省略，需要时请重新查询）";
/// 收起工具结果时保留最近几条
const KEEP_RESULTS: usize = 2;

/// 粗略估算 token：英文约 4 个字符一个，中文约一个字一个，宁可多算。
pub fn estimate(text: &str) -> u64 {
    let ascii = text.bytes().filter(u8::is_ascii).count() as u64;
    let wide = text.chars().filter(|c| !c.is_ascii()).count() as u64;
    ascii / 4 + wide + 1
}

fn cost(msg: &Msg) -> u64 {
    4 + match msg {
        Msg::User { parts } => parts
            .iter()
            .map(|p| match p {
                Part::Text { text, .. } => estimate(text),
                Part::Media { kind, data, .. } if kind == "image" && !data.is_empty() => 1_600,
                // PDF、音频、视频按大小估
                Part::Media { data, .. } => data.len() as u64 / 40,
            })
            .sum(),
        Msg::Assistant { raw: Some(raw), .. } => estimate(&raw.items.to_string()),
        Msg::Assistant { text, calls, .. } => {
            estimate(text) + calls.iter().map(|c| estimate(&c.args.to_string()) + 10).sum::<u64>()
        }
        Msg::Tool { results } => results.iter().map(|r| estimate(&r.content) + 10).sum(),
    }
}

/// 裁到 `limit` 以内，返回省略了多少条。最后一轮（最近一条用户消息起）始终保留。
pub fn fit(messages: &mut Vec<Msg>, limit: u64) -> usize {
    let mut total: u64 = messages.iter().map(cost).sum();
    let mut dropped = 0;
    let tools: Vec<usize> = (0..messages.len()).filter(|i| matches!(messages[*i], Msg::Tool { .. })).collect();
    for index in tools.iter().take(tools.len().saturating_sub(KEEP_RESULTS)) {
        if total <= limit {
            return dropped;
        }
        let before = cost(&messages[*index]);
        if let Msg::Tool { results } = &mut messages[*index] {
            for r in results.iter_mut().filter(|r| r.content.len() > DROPPED.len()) {
                r.content = DROPPED.into();
                dropped += 1;
            }
        }
        total = total - before + cost(&messages[*index]);
    }
    // 整轮丢弃：从一条用户消息到下一条之前，工具调用和结果不会被拆开
    while total > limit {
        let Some(next) = messages.iter().skip(1).position(|m| matches!(m, Msg::User { .. })).map(|i| i + 1) else { break };
        total -= messages[..next].iter().map(cost).sum::<u64>();
        messages.drain(..next);
        dropped += next;
    }
    dropped
}

/// 最近一条环境说明（SPT 版本、目录有变化时附在用户消息里）。
pub fn last_note(messages: &[Msg]) -> Option<String> {
    messages.iter().rev().find_map(|m| match m {
        Msg::User { parts } => parts.iter().rev().find_map(|p| match p {
            Part::Text { text, hidden: true } => Some(text.clone()),
            _ => None,
        }),
        _ => None,
    })
}

/// 说明跟着旧的一轮被裁掉时，补到留下来的第一条用户消息里，否则模型又按开头的旧环境回答。
pub fn keep_note(messages: &mut [Msg], note: Option<String>) {
    if let Some(text) = note.filter(|_| last_note(messages).is_none()) {
        if let Some(Msg::User { parts }) = messages.iter_mut().find(|m| matches!(m, Msg::User { .. })) {
            parts.insert(0, Part::Text { text, hidden: true });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::types::ToolResult;

    fn user(text: &str) -> Msg {
        Msg::User { parts: vec![Part::Text { text: text.into(), hidden: false }] }
    }
    fn tool(size: usize) -> Msg {
        Msg::Tool { results: vec![ToolResult { id: "1".into(), name: "x".into(), content: "a".repeat(size), error: false }] }
    }
    fn reply() -> Msg {
        Msg::Assistant { text: "好".into(), calls: vec![], raw: None }
    }

    #[test]
    fn old_results_go_first_then_whole_rounds() {
        let build = || vec![user("一"), reply(), tool(40_000), reply(), tool(40_000), reply(), user("二"), reply(), tool(4_000), reply()];
        let mut short = build();
        assert_eq!(fit(&mut short, 100_000), 0);
        assert_eq!(short.len(), 10);

        let mut some = build();
        assert_eq!(fit(&mut some, 15_000), 1, "只收起最早的一条就够了");
        assert!(matches!(&some[2], Msg::Tool { results } if results[0].content == DROPPED));
        assert!(matches!(&some[4], Msg::Tool { results } if results[0].content.len() == 40_000));

        let mut tight = build();
        fit(&mut tight, 3_000);
        assert_eq!(tight.len(), 4, "丢掉第一轮，最近一轮完整保留");
        assert!(matches!(&tight[0], Msg::User { .. }));
        fit(&mut tight, 1);
        assert_eq!(tight.len(), 4, "最后一轮再长也不丢");
    }

    #[test]
    fn the_latest_environment_note_survives() {
        let mut list = vec![user(&"长".repeat(500)), reply(), user("二"), reply()];
        if let Msg::User { parts } = &mut list[0] {
            parts.push(Part::Text { text: "现在是 4.1.6".into(), hidden: true });
        }
        let note = last_note(&list);
        fit(&mut list, 100);
        assert_eq!((list.len(), last_note(&list)), (2, None));
        keep_note(&mut list, note.clone());
        assert_eq!(last_note(&list).as_deref(), Some("现在是 4.1.6"));
        keep_note(&mut list, note);
        assert!(matches!(&list[0], Msg::User { parts } if parts.len() == 2), "已经有了就不重复加");
    }

    #[test]
    fn chinese_counts_more_than_ascii() {
        assert_eq!(estimate(&"a".repeat(400)), 101);
        assert_eq!(estimate(&"字".repeat(400)), 401);
    }
}
