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

#[tauri::command]
pub(crate) fn system_info(state: State<AppState>) -> SystemInfo {
    SystemInfo {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        data_root: state.data_root.display().to_string(),
        platform: std::env::consts::OS.to_string(),
        desktop_core: true,
    }
}

/* ---------------- 配置与缓存 ---------------- */

#[tauri::command]
pub(crate) fn load_config(state: State<AppState>) -> AppConfig {
    let cfg = pomelo_core::config::load_config(&state.data_root);
    apply_net_from_cfg(&cfg);
    cfg
}

#[tauri::command]
pub(crate) fn save_config(state: State<AppState>, config: AppConfig) -> Result<AppConfig, String> {
    pomelo_core::config::save_config(&state.data_root, &config).map_err(|e| e.to_string())?;
    let saved = pomelo_core::config::load_config(&state.data_root);
    apply_net_from_cfg(&saved);
    Ok(saved)
}

#[tauri::command]
pub(crate) fn export_config(app: tauri::AppHandle, state: State<AppState>) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .set_title("导出启动器配置")
        .set_file_name("pomelo-config.json")
        .add_filter("JSON", &["json"])
        .blocking_save_file();
    let Some(file) = picked else { return Err("已取消".into()) };
    let path = file.into_path().map_err(|_| "无效的保存路径".to_string())?;
    pomelo_core::config::export_config_to(&state.data_root, &path).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
pub(crate) fn import_config(app: tauri::AppHandle, state: State<AppState>) -> Result<AppConfig, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .set_title("导入启动器配置")
        .add_filter("JSON", &["json"])
        .blocking_pick_file();
    let Some(file) = picked else { return Err("已取消".into()) };
    let path = file.into_path().map_err(|_| "无效的文件路径".to_string())?;
    let cfg = pomelo_core::config::import_config_from(&state.data_root, &path).map_err(|e| e.to_string())?;
    apply_net_from_cfg(&cfg);
    Ok(cfg)
}

#[tauri::command]
pub(crate) fn get_cache_stats(state: State<AppState>) -> CacheStats {
    let store = store_of(&state);
    pomelo_core::config::cache_stats(&state.data_root, &store.shared_dir())
}

#[tauri::command]
pub(crate) fn get_system_memory() -> pomelo_core::config::SystemMemoryStats {
    pomelo_core::config::query_system_memory()
}

#[tauri::command]
pub(crate) fn clear_cache(state: State<AppState>) -> Result<u64, String> {
    let store = store_of(&state);
    pomelo_core::config::clear_temp_cache(&state.data_root, &store.shared_dir()).map_err(|e| e.to_string())
}

/* ---------------- 壁纸 ---------------- */

#[tauri::command]
pub(crate) fn pick_wallpaper(app: tauri::AppHandle, state: State<AppState>) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .set_title("选择背景图片")
        .add_filter("图片", &["png", "jpg", "jpeg", "webp", "gif"])
        .blocking_pick_file();
    let Some(file) = picked else {
        return Err("已取消".into());
    };
    let path = file.into_path().map_err(|_| "无效的图片路径".to_string())?;
    pomelo_core::config::set_custom_wallpaper(&state.data_root, &path).map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn pick_wallpaper_folder(app: tauri::AppHandle, state: State<AppState>) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .set_title("选择随机壁纸文件夹")
        .blocking_pick_folder();
    let Some(folder) = picked else {
        return Err("已取消".into());
    };
    let path = folder.into_path().map_err(|_| "无效的文件夹路径".to_string())?;
    let mut cfg = pomelo_core::config::load_config(&state.data_root);
    cfg.wallpaper_folder = path.display().to_string();
    cfg.wallpaper_mode = "folder".into();
    cfg.wallpaper = true;
    pomelo_core::config::save_config(&state.data_root, &cfg).map_err(|e| e.to_string())?;
    pomelo_core::config::read_wallpaper_data_url(&state.data_root)
        .ok_or_else(|| "所选文件夹中没有支持的图片（PNG / JPG / WEBP / GIF）".into())
}

#[tauri::command]
pub(crate) fn read_wallpaper(state: State<AppState>) -> Option<String> {
    pomelo_core::config::read_wallpaper_data_url(&state.data_root)
}

#[tauri::command]
pub(crate) fn clear_wallpaper(state: State<AppState>) -> Result<(), String> {
    pomelo_core::config::clear_custom_wallpaper(&state.data_root).map_err(|e| e.to_string())
}

/* ---------------- 下载任务控制 ---------------- */

#[tauri::command]
pub(crate) fn pause_download_task(state: State<AppState>, task_id: String) -> bool {
    if let Ok(map) = state.tasks.lock() {
        if let Some(ctrl) = map.get(&task_id) {
            ctrl.pause();
            return true;
        }
    }
    false
}

#[tauri::command]
pub(crate) fn resume_download_task(state: State<AppState>, task_id: String) -> bool {
    if let Ok(map) = state.tasks.lock() {
        if let Some(ctrl) = map.get(&task_id) {
            ctrl.resume();
            return true;
        }
    }
    false
}

#[tauri::command]
pub(crate) fn cancel_download_task(state: State<AppState>, task_id: String) -> bool {
    if let Ok(map) = state.tasks.lock() {
        if let Some(ctrl) = map.get(&task_id) {
            ctrl.cancel();
            return true;
        }
    }
    false
}


#[tauri::command]
pub(crate) fn open_data_dir(state: State<AppState>) -> Result<(), String> {
    let root = state.data_root.clone();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    open_path(&root)
}

#[tauri::command]
pub(crate) fn open_external_url(app: tauri::AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("仅支持打开 http/https 链接".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}


#[tauri::command]
pub(crate) fn set_net_direct(direct: bool) {
    pomelo_downloader::set_direct(direct);
    pomelo_core::set_direct(direct);
}

#[tauri::command]
pub(crate) fn set_net_config(proxy_mode: String, proxy_url: String, custom_mirror: Option<String>) {
    pomelo_downloader::set_net_config(&proxy_mode, &proxy_url, custom_mirror.as_deref());
    pomelo_core::set_net_config(&proxy_mode, &proxy_url, custom_mirror.as_deref());
}

