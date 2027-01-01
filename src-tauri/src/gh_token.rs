//! GitHub 访问令牌（可选）和查询次数。
//!
//! 不带令牌时，同一个网络每小时只能查 60 次；带上是 5,000 次。令牌用 DPAPI 加密后存在本机，
//! 只发给 api.github.com：不发给加速镜像，不写进日志，也不进诊断包。

use crate::ai::secret;
use crate::error::{AppError, AppResult};
use crate::github::GitHub;
use crate::paths::Paths;
use crate::util::write_json_atomic;
use reqwest::header::HeaderMap;
use reqwest::RequestBuilder;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

#[derive(Default)]
struct Inner {
    token: String,
    /// GitHub 不认这个令牌了（过期或被撤销），改回不带令牌查
    bad: bool,
    limit: i64,
    remaining: i64,
    /// 次数恢复的时间，毫秒
    reset: i64,
    /// 被限制时，到这个时间（毫秒）才能再查
    limited_until: i64,
    /// 刚清除的令牌，只留在内存里，供撤销
    cleared: String,
}

/// 访问 api.github.com 时共用的令牌和次数。
#[derive(Default)]
pub struct Access(Mutex<Inner>);

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn number(headers: &HeaderMap, name: &str) -> Option<i64> {
    headers.get(name)?.to_str().ok()?.trim().parse().ok()
}

/// 被限制了查询次数时，什么时候（毫秒）能再查。不是因为次数时为 None。
pub fn limited_by(status: u16, headers: &HeaderMap) -> Option<i64> {
    if !matches!(status, 403 | 429) {
        return None;
    }
    let now = now_ms();
    match (number(headers, "retry-after"), number(headers, "x-ratelimit-remaining"), number(headers, "x-ratelimit-reset")) {
        (Some(seconds), _, _) => Some(now + seconds.clamp(1, 86_400) * 1000),
        (_, Some(0), Some(reset)) => Some(reset.saturating_mul(1000).clamp(now + 1000, now + 86_400_000)),
        _ if status == 429 => Some(now + 60_000),
        _ => None,
    }
}

/// 毫秒时间 → 本地的「时:分」
pub fn clock(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default()
}

impl Access {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 有能用的令牌就带上。返回这次用的令牌，交给 `note`。
    pub fn attach(&self, request: RequestBuilder) -> (RequestBuilder, String) {
        let inner = self.inner();
        if inner.token.is_empty() || inner.bad {
            return (request, String::new());
        }
        (request.bearer_auth(&inner.token), inner.token.clone())
    }

    /// 记下这次返回的次数。返回 true 说明令牌失效了，要不带令牌再查一次。
    pub fn note(&self, status: u16, headers: &HeaderMap, used: &str) -> bool {
        let mut inner = self.inner();
        if status == 401 && !used.is_empty() {
            if inner.token == used && !inner.bad {
                (inner.bad, inner.limit, inner.limited_until) = (true, 0, 0);
                crate::applog::warn("github", "GitHub 不认保存的访问令牌，改为不带令牌查询");
            }
            return true;
        }
        // 途中换过令牌的，不是现在这个令牌的次数
        let current = if inner.bad { "" } else { inner.token.as_str() };
        if used != current {
            return false;
        }
        // 搜索接口的次数单独算
        let core = headers.get("x-ratelimit-resource").and_then(|v| v.to_str().ok()).is_none_or(|v| v == "core");
        if core {
            if let (Some(limit), Some(remaining), Some(reset)) =
                (number(headers, "x-ratelimit-limit"), number(headers, "x-ratelimit-remaining"), number(headers, "x-ratelimit-reset"))
            {
                (inner.limit, inner.remaining, inner.reset) = (limit, remaining, reset.saturating_mul(1000));
            }
            if let Some(until) = limited_by(status, headers) {
                inner.limited_until = until;
            } else if status < 400 {
                inner.limited_until = 0;
            }
        }
        false
    }

    /// 还在限制中时的恢复时间（毫秒），没有限制为 0
    pub fn limited_until(&self) -> i64 {
        Some(self.inner().limited_until).filter(|t| *t > now_ms()).unwrap_or(0)
    }

