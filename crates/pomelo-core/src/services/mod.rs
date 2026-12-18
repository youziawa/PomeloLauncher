//! 跨入口（桌面端 Tauri / CLI / 单元测试）共享的核心业务编排服务。
//!
//! 本模块不依赖任何 UI 框架（如 `tauri`），仅通过 `crate::progress::{ProgressSink, LaunchSink}`
//! 向外汇报进度与日志。

pub mod install;
pub mod launch;
pub mod modpacks;
pub mod resources;
pub mod verify;
