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
use crate::services::install::{install_chain, install_with_loader, materialize_loader};

#[tauri::command]
pub(crate) async fn import_dropped_modpack(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    file_name: String,
    bytes: Vec<u8>,
    task_id: Option<String>,
) -> Result<String, String> {
    let safe_name = validate_safe_file(&file_name)?;
    let lower = safe_name.to_ascii_lowercase();
    if !lower.ends_with(".mrpack") && !lower.ends_with(".zip") {
        return Err("仅支持拖入 .mrpack 或 .zip 格式的整合包".into());
    }
    let cache_dir = state.data_root.join("cache").join("packs");
    let _ = std::fs::create_dir_all(&cache_dir);
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let tmp_path = cache_dir.join(format!("dropped-{ts}-{safe_name}"));
    std::fs::write(&tmp_path, &bytes).map_err(|e| format!("写入临时整合包失败：{e}"))?;

    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let res = match pomelo_core::packs::sniff(&tmp_path).map_err(|e| e.to_string()) {
        Ok(pomelo_core::packs::PackKind::Mrpack) => {
            import_modrinth_pack(&app, &state, &tmp_path, None, tid.as_deref(), &ctrl)
                .await
                .map(|(_, s, _)| s)
        }
        Ok(pomelo_core::packs::PackKind::Curse) => {
            import_curse_pack(&app, &state, &tmp_path, None, None, tid.as_deref(), &ctrl)
                .await
                .map(|(_, s, _)| s)
        }
        Ok(pomelo_core::packs::PackKind::MultiMc) => {
            import_multi_pack(&app, &state, &tmp_path, tid.as_deref(), &ctrl).await
        }
        Err(e) => Err(e),
    };
    let _ = std::fs::remove_file(&tmp_path);
    res
}

#[tauri::command]
pub(crate) async fn import_mrpack(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    task_id: Option<String>,
) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .set_title("选择整合包")
        .add_filter("整合包", &["mrpack", "zip"])
        .blocking_pick_file();
    let Some(file) = picked else {
        return Err("已取消".into());
    };
    let path = file.into_path().map_err(|_| "这个位置不能当作本地文件打开".to_string())?;
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    match pomelo_core::packs::sniff(&path).map_err(|e| e.to_string())? {
        pomelo_core::packs::PackKind::Mrpack => {
            import_modrinth_pack(&app, &state, &path, None, tid.as_deref(), &ctrl).await.map(|(_, s, _)| s)
        }
        pomelo_core::packs::PackKind::Curse => {
            import_curse_pack(&app, &state, &path, None, None, tid.as_deref(), &ctrl).await.map(|(_, s, _)| s)
        }
        pomelo_core::packs::PackKind::MultiMc => import_multi_pack(&app, &state, &path, tid.as_deref(), &ctrl).await,
    }
}

#[derive(Serialize)]
pub(crate) struct InstalledPackResult {
    instance_id: String,
    summary: String,
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn install_online_modpack(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    source: String,
    instance_name: Option<String>,
    slug: Option<String>,
    version_id: Option<String>,
    curse_mod_id: Option<i64>,
    curse_file_id: Option<i64>,
    icon_url: Option<String>,
    api_key: String,
    task_id: Option<String>,
) -> Result<InstalledPackResult, String> {
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    if let Some(custom) = instance_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        store_of(&state)
            .ensure_name_available(custom, None, None, None)
            .map_err(|e| e.to_string())?;
    }
    let cfg = pomelo_core::config::load_config(&state.data_root);
    let eff_key = if api_key.trim().is_empty() { cfg.curseforge_key.clone() } else { api_key };
    let cache_dir = state.data_root.join("cache").join("packs");
    let _ = std::fs::create_dir_all(&cache_dir);

