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
use crate::credentials;

/* ---------------- 账户 ---------------- */

#[tauri::command]
pub(crate) fn list_accounts(state: State<AppState>) -> Result<Vec<StoredAccount>, String> {
    let mut accounts = load_accounts(&state.data_root).map_err(|e| e.to_string())?;
    for item in &mut accounts {
        credentials::hydrate(item);
    }
    Ok(accounts)
}

#[tauri::command]
pub(crate) fn save_account(state: State<AppState>, account: StoredAccount) -> IpcResult<Vec<StoredAccount>> {
    if account.kind != "microsoft" {
        require_msa_verified(&state.data_root)?;
    }
    let mut account = account;
    credentials::stash(&mut account);
    let mut accounts = load_accounts(&state.data_root).map_err(|e| e.to_string())?;
    match accounts.iter_mut().find(|a| a.uuid == account.uuid) {
        Some(existing) => *existing = account,
        None => accounts.push(account),
    }
    save_accounts(&state.data_root, &accounts).map_err(|e| e.to_string())?;
    for item in &mut accounts {
        credentials::hydrate(item);
    }
    Ok(accounts)
}

#[tauri::command]
pub(crate) async fn refresh_ms_account(state: State<'_, AppState>, uuid: String) -> Result<Vec<StoredAccount>, String> {
    let mut accounts = load_accounts(&state.data_root).map_err(|e| e.to_string())?;
    let idx = accounts
        .iter()
        .position(|a| a.uuid == uuid && a.kind == "microsoft")
        .ok_or_else(|| "找不到对应的微软正版账户".to_string())?;
    let mut target = accounts[idx].clone();
    credentials::hydrate(&mut target);
    let rt = target
        .refresh_token
        .filter(|t| !t.is_empty() && t != "keyring")
        .ok_or_else(|| "该账户没有保存刷新令牌，请重新登录一次。".to_string())?;
    let session = pomelo_core::auth::refresh_msa_token(&rt)
        .await
        .map_err(|e| e.to_string())?;
    let mut updated = StoredAccount {
        name: session.name,
        uuid: session.uuid,
        kind: "microsoft".into(),
        access_token: session.access_token,
        refresh_token: session.refresh_token,
        skin: None,
        yggdrasil: None,
        client_token: None,
    };
    credentials::stash(&mut updated);
    accounts[idx] = updated;
    save_accounts(&state.data_root, &accounts).map_err(|e| e.to_string())?;
    for item in &mut accounts {
        credentials::hydrate(item);
    }
    Ok(accounts)
}

#[tauri::command]
pub(crate) async fn refresh_yggdrasil_account(
    state: State<'_, AppState>,
    uuid: String,
) -> Result<Vec<StoredAccount>, String> {
    let mut accounts = load_accounts(&state.data_root).map_err(|e| e.to_string())?;
    let idx = accounts
        .iter()
        .position(|a| a.uuid == uuid && a.kind == "authlib")
        .ok_or_else(|| "找不到对应的外置登录账户".to_string())?;
    let target = accounts[idx].clone();
    let api = target
        .yggdrasil
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "该外置账户缺少皮肤站 API 地址，请重新登录。".to_string())?;
    let refreshed = pomelo_core::yggdrasil::refresh(
        api,
        &target.access_token,
        target.client_token.as_deref(),
        &target.uuid,
        &target.name,
    )
    .await
    .map_err(|e| e.to_string())?;
    accounts[idx] = StoredAccount {
        name: refreshed.name,
        uuid: refreshed.uuid,
        kind: "authlib".into(),
        access_token: refreshed.access_token,
        refresh_token: None,
        skin: target.skin,
        yggdrasil: Some(refreshed.api_root),
        client_token: if refreshed.client_token.is_empty() {
            target.client_token
        } else {
            Some(refreshed.client_token)
        },
    };
    save_accounts(&state.data_root, &accounts).map_err(|e| e.to_string())?;
    for item in &mut accounts {
        credentials::hydrate(item);
    }
    Ok(accounts)
}

