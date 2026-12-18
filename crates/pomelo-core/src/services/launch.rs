//! 分阶段游戏启动流水线（预检 → 版本链 → Java 匹配 → 文件修复与原生库 → 参数构造 → 退出诊断）。
//!
//! 完全脱离 Tauri / UI 框架，通过 `LaunchSink` 汇报阶段进度。

use crate::auth::OfflineAccount;
use crate::config::AppConfig;
use crate::crash::Diagnosis;
use crate::instance::{launch_id, Instance, InstanceStore};
use crate::java::scan_java_with_root;
use crate::launch::{LaunchPaths, SessionKind};
use crate::meta::{Artifact, Env, ResolvedVersion};
use crate::progress::{LaunchProgressEvent, LaunchSink};
use pomelo_downloader::{extract_natives, DownloadItem, Downloader};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize)]
pub struct PreflightReport {
    pub ok: bool,
    pub missing_deps: Vec<crate::content::MissingModDep>,
    pub warnings: Vec<String>,
}

pub async fn preflight_check_instance(
    store: &InstanceStore,
    cfg: &AppConfig,
    id: &str,
) -> Result<PreflightReport, String> {
    let inst = store.load(id).map_err(|e| e.to_string())?;
    let game_dir = store.game_dir_with_config(&inst, cfg);
    let mods_count = crate::content::count_mods(&game_dir);
    let sys_mem = crate::config::query_system_memory();
    let (_resolved, eff_mem_mb, _auto) =
        crate::config::resolve_effective_instance(cfg, &inst, &sys_mem, mods_count);

    let loader_name = inst.loader.clone();
    let missing_deps = tokio::task::spawn_blocking(move || {
        crate::content::check_missing_mod_deps(&game_dir, &loader_name)
    })
    .await
    .map_err(|e| e.to_string())?;

    let mut warnings = Vec::new();
    let total_mb = sys_mem.total_mb as u64;
    if total_mb > 0 && eff_mem_mb as u64 > (total_mb * 85 / 100) {
        warnings.push(format!(
            "当前分配内存（{} MiB）超过本机物理内存（{} MiB）的 85%，可能导致系统卡顿或内存不足。",
            eff_mem_mb, total_mb
        ));
    }

    Ok(PreflightReport {
        ok: missing_deps.is_empty() && warnings.is_empty(),
        missing_deps,
        warnings,
    })
}

pub struct PreparedLaunch {
    pub inst: Instance,
    pub eff_inst: Instance,
    pub uses_global: bool,
    pub effective_mem: u32,
    pub resolved: ResolvedVersion,
    pub env: Env,
    pub java_path: PathBuf,
    pub paths: LaunchPaths,
    pub natives: Vec<(Option<String>, Vec<String>)>,
}

fn check_cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::SeqCst) {
        Err("已取消启动".into())
    } else {
        Ok(())
    }
}