    let (dl_item, default_name, resolved_meta) = if source == "curseforge" {
        let mod_id = curse_mod_id.ok_or_else(|| "缺少 CurseForge 整合包 ID".to_string())?;
        let file_id = match curse_file_id {
            Some(fid) if fid > 0 => fid,
            _ => {
                let files = pomelo_core::curseforge::list_files(&eff_key, mod_id, None, None)
                    .await
                    .map_err(|e| e.to_string())?;
                files.into_iter().next().ok_or_else(|| "该整合包没有可下载版本".to_string())?.id
            }
        };
        let (url, meta) = pomelo_core::curseforge::resolve_download(&eff_key, mod_id, file_id)
            .await
            .map_err(|e| e.to_string())?;
        let safe_name = validate_safe_file(&meta.file_name)?;
        let item = DownloadItem {
            url,
            target: cache_dir.join(format!("{}-{}-{}", mod_id, file_id, safe_name)),
            sha1: meta.sha1,
            size: if meta.size > 0 { Some(meta.size) } else { None },
        };
        let mp_meta = pomelo_core::instance::ModpackMeta {
            source: "curseforge".into(),
            project_id: None,
            slug: None,
            curse_mod_id: Some(mod_id),
            version_id: None,
            version_number: Some(meta.display_name.clone()),
            curse_file_id: Some(file_id),
            pack_name: meta.display_name.clone(),
            managed_files: Vec::new(),
        };
        (item, meta.display_name, mp_meta)
    } else {
        let ver = if let Some(vid) = version_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            pomelo_core::modrinth::version_by_id(vid).await.map_err(|e| e.to_string())?
        } else {
            let s = slug.as_deref().map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| "缺少整合包标识".to_string())?;
            pomelo_core::modrinth::latest_version(s, None, None).await.map_err(|e| e.to_string())?
        };
        let file = ver.primary_file().ok_or_else(|| "该整合包版本没有可下载文件".to_string())?;
        let safe_name = validate_safe_file(&file.filename)?;
        let item = DownloadItem {
            url: file.url.clone(),
            target: cache_dir.join(format!("{}-{}", ver.id, safe_name)),
            sha1: file.hashes.get("sha1").cloned(),
            size: Some(file.size),
        };
        let mp_meta = pomelo_core::instance::ModpackMeta {
            source: "modrinth".into(),
            project_id: Some(ver.project_id.clone()),
            slug: slug.clone(),
            curse_mod_id: None,
            version_id: Some(ver.id.clone()),
            version_number: Some(ver.version_number.clone()),
            curse_file_id: None,
            pack_name: ver.name.clone(),
            managed_files: Vec::new(),
        };
        (item, ver.name, mp_meta)
    };

    let pack_path = dl_item.target.clone();
    let ah = app.clone();
    let tid_cb = tid.clone();
    let dl_name = pack_path.file_name().and_then(|s| s.to_str()).unwrap_or("modpack").to_string();
    Downloader::new(cfg.source != "official", 4)
        .download_controlled_with_progress(&dl_item, &ctrl, move |bytes, total| {
            let tot = total.unwrap_or(0) as usize;
            let cur = if tot > 0 { (bytes as usize).min(tot) } else { 0 };
            let _ = ah.emit("install-progress", InstallProgress {
                task_id: tid_cb.clone(),
                phase: "download".into(),
                current: cur,
                total: tot,
                bytes,
                message: format!("下载整合包 {dl_name}"),
            });
        })
        .await
        .map_err(|e| e.to_string())?;

    let custom_name = instance_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let _ = default_name;

    let res = match pomelo_core::packs::sniff(&pack_path).map_err(|e| e.to_string()) {
        Ok(pomelo_core::packs::PackKind::Mrpack) => {
            import_modrinth_pack(&app, &state, &pack_path, custom_name, tid.as_deref(), &ctrl).await
        }
        Ok(pomelo_core::packs::PackKind::Curse) => {
            import_curse_pack(&app, &state, &pack_path, custom_name, Some(&eff_key), tid.as_deref(), &ctrl).await
        }
        Ok(pomelo_core::packs::PackKind::MultiMc) => {
            import_multi_pack(&app, &state, &pack_path, tid.as_deref(), &ctrl)
                .await
                .map(|summary| (String::new(), summary, Vec::new()))
        }
        Err(e) => Err(e),
    };
    let _ = std::fs::remove_file(&pack_path);
    let (instance_id, summary, managed_files) = res?;

    if !instance_id.is_empty() {
        let store = store_of(&state);
        if let Ok(mut inst) = store.load(&instance_id) {
            let mut mp = resolved_meta;
            if mp.pack_name.trim().is_empty() {
                mp.pack_name = inst.name.clone();
            }
            mp.managed_files = managed_files;
            inst.modpack = Some(mp);
            let _ = store.save(&inst);
        }
        if let Some(url) = icon_url.as_deref().map(str::trim).filter(|u| u.starts_with("https://")) {
            let tmp_icon = cache_dir.join(format!("icon-{}.img", instance_id));
            let icon_item = DownloadItem {
                url: url.to_string(),
                target: tmp_icon.clone(),
                sha1: None,
                size: None,
            };
            if Downloader::new(false, 1).download(&icon_item).await.is_ok() {
                let _ = store_of(&state).set_custom_icon(&instance_id, &tmp_icon);
            }
            let _ = std::fs::remove_file(&tmp_icon);
        }
    }

    Ok(InstalledPackResult { instance_id, summary })
}

