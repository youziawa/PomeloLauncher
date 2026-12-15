#![windows_subsystem = "windows"]

//! PomeloLauncher 桌面外壳（Tauri 2）
//!
//! 业务逻辑全部在 `pomelo-core` / `pomelo-downloader`，本层只做薄封装与事件桥接。

mod credentials;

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

struct AppState {
    store: InstanceStore,
    data_root: PathBuf,
    game: Arc<Mutex<Option<Child>>>,
    tasks: Arc<Mutex<HashMap<String, DownloadControl>>>,
    launch_cancel: Arc<AtomicBool>,
    installing_instances: Arc<Mutex<HashSet<String>>>,
    installer_active: Arc<AtomicUsize>,
}

struct InstallingGuard {
    set: Arc<Mutex<HashSet<String>>>,
    id: String,
}

impl Drop for InstallingGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.set.lock() {
            guard.remove(&self.id);
        }
    }
}

fn register_installing(state: &AppState, id: &str) -> InstallingGuard {
    if let Ok(mut guard) = state.installing_instances.lock() {
        guard.insert(id.to_string());
    }
    InstallingGuard {
        set: state.installing_instances.clone(),
        id: id.to_string(),
    }
}

struct InstallerActiveGuard {
    counter: Arc<AtomicUsize>,
}

impl Drop for InstallerActiveGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::SeqCst);
    }
}

fn enter_official_installer(counter: &Arc<AtomicUsize>) -> InstallerActiveGuard {
    counter.fetch_add(1, Ordering::SeqCst);
    InstallerActiveGuard {
        counter: counter.clone(),
    }
}

struct TaskGuard {
    tasks: Arc<Mutex<HashMap<String, DownloadControl>>>,
    id: String,
}

impl Drop for TaskGuard {
    fn drop(&mut self) {
        if let Ok(mut map) = self.tasks.lock() {
            map.remove(&self.id);
        }
    }
}

fn register_task(state: &AppState, task_id: Option<String>) -> (Option<String>, DownloadControl, Option<TaskGuard>) {
    let clean = task_id.and_then(|s| {
        let trimmed = s.trim().to_string();
        if trimmed.is_empty() { None } else { Some(trimmed) }
    });
    let ctrl = DownloadControl::new();
    let guard = clean.as_ref().map(|id| {
        if let Ok(mut map) = state.tasks.lock() {
            map.insert(id.clone(), ctrl.clone());
        }
        TaskGuard {
            tasks: state.tasks.clone(),
            id: id.clone(),
        }
    });
    (clean, ctrl, guard)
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
    #[serde(skip_serializing_if = "Option::is_none")]
    task_id: Option<String>,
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

#[derive(Serialize, Clone)]
struct GameExitPayload {
    code: i32,
    instance_id: String,
    duration_secs: u64,
    diagnosis: Option<Diagnosis>,
}

#[derive(Serialize, Clone)]
struct LaunchProgressPayload {
    instance_id: String,
    step: u8,
    total: u8,
    percent: u8,
    phase: String,
    message: String,
}

fn emit_launch_progress(
    app: &tauri::AppHandle,
    instance_id: &str,
    step: u8,
    percent: u8,
    phase: &str,
    message: impl Into<String>,
) {
    let _ = app.emit(
        "launch-progress",
        LaunchProgressPayload {
            instance_id: instance_id.to_string(),
            step,
            total: 6,
            percent,
            phase: phase.to_string(),
            message: message.into(),
        },
    );
}

#[tauri::command]
fn cancel_launch(state: State<'_, AppState>) {
    state.launch_cancel.store(true, Ordering::SeqCst);
    if let Ok(mut guard) = state.game.lock() {
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
        }
    }
}

#[derive(Serialize, Clone)]
struct VerifyReport {
    ok: bool,
    missing: usize,
    total: usize,
    details: Vec<String>,
}

fn store_of(state: &AppState) -> InstanceStore {
    pomelo_core::folders::active_store(&state.store.root)
}

fn apply_net_from_cfg(cfg: &AppConfig) {
    let mirror = if cfg.source == "custom" {
        Some(cfg.custom_mirror.as_str())
    } else {
        None
    };
    pomelo_core::set_net_config(&cfg.proxy, &cfg.proxy_url, mirror);
    pomelo_downloader::set_net_config(&cfg.proxy, &cfg.proxy_url, mirror);
}

fn validate_safe_file(name: &str) -> Result<String, String> {
    pomelo_core::content::safe_file_name(name)
        .map(str::to_string)
        .ok_or_else(|| format!("远端返回了不安全的文件名：{name}"))
}

#[tauri::command]
fn system_info(state: State<AppState>) -> SystemInfo {
    SystemInfo {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        data_root: state.data_root.display().to_string(),
        platform: std::env::consts::OS.to_string(),
        desktop_core: true,
    }
}

/* ---------------- 配置与缓存 ---------------- */

#[tauri::command]
fn load_config(state: State<AppState>) -> AppConfig {
    let cfg = pomelo_core::config::load_config(&state.data_root);
    apply_net_from_cfg(&cfg);
    cfg
}

#[tauri::command]
fn save_config(state: State<AppState>, config: AppConfig) -> Result<AppConfig, String> {
    pomelo_core::config::save_config(&state.data_root, &config).map_err(|e| e.to_string())?;
    let saved = pomelo_core::config::load_config(&state.data_root);
    apply_net_from_cfg(&saved);
    Ok(saved)
}

