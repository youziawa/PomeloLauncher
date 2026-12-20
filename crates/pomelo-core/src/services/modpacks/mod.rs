//! 整合包导入与在线安装编排（Modrinth `.mrpack` / CurseForge / MultiMC，UI 无关）。

pub mod online;
pub mod update;

pub use online::install_online_modpack;
pub use update::{check_modpack_update, update_modpack, ModpackUpdateInfo, ModpackUpdateResult};

use crate::config::AppConfig;
use crate::instance::InstanceStore;
use crate::progress::{InstallProgressEvent, ProgressSink};
use crate::services::install::{install_chain, materialize_loader};
use pomelo_downloader::{DownloadControl, DownloadItem, Downloader};
use serde::Serialize;
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize)]
pub struct InstalledPackResult {
    pub instance_id: String,
    pub summary: String,
}

pub struct OnlineModpackRequest {
    pub source: String,
    pub instance_name: Option<String>,
    pub slug: Option<String>,
    pub version_id: Option<String>,
    pub curse_mod_id: Option<i64>,
    pub curse_file_id: Option<i64>,
    pub icon_url: Option<String>,
    pub api_key: String,
}

struct InstallingGuard {
    set: Option<Arc<Mutex<HashSet<String>>>>,
    id: String,
}

impl Drop for InstallingGuard {
    fn drop(&mut self) {
        if let Some(set) = &self.set {
            if let Ok(mut guard) = set.lock() {
                guard.remove(&self.id);
            }
        }
    }
}

fn enter_installing(set: Option<&Arc<Mutex<HashSet<String>>>>, id: &str) -> InstallingGuard {
    if let Some(s) = set {
        if let Ok(mut guard) = s.lock() {
            guard.insert(id.to_string());
        }
    }
    InstallingGuard {
        set: set.cloned(),
        id: id.to_string(),
    }
}

pub(crate) fn validate_safe_file(name: &str) -> Result<String, String> {
    crate::content::safe_file_name(name)
        .map(str::to_string)
        .ok_or_else(|| format!("远端返回了不安全的文件名：{name}"))
}