    /// 换了网络，之前的限制不一定还在
    pub fn forget(&self) {
        let mut inner = self.inner();
        (inner.limit, inner.limited_until) = (0, 0);
    }

    /// 次数用完时对用户说的话
    pub fn limit_text(&self, until: i64) -> String {
        let hint = if self.active() { "" } else { "。想多查几次，可以在「设置」里填 GitHub 访问令牌" };
        format!("GitHub 的查询次数用完了，{} 恢复{hint}", clock(until))
    }

    /// 带着能用的令牌
    pub fn active(&self) -> bool {
        let inner = self.inner();
        !inner.token.is_empty() && !inner.bad
    }

    fn set(&self, token: &str) {
        let cleared = if token.is_empty() { std::mem::take(&mut self.inner().token) } else { String::new() };
        *self.inner() = Inner { token: token.to_string(), cleared, ..Default::default() };
    }

    fn rate(&self, limit: i64, remaining: i64, reset: i64) {
        let mut inner = self.inner();
        (inner.limit, inner.remaining, inner.reset) = (limit, remaining, reset);
    }

    /// 给界面看的情况。令牌本身不给，只给末尾 4 位。
    pub fn state(&self) -> Value {
        let inner = self.inner();
        let fresh = inner.limit > 0 && inner.reset > now_ms();
        json!({
            "saved": !inner.token.is_empty(),
            "tail": secret::tail(&inner.token),
            "bad": inner.bad,
            "limit": if fresh { inner.limit } else { 0 },
            "remaining": if fresh { inner.remaining } else { 0 },
            "reset": if fresh { inner.reset } else { 0 },
        })
    }
}

fn file(paths: &Paths) -> PathBuf {
    paths.data_dir.join("github-token.json")
}

/// 启动时读出保存的令牌。解不开（换了电脑或 Windows 账户）就当没有填。
pub fn load(paths: &Paths, access: &Access) {
    let Some(sealed) = std::fs::read(file(paths))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|v| v.get("token")?.as_str().map(str::to_string))
    else {
        return;
    };
    match secret::open(&sealed) {
        Ok(token) => access.set(&token),
        Err(_) => crate::applog::warn("github", "保存的 GitHub 访问令牌解不开，可能换了电脑或 Windows 账户，需要重新填写"),
    }
}

async fn store(paths: &Paths, token: &str) -> AppResult<()> {
    let sealed = secret::seal(token).map_err(|_| AppError::new("令牌加密失败，没有保存"))?;
    write_json_atomic(file(paths), &json!({ "token": sealed })).await
}

