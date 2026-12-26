//! 桌面端资源中心与模组管理薄封装：仅负责任务注册、文件选择框与进度桥接。

use crate::services::install::tauri_progress_sink;
use crate::state::*;
use pomelo_core::services::resources::{
    self as core_res, CurseHit, DepInfo, ModUpdateInfo, ModVersionInfo,
};
use std::path::PathBuf;
use tauri::State;

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn install_mod(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    slug: String,
    category: String,
    version_id: Option<String>,
    task_id: Option<String>,
    skip_if_installed: Option<bool>,
) -> IpcResult<String> {
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let sink = tauri_progress_sink(&app);
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    core_res::install_mod(
        &sink,
        &store,
        &cfg,
        &instance_id,
        &slug,
        &category,
        version_id.as_deref(),
        tid.as_deref(),
        skip_if_installed.unwrap_or(false),
        &ctrl,
    )
    .await
    .map_err(IpcError::from)
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn install_curse_dep(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    mod_id: i64,
    slug: String,
    title: Option<String>,
    api_key: String,
    task_id: Option<String>,
) -> IpcResult<String> {
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let sink = tauri_progress_sink(&app);
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    core_res::install_curse_dep(
        &sink,
        &store,
        &cfg,
        &instance_id,
        mod_id,
        &slug,
        title.as_deref(),
        &api_key,
        tid.as_deref(),
        &ctrl,
    )
    .await
    .map_err(IpcError::from)
}

#[tauri::command]
pub(crate) async fn list_mod_versions(
    slug: String,
    game_version: Option<String>,
    loader: Option<String>,
) -> Result<Vec<ModVersionInfo>, String> {
    core_res::list_mod_versions(&slug, game_version.as_deref(), loader.as_deref()).await
}

#[tauri::command]
pub(crate) async fn search_modrinth(
    query: String,
    category: String,
    game_version: Option<String>,
    loader: Option<String>,
    tag: Option<String>,
    sort: Option<String>,
) -> Result<Vec<CurseHit>, String> {
    core_res::search_modrinth(
        &query,
        &category,
        game_version.as_deref(),
        loader.as_deref(),
        tag.as_deref(),
        sort.as_deref(),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn search_curseforge(
    api_key: String,
    query: String,
    category: String,
    game_version: Option<String>,
    loader: Option<String>,
    tag: Option<String>,
    sort: Option<String>,
) -> Result<Vec<CurseHit>, String> {
    core_res::search_curseforge(
        &api_key,
        &query,
        &category,
        game_version.as_deref(),
        loader.as_deref(),
        tag.as_deref(),
        sort.as_deref(),
    )
    .await
}

#[tauri::command]
pub(crate) async fn list_curse_files(
    api_key: String,
    mod_id: i64,
    game_version: Option<String>,
    loader: Option<String>,
) -> Result<Vec<ModVersionInfo>, String> {
    core_res::list_curse_files(&api_key, mod_id, game_version.as_deref(), loader.as_deref()).await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn install_curse_file(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    mod_id: i64,
    file_id: i64,
    category: String,
    api_key: String,
    task_id: Option<String>,
) -> IpcResult<String> {
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let sink = tauri_progress_sink(&app);
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    core_res::install_curse_file(
        &sink,
        &store,
        &cfg,
        &instance_id,
        mod_id,
        file_id,
        &category,
        &api_key,
        tid.as_deref(),
        &ctrl,
    )
    .await
    .map_err(IpcError::from)
}

#[tauri::command]
pub(crate) async fn check_mod_updates(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<ModUpdateInfo>, String> {
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    core_res::check_mod_updates(&store, &cfg, &id).await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn update_instance_mod(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    old_name: String,
    version_id: String,
    source: Option<String>,
    curse_mod_id: Option<i64>,
    curse_file_id: Option<i64>,
    task_id: Option<String>,
) -> IpcResult<String> {
    let (tid, ctrl, _guard) = register_task(&state, task_id);
    let sink = tauri_progress_sink(&app);
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    core_res::update_instance_mod(
        &sink,
        &store,
        &cfg,
        &id,
        &old_name,
        &version_id,
        source.as_deref(),
        curse_mod_id,
        curse_file_id,
        tid.as_deref(),
        &ctrl,
    )
    .await
    .map_err(IpcError::from)
}

#[tauri::command]
pub(crate) fn install_dropped_content_path(
    state: State<AppState>,
    id: String,
    category: String,
    path: String,
) -> IpcResult<String> {
    let game_dir = store_of(&state).game_dir_for(&id, &cfg_of(&state));
    pomelo_core::content::install_dropped_file(&game_dir, &category, std::path::Path::new(&path))
        .map_err(|e| IpcError::from(e.to_string()))
}

#[tauri::command]
pub(crate) fn install_dropped_content(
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
pub(crate) fn pick_and_install_mods(
    app: tauri::AppHandle,
    state: State<AppState>,
    id: String,
) -> IpcResult<usize> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .set_title("选择本地模组 (.jar)")
        .add_filter("Minecraft 模组", &["jar"])
        .blocking_pick_files();
    let Some(files) = picked else {
        return Err(IpcError::cancelled_default());
    };
    let paths: Vec<PathBuf> = files.into_iter().filter_map(|f| f.into_path().ok()).collect();
    let game_dir = store_of(&state).game_dir_for(&id, &cfg_of(&state));
    pomelo_core::content::install_local_mods(&game_dir, &paths).map_err(|e| IpcError::from(e.to_string()))
}

#[tauri::command]
pub(crate) async fn list_mod_deps(
    state: State<'_, AppState>,
    version_id: String,
    instance_id: Option<String>,
    source: Option<String>,
    curse_mod_id: Option<i64>,
    api_key: Option<String>,
) -> Result<Vec<DepInfo>, String> {
    let store = store_of(&state);
    let cfg = cfg_of(&state);
    core_res::list_mod_deps(
        &store,
        &cfg,
        &version_id,
        instance_id.as_deref(),
        source.as_deref(),
        curse_mod_id,
        api_key.as_deref(),
    )
    .await
}
