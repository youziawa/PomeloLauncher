//! 在线整合包下载与安装编排（Modrinth / CurseForge，UI 无关）。

use super::{import_local_pack, validate_safe_file, InstalledPackResult, OnlineModpackRequest};
use crate::config::AppConfig;
use crate::instance::{InstanceStore, ModpackMeta};
use crate::progress::{InstallProgressEvent, ProgressSink};
use pomelo_downloader::{DownloadControl, DownloadItem, Downloader};
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};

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
