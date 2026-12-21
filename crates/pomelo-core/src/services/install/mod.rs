//! 版本安装、加载器物化与官方安装器编排（UI 无关，供桌面端与 CLI 共用）。

pub mod installer_proc;
pub mod official_installer;

pub use official_installer::run_official_installer;

use crate::config::AppConfig;
use crate::instance::{is_installed, launch_id, Instance, InstanceStore};
use crate::progress::{InstallProgressEvent, ProgressSink};
use pomelo_downloader::{extract_natives, DownloadControl, DownloadItem, Downloader};
use std::path::Path;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub async fn load_vanilla_json_for(
    store: &InstanceStore,
    mc_version: &str,
    mirror: bool,
) -> Result<crate::meta::VersionJson, String> {
    let local = store
        .versions_dir()
        .join(mc_version)
        .join(format!("{mc_version}.json"));
    if local.is_file() {
        if let Ok(raw) = std::fs::read_to_string(&local) {
            if let Ok(vj) = serde_json::from_str::<crate::meta::VersionJson>(&raw) {
                return Ok(vj);
            }
        }
    }
    let manifest_url = if mirror {
        crate::meta::BMCLAPI_MANIFEST
    } else {
        crate::meta::OFFICIAL_MANIFEST
    };
    crate::meta::fetch_version_from_manifest(mc_version, manifest_url)
        .await
        .map_err(|e| e.to_string())
}