#[tauri::command]
pub(crate) async fn ms_browser_login(app: tauri::AppHandle) -> IpcResult<pomelo_core::auth::BrowserSession> {
    if let Some(old) = app.get_webview_window("ms-login") {
        let _ = old.close();
    }
    let (tx, rx) = mpsc::sync_channel::<String>(1);
    let done = Arc::new(AtomicBool::new(false));
    let auth_url = pomelo_core::auth::msa_authorize_url();
    let parsed = auth_url.parse().map_err(|e| format!("登录地址无效：{e}"))?;
    let app_nav = app.clone();
    let tx_nav = tx.clone();
    let done_nav = done.clone();
    let window = WebviewWindowBuilder::new(&app, "ms-login", WebviewUrl::External(parsed))
        .title("登录 Microsoft 账户")
        .inner_size(480.0, 720.0)
        .min_inner_size(420.0, 560.0)
        .center()
        .on_navigation(move |nav| {
            if let Some(callback) = pomelo_core::auth::msa_callback_url(nav.as_str()) {
                if !done_nav.swap(true, Ordering::SeqCst) {
                    let _ = tx_nav.send(callback);
                }
                if let Some(w) = app_nav.get_webview_window("ms-login") {
                    let _ = w.close();
                }
                return false;
            }
            true
        })
        .build()
        .map_err(|e| format!("无法打开登录窗口：{e}"))?;
    let done_close = done.clone();
    let tx_close = tx.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::Destroyed = event {
            if !done_close.swap(true, Ordering::SeqCst) {
                let _ = tx_close.send(String::new());
            }
        }
    });
    let redirected = tauri::async_runtime::spawn_blocking(move || {
        rx.recv_timeout(std::time::Duration::from_secs(180))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|_| "登录超时，请重试".to_string())?;
    if redirected.is_empty() {
        return Err(IpcError::cancelled("已取消登录"));
    }
    let code = pomelo_core::auth::msa_code_from_redirect(&redirected).map_err(|e| e.to_string())?;
    pomelo_core::auth::finish_msa_code(&code).await.map_err(|e| IpcError::from(e.to_string()))
}


#[tauri::command]
pub(crate) fn add_offline_account(state: State<AppState>, name: String, skin: Option<String>) -> IpcResult<Vec<StoredAccount>> {
    require_msa_verified(&state.data_root)?;
    let name = name.trim().to_string();
    if name.chars().count() < 3 {
        return Err(IpcError::new(IpcErrorCode::InvalidInput, "昵称至少 3 个字符"));
    }
    if name.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
        return Err(IpcError::new(
            IpcErrorCode::InvalidInput,
            "Minecraft 通常不能使用中文作为游戏名，请改用英文字母、数字或下划线",
        ));
    }
    let mut accounts = load_accounts(&state.data_root).map_err(|e| e.to_string())?;
    if accounts.iter().any(|a| a.name == name) {
        return Err(IpcError::new(IpcErrorCode::InvalidInput, "该昵称已存在"));
    }
    let acc = OfflineAccount::new(&name);
    let skin = match skin.as_deref() {
        Some("alex") => Some("alex".to_string()),
        _ => Some("steve".to_string()),
    };
    accounts.push(StoredAccount {
        name,
        uuid: acc.uuid,
        kind: "offline".into(),
        access_token: acc.access_token,
        refresh_token: None,
        skin,
        yggdrasil: None,
        client_token: None,
    });
    save_accounts(&state.data_root, &accounts).map_err(|e| e.to_string())?;
    Ok(accounts)
}

#[tauri::command]
pub(crate) fn remove_account(state: State<AppState>, uuid: String) -> Result<Vec<StoredAccount>, String> {
    let mut accounts = load_accounts(&state.data_root).map_err(|e| e.to_string())?;
    if accounts.iter().any(|a| a.uuid == uuid && a.kind == "microsoft") {
        credentials::remove(&uuid);
    }
    accounts.retain(|a| a.uuid != uuid);
    save_accounts(&state.data_root, &accounts).map_err(|e| e.to_string())?;
    Ok(accounts)
}


#[derive(Serialize)]
pub(crate) struct YggPreview {
    name: String,
    url: String,
    insecure: bool,
}

#[tauri::command]
pub(crate) async fn preview_yggdrasil_drop(text: String) -> Result<YggPreview, String> {
    let found = pomelo_core::yggdrasil::describe_drop(&text).await.map_err(|e| e.to_string())?;
    Ok(YggPreview { name: found.server_name, url: found.api_root, insecure: found.insecure })
}

#[tauri::command]
pub(crate) fn list_yggdrasil_servers(state: State<AppState>) -> Vec<pomelo_core::yggdrasil::YggServerRecord> {
    pomelo_core::yggdrasil::load_servers(&state.data_root)
}

