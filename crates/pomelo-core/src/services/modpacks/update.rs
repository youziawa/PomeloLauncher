//! 整合包在线检查更新与受保护差量更新编排（UI 无关）。

use super::{resolve_curse_pack_files, validate_safe_file};
use crate::config::AppConfig;
use crate::instance::{InstanceStore, ModpackMeta};
use crate::progress::{InstallProgressEvent, ProgressSink};
use crate::services::install::materialize_loader;
use pomelo_downloader::{DownloadControl, DownloadItem, Downloader};
use serde::Serialize;
use std::path::Path;
use std::sync::atomic::AtomicUsize;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize)]
pub struct ModpackUpdateInfo {
    pub has_update: bool,
    pub source: String,
    pub pack_name: String,
    pub current_version: String,
    pub latest_version: String,
    pub latest_version_id: Option<String>,
    pub latest_curse_file_id: Option<i64>,
    pub published_at: String,
    pub mc_versions: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModpackUpdateResult {
    pub instance_id: String,
    pub removed_count: usize,
    pub updated_count: usize,
    pub new_version: String,
    pub summary: String,
}

pub async fn check_modpack_update(
    store: &InstanceStore,
    cfg: &AppConfig,
    id: &str,
) -> Result<ModpackUpdateInfo, String> {
    let inst = store.load(id).map_err(|e| e.to_string())?;
    let mp = inst
        .modpack
        .clone()
        .ok_or_else(|| "该实例不是通过在线整合包安装，暂不支持在线检查更新".to_string())?;
    let current_ver = mp
        .version_number
        .clone()
        .or_else(|| mp.version_id.clone())
        .or_else(|| mp.curse_file_id.map(|f| f.to_string()))
        .unwrap_or_else(|| "未知".into());

    if mp.source == "curseforge" {
        let mod_id = mp
            .curse_mod_id
            .ok_or_else(|| "缺少 CurseForge 整合包 ID".to_string())?;
        let files = crate::curseforge::list_files(&cfg.curseforge_key, mod_id, None, None)
            .await
            .map_err(|e| e.to_string())?;
        let latest = files
            .into_iter()
            .next()
            .ok_or_else(|| "未查询到可用的整合包版本".to_string())?;
        let has_update = mp.curse_file_id.map(|cur| cur != latest.id).unwrap_or(true);
        Ok(ModpackUpdateInfo {
            has_update,
            source: "curseforge".into(),
            pack_name: if mp.pack_name.is_empty() { inst.name } else { mp.pack_name },
            current_version: current_ver,
            latest_version: latest.display_name,
            latest_version_id: None,
            latest_curse_file_id: Some(latest.id),
            published_at: latest.date.chars().take(10).collect(),
            mc_versions: latest.game_versions,
        })
    } else {
        let target = mp
            .slug
            .as_deref()
            .or(mp.project_id.as_deref())
            .ok_or_else(|| "缺少 Modrinth 整合包标识".to_string())?;
        let versions = crate::modrinth::list_versions(target, None, None)
            .await
            .map_err(|e| e.to_string())?;
        let latest = versions
            .into_iter()
            .next()
            .ok_or_else(|| "未查询到可用的整合包版本".to_string())?;
        let has_update = mp.version_id.as_deref() != Some(latest.id.as_str());
        Ok(ModpackUpdateInfo {
            has_update,
            source: "modrinth".into(),
            pack_name: if mp.pack_name.is_empty() { inst.name } else { mp.pack_name },
            current_version: current_ver,
            latest_version: latest.version_number,
            latest_version_id: Some(latest.id),
            latest_curse_file_id: None,
            published_at: latest.date_published.chars().take(10).collect(),
            mc_versions: latest.game_versions,
        })
    }
}

async fn resolve_update_archive(
    old_mp: &ModpackMeta,
    cfg: &AppConfig,
    cache_dir: &Path,
    target_version_id: Option<&str>,
    target_curse_file_id: Option<i64>,
) -> Result<(DownloadItem, ModpackMeta), String> {
    if old_mp.source == "curseforge" {
        let mod_id = old_mp
            .curse_mod_id
            .ok_or_else(|| "缺少 CurseForge 整合包 ID".to_string())?;
        let file_id = match target_curse_file_id {
            Some(fid) if fid > 0 => fid,
            _ => {
                let files = crate::curseforge::list_files(&cfg.curseforge_key, mod_id, None, None)
                    .await
                    .map_err(|e| e.to_string())?;
                files
                    .into_iter()
                    .next()
                    .ok_or_else(|| "未找到可更新版本".to_string())?
                    .id
            }
        };
        let (url, meta) = crate::curseforge::resolve_download(&cfg.curseforge_key, mod_id, file_id)
            .await
            .map_err(|e| e.to_string())?;
        let safe_name = validate_safe_file(&meta.file_name)?;
        let item = DownloadItem {
            url,
            target: cache_dir.join(format!("upd-{mod_id}-{file_id}-{safe_name}")),
            sha1: meta.sha1,
            size: if meta.size > 0 { Some(meta.size) } else { None },
        };
        let mut mp = old_mp.clone();
        mp.curse_file_id = Some(file_id);
        mp.version_number = Some(meta.display_name);
        Ok((item, mp))
    } else {
        let ver = if let Some(vid) = target_version_id.map(str::trim).filter(|s| !s.is_empty()) {
            crate::modrinth::version_by_id(vid).await.map_err(|e| e.to_string())?
        } else {
            let key = old_mp
                .slug
                .as_deref()
                .or(old_mp.project_id.as_deref())
                .ok_or_else(|| "缺少 Modrinth 整合包标识".to_string())?;
            crate::modrinth::latest_version(key, None, None)
                .await
                .map_err(|e| e.to_string())?
        };
        let file = ver
            .primary_file()
            .ok_or_else(|| "该版本缺少整合包下载文件".to_string())?;
        let safe_name = validate_safe_file(&file.filename)?;
        let item = DownloadItem {
            url: file.url.clone(),
            target: cache_dir.join(format!("upd-{}-{safe_name}", ver.id)),
            sha1: file.hashes.get("sha1").cloned(),
            size: Some(file.size),
        };
        let mut mp = old_mp.clone();
        mp.version_id = Some(ver.id.clone());
        mp.version_number = Some(ver.version_number.clone());
        Ok((item, mp))
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn update_modpack(
    sink: &Arc<dyn ProgressSink>,
    data_root: &Path,
    store: &InstanceStore,
    cfg: &AppConfig,
    id: &str,
    target_version_id: Option<&str>,
    target_curse_file_id: Option<i64>,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    installer_active: &Arc<AtomicUsize>,
) -> Result<ModpackUpdateResult, String> {
    let mut inst = store.load(id).map_err(|e| e.to_string())?;
    let old_mp = inst
        .modpack
        .clone()
        .ok_or_else(|| "该实例缺少整合包来源信息，无法差量更新".to_string())?;
    let cache_dir = data_root.join("cache").join("packs");
    let _ = std::fs::create_dir_all(&cache_dir);

    let (dl_item, mut new_mp) =
        resolve_update_archive(&old_mp, cfg, &cache_dir, target_version_id, target_curse_file_id).await?;
    let pack_path = dl_item.target.clone();
    let sink_dl = Arc::clone(sink);
    let tid_cb = task_id.map(str::to_string);
    Downloader::new(cfg.source != "official", cfg.concurrency.max(8))
        .download_controlled_with_progress(&dl_item, ctrl, move |bytes, total| {
            let tot = total.unwrap_or(0) as usize;
            let cur = if tot > 0 { (bytes as usize).min(tot) } else { 0 };
            sink_dl.emit_install(InstallProgressEvent {
                task_id: tid_cb.clone(),
                phase: "download".into(),
                current: cur,
                total: tot,
                bytes,
                message: "正在下载新版整合包".into(),
            });
        })
        .await
        .map_err(|e| e.to_string())?;

    if ctrl.is_cancelled() {
        let _ = std::fs::remove_file(&pack_path);
        return Err("已取消".into());
    }
    let game = store.game_dir_with_config(&inst, cfg);
    sink.emit_install(InstallProgressEvent {
        task_id: task_id.map(str::to_string),
        phase: "resolve".into(),
        current: 0,
        total: 0,
        bytes: 0,
        message: "正在更新前自动备份存档…".into(),
    });
    let inst_dir = store.instance_dir(id);
    let game_for_backup = game.clone();
    let max_keep = cfg.backup_max_count.clamp(1, 20) as usize;
    match tokio::task::spawn_blocking(move || {
        crate::content::backup_all_saves_with_retention(&inst_dir, &game_for_backup, max_keep)
    })
    .await
    {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => tracing::warn!("整合包更新前自动备份存档失败：{e}"),
        Err(e) => tracing::warn!("整合包更新前自动备份存档任务异常：{e}"),
    }
    if ctrl.is_cancelled() {
        let _ = std::fs::remove_file(&pack_path);
        return Err("已取消".into());
    }
    let mut new_managed: Vec<String> = Vec::new();
    let old_inst_snapshot = inst.clone();

    let update_res: Result<(), String> = async {
        let (pack_kind, new_mc, new_loader, new_loader_ver, curse_overrides, items) =
            match crate::packs::sniff(&pack_path).map_err(|e| e.to_string())? {
                crate::packs::PackKind::Mrpack => {
                    let index = crate::mrpack::read_index(&pack_path).map_err(|e| e.to_string())?;
                    let mut items = Vec::with_capacity(index.files.len());
                    for file in &index.files {
                        let rel = crate::mrpack::safe_rel(&file.path).map_err(|e| e.to_string())?;
                        new_managed.push(rel.to_string_lossy().replace('\\', "/"));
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
                    (
                        crate::packs::PackKind::Mrpack,
                        index.minecraft,
                        index.loader,
                        index.loader_version,
                        String::new(),
                        items,
                    )
                }
                crate::packs::PackKind::Curse => {
                    let pack = crate::packs::read_curse(&pack_path).map_err(|e| e.to_string())?;
                    let resolved = resolve_curse_pack_files(
                        sink,
                        task_id,
                        &pack.files,
                        &cfg.curseforge_key,
                        &game,
                        ctrl,
                        false,
                    )
                    .await?;
                    super::write_restricted_manifest(&game, &resolved.restricted);
                    new_managed.extend(resolved.managed);
                    (
                        crate::packs::PackKind::Curse,
                        pack.minecraft,
                        pack.loader,
                        pack.loader_version,
                        pack.overrides,
                        resolved.items,
                    )
                }
                crate::packs::PackKind::MultiMc => {
                    return Err("暂不支持此格式在线差量更新".into());
                }
            };

        if !items.is_empty() {
            let sink_upd = Arc::clone(sink);
            let tid_dl = task_id.map(str::to_string);
            let summary = Downloader::new(cfg.source != "official", cfg.concurrency.max(4))
                .download_all_controlled_with_progress(items, ctrl, move |cur, tot, bytes| {
                    sink_upd.emit_install(InstallProgressEvent {
                        task_id: tid_dl.clone(),
                        phase: "download".into(),
                        current: cur,
                        total: tot,
                        bytes,
                        message: format!("更新整合包文件 {cur}/{tot}"),
                    });
                })
                .await
                .map_err(|e| e.to_string())?;
            if summary.failed > 0 {
                return Err(format!("整合包更新有 {} 个文件下载失败，请稍后重试", summary.failed));
            }
        }

        if inst.mc_version != new_mc || inst.loader != new_loader || inst.loader_version != new_loader_ver {
            inst.mc_version = new_mc;
            inst.loader = new_loader.clone();
            inst.loader_version = new_loader_ver;
            store.save(&inst).map_err(|e| e.to_string())?;
            let loader_res = materialize_loader(
                sink,
                data_root,
                store,
                &mut inst,
                cfg.source != "official",
                cfg.concurrency,
                task_id,
                ctrl,
                installer_active,
            )
            .await;
            if let Err(e) = loader_res {
                let _ = store.save(&old_inst_snapshot);
                return Err(e);
            }
        }

        let overrides = match pack_kind {
            crate::packs::PackKind::Mrpack => {
                crate::mrpack::extract_overrides_tracked(&pack_path, &game, true).map_err(|e| e.to_string())?
            }
            crate::packs::PackKind::Curse => {
                crate::packs::extract_prefixes_tracked(&pack_path, &game, &[&curse_overrides], true)
                    .map_err(|e| e.to_string())?
            }
            crate::packs::PackKind::MultiMc => Vec::new(),
        };
        new_managed.extend(overrides);
        Ok(())
    }
    .await;

    let _ = std::fs::remove_file(&pack_path);
    update_res?;

    let removed_list = crate::instance::compute_modpack_removed_files(&old_mp.managed_files, &new_managed);
    let removed_count = crate::instance::remove_managed_files(&game, &removed_list);
    let updated_count = new_managed.len();
    new_mp.managed_files = new_managed;
    let new_ver_label = new_mp.version_number.clone().unwrap_or_else(|| "最新".into());
    inst.modpack = Some(new_mp);
    store.save(&inst).map_err(|e| e.to_string())?;

    Ok(ModpackUpdateResult {
        instance_id: inst.id,
        removed_count,
        updated_count,
        new_version: new_ver_label.clone(),
        summary: format!(
            "已更新至 {new_ver_label}（更新 {updated_count} 个托管文件，清理 {removed_count} 个旧文件，已保留个人存档与自装模组）"
        ),
    })
}
