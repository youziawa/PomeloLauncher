//! 整合包导入与在线安装编排（Modrinth `.mrpack` / CurseForge / MultiMC，UI 无关）。

pub mod update;

pub use update::{check_modpack_update, update_modpack, ModpackUpdateInfo, ModpackUpdateResult};

use crate::config::AppConfig;
use crate::instance::{InstanceStore, ModpackMeta};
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

/// 并发解析 CurseForge 整合包文件列表，返回 `(DownloadItem 列表, 托管相对路径列表)`。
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
    let tid = task_id.map(str::to_string);
    let sem = Arc::new(tokio::sync::Semaphore::new(6));
    let mut join_set = tokio::task::JoinSet::new();
    for file in files.iter().cloned() {
        let permit = sem.clone().acquire_owned().await.map_err(|e| e.to_string())?;
        let key = api_key.to_string();
        let ctrl_c = ctrl.clone();
        join_set.spawn(async move {
            let _permit = permit;
            ctrl_c.wait_if_paused().await.map_err(|e| e.to_string())?;
            let (url, meta) = crate::curseforge::resolve_download(&key, file.project_id, file.file_id)
                .await
                .map_err(|e| e.to_string())?;
            let safe_name = validate_safe_file(&meta.file_name)?;
            let subdir = if safe_name.to_ascii_lowercase().ends_with(".zip") {
                match crate::curseforge::project_class_id(&key, file.project_id).await {
                    Some(12) => "resourcepacks",
                    Some(6552) => "shaderpacks",
                    _ => "mods",
                }
            } else {
                "mods"
            };
            Ok::<(String, String, crate::curseforge::CurseFile), String>((
                subdir.to_string(),
                url,
                meta,
            ))
        });
    }

    let mut items = Vec::with_capacity(total);
    let mut managed = Vec::with_capacity(total);
    let mut resolved = 0usize;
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
        resolved += 1;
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
        let safe_name = validate_safe_file(&meta.file_name)?;
        managed.push(format!("{subdir}/{safe_name}"));
        let dest = game.join(&subdir).join(&safe_name);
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
pub async fn install_online_modpack(
    sink: &Arc<dyn ProgressSink>,
    data_root: &Path,
    store: &InstanceStore,
    cfg: &AppConfig,
    req: OnlineModpackRequest,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    installer_active: &Arc<AtomicUsize>,
    installing_set: Option<&Arc<Mutex<HashSet<String>>>>,
) -> Result<InstalledPackResult, String> {
    if let Some(custom) = req.instance_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        store
            .ensure_name_available(custom, None, None, None)
            .map_err(|e| e.to_string())?;
    }
    let eff_key = if req.api_key.trim().is_empty() {
        cfg.curseforge_key.clone()
    } else {
        req.api_key.clone()
    };
    let cache_dir = data_root.join("cache").join("packs");
    let _ = std::fs::create_dir_all(&cache_dir);

    let (dl_item, resolved_meta) = resolve_online_modpack_download(&req, &eff_key, &cache_dir).await?;
    let pack_path = dl_item.target.clone();
    let sink_dl = Arc::clone(sink);
    let tid_cb = task_id.map(str::to_string);
    let dl_name = pack_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("modpack")
        .to_string();
    Downloader::new(cfg.source != "official", 4)
        .download_controlled_with_progress(&dl_item, ctrl, move |bytes, total| {
            let tot = total.unwrap_or(0) as usize;
            let cur = if tot > 0 { (bytes as usize).min(tot) } else { 0 };
            sink_dl.emit_install(InstallProgressEvent {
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

    let custom_name = req.instance_name.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let res = import_local_pack(
        sink,
        data_root,
        store,
        cfg,
        &pack_path,
        custom_name,
        Some(&eff_key),
        task_id,
        ctrl,
        installer_active,
        installing_set,
    )
    .await;
    let _ = std::fs::remove_file(&pack_path);
    let (instance_id, summary, managed_files) = res?;

    if !instance_id.is_empty() {
        if let Ok(mut inst) = store.load(&instance_id) {
            let mut mp = resolved_meta;
            if mp.pack_name.trim().is_empty() {
                mp.pack_name = inst.name.clone();
            }
            mp.managed_files = managed_files;
            inst.modpack = Some(mp);
            let _ = store.save(&inst);
        }
        if let Some(url) = req.icon_url.as_deref().map(str::trim).filter(|u| u.starts_with("https://")) {
            let tmp_icon = cache_dir.join(format!("icon-{instance_id}.img"));
            let icon_item = DownloadItem {
                url: url.to_string(),
                target: tmp_icon.clone(),
                sha1: None,
                size: None,
            };
            if Downloader::new(false, 1).download(&icon_item).await.is_ok() {
                let _ = store.set_custom_icon(&instance_id, &tmp_icon);
            }
            let _ = std::fs::remove_file(&tmp_icon);
        }
    }

    Ok(InstalledPackResult { instance_id, summary })
}

async fn resolve_online_modpack_download(
    req: &OnlineModpackRequest,
    eff_key: &str,
    cache_dir: &Path,
) -> Result<(DownloadItem, ModpackMeta), String> {
    if req.source == "curseforge" {
        let mod_id = req.curse_mod_id.ok_or_else(|| "缺少 CurseForge 整合包 ID".to_string())?;
        let file_id = match req.curse_file_id {
            Some(fid) if fid > 0 => fid,
            _ => {
                let files = crate::curseforge::list_files(eff_key, mod_id, None, None)
                    .await
                    .map_err(|e| e.to_string())?;
                files
                    .into_iter()
                    .next()
                    .ok_or_else(|| "该整合包没有可下载版本".to_string())?
                    .id
            }
        };
        let (url, meta) = crate::curseforge::resolve_download(eff_key, mod_id, file_id)
            .await
            .map_err(|e| e.to_string())?;
        let safe_name = validate_safe_file(&meta.file_name)?;
        let item = DownloadItem {
            url,
            target: cache_dir.join(format!("{mod_id}-{file_id}-{safe_name}")),
            sha1: meta.sha1,
            size: if meta.size > 0 { Some(meta.size) } else { None },
        };
        let mp_meta = ModpackMeta {
            source: "curseforge".into(),
            project_id: None,
            slug: None,
            curse_mod_id: Some(mod_id),
            version_id: None,
            version_number: Some(meta.display_name.clone()),
            curse_file_id: Some(file_id),
            pack_name: meta.display_name,
            managed_files: Vec::new(),
        };
        Ok((item, mp_meta))
    } else {
        let ver = if let Some(vid) = req.version_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            crate::modrinth::version_by_id(vid).await.map_err(|e| e.to_string())?
        } else {
            let s = req
                .slug
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "缺少整合包标识".to_string())?;
            crate::modrinth::latest_version(s, None, None)
                .await
                .map_err(|e| e.to_string())?
        };
        let file = ver
            .primary_file()
            .ok_or_else(|| "该整合包版本没有可下载文件".to_string())?;
        let safe_name = validate_safe_file(&file.filename)?;
        let item = DownloadItem {
            url: file.url.clone(),
            target: cache_dir.join(format!("{}-{safe_name}", ver.id)),
            sha1: file.hashes.get("sha1").cloned(),
            size: Some(file.size),
        };
        let mp_meta = ModpackMeta {
            source: "modrinth".into(),
            project_id: Some(ver.project_id.clone()),
            slug: req.slug.clone(),
            curse_mod_id: None,
            version_id: Some(ver.id.clone()),
            version_number: Some(ver.version_number.clone()),
            curse_file_id: None,
            pack_name: ver.name,
            managed_files: Vec::new(),
        };
        Ok((item, mp_meta))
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