#[tauri::command]
fn export_config(app: tauri::AppHandle, state: State<AppState>) -> Result<String, String> {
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
fn import_config(app: tauri::AppHandle, state: State<AppState>) -> Result<AppConfig, String> {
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
fn get_cache_stats(state: State<AppState>) -> CacheStats {
    let store = store_of(&state);
    pomelo_core::config::cache_stats(&state.data_root, &store.shared_dir())
}

#[tauri::command]
fn get_system_memory() -> pomelo_core::config::SystemMemoryStats {
    pomelo_core::config::query_system_memory()
}

#[tauri::command]
fn clear_cache(state: State<AppState>) -> Result<u64, String> {
    let store = store_of(&state);
    pomelo_core::config::clear_temp_cache(&state.data_root, &store.shared_dir()).map_err(|e| e.to_string())
}

/* ---------------- 壁纸 ---------------- */

#[tauri::command]
fn pick_wallpaper(app: tauri::AppHandle, state: State<AppState>) -> Result<String, String> {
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
fn pick_wallpaper_folder(app: tauri::AppHandle, state: State<AppState>) -> Result<String, String> {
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
fn read_wallpaper(state: State<AppState>) -> Option<String> {
    pomelo_core::config::read_wallpaper_data_url(&state.data_root)
}

#[tauri::command]
fn clear_wallpaper(state: State<AppState>) -> Result<(), String> {
    pomelo_core::config::clear_custom_wallpaper(&state.data_root).map_err(|e| e.to_string())
}

/* ---------------- 下载任务控制 ---------------- */

#[tauri::command]
fn pause_download_task(state: State<AppState>, task_id: String) -> bool {
    if let Ok(map) = state.tasks.lock() {
        if let Some(ctrl) = map.get(&task_id) {
            ctrl.pause();
            return true;
        }
    }
    false
}

#[tauri::command]
fn resume_download_task(state: State<AppState>, task_id: String) -> bool {
    if let Ok(map) = state.tasks.lock() {
        if let Some(ctrl) = map.get(&task_id) {
            ctrl.resume();
            return true;
        }
    }
    false
}

#[tauri::command]
fn cancel_download_task(state: State<AppState>, task_id: String) -> bool {
    if let Ok(map) = state.tasks.lock() {
        if let Some(ctrl) = map.get(&task_id) {
            ctrl.cancel();
            return true;
        }
    }
    false
}

/* ---------------- Java ---------------- */

#[tauri::command]
fn list_java(state: State<AppState>) -> Vec<JavaRuntime> {
    scan_java_with_root(&state.data_root)
}

#[tauri::command]
fn rescan_java_cmd(state: State<AppState>) -> Vec<JavaRuntime> {
    rescan_java(Some(&state.data_root))
}

#[derive(Serialize)]
struct AddJavaResult {
    added: JavaRuntime,
    runtimes: Vec<JavaRuntime>,
}

#[tauri::command]
fn pick_and_add_java(app: tauri::AppHandle, state: State<AppState>) -> Result<AddJavaResult, String> {
    use tauri_plugin_dialog::DialogExt;
    let mut dlg = app.dialog().file().set_title("选择 Java 可执行文件 (javaw.exe / java.exe)");
    #[cfg(windows)]
    {
        dlg = dlg.add_filter("Java 可执行文件", &["exe"]);
    }
    let Some(file) = dlg.blocking_pick_file() else {
        return Err("已取消".into());
    };
    let path = file.into_path().map_err(|_| "无效的 Java 路径".to_string())?;
    let (added, runtimes) =
        pomelo_core::java::add_custom_java(&state.data_root, &path).map_err(|e| e.to_string())?;
    Ok(AddJavaResult { added, runtimes })
}

#[tauri::command]
fn add_java_path(state: State<AppState>, path: String) -> Result<AddJavaResult, String> {
    let trimmed = path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("请输入 Java 路径".into());
    }
    let (added, runtimes) =
        pomelo_core::java::add_custom_java(&state.data_root, std::path::Path::new(trimmed))
            .map_err(|e| e.to_string())?;
    Ok(AddJavaResult { added, runtimes })
}

#[tauri::command]
fn remove_custom_java_cmd(state: State<AppState>, path: String) -> Result<Vec<JavaRuntime>, String> {
    pomelo_core::java::remove_custom_java(&state.data_root, std::path::Path::new(path.trim()))
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct ZuluPackageView {
    #[serde(flatten)]
    pkg: pomelo_core::runtime::ZuluPackage,
    installed_managed: bool,
    managed_path: Option<String>,
    system_installed: bool,
    system_version: Option<String>,
}

#[tauri::command]
async fn list_zulu_packages(
    state: State<'_, AppState>,
    package_type: Option<String>,
) -> Result<Vec<ZuluPackageView>, String> {
    let pkg_type = pomelo_core::runtime::normalize_zulu_pkg_type(
        package_type.as_deref().unwrap_or("jdk"),
    );
    let pkgs = pomelo_core::runtime::list_zulu_packages(pkg_type)
        .await
        .map_err(|e| e.to_string())?;
    let root = state.data_root.clone();
    let runtimes = scan_java_with_root(&root);
    let views = pkgs
        .into_iter()
        .map(|pkg| {
            let dir = pomelo_core::runtime::zulu_install_dir(&root, pkg.major, &pkg.package_type);
            let managed_bin = pomelo_core::runtime::find_java(&dir);
            let installed_managed = managed_bin.is_some();
            let managed_path = managed_bin.map(|p| p.display().to_string());
            let sys_rt = runtimes.iter().find(|r| r.major == pkg.major);
            ZuluPackageView {
                pkg,
                installed_managed,
                managed_path,
                system_installed: sys_rt.is_some(),
                system_version: sys_rt.map(|r| r.full_version.clone()),
            }
        })
        .collect();
    Ok(views)
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
async fn install_zulu_java(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    major: u32,
    package_type: String,
    package_uuid: String,
    download_url: String,
    file_name: String,
    task_id: Option<String>,
) -> Result<String, String> {
    if !download_url.starts_with("https://") {
        return Err("Zulu 下载地址必须为 HTTPS".into());
    }
    let safe_name = validate_safe_file(&file_name)?;
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let pkg_norm = pomelo_core::runtime::normalize_zulu_pkg_type(&package_type).to_string();
    let root = state.data_root.clone();
    let dl_dir = root.join("java").join(".downloads");
    std::fs::create_dir_all(&dl_dir).map_err(|e| e.to_string())?;
    let zip_path = dl_dir.join(&safe_name);

    let _ = app.emit(
        "install-progress",
        InstallProgress {
            task_id: tid.clone(),
            phase: "resolve".into(),
            current: 0,
            total: 1,
            bytes: 0,
            message: format!("获取 Zulu Java {major} ({}) 校验信息…", pkg_norm.to_uppercase()),
        },
    );
    let (sha256, approx_size) = pomelo_core::runtime::fetch_zulu_package_detail(&package_uuid)
        .await
        .unwrap_or((None, None));

    // 注意：Azul Metadata API 返回的 size 是取整到千位的近似值（如 211168000 vs CDN 实际 211168365），
    // 不能传给 DownloadItem.size 做精确字节比对，否则 finish_part 会必败删包；
    // 完整度由 HTTP Content-Length + 下方 SHA-256 + ZIP 中央目录三重校验保障，approx_size 仅用于进度估算。
    let item = DownloadItem {
        url: download_url,
        target: zip_path.clone(),
        sha1: None,
        size: None,
    };
    let app_dl = app.clone();
    let tid_dl = tid.clone();
    let pkg_upper = pkg_norm.to_uppercase();
    let last_emit = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let dl_res = Downloader::new(false, 1)
        .download_controlled_with_progress(&item, &ctrl, move |bytes, _| {
            let prev = last_emit.load(std::sync::atomic::Ordering::Relaxed);
            if bytes.saturating_sub(prev) < 262_144 {
                return;
            }
            if last_emit
                .compare_exchange(
                    prev,
                    bytes,
                    std::sync::atomic::Ordering::Relaxed,
                    std::sync::atomic::Ordering::Relaxed,
                )
                .is_err()
            {
                return;
            }
            let pct = match approx_size {
                Some(total_bytes) if total_bytes > 0 => {
                    ((bytes.saturating_mul(95)) / total_bytes).clamp(1, 95) as usize
                }
                _ => 50,
            };
            let _ = app_dl.emit(
                "install-progress",
                InstallProgress {
                    task_id: tid_dl.clone(),
                    phase: "download".into(),
                    current: pct,
                    total: 100,
                    bytes,
                    message: format!("下载 Zulu Java {major} ({pkg_upper})"),
                },
            );
        })
        .await;

    match dl_res {
        Ok(_) => {}
        Err(DlError::Cancelled) => {
            let _ = std::fs::remove_file(&zip_path);
            let _ = std::fs::remove_file(pomelo_downloader::part_path(&zip_path));
            return Err(DlError::Cancelled.to_string());
        }
        Err(e) => {
            let _ = std::fs::remove_file(&zip_path);
            return Err(format!("下载 Zulu 压缩包失败：{e}"));
        }
    }
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    if ctrl.is_cancelled() {
        let _ = std::fs::remove_file(&zip_path);
        let _ = std::fs::remove_file(pomelo_downloader::part_path(&zip_path));
        return Err(DlError::Cancelled.to_string());
    }

    if let Some(expected) = sha256.as_deref() {
        let _ = app.emit(
            "install-progress",
            InstallProgress {
                task_id: tid.clone(),
                phase: "resolve".into(),
                current: 96,
                total: 100,
                bytes: 0,
                message: format!("校验 Zulu Java {major} SHA-256…"),
            },
        );
        let ok = pomelo_core::runtime::verify_file_sha256(&zip_path, expected)
            .map_err(|e| e.to_string())?;
        if !ok {
            let _ = std::fs::remove_file(&zip_path);
            return Err("Zulu 压缩包 SHA-256 校验失败，请重试".into());
        }
    }
    if !pomelo_downloader::is_valid_zip_archive(&zip_path) {
        let _ = std::fs::remove_file(&zip_path);
        return Err("下载的 Zulu 压缩包已损坏，请重试".into());
    }

    let _ = app.emit(
        "install-progress",
        InstallProgress {
            task_id: tid.clone(),
            phase: "resolve".into(),
            current: 98,
            total: 100,
            bytes: 0,
            message: format!("正在解压 Zulu Java {major}…"),
        },
    );
    let target_dir = pomelo_core::runtime::zulu_install_dir(&root, major, &pkg_norm);
    let zip_for_extract = zip_path.clone();
    let bin = tauri::async_runtime::spawn_blocking(move || {
        pomelo_core::runtime::extract_zulu_zip(&zip_for_extract, &target_dir)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&zip_path);
    let _ = rescan_java(Some(&root));
    Ok(bin.display().to_string())
}

#[tauri::command]
fn uninstall_zulu_java(
    state: State<AppState>,
    major: u32,
    package_type: String,
) -> Result<(), String> {
    pomelo_core::runtime::uninstall_zulu(&state.data_root, major, &package_type)
        .map_err(|e| e.to_string())?;
    let _ = rescan_java(Some(&state.data_root));
    Ok(())
}

#[tauri::command]
fn open_zulu_dir(
    state: State<AppState>,
    major: u32,
    package_type: String,
) -> Result<(), String> {
    let dir = pomelo_core::runtime::zulu_install_dir(&state.data_root, major, &package_type);
    if !dir.exists() {
        return Err("该 Zulu 运行时尚未安装".into());
    }
    open_path(&dir)
}

/* ---------------- 实例与游戏文件夹 ---------------- */

#[derive(Serialize)]
struct InstanceView {
    #[serde(flatten)]
    inst: Instance,
    mods_count: usize,
    has_custom_icon: bool,
}

fn cfg_of(state: &AppState) -> AppConfig {
    pomelo_core::config::load_config(&state.data_root)
}

fn to_instance_view_with_cache(
    store: &InstanceStore,
    cfg: &AppConfig,
    inst: Instance,
    mods_cache: &mut std::collections::HashMap<PathBuf, usize>,
) -> InstanceView {
    let gdir = store.game_dir_with_config(&inst, cfg);
    let mods_count = *mods_cache
        .entry(gdir.clone())
        .or_insert_with(|| pomelo_core::content::count_mods(&gdir));
    let has_custom_icon = store.icon_path(&inst.id).is_file();
    InstanceView { inst, mods_count, has_custom_icon }
}

fn to_instance_view(store: &InstanceStore, cfg: &AppConfig, inst: Instance) -> InstanceView {
    let mut cache = std::collections::HashMap::new();
    to_instance_view_with_cache(store, cfg, inst, &mut cache)
}

#[tauri::command]
async fn list_instances(state: State<'_, AppState>) -> Result<Vec<InstanceView>, String> {
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    let installing: HashSet<String> = state
        .installing_instances
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let busy = state.installer_active.load(Ordering::SeqCst) > 0 || !installing.is_empty();
    tokio::task::spawn_blocking(move || {
        if !busy {
            let _ = pomelo_core::folders::adopt_versions(&store);
        }
        let mut list = store.list();
        let mut mods_cache = std::collections::HashMap::new();
        let mut out = Vec::with_capacity(list.len());
        for inst in &mut list {
            if installing.contains(&inst.id) {
                continue;
            }
            store.adopt_legacy_if_needed(inst);
            inst.installed = is_installed(&store, inst);
            out.push(to_instance_view_with_cache(&store, &cfg, inst.clone(), &mut mods_cache));
        }
        out
    })
    .await
    .map_err(|e| e.to_string())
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
    task_id: Option<String>,
) -> Result<Instance, String> {
    let (task_id, ctrl, _guard) = register_task(&state, task_id);
    let cfg = pomelo_core::config::load_config(&state.data_root);
    let store = store_of(&state);
    let mut inst = store
        .create(&name, &version, &loader, isolation.as_deref().unwrap_or(&cfg.isolation))
        .map_err(|e| e.to_string())?;
    let _inst_guard = register_installing(&state, &inst.id);
    inst.memory_mb = cfg.memory;
    inst.auto_memory = Some(cfg.auto_memory);
    inst.gc = Some(cfg.default_gc.clone());
    inst.loader_version = loader_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Err(e) = materialize_loader(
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
    .await
    {
        let _ = store.delete_version(&inst.id);
        return Err(e);
    }
    if with_api.unwrap_or(false) && (loader == "fabric" || loader == "quilt") {
        let slug = if loader == "quilt" { "qsl" } else { "fabric-api" };
        install_slug(&store, &cfg, &inst, slug, &loader, &ctrl)
            .await
            .map_err(|e| format!("实例已创建，但前置库下载失败：{e}"))?;
    }
    Ok(store.load(&inst.id).unwrap_or(inst))
}

async fn load_vanilla_json_for(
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

async fn materialize_loader(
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
async fn change_instance_loader(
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

async fn install_slug(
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
fn update_instance(
    state: State<AppState>,
    id: String,
    uses_global: Option<bool>,
    memory_mb: Option<u32>,
    auto_memory: Option<bool>,
    java_path: Option<String>,
    isolation: Option<String>,
    custom_game_dir: Option<String>,
    favorite: Option<bool>,
    tag: Option<String>,
    gc: Option<String>,
    jvm_args: Option<String>,
    window_width: Option<u32>,
    window_height: Option<u32>,
    fullscreen: Option<bool>,
    auto_server: Option<String>,
    last_account_id: Option<String>,
) -> Result<InstanceView, String> {
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    let mut inst = store.load(&id).map_err(|e| e.to_string())?;
    let was_global = inst.uses_global;
    if let Some(ug) = uses_global {
        if was_global && !ug {
            // 从全局设置切换为版本特定设置时，继承当前全局配置作为初始值（与 HMCL 一致）
            inst.isolation = pomelo_core::instance::normalize_isolation(&cfg.isolation);
            inst.custom_game_dir = if cfg.custom_game_dir.trim().is_empty() {
                None
            } else {
                Some(cfg.custom_game_dir.trim().to_string())
            };
            if inst.auto_memory.is_none() {
                inst.auto_memory = Some(cfg.auto_memory);
            }
            if inst.memory_mb == 4096 && cfg.memory != 4096 {
                inst.memory_mb = cfg.memory;
            }
            if inst.gc.is_none() {
                inst.gc = Some(cfg.default_gc.clone());
            }
            if inst.java_path.is_none() && !cfg.java_path.trim().is_empty() {
                inst.java_path = Some(cfg.java_path.clone());
            }
            if inst.jvm_args.is_none() && !cfg.jvm_args.trim().is_empty() {
                inst.jvm_args = Some(cfg.jvm_args.clone());
            }
            if inst.window_width.is_none() && cfg.window_width >= 320 {
                inst.window_width = Some(cfg.window_width);
            }
            if inst.window_height.is_none() && cfg.window_height >= 240 {
                inst.window_height = Some(cfg.window_height);
            }
            if !inst.fullscreen && cfg.fullscreen {
                inst.fullscreen = true;
            }
            if inst.auto_server.is_none() && !cfg.auto_server.trim().is_empty() {
                inst.auto_server = Some(cfg.auto_server.clone());
            }
        }
        inst.uses_global = ug;
    }
    if let Some(m) = memory_mb {
        inst.memory_mb = m.clamp(512, 65536);
    }
    if let Some(am) = auto_memory {
        inst.auto_memory = Some(am);
    }
    if let Some(j) = java_path {
        inst.java_path = if j.trim().is_empty() { None } else { Some(j) };
    }
    if let Some(mode) = isolation {
        inst.isolation = pomelo_core::instance::normalize_isolation(&mode);
    }
    if let Some(cdir) = custom_game_dir {
        inst.custom_game_dir = if cdir.trim().is_empty() { None } else { Some(cdir.trim().to_string()) };
    }
    if let Some(fav) = favorite {
        inst.favorite = fav;
    }
    if let Some(t) = tag {
        inst.tag = if t.trim().is_empty() { None } else { Some(t.trim().to_string()) };
    }
    if let Some(g) = gc {
        inst.gc = if g.trim().is_empty() { None } else { Some(g.trim().to_string()) };
    }
    if let Some(args) = jvm_args {
        inst.jvm_args = if args.trim().is_empty() { None } else { Some(args) };
    }
    if let Some(w) = window_width {
        inst.window_width = if w == 0 { None } else { Some(w) };
    }
    if let Some(h) = window_height {
        inst.window_height = if h == 0 { None } else { Some(h) };
    }
    if let Some(fs) = fullscreen {
        inst.fullscreen = fs;
    }
    if let Some(srv) = auto_server {
        inst.auto_server = if srv.trim().is_empty() { None } else { Some(srv.trim().to_string()) };
    }
    if let Some(acc_id) = last_account_id {
        inst.last_account_id = if acc_id.trim().is_empty() { None } else { Some(acc_id.trim().to_string()) };
    }
    store.save(&inst).map_err(|e| e.to_string())?;
    store.ensure_layout_with_config(&inst, &cfg).map_err(|e| e.to_string())?;
    Ok(to_instance_view(&store, &cfg, inst))
}

#[tauri::command]
fn rename_instance(state: State<AppState>, id: String, name: String) -> Result<Instance, String> {
    if game_running(state.clone()).is_some() {
        return Err("游戏正在运行，请关闭游戏后再重命名实例".into());
    }
    store_of(&state).rename(&id, &name).map_err(|e| e.to_string())
}

#[tauri::command]
async fn clone_instance(
    state: State<'_, AppState>,
    id: String,
    name: String,
    include_saves: Option<bool>,
) -> Result<Instance, String> {
    let store = store_of(&state);
    let inc = include_saves.unwrap_or(false);
    tokio::task::spawn_blocking(move || store.clone_instance(&id, &name, inc))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn verify_instance(state: State<'_, AppState>, id: String) -> Result<VerifyReport, String> {
    let store = store_of(&state);
    let inst = store.load(&id).map_err(|e| e.to_string())?;
    let cfg = pomelo_core::config::load_config(&state.data_root);
    let manifest_url = if cfg.source != "official" {
        pomelo_core::meta::BMCLAPI_MANIFEST
    } else {
        pomelo_core::meta::OFFICIAL_MANIFEST
    };
    let launch_id = pomelo_core::instance::launch_id(&inst);
    let chain = pomelo_core::meta::load_version_chain(
        &store.versions_dir(),
        &launch_id,
        manifest_url,
    )
    .await
    .map_err(|e| e.to_string())?;
    let resolved = pomelo_core::meta::resolve_chain(&chain).map_err(|e| e.to_string())?;
    let env = pomelo_core::meta::Env::current();

    tokio::task::spawn_blocking(move || {
        let mut total = 0usize;
        let mut missing = 0usize;
        let mut details = Vec::new();
        let jar = store
            .versions_dir()
            .join(&resolved.jar_id)
            .join(format!("{}.jar", resolved.jar_id));
        total += 1;
        if !jar.is_file() || !pomelo_downloader::is_valid_zip_archive(&jar) {
            missing += 1;
            details.push(format!("缺少或损坏核心客户端：{}.jar", resolved.jar_id));
        }
        let check_lib_path = |p: &Path, expected_sha1: Option<&str>| -> bool {
            if !p.is_file() {
                return false;
            }
            if let Some(s) = expected_sha1 {
                if pomelo_downloader::sha1_file(p).map(|h| h != s).unwrap_or(true) {
                    return false;
                }
            } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("jar"))
                && !pomelo_downloader::is_valid_zip_archive(p)
            {
                return false;
            }
            true
        };
        for lib in pomelo_core::meta::classpath_libraries(&resolved, &env) {
            let art = pomelo_core::meta::artifact_of(lib);
            let rel = art
                .as_ref()
                .and_then(|a| a.path.clone())
                .or_else(|| pomelo_core::meta::library_path(&lib.name));
            if let Some(rel) = rel {
                total += 1;
                let p = store.libraries_dir().join(&rel);
                if !check_lib_path(&p, art.as_ref().and_then(|a| a.sha1.as_deref())) {
                    missing += 1;
                    if details.len() < 8 {
                        details.push(format!("缺少或损坏库：{rel}"));
                    }
                }
            }
        }
        for (_, art, _) in pomelo_core::meta::native_artifacts(&resolved, &env) {
            if let Some(rel) = &art.path {
                total += 1;
                let p = store.libraries_dir().join(rel);
                if !check_lib_path(&p, art.sha1.as_deref()) {
                    missing += 1;
                    if details.len() < 8 {
                        details.push(format!("缺少或损坏原生库：{rel}"));
                    }
                }
            }
        }
        if let Some(idx) = &resolved.asset_index {
            let idx_path = store.assets_dir().join("indexes").join(format!("{}.json", idx.id));
            total += 1;
            if let Ok(text) = std::fs::read_to_string(&idx_path) {
                if let Ok(asset_idx) = serde_json::from_str::<pomelo_core::meta::AssetIndex>(&text) {
                    for obj in asset_idx.objects.values() {
                        total += 1;
                        let p = store.assets_dir().join("objects").join(&obj.hash[0..2]).join(&obj.hash);
                        if !p.is_file() {
                            missing += 1;
                            if details.len() < 8 {
                                details.push(format!("缺少资产对象：{}", &obj.hash[..8]));
                            }
                        }
                    }
                }
            } else {
                missing += 1;
                details.push(format!("缺少资产索引：{}.json", idx.id));
            }
        }
        VerifyReport { ok: missing == 0, missing, total, details }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn repair_instance(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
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
        cfg.source != "official",
        cfg.concurrency,
        task_id.as_deref(),
        &ctrl,
        &state.installer_active,
    )
    .await
}

#[tauri::command]
async fn export_launch_script(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    account_uuid: String,
) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;
    let store = store_of(&state);
    let raw_inst = store.load(&id).map_err(|e| e.to_string())?;
    let cfg = pomelo_core::config::load_config(&state.data_root);
    let sys_mem = pomelo_core::config::query_system_memory();
    let mods_count = pomelo_core::content::count_mods(&store.game_dir_with_config(&raw_inst, &cfg));
    let (inst, eff_memory, _) = pomelo_core::config::resolve_effective_instance(&cfg, &raw_inst, &sys_mem, mods_count);
    let manifest_url = if cfg.source != "official" {
        pomelo_core::meta::BMCLAPI_MANIFEST
    } else {
        pomelo_core::meta::OFFICIAL_MANIFEST
    };
    let chain = pomelo_core::meta::load_version_chain(
        &store.versions_dir(),
        &pomelo_core::instance::launch_id(&inst),
        manifest_url,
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
    let java_path = match &inst.java_path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => {
            let runtimes = scan_java_with_root(&state.data_root);
            pomelo_core::java::select_java_major(&runtimes, required)
                .map(|r| r.path.clone())
                .unwrap_or_else(|_| PathBuf::from("java"))
        }
    };
    let own_jar = store.versions_dir().join(&resolved.id).join(format!("{}.jar", resolved.id));
    let root_jar = store.versions_dir().join(&resolved.jar_id).join(format!("{}.jar", resolved.jar_id));
    let client_jar = if own_jar.is_file() { own_jar } else { root_jar };
    let paths = pomelo_core::launch::LaunchPaths {
        game_dir: store.game_dir_for(&inst.id, &cfg),
        libraries_dir: store.libraries_dir(),
        assets_dir: store.assets_dir(),
        natives_dir: store.natives_dir(&resolved.id),
        client_jar,
    };
    let accounts = load_accounts(&state.data_root).map_err(|e| e.to_string())?;
    let stored = accounts.iter().find(|a| a.uuid == account_uuid).cloned();
    let session = match stored.as_ref().map(|a| a.kind.as_str()) {
        Some("microsoft") => pomelo_core::launch::SessionKind::Microsoft,
        Some("authlib") => pomelo_core::launch::SessionKind::Yggdrasil,
        _ => pomelo_core::launch::SessionKind::Offline,
    };
    let account = match stored {
        Some(a) => OfflineAccount { name: a.name, uuid: a.uuid, access_token: "TOKEN".into() },
        None => OfflineAccount::new("Player"),
    };
    let args = pomelo_core::launch::build_arguments(&resolved, &paths, &inst, &account, eff_memory, session, &env)
        .map_err(|e| e.to_string())?;
    let ext = if cfg!(windows) { "bat" } else { "sh" };
    let default_name = format!("launch-{}.{ext}", inst.id);
    let picked = app
        .dialog()
        .file()
        .set_title("导出启动脚本")
        .set_file_name(&default_name)
        .add_filter("启动脚本", &[ext])
        .blocking_save_file();
    let Some(file) = picked else { return Err("已取消".into()) };
    let out_path = file.into_path().map_err(|_| "无效路径".to_string())?;
    let script = pomelo_core::export::format_launch_script(&java_path, &args, &paths.game_dir, cfg!(windows));
    std::fs::write(&out_path, script).map_err(|e| e.to_string())?;
    Ok(out_path.display().to_string())
}

#[tauri::command]
async fn export_mrpack(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    include_mods: Option<bool>,
    include_config: Option<bool>,
    include_resourcepacks: Option<bool>,
    include_shaderpacks: Option<bool>,
) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;
    let store = store_of(&state);
    let inst = store.load(&id).map_err(|e| e.to_string())?;
    let game_dir = store.game_dir_for(&inst.id, &cfg_of(&state));
    let picked = app
        .dialog()
        .file()
        .set_title("导出为 .mrpack 整合包")
        .set_file_name(&format!("{}.mrpack", inst.id))
        .add_filter("Modrinth 整合包", &["mrpack"])
        .blocking_save_file();
    let Some(file) = picked else { return Err("已取消".into()) };
    let dest = file.into_path().map_err(|_| "无效路径".to_string())?;

    let mut dirs = Vec::new();
    if include_mods.unwrap_or(true) { dirs.push("mods"); }
    if include_config.unwrap_or(true) { dirs.push("config"); }
    if include_resourcepacks.unwrap_or(false) { dirs.push("resourcepacks"); }
    if include_shaderpacks.unwrap_or(false) { dirs.push("shaderpacks"); }

    let count = tokio::task::spawn_blocking(move || {
        pomelo_core::export::export_mrpack(&inst, &game_dir, &dest, &dirs).map(|c| (c, dest))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    Ok(format!("{}（打包 {} 个文件）", count.1.display(), count.0))
}

#[tauri::command]
async fn delete_instance(state: State<'_, AppState>, id: String) -> Result<(), String> {
    if state.game.lock().ok().and_then(|guard| guard.as_ref().map(|child| child.id())).is_some() {
        return Err("请先结束正在运行的游戏，再删除版本".into());
    }
    let store = store_of(&state);
    tokio::task::spawn_blocking(move || store.delete_version(&id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn open_data_dir(state: State<AppState>) -> Result<(), String> {
    let root = state.data_root.clone();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    open_path(&root)
}

#[tauri::command]
fn open_external_url(app: tauri::AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("仅支持打开 http/https 链接".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

fn open_path(dir: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer").arg(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

#[tauri::command]
async fn list_versions(kind: Option<String>, limit: Option<usize>) -> Result<Vec<VersionInfo>, String> {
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

async fn install_chain(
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
async fn install_instance(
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

async fn install_with_loader(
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
async fn run_official_installer(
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

/* ---------------- 资源中心与模组管理 ---------------- */

#[allow(clippy::too_many_arguments)]
#[tauri::command]
async fn install_mod(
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
async fn install_curse_dep(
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
    zh_name: Option<String>,
    summary: String,
    downloads: i64,
    icon_url: String,
    category: String,
    game_versions: Vec<String>,
    loaders: Vec<String>,
}

fn format_modrinth_loaders(categories: &[String]) -> Vec<String> {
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

fn recent_release_versions(versions: &[String]) -> Vec<String> {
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
async fn search_modrinth(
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
async fn search_curseforge(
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
struct ModUpdateInfo {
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
async fn check_mod_updates(state: State<'_, AppState>, id: String) -> Result<Vec<ModUpdateInfo>, String> {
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
async fn update_instance_mod(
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
fn install_dropped_content(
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
async fn import_dropped_modpack(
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
fn pick_and_install_mods(app: tauri::AppHandle, state: State<AppState>, id: String) -> Result<usize, String> {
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
async fn import_mrpack(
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
struct InstalledPackResult {
    instance_id: String,
    summary: String,
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
async fn install_online_modpack(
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

async fn import_modrinth_pack(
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

async fn import_curse_pack(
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
struct ModpackUpdateInfo {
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
struct ModpackUpdateResult {
    instance_id: String,
    removed_count: usize,
    updated_count: usize,
    new_version: String,
    summary: String,
}

#[tauri::command]
async fn check_modpack_update(state: State<'_, AppState>, id: String) -> Result<ModpackUpdateInfo, String> {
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
async fn update_modpack(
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

async fn import_multi_pack(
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

/* ---------------- 启动与进程守护 ---------------- */

#[allow(clippy::too_many_arguments)]
#[tauri::command]
async fn launch_instance(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    account_uuid: String,
    memory: u32,
    preflight: Option<bool>,
    server_override: Option<String>,
    visibility: Option<String>,
) -> Result<u32, String> {
    state.launch_cancel.store(false, Ordering::SeqCst);
    let check_cancel = || -> Result<(), String> {
        if state.launch_cancel.load(Ordering::SeqCst) {
            Err("已取消启动".into())
        } else {
            Ok(())
        }
    };

    emit_launch_progress(&app, &id, 1, 10, "preflight", "正在检查实例配置与内存环境…");
    let store = store_of(&state);
    let mut inst = store.load(&id).map_err(|e| e.to_string())?;
    let cfg = pomelo_core::config::load_config(&state.data_root);
    let _ = store.ensure_layout_with_config(&inst, &cfg);
    let sys_mem = pomelo_core::config::query_system_memory();
    let mods_count = pomelo_core::content::count_mods(&store.game_dir_with_config(&inst, &cfg));
    let (eff_inst, eff_memory, uses_global) =
        pomelo_core::config::resolve_effective_instance(&cfg, &inst, &sys_mem, mods_count);
    if inst.loader != "vanilla" {
        let lv = inst
            .launch_version
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("{} 加载器尚未安装完成，请先在实例页点击「安装」或「修复」", inst.loader))?;
        if !store.versions_dir().join(lv).join(format!("{lv}.json")).is_file() {
            return Err(format!("缺少加载器版本 JSON（{lv}.json），请点击「修复」补齐加载器"));
        }
    }
    check_cancel()?;

    emit_launch_progress(&app, &id, 2, 24, "version", "正在解析版本继承链与加载器清单…");
    let manifest_url = if cfg.source != "official" {
        pomelo_core::meta::BMCLAPI_MANIFEST
    } else {
        pomelo_core::meta::OFFICIAL_MANIFEST
    };
    let chain = pomelo_core::meta::load_version_chain(
        &store.versions_dir(),
        &pomelo_core::instance::launch_id(&inst),
        manifest_url,
    )
    .await
    .map_err(|e| e.to_string())?;
    let resolved = pomelo_core::meta::resolve_chain(&chain).map_err(|e| e.to_string())?;
    let env = pomelo_core::meta::Env::current();
    check_cancel()?;

    emit_launch_progress(&app, &id, 3, 42, "java", "正在匹配并校验 Java 运行时…");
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
    let java_path = match &eff_inst.java_path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => {
            let runtimes = scan_java_with_root(&state.data_root);
            match pomelo_core::java::select_java_major(&runtimes, required) {
                Ok(rt) if rt.major >= required => rt.path.clone(),
                _ => pomelo_core::runtime::ensure_runtime(&state.data_root, &component, required)
                    .await
                    .map_err(|e| e.to_string())?,
            }
        }
    };
    check_cancel()?;

    let own_jar = store.versions_dir().join(&resolved.id).join(format!("{}.jar", resolved.id));
    let root_jar = store.versions_dir().join(&resolved.jar_id).join(format!("{}.jar", resolved.jar_id));
    let client_jar = if own_jar.is_file() { own_jar } else { root_jar };
    let paths = pomelo_core::launch::LaunchPaths {
        game_dir: store.game_dir_for(&inst.id, &cfg),
        libraries_dir: store.libraries_dir(),
        assets_dir: store.assets_dir(),
        natives_dir: store.natives_dir(&resolved.id),
        client_jar,
    };
    let effective_mem = if eff_memory >= 512 { eff_memory } else { memory };
    if preflight.unwrap_or(true) {
        if effective_mem < 512 {
            return Err("内存低于 512MB，请在设置里调高后再启动".into());
        }
        let seen = scan_java_with_root(&state.data_root)
            .into_iter()
            .find(|j| j.path == java_path)
            .or_else(|| pomelo_core::java::probe_java(&java_path));
        if let Some(rt) = seen {
            if rt.major < required {
                return Err(format!("这个版本需要 Java {required}，当前是 Java {}", rt.major));
            }
        }
    }

    emit_launch_progress(&app, &id, 4, 58, "files", "正在校验依赖库与原生库完整性…");
    let mut repair_items: Vec<DownloadItem> = Vec::new();
    let mut broken_labels: Vec<String> = Vec::new();
    let client_ok = paths.client_jar.is_file() && pomelo_downloader::is_valid_zip_archive(&paths.client_jar);
    if !client_ok {
        if let Some(art) = resolved.downloads.as_ref().and_then(|d| d.client.as_ref()) {
            let target = store.versions_dir().join(&resolved.jar_id).join(format!("{}.jar", resolved.jar_id));
            let _ = std::fs::remove_file(&target);
            broken_labels.push(format!("{}.jar", resolved.jar_id));
            repair_items.push(DownloadItem {
                url: art.url.clone(),
                target,
                sha1: art.sha1.clone(),
                size: art.size,
            });
        } else {
            return Err(format!("客户端核心文件不存在或已损坏，请先安装或修复 {}", inst.mc_version));
        }
    }
    let check_jar_ok = |p: &Path| -> bool {
        if !p.is_file() {
            return false;
        }
        if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("jar")) {
            return pomelo_downloader::is_valid_zip_archive(p);
        }
        std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false)
    };
    for lib in pomelo_core::meta::classpath_libraries(&resolved, &env) {
        let art = pomelo_core::meta::artifact_of(lib);
        let rel = art
            .as_ref()
            .and_then(|a| a.path.clone())
            .or_else(|| pomelo_core::meta::library_path(&lib.name));
        let Some(rel) = rel else { continue };
        let target = store.libraries_dir().join(&rel);
        if !check_jar_ok(&target) {
            let _ = std::fs::remove_file(&target);
            if let Some(a) = art.filter(|a| !a.url.trim().is_empty()) {
                broken_labels.push(rel.clone());
                repair_items.push(DownloadItem {
                    url: a.url.clone(),
                    target,
                    sha1: a.sha1.clone(),
                    size: a.size,
                });
            } else {
                return Err(format!("依赖库缺失或损坏（{rel}），请点击实例设置「修复」"));
            }
        }
    }
    let natives = pomelo_core::meta::native_artifacts(&resolved, &env);
    for (_, art, _) in &natives {
        let Some(rel) = art.path.as_ref() else { continue };
        let target = store.libraries_dir().join(rel);
        if !check_jar_ok(&target) && !art.url.trim().is_empty() {
            let _ = std::fs::remove_file(&target);
            broken_labels.push(rel.clone());
            repair_items.push(DownloadItem {
                url: art.url.clone(),
                target,
                sha1: art.sha1.clone(),
                size: art.size,
            });
        }
    }
    if !repair_items.is_empty() {
        let sample = broken_labels.iter().take(2).cloned().collect::<Vec<_>>().join("、");
        emit_launch_progress(
            &app,
            &id,
            4,
            66,
            "files",
            format!("检测到 {} 个缺失或损坏的依赖文件（{}），正在自动补全…", repair_items.len(), sample),
        );
        let ah_rep = app.clone();
        let id_rep = id.clone();
        let summary = Downloader::new(cfg.source != "official", cfg.concurrency.clamp(1, 16))
            .download_all_with_progress(repair_items, move |cur, total, _| {
                let pct = 66 + ((cur * 10) / total.max(1)) as u8;
                emit_launch_progress(
                    &ah_rep,
                    &id_rep,
                    4,
                    pct.min(76),
                    "files",
                    format!("正在自动修复依赖库 ({cur}/{total})…"),
                );
            })
            .await
            .map_err(|e| format!("缺失或损坏的依赖文件（{sample}）自动修复失败：{e}"))?;
        if summary.failed > 0 {
            return Err(format!(
                "有 {} 个依赖文件（如 {}）自动修复失败，请检查网络后点击「修复并重试」",
                summary.failed, sample
            ));
        }
    }
    check_cancel()?;

    emit_launch_progress(&app, &id, 4, 76, "files", "正在解压原生库 (natives)…");
    for (_, art, excludes) in natives {
        if let Some(rel) = art.path.clone() {
            let _ = extract_natives(&store.libraries_dir().join(rel), &paths.natives_dir, &excludes);
        }
    }
    check_cancel()?;

    emit_launch_progress(&app, &id, 5, 84, "auth", "正在验证账户会话与登录凭据…");
    let mut accounts = load_accounts(&state.data_root).map_err(|e| e.to_string())?;
    let mut stored = accounts.iter().find(|a| a.uuid == account_uuid).cloned();
    if let Some(ref mut acc) = stored {
        credentials::hydrate(acc);
        if acc.kind == "microsoft" {
            if let Some(rt) = acc.refresh_token.clone().filter(|s| !s.is_empty() && s != "keyring") {
                emit_launch_progress(&app, &id, 5, 88, "auth", "正在刷新 Microsoft 正版登录令牌…");
                if let Ok(Ok(refreshed)) = tokio::time::timeout(
                    Duration::from_secs(12),
                    pomelo_core::auth::refresh_msa_token(&rt),
                )
                .await
                {
                    acc.access_token = refreshed.access_token;
                    acc.refresh_token = refreshed.refresh_token;
                    let mut stashed = acc.clone();
                    credentials::stash(&mut stashed);
                    if let Some(slot) = accounts.iter_mut().find(|a| a.uuid == stashed.uuid) {
                        *slot = stashed;
                    }
                    let _ = save_accounts(&state.data_root, &accounts);
                }
            }
        }
    }
    check_cancel()?;

    let session = match stored.as_ref().map(|a| a.kind.as_str()) {
        Some("microsoft") => pomelo_core::launch::SessionKind::Microsoft,
        Some("authlib") => pomelo_core::launch::SessionKind::Yggdrasil,
        _ => pomelo_core::launch::SessionKind::Offline,
    };
    let (name, uuid, token) = match &stored {
        Some(a) => (a.name.clone(), a.uuid.clone(), a.access_token.clone()),
        None => {
            let o = OfflineAccount::new("Player");
            (o.name, o.uuid, o.access_token)
        }
    };
    let account = OfflineAccount { name, uuid, access_token: token };
    let mut args = pomelo_core::launch::build_arguments_with_server(
        &resolved,
        &paths,
        &eff_inst,
        &account,
        effective_mem,
        session,
        &env,
        server_override.as_deref(),
    )
    .map_err(|e| e.to_string())?;
    if let Some(api) = stored.as_ref().and_then(|a| a.yggdrasil.clone()).filter(|s| !s.trim().is_empty()) {
        emit_launch_progress(&app, &id, 5, 90, "auth", "正在准备外置登录 authlib-injector 组件…");
        let agent = pomelo_core::yggdrasil::ensure_agent(&state.data_root).await.map_err(|e| e.to_string())?;
        let agent_path = agent.display().to_string().replace('\\', "/");
        let api = api.trim().trim_end_matches('/');
        args.insert(0, format!("-javaagent:{agent_path}={api}"));
        args.insert(1, "-Dauthlibinjector.side=client".into());
        if let Some(prefetched) = pomelo_core::yggdrasil::prefetch_config(api).await {
            args.insert(2, prefetched);
        }
    }
    check_cancel()?;

    emit_launch_progress(&app, &id, 6, 95, "spawn", "正在拉起 JVM 进程，等待游戏窗口初始化…");
    inst.last_played = Some(now_local_minute());
    if stored.is_some() && !account_uuid.trim().is_empty() {
        inst.last_account_id = Some(account_uuid.trim().to_string());
    }
    let _ = store.save(&inst);

    let mut child = pomelo_core::launch::spawn(&java_path, &args, &paths.game_dir).map_err(|e| e.to_string())?;
    let pid = child.id();
    let app_log = app.clone();
    let log_inst_id = inst.id.clone();
    let diag_head = format!(
        "[Pomelo] Launch version={} loader={}({}) settings={} memory={}M mainClass={} gameDir={} java={}",
        resolved.id,
        inst.loader,
        inst.loader_version.as_deref().unwrap_or("-"),
        if uses_global { "global" } else { "isolated" },
        effective_mem,
        resolved.main_class,
        paths.game_dir.display(),
        java_path.display()
    );
    let _ = app_log.emit("game-log", serde_json::json!({ "id": log_inst_id, "line": diag_head }));
    let first_game_line = Arc::new(AtomicBool::new(false));
    pomelo_core::launch::pipe_to_log_with_cb(
        &mut child,
        &paths.game_dir.join("logs").join("launcher.log"),
        move |line| {
            if !first_game_line.swap(true, Ordering::Relaxed) {
                emit_launch_progress(&app_log, &log_inst_id, 6, 100, "ready", "JVM 已响应，正在打开游戏窗口…");
            }
            let _ = app_log.emit("game-log", serde_json::json!({ "id": log_inst_id, "line": line }));
        },
    )
    .map_err(|e| e.to_string())?;

    let vis = visibility.unwrap_or_else(|| "keep".into());
    if vis == "exit" {
        let ah_exit = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(900));
            ah_exit.exit(0);
        });
        return Ok(pid);
    }

    let slot = state.game.clone();
    if let Ok(mut guard) = slot.lock() {
        if let Some(mut old) = guard.take() {
            let _ = old.kill();
        }
        *guard = Some(child);
    }
    if vis == "hide" || vis == "reopen" {
        let ah_vis = app.clone();
        let slot_vis = state.game.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            let still_running = slot_vis
                .lock()
                .ok()
                .and_then(|mut g| g.as_mut().and_then(|c| c.try_wait().ok()).flatten())
                .is_none();
            if still_running {
                if let Some(w) = ah_vis.get_webview_window("main") {
                    let _ = w.minimize();
                }
            }
        });
    }
    let ah = app.clone();
    let launcher_root = state.store.root.clone();
    let data_root = state.data_root.clone();
    let watch_inst_id = inst.id.clone();
    let started = Instant::now();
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
                    let elapsed = started.elapsed().as_secs();
                    let code = status.code().unwrap_or(-1);
                    let active_store = pomelo_core::folders::active_store(&launcher_root);
                    if let Ok(mut saved_inst) = active_store.load(&watch_inst_id) {
                        saved_inst.play_time_secs = saved_inst.play_time_secs.saturating_add(elapsed);
                        let _ = active_store.save(&saved_inst);
                    }
                    let diagnosis = if code != 0 {
                        let watch_cfg = pomelo_core::config::load_config(&data_root);
                        let gdir = active_store.game_dir_for(&watch_inst_id, &watch_cfg);
                        let cap = gdir.join("logs").join("launcher.log");
                        let text = std::fs::read_to_string(&cap)
                            .ok()
                            .filter(|s| !s.is_empty())
                            .or_else(|| std::fs::read_to_string(active_store.log_path_for(&watch_inst_id, &watch_cfg)).ok())
                            .unwrap_or_default();
                        let mods = pomelo_core::content::list_mods(&gdir);
                        Some(pomelo_core::crash::diagnose(&text, &mods, Some(&data_root)))
                    } else {
                        None
                    };
                    if vis == "hide" || vis == "reopen" {
                        if let Some(w) = ah.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                    let _ = ah.emit(
                        "game-exit",
                        GameExitPayload {
                            code,
                            instance_id: watch_inst_id,
                            duration_secs: elapsed,
                            diagnosis,
                        },
                    );
                    break;
                }
                Ok(None) => {}
                Err(_) => {
                    *guard = None;
                    drop(guard);
                    if vis == "hide" || vis == "reopen" {
                        if let Some(w) = ah.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                    let _ = ah.emit(
                        "game-exit",
                        GameExitPayload {
                            code: -1,
                            instance_id: watch_inst_id,
                            duration_secs: started.elapsed().as_secs(),
                            diagnosis: None,
                        },
                    );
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
    let mut accounts = load_accounts(&state.data_root).map_err(|e| e.to_string())?;
    for item in &mut accounts {
        credentials::hydrate(item);
    }
    Ok(accounts)
}

#[tauri::command]
fn save_account(state: State<AppState>, account: StoredAccount) -> Result<Vec<StoredAccount>, String> {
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
async fn refresh_ms_account(state: State<'_, AppState>, uuid: String) -> Result<Vec<StoredAccount>, String> {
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

/* ---------------- 崩溃诊断与脱敏求助包 ---------------- */

#[tauri::command]
fn diagnose_crash(state: State<AppState>, id: String) -> Result<Diagnosis, String> {
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    let gdir = store.game_dir_for(&id, &cfg);
    let cap = gdir.join("logs").join("launcher.log");
    let text = std::fs::read_to_string(&cap)
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::fs::read_to_string(store.log_path_for(&id, &cfg)).ok())
        .unwrap_or_default();
    let mods = pomelo_core::content::list_mods(&gdir);
    Ok(pomelo_core::crash::diagnose(&text, &mods, Some(&state.data_root)))
}

#[tauri::command]
fn export_help_pack(state: State<AppState>, id: String) -> Result<String, String> {
    let cfg = pomelo_core::config::load_config(&state.data_root);
    let store = store_of(&state);
    let inst = store.load(&id).map_err(|e| e.to_string())?;
    let gdir = store.game_dir_for(&id, &cfg);
    let mods = pomelo_core::content::list_mods(&gdir);
    let cap = gdir.join("logs").join("launcher.log");
    let text = std::fs::read_to_string(&cap)
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::fs::read_to_string(store.log_path_for(&id, &cfg)).ok())
        .unwrap_or_default();
    let diag = pomelo_core::crash::diagnose(&text, &mods, Some(&state.data_root));
    let accounts = load_accounts(&state.data_root).unwrap_or_default();
    let mut names: Vec<String> = accounts.into_iter().map(|a| a.name).collect();
    names.push(inst.name.clone());
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let zip_path = pomelo_core::crash::export_help_zip(
        &state.data_root,
        &gdir,
        &inst,
        &mods,
        &diag,
        &name_refs,
        cfg.redact,
    )
    .map_err(|e| e.to_string())?;
    Ok(zip_path.display().to_string())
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
    let mut accounts = load_accounts(&state.data_root).map_err(|e| e.to_string())?;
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
    save_accounts(&state.data_root, &accounts).map_err(|e| e.to_string())?;
    Ok(accounts)
}

#[tauri::command]
fn remove_account(state: State<AppState>, uuid: String) -> Result<Vec<StoredAccount>, String> {
    let mut accounts = load_accounts(&state.data_root).map_err(|e| e.to_string())?;
    if accounts.iter().any(|a| a.uuid == uuid && a.kind == "microsoft") {
        credentials::remove(&uuid);
    }
    accounts.retain(|a| a.uuid != uuid);
    save_accounts(&state.data_root, &accounts).map_err(|e| e.to_string())?;
    Ok(accounts)
}

/* ---------------- 实例内容 ---------------- */

#[derive(Serialize)]
struct ModInfo {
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
    resourcepacks: Vec<ResourcePackInfo>,
    shaders: Vec<ShaderInfo>,
    saves: Vec<SaveInfo>,
    screenshots: Vec<String>,
    servers: Vec<ServerInfo>,
}

#[tauri::command]
fn list_instance_content(state: State<AppState>, id: String) -> Result<InstanceContent, String> {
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
fn set_mod_enabled(state: State<AppState>, id: String, name: String, enabled: bool) -> Result<(), String> {
    pomelo_core::content::set_mod_enabled(&store_of(&state).game_dir_for(&id, &cfg_of(&state)), &name, enabled).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_mod(state: State<AppState>, id: String, name: String) -> Result<(), String> {
    pomelo_core::content::delete_mod(&store_of(&state).game_dir_for(&id, &cfg_of(&state)), &name).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_resourcepacks(state: State<AppState>, id: String, enabled: Vec<String>) -> Result<Vec<ResourcePackInfo>, String> {
    let game = store_of(&state).game_dir_for(&id, &cfg_of(&state));
    pomelo_core::content::write_enabled_resourcepacks(&game, &enabled).map_err(|e| e.to_string())?;
    Ok(pomelo_core::content::list_resourcepacks(&game))
}

#[tauri::command]
fn set_active_shader(state: State<AppState>, id: String, name: Option<String>) -> Result<Vec<ShaderInfo>, String> {
    let game = store_of(&state).game_dir_for(&id, &cfg_of(&state));
    pomelo_core::content::set_active_shader(&game, name.as_deref()).map_err(|e| e.to_string())?;
    Ok(pomelo_core::content::list_shaders(&game))
}

#[tauri::command]
fn read_screenshot(state: State<AppState>, id: String, name: String) -> Result<String, String> {
    pomelo_core::content::read_screenshot_data_url(&store_of(&state).game_dir_for(&id, &cfg_of(&state)), &name).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_screenshot(state: State<AppState>, id: String, name: String) -> Result<(), String> {
    pomelo_core::content::delete_screenshot(&store_of(&state).game_dir_for(&id, &cfg_of(&state)), &name).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_save(state: State<AppState>, id: String, folder: String) -> Result<(), String> {
    pomelo_core::content::delete_save(&store_of(&state).game_dir_for(&id, &cfg_of(&state)), &folder).map_err(|e| e.to_string())
}

#[tauri::command]
fn backup_save(state: State<AppState>, id: String, folder: String) -> Result<String, String> {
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
fn add_game_server(state: State<AppState>, id: String, name: String, address: String) -> Result<(), String> {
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
fn remove_game_server(state: State<AppState>, id: String, address: String) -> Result<(), String> {
    let game = store_of(&state).game_dir_for(&id, &cfg_of(&state));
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
    project_id: String,
    curse_id: Option<i64>,
    installed: bool,
    installed_file: Option<String>,
    disabled_file: Option<String>,
}

#[tauri::command]
async fn list_mod_deps(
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
    pomelo_core::yggdrasil::load_servers(&state.data_root)
}

#[tauri::command]
fn remember_yggdrasil_server(state: State<AppState>, name: String, url: String) -> Result<Vec<pomelo_core::yggdrasil::YggServerRecord>, String> {
    pomelo_core::yggdrasil::remember_server(&state.data_root, &name, &url).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct YggSkinDto {
    model: String,
    data_url: String,
}

#[tauri::command]
async fn yggdrasil_skin(api: String, uuid: String) -> Result<YggSkinDto, String> {
    let skin = pomelo_core::yggdrasil::fetch_skin(&api, &uuid).await.map_err(|e| e.to_string())?;
    Ok(YggSkinDto { model: skin.model, data_url: skin.data_url })
}

#[tauri::command]
async fn mojang_skin(uuid: String) -> Result<YggSkinDto, String> {
    let skin = pomelo_core::yggdrasil::fetch_mojang_skin(&uuid).await.map_err(|e| e.to_string())?;
    Ok(YggSkinDto { model: skin.model, data_url: skin.data_url })
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

async fn fetch_png_data_url(url: &str) -> Option<String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return None;
    }
    let client = pomelo_core::http_client(
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(12))
            .user_agent("PomeloLauncher/0.1"),
    )
    .build()
    .ok()?;
    let bytes = client.get(url).send().await.ok()?.error_for_status().ok()?.bytes().await.ok()?;
    Some(format!("data:image/png;base64,{}", encode_base64(&bytes)))
}

#[derive(Serialize)]
struct MsCapeDto {
    id: String,
    alias: String,
    active: bool,
    url: String,
    data_url: Option<String>,
}

#[derive(Serialize)]
struct MsProfileAssetsDto {
    uuid: String,
    name: String,
    skin_variant: String,
    skin_data_url: Option<String>,
    capes: Vec<MsCapeDto>,
}

async fn load_ms_access_token(root: &Path, uuid: &str) -> Result<(String, Option<String>), String> {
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

async fn refresh_ms_token_in_store(root: &Path, uuid: &str, refresh_token: &str) -> Result<String, String> {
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
        };
        credentials::stash(&mut updated);
        *slot = updated;
        save_accounts(root, &accounts).map_err(|e| e.to_string())?;
    }
    Ok(session.access_token)
}

async fn build_ms_profile_assets_dto(profile: pomelo_core::auth::McFullProfile) -> MsProfileAssetsDto {
    let active_skin = profile
        .skins
        .iter()
        .find(|s| s.state.eq_ignore_ascii_case("ACTIVE"))
        .or_else(|| profile.skins.first());
    let skin_variant = active_skin
        .map(|s| if s.variant.eq_ignore_ascii_case("SLIM") { "slim".to_string() } else { "classic".to_string() })
        .unwrap_or_else(|| "classic".to_string());
    let skin_data_url = match active_skin {
        Some(s) => fetch_png_data_url(&s.url).await,
        None => None,
    };
    let mut capes = Vec::with_capacity(profile.capes.len());
    for c in profile.capes {
        let data_url = fetch_png_data_url(&c.url).await;
        capes.push(MsCapeDto {
            id: c.id,
            alias: c.alias,
            active: c.state.eq_ignore_ascii_case("ACTIVE"),
            url: c.url,
            data_url,
        });
    }
    MsProfileAssetsDto {
        uuid: profile.id,
        name: profile.name,
        skin_variant,
        skin_data_url,
        capes,
    }
}

#[tauri::command]
async fn get_ms_profile_assets(state: State<'_, AppState>, uuid: String) -> Result<MsProfileAssetsDto, String> {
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
    Ok(build_ms_profile_assets_dto(profile).await)
}

#[tauri::command]
async fn upload_ms_skin(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    uuid: String,
    variant: String,
) -> Result<MsProfileAssetsDto, String> {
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
        return Err("已取消".into());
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
                return Err(e.to_string());
            }
        }
        Err(e) => return Err(e.to_string()),
    };
    Ok(build_ms_profile_assets_dto(profile).await)
}

#[tauri::command]
async fn reset_ms_skin(state: State<'_, AppState>, uuid: String) -> Result<MsProfileAssetsDto, String> {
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
    Ok(build_ms_profile_assets_dto(profile).await)
}

#[tauri::command]
async fn set_ms_cape(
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
    Ok(build_ms_profile_assets_dto(profile).await)
}

#[tauri::command]
async fn diagnose_msa_network() -> pomelo_core::auth::MsaNetworkDiagnosis {
    pomelo_core::auth::diagnose_msa_network().await
}

#[derive(Serialize)]
struct PreflightReport {
    ok: bool,
    missing_deps: Vec<pomelo_core::content::MissingModDep>,
    warnings: Vec<String>,
}

#[tauri::command]
async fn preflight_check_instance(state: State<'_, AppState>, id: String) -> Result<PreflightReport, String> {
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    let inst = store.load(&id).map_err(|e| e.to_string())?;
    let game_dir = store.game_dir_with_config(&inst, &cfg);
    let mods_count = pomelo_core::content::count_mods(&game_dir);
    let sys_mem = get_system_memory();
    let (_resolved, eff_mem_mb, _auto) =
        pomelo_core::config::resolve_effective_instance(&cfg, &inst, &sys_mem, mods_count);

    let loader_name = inst.loader.clone();
    let missing_deps = tokio::task::spawn_blocking(move || {
        pomelo_core::content::check_missing_mod_deps(&game_dir, &loader_name)
    })
    .await
    .map_err(|e| e.to_string())?;

    let mut warnings = Vec::new();
    let total_mb = sys_mem.total_mb as u64;
    if total_mb > 0 && eff_mem_mb as u64 > (total_mb * 85 / 100) {
        warnings.push(format!(
            "当前分配内存（{} MiB）超过本机物理内存（{} MiB）的 85%，可能导致系统卡顿或内存不足。",
            eff_mem_mb, total_mb
        ));
    }

    Ok(PreflightReport {
        ok: missing_deps.is_empty() && warnings.is_empty(),
        missing_deps,
        warnings,
    })
}

#[tauri::command]
fn get_crash_rules_status(state: State<AppState>) -> pomelo_core::crash::CrashRulesStatus {
    pomelo_core::crash::rules_status(Some(&state.data_root))
}

#[tauri::command]
async fn update_crash_rules(
    state: State<'_, AppState>,
) -> Result<pomelo_core::crash::CrashRulesStatus, String> {
    pomelo_core::crash::update_remote_rules(&state.data_root)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn check_app_update(
    state: State<'_, AppState>,
    channel: Option<String>,
) -> Result<pomelo_core::updater::UpdateInfo, String> {
    let cfg = cfg_of(&state);
    let ch = channel
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.update_channel);
    pomelo_core::updater::check_update(env!("CARGO_PKG_VERSION"), ch)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn download_and_apply_update(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    download_url: String,
    expected_sha256: Option<String>,
    task_id: Option<String>,
) -> Result<(), String> {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, state, download_url, expected_sha256, task_id);
        return Err("当前平台暂不支持自动热替换，请前往发布页手动下载安装包".into());
    }
    #[cfg(target_os = "windows")]
    {
    if game_running(state.clone()).is_some() {
        return Err("游戏正在运行，请先关闭游戏后再更新启动器".into());
    }
    let parsed_url = reqwest::Url::parse(&download_url).map_err(|_| "更新包下载地址无效".to_string())?;
    let host_ok = parsed_url.scheme() == "https"
        && parsed_url.host_str().is_some_and(|h| {
            let hl = h.to_ascii_lowercase();
            hl == "github.com"
                || hl.ends_with(".github.com")
                || hl.ends_with(".githubusercontent.com")
        });
    if !host_ok {
        return Err("仅允许从官方 GitHub Release HTTPS 地址下载更新包".into());
    }
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let update_dir = state.data_root.join("cache").join("update");
    std::fs::create_dir_all(&update_dir).map_err(|e| e.to_string())?;
    let new_exe = update_dir.join("pomelo-launcher-new.exe");
    let _ = std::fs::remove_file(&new_exe);

    let item = DownloadItem {
        url: download_url,
        target: new_exe.clone(),
        sha1: None,
        size: None,
    };
    let ah = app.clone();
    let tid_cb = tid.clone();
    Downloader::new(false, 4)
        .download_controlled_with_progress(&item, &ctrl, move |bytes, total| {
            let tot = total.unwrap_or(0) as usize;
            let cur = if tot > 0 { (bytes as usize).min(tot) } else { 0 };
            let _ = ah.emit("install-progress", InstallProgress {
                task_id: tid_cb.clone(),
                phase: "download".into(),
                current: cur,
                total: tot,
                bytes,
                message: "正在下载启动器更新".into(),
            });
        })
        .await
        .map_err(|e| e.to_string())?;

    if let Err(e) = pomelo_core::updater::verify_update_binary(&new_exe, expected_sha256.as_deref()) {
        let _ = std::fs::remove_file(&new_exe);
        return Err(e.to_string());
    }

    let current_exe = std::env::current_exe().map_err(|e| format!("无法定位当前程序路径：{e}"))?;
    let pid = std::process::id();
    let script = pomelo_core::updater::write_windows_replace_script(&update_dir, &new_exe, &current_exe, pid)
        .map_err(|e| e.to_string())?;

    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("cmd")
        .args(["/C", &script.to_string_lossy()])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("启动更新替换脚本失败：{e}"))?;
    app.exit(0);
    Ok(())
    }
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

/* ---------------- 游戏文件夹 ---------------- */

#[derive(Serialize)]
struct GameFolderInfo {
    id: String,
    name: String,
    path: String,
    active: bool,
    builtin: bool,
    instance_count: usize,
}

fn folder_infos(root: &std::path::Path) -> Vec<GameFolderInfo> {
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
async fn list_game_folders(state: State<'_, AppState>) -> Result<Vec<GameFolderInfo>, String> {
    let root = state.store.root.clone();
    tokio::task::spawn_blocking(move || folder_infos(&root))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn detect_official_folder(state: State<'_, AppState>) -> Result<Option<String>, String> {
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
fn pick_game_folder(app: tauri::AppHandle) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app.dialog().file().set_title("选择游戏文件夹").blocking_pick_folder();
    let Some(file) = picked else { return Err("已取消".into()); };
    let path = file.into_path().map_err(|_| "这个位置不能当作本地文件夹打开".to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
async fn add_game_folder(state: State<'_, AppState>, path: String, name: String) -> Result<Vec<GameFolderInfo>, String> {
    let root = state.store.root.clone();
    tokio::task::spawn_blocking(move || {
        pomelo_core::folders::add(&root, std::path::Path::new(&path), &name).map_err(|e| e.to_string())?;
        Ok(folder_infos(&root))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn remove_game_folder(state: State<'_, AppState>, id: String) -> Result<Vec<GameFolderInfo>, String> {
    let root = state.store.root.clone();
    tokio::task::spawn_blocking(move || {
        pomelo_core::folders::remove(&root, &id).map_err(|e| e.to_string())?;
        Ok(folder_infos(&root))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn select_game_folder(state: State<'_, AppState>, id: String) -> Result<Vec<GameFolderInfo>, String> {
    let root = state.store.root.clone();
    tokio::task::spawn_blocking(move || {
        pomelo_core::folders::select(&root, &id).map_err(|e| e.to_string())?;
        Ok(folder_infos(&root))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn rename_game_folder(state: State<'_, AppState>, id: String, name: String) -> Result<Vec<GameFolderInfo>, String> {
    let root = state.store.root.clone();
    tokio::task::spawn_blocking(move || {
        pomelo_core::folders::rename(&root, &id, &name).map_err(|e| e.to_string())?;
        Ok(folder_infos(&root))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn open_game_folder(state: State<AppState>, id: String) -> Result<(), String> {
    let folders = pomelo_core::folders::load(&state.store.root);
    let folder = folders.into_iter().find(|f| f.id == id).ok_or_else(|| "没有这个游戏文件夹".to_string())?;
    let dir = pomelo_core::folders::folder_shared_path(&folder);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open_path(&dir)
}

#[tauri::command]
async fn rescan_game_folder(state: State<'_, AppState>) -> Result<usize, String> {
    let store = store_of(&state);
    tokio::task::spawn_blocking(move || pomelo_core::folders::adopt_versions(&store))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn open_instance_subdir(state: State<AppState>, id: String, subdir: String) -> Result<(), String> {
    let store = store_of(&state);
    let base = store.game_dir_for(&id, &cfg_of(&state));
    let target = match subdir.trim() {
        "" | "root" => base,
        "mods" | "saves" | "resourcepacks" | "shaderpacks" | "config" | "logs" | "screenshots" => base.join(subdir.trim()),
        other => return Err(format!("不支持的子目录：{other}")),
    };
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    open_path(&target)
}

#[tauri::command]
async fn migrate_instance(
    state: State<'_, AppState>,
    id: String,
    target_folder_id: String,
    move_files: bool,
) -> Result<Instance, String> {
    let src = store_of(&state);
    let folders = pomelo_core::folders::load(&state.store.root);
    let target = folders
        .into_iter()
        .find(|f| f.id == target_folder_id)
        .ok_or_else(|| "目标游戏文件夹不存在".to_string())?;
    let dst = match target.shared {
        Some(ref s) if target.instances.is_some() || std::path::Path::new(s) == std::path::Path::new(&target.root) => {
            InstanceStore::in_place(s)
        }
        Some(ref s) => InstanceStore::with_shared(&target.root, s),
        None => InstanceStore::new(&target.root),
    };
    tokio::task::spawn_blocking(move || pomelo_core::instance::migrate_instance(&src, &dst, &id, move_files))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn pick_instance_icon(app: tauri::AppHandle, state: State<AppState>, id: String) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .set_title("选择实例图标")
        .add_filter("图片", &["png", "jpg", "jpeg", "webp"])
        .blocking_pick_file();
    let Some(file) = picked else { return Err("已取消".into()) };
    let path = file.into_path().map_err(|_| "无效的图片路径".to_string())?;
    let store = store_of(&state);
    store.set_custom_icon(&id, &path).map_err(|e| e.to_string())?;
    Ok(store.read_icon_data_url(&id).unwrap_or_default())
}

#[tauri::command]
fn clear_instance_icon(state: State<AppState>, id: String) -> Result<(), String> {
    store_of(&state).clear_custom_icon(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn read_instance_icon(state: State<AppState>, id: String) -> Option<String> {
    store_of(&state).read_icon_data_url(&id)
}

#[tauri::command]
fn create_desktop_shortcut(state: State<AppState>, id: String) -> Result<String, String> {
    let store = store_of(&state);
    let inst = store.load(&id).map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let desktop = std::env::var_os("USERPROFILE")
            .map(|h| PathBuf::from(h).join("Desktop"))
            .ok_or_else(|| "无法定位桌面目录".to_string())?;
        let safe_title = pomelo_core::instance::sanitize_id_name(&inst.name);
        let lnk = desktop.join(format!("{safe_title}.lnk"));
        let esc = |s: &str| s.replace('\'', "''");
        let ps = format!(
            "$ws=New-Object -ComObject WScript.Shell;$s=$ws.CreateShortcut('{}');$s.TargetPath='{}';$s.Arguments='--launch \"{}\"';$s.WorkingDirectory='{}';$s.Save()",
            esc(&lnk.display().to_string()),
            esc(&exe.display().to_string()),
            esc(&inst.id),
            esc(&exe.parent().unwrap_or(std::path::Path::new(".")).display().to_string()),
        );
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!("创建快捷方式失败：{}", String::from_utf8_lossy(&out.stderr)));
        }
        Ok(lnk.display().to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = (inst, exe);
        Err("当前系统暂不支持桌面快捷方式".into())
    }
}

#[tauri::command]
fn set_net_direct(direct: bool) {
    pomelo_downloader::set_direct(direct);
    pomelo_core::set_direct(direct);
}

#[tauri::command]
fn set_net_config(proxy_mode: String, proxy_url: String, custom_mirror: Option<String>) {
    pomelo_downloader::set_net_config(&proxy_mode, &proxy_url, custom_mirror.as_deref());
    pomelo_core::set_net_config(&proxy_mode, &proxy_url, custom_mirror.as_deref());
}

#[tauri::command]
fn probe_game_server(address: String) -> Result<u64, String> {
    let addr = parse_server_addr(&address)?;
    let start = Instant::now();
    std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(3))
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
    let dir = store_of(&state).game_dir_for(&id, &cfg_of(&state));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open_path(&dir)
}

/* ---------------- 日志 ---------------- */

#[tauri::command]
fn read_log(state: State<AppState>, id: String, max_lines: usize) -> Result<String, String> {
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    let capture = store.game_dir_for(&id, &cfg).join("logs").join("launcher.log");
    let mut path = capture;
    if std::fs::metadata(&path).map(|m| m.len() == 0).unwrap_or(true) {
        path = store.log_path_for(&id, &cfg);
    }
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines.clamp(10, 5000));
    Ok(lines[start..].join("\n"))
}

fn main() {
    let store = InstanceStore::new(InstanceStore::default_root());
    std::fs::create_dir_all(store.shared_dir()).ok();
    let data_root = pomelo_core::config::migrate_legacy_layout(&store.root);
    let cfg = pomelo_core::config::load_config(&data_root);
    apply_net_from_cfg(&cfg);
    let args_vec: Vec<String> = std::env::args().collect();
    let quick_launch_id = args_vec
        .windows(2)
        .find(|w| w[0] == "--launch")
        .map(|w| w[1].clone());

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            store,
            data_root,
            game: Arc::new(Mutex::new(None)),
            tasks: Arc::new(Mutex::new(HashMap::new())),
            launch_cancel: Arc::new(AtomicBool::new(false)),
            installing_instances: Arc::new(Mutex::new(HashSet::new())),
            installer_active: Arc::new(AtomicUsize::new(0)),
        })
        .setup(move |app| {
            if let Some(target_id) = quick_launch_id {
                let ah = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(900));
                    let _ = ah.emit("quick-launch", target_id);
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            system_info,
            load_config,
            save_config,
            export_config,
            import_config,
            get_cache_stats,
            get_system_memory,
            clear_cache,
            pick_wallpaper,
            pick_wallpaper_folder,
            read_wallpaper,
            clear_wallpaper,
            pause_download_task,
            resume_download_task,
            cancel_download_task,
            list_java,
            rescan_java_cmd,
            pick_and_add_java,
            add_java_path,
            remove_custom_java_cmd,
            list_zulu_packages,
            install_zulu_java,
            uninstall_zulu_java,
            open_zulu_dir,
            list_versions,
            list_loader_versions,
            list_instances,
            list_game_folders,
            detect_official_folder,
            pick_game_folder,
            add_game_folder,
            remove_game_folder,
            select_game_folder,
            rename_game_folder,
            open_game_folder,
            rescan_game_folder,
            game_running,
            stop_game,
            create_instance,
            change_instance_loader,
            update_instance,
            rename_instance,
            clone_instance,
            migrate_instance,
            verify_instance,
            repair_instance,
            export_launch_script,
            export_mrpack,
            delete_instance,
            open_data_dir,
            open_external_url,
            open_instance_dir,
            open_instance_subdir,
            pick_instance_icon,
            clear_instance_icon,
            read_instance_icon,
            create_desktop_shortcut,
            list_instance_content,
            set_mod_enabled,
            delete_mod,
            set_resourcepacks,
            set_active_shader,
            read_screenshot,
            delete_screenshot,
            pick_and_install_mods,
            install_dropped_content,
            import_dropped_modpack,
            check_mod_updates,
            update_instance_mod,
            install_instance,
            install_mod,
            list_mod_versions,
            search_curseforge,
            search_modrinth,
            list_curse_files,
            install_curse_file,
            install_curse_dep,
            import_mrpack,
            install_online_modpack,
            check_modpack_update,
            update_modpack,
            preflight_check_instance,
            get_crash_rules_status,
            update_crash_rules,
            check_app_update,
            download_and_apply_update,
            delete_save,
            backup_save,
            add_game_server,
            remove_game_server,
            probe_game_server,
            set_net_direct,
            set_net_config,
            list_mod_deps,
            yggdrasil_login,
            yggdrasil_skin,
            mojang_skin,
            get_ms_profile_assets,
            upload_ms_skin,
            reset_ms_skin,
            set_ms_cape,
            diagnose_msa_network,
            preview_yggdrasil_drop,
            list_yggdrasil_servers,
            remember_yggdrasil_server,
            launch_instance,
            cancel_launch,
            list_accounts,
            add_offline_account,
            remove_account,
            save_account,
            refresh_ms_account,
            ms_browser_login,
            diagnose_crash,
            export_help_pack,
            read_log
        ])
        .run(tauri::generate_context!())
        .expect("error while running PomeloLauncher");
}