/// 阶段 1–3：加载实例与有效配置 → 解析版本链 → 匹配并校验 Java 运行时。
#[allow(clippy::too_many_arguments)]
pub async fn prepare_launch_context(
    sink: &Arc<dyn LaunchSink>,
    store: &InstanceStore,
    data_root: &Path,
    cfg: &AppConfig,
    id: &str,
    fallback_memory: u32,
    preflight: bool,
    cancel: &AtomicBool,
) -> Result<PreparedLaunch, String> {
    sink.emit_progress(LaunchProgressEvent::step(
        id,
        1,
        10,
        "preflight",
        "正在检查实例配置与内存环境…",
    ));
    let inst = store.load(id).map_err(|e| e.to_string())?;
    let _ = store.ensure_layout_with_config(&inst, cfg);
    let sys_mem = crate::config::query_system_memory();
    let mods_count = crate::content::count_mods(&store.game_dir_with_config(&inst, cfg));
    let (eff_inst, eff_memory, uses_global) =
        crate::config::resolve_effective_instance(cfg, &inst, &sys_mem, mods_count);
    if inst.loader != "vanilla" {
        let lv = inst
            .launch_version
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                format!(
                    "{} 加载器尚未安装完成，请先在实例页点击「安装」或「修复」",
                    inst.loader
                )
            })?;
        if !store.versions_dir().join(lv).join(format!("{lv}.json")).is_file() {
            return Err(format!("缺少加载器版本 JSON（{lv}.json），请点击「修复」补齐加载器"));
        }
    }
    check_cancelled(cancel)?;

    sink.emit_progress(LaunchProgressEvent::step(
        id,
        2,
        24,
        "version",
        "正在解析版本继承链与加载器清单…",
    ));
    let manifest_url = if cfg.source != "official" {
        crate::meta::BMCLAPI_MANIFEST
    } else {
        crate::meta::OFFICIAL_MANIFEST
    };
    let chain = crate::meta::load_version_chain(&store.versions_dir(), &launch_id(&inst), manifest_url)
        .await
        .map_err(|e| e.to_string())?;
    let resolved = crate::meta::resolve_chain(&chain).map_err(|e| e.to_string())?;
    let env = Env::current();
    check_cancelled(cancel)?;

    sink.emit_progress(LaunchProgressEvent::step(
        id,
        3,
        42,
        "java",
        "正在匹配并校验 Java 运行时…",
    ));
    let (java_path, required) = select_java_for_launch(data_root, &inst, &eff_inst, &resolved).await?;
    check_cancelled(cancel)?;

    let effective_mem = if eff_memory >= 512 { eff_memory } else { fallback_memory };
    if preflight {
        validate_preflight(data_root, &java_path, required, effective_mem)?;
    }

    let own_jar = store
        .versions_dir()
        .join(&resolved.id)
        .join(format!("{}.jar", resolved.id));
    let root_jar = store
        .versions_dir()
        .join(&resolved.jar_id)
        .join(format!("{}.jar", resolved.jar_id));
    let client_jar = if own_jar.is_file() { own_jar } else { root_jar };
    let paths = LaunchPaths {
        game_dir: store.game_dir_for(&inst.id, cfg),
        libraries_dir: store.libraries_dir(),
        assets_dir: store.assets_dir(),
        natives_dir: store.natives_dir(&resolved.id),
        client_jar,
    };
    let natives = crate::meta::native_artifacts(&resolved, &env)
        .into_iter()
        .map(|(_, art, excludes)| (art.path.clone(), excludes))
        .collect();

    Ok(PreparedLaunch {
        inst,
        eff_inst,
        uses_global,
        effective_mem,
        resolved,
        env,
        java_path,
        paths,
        natives,
    })
}

async fn select_java_for_launch(
    data_root: &Path,
    inst: &Instance,
    eff_inst: &Instance,
    resolved: &ResolvedVersion,
) -> Result<(PathBuf, u32), String> {
    let required = resolved
        .java_version
        .as_ref()
        .map(|j| j.major_version)
        .unwrap_or_else(|| crate::java::required_java_major(&inst.mc_version));
    let component = resolved
        .java_version
        .as_ref()
        .and_then(|j| j.component.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| crate::runtime::component_for(required).to_string());
    let java_path = match &eff_inst.java_path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => {
            let runtimes = scan_java_with_root(data_root);
            match crate::java::select_java_major(&runtimes, required) {
                Ok(rt) if rt.major >= required => rt.path.clone(),
                _ => crate::runtime::ensure_runtime(data_root, &component, required)
                    .await
                    .map_err(|e| e.to_string())?,
            }
        }
    };
    Ok((java_path, required))
}

fn validate_preflight(
    data_root: &Path,
    java_path: &Path,
    required: u32,
    effective_mem: u32,
) -> Result<(), String> {
    if effective_mem < 512 {
        return Err("内存低于 512MB，请在设置里调高后再启动".into());
    }
    let seen = scan_java_with_root(data_root)
        .into_iter()
        .find(|j| j.path == java_path)
        .or_else(|| crate::java::probe_java(java_path));
    if let Some(rt) = seen {
        if rt.major < required {
            return Err(format!("这个版本需要 Java {required}，当前是 Java {}", rt.major));
        }
    }
    Ok(())
}

