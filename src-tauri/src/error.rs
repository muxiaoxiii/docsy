use serde::Serialize;

/// 应用级错误类型，序列化为 `{ kind, ... }` 结构后传递给前端。
///
/// 前端 `tauriBridge.js` 当前读取 `message` 字段用于展示，`kind` 供后续按类型分流。
/// `#[non_exhaustive]` 保留后续新增变体的空间。
#[derive(Debug, thiserror::Error, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[non_exhaustive]
pub enum DocsyError {
    #[error("文件不存在: {path}")]
    FileNotFound { path: String },

    #[error("参数错误: {message}")]
    InvalidArgument { message: String },

    #[error("I/O 错误: {message}")]
    Io { message: String },

    #[error("操作已取消")]
    Cancelled,

    #[error("未知错误: {message}")]
    Unknown { message: String },
}

impl From<anyhow::Error> for DocsyError {
    fn from(err: anyhow::Error) -> Self {
        // 沿错误链查找已知错误类型
        let msg = format!("{:#}", err);

        if (msg.contains("文件不存在") || msg.contains("No such file"))
            || ((msg.contains("不存在") || msg.contains("not found"))
                && !msg.contains("字段")
                && !msg.contains("日期"))
        {
            // Keep full message intact for Windows drive letters (`C:\...`) and context.
            let path = msg
                .split_once(": ")
                .map(|(_, rest)| rest.trim())
                .unwrap_or(msg.trim())
                .to_string();
            return DocsyError::FileNotFound { path };
        }
        if msg.contains("已取消") || msg.contains("cancelled") || msg.contains("canceled") {
            return DocsyError::Cancelled;
        }
        if msg.contains("参数") || msg.contains("缺少") || msg.contains("invalid") {
            return DocsyError::InvalidArgument { message: msg };
        }

        DocsyError::Unknown { message: msg }
    }
}

impl From<std::io::Error> for DocsyError {
    fn from(err: std::io::Error) -> Self {
        match err.kind() {
            std::io::ErrorKind::NotFound => DocsyError::FileNotFound {
                path: err.to_string(),
            },
            _ => DocsyError::Io {
                message: err.to_string(),
            },
        }
    }
}
