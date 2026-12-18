//! 单个下载任务的并发控制令牌（暂停 / 恢复 / 取消）。

use crate::error::{DlError, DlResult};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CtrlState {
    paused: bool,
    cancelled: bool,
}

/// 单个下载任务的并发控制令牌（暂停 / 恢复 / 取消）。
#[derive(Clone)]
pub struct DownloadControl {
    tx: Arc<tokio::sync::watch::Sender<CtrlState>>,
}

impl Default for DownloadControl {
    fn default() -> Self {
        Self::new()
    }
}

impl DownloadControl {
    pub fn new() -> Self {
        let (tx, _) = tokio::sync::watch::channel(CtrlState::default());
        Self { tx: Arc::new(tx) }
    }

    pub fn pause(&self) {
        self.tx.send_modify(|s| {
            if !s.cancelled {
                s.paused = true;
            }
        });
    }

    pub fn resume(&self) {
        self.tx.send_modify(|s| {
            s.paused = false;
        });
    }

    pub fn cancel(&self) {
        self.tx.send_modify(|s| {
            s.cancelled = true;
            s.paused = false;
        });
    }

    pub fn is_paused(&self) -> bool {
        self.tx.borrow().paused
    }

    pub fn is_cancelled(&self) -> bool {
        self.tx.borrow().cancelled
    }

    pub async fn wait_if_paused(&self) -> DlResult<()> {
        let mut rx = self.tx.subscribe();
        let state = *rx
            .wait_for(|s| s.cancelled || !s.paused)
            .await
            .map_err(|_| DlError::Cancelled)?;
        if state.cancelled {
            Err(DlError::Cancelled)
        } else {
            Ok(())
        }
    }

    pub async fn wait_cancelled(&self) {
        let mut rx = self.tx.subscribe();
        let _ = rx.wait_for(|s| s.cancelled).await;
    }
}
