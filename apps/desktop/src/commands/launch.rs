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
use crate::commands::system::get_system_memory;
use crate::credentials;

#[tauri::command]
pub(crate) fn cancel_launch(state: State<'_, AppState>) {
    state.launch_cancel.store(true, Ordering::SeqCst);
    if let Ok(mut guard) = state.game.lock() {
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
        }
    }
}


#[tauri::command]
pub(crate) fn game_running(state: State<AppState>) -> Option<u32> {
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
pub(crate) fn stop_game(state: State<AppState>) -> Result<(), String> {
    let mut guard = state.game.lock().map_err(|e| e.to_string())?;
    if let Some(child) = guard.as_mut() {
        child.kill().map_err(|e| e.to_string())?;
        let _ = child.wait();
        *guard = None;
    }
    Ok(())
}


/* ---------------- 启动与进程守护 ---------------- */

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn launch_instance(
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


#[derive(Serialize)]
pub(crate) struct PreflightReport {
    ok: bool,
    missing_deps: Vec<pomelo_core::content::MissingModDep>,
    warnings: Vec<String>,
}

#[tauri::command]
pub(crate) async fn preflight_check_instance(state: State<'_, AppState>, id: String) -> Result<PreflightReport, String> {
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

