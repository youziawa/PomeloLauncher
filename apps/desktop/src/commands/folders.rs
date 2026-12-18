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

/* ---------------- 游戏文件夹 ---------------- */

#[derive(Serialize)]
pub(crate) struct GameFolderInfo {
    id: String,
    name: String,
    path: String,
    active: bool,
    builtin: bool,
    instance_count: usize,
}

pub(crate) fn folder_infos(root: &std::path::Path) -> Vec<GameFolderInfo> {
    let active = pomelo_core::folders::active_id(root);
    pomelo_core::folders::load(root)
        .into_iter()
        .map(|f| {
            let instance_count = pomelo_core::folders::folder_instance_count(&f);
            GameFolderInfo {
                path: f.shared.clone().unwrap_or(f.root),
                active: f.id == active,
                id: f.id,
                name: f.name,
                builtin: f.builtin,
                instance_count,
            }
        })
        .collect()
}

#[tauri::command]
pub(crate) async fn list_game_folders(state: State<'_, AppState>) -> Result<Vec<GameFolderInfo>, String> {
    let root = state.store.root.clone();
    tokio::task::spawn_blocking(move || folder_infos(&root))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn detect_official_folder(state: State<'_, AppState>) -> Result<Option<String>, String> {
    let root = state.store.root.clone();
    tokio::task::spawn_blocking(move || {
        let Some(official) = pomelo_core::folders::official_minecraft_dir() else {
            return None;
        };
        let existing = folder_infos(&root);
        let s = official.display().to_string();
        if existing.iter().any(|f| f.path.eq_ignore_ascii_case(&s)) {
            None
        } else {
            Some(s)
        }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn pick_game_folder(app: tauri::AppHandle) -> IpcResult<String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app.dialog().file().set_title("选择游戏文件夹").blocking_pick_folder();
    let Some(file) = picked else { return Err(IpcError::cancelled_default()); };
    let path = file.into_path().map_err(|_| "这个位置不能当作本地文件夹打开".to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
pub(crate) async fn add_game_folder(state: State<'_, AppState>, path: String, name: String) -> Result<Vec<GameFolderInfo>, String> {
    let root = state.store.root.clone();
    tokio::task::spawn_blocking(move || {
        pomelo_core::folders::add(&root, std::path::Path::new(&path), &name).map_err(|e| e.to_string())?;
        Ok(folder_infos(&root))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn remove_game_folder(state: State<'_, AppState>, id: String) -> Result<Vec<GameFolderInfo>, String> {
    let root = state.store.root.clone();
    tokio::task::spawn_blocking(move || {
        pomelo_core::folders::remove(&root, &id).map_err(|e| e.to_string())?;
        Ok(folder_infos(&root))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn select_game_folder(state: State<'_, AppState>, id: String) -> Result<Vec<GameFolderInfo>, String> {
    let root = state.store.root.clone();
    tokio::task::spawn_blocking(move || {
        pomelo_core::folders::select(&root, &id).map_err(|e| e.to_string())?;
        Ok(folder_infos(&root))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn rename_game_folder(state: State<'_, AppState>, id: String, name: String) -> Result<Vec<GameFolderInfo>, String> {
    let root = state.store.root.clone();
    tokio::task::spawn_blocking(move || {
        pomelo_core::folders::rename(&root, &id, &name).map_err(|e| e.to_string())?;
        Ok(folder_infos(&root))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) fn open_game_folder(state: State<AppState>, id: String) -> Result<(), String> {
    let folders = pomelo_core::folders::load(&state.store.root);
    let folder = folders.into_iter().find(|f| f.id == id).ok_or_else(|| "没有这个游戏文件夹".to_string())?;
    let dir = pomelo_core::folders::folder_shared_path(&folder);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open_path(&dir)
}

#[tauri::command]
pub(crate) async fn rescan_game_folder(state: State<'_, AppState>) -> Result<usize, String> {
    let store = store_of(&state);
    tokio::task::spawn_blocking(move || pomelo_core::folders::adopt_versions(&store))
        .await
        .map_err(|e| e.to_string())
}

