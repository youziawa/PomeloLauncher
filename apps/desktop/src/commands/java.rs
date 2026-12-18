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

/* ---------------- Java ---------------- */

#[tauri::command]
pub(crate) fn list_java(state: State<AppState>) -> Vec<JavaRuntime> {
    scan_java_with_root(&state.data_root)
}

#[tauri::command]
pub(crate) fn rescan_java_cmd(state: State<AppState>) -> Vec<JavaRuntime> {
    rescan_java(Some(&state.data_root))
}

#[derive(Serialize)]
pub(crate) struct AddJavaResult {
    added: JavaRuntime,
    runtimes: Vec<JavaRuntime>,
}

#[tauri::command]
pub(crate) fn pick_and_add_java(app: tauri::AppHandle, state: State<AppState>) -> IpcResult<AddJavaResult> {
    use tauri_plugin_dialog::DialogExt;
    let mut dlg = app.dialog().file().set_title("选择 Java 可执行文件 (javaw.exe / java.exe)");
    #[cfg(windows)]
    {
        dlg = dlg.add_filter("Java 可执行文件", &["exe"]);
    }
    let Some(file) = dlg.blocking_pick_file() else {
        return Err(IpcError::cancelled_default());
    };
    let path = file.into_path().map_err(|_| "无效的 Java 路径".to_string())?;
    let (added, runtimes) =
        pomelo_core::java::add_custom_java(&state.data_root, &path).map_err(|e| e.to_string())?;
    Ok(AddJavaResult { added, runtimes })
}

#[tauri::command]
pub(crate) fn add_java_path(state: State<AppState>, path: String) -> Result<AddJavaResult, String> {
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
pub(crate) fn remove_custom_java_cmd(state: State<AppState>, path: String) -> Result<Vec<JavaRuntime>, String> {
    pomelo_core::java::remove_custom_java(&state.data_root, std::path::Path::new(path.trim()))
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub(crate) struct ZuluPackageView {
    #[serde(flatten)]
    pkg: pomelo_core::runtime::ZuluPackage,
    installed_managed: bool,
    managed_path: Option<String>,
    system_installed: bool,
    system_version: Option<String>,
}

#[tauri::command]
pub(crate) async fn list_zulu_packages(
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
pub(crate) async fn install_zulu_java(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    major: u32,
    package_type: String,
    package_uuid: String,
    download_url: String,
    file_name: String,
    task_id: Option<String>,
) -> IpcResult<String> {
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
            return Err(IpcError::from(DlError::Cancelled));
        }
        Err(e) => {
            let _ = std::fs::remove_file(&zip_path);
            return Err(IpcError::from(format!("下载 Zulu 压缩包失败：{e}")));
        }
    }
    ctrl.wait_if_paused().await?;
    if ctrl.is_cancelled() {
        let _ = std::fs::remove_file(&zip_path);
        let _ = std::fs::remove_file(pomelo_downloader::part_path(&zip_path));
        return Err(IpcError::from(DlError::Cancelled));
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
pub(crate) fn uninstall_zulu_java(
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
pub(crate) fn open_zulu_dir(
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