#[allow(clippy::too_many_arguments)]
pub async fn materialize_loader(
    sink: &Arc<dyn ProgressSink>,
    launcher_root: &Path,
    store: &InstanceStore,
    inst: &mut Instance,
    mirror: bool,
    concurrency: usize,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    installer_active: &Arc<AtomicUsize>,
) -> Result<(), String> {
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    let loader = inst.loader.clone();
    let want = inst.loader_version.clone().filter(|s| !s.is_empty());
    if loader == "forge" || loader == "neoforge" {
        store.save(inst).map_err(|e| e.to_string())?;
        install_with_loader(
            sink,
            launcher_root,
            store,
            &inst.id,
            mirror,
            concurrency,
            task_id,
            ctrl,
            installer_active,
        )
        .await?;
        *inst = store.load(&inst.id).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let dir = store.versions_dir().join(&inst.id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if loader == "fabric" || loader == "quilt" {
        write_fabric_or_quilt_standalone(store, inst, &dir, &loader, want, mirror).await?;
        install_chain(sink, store, inst, mirror, concurrency, task_id, ctrl).await?;
        *inst = store.load(&inst.id).map_err(|e| e.to_string())?;
        return Ok(());
    }
    if loader == "vanilla" {
        let vanilla = load_vanilla_json_for(store, &inst.mc_version, mirror).await?;
        let standalone = crate::meta::merge_chain_to_standalone(
            &inst.id,
            &inst.mc_version,
            "vanilla",
            None,
            &[vanilla],
        )
        .map_err(|e| e.to_string())?;
        std::fs::write(
            dir.join(format!("{}.json", inst.id)),
            serde_json::to_vec_pretty(&standalone).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        inst.launch_version = Some(inst.id.clone());
        store.save(inst).map_err(|e| e.to_string())?;
    }
    install_chain(sink, store, inst, mirror, concurrency, task_id, ctrl).await?;
    *inst = store.load(&inst.id).map_err(|e| e.to_string())?;
    Ok(())
}

async fn write_fabric_or_quilt_standalone(
    store: &InstanceStore,
    inst: &mut Instance,
    dir: &Path,
    loader: &str,
    want: Option<String>,
    mirror: bool,
) -> Result<(), String> {
    let base = if loader == "quilt" {
        crate::loaders::QUILT_META
    } else {
        crate::loaders::FABRIC_META
    };
    let (_profile_id, profile) = crate::loaders::meta_profile(base, &inst.mc_version, want.as_deref())
        .await
        .map_err(|e| e.to_string())?;
    let marker = if loader == "quilt" {
        "org.quiltmc:quilt-loader:"
    } else {
        "net.fabricmc:fabric-loader:"
    };
    let resolved_loader_ver = profile
        .libraries
        .iter()
        .find_map(|l| {
            l.name
                .starts_with(marker)
                .then(|| l.name.rsplit(':').next().unwrap_or("").to_string())
        })
        .or(want);
    inst.loader_version = resolved_loader_ver.clone();
    let vanilla = load_vanilla_json_for(store, &inst.mc_version, mirror).await?;
    let standalone = crate::meta::merge_chain_to_standalone(
        &inst.id,
        &inst.mc_version,
        loader,
        resolved_loader_ver.as_deref(),
        &[profile, vanilla],
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        dir.join(format!("{}.json", inst.id)),
        serde_json::to_vec_pretty(&standalone).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    inst.launch_version = Some(inst.id.clone());
    store.save(inst).map_err(|e| e.to_string())
}

pub async fn install_slug(
    store: &InstanceStore,
    cfg: &AppConfig,
    inst: &Instance,
    slug: &str,
    loader: &str,
    ctrl: &DownloadControl,
) -> Result<(), String> {
    let game_dir = store.game_dir_for(&inst.id, cfg);
    let local_mods = crate::content::list_mods(&game_dir);
    match crate::content::find_local_mod_match(&local_mods, slug, None) {
        Some(crate::content::LocalModMatch::Enabled(_)) => return Ok(()),
        Some(crate::content::LocalModMatch::Disabled(file)) => {
            let _ = crate::content::set_mod_enabled(&game_dir, &file, true);
            return Ok(());
        }
        None => {}
    }
    let version = crate::modrinth::latest_version(slug, Some(&inst.mc_version), Some(loader))
        .await
        .map_err(|e| e.to_string())?;
    let file = version
        .primary_file()
        .ok_or_else(|| format!("{slug} 没有可下载文件"))?;
    let safe_name = crate::content::safe_file_name(&file.filename)
        .ok_or_else(|| format!("远端返回了不安全的文件名：{}", file.filename))?;
    let target = game_dir.join("mods").join(safe_name);
    let item = DownloadItem {
        url: file.url.clone(),
        target,
        sha1: file.hashes.get("sha1").cloned(),
        size: Some(file.size),
    };
    Downloader::new(true, 4)
        .download_controlled(&item, ctrl)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

async fn collect_chain_download_items(
    store: &InstanceStore,
    resolved: &crate::meta::ResolvedVersion,
    env: &crate::meta::Env,
    mirror: bool,
) -> Result<(Vec<DownloadItem>, Vec<(Option<String>, Vec<String>)>), String> {
    let mut items: Vec<DownloadItem> = Vec::new();
    if let Some(art) = resolved.downloads.as_ref().and_then(|d| d.client.as_ref()) {
        items.push(DownloadItem {
            url: art.url.clone(),
            target: store
                .versions_dir()
                .join(&resolved.jar_id)
                .join(format!("{}.jar", resolved.jar_id)),
            sha1: art.sha1.clone(),
            size: art.size,
        });
    }
    for lib in crate::meta::classpath_libraries(resolved, env) {
        let Some(art) = crate::meta::artifact_of(lib) else { continue };
        if art.url.trim().is_empty() {
            continue;
        }
        let Some(rel) = art.path.clone().or_else(|| crate::meta::library_path(&lib.name)) else {
            continue;
        };
        items.push(DownloadItem {
            url: art.url.clone(),
            target: store.libraries_dir().join(rel),
            sha1: art.sha1.clone(),
            size: art.size,
        });
    }
    let natives = crate::meta::native_artifacts(resolved, env);
    for (_, art, _) in &natives {
        if art.url.trim().is_empty() {
            continue;
        }
        if let Some(rel) = art.path.clone() {
            items.push(DownloadItem {
                url: art.url.clone(),
                target: store.libraries_dir().join(rel),
                sha1: art.sha1.clone(),
                size: art.size,
            });
        }
    }
    if let Some(index) = &resolved.asset_index {
        if let Some(url) = &index.url {
            items.push(DownloadItem {
                url: url.clone(),
                target: store
                    .assets_dir()
                    .join("indexes")
                    .join(format!("{}.json", index.id)),
                sha1: index.sha1.clone(),
                size: index.size,
            });
            let index_json = fetch_asset_index(url, mirror).await?;
            for obj in index_json.objects.values() {
                let prefix = &obj.hash[0..2];
                items.push(DownloadItem {
                    url: format!("{}/{}/{}", crate::meta::ASSET_BASE, prefix, obj.hash),
                    target: store.assets_dir().join("objects").join(prefix).join(&obj.hash),
                    sha1: Some(obj.hash.clone()),
                    size: Some(obj.size),
                });
            }
        }
    }
    let native_list: Vec<(Option<String>, Vec<String>)> = natives
        .into_iter()
        .map(|(_, art, excludes)| (art.path.clone(), excludes))
        .collect();
    Ok((items, native_list))
}

async fn fetch_asset_index(url: &str, mirror: bool) -> Result<crate::meta::AssetIndex, String> {
    let client = crate::shared_http_client().map_err(|e| e.to_string())?;
    let urls: Vec<String> = if mirror {
        vec![pomelo_downloader::mirror_url(url), url.to_string()]
    } else {
        vec![url.to_string()]
    };
    let mut last_err = String::from("资产索引获取失败");
    for (idx, u) in urls.iter().enumerate() {
        let mut req = client.get(u);
        if mirror && idx == 0 {
            req = req.timeout(Duration::from_secs(10));
        }
        match req.send().await {
            Ok(resp) => match resp.json::<crate::meta::AssetIndex>().await {
                Ok(v) => return Ok(v),
                Err(e) => last_err = e.to_string(),
            },
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(last_err)
}

pub async fn install_chain(
    sink: &Arc<dyn ProgressSink>,
    store: &InstanceStore,
    inst: &Instance,
    mirror: bool,
    concurrency: usize,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
) -> Result<(), String> {
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    let manifest_url = if mirror {
        crate::meta::BMCLAPI_MANIFEST
    } else {
        crate::meta::OFFICIAL_MANIFEST
    };
    let lid = launch_id(inst);
    let tid = task_id.map(str::to_string);
    sink.emit_install(InstallProgressEvent {
        task_id: tid.clone(),
        phase: "resolve".into(),
        current: 0,
        total: 0,
        bytes: 0,
        message: format!("解析版本 {lid}"),
    });
    let chain = crate::meta::load_version_chain(&store.versions_dir(), &lid, manifest_url)
        .await
        .map_err(|e| e.to_string())?;
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    let resolved = crate::meta::resolve_chain(&chain).map_err(|e| e.to_string())?;
    let env = crate::meta::Env::current();
    let (items, natives) = collect_chain_download_items(store, &resolved, &env, mirror).await?;

    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    let total = items.len();
    sink.emit_install(InstallProgressEvent {
        task_id: tid.clone(),
        phase: "download".into(),
        current: 0,
        total,
        bytes: 0,
        message: format!("下载 {total} 个文件"),
    });
    let sink_cb = Arc::clone(sink);
    let last_emit = Arc::new(Mutex::new(Instant::now() - Duration::from_secs(1)));
    let tid_cb = tid.clone();
    let summary = Downloader::new(mirror, concurrency.clamp(1, 64))
        .download_all_controlled_with_progress(items, ctrl, move |cur, total, bytes| {
            let should_emit = cur == total
                || last_emit
                    .lock()
                    .map(|mut t| {
                        if t.elapsed() >= Duration::from_millis(120) {
                            *t = Instant::now();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
            if should_emit {
                sink_cb.emit_install(InstallProgressEvent {
                    task_id: tid_cb.clone(),
                    phase: "download".into(),
                    current: cur,
                    total,
                    bytes,
                    message: format!("下载中 {cur}/{total} · {} MB", bytes / 1_048_576),
                });
            }
        })
        .await
        .map_err(|e| e.to_string())?;

    for (rel_opt, excludes) in natives {
        if let Some(rel) = rel_opt {
            let jar = store.libraries_dir().join(rel);
            let _ = extract_natives(&jar, &store.natives_dir(&resolved.id), &excludes);
        }
    }

    let mut done = store.load(&inst.id).map_err(|e| e.to_string())?;
    done.installed = is_installed(store, &done);
    store.save(&done).map_err(|e| e.to_string())?;
    sink.emit_install(InstallProgressEvent {
        task_id: tid,
        phase: "done".into(),
        current: summary.downloaded + summary.skipped,
        total: summary.total,
        bytes: 0,
        message: format!(
            "完成：新增 {}，跳过 {}，失败 {}",
            summary.downloaded, summary.skipped, summary.failed
        ),
    });
    if summary.failed > 0 {
        return Err(format!("{} 个文件下载失败，可重试", summary.failed));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn install_with_loader(
    sink: &Arc<dyn ProgressSink>,
    launcher_root: &Path,
    store: &InstanceStore,
    id: &str,
    mirror: bool,
    concurrency: usize,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    installer_active: &Arc<AtomicUsize>,
) -> Result<(), String> {
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    let mut inst = store.load(id).map_err(|e| e.to_string())?;
    let json_missing = match inst
        .launch_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => true,
        Some(lv) => !store.versions_dir().join(lv).join(format!("{lv}.json")).is_file(),
    };
    if json_missing {
        if inst.loader == "forge" || inst.loader == "neoforge" {
            run_official_installer(
                sink,
                launcher_root,
                store,
                &inst,
                mirror,
                concurrency,
                task_id,
                ctrl,
                installer_active,
            )
            .await?;
        } else {
            return Box::pin(materialize_loader(
                sink,
                launcher_root,
                store,
                &mut inst,
                mirror,
                concurrency,
                task_id,
                ctrl,
                installer_active,
            ))
            .await;
        }
    }
    let inst = store.load(id).map_err(|e| e.to_string())?;
    install_chain(sink, store, &inst, mirror, concurrency, task_id, ctrl).await
}
