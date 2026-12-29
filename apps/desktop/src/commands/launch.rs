//! 桌面端启动与进程守护薄封装：仅负责凭证读取、Tauri 事件转发与窗口显隐控制。

use crate::credentials;
use crate::state::*;
use pomelo_core::auth::{load_accounts, save_accounts, OfflineAccount, StoredAccount};
use pomelo_core::instance::now_local_minute;
use pomelo_core::launch::SessionKind;
use pomelo_core::progress::{LaunchProgressEvent, LaunchSink};
use pomelo_core::services::launch::{self as core_launch, PreflightReport};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager, State};

struct TauriLaunchSink {
    app: tauri::AppHandle,
    instance_id: String,
}

impl LaunchSink for TauriLaunchSink {
    fn emit_progress(&self, event: LaunchProgressEvent) {
        let _ = self.app.emit("launch-progress", event);
    }

    fn emit_log(&self, line: String) {
        let _ = self
            .app
            .emit("game-log", serde_json::json!({ "id": self.instance_id, "line": line }));
    }
}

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
    is_game_running(&state)
}

#[cfg(windows)]
fn request_graceful_close(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, TRUE};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
    };

    struct Target {
        pid: u32,
        sent: bool,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let target = &mut *(lparam as *mut Target);
        let mut win_pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut win_pid);
        if win_pid == target.pid && PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0 {
            target.sent = true;
        }
        TRUE
    }

    let mut target = Target { pid, sent: false };
    // SAFETY: target 在整个 EnumWindows 同步回调期间有效且独占可变访问。
    unsafe {
        EnumWindows(Some(enum_proc), (&mut target as *mut Target) as LPARAM);
    }
    target.sent
}

#[cfg(not(windows))]
fn request_graceful_close(_pid: u32) -> bool {
    false
}