/// 看起来就不像令牌的，不用发出去问
fn plausible(token: &str) -> bool {
    (20..=255).contains(&token.len()) && token.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub const REJECTED: &str = "GitHub 不认这个令牌，可能没有复制全，或者已经过期。";

/// body 为 { op, token }：save 验证后保存，clear 清除，undo 放回刚清除的，其他只看情况。
pub async fn command(paths: &Paths, github: &GitHub, access: &Access, body: &Value) -> AppResult<Value> {
    match body.get("op").and_then(Value::as_str).unwrap_or("") {
        "save" => {
            let token = body.get("token").and_then(Value::as_str).unwrap_or("").trim().to_string();
            if !plausible(&token) {
                return Err(AppError::new(REJECTED));
            }
            let (limit, remaining, reset) = github.check_token(&token).await?;
            store(paths, &token).await?;
            access.set(&token);
            access.rate(limit, remaining, reset);
            github.forget_limit().await;
            crate::applog::info("github", "已保存 GitHub 访问令牌");
        }
        "clear" => {
            match tokio::fs::remove_file(file(paths)).await {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(AppError::new(format!("没能清除令牌: {err}"))),
                _ => {}
            }
            access.set("");
            crate::applog::info("github", "已清除 GitHub 访问令牌");
        }
        "undo" => {
            let token = std::mem::take(&mut access.inner().cleared);
            if token.is_empty() {
                return Err(AppError::new("没有可以放回的令牌，请重新填写"));
            }
            store(paths, &token).await?;
            access.set(&token);
            github.forget_limit().await;
            crate::applog::info("github", "已放回 GitHub 访问令牌");
        }
        _ => {}
    }
    Ok(access.state())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "github_pat_11ABCDEFG0123456789_abcdefghijklmnop";

    fn headers(list: &[(&'static str, String)]) -> HeaderMap {
        list.iter().map(|(k, v)| (reqwest::header::HeaderName::from_static(k), v.parse().unwrap())).collect()
    }

    fn quota(limit: i64, left: i64, resource: &str) -> HeaderMap {
        let reset = chrono::Utc::now().timestamp() + 1800;
        headers(&[
            ("x-ratelimit-limit", limit.to_string()),
            ("x-ratelimit-remaining", left.to_string()),
            ("x-ratelimit-reset", reset.to_string()),
            ("x-ratelimit-resource", resource.to_string()),
        ])
    }

    fn sent(access: &Access) -> Option<String> {
        let (request, _) = access.attach(reqwest::Client::new().get("https://api.github.com/"));
        request.build().unwrap().headers().get("authorization").map(|v| v.to_str().unwrap().to_string())
    }

    #[test]
    fn the_token_is_attached_until_github_rejects_it() {
        let access = Access::default();
        assert_eq!(sent(&access), None);
        access.set(TOKEN);
        assert_eq!(sent(&access), Some(format!("Bearer {TOKEN}")));
        // 别的令牌被拒绝不算
        assert!(access.note(401, &HeaderMap::new(), "old"));
        assert!(access.active());
        assert!(access.note(401, &HeaderMap::new(), TOKEN));
        assert!(!access.active());
        assert_eq!(sent(&access), None);
        assert_eq!(access.state()["bad"], true);
        // 没带令牌时的 401 不用重试
        assert!(!access.note(401, &HeaderMap::new(), ""));
    }

    #[test]
    fn quota_is_read_from_core_answers_only() {
        let access = Access::default();
        access.set(TOKEN);
        access.note(200, &quota(5000, 4968, "core"), TOKEN);
        access.note(200, &quota(30, 2, "search"), TOKEN);
        access.note(200, &quota(60, 1, "core"), ""); // 保存令牌之前发出的
        let state = access.state();
        assert_eq!((state["limit"].as_i64(), state["remaining"].as_i64()), (Some(5000), Some(4968)));
        assert_eq!(state["tail"], "mnop");
        assert!(!state.to_string().contains(TOKEN));
    }

    #[test]
    fn running_out_is_told_apart_from_being_refused() {
        let access = Access::default();
        access.note(403, &HeaderMap::new(), "");
        assert_eq!(access.limited_until(), 0);
        access.note(403, &quota(60, 0, "core"), "");
        assert!(access.limited_until() > now_ms() + 1_700_000);
        access.note(200, &quota(60, 59, "core"), "");
        assert_eq!(access.limited_until(), 0);
        assert!(limited_by(429, &headers(&[("retry-after", "30".into())])).unwrap() > now_ms() + 25_000);
        assert!(limited_by(500, &quota(60, 0, "core")).is_none());
    }

    #[test]
    fn text_that_cannot_be_a_token_is_refused_before_sending() {
        assert!(plausible(TOKEN));
        for bad in ["", "short", "github_pat_含有中文的一段很长的文字不是令牌", "ghp_0123456789 0123456789"] {
            assert!(!plausible(bad), "{bad}");
        }
    }

    #[tokio::test]
    async fn the_stored_file_never_holds_the_token_in_clear() {
        let dir = std::env::temp_dir().join(format!("spt-token-{}", crate::util::uid()));
        let paths = Paths::new(dir.clone(), dir.join("data"));
        store(&paths, TOKEN).await.unwrap();
        assert!(!std::fs::read_to_string(file(&paths)).unwrap().contains("github_pat"));
        let access = Access::default();
        load(&paths, &access);
        assert_eq!(sent(&access), Some(format!("Bearer {TOKEN}")));
        std::fs::write(file(&paths), r#"{"token":"YWJj"}"#).unwrap();
        let other = Access::default();
        load(&paths, &other);
        assert!(!other.active());
        let _ = std::fs::remove_dir_all(dir);
    }
}
