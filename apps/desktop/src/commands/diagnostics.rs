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

/* ---------------- 崩溃诊断与脱敏求助包 ---------------- */

#[tauri::command]
pub(crate) fn diagnose_crash(state: State<AppState>, id: String) -> Result<Diagnosis, String> {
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
pub(crate) fn export_help_pack(state: State<AppState>, id: String) -> Result<String, String> {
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
pub(crate) fn get_crash_rules_status(state: State<AppState>) -> pomelo_core::crash::CrashRulesStatus {
    pomelo_core::crash::rules_status(Some(&state.data_root))
}

#[tauri::command]
pub(crate) async fn update_crash_rules(
    state: State<'_, AppState>,
) -> Result<pomelo_core::crash::CrashRulesStatus, String> {
    pomelo_core::crash::update_remote_rules(&state.data_root)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn check_app_update(
    state: State<'_, AppState>,
    channel: Option<String>,
) -> Result<pomelo_core::updater::UpdateInfo, String> {
    let cfg = cfg_of(&state);
    let ch = channel
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.update_channel);
    pomelo_core::updater::check_update_with_mirror(
        env!("CARGO_PKG_VERSION"),
        ch,
        &cfg.update_mirror,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn download_and_apply_update(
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
    if is_game_running(&state).is_some() {
        return Err("游戏正在运行，请先关闭游戏后再更新启动器".into());
    }
    if !pomelo_core::updater::is_trusted_update_url(&download_url) {
        return Err("仅允许从官方 GitHub 或国内官方镜像 HTTPS 地址下载更新包".into());
    }
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let update_dir = state.data_root.join("cache").join("update");
    std::fs::create_dir_all(&update_dir).map_err(|e| e.to_string())?;
    let new_exe = update_dir.join("pomelo-launcher-new.exe");
    let _ = std::fs::remove_file(&new_exe);
    let _ = std::fs::remove_file(update_dir.join("pomelo-launcher-new.exe.part"));

    let emit_dl_progress = |ah: tauri::AppHandle, tid_cb: Option<String>| {
        move |bytes: u64, total: Option<u64>| {
            let tot = total.unwrap_or(0);
            let cur = if tot > 0 { bytes.min(tot) as usize } else { 0 };
            let _ = ah.emit("install-progress", InstallProgress {
                task_id: tid_cb.clone(),
                phase: "download".into(),
                current: cur,
                total: tot as usize,
                bytes,
                message: "正在下载启动器更新".into(),
            });
        }
    };

    let item = DownloadItem {
        url: download_url.clone(),
        target: new_exe.clone(),
        sha1: None,
        size: None,
    };
    let dl_res = Downloader::new(false, 4)
        .download_controlled_with_progress(&item, &ctrl, emit_dl_progress(app.clone(), tid.clone()))
        .await;
    if let Err(first_err) = dl_res {
        if ctrl.is_cancelled() {
            return Err(first_err.to_string());
        }
        if let Some(fallback_url) = pomelo_core::updater::fallback_github_download_url(&download_url) {
            let _ = std::fs::remove_file(&new_exe);
            let _ = std::fs::remove_file(update_dir.join("pomelo-launcher-new.exe.part"));
            let fb_item = DownloadItem {
                url: fallback_url,
                target: new_exe.clone(),
                sha1: None,
                size: None,
            };
            Downloader::new(false, 4)
                .download_controlled_with_progress(&fb_item, &ctrl, emit_dl_progress(app.clone(), tid.clone()))
                .await
                .map_err(|e| format!("{first_err}；回退 GitHub 下载亦失败：{e}"))?;
        } else {
            return Err(first_err.to_string());
        }
    }

    let final_bytes = std::fs::metadata(&new_exe).map(|m| m.len()).unwrap_or(0);
    let _ = app.emit("install-progress", InstallProgress {
        task_id: tid.clone(),
        phase: "verify".into(),
        current: 99,
        total: 100,
        bytes: final_bytes,
        message: "正在校验更新包".into(),
    });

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


/* ---------------- 日志 ---------------- */

#[tauri::command]
pub(crate) fn read_log(state: State<AppState>, id: String, max_lines: usize) -> Result<String, String> {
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

