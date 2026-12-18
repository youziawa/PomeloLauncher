//! 下载引擎错误类型。

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DlError {
    #[error("IO：{0}")]
    Io(#[from] std::io::Error),
    #[error("网络：{0}")]
    Http(#[from] reqwest::Error),
    #[error("校验失败：{0}")]
    Verify(String),
    #[error("解压失败：{0}")]
    Zip(String),
    #[error("下载已取消")]
    Cancelled,
}

impl DlError {
    pub fn is_cancelled(&self) -> bool {
        matches!(self, DlError::Cancelled)
    }
}

pub type DlResult<T> = std::result::Result<T, DlError>;
