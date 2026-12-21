//! Forge / NeoForge 官方安装器编排（UI 无关）。

use super::installer_proc::execute_installer_process;
use super::load_vanilla_json_for;
use crate::instance::{Instance, InstanceStore};
use crate::java::scan_java_with_root;
use crate::progress::{InstallProgressEvent, ProgressSink};
use pomelo_downloader::{DlError, DownloadControl, DownloadItem, Downloader};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct InstallerActiveGuard {
    counter: Arc<AtomicUsize>,
}

impl Drop for InstallerActiveGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::SeqCst);
    }
}

fn enter_official_installer(counter: &Arc<AtomicUsize>) -> InstallerActiveGuard {
    counter.fetch_add(1, Ordering::SeqCst);
    InstallerActiveGuard {
        counter: Arc::clone(counter),
    }
}

async fn resolve_loader_version(store: &InstanceStore, inst: &mut Instance) -> Result<String, String> {
    if let Some(v) = inst.loader_version.clone().filter(|s| !s.trim().is_empty()) {
        return Ok(v);
    }
    let list = crate::loaders::list_for(&inst.loader, &inst.mc_version)
        .await
        .map_err(|e| e.to_string())?;
    let chosen = crate::loaders::choose_loader(&list, None).map_err(|e| e.to_string())?;
    inst.loader_version = Some(chosen.clone());
    let _ = store.save(inst);
    Ok(chosen)
}

async fn download_installer_jar(
    sink: &Arc<dyn ProgressSink>,
    tid: &Option<String>,
    loader: &str,
    loader_version: &str,
    urls: &[String],
    jar_path: &Path,
    ctrl: &DownloadControl,
) -> Result<(), String> {
    sink.emit_install(InstallProgressEvent {
        task_id: tid.clone(),
        phase: "download".into(),
        current: 0,
        total: 1,
        bytes: 0,
        message: format!("下载 {loader} {loader_version} 安装器"),
    });
    let mut last_err = String::from("安装器下载失败");
    for url in urls {
        let item = DownloadItem {
            url: url.clone(),
            target: jar_path.to_path_buf(),
            sha1: None,
            size: None,
        };
        let sink_dl = Arc::clone(sink);
        let tid_dl = tid.clone();
        let dl_msg = format!("下载 {loader} {loader_version} 安装器");
        match Downloader::new(false, 1)
            .download_all_controlled_with_progress(vec![item], ctrl, move |done, total, bytes| {
                sink_dl.emit_install(InstallProgressEvent {
                    task_id: tid_dl.clone(),
                    phase: "download".into(),
                    current: done,
                    total: total.max(1),
                    bytes,
                    message: dl_msg.clone(),
                });
            })
            .await
        {
            Ok(sum) if sum.failed == 0 => return Ok(()),
            Ok(_) => last_err = "安装器下载失败".into(),
            Err(DlError::Cancelled) => {
                let _ = std::fs::remove_file(jar_path);
                return Err(DlError::Cancelled.to_string());
            }
            Err(e) => last_err = e.to_string(),
        }
    }
    let _ = std::fs::remove_file(jar_path);
    Err(last_err)
}

#[allow(clippy::too_many_arguments)]
async fn predownload_installer_libraries(
    sink: &Arc<dyn ProgressSink>,
    tid: &Option<String>,
    store: &InstanceStore,
    inst: &Instance,
    vanilla_json: &crate::meta::VersionJson,
    vanilla_dir: &Path,
    jar_path: &Path,
    mirror: bool,
    concurrency: usize,
    ctrl: &DownloadControl,
) -> Result<(), String> {
    let mut pre_items: Vec<DownloadItem> = Vec::new();
    if let Some(art) = vanilla_json.downloads.as_ref().and_then(|d| d.client.as_ref()) {
        pre_items.push(DownloadItem {
            url: art.url.clone(),
            target: vanilla_dir.join(format!("{}.jar", inst.mc_version)),
            sha1: art.sha1.clone(),
            size: art.size,
        });
    }
    if let Ok(libs) = crate::loaders::extract_installer_libraries(jar_path) {
        for lib in libs {
            let Some(art) = crate::meta::artifact_of(&lib) else { continue };
            if art.url.trim().is_empty() {
                continue;
            }
            let Some(rel) = art.path.clone().or_else(|| crate::meta::library_path(&lib.name)) else {
                continue;
            };
            pre_items.push(DownloadItem {
                url: art.url,
                target: store.libraries_dir().join(rel),
                sha1: art.sha1,
                size: art.size,
            });
        }
    }
    if pre_items.is_empty() {
        return Ok(());
    }
    let pre_total = pre_items.len();
    let sink_pre = Arc::clone(sink);
    let tid_pre = tid.clone();
    let loader_label = inst.loader.clone();
    sink.emit_install(InstallProgressEvent {
        task_id: tid.clone(),
        phase: "download".into(),
        current: 0,
        total: pre_total,
        bytes: 0,
        message: format!("预下载 {loader_label} 依赖库 (0/{pre_total})"),
    });
    if let Err(DlError::Cancelled) = Downloader::new(mirror, concurrency)
        .download_all_controlled_with_progress(pre_items, ctrl, move |done, total, bytes| {
            sink_pre.emit_install(InstallProgressEvent {
                task_id: tid_pre.clone(),
                phase: "download".into(),
                current: done,
                total: total.max(1),
                bytes,
                message: format!("预下载 {loader_label} 依赖库 ({done}/{total})"),
            });
        })
        .await
    {
        return Err(DlError::Cancelled.to_string());
    }
    Ok(())
}

