//! 桌面端安装服务的薄适配层：仅负责将 `pomelo_core::progress::ProgressSink` 桥接到 `tauri::AppHandle`。

use pomelo_core::config::AppConfig;
use pomelo_core::instance::{Instance, InstanceStore};
use pomelo_core::progress::{FnProgressSink, ProgressSink};
use pomelo_core::services::install as core_install;
use pomelo_downloader::DownloadControl;
use std::path::Path;
use std::sync::atomic::AtomicUsize;
use std::sync::Arc;
use tauri::Emitter;

pub(crate) fn tauri_progress_sink(app: &tauri::AppHandle) -> Arc<dyn ProgressSink> {
    let ah = app.clone();
    Arc::new(FnProgressSink(move |ev| {
        let _ = ah.emit("install-progress", ev);
    }))
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn materialize_loader(
    app: &tauri::AppHandle,
    launcher_root: &Path,
    store: &InstanceStore,
    inst: &mut Instance,
    mirror: bool,
    concurrency: usize,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    installer_active: &Arc<AtomicUsize>,
) -> Result<(), String> {
    let sink = tauri_progress_sink(app);
    core_install::materialize_loader(
        &sink,
        launcher_root,
        store,
        inst,
        mirror,
        concurrency,
        task_id,
        ctrl,
        installer_active,
    )
    .await
}

pub(crate) async fn install_slug(
    store: &InstanceStore,
    cfg: &AppConfig,
    inst: &Instance,
    slug: &str,
    loader: &str,
    ctrl: &DownloadControl,
) -> Result<(), String> {
    core_install::install_slug(store, cfg, inst, slug, loader, ctrl).await
}

pub(crate) async fn install_chain(
    app: &tauri::AppHandle,
    store: &InstanceStore,
    inst: &Instance,
    mirror: bool,
    concurrency: usize,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
) -> Result<(), String> {
    let sink = tauri_progress_sink(app);
    core_install::install_chain(&sink, store, inst, mirror, concurrency, task_id, ctrl).await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn install_with_loader(
    app: &tauri::AppHandle,
    launcher_root: &Path,
    store: &InstanceStore,
    id: &str,
    mirror: bool,
    concurrency: usize,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    installer_active: &Arc<AtomicUsize>,
) -> Result<(), String> {
    let sink = tauri_progress_sink(app);
    core_install::install_with_loader(
        &sink,
        launcher_root,
        store,
        id,
        mirror,
        concurrency,
        task_id,
        ctrl,
        installer_active,
    )
    .await
}
