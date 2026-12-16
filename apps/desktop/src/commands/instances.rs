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
use crate::commands::installer::{install_chain, install_slug, install_with_loader, materialize_loader};
use crate::commands::launch::game_running;

#[tauri::command]
pub(crate) async fn list_instances(state: State<'_, AppState>) -> Result<Vec<InstanceView>, String> {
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
pub(crate) async fn create_instance(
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


#[tauri::command]
pub(crate) fn update_instance(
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
pub(crate) fn rename_instance(state: State<AppState>, id: String, name: String) -> Result<Instance, String> {
    if game_running(state.clone()).is_some() {
        return Err("游戏正在运行，请关闭游戏后再重命名实例".into());
    }
    store_of(&state).rename(&id, &name).map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn clone_instance(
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
pub(crate) async fn verify_instance(state: State<'_, AppState>, id: String) -> Result<VerifyReport, String> {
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
pub(crate) async fn repair_instance(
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
pub(crate) async fn export_launch_script(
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
pub(crate) async fn export_mrpack(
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
pub(crate) async fn delete_instance(state: State<'_, AppState>, id: String) -> Result<(), String> {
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
pub(crate) fn open_instance_subdir(state: State<AppState>, id: String, subdir: String) -> Result<(), String> {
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
pub(crate) async fn migrate_instance(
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
pub(crate) fn pick_instance_icon(app: tauri::AppHandle, state: State<AppState>, id: String) -> Result<String, String> {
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
pub(crate) fn clear_instance_icon(state: State<AppState>, id: String) -> Result<(), String> {
    store_of(&state).clear_custom_icon(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn read_instance_icon(state: State<AppState>, id: String) -> Option<String> {
    store_of(&state).read_icon_data_url(&id)
}

#[tauri::command]
pub(crate) fn create_desktop_shortcut(state: State<AppState>, id: String) -> Result<String, String> {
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
pub(crate) fn open_instance_dir(state: State<AppState>, id: String) -> Result<(), String> {
    let dir = store_of(&state).game_dir_for(&id, &cfg_of(&state));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open_path(&dir)
}