#[tauri::command]
pub(crate) fn remember_yggdrasil_server(state: State<AppState>, name: String, url: String) -> Result<Vec<pomelo_core::yggdrasil::YggServerRecord>, String> {
    pomelo_core::yggdrasil::remember_server(&state.data_root, &name, &url).map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub(crate) struct YggSkinDto {
    model: String,
    data_url: String,
}

#[tauri::command]
pub(crate) async fn yggdrasil_skin(api: String, uuid: String) -> Result<YggSkinDto, String> {
    let skin = pomelo_core::yggdrasil::fetch_skin(&api, &uuid).await.map_err(|e| e.to_string())?;
    Ok(YggSkinDto { model: skin.model, data_url: skin.data_url })
}

#[tauri::command]
pub(crate) async fn mojang_skin(uuid: String) -> Result<YggSkinDto, String> {
    let skin = pomelo_core::yggdrasil::fetch_mojang_skin(&uuid).await.map_err(|e| e.to_string())?;
    Ok(YggSkinDto { model: skin.model, data_url: skin.data_url })
}

#[derive(Serialize)]
pub(crate) struct MsCapeDto {
    id: String,
    alias: String,
    active: bool,
    url: String,
    data_url: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct MsProfileAssetsDto {
    uuid: String,
    name: String,
    skin_variant: String,
    skin_data_url: Option<String>,
    capes: Vec<MsCapeDto>,
}

pub(crate) async fn load_ms_access_token(root: &Path, uuid: &str) -> Result<(String, Option<String>), String> {
    let accounts = load_accounts(root).map_err(|e| e.to_string())?;
    let mut acc = accounts
        .into_iter()
        .find(|a| a.uuid == uuid && a.kind == "microsoft")
        .ok_or_else(|| "找不到对应的微软正版账户".to_string())?;
    credentials::hydrate(&mut acc);
    let rt = acc.refresh_token.filter(|t| !t.trim().is_empty() && t != "keyring");
    if acc.access_token.trim().is_empty() || acc.access_token == "keyring" {
        if let Some(ref refresh) = rt {
            let fresh = refresh_ms_token_in_store(root, uuid, refresh).await?;
            return Ok((fresh, rt));
        }
        return Err("正版登录令牌缺失或已失效，请先刷新账户或重新登录".into());
    }
    Ok((acc.access_token, rt))
}

pub(crate) async fn refresh_ms_token_in_store(root: &Path, uuid: &str, refresh_token: &str) -> Result<String, String> {
    let session = pomelo_core::auth::refresh_msa_token(refresh_token)
        .await
        .map_err(|e| e.to_string())?;
    let mut accounts = load_accounts(root).map_err(|e| e.to_string())?;
    if let Some(slot) = accounts.iter_mut().find(|a| a.uuid == uuid && a.kind == "microsoft") {
        let mut updated = StoredAccount {
            name: session.name.clone(),
            uuid: session.uuid.clone(),
            kind: "microsoft".into(),
            access_token: session.access_token.clone(),
            refresh_token: session.refresh_token.clone(),
            skin: None,
            yggdrasil: None,
            client_token: None,
        };
        credentials::stash(&mut updated);
        *slot = updated;
        save_accounts(root, &accounts).map_err(|e| e.to_string())?;
    }
    Ok(session.access_token)
}

pub(crate) async fn build_ms_profile_assets_dto(
    data_root: &Path,
    profile: pomelo_core::auth::McFullProfile,
) -> MsProfileAssetsDto {
    let active_skin = profile
        .skins
        .iter()
        .find(|s| s.state.eq_ignore_ascii_case("ACTIVE"))
        .or_else(|| profile.skins.first());
    let skin_variant = active_skin
        .map(|s| if s.variant.eq_ignore_ascii_case("SLIM") { "slim".to_string() } else { "classic".to_string() })
        .unwrap_or_else(|| "classic".to_string());

    let mut urls: Vec<String> = Vec::with_capacity(1 + profile.capes.len());
    if let Some(s) = active_skin {
        urls.push(s.url.clone());
    }
    for c in &profile.capes {
        urls.push(c.url.clone());
    }
    let mut fetched = pomelo_core::auth::fetch_png_data_urls_concurrent(data_root, &urls).await;
    let skin_data_url = if active_skin.is_some() && !fetched.is_empty() {
        fetched.remove(0)
    } else {
        None
    };

    let capes = profile
        .capes
        .into_iter()
        .zip(fetched.into_iter())
        .map(|(c, data_url)| MsCapeDto {
            id: c.id,
            alias: c.alias,
            active: c.state.eq_ignore_ascii_case("ACTIVE"),
            url: c.url,
            data_url,
        })
        .collect();
    MsProfileAssetsDto {
        uuid: profile.id,
        name: profile.name,
        skin_variant,
        skin_data_url,
        capes,
    }
}

#[tauri::command]
pub(crate) async fn get_ms_profile_assets(state: State<'_, AppState>, uuid: String) -> Result<MsProfileAssetsDto, String> {
    let (token, rt) = load_ms_access_token(&state.data_root, &uuid).await?;
    let profile = match pomelo_core::auth::fetch_full_profile(&token).await {
        Ok(p) => p,
        Err(e) if e.to_string().contains("过期") => {
            if let Some(ref refresh) = rt {
                let fresh = refresh_ms_token_in_store(&state.data_root, &uuid, refresh).await?;
                pomelo_core::auth::fetch_full_profile(&fresh).await.map_err(|e2| e2.to_string())?
            } else {
                return Err(e.to_string());
            }
        }
        Err(e) => return Err(e.to_string()),
    };
    Ok(build_ms_profile_assets_dto(&state.data_root, profile).await)
}

#[tauri::command]
pub(crate) async fn upload_ms_skin(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    uuid: String,
    variant: String,
) -> IpcResult<MsProfileAssetsDto> {
    use tauri_plugin_dialog::DialogExt;
    let app_clone = app.clone();
    let picked = tokio::task::spawn_blocking(move || {
        app_clone
            .dialog()
            .file()
            .set_title("选择正版皮肤 PNG（64×64 或 64×32）")
            .add_filter("PNG 皮肤图片", &["png"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(file) = picked else {
        return Err(IpcError::cancelled_default());
    };
    let path = file.into_path().map_err(|_| "无法读取所选皮肤文件".to_string())?;
    let bytes = std::fs::read(&path).map_err(|e| format!("读取皮肤文件失败：{e}"))?;
    pomelo_core::auth::validate_skin_png(&bytes).map_err(|e| e.to_string())?;

    let (token, rt) = load_ms_access_token(&state.data_root, &uuid).await?;
    let profile = match pomelo_core::auth::upload_mc_skin(&token, &variant, &bytes).await {
        Ok(p) => p,
        Err(e) if e.to_string().contains("过期") => {
            if let Some(ref refresh) = rt {
                let fresh = refresh_ms_token_in_store(&state.data_root, &uuid, refresh).await?;
                pomelo_core::auth::upload_mc_skin(&fresh, &variant, &bytes)
                    .await
                    .map_err(|e2| e2.to_string())?
            } else {
                return Err(e.to_string().into());
            }
        }
        Err(e) => return Err(e.to_string().into()),
    };
    Ok(build_ms_profile_assets_dto(&state.data_root, profile).await)
}

#[tauri::command]
pub(crate) async fn reset_ms_skin(state: State<'_, AppState>, uuid: String) -> Result<MsProfileAssetsDto, String> {
    let (token, rt) = load_ms_access_token(&state.data_root, &uuid).await?;
    let active_token = match pomelo_core::auth::reset_mc_skin(&token).await {
        Ok(()) => token,
        Err(e) if e.to_string().contains("过期") => {
            if let Some(ref refresh) = rt {
                let fresh = refresh_ms_token_in_store(&state.data_root, &uuid, refresh).await?;
                pomelo_core::auth::reset_mc_skin(&fresh)
                    .await
                    .map_err(|e2| e2.to_string())?;
                fresh
            } else {
                return Err(e.to_string());
            }
        }
        Err(e) => return Err(e.to_string()),
    };
    let profile = pomelo_core::auth::fetch_full_profile(&active_token)
        .await
        .map_err(|e| e.to_string())?;
    Ok(build_ms_profile_assets_dto(&state.data_root, profile).await)
}

#[tauri::command]
pub(crate) async fn set_ms_cape(
    state: State<'_, AppState>,
    uuid: String,
    cape_id: Option<String>,
) -> Result<MsProfileAssetsDto, String> {
    let (token, rt) = load_ms_access_token(&state.data_root, &uuid).await?;
    let active_token = match pomelo_core::auth::set_mc_cape(&token, cape_id.as_deref()).await {
        Ok(()) => token,
        Err(e) if e.to_string().contains("过期") => {
            if let Some(ref refresh) = rt {
                let fresh = refresh_ms_token_in_store(&state.data_root, &uuid, refresh).await?;
                pomelo_core::auth::set_mc_cape(&fresh, cape_id.as_deref())
                    .await
                    .map_err(|e2| e2.to_string())?;
                fresh
            } else {
                return Err(e.to_string());
            }
        }
        Err(e) => return Err(e.to_string()),
    };
    let profile = pomelo_core::auth::fetch_full_profile(&active_token)
        .await
        .map_err(|e| e.to_string())?;
    Ok(build_ms_profile_assets_dto(&state.data_root, profile).await)
}

#[tauri::command]
pub(crate) async fn diagnose_msa_network() -> pomelo_core::auth::MsaNetworkDiagnosis {
    pomelo_core::auth::diagnose_msa_network().await
}


#[tauri::command]
pub(crate) async fn yggdrasil_login(
    state: State<'_, AppState>,
    api: String,
    username: String,
    password: String,
) -> IpcResult<StoredAccount> {
    require_msa_verified(&state.data_root)?;
    let profile = pomelo_core::yggdrasil::authenticate(&api, &username, &password)
        .await
        .map_err(|e| e.to_string())?;
    Ok(StoredAccount {
        name: profile.name,
        uuid: profile.uuid,
        kind: "authlib".into(),
        access_token: profile.access_token,
        refresh_token: None,
        skin: None,
        yggdrasil: Some(profile.api_root),
        client_token: Some(profile.client_token),
    })
}

