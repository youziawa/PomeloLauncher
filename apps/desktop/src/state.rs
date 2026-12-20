use pomelo_core::config::AppConfig;
use pomelo_core::crash::Diagnosis;
use pomelo_core::instance::{Instance, InstanceStore};
use pomelo_downloader::DownloadControl;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::Emitter;

pub(crate) struct AppState {
    pub(crate) store: InstanceStore,
    pub(crate) data_root: PathBuf,
    pub(crate) game: Arc<Mutex<Option<Child>>>,
    pub(crate) game_user_stopped: Arc<AtomicBool>,
    pub(crate) tasks: Arc<Mutex<HashMap<String, DownloadControl>>>,
    pub(crate) launch_cancel: Arc<AtomicBool>,
    pub(crate) installing_instances: Arc<Mutex<HashSet<String>>>,
    pub(crate) installer_active: Arc<AtomicUsize>,
}

pub(crate) struct InstallingGuard {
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

pub(crate) fn register_installing(state: &AppState, id: &str) -> InstallingGuard {
    if let Ok(mut guard) = state.installing_instances.lock() {
        guard.insert(id.to_string());
    }
    InstallingGuard {
        set: state.installing_instances.clone(),
        id: id.to_string(),
    }
}

pub(crate) struct InstallerActiveGuard {
    counter: Arc<AtomicUsize>,
}

impl Drop for InstallerActiveGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(crate) fn enter_official_installer(counter: &Arc<AtomicUsize>) -> InstallerActiveGuard {
    counter.fetch_add(1, Ordering::SeqCst);
    InstallerActiveGuard {
        counter: counter.clone(),
    }
}

pub(crate) struct TaskGuard {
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

pub(crate) fn register_task(state: &AppState, task_id: Option<String>) -> (Option<String>, DownloadControl, Option<TaskGuard>) {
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
pub(crate) struct SystemInfo {
    pub(crate) app_version: String,
    pub(crate) data_root: String,
    pub(crate) platform: String,
    pub(crate) desktop_core: bool,
}

#[derive(Serialize, Clone)]
pub(crate) struct InstallProgress {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) task_id: Option<String>,
    pub(crate) phase: String,
    pub(crate) current: usize,
    pub(crate) total: usize,
    #[serde(default)]
    pub(crate) bytes: u64,
    pub(crate) message: String,
}

#[derive(Serialize, Clone)]
pub(crate) struct VersionInfo {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) release_time: Option<String>,
    pub(crate) latest: bool,
}

#[derive(Serialize, Clone)]
pub(crate) struct LoaderBuildInfo {
    pub(crate) version: String,
    pub(crate) stable: bool,
}

#[derive(Serialize, Clone)]
pub(crate) struct GameExitPayload {
    pub(crate) code: i32,
    pub(crate) instance_id: String,
    pub(crate) duration_secs: u64,
    pub(crate) diagnosis: Option<Diagnosis>,
}

#[derive(Serialize, Clone)]
pub(crate) struct LaunchProgressPayload {
    pub(crate) instance_id: String,
    pub(crate) step: u8,
    pub(crate) total: u8,
    pub(crate) percent: u8,
    pub(crate) phase: String,
    pub(crate) message: String,
}

pub(crate) fn emit_launch_progress(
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


pub(crate) use crate::error::{IpcError, IpcErrorCode, IpcResult};
pub(crate) use pomelo_core::services::verify::VerifyReport;

pub(crate) fn store_of(state: &AppState) -> InstanceStore {
    pomelo_core::folders::active_store(&state.store.root)
}

pub(crate) fn is_game_running(state: &AppState) -> Option<u32> {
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

pub(crate) fn apply_net_from_cfg(cfg: &AppConfig) {
    let mirror = if cfg.source == "custom" {
        Some(cfg.custom_mirror.as_str())
    } else {
        None
    };
    pomelo_core::set_net_config(&cfg.proxy, &cfg.proxy_url, mirror);
    pomelo_core::set_prefer_mirror(cfg.source != "official");
}

pub(crate) fn validate_safe_file(name: &str) -> Result<String, String> {
    pomelo_core::content::safe_file_name(name)
        .map(str::to_string)
        .ok_or_else(|| format!("远端返回了不安全的文件名：{name}"))
}

/// EULA 门禁守卫：要求当前账号列表中至少保留 1 个已验证的微软正版账号。
pub(crate) fn require_msa_verified(data_root: &std::path::Path) -> IpcResult<()> {
    let accounts = pomelo_core::auth::load_accounts(data_root).map_err(|e| IpcError::from(e.to_string()))?;
    if pomelo_core::auth::has_verified_msa_account(&accounts) {
        Ok(())
    } else {
        Err(IpcError::msa_required())
    }
}


/* ---------------- 实例与游戏文件夹 ---------------- */

#[derive(Serialize)]
pub(crate) struct InstanceView {
    #[serde(flatten)]
    pub(crate) inst: Instance,
    pub(crate) mods_count: usize,
    pub(crate) has_custom_icon: bool,
}

pub(crate) fn cfg_of(state: &AppState) -> AppConfig {
    pomelo_core::config::load_config(&state.data_root)
}

pub(crate) fn to_instance_view_with_cache(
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

pub(crate) fn to_instance_view(store: &InstanceStore, cfg: &AppConfig, inst: Instance) -> InstanceView {
    let mut cache = std::collections::HashMap::new();
    to_instance_view_with_cache(store, cfg, inst, &mut cache)
}


pub(crate) fn open_path(dir: &std::path::Path) -> Result<(), String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_safe_file_rejects_traversal_and_accepts_normal_names() {
        assert_eq!(validate_safe_file("foo.jar").unwrap(), "foo.jar");
        assert_eq!(validate_safe_file("  mod-1.2.jar  ").unwrap(), "mod-1.2.jar");
        assert!(validate_safe_file("").is_err());
        assert!(validate_safe_file(".").is_err());
        assert!(validate_safe_file("..").is_err());
        assert!(validate_safe_file("../evil.jar").is_err());
        assert!(validate_safe_file("dir/evil.jar").is_err());
        assert!(validate_safe_file("dir\\evil.jar").is_err());
    }

    #[test]
    fn installer_active_guard_decrements_on_drop() {
        let counter = Arc::new(AtomicUsize::new(0));
        {
            let _g1 = enter_official_installer(&counter);
            let _g2 = enter_official_installer(&counter);
            assert_eq!(counter.load(Ordering::SeqCst), 2);
        }
        assert_eq!(counter.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn installing_guard_tracks_and_clears_instance_id() {
        let store = InstanceStore::new(std::env::temp_dir().join("pomelo-state-test"));
        let state = AppState {
            store,
            data_root: std::env::temp_dir().join("pomelo-state-test-data"),
            game: Arc::new(Mutex::new(None)),
            game_user_stopped: Arc::new(AtomicBool::new(false)),
            tasks: Arc::new(Mutex::new(HashMap::new())),
            launch_cancel: Arc::new(AtomicBool::new(false)),
            installing_instances: Arc::new(Mutex::new(HashSet::new())),
            installer_active: Arc::new(AtomicUsize::new(0)),
        };
        {
            let _g = register_installing(&state, "1.21.4-fabric");
            assert!(state.installing_instances.lock().unwrap().contains("1.21.4-fabric"));
        }
        assert!(!state.installing_instances.lock().unwrap().contains("1.21.4-fabric"));
    }

    #[test]
    fn is_game_running_returns_none_when_no_child_is_running() {
        let store = InstanceStore::new(std::env::temp_dir().join("pomelo-state-test-running"));
        let state = AppState {
            store,
            data_root: std::env::temp_dir().join("pomelo-state-test-running-data"),
            game: Arc::new(Mutex::new(None)),
            game_user_stopped: Arc::new(AtomicBool::new(false)),
            tasks: Arc::new(Mutex::new(HashMap::new())),
            launch_cancel: Arc::new(AtomicBool::new(false)),
            installing_instances: Arc::new(Mutex::new(HashSet::new())),
            installer_active: Arc::new(AtomicUsize::new(0)),
        };
        assert_eq!(is_game_running(&state), None);
    }
}

