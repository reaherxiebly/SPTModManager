//! 后台任务：日志缓冲与状态查询。
//!
//! 任务表里保存的是任务本身的共享引用：运行中写入的日志能被 `job_status` 立即读到，
//! 前端进度框（安装 SPT、可选组件、创建实例等）因此能实时显示进度，而不是等任务结束才一次性出现。

use crate::error::AppResult;
use crate::util::uid;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Debug, Clone, Default)]
pub struct Job {
    pub id: String,
    pub status: String,
    pub logs: Vec<String>,
    pub result: Value,
    pub error: Option<String>,
    /// 结束时间（毫秒时间戳），用于清理已结束的旧任务
    pub finished_at: i64,
}

pub type JobRef = Arc<Mutex<Job>>;
pub type Jobs = Arc<Mutex<HashMap<String, JobRef>>>;

/// 任务表最多保留的已结束任务数（运行中的任务不受限制）
const MAX_FINISHED_JOBS: usize = 100;

pub fn new_jobs() -> Jobs {
    Arc::new(Mutex::new(HashMap::new()))
}

/// 记录一行日志（带时间戳，最多保留 800 行）。
pub async fn log_line(job: &JobRef, message: impl Into<String>) {
    let message = message.into();
    let stamp = chrono::Local::now().format("%H:%M:%S");
    let job_id = {
        let mut guard = job.lock().await;
        guard.logs.push(format!("[{stamp}] {message}"));
        if guard.logs.len() > 800 {
            guard.logs.remove(0);
        }
        guard.id.clone()
    };
    crate::applog::info("job", format!("[{job_id}] {message}"));
}

/// 启动后台任务，立即返回 jobId。
pub async fn start_job<F, Fut>(jobs: Jobs, task: F) -> String
where
    F: FnOnce(JobRef) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = AppResult<Value>> + Send + 'static,
{
    let id = uid();
    let job: JobRef = Arc::new(Mutex::new(Job {
        id: id.clone(),
        status: "running".to_string(),
        ..Default::default()
    }));
    {
        let mut map = jobs.lock().await;
        prune_finished(&mut map).await;
        map.insert(id.clone(), Arc::clone(&job));
    }
    crate::applog::info("job", format!("[{id}] started"));
    tokio::spawn(async move {
        let outcome = task(Arc::clone(&job)).await;
        let mut inner = job.lock().await;
        let job_id = inner.id.clone();
        match outcome {
            Ok(value) => {
                inner.status = "done".to_string();
                inner.result = value;
                crate::applog::info("job", format!("[{job_id}] done"));
            }
            Err(err) => {
                inner.status = "error".to_string();
                inner.logs.push(format!("错误: {}", err.error));
                crate::applog::error("job", format!("[{job_id}] failed: {}", err.error));
                inner.error = Some(err.error);
            }
        }
        inner.finished_at = chrono::Utc::now().timestamp_millis();
    });
    id
}

/// 已结束的任务超过上限时，删除最早结束的那些。
async fn prune_finished(map: &mut HashMap<String, JobRef>) {
    let mut finished = Vec::new();
    for (id, job) in map.iter() {
        let guard = job.lock().await;
        if guard.status != "running" {
            finished.push((guard.finished_at, id.clone()));
        }
    }
    if finished.len() <= MAX_FINISHED_JOBS {
        return;
    }
    finished.sort();
    let excess = finished.len() - MAX_FINISHED_JOBS;
    for (_, id) in finished.into_iter().take(excess) {
        map.remove(&id);
    }
}

pub async fn job_status(jobs: &Jobs, id: &str) -> Option<Value> {
    let job = jobs.lock().await.get(id).cloned()?;
    let job = job.lock().await;
    Some(json!({
        "status": job.status,
        "logs": job.logs,
        "error": job.error,
        "result": job.result,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn logs_are_visible_while_running() {
        let jobs = new_jobs();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let id = start_job(jobs.clone(), move |job| async move {
            log_line(&job, "第一步").await;
            let _ = rx.await;
            Ok(json!({ "ok": true }))
        })
        .await;
        // 等任务写入第一行日志
        for _ in 0..50 {
            let s = job_status(&jobs, &id).await.unwrap();
            if !s["logs"].as_array().unwrap().is_empty() {
                assert_eq!(s["status"], "running");
                assert!(s["logs"][0].as_str().unwrap().ends_with("第一步"));
                let _ = tx.send(());
                for _ in 0..50 {
                    let s = job_status(&jobs, &id).await.unwrap();
                    if s["status"] == "done" {
                        assert_eq!(s["result"]["ok"], true);
                        return;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
                panic!("任务没有结束");
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("运行中读不到日志");
    }
}
