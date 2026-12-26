//! 桌面端整合包命令薄封装：仅负责文件选择器、任务注册与进度桥接。

use crate::services::install::tauri_progress_sink;
use crate::state::*;
use pomelo_core::services::modpacks::{
    self as core_modpacks, InstalledPackResult, ModpackUpdateInfo, ModpackUpdateResult,
    OnlineModpackRequest,
};
use tauri::State;

#[tauri::command]
pub(crate) async fn import_modpack_path(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: String,
    task_id: Option<String>,
) -> IpcResult<String> {
    let pack_path = std::path::PathBuf::from(&path);
    if !pack_path.is_file() {
        return Err(IpcError::from(format!("找不到整合包文件：{path}")));
    }
    let lower = pack_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !lower.ends_with(".mrpack") && !lower.ends_with(".zip") {
        return Err(IpcError::from("仅支持拖入 .mrpack 或 .zip 格式的整合包"));
    }
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let sink = tauri_progress_sink(&app);
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    core_modpacks::import_local_pack(
        &sink,
        &state.data_root,
        &store,
        &cfg,
        &pack_path,
        None,
        None,
        tid.as_deref(),
        &ctrl,
        &state.installer_active,
        Some(&state.installing_instances),
    )
    .await
    .map(|(_, s, _)| s)
    .map_err(IpcError::from)
}

#[tauri::command]
pub(crate) async fn import_dropped_modpack(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    file_name: String,
    bytes: Vec<u8>,
    task_id: Option<String>,
) -> IpcResult<String> {
    let safe_name = validate_safe_file(&file_name).map_err(IpcError::from)?;
    let lower = safe_name.to_ascii_lowercase();
    if !lower.ends_with(".mrpack") && !lower.ends_with(".zip") {
        return Err(IpcError::from("仅支持拖入 .mrpack 或 .zip 格式的整合包"));
    }
    let cache_dir = state.data_root.join("cache").join("packs");
    let _ = std::fs::create_dir_all(&cache_dir);
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let tmp_path = cache_dir.join(format!("dropped-{ts}-{safe_name}"));
    tokio::fs::write(&tmp_path, &bytes)
        .await
        .map_err(|e| IpcError::from(format!("写入临时整合包失败：{e}")))?;

    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let sink = tauri_progress_sink(&app);
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    let res = core_modpacks::import_local_pack(
        &sink,
        &state.data_root,
        &store,
        &cfg,
        &tmp_path,
        None,
        None,
        tid.as_deref(),
        &ctrl,
        &state.installer_active,
        Some(&state.installing_instances),
    )
    .await
    .map(|(_, s, _)| s)
    .map_err(IpcError::from);
    let _ = std::fs::remove_file(&tmp_path);
    res
}

#[tauri::command]
pub(crate) async fn import_mrpack(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    task_id: Option<String>,
) -> IpcResult<String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .set_title("选择整合包")
        .add_filter("整合包", &["mrpack", "zip"])
        .blocking_pick_file();
    let Some(file) = picked else {
        return Err(IpcError::cancelled_default());
    };
    let path = file
        .into_path()
        .map_err(|_| "这个位置不能当作本地文件打开".to_string())?;
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let sink = tauri_progress_sink(&app);
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    core_modpacks::import_local_pack(
        &sink,
        &state.data_root,
        &store,
        &cfg,
        &path,
        None,
        None,
        tid.as_deref(),
        &ctrl,
        &state.installer_active,
        Some(&state.installing_instances),
    )
    .await
    .map(|(_, s, _)| s)
    .map_err(IpcError::from)
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn install_online_modpack(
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
) -> IpcResult<InstalledPackResult> {
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let sink = tauri_progress_sink(&app);
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    core_modpacks::install_online_modpack(
        &sink,
        &state.data_root,
        &store,
        &cfg,
        OnlineModpackRequest {
            source,
            instance_name,
            slug,
            version_id,
            curse_mod_id,
            curse_file_id,
            icon_url,
            api_key,
        },
        tid.as_deref(),
        &ctrl,
        &state.installer_active,
        Some(&state.installing_instances),
    )
    .await
    .map_err(IpcError::from)
}

#[tauri::command]
pub(crate) async fn check_modpack_update(
    state: State<'_, AppState>,
    id: String,
) -> Result<ModpackUpdateInfo, String> {
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    core_modpacks::check_modpack_update(&store, &cfg, &id).await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn update_modpack(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    target_version_id: Option<String>,
    target_curse_file_id: Option<i64>,
    task_id: Option<String>,
) -> IpcResult<ModpackUpdateResult> {
    if is_game_running(&state).is_some() {
        return Err(IpcError::game_running("游戏正在运行，请先关闭游戏再更新整合包"));
    }
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let sink = tauri_progress_sink(&app);
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    core_modpacks::update_modpack(
        &sink,
        &state.data_root,
        &store,
        &cfg,
        &id,
        target_version_id.as_deref(),
        target_curse_file_id,
        tid.as_deref(),
        &ctrl,
        &state.installer_active,
    )
    .await
    .map_err(IpcError::from)
}
