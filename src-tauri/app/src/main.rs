#![windows_subsystem = "windows"]

//! PomeloLauncher 桌面外壳（Tauri 2）
//!
//! 业务逻辑全部在 `pomelo-core` / `pomelo-downloader`，本层只做薄封装与事件桥接：
//! - 实例：列表 / 创建 / 更新 / 删除
//! - 安装：显式触发，下载进度通过 `install-progress` 事件推送
//! - 启动：离线账户启动原版实例，`game-exit` 事件回传退出码
//! - 账户：离线账户的增删查（Microsoft 登录在 M1 后续接入）

mod cred;

use pomelo_core::auth::{load_accounts, save_accounts, OfflineAccount, StoredAccount};
use pomelo_core::instance::{is_installed, Instance, InstanceStore};
use pomelo_core::java::{scan_java, JavaRuntime};
use pomelo_downloader::{extract_natives, DownloadItem, Downloader};
use serde::Serialize;
use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

struct AppState {
    store: InstanceStore,
    game: Arc<Mutex<Option<Child>>>,
}

#[derive(Serialize, Clone)]
struct SystemInfo {
    app_version: String,
    data_root: String,
    platform: String,
    desktop_core: bool,
}

#[derive(Serialize, Clone)]
struct InstallProgress {
    phase: String,
    current: usize,
    total: usize,
    #[serde(default)]
    bytes: u64,
    message: String,
}

#[derive(Serialize, Clone)]
struct VersionInfo {
    id: String,
    kind: String,
    release_time: Option<String>,
    latest: bool,
}

#[derive(Serialize, Clone)]
struct LoaderBuildInfo {
    version: String,
    stable: bool,
}

fn store_of(state: &AppState) -> InstanceStore {
    InstanceStore::new(state.store.root.clone())
}

#[tauri::command]
fn system_info(state: State<AppState>) -> SystemInfo {
    SystemInfo {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        data_root: state.store.root.display().to_string(),
        platform: std::env::consts::OS.to_string(),
        desktop_core: true,
    }
}

#[tauri::command]
fn list_java() -> Vec<JavaRuntime> {
    scan_java()
}

#[tauri::command]
fn list_instances(state: State<AppState>) -> Vec<Instance> {
    state.store.list()
}

#[tauri::command]
fn game_running(state: State<AppState>) -> Option<u32> {
    let mut guard = state.game.lock().ok()?;
    if let Some(child) = guard.as_mut() {
        match child.try_wait() {
            Ok(Some(_)) => {
                *guard = None;
                None
            }
            _ => Some(child.id()),
        }
    } else {
        None
    }
}

#[tauri::command]
fn stop_game(state: State<AppState>) -> Result<(), String> {
    let mut guard = state.game.lock().map_err(|e| e.to_string())?;
    if let Some(child) = guard.as_mut() {
        child.kill().map_err(|e| e.to_string())?;
        let _ = child.wait();
        *guard = None;
    }
    Ok(())
}

#[tauri::command]
async fn create_instance(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    name: String,
    version: String,
    loader: String,
    loader_version: Option<String>,
    isolation: Option<String>,
    with_api: Option<bool>,
) -> Result<Instance, String> {
    let store = store_of(&state);
    let mut inst = store
        .create(&name, &version, &loader, isolation.as_deref().unwrap_or("full"))
        .map_err(|e| e.to_string())?;
    inst.loader_version = loader_version.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| s.to_string());
    if loader != "vanilla" {
        materialize_loader(&app, &store, &mut inst, true).await?;
    }
    if with_api.unwrap_or(false) && (loader == "fabric" || loader == "quilt") {
        let slug = if loader == "quilt" { "qsl" } else { "fabric-api" };
        install_slug(&store, &inst, slug, &loader).await.map_err(|e| format!("实例已创建，但前置库下载失败：{e}"))?;
    }
    Ok(store.load(&inst.id).unwrap_or(inst))
}

