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

pub(crate) async fn load_vanilla_json_for(
    store: &InstanceStore,
    mc_version: &str,
    mirror: bool,
) -> Result<pomelo_core::meta::VersionJson, String> {
    let local = store.versions_dir().join(mc_version).join(format!("{mc_version}.json"));
    if local.is_file() {
        if let Ok(raw) = std::fs::read_to_string(&local) {
            if let Ok(vj) = serde_json::from_str::<pomelo_core::meta::VersionJson>(&raw) {
                return Ok(vj);
            }
        }
    }
    let manifest_url = if mirror {
        pomelo_core::meta::BMCLAPI_MANIFEST
    } else {
        pomelo_core::meta::OFFICIAL_MANIFEST
    };
    pomelo_core::meta::fetch_version_from_manifest(mc_version, manifest_url)
        .await
        .map_err(|e| e.to_string())
}

pub(crate) async fn materialize_loader(
    app: &tauri::AppHandle,
    launcher_root: &std::path::Path,
    store: &InstanceStore,
    inst: &mut Instance,
    mirror: bool,
    concurrency: usize,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    installer_active: &Arc<AtomicUsize>,
) -> Result<(), String> {
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    let loader = inst.loader.clone();
    let want = inst.loader_version.clone().filter(|s| !s.is_empty());
    if loader == "forge" || loader == "neoforge" {
        store.save(inst).map_err(|e| e.to_string())?;
        install_with_loader(
            app,
            launcher_root,
            store,
            &inst.id,
            mirror,
            concurrency,
            task_id,
            ctrl,
            installer_active,
        )
        .await?;
        *inst = store.load(&inst.id).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let dir = store.versions_dir().join(&inst.id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if loader == "fabric" || loader == "quilt" {
        let base = if loader == "quilt" {
            pomelo_core::loaders::QUILT_META
        } else {
            pomelo_core::loaders::FABRIC_META
        };
        let (profile_id, profile) = pomelo_core::loaders::meta_profile(base, &inst.mc_version, want.as_deref())
            .await
            .map_err(|e| e.to_string())?;
        let marker = if loader == "quilt" {
            "org.quiltmc:quilt-loader:"
        } else {
            "net.fabricmc:fabric-loader:"
        };
        let resolved_loader_ver = profile
            .libraries
            .iter()
            .find_map(|l| {
                if l.name.starts_with(marker) {
                    Some(l.name.rsplit(':').next().unwrap_or("").to_string())
                } else {
                    None
                }
            })
            .or_else(|| want);
        inst.loader_version = resolved_loader_ver.clone();
        let vanilla = load_vanilla_json_for(store, &inst.mc_version, mirror).await?;
        let standalone = pomelo_core::meta::merge_chain_to_standalone(
            &inst.id,
            &inst.mc_version,
            &loader,
            resolved_loader_ver.as_deref(),
            &[profile, vanilla],
        )
        .map_err(|e| e.to_string())?;
        std::fs::write(
            dir.join(format!("{}.json", inst.id)),
            serde_json::to_vec_pretty(&standalone).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let _ = profile_id;
        inst.launch_version = Some(inst.id.clone());
        store.save(inst).map_err(|e| e.to_string())?;
        install_chain(app, store, inst, mirror, concurrency, task_id, ctrl).await?;
        *inst = store.load(&inst.id).map_err(|e| e.to_string())?;
        return Ok(());
    }
    if loader == "vanilla" {
        let vanilla = load_vanilla_json_for(store, &inst.mc_version, mirror).await?;
        let standalone = pomelo_core::meta::merge_chain_to_standalone(
            &inst.id,
            &inst.mc_version,
            "vanilla",
            None,
            &[vanilla],
        )
        .map_err(|e| e.to_string())?;
        std::fs::write(
            dir.join(format!("{}.json", inst.id)),
            serde_json::to_vec_pretty(&standalone).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        inst.launch_version = Some(inst.id.clone());
        store.save(inst).map_err(|e| e.to_string())?;
    }
    install_chain(app, store, inst, mirror, concurrency, task_id, ctrl).await?;
    *inst = store.load(&inst.id).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn change_instance_loader(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    loader: String,
    loader_version: Option<String>,
    with_api: Option<bool>,
    task_id: Option<String>,
) -> Result<InstanceView, String> {
    let (task_id, ctrl, _guard) = register_task(&state, task_id);
    let cfg = pomelo_core::config::load_config(&state.data_root);
    let store = store_of(&state);
    let mut inst = store.load(&id).map_err(|e| e.to_string())?;
    let next_loader = loader.trim().to_ascii_lowercase();
    if !matches!(next_loader.as_str(), "vanilla" | "fabric" | "quilt" | "forge" | "neoforge") {
        return Err(format!("不支持的加载器：{loader}"));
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

pub(crate) async fn install_slug(
    store: &InstanceStore,
    cfg: &AppConfig,
    inst: &Instance,
    slug: &str,
    loader: &str,
    ctrl: &DownloadControl,
) -> Result<(), String> {
    let game_dir = store.game_dir_for(&inst.id, cfg);
    let local_mods = pomelo_core::content::list_mods(&game_dir);
    match pomelo_core::content::find_local_mod_match(&local_mods, slug, None) {
        Some(pomelo_core::content::LocalModMatch::Enabled(_)) => return Ok(()),
        Some(pomelo_core::content::LocalModMatch::Disabled(file)) => {
            let _ = pomelo_core::content::set_mod_enabled(&game_dir, &file, true);
            return Ok(());
        }
        None => {}
    }
    let version = pomelo_core::modrinth::latest_version(slug, Some(&inst.mc_version), Some(loader))
        .await
        .map_err(|e| e.to_string())?;
    let file = version.primary_file().ok_or_else(|| format!("{slug} 没有可下载文件"))?;
    let safe_name = validate_safe_file(&file.filename)?;
    let target = game_dir.join("mods").join(safe_name);
    let item = DownloadItem {
        url: file.url.clone(),
        target,
        sha1: file.hashes.get("sha1").cloned(),
        size: Some(file.size),
    };
    Downloader::new(true, 4).download_controlled(&item, ctrl).await.map_err(|e| e.to_string())?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]

#[tauri::command]
pub(crate) async fn list_versions(kind: Option<String>, limit: Option<usize>) -> Result<Vec<VersionInfo>, String> {
    let manifest = pomelo_core::meta::fetch_manifest_fallback(&[
        pomelo_core::meta::BMCLAPI_MANIFEST,
        pomelo_core::meta::OFFICIAL_MANIFEST,
    ])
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

/* ---------------- 安装 ---------------- */

pub(crate) async fn install_chain(
    app: &tauri::AppHandle,
    store: &InstanceStore,
    inst: &Instance,
    mirror: bool,
    concurrency: usize,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
) -> Result<(), String> {
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    let manifest_url = if mirror {
        pomelo_core::meta::BMCLAPI_MANIFEST
    } else {
        pomelo_core::meta::OFFICIAL_MANIFEST
    };
    let launch_id = pomelo_core::instance::launch_id(inst);
    let tid = task_id.map(str::to_string);
    let _ = app.emit(
        "install-progress",
        InstallProgress {
            task_id: tid.clone(),
            phase: "resolve".into(),
            current: 0,
            total: 0,
            bytes: 0,
            message: format!("解析版本 {}", launch_id),
        },
    );
    let chain = pomelo_core::meta::load_version_chain(&store.versions_dir(), &launch_id, manifest_url)
        .await
        .map_err(|e| e.to_string())?;
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    let resolved = pomelo_core::meta::resolve_chain(&chain).map_err(|e| e.to_string())?;
    let env = pomelo_core::meta::Env::current();

    let mut items: Vec<DownloadItem> = Vec::new();
    if let Some(art) = resolved.downloads.as_ref().and_then(|d| d.client.as_ref()) {
        items.push(DownloadItem {
            url: art.url.clone(),
            target: store.versions_dir().join(&resolved.jar_id).join(format!("{}.jar", resolved.jar_id)),
            sha1: art.sha1.clone(),
            size: art.size,
        });
    }
    for lib in pomelo_core::meta::classpath_libraries(&resolved, &env) {
        let Some(art) = pomelo_core::meta::artifact_of(lib) else { continue };
        if art.url.trim().is_empty() {
            continue;
        }
        let Some(rel) = art.path.clone().or_else(|| pomelo_core::meta::library_path(&lib.name)) else { continue };
        items.push(DownloadItem {
            url: art.url.clone(),
            target: store.libraries_dir().join(rel),
            sha1: art.sha1.clone(),
            size: art.size,
        });
    }
    let natives = pomelo_core::meta::native_artifacts(&resolved, &env);
    for (_, art, _) in &natives {
        if art.url.trim().is_empty() {
            continue;
        }
        if let Some(rel) = art.path.clone() {
            items.push(DownloadItem {
                url: art.url.clone(),
                target: store.libraries_dir().join(rel),
                sha1: art.sha1.clone(),
                size: art.size,
            });
        }
    }
    if let Some(index) = &resolved.asset_index {
        if let Some(url) = &index.url {
            items.push(DownloadItem {
                url: url.clone(),
                target: store.assets_dir().join("indexes").join(format!("{}.json", index.id)),
                sha1: index.sha1.clone(),
                size: index.size,
            });
            let client = pomelo_core::http_client(
                reqwest::Client::builder()
                    .user_agent("PomeloLauncher/0.1")
                    .timeout(Duration::from_secs(30)),
            )
            .build()
            .map_err(|e| e.to_string())?;
            let urls: Vec<String> = if mirror {
                vec![pomelo_downloader::mirror_url(url), url.clone()]
            } else {
                vec![url.clone()]
            };
            let mut index_json: Option<pomelo_core::meta::AssetIndex> = None;
            let mut last_err = String::new();
            for u in urls {
                match client.get(&u).send().await {
                    Ok(resp) => match resp.json::<pomelo_core::meta::AssetIndex>().await {
                        Ok(v) => {
                            index_json = Some(v);
                            break;
                        }
                        Err(e) => last_err = e.to_string(),
                    },
                    Err(e) => last_err = e.to_string(),
                }
            }
            let index_json = index_json.ok_or(last_err)?;
            for obj in index_json.objects.values() {
                let prefix = &obj.hash[0..2];
                items.push(DownloadItem {
                    url: format!("{}/{}/{}", pomelo_core::meta::ASSET_BASE, prefix, obj.hash),
                    target: store.assets_dir().join("objects").join(prefix).join(&obj.hash),
                    sha1: Some(obj.hash.clone()),
                    size: Some(obj.size),
                });
            }
        }
    }

    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    let total = items.len();
    let _ = app.emit(
        "install-progress",
        InstallProgress {
            task_id: tid.clone(),
            phase: "download".into(),
            current: 0,
            total,
            bytes: 0,
            message: format!("下载 {} 个文件", total),
        },
    );
    let ah = app.clone();
    let last_emit = Arc::new(Mutex::new(Instant::now() - Duration::from_secs(1)));
    let tid_cb = tid.clone();
    let summary = Downloader::new(mirror, concurrency.clamp(1, 64))
        .download_all_controlled_with_progress(items, ctrl, move |cur, total, bytes| {
            let should_emit = cur == total
                || last_emit
                    .lock()
                    .map(|mut t| {
                        if t.elapsed() >= Duration::from_millis(120) {
                            *t = Instant::now();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
            if should_emit {
                let _ = ah.emit(
                    "install-progress",
                    InstallProgress {
                        task_id: tid_cb.clone(),
                        phase: "download".into(),
                        current: cur,
                        total,
                        bytes,
                        message: format!("下载中 {}/{} · {} MB", cur, total, bytes / 1_048_576),
                    },
                );
            }
        })
        .await
        .map_err(|e| e.to_string())?;

    for (_, art, excludes) in natives {
        if let Some(rel) = art.path.clone() {
            let jar = store.libraries_dir().join(rel);
            let _ = extract_natives(&jar, &store.natives_dir(&resolved.id), &excludes);
        }
    }

    let mut done = store.load(&inst.id).map_err(|e| e.to_string())?;
    done.installed = is_installed(store, &done);
    store.save(&done).map_err(|e| e.to_string())?;
    let _ = app.emit(
        "install-progress",
        InstallProgress {
            task_id: tid,
            phase: "done".into(),
            current: summary.downloaded + summary.skipped,
            total: summary.total,
            bytes: 0,
            message: format!("完成：新增 {}，跳过 {}，失败 {}", summary.downloaded, summary.skipped, summary.failed),
        },
    );
    if summary.failed > 0 {
        return Err(format!("{} 个文件下载失败，可重试", summary.failed));
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn install_instance(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    mirror: bool,
    task_id: Option<String>,
) -> Result<(), String> {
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
}

pub(crate) async fn install_with_loader(
    app: &tauri::AppHandle,
    launcher_root: &std::path::Path,
    store: &InstanceStore,
    id: &str,
    mirror: bool,
    concurrency: usize,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    installer_active: &Arc<AtomicUsize>,
) -> Result<(), String> {
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    let mut inst = store.load(id).map_err(|e| e.to_string())?;
    let json_missing = match inst.launch_version.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => true,
        Some(lv) => !store.versions_dir().join(lv).join(format!("{lv}.json")).is_file(),
    };
    if json_missing {
        if inst.loader == "forge" || inst.loader == "neoforge" {
            run_official_installer(
                app,
                launcher_root,
                store,
                &inst,
                mirror,
                concurrency,
                task_id,
                ctrl,
                installer_active,
            )
            .await?;
        } else {
            return Box::pin(materialize_loader(
                app,
                launcher_root,
                store,
                &mut inst,
                mirror,
                concurrency,
                task_id,
                ctrl,
                installer_active,
            ))
            .await;
        }
    }
    let inst = store.load(id).map_err(|e| e.to_string())?;
    install_chain(app, store, &inst, mirror, concurrency, task_id, ctrl).await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_official_installer(
    app: &tauri::AppHandle,
    launcher_root: &std::path::Path,
    store: &InstanceStore,
    inst: &Instance,
    mirror: bool,
    concurrency: usize,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    installer_active: &Arc<AtomicUsize>,
) -> Result<(), String> {
    use std::io::{BufRead, BufReader};

    let _active_guard = enter_official_installer(installer_active);
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    let tid = task_id.map(str::to_string);
    let mut inst = inst.clone();
    let loader_version = match inst.loader_version.clone().filter(|s| !s.trim().is_empty()) {
        Some(v) => v,
        None => {
            let list = pomelo_core::loaders::list_for(&inst.loader, &inst.mc_version)
                .await
                .map_err(|e| e.to_string())?;
            let chosen = pomelo_core::loaders::choose_loader(&list, None).map_err(|e| e.to_string())?;
            inst.loader_version = Some(chosen.clone());
            let _ = store.save(&inst);
            chosen
        }
    };
    let urls = pomelo_core::loaders::installer_urls(&inst.loader, &inst.mc_version, &loader_version);
    if urls.is_empty() {
        return Err("这个加载器没有官方安装器".into());
    }
    let jar_path = store
        .instance_dir(&inst.id)
        .join(format!("{}-{}-installer.jar", inst.loader, loader_version));
    let _ = app.emit("install-progress", InstallProgress {
        task_id: tid.clone(),
        phase: "download".into(), current: 0, total: 1, bytes: 0,
        message: format!("下载 {} {} 安装器", inst.loader, loader_version),
    });
    let mut last_err = String::from("安装器下载失败");
    let mut ok = false;
    for url in &urls {
        let item = DownloadItem { url: url.clone(), target: jar_path.clone(), sha1: None, size: None };
        let app_dl = app.clone();
        let tid_dl = tid.clone();
        let dl_msg = format!("下载 {} {} 安装器", inst.loader, loader_version);
        match Downloader::new(false, 1)
            .download_all_controlled_with_progress(vec![item], ctrl, move |done, total, bytes| {
                let _ = app_dl.emit("install-progress", InstallProgress {
                    task_id: tid_dl.clone(),
                    phase: "download".into(),
                    current: done,
                    total: total.max(1),
                    bytes,
                    message: dl_msg.clone(),
                });
            })
            .await
        {
            Ok(sum) if sum.failed == 0 => { ok = true; break; }
            Ok(_) => last_err = "安装器下载失败".into(),
            Err(DlError::Cancelled) => {
                let _ = std::fs::remove_file(&jar_path);
                return Err(DlError::Cancelled.to_string());
            }
            Err(e) => last_err = e.to_string(),
        }
    }
    if !ok {
        let _ = std::fs::remove_file(&jar_path);
        return Err(last_err);
    }
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;

    let versions = store.versions_dir();
    let existing_versions: HashSet<String> = std::fs::read_dir(&versions)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();

    let cleanup_temp = |found_id: Option<&str>| {
        let _ = std::fs::remove_file(&jar_path);
        let _ = std::fs::remove_file(
            store.shared_dir().join(format!("{}-{}-installer.jar.log", inst.loader, loader_version)),
        );
        let mut candidates = pomelo_core::loaders::installed_version_ids(&inst.loader, &inst.mc_version, &loader_version);
        if let Some(fid) = found_id {
            if !candidates.iter().any(|c| c == fid) {
                candidates.push(fid.to_string());
            }
        }
        for vid in candidates {
            if vid == inst.id || existing_versions.contains(&vid) {
                continue;
            }
            let used_by_other = store.list().iter().any(|o| {
                o.id != inst.id && pomelo_core::instance::launch_id(o) == vid
            });
            if !used_by_other {
                let _ = std::fs::remove_dir_all(versions.join(&vid));
            }
        }
        if !existing_versions.contains(&inst.mc_version) && inst.mc_version != inst.id {
            let used_by_other = store.list().iter().any(|o| {
                o.id != inst.id && pomelo_core::instance::launch_id(o) == inst.mc_version
            });
            if !used_by_other {
                let _ = std::fs::remove_dir_all(versions.join(&inst.mc_version));
            }
        }
    };

    let vanilla_json = match load_vanilla_json_for(store, &inst.mc_version, mirror).await {
        Ok(vj) => vj,
        Err(e) => {
            cleanup_temp(None);
            return Err(e);
        }
    };
    let vanilla_dir = versions.join(&inst.mc_version);
    let vanilla_json_path = vanilla_dir.join(format!("{}.json", inst.mc_version));
    if !vanilla_json_path.is_file() {
        let _ = std::fs::create_dir_all(&vanilla_dir);
        if let Ok(bytes) = serde_json::to_vec_pretty(&vanilla_json) {
            let _ = std::fs::write(&vanilla_json_path, bytes);
        }
    }

    let mut pre_items: Vec<DownloadItem> = Vec::new();
    if let Some(art) = vanilla_json.downloads.as_ref().and_then(|d| d.client.as_ref()) {
        pre_items.push(DownloadItem {
            url: art.url.clone(),
            target: vanilla_dir.join(format!("{}.jar", inst.mc_version)),
            sha1: art.sha1.clone(),
            size: art.size,
        });
    }
    if let Ok(libs) = pomelo_core::loaders::extract_installer_libraries(&jar_path) {
        for lib in libs {
            let Some(art) = pomelo_core::meta::artifact_of(&lib) else { continue };
            if art.url.trim().is_empty() {
                continue;
            }
            let Some(rel) = art.path.clone().or_else(|| pomelo_core::meta::library_path(&lib.name)) else {
                continue;
            };
            pre_items.push(DownloadItem {
                url: art.url,
                target: store.libraries_dir().join(rel),
                sha1: art.sha1,
                size: art.size,
            });
        }
    }
    if !pre_items.is_empty() {
        let pre_total = pre_items.len();
        let app_pre = app.clone();
        let tid_pre = tid.clone();
        let loader_label = inst.loader.clone();
        let _ = app.emit("install-progress", InstallProgress {
            task_id: tid.clone(),
            phase: "download".into(),
            current: 0,
            total: pre_total,
            bytes: 0,
            message: format!("预下载 {} 依赖库 (0/{})", loader_label, pre_total),
        });
        match Downloader::new(mirror, concurrency)
            .download_all_controlled_with_progress(pre_items, ctrl, move |done, total, bytes| {
                let _ = app_pre.emit("install-progress", InstallProgress {
                    task_id: tid_pre.clone(),
                    phase: "download".into(),
                    current: done,
                    total: total.max(1),
                    bytes,
                    message: format!("预下载 {} 依赖库 ({}/{})", loader_label, done, total),
                });
            })
            .await
        {
            Err(DlError::Cancelled) => {
                cleanup_temp(None);
                return Err(DlError::Cancelled.to_string());
            }
            _ => {}
        }
    }
    if ctrl.is_cancelled() {
        cleanup_temp(None);
        return Err(DlError::Cancelled.to_string());
    }
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;

    let runtimes = scan_java_with_root(launcher_root);
    let required = pomelo_core::java::required_java_major(&inst.mc_version);
    let java_path = match pomelo_core::java::select_java_major(&runtimes, required)
        .or_else(|_| pomelo_core::java::select_java(&runtimes, &inst.mc_version))
    {
        Ok(j) => j.path.clone(),
        Err(_) => {
            let comp = pomelo_core::runtime::component_for(required);
            match pomelo_core::runtime::ensure_runtime(launcher_root, comp, required).await {
                Ok(p) => p,
                Err(e) => {
                    cleanup_temp(None);
                    return Err(e.to_string());
                }
            }
        }
    };
    let game_dir = store.shared_dir();
    std::fs::create_dir_all(&game_dir).map_err(|e| e.to_string())?;
    let profiles_file = game_dir.join("launcher_profiles.json");
    if !profiles_file.is_file() {
        let _ = std::fs::write(&profiles_file, r#"{"profiles":{}}"#);
    }

    let _ = app.emit("install-progress", InstallProgress {
        task_id: tid.clone(),
        phase: "resolve".into(), current: 0, total: 1, bytes: 0,
        message: format!("运行 {} 官方安装器", inst.loader),
    });
    let jar_path2 = jar_path.clone();
    let game_dir2 = game_dir.clone();
    let ctrl_child = ctrl.clone();
    let use_forge_mirror = mirror && inst.loader == "forge";
    let app_run = app.clone();
    let tid_run = tid.clone();
    let loader_run = inst.loader.clone();
    let run_res = tauri::async_runtime::spawn_blocking(move || -> std::result::Result<(bool, String), String> {
        let mut cmd = std::process::Command::new(&java_path);
        cmd.arg("-jar")
            .arg(&jar_path2)
            .arg("--installClient")
            .arg(&game_dir2);
        if use_forge_mirror {
            cmd.arg("--mirror").arg("https://bmclapi2.bangbang93.com/maven/");
        }
        cmd.current_dir(&game_dir2)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd.spawn().map_err(|e| format!("无法启动安装器：{e}"))?;
        let lines_buf: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let push_line = |buf: &Arc<Mutex<Vec<String>>>, line: String| {
            if let Ok(mut g) = buf.lock() {
                if g.len() >= 60 {
                    g.remove(0);
                }
                g.push(line);
            }
        };

        let out_handle = child.stdout.take().map(|stdout| {
            let buf = lines_buf.clone();
            let app_t = app_run.clone();
            let tid_t = tid_run.clone();
            let ldr_t = loader_run.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut raw = Vec::new();
                let mut last_emit = Instant::now() - Duration::from_millis(250);
                loop {
                    raw.clear();
                    match reader.read_until(b'\n', &mut raw) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let line = String::from_utf8_lossy(&raw).trim().to_string();
                            if line.is_empty() {
                                continue;
                            }
                            if let Ok(mut g) = buf.lock() {
                                if g.len() >= 60 {
                                    g.remove(0);
                                }
                                g.push(line.clone());
                            }
                            if last_emit.elapsed() >= Duration::from_millis(200) {
                                last_emit = Instant::now();
                                let short: String = line.chars().take(64).collect();
                                let _ = app_t.emit("install-progress", InstallProgress {
                                    task_id: tid_t.clone(),
                                    phase: "resolve".into(),
                                    current: 0,
                                    total: 1,
                                    bytes: 0,
                                    message: format!("运行 {} 安装器：{short}", ldr_t),
                                });
                            }
                        }
                    }
                }
            })
        });

        let err_handle = child.stderr.take().map(|stderr| {
            let buf = lines_buf.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stderr);
                let mut raw = Vec::new();
                loop {
                    raw.clear();
                    match reader.read_until(b'\n', &mut raw) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let line = String::from_utf8_lossy(&raw).trim().to_string();
                            if !line.is_empty() {
                                push_line(&buf, line);
                            }
                        }
                    }
                }
            })
        });

        let status = loop {
            if ctrl_child.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                if let Some(h) = out_handle {
                    let _ = h.join();
                }
                if let Some(h) = err_handle {
                    let _ = h.join();
                }
                return Err(DlError::Cancelled.to_string());
            }
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                Err(e) => {
                    if let Some(h) = out_handle {
                        let _ = h.join();
                    }
                    if let Some(h) = err_handle {
                        let _ = h.join();
                    }
                    return Err(format!("安装器进程等待失败：{e}"));
                }
            }
        };
        if let Some(h) = out_handle {
            let _ = h.join();
        }
        if let Some(h) = err_handle {
            let _ = h.join();
        }
        let tail = lines_buf
            .lock()
            .map(|g| g.join("\n"))
            .unwrap_or_default();
        let tail: String = tail.chars().rev().take(600).collect::<String>().chars().rev().collect();
        Ok((status.success(), tail))
    })
    .await
    .map_err(|e| e.to_string())?;

    let (success, tail) = match run_res {
        Ok(pair) => pair,
        Err(e) => {
            cleanup_temp(None);
            return Err(e);
        }
    };
    if !success {
        cleanup_temp(None);
        return Err(format!("官方安装器退出失败：{tail}"));
    }

    let mut found = pomelo_core::loaders::installed_version_ids(&inst.loader, &inst.mc_version, &loader_version)
        .into_iter()
        .find(|id| versions.join(id).join(format!("{id}.json")).is_file());
    if found.is_none() {
        if let Ok(entries) = std::fs::read_dir(&versions) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let has_json = entry.path().join(format!("{name}.json")).is_file();
                if has_json && (!existing_versions.contains(&name) || name.contains(&loader_version)) {
                    found = Some(name);
                    break;
                }
            }
        }
    }
    let version_id = match found {
        Some(v) => v,
        None => {
            cleanup_temp(None);
            return Err("安装器已结束，但没有找到版本 JSON".to_string());
        }
    };
    let forge_json_path = versions.join(&version_id).join(format!("{version_id}.json"));
    let forge_json: pomelo_core::meta::VersionJson = match std::fs::read_to_string(&forge_json_path)
        .map_err(|e| e.to_string())
        .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
    {
        Ok(v) => v,
        Err(e) => {
            cleanup_temp(Some(&version_id));
            return Err(e);
        }
    };
    let standalone = match pomelo_core::meta::merge_chain_to_standalone(
        &inst.id,
        &inst.mc_version,
        &inst.loader,
        Some(&loader_version),
        &[forge_json, vanilla_json],
    )
    .map_err(|e| e.to_string())
    {
        Ok(v) => v,
        Err(e) => {
            cleanup_temp(Some(&version_id));
            return Err(e);
        }
    };
    let inst_ver_dir = versions.join(&inst.id);
    std::fs::create_dir_all(&inst_ver_dir).map_err(|e| e.to_string())?;
    std::fs::write(
        inst_ver_dir.join(format!("{}.json", inst.id)),
        serde_json::to_vec_pretty(&standalone).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if version_id != inst.id {
        let src_jar = versions.join(&version_id).join(format!("{version_id}.jar"));
        let dst_jar = inst_ver_dir.join(format!("{}.jar", inst.id));
        if src_jar.is_file() && !dst_jar.is_file() {
            let _ = std::fs::copy(&src_jar, &dst_jar);
        }
    }
    cleanup_temp(Some(&version_id));
    let mut saved = store.load(&inst.id).map_err(|e| e.to_string())?;
    saved.launch_version = Some(inst.id.clone());
    saved.loader_version = Some(loader_version);
    store.save(&saved).map_err(|e| e.to_string())?;
    Ok(())
}

