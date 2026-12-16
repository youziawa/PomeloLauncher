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

/* ---------------- 实例内容 ---------------- */

#[derive(Serialize)]
pub(crate) struct ModInfo {
    name: String,
    enabled: bool,
    bytes: u64,
    mod_id: Option<String>,
    display_name: Option<String>,
    version: Option<String>,
    description: Option<String>,
    loaders: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct SaveInfo {
    folder: String,
    name: String,
    modified_secs: u64,
}

#[derive(Serialize)]
pub(crate) struct ServerInfo {
    name: String,
    ip: String,
}

#[derive(Serialize)]
pub(crate) struct InstanceContent {
    mods: Vec<ModInfo>,
    resourcepacks: Vec<ResourcePackInfo>,
    shaders: Vec<ShaderInfo>,
    saves: Vec<SaveInfo>,
    screenshots: Vec<String>,
    servers: Vec<ServerInfo>,
}

#[tauri::command]
pub(crate) fn list_instance_content(state: State<AppState>, id: String) -> Result<InstanceContent, String> {
    let game = store_of(&state).game_dir_for(&id, &cfg_of(&state));
    Ok(InstanceContent {
        mods: pomelo_core::content::list_mods(&game)
            .into_iter()
            .map(|m| ModInfo {
                name: m.name,
                enabled: m.enabled,
                bytes: m.bytes,
                mod_id: m.mod_id,
                display_name: m.display_name,
                version: m.version,
                description: m.description,
                loaders: m.loaders,
            })
            .collect(),
        resourcepacks: pomelo_core::content::list_resourcepacks(&game),
        shaders: pomelo_core::content::list_shaders(&game),
        saves: pomelo_core::content::list_saves(&game)
            .into_iter()
            .map(|s| SaveInfo { folder: s.folder, name: s.name, modified_secs: s.modified_secs })
            .collect(),
        screenshots: pomelo_core::content::list_named_files(&game.join("screenshots"))
            .into_iter()
            .filter(|n| {
                let l = n.to_lowercase();
                l.ends_with(".png") || l.ends_with(".jpg") || l.ends_with(".jpeg")
            })
            .collect(),
        servers: pomelo_core::content::list_servers(&game)
            .into_iter()
            .map(|s| ServerInfo { name: s.name, ip: s.ip })
            .collect(),
    })
}

#[tauri::command]
pub(crate) fn set_mod_enabled(state: State<AppState>, id: String, name: String, enabled: bool) -> Result<(), String> {
    pomelo_core::content::set_mod_enabled(&store_of(&state).game_dir_for(&id, &cfg_of(&state)), &name, enabled).map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn delete_mod(state: State<AppState>, id: String, name: String) -> Result<(), String> {
    pomelo_core::content::delete_mod(&store_of(&state).game_dir_for(&id, &cfg_of(&state)), &name).map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn set_resourcepacks(state: State<AppState>, id: String, enabled: Vec<String>) -> Result<Vec<ResourcePackInfo>, String> {
    let game = store_of(&state).game_dir_for(&id, &cfg_of(&state));
    pomelo_core::content::write_enabled_resourcepacks(&game, &enabled).map_err(|e| e.to_string())?;
    Ok(pomelo_core::content::list_resourcepacks(&game))
}

#[tauri::command]
pub(crate) fn set_active_shader(state: State<AppState>, id: String, name: Option<String>) -> Result<Vec<ShaderInfo>, String> {
    let game = store_of(&state).game_dir_for(&id, &cfg_of(&state));
    pomelo_core::content::set_active_shader(&game, name.as_deref()).map_err(|e| e.to_string())?;
    Ok(pomelo_core::content::list_shaders(&game))
}

#[tauri::command]
pub(crate) fn read_screenshot(state: State<AppState>, id: String, name: String) -> Result<String, String> {
    pomelo_core::content::read_screenshot_data_url(&store_of(&state).game_dir_for(&id, &cfg_of(&state)), &name).map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn delete_screenshot(state: State<AppState>, id: String, name: String) -> Result<(), String> {
    pomelo_core::content::delete_screenshot(&store_of(&state).game_dir_for(&id, &cfg_of(&state)), &name).map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn delete_save(state: State<AppState>, id: String, folder: String) -> Result<(), String> {
    pomelo_core::content::delete_save(&store_of(&state).game_dir_for(&id, &cfg_of(&state)), &folder).map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn backup_save(state: State<AppState>, id: String, folder: String) -> Result<String, String> {
    let store = store_of(&state);
    let dest = pomelo_core::content::backup_save(
        &store.instance_dir(&id),
        &store.game_dir_for(&id, &cfg_of(&state)),
        &folder,
    )
    .map_err(|e| e.to_string())?;
    Ok(dest.display().to_string())
}

#[tauri::command]
pub(crate) fn add_game_server(state: State<AppState>, id: String, name: String, address: String) -> Result<(), String> {
    let game = store_of(&state).game_dir_for(&id, &cfg_of(&state));
    let mut list = pomelo_core::content::list_servers(&game);
    let address = address.trim().to_string();
    if address.is_empty() {
        return Err("地址不能为空".into());
    }
    list.push(pomelo_core::content::ServerEntry { name: name.trim().to_string(), ip: address });
    pomelo_core::content::save_servers(&game, &list).map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn remove_game_server(state: State<AppState>, id: String, address: String) -> Result<(), String> {
    let game = store_of(&state).game_dir_for(&id, &cfg_of(&state));
    let list: Vec<_> = pomelo_core::content::list_servers(&game)
        .into_iter()
        .filter(|s| s.ip != address)
        .collect();
    pomelo_core::content::save_servers(&game, &list).map_err(|e| e.to_string())
}


#[tauri::command]
pub(crate) fn probe_game_server(address: String) -> Result<u64, String> {
    let addr = parse_server_addr(&address)?;
    let start = Instant::now();
    std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|e| format!("连不上 {address}：{e}"))?;
    Ok(start.elapsed().as_millis() as u64)
}

pub(crate) fn parse_server_addr(address: &str) -> Result<std::net::SocketAddr, String> {
    use std::net::ToSocketAddrs;
    let address = address.trim();
    if let Ok(sock) = address.parse::<std::net::SocketAddr>() {
        return Ok(sock);
    }
    let (host, port) = match address.rsplit_once(':') {
        Some((h, p)) if p.parse::<u16>().is_ok() => (h, p.parse::<u16>().unwrap()),
        _ => (address, 25565),
    };
    let mut iter = (host, port).to_socket_addrs().map_err(|e| e.to_string())?;
    iter.next().ok_or_else(|| format!("无法解析 {address}"))
}