#[tauri::command]
pub(crate) async fn stop_game(state: State<'_, AppState>) -> Result<(), String> {
    let slot = state.game.clone();
    let user_stopped = state.game_user_stopped.clone();
    tokio::task::spawn_blocking(move || {
        user_stopped.store(true, Ordering::SeqCst);
        let pid = {
            let mut guard = slot.lock().map_err(|e| e.to_string())?;
            match guard.as_mut() {
                Some(child) => match child.try_wait() {
                    Ok(Some(_)) => return Ok(()),
                    _ => child.id(),
                },
                None => return Ok(()),
            }
        };

        // 优先发送 WM_CLOSE 让游戏正常保存世界并以退出码 0 退出，避免触发整合包崩溃助手误报
        if request_graceful_close(pid) {
            let deadline = Instant::now() + Duration::from_secs(6);
            while Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(150));
                let exited = slot
                    .lock()
                    .map(|mut g| match g.as_mut() {
                        Some(c) => matches!(c.try_wait(), Ok(Some(_))),
                        None => true,
                    })
                    .unwrap_or(true);
                if exited {
                    return Ok(());
                }
            }
        }

        // 游戏无窗口或超时无响应时兜底强杀；进程收割与 game-exit 事件统一由 spawn_game_watcher 完成
        let mut guard = slot.lock().map_err(|e| e.to_string())?;
        if let Some(child) = guard.as_mut() {
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

async fn resolve_and_refresh_account(
    app: &tauri::AppHandle,
    data_root: &std::path::Path,
    instance_id: &str,
    account_uuid: &str,
) -> Result<Option<StoredAccount>, String> {
    emit_launch_progress(app, instance_id, 5, 84, "auth", "正在验证账户会话与登录凭据…");
    let mut accounts = load_accounts(data_root).map_err(|e| e.to_string())?;
    let mut stored = accounts.iter().find(|a| a.uuid == account_uuid).cloned();
    if let Some(ref mut acc) = stored {
        credentials::hydrate(acc);
        if acc.kind == "microsoft" {
            if let Some(rt) = acc
                .refresh_token
                .clone()
                .filter(|s| !s.is_empty() && s != "keyring")
            {
                emit_launch_progress(app, instance_id, 5, 88, "auth", "正在刷新 Microsoft 正版登录令牌…");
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
                    let _ = save_accounts(data_root, &accounts);
                }
            }
        } else if acc.kind == "authlib" {
            if let Some(api) = acc.yggdrasil.clone().filter(|s| !s.trim().is_empty()) {
                emit_launch_progress(app, instance_id, 5, 88, "auth", "正在校验外置登录会话令牌…");
                match tokio::time::timeout(
                    Duration::from_secs(10),
                    pomelo_core::yggdrasil::ensure_valid_session(
                        &api,
                        &acc.access_token,
                        acc.client_token.as_deref(),
                        &acc.uuid,
                        &acc.name,
                    ),
                )
                .await
                {
                    Ok(Ok(Some(refreshed))) => {
                        acc.access_token = refreshed.access_token;
                        acc.name = refreshed.name;
                        if !refreshed.client_token.is_empty() {
                            acc.client_token = Some(refreshed.client_token);
                        }
                        if let Some(slot) = accounts.iter_mut().find(|a| a.uuid == acc.uuid) {
                            *slot = acc.clone();
                        }
                        let _ = save_accounts(data_root, &accounts);
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(e)) => return Err(e.to_string()),
                    Err(_) => {}
                }
            }
        }
    }
    Ok(stored)
}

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
) -> IpcResult<u32> {
    require_msa_verified(&state.data_root)?;
    state.launch_cancel.store(false, Ordering::SeqCst);
    let store = store_of(&state);
    let cfg = pomelo_core::config::load_config(&state.data_root);
    let sink: Arc<dyn LaunchSink> = Arc::new(TauriLaunchSink {
        app: app.clone(),
        instance_id: id.clone(),
    });

    let mut prepared = core_launch::prepare_launch_context(
        &sink,
        &store,
        &state.data_root,
        &cfg,
        &id,
        memory,
        preflight.unwrap_or(true),
        &state.launch_cancel,
    )
    .await?;

    core_launch::ensure_launch_files_and_natives(
        &sink,
        &store,
        &cfg,
        &prepared,
        &state.launch_cancel,
    )
    .await?;

    let stored = resolve_and_refresh_account(&app, &state.data_root, &id, &account_uuid).await?;
    if state.launch_cancel.load(Ordering::SeqCst) {
        return Err(IpcError::cancelled("已取消启动"));
    }

    let session = match stored.as_ref().map(|a| a.kind.as_str()) {
        Some("microsoft") => SessionKind::Microsoft,
        Some("authlib") => SessionKind::Yggdrasil,
        _ => SessionKind::Offline,
    };
    let account = match &stored {
        Some(a) => OfflineAccount {
            name: a.name.clone(),
            uuid: a.uuid.clone(),
            access_token: a.access_token.clone(),
        },
        None => OfflineAccount::new("Player"),
    };
    let ygg_api = stored.as_ref().and_then(|a| a.yggdrasil.as_deref());
    let args = core_launch::build_launch_command_args(
        &sink,
        &state.data_root,
        &prepared,
        &account,
        session,
        ygg_api,
        server_override.as_deref(),
    )
    .await?;
    if state.launch_cancel.load(Ordering::SeqCst) {
        return Err(IpcError::cancelled("已取消启动"));
    }

    emit_launch_progress(&app, &id, 6, 95, "spawn", "正在拉起 JVM 进程，等待游戏窗口初始化…");
    prepared.inst.last_played = Some(now_local_minute());
    if stored.is_some() && !account_uuid.trim().is_empty() {
        prepared.inst.last_account_id = Some(account_uuid.trim().to_string());
    }
    let _ = store.save(&prepared.inst);

    let mut child = pomelo_core::launch::spawn(&prepared.java_path, &args, &prepared.paths.game_dir)
        .map_err(|e| e.to_string())?;
    let pid = child.id();
    let diag_head = format!(
        "[Pomelo] Launch version={} loader={}({}) settings={} memory={}M mainClass={} gameDir={} java={}",
        prepared.resolved.id,
        prepared.inst.loader,
        prepared.inst.loader_version.as_deref().unwrap_or("-"),
        if prepared.uses_global { "global" } else { "isolated" },
        prepared.effective_mem,
        prepared.resolved.main_class,
        prepared.paths.game_dir.display(),
        prepared.java_path.display()
    );
    sink.emit_log(diag_head);

    let first_game_line = Arc::new(AtomicBool::new(false));
    let sink_log = Arc::clone(&sink);
    let log_inst_id = prepared.inst.id.clone();
    pomelo_core::launch::pipe_to_log_with_cb(
        &mut child,
        &prepared.paths.game_dir.join("logs").join("launcher.log"),
        move |line| {
            if !first_game_line.swap(true, Ordering::Relaxed) {
                sink_log.emit_progress(LaunchProgressEvent::step(
                    &log_inst_id,
                    6,
                    100,
                    "ready",
                    "JVM 已响应，正在打开游戏窗口…",
                ));
            }
            sink_log.emit_log(line.to_string());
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

    spawn_game_watcher(app, &state, child, prepared.inst.id, vis);
    Ok(pid)
}

fn spawn_game_watcher(
    app: tauri::AppHandle,
    state: &AppState,
    child: std::process::Child,
    watch_inst_id: String,
    vis: String,
) {
    let slot = state.game.clone();
    let user_stopped = state.game_user_stopped.clone();
    user_stopped.store(false, Ordering::SeqCst);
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
    let launcher_root = state.store.root.clone();
    let data_root = state.data_root.clone();
    let started = Instant::now();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(300));
        let mut guard = match slot.lock() {
            Ok(g) => g,
            Err(_) => break,
        };
        let exited = match guard.as_mut() {
            Some(child) => match child.try_wait() {
                Ok(Some(status)) => Some(status.code().unwrap_or(-1)),
                Ok(None) => None,
                Err(_) => Some(-1),
            },
            None => break,
        };
        if let Some(raw_code) = exited {
            *guard = None;
            drop(guard);
            let stopped_by_user = user_stopped.swap(false, Ordering::SeqCst);
            let code = if stopped_by_user { 0 } else { raw_code };
            let elapsed = started.elapsed().as_secs();
            let diagnosis =
                core_launch::finalize_game_exit(&launcher_root, &data_root, &watch_inst_id, code, elapsed);
            if vis == "hide" || vis == "reopen" {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
            }
            let _ = app.emit(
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
    });
}

#[tauri::command]
pub(crate) async fn preflight_check_instance(
    state: State<'_, AppState>,
    id: String,
) -> Result<PreflightReport, String> {
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    core_launch::preflight_check_instance(&store, &cfg, &id).await
}
