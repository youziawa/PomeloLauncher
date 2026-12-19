//! 结构化 IPC 错误类型 `{ code, message }`。
//!
//! 用于替代裸中文字符串错误，让前端通过稳定的 `code`（如 `CANCELLED`、`GAME_RUNNING`）
//! 做分支判断，彻底消除前端对 `'已取消'` 等中文报错文案的字符串匹配。

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum IpcErrorCode {
    Cancelled,
    GameRunning,
    MsaRequired,
    #[allow(dead_code)]
    InvalidInput,
    #[allow(dead_code)]
    NotFound,
    #[allow(dead_code)]
    Network,
    #[allow(dead_code)]
    Io,
    Internal,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct IpcError {
    pub code: IpcErrorCode,
    pub message: String,
}

pub(crate) type IpcResult<T> = std::result::Result<T, IpcError>;

impl IpcError {
    pub(crate) fn new(code: IpcErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub(crate) fn cancelled(message: impl Into<String>) -> Self {
        Self::new(IpcErrorCode::Cancelled, message)
    }

    pub(crate) fn cancelled_default() -> Self {
        Self::cancelled("已取消")
    }

    pub(crate) fn game_running(message: impl Into<String>) -> Self {
        Self::new(IpcErrorCode::GameRunning, message)
    }

    pub(crate) fn msa_required() -> Self {
        Self::new(
            IpcErrorCode::MsaRequired,
            "依据 Minecraft EULA，请先验证并登录一个微软正版账号后，再使用离线模式、外置登录或启动游戏。",
        )
    }

    pub(crate) fn from_message(msg: impl Into<String>) -> Self {
        let message = msg.into();
        let trimmed = message.trim();
        let code = if trimmed == "已取消"
            || trimmed.contains("已取消")
            || trimmed.eq_ignore_ascii_case("cancelled")
        {
            IpcErrorCode::Cancelled
        } else {
            IpcErrorCode::Internal
        };
        Self { code, message }
    }
}

impl From<String> for IpcError {
    fn from(value: String) -> Self {
        Self::from_message(value)
    }
}

impl From<&str> for IpcError {
    fn from(value: &str) -> Self {
        Self::from_message(value)
    }
}

impl From<pomelo_downloader::DlError> for IpcError {
    fn from(err: pomelo_downloader::DlError) -> Self {
        match err {
            pomelo_downloader::DlError::Cancelled => Self::cancelled("下载已取消"),
            other => Self::new(IpcErrorCode::Network, other.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_code_and_message_and_classifies_cancel() {
        let err = IpcError::cancelled("已取消登录");
        let val = serde_json::to_value(&err).unwrap();
        assert_eq!(val["code"], "CANCELLED");
        assert_eq!(val["message"], "已取消登录");

        let from_str: IpcError = "任务已取消".into();
        assert_eq!(from_str.code, IpcErrorCode::Cancelled);

        let from_dl: IpcError = pomelo_downloader::DlError::Cancelled.into();
        assert_eq!(from_dl.code, IpcErrorCode::Cancelled);

        let running = IpcError::game_running("游戏正在运行");
        let val2 = serde_json::to_value(&running).unwrap();
        assert_eq!(val2["code"], "GAME_RUNNING");

        let msa = IpcError::msa_required();
        let val3 = serde_json::to_value(&msa).unwrap();
        assert_eq!(val3["code"], "MSA_REQUIRED");
    }
}