async fn resolve_installer_java(launcher_root: &Path, mc_version: &str) -> Result<PathBuf, String> {
    let runtimes = scan_java_with_root(launcher_root);
    let required = crate::java::required_java_major(mc_version);
    match crate::java::select_java_major(&runtimes, required)
        .or_else(|_| crate::java::select_java(&runtimes, mc_version))
    {
        Ok(j) => Ok(j.path.clone()),
        Err(_) => {
            let comp = crate::runtime::component_for(required);
            crate::runtime::ensure_runtime(launcher_root, comp, required)
                .await
                .map_err(|e| e.to_string())
        }
    }
}

fn find_installed_version_id(
    versions: &Path,
    loader: &str,
    mc_version: &str,
    loader_version: &str,
    existing_versions: &HashSet<String>,
) -> Option<String> {
    let direct = crate::loaders::installed_version_ids(loader, mc_version, loader_version)
        .into_iter()
        .find(|id| versions.join(id).join(format!("{id}.json")).is_file());
    if direct.is_some() {
        return direct;
    }
    std::fs::read_dir(versions)
        .ok()?
        .flatten()
        .find_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            let has_json = entry.path().join(format!("{name}.json")).is_file();
            if has_json && (!existing_versions.contains(&name) || name.contains(loader_version)) {
                Some(name)
            } else {
                None
            }
        })
}

