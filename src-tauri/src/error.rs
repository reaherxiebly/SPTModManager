//! 统一错误类型：命令返回 `Err(AppError)` 时前端收到结构化对象，
//! 与旧 HTTP 接口的 `{ error, topEntries, mismatches }` 形状保持一致。

use serde::{Serialize, Serializer};

#[derive(Debug, Clone, Default, Serialize)]
pub struct AppError {
    pub error: String,
    #[serde(rename = "topEntries", skip_serializing_if = "Option::is_none")]
    pub top_entries: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mismatches: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
}

impl AppError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { error: message.into(), ..Default::default() }
    }
    /// 文件正被别的程序占用：过一会儿再试就行，不是内容坏了
    pub fn locked(&self) -> bool {
        self.status == Some(423)
    }
    pub fn with_top_entries(message: impl Into<String>, entries: Vec<String>) -> Self {
        Self { error: message.into(), top_entries: Some(entries), ..Default::default() }
    }
    pub fn with_mismatches(message: impl Into<String>, mismatches: serde_json::Value) -> Self {
        Self { error: message.into(), mismatches: Some(mismatches), status: Some(409), ..Default::default() }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.error)
    }
}

impl std::error::Error for AppError {}

impl From<std::io::Error> for AppError {
    fn from(value: std::io::Error) -> Self {
        // 32、33：Windows 上文件被另一个程序打开着
        let status = matches!(value.raw_os_error(), Some(32 | 33)).then_some(423);
        AppError { status, ..AppError::new(value.to_string()) }
    }
}
impl From<serde_json::Error> for AppError {
    fn from(value: serde_json::Error) -> Self {
        AppError::new(format!("JSON 解析失败: {value}"))
    }
}
impl From<anyhow::Error> for AppError {
    fn from(value: anyhow::Error) -> Self {
        AppError::new(value.to_string())
    }
}
impl From<String> for AppError {
    fn from(value: String) -> Self {
        AppError::new(value)
    }
}
impl From<&str> for AppError {
    fn from(value: &str) -> Self {
        AppError::new(value)
    }
}
impl From<reqwest::Error> for AppError {
    fn from(value: reqwest::Error) -> Self {
        AppError::new(value.to_string())
    }
}
impl From<tauri::Error> for AppError {
    fn from(value: tauri::Error) -> Self {
        AppError::new(value.to_string())
    }
}
impl From<zip::result::ZipError> for AppError {
    fn from(value: zip::result::ZipError) -> Self {
        AppError::new(value.to_string())
    }
}
impl From<walkdir::Error> for AppError {
    fn from(value: walkdir::Error) -> Self {
        AppError::new(value.to_string())
    }
}

/// 允许在 `Result<T, AppError>` 上使用 `?` 转换 join/utf8 等错误。
impl From<std::string::FromUtf8Error> for AppError {
    fn from(value: std::string::FromUtf8Error) -> Self {
        AppError::new(value.to_string())
    }
}

/// 便于在需要 `Serialize` 错误的地方（如手动序列化）复用。
pub fn serialize_error<S: Serializer>(err: &AppError, serializer: S) -> Result<S::Ok, S::Error> {
    err.serialize(serializer)
}

pub type AppResult<T> = Result<T, AppError>;