/// 批量解析 CurseForge 整合包文件列表（优先 `POST /v1/mods/files` + `POST /v1/mods`，缺失项再逐个回退），
/// 返回 `(DownloadItem 列表, 托管相对路径列表)`。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn resolve_curse_pack_files(
    sink: &Arc<dyn ProgressSink>,
    task_id: Option<&str>,
    files: &[crate::packs::CurseFileRef],
    api_key: &str,
    game: &Path,
    ctrl: &DownloadControl,
    emit_progress: bool,
) -> Result<(Vec<DownloadItem>, Vec<String>), String> {
    let total = files.len();
    if total == 0 {
        return Ok((Vec::new(), Vec::new()));
    }
    let tid = task_id.map(str::to_string);
    let emit = |resolved: usize| {
        if emit_progress {
            sink.emit_install(InstallProgressEvent {
                task_id: tid.clone(),
                phase: "resolve".into(),
                current: resolved,
                total,
                bytes: 0,
                message: format!("解析整合包清单 {resolved}/{total}"),
            });
        }
    };
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    emit(0);

    let file_ids: Vec<i64> = files.iter().map(|f| f.file_id).collect();
    let mut batch_map = match crate::curseforge::batch_resolve_files(api_key, &file_ids).await {
        Ok(map) => map,
        Err(crate::error::PomeloError::Auth(msg)) => return Err(msg),
        Err(e) => {
            tracing::warn!("CurseForge 批量解析文件清单失败，回退逐项查询：{e}");
            std::collections::HashMap::new()
        }
    };

    let mut ready: Vec<(crate::packs::CurseFileRef, String, crate::curseforge::CurseFile)> =
        Vec::with_capacity(total);
    let mut fallback: Vec<crate::packs::CurseFileRef> = Vec::new();
    for file in files {
        match batch_map.remove(&file.file_id) {
            Some((Some(url), meta)) => ready.push((file.clone(), url, meta)),
            _ => fallback.push(file.clone()),
        }
    }
    emit(ready.len());

    if !fallback.is_empty() {
        let sem = Arc::new(tokio::sync::Semaphore::new(12));
        let mut join_set = tokio::task::JoinSet::new();
        for file in fallback {
            let permit = sem.clone().acquire_owned().await.map_err(|e| e.to_string())?;
            let key = api_key.to_string();
            let ctrl_c = ctrl.clone();
            join_set.spawn(async move {
                let _permit = permit;
                ctrl_c.wait_if_paused().await.map_err(|e| e.to_string())?;
                let (url, meta) = crate::curseforge::resolve_download(&key, file.project_id, file.file_id)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok::<(crate::packs::CurseFileRef, String, crate::curseforge::CurseFile), String>((file, url, meta))
            });
        }
        while let Some(res) = join_set.join_next().await {
            if ctrl.is_cancelled() {
                join_set.abort_all();
                return Err("已取消".into());
            }
            let item = match res {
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
            ready.push(item);
            emit(ready.len());
        }
    }

    let zip_mod_ids: Vec<i64> = ready
        .iter()
        .filter(|(_, _, m)| m.file_name.to_ascii_lowercase().ends_with(".zip"))
        .map(|(f, _, _)| f.project_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let mut class_map = if zip_mod_ids.is_empty() {
        std::collections::HashMap::new()
    } else {
        match crate::curseforge::batch_project_class_ids(api_key, &zip_mod_ids).await {
            Ok(map) => map,
            Err(e) => {
                tracing::warn!("CurseForge 批量查询 .zip 项目分类失败，回退逐项查询：{e}");
                std::collections::HashMap::new()
            }
        }
    };
    let missing_zip_ids: Vec<i64> = zip_mod_ids
        .into_iter()
        .filter(|id| !class_map.contains_key(id))
        .collect();
    if !missing_zip_ids.is_empty() {
        let sem = Arc::new(tokio::sync::Semaphore::new(8));
        let mut js = tokio::task::JoinSet::new();
        for mid in missing_zip_ids {
            let permit = sem.clone().acquire_owned().await.map_err(|e| e.to_string())?;
            let key = api_key.to_string();
            js.spawn(async move {
                let _permit = permit;
                (mid, crate::curseforge::project_class_id(&key, mid).await)
            });
        }
        while let Some(res) = js.join_next().await {
            if let Ok((mid, Some(cid))) = res {
                class_map.insert(mid, cid);
            }
        }
    }

    let mut items = Vec::with_capacity(total);
    let mut managed = Vec::with_capacity(total);
    let mut created_dirs: HashSet<std::path::PathBuf> = HashSet::new();
    for (file, url, meta) in ready {
        let safe_name = validate_safe_file(&meta.file_name)?;
        let subdir = if safe_name.to_ascii_lowercase().ends_with(".zip") {
            match class_map.get(&file.project_id).copied() {
                Some(12) => "resourcepacks",
                Some(6552) => "shaderpacks",
                _ => "mods",
            }
        } else {
            "mods"
        };
        managed.push(format!("{subdir}/{safe_name}"));
        let dest = game.join(subdir).join(&safe_name);
        if let Some(parent) = dest.parent() {
            if created_dirs.insert(parent.to_path_buf()) {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        items.push(DownloadItem {
            url,
            target: dest,
            sha1: meta.sha1,
            size: if meta.size > 0 { Some(meta.size) } else { None },
        });
    }
    emit(total);
    Ok((items, managed))
}

#[allow(clippy::too_many_arguments)]
pub async fn import_local_pack(
    sink: &Arc<dyn ProgressSink>,
    data_root: &Path,
    store: &InstanceStore,
    cfg: &AppConfig,
    path: &Path,
    custom_name: Option<&str>,
    api_key_override: Option<&str>,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    installer_active: &Arc<AtomicUsize>,
    installing_set: Option<&Arc<Mutex<HashSet<String>>>>,
) -> Result<(String, String, Vec<String>), String> {
    match crate::packs::sniff(path).map_err(|e| e.to_string())? {
        crate::packs::PackKind::Mrpack => {
            import_modrinth_pack(
                sink,
                data_root,
                store,
                cfg,
                path,
                custom_name,
                task_id,
                ctrl,
                installer_active,
                installing_set,
            )
            .await
        }
        crate::packs::PackKind::Curse => {
            import_curse_pack(
                sink,
                data_root,
                store,
                cfg,
                path,
                custom_name,
                api_key_override,
                task_id,
                ctrl,
                installer_active,
                installing_set,
            )
            .await
        }
        crate::packs::PackKind::MultiMc => import_multi_pack(
            sink,
            data_root,
            store,
            cfg,
            path,
            task_id,
            ctrl,
            installer_active,
            installing_set,
        )
        .await
        .map(|summary| (String::new(), summary, Vec::new())),
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn import_modrinth_pack(
    sink: &Arc<dyn ProgressSink>,
    data_root: &Path,
    store: &InstanceStore,
    cfg: &AppConfig,
    path: &Path,
    custom_name: Option<&str>,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    installer_active: &Arc<AtomicUsize>,
    installing_set: Option<&Arc<Mutex<HashSet<String>>>>,
) -> Result<(String, String, Vec<String>), String> {
    let index = crate::mrpack::read_index(path).map_err(|e| e.to_string())?;
    let pack_title = custom_name.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&index.name);
    let mut inst = store
        .create(pack_title, &index.minecraft, &index.loader, "full")
        .map_err(|e| e.to_string())?;
    let _inst_guard = enter_installing(installing_set, &inst.id);
    inst.loader_version = index.loader_version.clone();
    store.save(&inst).map_err(|e| e.to_string())?;
    let res = if index.loader == "vanilla" {
        install_chain(sink, store, &inst, cfg.source != "official", cfg.concurrency, task_id, ctrl).await
    } else {
        materialize_loader(sink, data_root, store, &mut inst, cfg.source != "official", cfg.concurrency, task_id, ctrl, installer_active).await
    };
    if let Err(e) = res {
        let _ = store.delete_version(&inst.id);
        return Err(e);
    }
    let game = store.game_dir_for(&inst.id, cfg);
    let override_files = crate::mrpack::extract_overrides_tracked(path, &game, false).map_err(|e| e.to_string())?;
    let overrides = override_files.len();
    let total = index.files.len();
    let mut managed_files = override_files;
    let mut items = Vec::with_capacity(total);
    for file in &index.files {
        let rel = crate::mrpack::safe_rel(&file.path).map_err(|e| e.to_string())?;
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
        let sink_dl = Arc::clone(sink);
        let tid = task_id.map(str::to_string);
        let summary = Downloader::new(cfg.source != "official", cfg.concurrency.max(4))
            .download_all_controlled_with_progress(items, ctrl, move |cur, tot, bytes| {
                sink_dl.emit_install(InstallProgressEvent {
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
            return Err(format!("整合包「{pack_title}」有 {} 个文件下载失败，请检查网络或重试", summary.failed));
        }
    }
    Ok((inst.id, format!("{pack_title}（覆盖 {overrides} 个文件，下载 {total} 个）"), managed_files))
}

#[allow(clippy::too_many_arguments)]
pub async fn import_curse_pack(
    sink: &Arc<dyn ProgressSink>,
    data_root: &Path,
    store: &InstanceStore,
    cfg: &AppConfig,
    path: &Path,
    custom_name: Option<&str>,
    api_key_override: Option<&str>,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    installer_active: &Arc<AtomicUsize>,
    installing_set: Option<&Arc<Mutex<HashSet<String>>>>,
) -> Result<(String, String, Vec<String>), String> {
    let api_key = api_key_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.curseforge_key);
    let pack = crate::packs::read_curse(path).map_err(|e| e.to_string())?;
    let pack_title = custom_name.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&pack.name);
    let mut inst = store
        .create(pack_title, &pack.minecraft, &pack.loader, "full")
        .map_err(|e| e.to_string())?;
    let _inst_guard = enter_installing(installing_set, &inst.id);
    inst.loader_version = pack.loader_version.clone();
    store.save(&inst).map_err(|e| e.to_string())?;
    let res = if pack.loader == "vanilla" {
        install_chain(sink, store, &inst, cfg.source != "official", cfg.concurrency, task_id, ctrl).await
    } else {
        materialize_loader(sink, data_root, store, &mut inst, cfg.source != "official", cfg.concurrency, task_id, ctrl, installer_active).await
    };
    if let Err(e) = res {
        let _ = store.delete_version(&inst.id);
        return Err(e);
    }
    let game = store.game_dir_for(&inst.id, cfg);
    let override_files = crate::packs::extract_prefixes_tracked(path, &game, &[&pack.overrides], false).map_err(|e| e.to_string())?;
    let overrides = override_files.len();
    let total = pack.files.len();
    let mut managed_files = override_files;

    let (items, resolved_managed) = match resolve_curse_pack_files(sink, task_id, &pack.files, api_key, &game, ctrl, true).await {
        Ok(v) => v,
        Err(e) => {
            let _ = store.delete_version(&inst.id);
            return Err(e);
        }
    };
    managed_files.extend(resolved_managed);

    if !items.is_empty() {
        let sink_dl = Arc::clone(sink);
        let tid_dl = task_id.map(str::to_string);
        let summary = Downloader::new(cfg.source != "official", cfg.concurrency.max(4))
            .download_all_controlled_with_progress(items, ctrl, move |cur, tot, bytes| {
                sink_dl.emit_install(InstallProgressEvent {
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
            return Err(format!("整合包「{pack_title}」有 {} 个文件下载失败，请检查网络或重试", summary.failed));
        }
    }
    Ok((inst.id, format!("{pack_title}（覆盖 {overrides} 个文件，下载 {total} 个文件）"), managed_files))
}

#[allow(clippy::too_many_arguments)]
pub async fn import_multi_pack(
    sink: &Arc<dyn ProgressSink>,
    data_root: &Path,
    store: &InstanceStore,
    cfg: &AppConfig,
    path: &Path,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    installer_active: &Arc<AtomicUsize>,
    installing_set: Option<&Arc<Mutex<HashSet<String>>>>,
) -> Result<String, String> {
    let pack = crate::packs::read_multi(path).map_err(|e| e.to_string())?;
    let mut inst = store
        .create(&pack.name, &pack.minecraft, &pack.loader, "full")
        .map_err(|e| e.to_string())?;
    let _inst_guard = enter_installing(installing_set, &inst.id);
    inst.loader_version = pack.loader_version.clone();
    store.save(&inst).map_err(|e| e.to_string())?;
    let res = if pack.loader == "vanilla" {
        install_chain(sink, store, &inst, cfg.source != "official", cfg.concurrency, task_id, ctrl).await
    } else {
        materialize_loader(sink, data_root, store, &mut inst, cfg.source != "official", cfg.concurrency, task_id, ctrl, installer_active).await
    };
    if let Err(e) = res {
        let _ = store.delete_version(&inst.id);
        return Err(e);
    }
    let game = store.game_dir_for(&inst.id, cfg);
    let copied = crate::packs::extract_prefixes(path, &game, &[".minecraft", "minecraft", "overrides"])
        .map_err(|e| e.to_string())?;
    Ok(format!("{}（解出 {copied} 个文件）", pack.name))
}