pub(crate) async fn import_modrinth_pack(
    app: &tauri::AppHandle,
    state: &State<'_, AppState>,
    path: &std::path::Path,
    custom_name: Option<&str>,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
) -> Result<(String, String, Vec<String>), String> {
    let cfg = pomelo_core::config::load_config(&state.data_root);
    let index = pomelo_core::mrpack::read_index(path).map_err(|e| e.to_string())?;
    let pack_title = custom_name.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&index.name);
    let store = store_of(state);
    let mut inst = store
        .create(pack_title, &index.minecraft, &index.loader, "full")
        .map_err(|e| e.to_string())?;
    let _inst_guard = register_installing(state, &inst.id);
    inst.loader_version = index.loader_version.clone();
    store.save(&inst).map_err(|e| e.to_string())?;
    let res = if index.loader == "vanilla" {
        install_chain(app, &store, &inst, cfg.source != "official", cfg.concurrency, task_id, ctrl).await
    } else {
        materialize_loader(app, &state.data_root, &store, &mut inst, cfg.source != "official", cfg.concurrency, task_id, ctrl, &state.installer_active).await
    };
    if let Err(e) = res {
        let _ = store.delete_version(&inst.id);
        return Err(e);
    }
    let game = store.game_dir_for(&inst.id, &cfg);
    let override_files = pomelo_core::mrpack::extract_overrides_tracked(path, &game, false).map_err(|e| e.to_string())?;
    let overrides = override_files.len();
    let total = index.files.len();
    let mut managed_files = override_files;
    let mut items = Vec::with_capacity(total);
    for file in &index.files {
        let rel = pomelo_core::mrpack::safe_rel(&file.path).map_err(|e| e.to_string())?;
        managed_files.push(rel.to_string_lossy().replace('\\', "/"));
        let dest = game.join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        items.push(DownloadItem {
            url: file.url.clone(),
            target: dest,
            sha1: file.sha1.clone(),
            size: file.size,
        });
    }
    if !items.is_empty() {
        let ah = app.clone();
        let tid = task_id.map(str::to_string);
        let summary = Downloader::new(cfg.source != "official", cfg.concurrency.max(4))
            .download_all_controlled_with_progress(items, ctrl, move |cur, tot, bytes| {
                let _ = ah.emit("install-progress", InstallProgress {
                    task_id: tid.clone(),
                    phase: "download".into(),
                    current: cur,
                    total: tot,
                    bytes,
                    message: format!("整合包文件 {cur}/{tot}"),
                });
            })
            .await
            .map_err(|e| {
                let _ = store.delete_version(&inst.id);
                e.to_string()
            })?;
        if summary.failed > 0 {
            let _ = store.delete_version(&inst.id);
            return Err(format!("整合包「{}」有 {} 个文件下载失败，请检查网络或重试", pack_title, summary.failed));
        }
    }
    Ok((inst.id, format!("{}（覆盖 {} 个文件，下载 {} 个）", pack_title, overrides, total), managed_files))
}

