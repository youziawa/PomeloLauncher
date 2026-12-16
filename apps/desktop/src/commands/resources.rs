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


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_modrinth_loaders_extracts_known_loaders_in_display_case() {
        let cats = vec![
            "optimization".to_string(),
            "fabric".to_string(),
            "neoforge".to_string(),
            "quilt".to_string(),
            "forge".to_string(),
        ];
        assert_eq!(
            format_modrinth_loaders(&cats),
            vec!["Fabric", "Forge", "NeoForge", "Quilt"]
        );
    }

    #[test]
    fn recent_release_versions_filters_snapshots_and_caps_at_four() {
        let versions = vec![
            "1.20.4".to_string(),
            "24w14a".to_string(),
            "1.21".to_string(),
            "1.21.1".to_string(),
            "1.21.2-rc1".to_string(),
            "1.21.3".to_string(),
            "1.21.4".to_string(),
            "1.21.5".to_string(),
            "1.21.6".to_string(),
        ];
        assert_eq!(
            recent_release_versions(&versions),
            vec!["1.21.6", "1.21.5", "1.21.4", "1.21.3"]
        );
    }
}