#[allow(clippy::too_many_arguments)]
pub async fn run_official_installer(
    sink: &Arc<dyn ProgressSink>,
    launcher_root: &Path,
    store: &InstanceStore,
    inst: &Instance,
    mirror: bool,
    concurrency: usize,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    installer_active: &Arc<AtomicUsize>,
) -> Result<(), String> {
    let _active_guard = enter_official_installer(installer_active);
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    let tid = task_id.map(str::to_string);
    let mut inst = inst.clone();
    let loader_version = resolve_loader_version(store, &mut inst).await?;
    let urls = crate::loaders::installer_urls(&inst.loader, &inst.mc_version, &loader_version);
    if urls.is_empty() {
        return Err("这个加载器没有官方安装器".into());
    }
    let jar_path = store
        .instance_dir(&inst.id)
        .join(format!("{}-{}-installer.jar", inst.loader, loader_version));
    download_installer_jar(sink, &tid, &inst.loader, &loader_version, &urls, &jar_path, ctrl).await?;
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;

    let versions = store.versions_dir();
    let existing_versions: HashSet<String> = std::fs::read_dir(&versions)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();

    let remove_dir_retry = |dir: PathBuf| {
        if !dir.exists() {
            return;
        }
        for attempt in 0..4 {
            if std::fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
                return;
            }
            if attempt < 3 {
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
        }
    };

    let cleanup_temp = |found_id: Option<&str>| {
        let _ = std::fs::remove_file(&jar_path);
        let _ = std::fs::remove_file(
            store
                .shared_dir()
                .join(format!("{}-{}-installer.jar.log", inst.loader, loader_version)),
        );
        let mut candidates =
            crate::loaders::installed_version_ids(&inst.loader, &inst.mc_version, &loader_version);
        if let Some(fid) = found_id {
            if !candidates.iter().any(|c| c == fid) {
                candidates.push(fid.to_string());
            }
        }
        if !candidates.iter().any(|c| c == &inst.mc_version) {
            candidates.push(inst.mc_version.clone());
        }
        if let Ok(entries) = std::fs::read_dir(&versions) {
            for entry in entries.flatten() {
                if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                if name != inst.id
                    && !existing_versions.contains(&name)
                    && !entry.path().join("pomelo.json").is_file()
                    && !candidates.iter().any(|c| c == &name)
                {
                    candidates.push(name);
                }
            }
        }
        for vid in candidates {
            if vid == inst.id || existing_versions.contains(&vid) {
                continue;
            }
            remove_dir_retry(versions.join(&vid));
        }
    };

    let vanilla_json = match load_vanilla_json_for(store, &inst.mc_version, mirror).await {
        Ok(vj) => vj,
        Err(e) => {
            cleanup_temp(None);
            return Err(e);
        }
    };
    let vanilla_dir = versions.join(&inst.mc_version);
    let vanilla_json_path = vanilla_dir.join(format!("{}.json", inst.mc_version));
    if !vanilla_json_path.is_file() {
        let _ = std::fs::create_dir_all(&vanilla_dir);
        if let Ok(bytes) = serde_json::to_vec_pretty(&vanilla_json) {
            let _ = std::fs::write(&vanilla_json_path, bytes);
        }
    }

    if let Err(e) = predownload_installer_libraries(
        sink,
        &tid,
        store,
        &inst,
        &vanilla_json,
        &vanilla_dir,
        &jar_path,
        mirror,
        concurrency,
        ctrl,
    )
    .await
    {
        cleanup_temp(None);
        return Err(e);
    }
    if ctrl.is_cancelled() {
        cleanup_temp(None);
        return Err(DlError::Cancelled.to_string());
    }
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;

    sink.emit_install(InstallProgressEvent {
        task_id: tid.clone(),
        phase: "download".into(),
        current: 0,
        total: 1,
        bytes: 0,
        message: "检查并准备 Java 运行时...".into(),
    });
    let java_path = match resolve_installer_java(launcher_root, &inst.mc_version).await {
        Ok(p) => p,
        Err(e) => {
            cleanup_temp(None);
            return Err(e);
        }
    };
    let game_dir = store.shared_dir();
    std::fs::create_dir_all(&game_dir).map_err(|e| e.to_string())?;
    let profiles_file = game_dir.join("launcher_profiles.json");
    if !profiles_file.is_file() {
        let _ = std::fs::write(&profiles_file, r#"{"profiles":{}}"#);
    }

    let (success, tail) = match execute_installer_process(
        sink,
        &tid,
        java_path,
        jar_path.clone(),
        game_dir,
        inst.loader.clone(),
        mirror && inst.loader == "forge",
        ctrl,
    )
    .await
    {
        Ok(pair) => pair,
        Err(e) => {
            cleanup_temp(None);
            return Err(e);
        }
    };
    if !success {
        cleanup_temp(None);
        return Err(format!("官方安装器退出失败：{tail}"));
    }

    let version_id = match find_installed_version_id(
        &versions,
        &inst.loader,
        &inst.mc_version,
        &loader_version,
        &existing_versions,
    ) {
        Some(v) => v,
        None => {
            cleanup_temp(None);
            return Err("安装器已结束，但没有找到版本 JSON".to_string());
        }
    };
    let forge_json_path = versions.join(&version_id).join(format!("{version_id}.json"));
    let forge_json: crate::meta::VersionJson = match std::fs::read_to_string(&forge_json_path)
        .map_err(|e| e.to_string())
        .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
    {
        Ok(v) => v,
        Err(e) => {
            cleanup_temp(Some(&version_id));
            return Err(e);
        }
    };
    let standalone = match crate::meta::merge_chain_to_standalone(
        &inst.id,
        &inst.mc_version,
        &inst.loader,
        Some(&loader_version),
        &[forge_json, vanilla_json],
    )
    .map_err(|e| e.to_string())
    {
        Ok(v) => v,
        Err(e) => {
            cleanup_temp(Some(&version_id));
            return Err(e);
        }
    };
    let inst_ver_dir = versions.join(&inst.id);
    std::fs::create_dir_all(&inst_ver_dir).map_err(|e| e.to_string())?;
    std::fs::write(
        inst_ver_dir.join(format!("{}.json", inst.id)),
        serde_json::to_vec_pretty(&standalone).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let dst_jar = inst_ver_dir.join(format!("{}.jar", inst.id));
    if version_id != inst.id && !dst_jar.is_file() {
        let src_jar = versions.join(&version_id).join(format!("{version_id}.jar"));
        if src_jar.is_file() {
            let _ = std::fs::copy(&src_jar, &dst_jar);
        }
    }
    if inst.mc_version != inst.id && !dst_jar.is_file() {
        let vanilla_jar = vanilla_dir.join(format!("{}.jar", inst.mc_version));
        if vanilla_jar.is_file() {
            let _ = std::fs::copy(&vanilla_jar, &dst_jar);
        }
    }
    cleanup_temp(Some(&version_id));
    let mut saved = store.load(&inst.id).map_err(|e| e.to_string())?;
    saved.launch_version = Some(inst.id.clone());
    saved.loader_version = Some(loader_version);
    store.save(&saved).map_err(|e| e.to_string())?;
    Ok(())
}