pub(crate) async fn import_curse_pack(
    app: &tauri::AppHandle,
    state: &State<'_, AppState>,
    path: &std::path::Path,
    custom_name: Option<&str>,
    api_key_override: Option<&str>,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
) -> Result<(String, String, Vec<String>), String> {
    let cfg = pomelo_core::config::load_config(&state.data_root);
    let api_key = api_key_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.curseforge_key)
        .to_string();
    let pack = pomelo_core::packs::read_curse(path).map_err(|e| e.to_string())?;
    let pack_title = custom_name.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&pack.name);
    let store = store_of(state);
    let mut inst = store
        .create(pack_title, &pack.minecraft, &pack.loader, "full")
        .map_err(|e| e.to_string())?;
    let _inst_guard = register_installing(state, &inst.id);
    inst.loader_version = pack.loader_version.clone();
    store.save(&inst).map_err(|e| e.to_string())?;
    let res = if pack.loader == "vanilla" {
        install_chain(app, &store, &inst, cfg.source != "official", cfg.concurrency, task_id, ctrl).await
    } else {
        materialize_loader(app, &state.data_root, &store, &mut inst, cfg.source != "official", cfg.concurrency, task_id, ctrl, &state.installer_active).await
    };
    if let Err(e) = res {
        let _ = store.delete_version(&inst.id);
        return Err(e);
    }
    let game = store.game_dir_for(&inst.id, &cfg);
    let override_files = pomelo_core::packs::extract_prefixes_tracked(path, &game, &[&pack.overrides], false).map_err(|e| e.to_string())?;
    let overrides = override_files.len();
    let total = pack.files.len();
    let tid = task_id.map(str::to_string);
    let mut managed_files = override_files;

    let sem = Arc::new(tokio::sync::Semaphore::new(6));
    let mut join_set = tokio::task::JoinSet::new();
    for file in pack.files.iter().cloned() {
        let permit = sem.clone().acquire_owned().await.map_err(|e| e.to_string())?;
        let key = api_key.clone();
        let ctrl_c = ctrl.clone();
        join_set.spawn(async move {
            let _permit = permit;
            ctrl_c.wait_if_paused().await.map_err(|e| e.to_string())?;
            let (url, meta) = pomelo_core::curseforge::resolve_download(&key, file.project_id, file.file_id)
                .await
                .map_err(|e| e.to_string())?;
            let safe_name = validate_safe_file(&meta.file_name)?;
            let subdir = if safe_name.to_ascii_lowercase().ends_with(".zip") {
                match pomelo_core::curseforge::project_class_id(&key, file.project_id).await {
                    Some(12) => "resourcepacks",
                    Some(6552) => "shaderpacks",
                    _ => "mods",
                }
            } else {
                "mods"
            };
            Ok::<(String, String, pomelo_core::curseforge::CurseFile), String>((subdir.to_string(), url, meta))
        });
    }

    let mut items = Vec::with_capacity(total);
    let mut resolved = 0usize;
    while let Some(res) = join_set.join_next().await {
        if ctrl.is_cancelled() {
            join_set.abort_all();
            let _ = store.delete_version(&inst.id);
            return Err("已取消".into());
        }
        let (subdir, url, meta) = match res {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => {
                join_set.abort_all();
                let _ = store.delete_version(&inst.id);
                return Err(e);
            }
            Err(e) => {
                join_set.abort_all();
                let _ = store.delete_version(&inst.id);
                return Err(e.to_string());
            }
        };
        resolved += 1;
        let _ = app.emit("install-progress", InstallProgress {
            task_id: tid.clone(),
            phase: "resolve".into(),
            current: resolved,
            total,
            bytes: 0,
            message: format!("解析整合包清单 {resolved}/{total}"),
        });
        let safe_name = validate_safe_file(&meta.file_name)?;
        managed_files.push(format!("{subdir}/{safe_name}"));
        let dest = game.join(subdir).join(safe_name);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        items.push(DownloadItem {
            url,
            target: dest,
            sha1: meta.sha1,
            size: if meta.size > 0 { Some(meta.size) } else { None },
        });
    }

    if !items.is_empty() {
        let ah = app.clone();
        let tid_dl = tid.clone();
        let summary = Downloader::new(cfg.source != "official", cfg.concurrency.max(4))
            .download_all_controlled_with_progress(items, ctrl, move |cur, tot, bytes| {
                let _ = ah.emit("install-progress", InstallProgress {
                    task_id: tid_dl.clone(),
                    phase: "download".into(),
                    current: cur,
                    total: tot,
                    bytes,
                    message: format!("整合包文件 {cur}/{tot}"),
                });
            })
            .await
            .map_err(|e| {
                let _ = store.delete_version(&inst.id);
                e.to_string()
            })?;
        if summary.failed > 0 {
            let _ = store.delete_version(&inst.id);
            return Err(format!("整合包「{}」有 {} 个文件下载失败，请检查网络或重试", pack_title, summary.failed));
        }
    }
    Ok((inst.id, format!("{}（覆盖 {} 个文件，下载 {} 个文件）", pack_title, overrides, total), managed_files))
}

