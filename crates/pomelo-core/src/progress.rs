//! UI 无关的进度与事件回调抽象（供桌面端 Tauri、CLI 与纯 Rust 单测共同实现）。

use serde::Serialize;

/// 通用安装 / 下载 / 整合包 / 模组进度事件（与前端 `install-progress` 载荷一致）。
#[derive(Debug, Clone, Serialize)]
pub struct InstallProgressEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    pub phase: String,
    pub current: usize,
    pub total: usize,
    #[serde(default)]
    pub bytes: u64,
    pub message: String,
}

/// 安装/下载进度接收器：桌面端可桥接到 `app.emit("install-progress", ...)`，CLI 可打印终端进度。
pub trait ProgressSink: Send + Sync {
    fn emit_install(&self, event: InstallProgressEvent);
}

/// 静默进度接收器（用于单测或无需回显的后台任务）。
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopProgressSink;

impl ProgressSink for NoopProgressSink {
    fn emit_install(&self, _event: InstallProgressEvent) {}
}

/// 闭包适配器，便于在桌面端或 CLI 快速桥接进度事件。
pub struct FnProgressSink<F>(pub F);

impl<F> ProgressSink for FnProgressSink<F>
where
    F: Fn(InstallProgressEvent) + Send + Sync,
{
    fn emit_install(&self, event: InstallProgressEvent) {
        (self.0)(event);
    }
}

/// 启动阶段进度事件（与前端 `launch-progress` 载荷一致）。
#[derive(Debug, Clone, Serialize)]
pub struct LaunchProgressEvent {
    pub instance_id: String,
    pub step: u8,
    pub total: u8,
    pub percent: u8,
    pub phase: String,
    pub message: String,
}

impl LaunchProgressEvent {
    pub fn step(
        instance_id: &str,
        step: u8,
        percent: u8,
        phase: &str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            instance_id: instance_id.to_string(),
            step,
            total: 6,
            percent,
            phase: phase.to_string(),
            message: message.into(),
        }
    }
}

/// 启动流水线事件接收器（进度步骤 + 实时游戏日志行）。
pub trait LaunchSink: Send + Sync {
    fn emit_progress(&self, event: LaunchProgressEvent);
    fn emit_log(&self, line: String);
}

/// 静默启动事件接收器。
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopLaunchSink;

impl LaunchSink for NoopLaunchSink {
    fn emit_progress(&self, _event: LaunchProgressEvent) {}
    fn emit_log(&self, _line: String) {}
}
