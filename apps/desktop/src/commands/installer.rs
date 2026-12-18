#![allow(unused_imports)]

use crate::state::*;
use pomelo_core::auth::{load_accounts, save_accounts, OfflineAccount, StoredAccount};
use pomelo_core::config::{AppConfig, CacheStats};
use pomelo_core::content::{ResourcePackInfo, ShaderInfo};
use pomelo_core::crash::Diagnosis;
use pomelo_core::instance::{is_installed, now_local_minute, Instance, InstanceStore};
use pomelo_core::java::{rescan_java, scan_java_with_root, JavaRuntime};
use pomelo_downloader::{extract_natives, DlError, DownloadControl, DownloadItem, Downloader};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use crate::services::install::{install_slug, install_with_loader, materialize_loader};

#[tauri::command]
pub(crate) async fn change_instance_loader(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    loader: String,
    loader_version: Option<String>,
    with_api: Option<bool>,
    task_id: Option<String>,
) -> IpcResult<InstanceView> {
    let (task_id, ctrl, _guard) = register_task(&state, task_id);
    let cfg = pomelo_core::config::load_config(&state.data_root);
    let store = store_of(&state);
    let mut inst = store.load(&id).map_err(|e| e.to_string())?;
    let next_loader = loader.trim().to_ascii_lowercase();
    if !matches!(next_loader.as_str(), "vanilla" | "fabric" | "quilt" | "forge" | "neoforge") {
        return Err(IpcError::new(
            IpcErrorCode::InvalidInput,
            format!("不支持的加载器：{loader}"),
        ));
    }
    inst.loader = next_loader.clone();
    inst.launch_version = None;
    inst.loader_version = loader_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if next_loader == "vanilla" {
        inst.loader_version = None;
    }
    store.save(&inst).map_err(|e| e.to_string())?;
    materialize_loader(
        &app,
        &state.data_root,
        &store,
        &mut inst,
        cfg.source != "official",
        cfg.concurrency,
        task_id.as_deref(),
        &ctrl,
        &state.installer_active,
    )
    .await?;
    if with_api.unwrap_or(false) && (next_loader == "fabric" || next_loader == "quilt") {
        let slug = if next_loader == "quilt" { "qsl" } else { "fabric-api" };
        install_slug(&store, &cfg, &inst, slug, &next_loader, &ctrl)
            .await
            .map_err(|e| format!("加载器已安装，但前置库下载失败：{e}"))?;
    }
    let updated = store.load(&id).unwrap_or(inst);
    Ok(to_instance_view(&store, &cfg, updated))
}

#[tauri::command]
pub(crate) async fn list_versions(
    state: State<'_, AppState>,
    kind: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<VersionInfo>, String> {
    let cfg = cfg_of(&state);
    let mirror_manifest = format!("{}/mc/game/version_manifest_v2.json", pomelo_core::mirror_base());
    let urls: [&str; 2] = if cfg.source == "official" {
        [pomelo_core::meta::OFFICIAL_MANIFEST, mirror_manifest.as_str()]
    } else {
        [mirror_manifest.as_str(), pomelo_core::meta::OFFICIAL_MANIFEST]
    };
    let manifest = pomelo_core::meta::fetch_manifest_cached(&state.data_root, &urls, false)
        .await
        .map_err(|e| e.to_string())?;
    let filter = kind.unwrap_or_else(|| "release".into());
    let cap = limit.unwrap_or(40);
    let latest_release = manifest.latest.release.clone();
    let latest_snapshot = manifest.latest.snapshot.clone();
    let mut out = Vec::new();
    for v in manifest.versions {
        let ok = match filter.as_str() {
            "all" => true,
            "old" => v.kind == "old_alpha" || v.kind == "old_beta",
            other => v.kind == other,
        };
        if !ok {
            continue;
        }
        let latest = v.id == latest_release || v.id == latest_snapshot;
        out.push(VersionInfo { id: v.id, kind: v.kind, release_time: v.release_time, latest });
        if cap > 0 && out.len() >= cap {
            break;
        }
    }
    Ok(out)
}

#[tauri::command]
pub(crate) async fn list_loader_versions(game_version: String, loader: String) -> Result<Vec<LoaderBuildInfo>, String> {
    let builds = pomelo_core::loaders::list_for(loader.trim(), game_version.trim())
        .await
        .map_err(|e| e.to_string())?;
    Ok(builds
        .into_iter()
        .map(|b| LoaderBuildInfo { version: b.version, stable: b.stable })
        .collect())
}

#[tauri::command]
pub(crate) async fn install_instance(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    mirror: bool,
    task_id: Option<String>,
) -> IpcResult<()> {
    let (task_id, ctrl, _guard) = register_task(&state, task_id);
    let cfg = pomelo_core::config::load_config(&state.data_root);
    let store = store_of(&state);
    install_with_loader(
        &app,
        &state.data_root,
        &store,
        &id,
        mirror,
        cfg.concurrency,
        task_id.as_deref(),
        &ctrl,
        &state.installer_active,
    )
    .await
    .map_err(IpcError::from)
}