async fn materialize_loader(
    app: &tauri::AppHandle,
    store: &InstanceStore,
    inst: &mut Instance,
    mirror: bool,
) -> Result<(), String> {
    let loader = inst.loader.clone();
    let want = inst.loader_version.clone().filter(|s| !s.is_empty());
    if loader == "forge" || loader == "neoforge" {
        store.save(inst).map_err(|e| e.to_string())?;
        install_with_loader(app, store, &inst.id, mirror).await?;
        *inst = store.load(&inst.id).map_err(|e| e.to_string())?;
        return Ok(());
    }
    if loader == "fabric" || loader == "quilt" {
        let base = if loader == "quilt" {
            pomelo_core::loaders::QUILT_META
        } else {
            pomelo_core::loaders::FABRIC_META
        };
        let (profile_id, profile) = pomelo_core::loaders::meta_profile(base, &inst.mc_version, want.as_deref())
            .await
            .map_err(|e| e.to_string())?;
        let dir = store.versions_dir().join(&profile_id);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(
            dir.join(format!("{profile_id}.json")),
            serde_json::to_vec_pretty(&profile).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        inst.launch_version = Some(profile_id);
        let marker = if loader == "quilt" {
            "org.quiltmc:quilt-loader:"
        } else {
            "net.fabricmc:fabric-loader:"
        };
        inst.loader_version = profile.libraries.iter().find_map(|l| {
            if l.name.starts_with(marker) {
                Some(l.name.rsplit(':').next().unwrap_or("").to_string())
            } else {
                None
            }
        }).or_else(|| want);
        store.save(inst).map_err(|e| e.to_string())?;
        install_chain(app, store, inst, mirror).await?;
        *inst = store.load(&inst.id).map_err(|e| e.to_string())?;
        return Ok(());
    }
    install_chain(app, store, inst, mirror).await
}

async fn install_slug(store: &InstanceStore, inst: &Instance, slug: &str, loader: &str) -> Result<(), String> {
    let version = pomelo_core::modrinth::latest_version(slug, Some(&inst.mc_version), Some(loader))
        .await
        .map_err(|e| e.to_string())?;
    let file = version.primary_file().ok_or_else(|| format!("{slug} 没有可下载文件"))?;
    let target = store.game_dir(&inst.id).join("mods").join(&file.filename);
    let item = DownloadItem {
        url: file.url.clone(),
        target,
        sha1: file.hashes.get("sha1").cloned(),
        size: Some(file.size),
    };
    Downloader::new(true, 4).download(&item).await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn update_instance(
    state: State<AppState>,
    id: String,
    memory_mb: Option<u32>,
    java_path: Option<String>,
    isolation: Option<String>,
) -> Result<Instance, String> {
    let store = store_of(&state);
    let mut inst = store.load(&id).map_err(|e| e.to_string())?;
    if let Some(m) = memory_mb {
        inst.memory_mb = m.clamp(512, 32768);
    }
    if let Some(j) = java_path {
        inst.java_path = if j.trim().is_empty() { None } else { Some(j) };
    }
    if let Some(mode) = isolation {
        inst.isolation = pomelo_core::instance::normalize_isolation(&mode);
    }
    store.save(&inst).map_err(|e| e.to_string())?;
    store.ensure_layout(&inst).map_err(|e| e.to_string())?;
    Ok(inst)
}

#[tauri::command]
fn delete_instance(state: State<AppState>, id: String) -> Result<(), String> {
    let store = store_of(&state);
    store.remove_instance(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_data_dir(state: State<AppState>) -> Result<(), String> {
    let root = state.store.root.clone();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        std::process::Command::new("explorer").arg(&root).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(&root).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(&root).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

#[tauri::command]
async fn list_versions(kind: Option<String>, limit: Option<usize>) -> Result<Vec<VersionInfo>, String> {
    let manifest = pomelo_core::meta::fetch_manifest_fallback(&[
        pomelo_core::meta::OFFICIAL_MANIFEST,
        pomelo_core::meta::BMCLAPI_MANIFEST,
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
async fn list_loader_versions(game_version: String, loader: String) -> Result<Vec<LoaderBuildInfo>, String> {
    let builds = pomelo_core::loaders::list_for(loader.trim(), game_version.trim())
        .await
        .map_err(|e| e.to_string())?;
    Ok(builds
        .into_iter()
        .map(|b| LoaderBuildInfo { version: b.version, stable: b.stable })
        .collect())
}

/* ---------------- 安装 ---------------- */

/// 共享安装流水线：解析版本链 → 下载（进度事件）→ natives → 标记已安装
async fn install_chain(app: &tauri::AppHandle, store: &InstanceStore, inst: &Instance, mirror: bool) -> Result<(), String> {
    let manifest_url = if mirror {
        pomelo_core::meta::BMCLAPI_MANIFEST
    } else {
        pomelo_core::meta::OFFICIAL_MANIFEST
    };
    let launch_id = pomelo_core::instance::launch_id(inst);
    let _ = app.emit(
        "install-progress",
        InstallProgress { phase: "resolve".into(), current: 0, total: 0, bytes: 0, message: format!("解析版本 {}", launch_id) },
    );
    let chain = pomelo_core::meta::load_version_chain(&store.versions_dir(), &launch_id, manifest_url)
        .await
        .map_err(|e| e.to_string())?;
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
        let Some(rel) = art.path.clone().or_else(|| pomelo_core::meta::library_path(&lib.name)) else { continue };
        items.push(DownloadItem {
            url: art.url.clone(),
            target: store.libraries_dir().join(rel),
            sha1: art.sha1.clone(),
            size: art.size,
        });
    }
    if let Some(index) = &resolved.asset_index {
        if let Some(url) = &index.url {
            items.push(DownloadItem {
                url: url.clone(),
                target: store.assets_dir().join("indexes").join(format!("{}.json", index.id)),
                sha1: index.sha1.clone(),
                size: index.size,
            });
            let client = reqwest::Client::builder().user_agent("PomeloLauncher/0.1").build().map_err(|e| e.to_string())?;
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

    let total = items.len();
    let _ = app.emit(
        "install-progress",
        InstallProgress { phase: "download".into(), current: 0, total, bytes: 0, message: format!("下载 {} 个文件", total) },
    );
    let ah = app.clone();
    let ticks = Arc::new(AtomicUsize::new(0));
    let summary = Downloader::new(mirror, 8)
        .download_all_with_progress(items, move |cur, total, bytes| {
            let n = ticks.fetch_add(1, Ordering::SeqCst);
            if n % 20 == 0 || cur == total {
                let _ = ah.emit(
                    "install-progress",
                    InstallProgress {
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

    for (_, art) in pomelo_core::meta::native_artifacts(&resolved, &env) {
        if let Some(rel) = art.path.clone() {
            let jar = store.libraries_dir().join(rel);
            let _ = extract_natives(&jar, &store.natives_dir(&resolved.id), &[]);
        }
    }

    let mut done = store.load(&inst.id).map_err(|e| e.to_string())?;
    done.installed = is_installed(store, &done);
    store.save(&done).map_err(|e| e.to_string())?;
    let _ = app.emit(
        "install-progress",
        InstallProgress {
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
async fn install_instance(app: tauri::AppHandle, state: State<'_, AppState>, id: String, mirror: bool) -> Result<(), String> {
    let store = store_of(&state);
    install_with_loader(&app, &store, &id, mirror).await
}

/// 原版走下载链。Forge/NeoForge 先运行其官方安装器，再补齐版本链里缺的文件。
async fn install_with_loader(app: &tauri::AppHandle, store: &InstanceStore, id: &str, mirror: bool) -> Result<(), String> {
    let inst = store.load(id).map_err(|e| e.to_string())?;
    if (inst.loader == "forge" || inst.loader == "neoforge") && inst.launch_version.is_none() {
        run_official_installer(app, store, &inst).await?;
    }
    let inst = store.load(id).map_err(|e| e.to_string())?;
    install_chain(app, store, &inst, mirror).await
}

async fn run_official_installer(app: &tauri::AppHandle, store: &InstanceStore, inst: &Instance) -> Result<(), String> {
    let loader_version = inst.loader_version.clone().filter(|s| !s.is_empty())
        .ok_or_else(|| "没有选择加载器版本".to_string())?;
    let urls = pomelo_core::loaders::installer_urls(&inst.loader, &inst.mc_version, &loader_version);
    if urls.is_empty() {
        return Err("这个加载器没有官方安装器".into());
    }
    let jar_path = store.instance_dir(&inst.id).join(format!("{}-{}-installer.jar", inst.loader, loader_version));
    let _ = app.emit("install-progress", InstallProgress {
        phase: "download".into(), current: 0, total: 1, bytes: 0,
        message: format!("下载 {} {} 安装器", inst.loader, loader_version),
    });
    let mut last_err = String::from("安装器下载失败");
    let mut ok = false;
    for url in &urls {
        let item = DownloadItem { url: url.clone(), target: jar_path.clone(), sha1: None, size: None };
        match Downloader::new(false, 1).download(&item).await {
            Ok(_) => { ok = true; break; }
            Err(e) => last_err = e.to_string(),
        }
    }
    if !ok {
        return Err(last_err);
    }
    let runtimes = scan_java();
    let required = pomelo_core::java::required_java_major(&inst.mc_version).max(17);
    let java = pomelo_core::java::select_java_major(&runtimes, required)
        .or_else(|_| pomelo_core::java::select_java(&runtimes, &inst.mc_version))
        .map_err(|e| e.to_string())?;
    let game_dir = store.shared_dir();
    std::fs::create_dir_all(&game_dir).map_err(|e| e.to_string())?;
    let _ = app.emit("install-progress", InstallProgress {
        phase: "resolve".into(), current: 0, total: 1, bytes: 0,
        message: format!("运行 {} 官方安装器（Java {}）", inst.loader, java.major),
    });
    let jar_path2 = jar_path.clone();
    let game_dir2 = game_dir.clone();
    let java_path = java.path.clone();
    let output = tauri::async_runtime::spawn_blocking(move || {
        let mut cmd = std::process::Command::new(java_path);
        cmd.arg("-jar")
            .arg(&jar_path2)
            .arg("--installClient")
            .arg(&game_dir2)
            .current_dir(&game_dir2)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd.output()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("无法启动安装器：{e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        let out = String::from_utf8_lossy(&output.stdout);
        let tail = if err.trim().is_empty() { out } else { err };
        let tail: String = tail.chars().rev().take(500).collect::<String>().chars().rev().collect();
        return Err(format!("官方安装器退出失败：{tail}"));
    }
    let versions = store.versions_dir();
    let mut found = pomelo_core::loaders::installed_version_ids(&inst.loader, &inst.mc_version, &loader_version)
        .into_iter()
        .find(|id| versions.join(id).join(format!("{id}.json")).is_file());
    if found.is_none() {
        if let Ok(entries) = std::fs::read_dir(&versions) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.contains(&loader_version) && entry.path().join(format!("{name}.json")).is_file() {
                    found = Some(name);
                    break;
                }
            }
        }
    }
    let version_id = found.ok_or_else(|| "安装器已结束，但没有找到版本 JSON".to_string())?;
    let mut saved = store.load(&inst.id).map_err(|e| e.to_string())?;
    saved.launch_version = Some(version_id);
    store.save(&saved).map_err(|e| e.to_string())?;
    Ok(())
}

/// 从 Modrinth 安装模组/资源包/光影到指定实例（真实下载）
#[tauri::command]
async fn install_mod(
    state: State<'_, AppState>,
    instance_id: String,
    slug: String,
    category: String,
    version_id: Option<String>,
) -> Result<String, String> {
    let store = store_of(&state);
    let inst = store.load(&instance_id).map_err(|e| e.to_string())?;
    let version = if let Some(id) = version_id.filter(|s| !s.trim().is_empty()) {
        pomelo_core::modrinth::version_by_id(id.trim()).await.map_err(|e| e.to_string())?
    } else {
        let loader_filter = if category == "mod" && inst.loader != "vanilla" {
            Some(inst.loader.as_str())
        } else {
            None
        };
        pomelo_core::modrinth::latest_version(&slug, Some(&inst.mc_version), loader_filter)
            .await
            .map_err(|e| e.to_string())?
    };
    let file = version.primary_file().ok_or_else(|| "该版本没有可下载文件".to_string())?;
    let subdir = match category.as_str() {
        "resourcepack" => "resourcepacks",
        "shader" => "shaderpacks",
        _ => "mods",
    };
    let target = store.game_dir(&inst.id).join(subdir).join(&file.filename);
    let item = DownloadItem {
        url: file.url.clone(),
        target,
        sha1: file.hashes.get("sha1").cloned(),
        size: Some(file.size),
    };
    Downloader::new(true, 4).download(&item).await.map_err(|e| e.to_string())?;
    Ok(file.filename.clone())
}

#[derive(Serialize)]
struct ModVersionInfo {
    id: String,
    version_number: String,
    version_type: String,
    date: String,
    game_versions: Vec<String>,
    loaders: Vec<String>,
    filename: String,
}

#[tauri::command]
async fn list_mod_versions(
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
struct CurseHit {
    id: i64,
    slug: String,
    name: String,
    summary: String,
    downloads: i64,
    icon_url: String,
    category: String,
}

#[tauri::command]
async fn search_modrinth(query: String, category: String) -> Result<Vec<CurseHit>, String> {
    let kind = match category.as_str() {
        "mod" | "resourcepack" | "shader" | "modpack" => Some(category.as_str()),
        _ => None,
    };
    let list = pomelo_core::modrinth::search_projects(query.trim(), kind)
        .await
        .map_err(|e| e.to_string())?;
    Ok(list
        .into_iter()
        .map(|p| CurseHit {
            id: 0,
            slug: p.slug,
            name: p.title,
            summary: p.description,
            downloads: p.downloads,
            icon_url: p.icon_url,
            category: match p.project_type.as_str() {
                "resourcepack" => "resourcepack".into(),
                "shader" => "shader".into(),
                "modpack" => "modpack".into(),
                _ => "mod".into(),
            },
        })
        .collect())
}

#[tauri::command]
async fn search_curseforge(
    api_key: String,
    query: String,
    category: String,
    game_version: Option<String>,
    loader: Option<String>,
) -> Result<Vec<CurseHit>, String> {
    let list = pomelo_core::curseforge::search(
        &api_key,
        &query,
        &category,
        game_version.as_deref(),
        loader.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(list
        .into_iter()
        .map(|p| CurseHit {
            id: p.id,
            slug: p.slug,
            name: p.name,
            summary: p.summary,
            downloads: p.downloads,
            icon_url: p.icon_url,
            category: p.category,
        })
        .collect())
}

#[tauri::command]
async fn list_curse_files(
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
async fn install_curse_file(
    state: State<'_, AppState>,
    instance_id: String,
    mod_id: i64,
    file_id: i64,
    category: String,
    api_key: String,
) -> Result<String, String> {
    if category == "modpack" || category == "world" {
        return Err("整合包和世界还不能直接装进实例目录".into());
    }
    let (url, file) = pomelo_core::curseforge::resolve_download(&api_key, mod_id, file_id)
        .await
        .map_err(|e| e.to_string())?;
    let store = store_of(&state);
    let inst = store.load(&instance_id).map_err(|e| e.to_string())?;
    let subdir = match category.as_str() {
        "resourcepack" => "resourcepacks",
        "shader" => "shaderpacks",
        _ => "mods",
    };
    let target = store.game_dir(&inst.id).join(subdir).join(&file.file_name);
    let item = DownloadItem {
        url,
        target,
        sha1: file.sha1,
        size: if file.size > 0 { Some(file.size) } else { None },
    };
    Downloader::new(true, 4).download(&item).await.map_err(|e| e.to_string())?;
    Ok(file.file_name)
}

#[tauri::command]
async fn import_mrpack(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app.dialog()
        .file()
        .set_title("选择整合包")
        .add_filter("整合包", &["mrpack", "zip"])
        .blocking_pick_file();
    let Some(file) = picked else {
        return Err("已取消".into());
    };
    let path = file.into_path().map_err(|_| "这个位置不能当作本地文件打开".to_string())?;
    match pomelo_core::packs::sniff(&path).map_err(|e| e.to_string())? {
        pomelo_core::packs::PackKind::Mrpack => import_modrinth_pack(&app, &state, &path).await,
        pomelo_core::packs::PackKind::Curse => import_curse_pack(&app, &state, &path).await,
        pomelo_core::packs::PackKind::MultiMc => import_multi_pack(&app, &state, &path).await,
    }
}

async fn import_modrinth_pack(app: &tauri::AppHandle, state: &State<'_, AppState>, path: &std::path::Path) -> Result<String, String> {
    let index = pomelo_core::mrpack::read_index(path).map_err(|e| e.to_string())?;
    let store = store_of(state);
    let mut inst = store
        .create(&index.name, &index.minecraft, &index.loader, "full")
        .map_err(|e| e.to_string())?;
    inst.loader_version = index.loader_version.clone();
    store.save(&inst).map_err(|e| e.to_string())?;
    if index.loader == "vanilla" {
        install_chain(app, &store, &inst, true).await?;
    } else {
        materialize_loader(app, &store, &mut inst, true).await?;
    }
    let game = store.game_dir(&inst.id);
    let overrides = pomelo_core::mrpack::extract_overrides(path, &game).map_err(|e| e.to_string())?;
    let total = index.files.len();
    for (i, file) in index.files.iter().enumerate() {
        let rel = pomelo_core::mrpack::safe_rel(&file.path).map_err(|e| e.to_string())?;
        let dest = game.join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let _ = app.emit("install-progress", InstallProgress {
            phase: "download".into(),
            current: i,
            total,
            bytes: 0,
            message: format!("整合包文件 {}/{}", i + 1, total),
        });
        let item = DownloadItem {
            url: file.url.clone(),
            target: dest,
            sha1: file.sha1.clone(),
            size: file.size,
        };
        Downloader::new(true, 4).download(&item).await.map_err(|e| e.to_string())?;
    }
    Ok(format!("{}（覆盖 {} 个文件，下载 {} 个）", index.name, overrides, total))
}

async fn import_curse_pack(app: &tauri::AppHandle, state: &State<'_, AppState>, path: &std::path::Path) -> Result<String, String> {
    let pack = pomelo_core::packs::read_curse(path).map_err(|e| e.to_string())?;
    let store = store_of(state);
    let mut inst = store
        .create(&pack.name, &pack.minecraft, &pack.loader, "full")
        .map_err(|e| e.to_string())?;
    inst.loader_version = pack.loader_version.clone();
    store.save(&inst).map_err(|e| e.to_string())?;
    if pack.loader == "vanilla" {
        install_chain(app, &store, &inst, true).await?;
    } else {
        materialize_loader(app, &store, &mut inst, true).await?;
    }
    let game = store.game_dir(&inst.id);
    let overrides = pomelo_core::packs::extract_prefixes(path, &game, &[&pack.overrides]).map_err(|e| e.to_string())?;
    let total = pack.files.len();
    for (i, file) in pack.files.iter().enumerate() {
        let _ = app.emit("install-progress", InstallProgress {
            phase: "download".into(),
            current: i,
            total,
            bytes: 0,
            message: format!("CurseForge 文件 {}/{}", i + 1, total),
        });
        let (url, meta) = pomelo_core::curseforge::resolve_download("", file.project_id, file.file_id)
            .await
            .map_err(|e| e.to_string())?;
        let dest = game.join("mods").join(&meta.file_name);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let item = DownloadItem { url, target: dest, sha1: meta.sha1, size: if meta.size > 0 { Some(meta.size) } else { None } };
        Downloader::new(true, 4).download(&item).await.map_err(|e| e.to_string())?;
    }
    Ok(format!("{}（覆盖 {} 个文件，下载 {} 个模组）", pack.name, overrides, total))
}

async fn import_multi_pack(app: &tauri::AppHandle, state: &State<'_, AppState>, path: &std::path::Path) -> Result<String, String> {
    let pack = pomelo_core::packs::read_multi(path).map_err(|e| e.to_string())?;
    let store = store_of(state);
    let mut inst = store
        .create(&pack.name, &pack.minecraft, &pack.loader, "full")
        .map_err(|e| e.to_string())?;
    inst.loader_version = pack.loader_version.clone();
    store.save(&inst).map_err(|e| e.to_string())?;
    if pack.loader == "vanilla" {
        install_chain(app, &store, &inst, true).await?;
    } else {
        materialize_loader(app, &store, &mut inst, true).await?;
    }
    let game = store.game_dir(&inst.id);
    let copied = pomelo_core::packs::extract_prefixes(path, &game, &[".minecraft", "minecraft", "overrides"])
        .map_err(|e| e.to_string())?;
    Ok(format!("{}（解出 {} 个文件）", pack.name, copied))
}

/* ---------------- 启动 ---------------- */

#[tauri::command]
async fn launch_instance(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    account_uuid: String,
    memory: u32,
    preflight: Option<bool>,
) -> Result<u32, String> {
    let store = store_of(&state);
    let inst = store.load(&id).map_err(|e| e.to_string())?;
    let chain = pomelo_core::meta::load_version_chain(
        &store.versions_dir(),
        &pomelo_core::instance::launch_id(&inst),
        pomelo_core::meta::OFFICIAL_MANIFEST,
    )
    .await
    .map_err(|e| e.to_string())?;
    let resolved = pomelo_core::meta::resolve_chain(&chain).map_err(|e| e.to_string())?;
    let env = pomelo_core::meta::Env::current();

    let required = resolved
        .java_version
        .as_ref()
        .map(|j| j.major_version)
        .unwrap_or_else(|| pomelo_core::java::required_java_major(&inst.mc_version));
    let component = resolved
        .java_version
        .as_ref()
        .and_then(|j| j.component.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| pomelo_core::runtime::component_for(required).to_string());
    let java_path = match &inst.java_path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => {
            let runtimes = scan_java();
            match pomelo_core::java::select_java_major(&runtimes, required) {
                Ok(rt) if rt.major >= required => rt.path.clone(),
                _ => pomelo_core::runtime::ensure_runtime(&store.root, &component, required)
                    .await
                    .map_err(|e| e.to_string())?,
            }
        }
    };

    let paths = pomelo_core::launch::LaunchPaths {
        game_dir: store.game_dir(&inst.id),
        libraries_dir: store.libraries_dir(),
        assets_dir: store.assets_dir(),
        natives_dir: store.natives_dir(&resolved.id),
        client_jar: store.versions_dir().join(&resolved.jar_id).join(format!("{}.jar", resolved.jar_id)),
    };
    if !paths.client_jar.exists() {
        return Err(format!("客户端文件不存在，请先安装 {}", inst.mc_version));
    }
    if preflight.unwrap_or(true) {
        if memory < 512 {
            return Err("内存低于 512MB，请在实例设置里调高后再启动".into());
        }
        let seen = scan_java().into_iter().find(|j| j.path == java_path)
            .or_else(|| pomelo_core::java::probe_java(&java_path));
        if let Some(rt) = seen {
            if rt.major < required {
                return Err(format!("这个版本需要 Java {required}，当前是 Java {}", rt.major));
            }
        }
    }
    for (_, art) in pomelo_core::meta::native_artifacts(&resolved, &env) {
        if let Some(rel) = art.path.clone() {
            let _ = extract_natives(&store.libraries_dir().join(rel), &paths.natives_dir, &[]);
        }
    }

    let mut accounts = load_accounts(&store.root).map_err(|e| e.to_string())?;
    for item in &mut accounts {
        cred::hydrate(item);
    }
    let stored = accounts.iter().find(|a| a.uuid == account_uuid).cloned();
    let (name, uuid, token, is_ms) = match &stored {
        Some(a) => (a.name.clone(), a.uuid.clone(), a.access_token.clone(), a.kind == "microsoft"),
        None => {
            let o = OfflineAccount::new("Player");
            (o.name, o.uuid, o.access_token, false)
        }
    };
    let account = OfflineAccount { name, uuid, access_token: token };
    let mut args = pomelo_core::launch::build_arguments(&resolved, &paths, &inst, &account, memory, is_ms, &env)
        .map_err(|e| e.to_string())?;
    if let Some(api) = stored.as_ref().and_then(|a| a.yggdrasil.clone()).filter(|s| !s.trim().is_empty()) {
        let agent = pomelo_core::yggdrasil::ensure_agent(&store.root).await.map_err(|e| e.to_string())?;
        let agent_path = agent.display().to_string().replace('\\', "/");
        args.insert(0, format!("-javaagent:{agent_path}={}", api.trim().trim_end_matches('/')));
        args.insert(1, "-Dauthlibinjector.side=client".into());
    }
    let child = pomelo_core::launch::spawn(&java_path, &args, &paths.game_dir).map_err(|e| e.to_string())?;
    let pid = child.id();
    let mut child = child;
    pomelo_core::launch::pipe_to_log(
        &mut child,
        &store.game_dir(&inst.id).join("logs").join("launcher.log"),
    )
    .map_err(|e| e.to_string())?;

    let slot = state.game.clone();
    if let Ok(mut guard) = slot.lock() {
        if let Some(mut old) = guard.take() {
            let _ = old.kill();
        }
        *guard = Some(child);
    }
    let ah = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(700));
        let mut guard = match slot.lock() {
            Ok(g) => g,
            Err(_) => break,
        };
        match guard.as_mut() {
            Some(child) => match child.try_wait() {
                Ok(Some(status)) => {
                    *guard = None;
                    drop(guard);
                    let _ = ah.emit("game-exit", status.code());
                    break;
                }
                Ok(None) => {}
                Err(e) => {
                    *guard = None;
                    drop(guard);
                    let _ = ah.emit("game-exit", serde_json::json!({ "error": e.to_string() }));
                    break;
                }
            },
            None => break,
        }
    });
    Ok(pid)
}

/* ---------------- 账户 ---------------- */

#[tauri::command]
fn list_accounts(state: State<AppState>) -> Result<Vec<StoredAccount>, String> {
    let mut accounts = load_accounts(&state.store.root).map_err(|e| e.to_string())?;
    for item in &mut accounts {
        cred::hydrate(item);
    }
    Ok(accounts)
}

/// 保存（新增或按 uuid 覆盖）账户：微软登录成功后由前端调用
#[tauri::command]
fn save_account(state: State<AppState>, account: StoredAccount) -> Result<Vec<StoredAccount>, String> {
    let mut account = account;
    cred::stash(&mut account);
    let mut accounts = load_accounts(&state.store.root).map_err(|e| e.to_string())?;
    match accounts.iter_mut().find(|a| a.uuid == account.uuid) {
        Some(existing) => *existing = account,
        None => accounts.push(account),
    }
    save_accounts(&state.store.root, &accounts).map_err(|e| e.to_string())?;
    for item in &mut accounts {
        cred::hydrate(item);
    }
    Ok(accounts)
}

#[tauri::command]
fn get_ms_client_id(state: State<AppState>) -> String {
    let path = state.store.root.join("launcher_config.json");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("ms_client_id").and_then(|x| x.as_str()).map(String::from))
        .unwrap_or_default()
}

#[tauri::command]
fn set_ms_client_id(state: State<AppState>, client_id: String) -> Result<(), String> {
    let path = state.store.root.join("launcher_config.json");
    let mut v: serde_json::Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    v["ms_client_id"] = serde_json::Value::String(client_id);
    std::fs::write(&path, serde_json::to_vec_pretty(&v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

#[tauri::command]
async fn ms_device_code(client_id: String) -> Result<pomelo_core::auth::DeviceCode, String> {
    if client_id.trim().is_empty() {
        return Err("未配置 Azure 客户端 ID".into());
    }
    pomelo_core::auth::start_device_code(client_id.trim()).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn ms_poll(client_id: String, device_code: String) -> Result<pomelo_core::auth::DevicePoll, String> {
    Ok(pomelo_core::auth::poll_device(client_id.trim(), &device_code).await)
}

/// 弹出登录窗口。用微软公开的 Minecraft 客户端完成授权，用户不用填任何代码。
#[tauri::command]
async fn ms_browser_login(app: tauri::AppHandle) -> Result<pomelo_core::auth::BrowserSession, String> {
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
        return Err("已取消登录".into());
    }
    let code = pomelo_core::auth::msa_code_from_redirect(&redirected).map_err(|e| e.to_string())?;
    pomelo_core::auth::finish_msa_code(&code).await.map_err(|e| e.to_string())
}

/// 导出求助包：日志 + 实例元数据 + 模组清单（脱敏：不含令牌）
#[tauri::command]
fn export_help_pack(state: State<AppState>, id: String) -> Result<String, String> {
    let store = store_of(&state);
    let inst = store.load(&id).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let dir = state.store.root.join("help").join(format!("{}-{}", id, stamp));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let log = store.log_path(&id);
    if log.exists() {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        // 脱敏：accessToken / uuid 之外的敏感串打码
        let redacted = text
            .replace(&inst.name, "<player>")
            .lines()
            .map(|l| {
                if l.contains("accessToken") || l.contains("access_token") {
                    "<redacted token line>".to_string()
                } else {
                    l.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(dir.join("latest.log"), redacted).map_err(|e| e.to_string())?;
    }
    let capture = store.game_dir(&id).join("logs").join("launcher.log");
    if capture.exists() {
        let _ = std::fs::copy(&capture, dir.join("launcher.log"));
    }
    let mut meta = serde_json::to_value(&inst).map_err(|e| e.to_string())?;
    if let Some(obj) = meta.as_object_mut() {
        obj.remove("java_path");
    }
    std::fs::write(dir.join("instance.json"), serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let mods_dir = store.game_dir(&id).join("mods");
    let mut listing = String::new();
    if let Ok(entries) = std::fs::read_dir(&mods_dir) {
        for e in entries.flatten() {
            listing.push_str(&e.file_name().to_string_lossy());
            listing.push('\n');
        }
    }
    std::fs::write(dir.join("mods.txt"), listing).map_err(|e| e.to_string())?;
    Ok(dir.display().to_string())
}

#[tauri::command]
fn add_offline_account(state: State<AppState>, name: String, skin: Option<String>) -> Result<Vec<StoredAccount>, String> {
    let name = name.trim().to_string();
    if name.chars().count() < 3 {
        return Err("昵称至少 3 个字符".into());
    }
    if name.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
        return Err("Minecraft 通常不能使用中文作为游戏名，请改用英文字母、数字或下划线".into());
    }
    let mut accounts = load_accounts(&state.store.root).map_err(|e| e.to_string())?;
    if accounts.iter().any(|a| a.name == name) {
        return Err("该昵称已存在".into());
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
    });
    save_accounts(&state.store.root, &accounts).map_err(|e| e.to_string())?;
    Ok(accounts)
}

#[tauri::command]
fn remove_account(state: State<AppState>, uuid: String) -> Result<Vec<StoredAccount>, String> {
    let mut accounts = load_accounts(&state.store.root).map_err(|e| e.to_string())?;
    accounts.retain(|a| a.uuid != uuid);
    save_accounts(&state.store.root, &accounts).map_err(|e| e.to_string())?;
    Ok(accounts)
}

/* ---------------- 实例内容 ---------------- */

#[derive(Serialize)]
struct ModInfo {
    name: String,
    enabled: bool,
    bytes: u64,
}

#[derive(Serialize)]
struct SaveInfo {
    folder: String,
    name: String,
    modified_secs: u64,
}

#[derive(Serialize)]
struct ServerInfo {
    name: String,
    ip: String,
}

#[derive(Serialize)]
struct InstanceContent {
    mods: Vec<ModInfo>,
    resourcepacks: Vec<String>,
    shaders: Vec<String>,
    saves: Vec<SaveInfo>,
    screenshots: Vec<String>,
    servers: Vec<ServerInfo>,
}

#[tauri::command]
fn list_instance_content(state: State<AppState>, id: String) -> Result<InstanceContent, String> {
    let game = state.store.game_dir(&id);
    Ok(InstanceContent {
        mods: pomelo_core::content::list_mods(&game)
            .into_iter()
            .map(|m| ModInfo { name: m.name, enabled: m.enabled, bytes: m.bytes })
            .collect(),
        resourcepacks: pomelo_core::content::list_named_files(&game.join("resourcepacks")),
        shaders: pomelo_core::content::list_named_files(&game.join("shaderpacks")),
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
fn set_mod_enabled(state: State<AppState>, id: String, name: String, enabled: bool) -> Result<(), String> {
    pomelo_core::content::set_mod_enabled(&state.store.game_dir(&id), &name, enabled).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_mod(state: State<AppState>, id: String, name: String) -> Result<(), String> {
    pomelo_core::content::delete_mod(&state.store.game_dir(&id), &name).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_save(state: State<AppState>, id: String, folder: String) -> Result<(), String> {
    pomelo_core::content::delete_save(&state.store.game_dir(&id), &folder).map_err(|e| e.to_string())
}

#[tauri::command]
fn backup_save(state: State<AppState>, id: String, folder: String) -> Result<String, String> {
    let dest = pomelo_core::content::backup_save(
        &state.store.instance_dir(&id),
        &state.store.game_dir(&id),
        &folder,
    )
    .map_err(|e| e.to_string())?;
    Ok(dest.display().to_string())
}

#[tauri::command]
fn add_game_server(state: State<AppState>, id: String, name: String, address: String) -> Result<(), String> {
    let game = state.store.game_dir(&id);
    let mut list = pomelo_core::content::list_servers(&game);
    let address = address.trim().to_string();
    if address.is_empty() {
        return Err("地址不能为空".into());
    }
    list.push(pomelo_core::content::ServerEntry { name: name.trim().to_string(), ip: address });
    pomelo_core::content::save_servers(&game, &list).map_err(|e| e.to_string())
}

#[tauri::command]
fn remove_game_server(state: State<AppState>, id: String, address: String) -> Result<(), String> {
    let game = state.store.game_dir(&id);
    let list: Vec<_> = pomelo_core::content::list_servers(&game)
        .into_iter()
        .filter(|s| s.ip != address)
        .collect();
    pomelo_core::content::save_servers(&game, &list).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct DepInfo {
    slug: String,
    title: String,
}

#[tauri::command]
async fn list_mod_deps(version_id: String) -> Result<Vec<DepInfo>, String> {
    let list = pomelo_core::modrinth::required_projects(version_id.trim())
        .await
        .map_err(|e| e.to_string())?;
    Ok(list.into_iter().map(|d| DepInfo { slug: d.slug, title: d.title }).collect())
}

#[derive(Serialize)]
struct YggPreview {
    name: String,
    url: String,
    insecure: bool,
}

#[tauri::command]
async fn preview_yggdrasil_drop(text: String) -> Result<YggPreview, String> {
    let found = pomelo_core::yggdrasil::describe_drop(&text).await.map_err(|e| e.to_string())?;
    Ok(YggPreview { name: found.server_name, url: found.api_root, insecure: found.insecure })
}

#[tauri::command]
fn list_yggdrasil_servers(state: State<AppState>) -> Vec<pomelo_core::yggdrasil::YggServerRecord> {
    pomelo_core::yggdrasil::load_servers(&state.store.root)
}

#[tauri::command]
fn remember_yggdrasil_server(state: State<AppState>, name: String, url: String) -> Result<Vec<pomelo_core::yggdrasil::YggServerRecord>, String> {
    pomelo_core::yggdrasil::remember_server(&state.store.root, &name, &url).map_err(|e| e.to_string())
}

#[tauri::command]
async fn yggdrasil_login(api: String, username: String, password: String) -> Result<StoredAccount, String> {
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
        yggdrasil: Some(api.trim().trim_end_matches('/').to_string()),
    })
}

#[tauri::command]
fn set_net_direct(direct: bool) {
    pomelo_downloader::set_direct(direct);
    pomelo_core::set_direct(direct);
}

#[tauri::command]
fn probe_game_server(address: String) -> Result<u64, String> {
    let addr = parse_server_addr(&address)?;
    let start = std::time::Instant::now();
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(3))
        .map_err(|e| format!("连不上 {address}：{e}"))?;
    Ok(start.elapsed().as_millis() as u64)
}

fn parse_server_addr(address: &str) -> Result<std::net::SocketAddr, String> {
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

#[tauri::command]
fn open_instance_dir(state: State<AppState>, id: String) -> Result<(), String> {
    let dir = state.store.game_dir(&id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        std::process::Command::new("explorer").arg(&dir).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(&dir).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(&dir).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

/* ---------------- 日志 ---------------- */

#[tauri::command]
fn read_log(state: State<AppState>, id: String, max_lines: usize) -> Result<String, String> {
    // 优先启动器捕获（含 JVM 早期 stderr），否则 MC 自身 latest.log
    let capture = state.store.game_dir(&id).join("logs").join("launcher.log");
    let mut path = capture;
    if std::fs::metadata(&path).map(|m| m.len() == 0).unwrap_or(true) {
        path = state.store.log_path(&id);
    }
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines.clamp(10, 5000));
    Ok(lines[start..].join("\n"))
}

fn main() {
    let store = InstanceStore::new(InstanceStore::default_root());
    std::fs::create_dir_all(&store.root).ok();
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState { store, game: Arc::new(Mutex::new(None)) })
        .invoke_handler(tauri::generate_handler![
            system_info,
            list_java,
            list_versions,
            list_loader_versions,
            list_instances,
            game_running,
            stop_game,
            create_instance,
            update_instance,
            delete_instance,
            open_data_dir,
            open_instance_dir,
            list_instance_content,
            set_mod_enabled,
            delete_mod,
            install_instance,
            install_mod,
            list_mod_versions,
            search_curseforge,
            search_modrinth,
            list_curse_files,
            install_curse_file,
            import_mrpack,
            delete_save,
            backup_save,
            add_game_server,
            remove_game_server,
            probe_game_server,
            set_net_direct,
            list_mod_deps,
            yggdrasil_login,
            preview_yggdrasil_drop,
            list_yggdrasil_servers,
            remember_yggdrasil_server,
            launch_instance,
            list_accounts,
            add_offline_account,
            remove_account,
            save_account,
            get_ms_client_id,
            set_ms_client_id,
            ms_device_code,
            ms_browser_login,
            ms_poll,
            export_help_pack,
            read_log
        ])
        .run(tauri::generate_context!())
        .expect("error while running PomeloLauncher");
}
