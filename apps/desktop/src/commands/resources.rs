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
use crate::commands::installer::{install_chain, install_with_loader, materialize_loader};
use crate::commands::launch::game_running;

/* ---------------- 资源中心与模组管理 ---------------- */

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn install_mod(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    slug: String,
    category: String,
    version_id: Option<String>,
    task_id: Option<String>,
    skip_if_installed: Option<bool>,
) -> Result<String, String> {
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let store = store_of(&state);
    let inst = store.load(&instance_id).map_err(|e| e.to_string())?;
    let game_dir = store.game_dir_for(&inst.id, &cfg_of(&state));
    let skip_dup = skip_if_installed.unwrap_or(false) && category == "mod";
    if skip_dup {
        let local_mods = pomelo_core::content::list_mods(&game_dir);
        match pomelo_core::content::find_local_mod_match(&local_mods, &slug, None) {
            Some(pomelo_core::content::LocalModMatch::Enabled(f)) => return Ok(f),
            Some(pomelo_core::content::LocalModMatch::Disabled(f)) => {
                let _ = pomelo_core::content::set_mod_enabled(&game_dir, &f, true);
                return Ok(f);
            }
            None => {}
        }
    }
    let version = if let Some(id) = version_id.filter(|s| !s.trim().is_empty()) {
        pomelo_core::modrinth::version_by_id(id.trim()).await.map_err(|e| e.to_string())?
    } else {
        let gv_filter = if category == "mod" { Some(inst.mc_version.as_str()) } else { None };
        let loader_filter = if category == "mod" && inst.loader != "vanilla" {
            Some(inst.loader.as_str())
        } else {
            None
        };
        pomelo_core::modrinth::latest_version(&slug, gv_filter, loader_filter)
            .await
            .map_err(|e| e.to_string())?
    };
    let file = version.primary_file().ok_or_else(|| "该版本没有可下载文件".to_string())?;
    let safe_name = validate_safe_file(&file.filename)?;
    if skip_dup {
        if let Some(target_sha1) = file.hashes.get("sha1") {
            let local_mods = pomelo_core::content::list_mods(&game_dir);
            for m in local_mods {
                if let Ok(Some(h)) = pomelo_core::content::sha1_of_mod(&game_dir, &m.name) {
                    if &h == target_sha1 {
                        if !m.enabled {
                            let _ = pomelo_core::content::set_mod_enabled(&game_dir, &m.name, true);
                        }
                        return Ok(m.name);
                    }
                }
            }
        }
    }
    let subdir = match category.as_str() {
        "resourcepack" => "resourcepacks",
        "shader" => "shaderpacks",
        _ => "mods",
    };
    let target = game_dir.join(subdir).join(safe_name.clone());
    let item = DownloadItem {
        url: file.url.clone(),
        target,
        sha1: file.hashes.get("sha1").cloned(),
        size: Some(file.size),
    };
    let ah = app.clone();
    let tid_cb = tid.clone();
    let fname = safe_name.clone();
    Downloader::new(true, 4)
        .download_controlled_with_progress(&item, &ctrl, move |bytes, total| {
            let tot = total.unwrap_or(0) as usize;
            let cur = if tot > 0 { (bytes as usize).min(tot) } else { 0 };
            let _ = ah.emit("install-progress", InstallProgress {
                task_id: tid_cb.clone(),
                phase: "download".into(),
                current: cur,
                total: tot,
                bytes,
                message: fname.clone(),
            });
        })
        .await
        .map_err(|e| e.to_string())?;
    Ok(file.filename.clone())
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn install_curse_dep(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    mod_id: i64,
    slug: String,
    title: Option<String>,
    api_key: String,
    task_id: Option<String>,
) -> Result<String, String> {
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let store = store_of(&state);
    let inst = store.load(&instance_id).map_err(|e| e.to_string())?;
    let game_dir = store.game_dir_for(&inst.id, &cfg_of(&state));
    let local_mods = pomelo_core::content::list_mods(&game_dir);
    match pomelo_core::content::find_local_mod_match(&local_mods, &slug, title.as_deref()) {
        Some(pomelo_core::content::LocalModMatch::Enabled(f)) => return Ok(f),
        Some(pomelo_core::content::LocalModMatch::Disabled(f)) => {
            let _ = pomelo_core::content::set_mod_enabled(&game_dir, &f, true);
            return Ok(f);
        }
        None => {}
    }
    let loader_filter = if inst.loader != "vanilla" {
        Some(inst.loader.as_str())
    } else {
        None
    };
    let files = pomelo_core::curseforge::list_files(&api_key, mod_id, Some(&inst.mc_version), loader_filter)
        .await
        .map_err(|e| e.to_string())?;
    let chosen = files
        .into_iter()
        .next()
        .ok_or_else(|| format!("{} 没有兼容 {} 的 CurseForge 文件", title.as_deref().unwrap_or(&slug), inst.mc_version))?;
    let (url, meta) = pomelo_core::curseforge::resolve_download(&api_key, mod_id, chosen.id)
        .await
        .map_err(|e| e.to_string())?;
    let safe_name = validate_safe_file(&meta.file_name)?;
    let target = game_dir.join("mods").join(safe_name.clone());
    let item = DownloadItem {
        url,
        target,
        sha1: meta.sha1,
        size: if meta.size > 0 { Some(meta.size) } else { None },
    };
    let ah = app.clone();
    let tid_cb = tid.clone();
    let fname = safe_name.clone();
    Downloader::new(true, 4)
        .download_controlled_with_progress(&item, &ctrl, move |bytes, total| {
            let tot = total.unwrap_or(0) as usize;
            let cur = if tot > 0 { (bytes as usize).min(tot) } else { 0 };
            let _ = ah.emit("install-progress", InstallProgress {
                task_id: tid_cb.clone(),
                phase: "download".into(),
                current: cur,
                total: tot,
                bytes,
                message: fname.clone(),
            });
        })
        .await
        .map_err(|e| e.to_string())?;
    Ok(meta.file_name)
}

#[derive(Serialize)]
pub(crate) struct ModVersionInfo {
    id: String,
    version_number: String,
    version_type: String,
    date: String,
    game_versions: Vec<String>,
    loaders: Vec<String>,
    filename: String,
}

#[tauri::command]
pub(crate) async fn list_mod_versions(
    slug: String,
    game_version: Option<String>,
    loader: Option<String>,
) -> Result<Vec<ModVersionInfo>, String> {
    let list = pomelo_core::modrinth::list_versions(
        slug.trim(),
        game_version.as_deref(),
        loader.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(list
        .into_iter()
        .map(|v| {
            let filename = v.primary_file().map(|f| f.filename.clone()).unwrap_or_default();
            ModVersionInfo {
                id: v.id,
                version_number: v.version_number,
                version_type: if v.version_type.is_empty() { "release".into() } else { v.version_type },
                date: v.date_published.chars().take(10).collect(),
                game_versions: v.game_versions,
                loaders: v.loaders,
                filename,
            }
        })
        .collect())
}

#[derive(Serialize)]
pub(crate) struct CurseHit {
    id: i64,
    slug: String,
    name: String,
    zh_name: Option<String>,
    summary: String,
    downloads: i64,
    icon_url: String,
    category: String,
    game_versions: Vec<String>,
    loaders: Vec<String>,
}

pub(crate) fn format_modrinth_loaders(categories: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for (raw, label) in [
        ("fabric", "Fabric"),
        ("forge", "Forge"),
        ("neoforge", "NeoForge"),
        ("quilt", "Quilt"),
    ] {
        if categories.iter().any(|c| c.eq_ignore_ascii_case(raw)) {
            out.push(label.to_string());
        }
    }
    out
}

pub(crate) fn recent_release_versions(versions: &[String]) -> Vec<String> {
    let mut releases: Vec<String> = versions
        .iter()
        .filter(|v| v.chars().next().is_some_and(|c| c.is_ascii_digit()) && !v.contains('-'))
        .cloned()
        .collect();
    if releases.is_empty() {
        releases = versions.iter().cloned().collect();
    }
    releases.reverse();
    releases.truncate(4);
    releases
}

#[tauri::command]
pub(crate) async fn search_modrinth(
    query: String,
    category: String,
    game_version: Option<String>,
    loader: Option<String>,
    tag: Option<String>,
    sort: Option<String>,
) -> Result<Vec<CurseHit>, String> {
    if category == "world" {
        return Ok(Vec::new());
    }
    let kind = match category.as_str() {
        "mod" | "resourcepack" | "shader" | "modpack" => Some(category.as_str()),
        _ => None,
    };
    let loader_filter = if matches!(category.as_str(), "" | "all" | "mod" | "modpack") {
        loader.as_deref()
    } else {
        None
    };
    let translated = pomelo_core::i18n_mods::translate_query(&query);
    let list = pomelo_core::modrinth::search_projects_filtered(&pomelo_core::modrinth::ModrinthSearchParams {
        query: &translated,
        project_type: kind,
        game_version: game_version.as_deref(),
        loader: loader_filter,
        category_tag: tag.as_deref(),
        sort: sort.as_deref(),
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(list
        .into_iter()
        .map(|p| {
            let zh_name = pomelo_core::i18n_mods::zh_name_for(&p.slug, &p.title).map(str::to_string);
            let loaders = format_modrinth_loaders(&p.categories);
            let game_versions = recent_release_versions(&p.versions);
            CurseHit {
                id: 0,
                slug: p.slug,
                name: p.title,
                zh_name,
                summary: p.description,
                downloads: p.downloads,
                icon_url: p.icon_url,
                category: match p.project_type.as_str() {
                    "resourcepack" => "resourcepack".into(),
                    "shader" => "shader".into(),
                    "modpack" => "modpack".into(),
                    _ => "mod".into(),
                },
                game_versions,
                loaders,
            }
        })
        .collect())
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn search_curseforge(
    api_key: String,
    query: String,
    category: String,
    game_version: Option<String>,
    loader: Option<String>,
    tag: Option<String>,
    sort: Option<String>,
) -> Result<Vec<CurseHit>, String> {
    let translated = pomelo_core::i18n_mods::translate_query(&query);
    let list = pomelo_core::curseforge::search_filtered(
        &api_key,
        &pomelo_core::curseforge::CurseSearchParams {
            query: &translated,
            category: &category,
            game_version: game_version.as_deref(),
            loader: loader.as_deref(),
            category_tag: tag.as_deref(),
            sort: sort.as_deref(),
        },
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(list
        .into_iter()
        .map(|p| {
            let zh_name = pomelo_core::i18n_mods::zh_name_for(&p.slug, &p.name).map(str::to_string);
            CurseHit {
                id: p.id,
                slug: p.slug,
                name: p.name,
                zh_name,
                summary: p.summary,
                downloads: p.downloads,
                icon_url: p.icon_url,
                category: p.category,
                game_versions: p.game_versions,
                loaders: p.loaders,
            }
        })
        .collect())
}

#[tauri::command]
pub(crate) async fn list_curse_files(
    api_key: String,
    mod_id: i64,
    game_version: Option<String>,
    loader: Option<String>,
) -> Result<Vec<ModVersionInfo>, String> {
    let list = pomelo_core::curseforge::list_files(
        &api_key,
        mod_id,
        game_version.as_deref(),
        loader.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(list
        .into_iter()
        .map(|f| ModVersionInfo {
            id: f.id.to_string(),
            version_number: f.display_name,
            version_type: f.release_type,
            date: f.date,
            game_versions: f.game_versions,
            loaders: f.loaders,
            filename: f.file_name,
        })
        .collect())
}

#[tauri::command]
pub(crate) async fn install_curse_file(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    mod_id: i64,
    file_id: i64,
    category: String,
    api_key: String,
    task_id: Option<String>,
) -> Result<String, String> {
    if category == "modpack" || category == "world" {
        return Err("整合包和世界还不能直接装进实例目录".into());
    }
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let (url, file) = pomelo_core::curseforge::resolve_download(&api_key, mod_id, file_id)
        .await
        .map_err(|e| e.to_string())?;
    let safe_name = validate_safe_file(&file.file_name)?;
    let store = store_of(&state);
    let inst = store.load(&instance_id).map_err(|e| e.to_string())?;
    let subdir = match category.as_str() {
        "resourcepack" => "resourcepacks",
        "shader" => "shaderpacks",
        _ => "mods",
    };
    let target = store.game_dir_for(&inst.id, &cfg_of(&state)).join(subdir).join(safe_name.clone());
    let item = DownloadItem {
        url,
        target,
        sha1: file.sha1,
        size: if file.size > 0 { Some(file.size) } else { None },
    };
    let ah = app.clone();
    let tid_cb = tid.clone();
    let fname = safe_name.clone();
    Downloader::new(true, 4)
        .download_controlled_with_progress(&item, &ctrl, move |bytes, total| {
            let tot = total.unwrap_or(0) as usize;
            let cur = if tot > 0 { (bytes as usize).min(tot) } else { 0 };
            let _ = ah.emit("install-progress", InstallProgress {
                task_id: tid_cb.clone(),
                phase: "download".into(),
                current: cur,
                total: tot,
                bytes,
                message: fname.clone(),
            });
        })
        .await
        .map_err(|e| e.to_string())?;
    Ok(file.file_name)
}

#[derive(Serialize)]
pub(crate) struct ModUpdateInfo {
    name: String,
    source: String,
    latest_version_id: String,
    latest_version_number: String,
    filename: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    curse_mod_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    curse_file_id: Option<i64>,
}

#[tauri::command]
pub(crate) async fn check_mod_updates(state: State<'_, AppState>, id: String) -> Result<Vec<ModUpdateInfo>, String> {
    let store = store_of(&state);
    let inst = store.load(&id).map_err(|e| e.to_string())?;
    let cfg = cfg_of(&state);
    let game_dir = store.game_dir_for(&inst.id, &cfg);
    let mods = pomelo_core::content::list_mods(&game_dir);
    if mods.is_empty() {
        return Ok(Vec::new());
    }

    // 1. 批量计算 SHA-1（用于 Modrinth）
    let game_dir_sha = game_dir.clone();
    let mod_names: Vec<String> = mods.iter().map(|m| m.name.clone()).collect();
    let (hash_to_name, hashes) = tokio::task::spawn_blocking(move || {
        let mut map = std::collections::HashMap::new();
        let mut list = Vec::new();
        for name in mod_names {
            if let Ok(Some(h)) = pomelo_core::content::sha1_of_mod(&game_dir_sha, &name) {
                map.insert(h.clone(), name);
                list.push(h);
            }
        }
        (map, list)
    })
    .await
    .map_err(|e| format!("计算模组哈希失败：{e}"))?;

    let mut out = Vec::new();
    let mut matched_names = std::collections::HashSet::new();

    if !hashes.is_empty() {
        if let Ok(updates) = pomelo_core::modrinth::check_updates(&hashes, &inst.mc_version, Some(&inst.loader)).await {
            for (hash, ver) in updates {
                let Some(old_name) = hash_to_name.get(&hash) else { continue };
                matched_names.insert(old_name.clone());
                let Some(file) = ver.primary_file() else { continue };
                let remote_sha1 = file.hashes.get("sha1").map(String::as_str).unwrap_or("");
                if !remote_sha1.is_empty() && remote_sha1 != hash {
                    out.push(ModUpdateInfo {
                        name: old_name.clone(),
                        source: "modrinth".into(),
                        latest_version_id: ver.id.clone(),
                        latest_version_number: ver.version_number.clone(),
                        filename: file.filename.clone(),
                        curse_mod_id: None,
                        curse_file_id: None,
                    });
                }
            }
        }
    }

    // 2. 对未在 Modrinth 命中的模组计算 CurseForge MurmurHash2 指纹并查 `/v1/fingerprints/432`
    let unmatched: Vec<String> = mods
        .iter()
        .map(|m| m.name.clone())
        .filter(|n| !matched_names.contains(n))
        .collect();
    if !unmatched.is_empty() {
        let game_dir_fp = game_dir.clone();
        let (fp_to_name, fps) = tokio::task::spawn_blocking(move || {
            let mut map = std::collections::HashMap::new();
            let mut list = Vec::new();
            for name in unmatched {
                if let Ok(Some(fp)) = pomelo_core::content::murmur2_of_mod(&game_dir_fp, &name) {
                    map.insert(fp, name);
                    list.push(fp);
                }
            }
            (map, list)
        })
        .await
        .map_err(|e| format!("计算 CurseForge 指纹失败：{e}"))?;

        if !fps.is_empty() {
            if let Ok(matches) = pomelo_core::curseforge::match_fingerprints(&cfg.curseforge_key, &fps).await {
                let api_key = cfg.curseforge_key.clone();
                let mc_ver = inst.mc_version.clone();
                let loader = inst.loader.clone();
                let mut join_set = tokio::task::JoinSet::new();
                for (fp, m) in matches {
                    let Some(old_name) = fp_to_name.get(&fp).cloned() else { continue };
                    let key = api_key.clone();
                    let mv = mc_ver.clone();
                    let ld = loader.clone();
                    join_set.spawn(async move {
                        let latest = pomelo_core::curseforge::find_latest_compatible_file(
                            &key,
                            m.mod_id,
                            &mv,
                            &ld,
                            m.file_id,
                            &m.latest_files,
                        )
                        .await;
                        (old_name, m.mod_id, latest)
                    });
                }
                while let Some(joined) = join_set.join_next().await {
                    let Ok((old_name, mod_id, latest_opt)) = joined else { continue };
                    let Some(latest) = latest_opt else { continue };
                    let ver_label = if latest.display_name.is_empty() {
                        latest.file_name.clone()
                    } else {
                        latest.display_name.clone()
                    };
                    out.push(ModUpdateInfo {
                        name: old_name,
                        source: "curseforge".into(),
                        latest_version_id: latest.id.to_string(),
                        latest_version_number: ver_label,
                        filename: latest.file_name,
                        curse_mod_id: Some(mod_id),
                        curse_file_id: Some(latest.id),
                    });
                }
            }
        }
    }

    Ok(out)
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn update_instance_mod(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    old_name: String,
    version_id: String,
    source: Option<String>,
    curse_mod_id: Option<i64>,
    curse_file_id: Option<i64>,
    task_id: Option<String>,
) -> Result<String, String> {
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let store = store_of(&state);
    let inst = store.load(&id).map_err(|e| e.to_string())?;
    let cfg = cfg_of(&state);
    let game_dir = store.game_dir_for(&inst.id, &cfg);
    let was_enabled = pomelo_core::content::list_mods(&game_dir)
        .into_iter()
        .find(|m| m.name == old_name)
        .map(|m| m.enabled)
        .unwrap_or(true);

    let (dl_url, safe_name, sha1, size) = if source.as_deref() == Some("curseforge") {
        let mod_id = curse_mod_id.ok_or_else(|| "缺少 CurseForge 模组 ID".to_string())?;
        let file_id = curse_file_id
            .or_else(|| version_id.parse::<i64>().ok())
            .ok_or_else(|| "缺少 CurseForge 文件 ID".to_string())?;
        let (url, file) = pomelo_core::curseforge::resolve_download(&cfg.curseforge_key, mod_id, file_id)
            .await
            .map_err(|e| e.to_string())?;
        let safe = validate_safe_file(&file.file_name)?;
        (url, safe, file.sha1, if file.size > 0 { Some(file.size) } else { None })
    } else {
        let ver = pomelo_core::modrinth::version_by_id(&version_id).await.map_err(|e| e.to_string())?;
        let file = ver.primary_file().ok_or_else(|| "新版没有可下载文件".to_string())?;
        let safe = validate_safe_file(&file.filename)?;
        (file.url.clone(), safe, file.hashes.get("sha1").cloned(), Some(file.size))
    };

    let target = game_dir.join("mods").join(if was_enabled {
        safe_name.clone()
    } else {
        format!("{safe_name}.disabled")
    });
    let item = DownloadItem {
        url: dl_url,
        target,
        sha1,
        size,
    };
    let ah = app.clone();
    let tid_cb = tid.clone();
    let fname = safe_name.clone();
    Downloader::new(cfg.source != "official", cfg.concurrency.max(4))
        .download_controlled_with_progress(&item, &ctrl, move |bytes, total| {
            let tot = total.unwrap_or(0) as usize;
            let cur = if tot > 0 { (bytes as usize).min(tot) } else { 0 };
            let _ = ah.emit("install-progress", InstallProgress {
                task_id: tid_cb.clone(),
                phase: "download".into(),
                current: cur,
                total: tot,
                bytes,
                message: fname.clone(),
            });
        })
        .await
        .map_err(|e| e.to_string())?;
    if safe_name != old_name {
        let _ = pomelo_core::content::delete_mod(&game_dir, &old_name);
    }
    Ok(safe_name)
}

#[tauri::command]
pub(crate) fn install_dropped_content(
    state: State<AppState>,
    id: String,
    category: String,
    file_name: String,
    bytes: Vec<u8>,
) -> Result<String, String> {
    let game_dir = store_of(&state).game_dir_for(&id, &cfg_of(&state));
    pomelo_core::content::install_dropped_bytes(&game_dir, &category, &file_name, &bytes)
        .map_err(|e| e.to_string())
}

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
pub(crate) fn pick_and_install_mods(app: tauri::AppHandle, state: State<AppState>, id: String) -> Result<usize, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .set_title("选择本地模组 (.jar)")
        .add_filter("Minecraft 模组", &["jar"])
        .blocking_pick_files();
    let Some(files) = picked else { return Err("已取消".into()) };
    let paths: Vec<PathBuf> = files.into_iter().filter_map(|f| f.into_path().ok()).collect();
    let game_dir = store_of(&state).game_dir_for(&id, &cfg_of(&state));
    pomelo_core::content::install_local_mods(&game_dir, &paths).map_err(|e| e.to_string())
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
    if game_running(state.clone()).is_some() {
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


#[derive(Serialize)]
pub(crate) struct DepInfo {
    slug: String,
    title: String,
    project_id: String,
    curse_id: Option<i64>,
    installed: bool,
    installed_file: Option<String>,
    disabled_file: Option<String>,
}

#[tauri::command]
pub(crate) async fn list_mod_deps(
    state: State<'_, AppState>,
    version_id: String,
    instance_id: Option<String>,
    source: Option<String>,
    curse_mod_id: Option<i64>,
    api_key: Option<String>,
) -> Result<Vec<DepInfo>, String> {
    let game_dir = instance_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|id| {
            let store = store_of(&state);
            let cfg = cfg_of(&state);
            store.load(id).ok().map(|inst| store.game_dir_with_config(&inst, &cfg))
        });
    let local_mods = game_dir
        .as_ref()
        .map(|gd| pomelo_core::content::list_mods(gd))
        .unwrap_or_default();

    if source.as_deref() == Some("curseforge") {
        let Some(mod_id) = curse_mod_id else {
            return Ok(Vec::new());
        };
        let Ok(file_id) = version_id.trim().parse::<i64>() else {
            return Ok(Vec::new());
        };
        let projects = pomelo_core::curseforge::required_projects(api_key.as_deref().unwrap_or(""), mod_id, file_id)
            .await
            .map_err(|e| e.to_string())?;
        return Ok(projects
            .into_iter()
            .map(|p| {
                let m = pomelo_core::content::find_local_mod_match(&local_mods, &p.slug, Some(&p.name));
                let (installed, installed_file, disabled_file) = match m {
                    Some(pomelo_core::content::LocalModMatch::Enabled(f)) => (true, Some(f), None),
                    Some(pomelo_core::content::LocalModMatch::Disabled(f)) => (false, None, Some(f)),
                    None => (false, None, None),
                };
                DepInfo {
                    slug: p.slug,
                    title: p.name,
                    project_id: p.id.to_string(),
                    curse_id: Some(p.id),
                    installed,
                    installed_file,
                    disabled_file,
                }
            })
            .collect());
    }

    let list = pomelo_core::modrinth::required_projects(version_id.trim())
        .await
        .map_err(|e| e.to_string())?;

    let mut by_project: HashMap<String, (String, bool)> = HashMap::new();
    if let Some(gd) = &game_dir {
        if !list.is_empty() && !local_mods.is_empty() {
            let mut hash_to_mod: HashMap<String, (String, bool)> = HashMap::new();
            let mut hashes = Vec::new();
            for m in &local_mods {
                if let Ok(Some(h)) = pomelo_core::content::sha1_of_mod(gd, &m.name) {
                    hash_to_mod.insert(h.clone(), (m.name.clone(), m.enabled));
                    hashes.push(h);
                }
            }
            if !hashes.is_empty() {
                if let Ok(found) = pomelo_core::modrinth::lookup_hashes(&hashes).await {
                    for (hash, ver) in found {
                        if let Some((fname, enabled)) = hash_to_mod.get(&hash) {
                            let entry = by_project
                                .entry(ver.project_id)
                                .or_insert_with(|| (fname.clone(), *enabled));
                            if !entry.1 && *enabled {
                                *entry = (fname.clone(), true);
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(list
        .into_iter()
        .map(|d| {
            let (installed, installed_file, disabled_file) = if let Some((fname, enabled)) = by_project.get(&d.project_id) {
                if *enabled {
                    (true, Some(fname.clone()), None)
                } else {
                    (false, None, Some(fname.clone()))
                }
            } else {
                match pomelo_core::content::find_local_mod_match(&local_mods, &d.slug, Some(&d.title)) {
                    Some(pomelo_core::content::LocalModMatch::Enabled(f)) => (true, Some(f), None),
                    Some(pomelo_core::content::LocalModMatch::Disabled(f)) => (false, None, Some(f)),
                    None => (false, None, None),
                }
            };
            DepInfo {
                slug: d.slug,
                title: d.title,
                project_id: d.project_id,
                curse_id: None,
                installed,
                installed_file,
                disabled_file,
            }
        })
        .collect())
}