#[derive(Serialize)]
pub(crate) struct ModpackUpdateInfo {
    has_update: bool,
    source: String,
    pack_name: String,
    current_version: String,
    latest_version: String,
    latest_version_id: Option<String>,
    latest_curse_file_id: Option<i64>,
    published_at: String,
    mc_versions: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct ModpackUpdateResult {
    instance_id: String,
    removed_count: usize,
    updated_count: usize,
    new_version: String,
    summary: String,
}

#[tauri::command]
pub(crate) async fn check_modpack_update(state: State<'_, AppState>, id: String) -> Result<ModpackUpdateInfo, String> {
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    let inst = store.load(&id).map_err(|e| e.to_string())?;
    let mp = inst
        .modpack
        .clone()
        .ok_or_else(|| "该实例不是通过在线整合包安装，暂不支持在线检查更新".to_string())?;
    let current_ver = mp
        .version_number
        .clone()
        .or_else(|| mp.version_id.clone())
        .or_else(|| mp.curse_file_id.map(|f| f.to_string()))
        .unwrap_or_else(|| "未知".into());

    if mp.source == "curseforge" {
        let mod_id = mp.curse_mod_id.ok_or_else(|| "缺少 CurseForge 整合包 ID".to_string())?;
        let files = pomelo_core::curseforge::list_files(&cfg.curseforge_key, mod_id, None, None)
            .await
            .map_err(|e| e.to_string())?;
        let latest = files
            .into_iter()
            .next()
            .ok_or_else(|| "未查询到可用的整合包版本".to_string())?;
        let has_update = mp.curse_file_id.map(|cur| cur != latest.id).unwrap_or(true);
        Ok(ModpackUpdateInfo {
            has_update,
            source: "curseforge".into(),
            pack_name: if mp.pack_name.is_empty() { inst.name } else { mp.pack_name },
            current_version: current_ver,
            latest_version: latest.display_name,
            latest_version_id: None,
            latest_curse_file_id: Some(latest.id),
            published_at: latest.date.chars().take(10).collect(),
            mc_versions: latest.game_versions,
        })
    } else {
        let target = mp
            .slug
            .as_deref()
            .or(mp.project_id.as_deref())
            .ok_or_else(|| "缺少 Modrinth 整合包标识".to_string())?;
        let versions = pomelo_core::modrinth::list_versions(target, None, None)
            .await
            .map_err(|e| e.to_string())?;
        let latest = versions
            .into_iter()
            .next()
            .ok_or_else(|| "未查询到可用的整合包版本".to_string())?;
        let has_update = mp.version_id.as_deref() != Some(latest.id.as_str());
        Ok(ModpackUpdateInfo {
            has_update,
            source: "modrinth".into(),
            pack_name: if mp.pack_name.is_empty() { inst.name } else { mp.pack_name },
            current_version: current_ver,
            latest_version: latest.version_number,
            latest_version_id: Some(latest.id),
            latest_curse_file_id: None,
            published_at: latest.date_published.chars().take(10).collect(),
            mc_versions: latest.game_versions,
        })
    }
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn update_modpack(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    target_version_id: Option<String>,
    target_curse_file_id: Option<i64>,
    task_id: Option<String>,
) -> Result<ModpackUpdateResult, String> {
    if is_game_running(&state).is_some() {
        return Err("游戏正在运行，请先关闭游戏再更新整合包".into());
    }
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let cfg = cfg_of(&state);
    let store = store_of(&state);
    let mut inst = store.load(&id).map_err(|e| e.to_string())?;
    let old_mp = inst
        .modpack
        .clone()
        .ok_or_else(|| "该实例缺少整合包来源信息，无法差量更新".to_string())?;
    let cache_dir = state.data_root.join("cache").join("packs");
    let _ = std::fs::create_dir_all(&cache_dir);

    let (dl_item, mut new_mp) = if old_mp.source == "curseforge" {
        let mod_id = old_mp.curse_mod_id.ok_or_else(|| "缺少 CurseForge 整合包 ID".to_string())?;
        let file_id = match target_curse_file_id {
            Some(fid) if fid > 0 => fid,
            _ => {
                let files = pomelo_core::curseforge::list_files(&cfg.curseforge_key, mod_id, None, None)
                    .await
                    .map_err(|e| e.to_string())?;
                files.into_iter().next().ok_or_else(|| "未找到可更新版本".to_string())?.id
            }
        };
        let (url, meta) = pomelo_core::curseforge::resolve_download(&cfg.curseforge_key, mod_id, file_id)
            .await
            .map_err(|e| e.to_string())?;
        let safe_name = validate_safe_file(&meta.file_name)?;
        let item = DownloadItem {
            url,
            target: cache_dir.join(format!("upd-{}-{}-{}", mod_id, file_id, safe_name)),
            sha1: meta.sha1,
            size: if meta.size > 0 { Some(meta.size) } else { None },
        };
        let mut mp = old_mp.clone();
        mp.curse_file_id = Some(file_id);
        mp.version_number = Some(meta.display_name.clone());
        (item, mp)
    } else {
        let ver = if let Some(vid) = target_version_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            pomelo_core::modrinth::version_by_id(vid).await.map_err(|e| e.to_string())?
        } else {
            let key = old_mp
                .slug
                .as_deref()
                .or(old_mp.project_id.as_deref())
                .ok_or_else(|| "缺少 Modrinth 整合包标识".to_string())?;
            pomelo_core::modrinth::latest_version(key, None, None).await.map_err(|e| e.to_string())?
        };
        let file = ver.primary_file().ok_or_else(|| "该版本缺少整合包下载文件".to_string())?;
        let safe_name = validate_safe_file(&file.filename)?;
        let item = DownloadItem {
            url: file.url.clone(),
            target: cache_dir.join(format!("upd-{}-{}", ver.id, safe_name)),
            sha1: file.hashes.get("sha1").cloned(),
            size: Some(file.size),
        };
        let mut mp = old_mp.clone();
        mp.version_id = Some(ver.id.clone());
        mp.version_number = Some(ver.version_number.clone());
        (item, mp)
    };

    let pack_path = dl_item.target.clone();
    let ah = app.clone();
    let tid_cb = tid.clone();
    Downloader::new(cfg.source != "official", 4)
        .download_controlled_with_progress(&dl_item, &ctrl, move |bytes, total| {
            let tot = total.unwrap_or(0) as usize;
            let cur = if tot > 0 { (bytes as usize).min(tot) } else { 0 };
            let _ = ah.emit("install-progress", InstallProgress {
                task_id: tid_cb.clone(),
                phase: "download".into(),
                current: cur,
                total: tot,
                bytes,
                message: "正在下载新版整合包".into(),
            });
        })
        .await
        .map_err(|e| e.to_string())?;

    let game = store.game_dir_with_config(&inst, &cfg);
    let mut new_managed: Vec<String> = Vec::new();
    let mut items: Vec<DownloadItem> = Vec::new();
    let old_inst_snapshot = inst.clone();

    let update_res: Result<(), String> = async {
        let (pack_kind, new_mc, new_loader, new_loader_ver, curse_overrides) =
            match pomelo_core::packs::sniff(&pack_path).map_err(|e| e.to_string())? {
                pomelo_core::packs::PackKind::Mrpack => {
                    let index = pomelo_core::mrpack::read_index(&pack_path).map_err(|e| e.to_string())?;
                    for file in &index.files {
                        let rel = pomelo_core::mrpack::safe_rel(&file.path).map_err(|e| e.to_string())?;
                        new_managed.push(rel.to_string_lossy().replace('\\', "/"));
                        let dest = game.join(rel);
                        if let Some(parent) = dest.parent() {
                            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                        }
                        items.push(DownloadItem {
                            url: file.url.clone(),
                            target: dest,
                            sha1: file.sha1.clone(),
                            size: file.size,
                        });
                    }
                    (pomelo_core::packs::PackKind::Mrpack, index.minecraft, index.loader, index.loader_version, String::new())
                }
                pomelo_core::packs::PackKind::Curse => {
                    let pack = pomelo_core::packs::read_curse(&pack_path).map_err(|e| e.to_string())?;
                    let sem = Arc::new(tokio::sync::Semaphore::new(6));
                    let mut join_set = tokio::task::JoinSet::new();
                    for file in pack.files.iter().cloned() {
                        let permit = sem.clone().acquire_owned().await.map_err(|e| e.to_string())?;
                        let key = cfg.curseforge_key.clone();
                        let ctrl_c = ctrl.clone();
                        join_set.spawn(async move {
                            let _permit = permit;
                            ctrl_c.wait_if_paused().await.map_err(|e| e.to_string())?;
                            let (url, meta) = pomelo_core::curseforge::resolve_download(&key, file.project_id, file.file_id)
                                .await
                                .map_err(|e| e.to_string())?;
                            let safe_name = validate_safe_file(&meta.file_name)?;
                            let subdir = if safe_name.to_ascii_lowercase().ends_with(".zip") {
                                match pomelo_core::curseforge::project_class_id(&key, file.project_id).await {
                                    Some(12) => "resourcepacks",
                                    Some(6552) => "shaderpacks",
                                    _ => "mods",
                                }
                            } else {
                                "mods"
                            };
                            Ok::<(String, String, pomelo_core::curseforge::CurseFile), String>((subdir.to_string(), url, meta))
                        });
                    }
                    while let Some(res) = join_set.join_next().await {
                        if ctrl.is_cancelled() {
                            join_set.abort_all();
                            return Err("已取消".into());
                        }
                        let (subdir, url, meta) = match res {
                            Ok(Ok(v)) => v,
                            Ok(Err(e)) => {
                                join_set.abort_all();
                                return Err(e);
                            }
                            Err(e) => {
                                join_set.abort_all();
                                return Err(e.to_string());
                            }
                        };
                        let safe_name = validate_safe_file(&meta.file_name)?;
                        new_managed.push(format!("{subdir}/{safe_name}"));
                        let dest = game.join(subdir).join(safe_name);
                        if let Some(parent) = dest.parent() {
                            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                        }
                        items.push(DownloadItem {
                            url,
                            target: dest,
                            sha1: meta.sha1,
                            size: if meta.size > 0 { Some(meta.size) } else { None },
                        });
                    }
                    (pomelo_core::packs::PackKind::Curse, pack.minecraft, pack.loader, pack.loader_version, pack.overrides)
                }
                pomelo_core::packs::PackKind::MultiMc => {
                    return Err("暂不支持此格式在线差量更新".into());
                }
            };

        // 先下载全部新模组文件，全部成功后再变更加载器与覆写 overrides，避免失败留下半损坏实例
        if !items.is_empty() {
            let ah = app.clone();
            let tid_dl = tid.clone();
            let summary = Downloader::new(cfg.source != "official", cfg.concurrency.max(4))
                .download_all_controlled_with_progress(items, &ctrl, move |cur, tot, bytes| {
                    let _ = ah.emit("install-progress", InstallProgress {
                        task_id: tid_dl.clone(),
                        phase: "download".into(),
                        current: cur,
                        total: tot,
                        bytes,
                        message: format!("更新整合包文件 {cur}/{tot}"),
                    });
                })
                .await
                .map_err(|e| e.to_string())?;
            if summary.failed > 0 {
                return Err(format!("整合包更新有 {} 个文件下载失败，请稍后重试", summary.failed));
            }
        }

        // 若 MC 版本或加载器变更，同步重建版本核心与加载器（失败时回滚 pomelo.json）
        if inst.mc_version != new_mc || inst.loader != new_loader || inst.loader_version != new_loader_ver {
            inst.mc_version = new_mc;
            inst.loader = new_loader.clone();
            inst.loader_version = new_loader_ver;
            if new_loader == "vanilla" {
                inst.launch_version = None;
            }
            store.save(&inst).map_err(|e| e.to_string())?;
            let loader_res = if new_loader == "vanilla" {
                install_chain(&app, &store, &inst, cfg.source != "official", cfg.concurrency, tid.as_deref(), &ctrl).await
            } else {
                materialize_loader(&app, &state.data_root, &store, &mut inst, cfg.source != "official", cfg.concurrency, tid.as_deref(), &ctrl, &state.installer_active).await
            };
            if let Err(e) = loader_res {
                let _ = store.save(&old_inst_snapshot);
                return Err(e);
            }
        }

        // 最后一步解压新版 overrides（保护用户已有 options.txt / servers.dat / saves 不被覆写）
        let overrides = match pack_kind {
            pomelo_core::packs::PackKind::Mrpack => {
                pomelo_core::mrpack::extract_overrides_tracked(&pack_path, &game, true).map_err(|e| e.to_string())?
            }
            pomelo_core::packs::PackKind::Curse => {
                pomelo_core::packs::extract_prefixes_tracked(&pack_path, &game, &[&curse_overrides], true)
                    .map_err(|e| e.to_string())?
            }
            pomelo_core::packs::PackKind::MultiMc => Vec::new(),
        };
        new_managed.extend(overrides);
        Ok(())
    }
    .await;

    let _ = std::fs::remove_file(&pack_path);
    update_res?;

    // 仅移除旧托管清单中已淘汰且非受保护用户数据的文件（不删用户自装模组与存档）
    let removed_list = pomelo_core::instance::compute_modpack_removed_files(&old_mp.managed_files, &new_managed);
    let removed_count = pomelo_core::instance::remove_managed_files(&game, &removed_list);
    let updated_count = new_managed.len();
    new_mp.managed_files = new_managed;
    let new_ver_label = new_mp.version_number.clone().unwrap_or_else(|| "最新".into());
    inst.modpack = Some(new_mp);
    store.save(&inst).map_err(|e| e.to_string())?;

    Ok(ModpackUpdateResult {
        instance_id: inst.id,
        removed_count,
        updated_count,
        new_version: new_ver_label.clone(),
        summary: format!(
            "已更新至 {}（更新 {} 个托管文件，清理 {} 个旧文件，已保留个人存档与自装模组）",
            new_ver_label, updated_count, removed_count
        ),
    })
}

pub(crate) async fn import_multi_pack(
    app: &tauri::AppHandle,
    state: &State<'_, AppState>,
    path: &std::path::Path,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
) -> Result<String, String> {
    let cfg = pomelo_core::config::load_config(&state.data_root);
    let pack = pomelo_core::packs::read_multi(path).map_err(|e| e.to_string())?;
    let store = store_of(state);
    let mut inst = store
        .create(&pack.name, &pack.minecraft, &pack.loader, "full")
        .map_err(|e| e.to_string())?;
    let _inst_guard = register_installing(state, &inst.id);
    inst.loader_version = pack.loader_version.clone();
    store.save(&inst).map_err(|e| e.to_string())?;
    let res = if pack.loader == "vanilla" {
        install_chain(app, &store, &inst, cfg.source != "official", cfg.concurrency, task_id, ctrl).await
    } else {
        materialize_loader(app, &state.data_root, &store, &mut inst, cfg.source != "official", cfg.concurrency, task_id, ctrl, &state.installer_active).await
    };
    if let Err(e) = res {
        let _ = store.delete_version(&inst.id);
        return Err(e);
    }
    let game = store.game_dir_for(&inst.id, &cfg);
    let copied = pomelo_core::packs::extract_prefixes(path, &game, &[".minecraft", "minecraft", "overrides"])
        .map_err(|e| e.to_string())?;
    Ok(format!("{}（解出 {} 个文件）", pack.name, copied))
}