fn check_jar_ok(p: &Path) -> bool {
    if !p.is_file() {
        return false;
    }
    if p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("jar"))
    {
        return pomelo_downloader::is_valid_zip_archive(p);
    }
    std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false)
}

fn collect_missing_launch_items(
    store: &InstanceStore,
    prepared: &PreparedLaunch,
) -> Result<(Vec<DownloadItem>, Vec<String>), String> {
    let mut repair_items: Vec<DownloadItem> = Vec::new();
    let mut broken_labels: Vec<String> = Vec::new();
    let client_ok = prepared.paths.client_jar.is_file()
        && pomelo_downloader::is_valid_zip_archive(&prepared.paths.client_jar);
    if !client_ok {
        if let Some(art) = prepared.resolved.downloads.as_ref().and_then(|d| d.client.as_ref()) {
            let target = store
                .versions_dir()
                .join(&prepared.resolved.jar_id)
                .join(format!("{}.jar", prepared.resolved.jar_id));
            let _ = std::fs::remove_file(&target);
            broken_labels.push(format!("{}.jar", prepared.resolved.jar_id));
            repair_items.push(DownloadItem {
                url: art.url.clone(),
                target,
                sha1: art.sha1.clone(),
                size: art.size,
            });
        } else {
            return Err(format!(
                "客户端核心文件不存在或已损坏，请先安装或修复 {}",
                prepared.inst.mc_version
            ));
        }
    }
    for lib in crate::meta::classpath_libraries(&prepared.resolved, &prepared.env) {
        let art = crate::meta::artifact_of(lib);
        let rel = art
            .as_ref()
            .and_then(|a| a.path.clone())
            .or_else(|| crate::meta::library_path(&lib.name));
        let Some(rel) = rel else { continue };
        let target = store.libraries_dir().join(&rel);
        if !check_jar_ok(&target) {
            let _ = std::fs::remove_file(&target);
            if let Some(a) = art.filter(|a| !a.url.trim().is_empty()) {
                broken_labels.push(rel.clone());
                repair_items.push(DownloadItem {
                    url: a.url.clone(),
                    target,
                    sha1: a.sha1.clone(),
                    size: a.size,
                });
            } else {
                return Err(format!("依赖库缺失或损坏（{rel}），请点击实例设置「修复」"));
            }
        }
    }
    for (_, art, _) in crate::meta::native_artifacts(&prepared.resolved, &prepared.env) {
        let Some(rel) = art.path.as_ref() else { continue };
        let target = store.libraries_dir().join(rel);
        if !check_jar_ok(&target) && !art.url.trim().is_empty() {
            let _ = std::fs::remove_file(&target);
            broken_labels.push(rel.clone());
            repair_items.push(DownloadItem {
                url: art.url.clone(),
                target,
                sha1: art.sha1.clone(),
                size: art.size,
            });
        }
    }
    Ok((repair_items, broken_labels))
}

