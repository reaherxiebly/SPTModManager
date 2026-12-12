//! 后台任务：日志缓冲与状态查询。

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
}

pub type Jobs = Arc<Mutex<HashMap<String, Job>>>;

pub fn new_jobs() -> Jobs {
    Arc::new(Mutex::new(HashMap::new()))
}

/// 记录一行日志（带时间戳，最多保留 800 行）。
pub async fn log_line(job: &Arc<Mutex<Job>>, message: impl Into<String>) {
    let message = message.into();
    let stamp = chrono::Local::now().format("%H:%M:%S");
    let mut guard = job.lock().await;
    guard.logs.push(format!("[{stamp}] {message}"));
    if guard.logs.len() > 800 {
        guard.logs.remove(0);
    }
}

/// 启动后台任务，立即返回 jobId。
pub async fn start_job<F, Fut>(jobs: Jobs, task: F) -> String
where
    F: FnOnce(Arc<Mutex<Job>>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = AppResult<Value>> + Send + 'static,
{
    let id = uid();
    let job = Arc::new(Mutex::new(Job {
        id: id.clone(),
        status: "running".to_string(),
        logs: Vec::new(),
        result: Value::Null,
        error: None,
    }));
    jobs.lock().await.insert(
        id.clone(),
        Job {
            id: id.clone(),
            status: "running".to_string(),
            logs: Vec::new(),
            result: Value::Null,
            error: None,
        },
    );
    let jobs_ref = Arc::clone(&jobs);
    let id_ref = id.clone();
    tokio::spawn(async move {
        let outcome = task(Arc::clone(&job)).await;
        let mut inner = job.lock().await;
        match outcome {
            Ok(value) => {
                inner.status = "done".to_string();
                inner.result = value;
            }
            Err(err) => {
                inner.status = "error".to_string();
                inner.error = Some(err.error.clone());
                inner.logs.push(format!("错误: {}", err.error));
            }
        }
        jobs_ref.lock().await.insert(id_ref, inner.clone());
    });
    id
}

pub async fn job_status(jobs: &Jobs, id: &str) -> Option<Value> {
    let map = jobs.lock().await;
    let job = map.get(id)?;
    Some(json!({
        "status": job.status,
        "logs": job.logs,
        "error": job.error,
        "result": job.result,
    }))
}