/// 阶段 4：校验并自动修复缺失/损坏的客户端、依赖库与原生库，随后解压 natives。
pub async fn ensure_launch_files_and_natives(
    sink: &Arc<dyn LaunchSink>,
    store: &InstanceStore,
    cfg: &AppConfig,
    prepared: &PreparedLaunch,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let id = &prepared.inst.id;
    sink.emit_progress(LaunchProgressEvent::step(
        id,
        4,
        58,
        "files",
        "正在校验依赖库与原生库完整性…",
    ));
    let (repair_items, broken_labels) = collect_missing_launch_items(store, prepared)?;
    if !repair_items.is_empty() {
        let sample = broken_labels
            .iter()
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
            .join("、");
        sink.emit_progress(LaunchProgressEvent::step(
            id,
            4,
            66,
            "files",
            format!(
                "检测到 {} 个缺失或损坏的依赖文件（{}），正在自动补全…",
                repair_items.len(),
                sample
            ),
        ));
        let sink_rep = Arc::clone(sink);
        let id_rep = id.clone();
        let summary = Downloader::new(cfg.source != "official", cfg.concurrency.clamp(1, 16))
            .download_all_with_progress(repair_items, move |cur, total, _| {
                let pct = 66 + ((cur * 10) / total.max(1)) as u8;
                sink_rep.emit_progress(LaunchProgressEvent::step(
                    &id_rep,
                    4,
                    pct.min(76),
                    "files",
                    format!("正在自动修复依赖库 ({cur}/{total})…"),
                ));
            })
            .await
            .map_err(|e| format!("缺失或损坏的依赖文件（{sample}）自动修复失败：{e}"))?;
        if summary.failed > 0 {
            return Err(format!(
                "有 {} 个依赖文件（如 {}）自动修复失败，请检查网络后点击「修复并重试」",
                summary.failed, sample
            ));
        }
    }
    check_cancelled(cancel)?;

    sink.emit_progress(LaunchProgressEvent::step(
        id,
        4,
        76,
        "files",
        "正在解压原生库 (natives)…",
    ));
    for (rel_opt, excludes) in &prepared.natives {
        if let Some(rel) = rel_opt {
            let _ = extract_natives(
                &store.libraries_dir().join(rel),
                &prepared.paths.natives_dir,
                excludes,
            );
        }
    }
    check_cancelled(cancel)
}

/// 阶段 5：构造 JVM / 游戏参数，并按需注入外置登录 `authlib-injector`。
pub async fn build_launch_command_args(
    sink: &Arc<dyn LaunchSink>,
    data_root: &Path,
    prepared: &PreparedLaunch,
    account: &OfflineAccount,
    session: SessionKind,
    yggdrasil_api: Option<&str>,
    server_override: Option<&str>,
) -> Result<Vec<String>, String> {
    let mut args = crate::launch::build_arguments_with_server(
        &prepared.resolved,
        &prepared.paths,
        &prepared.eff_inst,
        account,
        prepared.effective_mem,
        session,
        &prepared.env,
        server_override,
    )
    .map_err(|e| e.to_string())?;

    if let Some(api) = yggdrasil_api.map(str::trim).filter(|s| !s.is_empty()) {
        sink.emit_progress(LaunchProgressEvent::step(
            &prepared.inst.id,
            5,
            90,
            "auth",
            "正在准备外置登录 authlib-injector 组件…",
        ));
        let agent = crate::yggdrasil::ensure_agent(data_root)
            .await
            .map_err(|e| e.to_string())?;
        let agent_path = agent.display().to_string().replace('\\', "/");
        let api = api.trim_end_matches('/');
        args.insert(0, format!("-javaagent:{agent_path}={api}"));
        args.insert(1, "-Dauthlibinjector.side=client".into());
        if let Some(prefetched) = crate::yggdrasil::prefetch_config(api).await {
            args.insert(2, prefetched);
        }
    }
    Ok(args)
}

/// 游戏退出后更新游玩时长，并在非零退出时执行崩溃诊断。
pub fn finalize_game_exit(
    launcher_root: &Path,
    data_root: &Path,
    instance_id: &str,
    code: i32,
    elapsed_secs: u64,
) -> Option<Diagnosis> {
    let active_store = crate::folders::active_store(launcher_root);
    if let Ok(mut saved_inst) = active_store.load(instance_id) {
        saved_inst.play_time_secs = saved_inst.play_time_secs.saturating_add(elapsed_secs);
        let _ = active_store.save(&saved_inst);
    }
    if code == 0 {
        return None;
    }
    let watch_cfg = crate::config::load_config(data_root);
    let gdir = active_store.game_dir_for(instance_id, &watch_cfg);
    let cap = gdir.join("logs").join("launcher.log");
    let text = std::fs::read_to_string(&cap)
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::fs::read_to_string(active_store.log_path_for(instance_id, &watch_cfg)).ok())
        .unwrap_or_default();
    let mods = crate::content::list_mods(&gdir);
    Some(crate::crash::diagnose(&text, &mods, Some(data_root)))
}
