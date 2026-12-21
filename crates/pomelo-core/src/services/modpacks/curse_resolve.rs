//! CurseForge 整合包清单批量解析、Modrinth SHA-1 跨平台补齐与受限文件清单生成。

use super::validate_safe_file;
use crate::progress::{InstallProgressEvent, ProgressSink};
use pomelo_downloader::{DownloadControl, DownloadItem};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub(crate) struct RestrictedCurseFile {
    pub project_id: i64,
    pub file_id: i64,
    pub file_name: String,
    pub subdir: String,
}

pub(crate) struct ResolvedCursePack {
    pub items: Vec<DownloadItem>,
    pub managed: Vec<String>,
    pub restricted: Vec<RestrictedCurseFile>,
}

/// 批量解析 CurseForge 整合包文件列表：
/// 1. 优先 `POST /v1/mods/files` 批量获取官方 `downloadUrl` 与 SHA-1；
/// 2. 仅对批量结果中**缺失**的文件回退单查（不再对已知 `downloadUrl: null` 的受限文件猛打 `/download-url` 触发 403）；
/// 3. 对作者禁用第三方直链的文件，先按 SHA-1 批量去 Modrinth 匹配官方源自动补齐；
/// 4. 仍无法直链的极少数文件记入 `restricted`，不中断/删除整个整合包。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn resolve_curse_pack_files(
    sink: &Arc<dyn ProgressSink>,
    task_id: Option<&str>,
    files: &[crate::packs::CurseFileRef],
    api_key: &str,
    game: &Path,
    ctrl: &DownloadControl,
    emit_progress: bool,
) -> Result<ResolvedCursePack, String> {
    let total = files.len();
    if total == 0 {
        return Ok(ResolvedCursePack {
            items: Vec::new(),
            managed: Vec::new(),
            restricted: Vec::new(),
        });
    }
    let tid = task_id.map(str::to_string);
    let emit = |resolved: usize, msg: String| {
        if emit_progress {
            sink.emit_install(InstallProgressEvent {
                task_id: tid.clone(),
                phase: "resolve".into(),
                current: resolved,
                total,
                bytes: 0,
                message: msg,
            });
        }
    };
    ctrl.wait_if_paused().await.map_err(|e| e.to_string())?;
    emit(0, format!("解析整合包清单 0/{total}"));

    let file_ids: Vec<i64> = files.iter().map(|f| f.file_id).collect();
    let mut batch_map = match crate::curseforge::batch_resolve_files(api_key, &file_ids).await {
        Ok(map) => map,
        Err(crate::error::PomeloError::Auth(msg)) => return Err(msg),
        Err(e) => {
            tracing::warn!("CurseForge 批量解析文件清单失败，回退逐项查询：{e}");
            HashMap::new()
        }
    };

    let mut ready: Vec<(crate::packs::CurseFileRef, String, crate::curseforge::CurseFile)> =
        Vec::with_capacity(total);
    let mut no_url: Vec<(crate::packs::CurseFileRef, crate::curseforge::CurseFile)> = Vec::new();
    let mut missing: Vec<crate::packs::CurseFileRef> = Vec::new();
    for file in files {
        match batch_map.remove(&file.file_id) {
            Some((Some(url), meta)) => ready.push((file.clone(), url, meta)),
            Some((None, meta)) => no_url.push((file.clone(), meta)),
            None => missing.push(file.clone()),
        }
    }
    emit(ready.len(), format!("解析整合包清单 {}/{total}", ready.len()));

    if !no_url.is_empty() {
        emit(
            ready.len(),
            format!("正在从 Modrinth 匹配 {} 个受限模组...", no_url.len()),
        );
        let hashes: Vec<String> = no_url
            .iter()
            .filter_map(|(_, m)| m.sha1.clone().filter(|s| !s.is_empty()))
            .collect();
        let mr_map = match crate::modrinth::lookup_hashes(&hashes).await {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!("Modrinth SHA-1 跨站补齐失败：{e}");
                HashMap::new()
            }
        };
        let mut still_no_url = Vec::new();
        for (file, meta) in no_url {
            let matched = meta
                .sha1
                .as_deref()
                .and_then(|h| mr_map.get(&h.to_ascii_lowercase()).or_else(|| mr_map.get(h)))
                .and_then(|ver| ver.primary_file())
                .map(|f| f.url.clone())
                .filter(|u| u.starts_with("https://"));
            if let Some(url) = matched {
                ready.push((file, url, meta));
            } else {
                still_no_url.push((file, meta));
            }
        }
        no_url = still_no_url;
        emit(ready.len(), format!("解析整合包清单 {}/{total}", ready.len()));
    }

    if !missing.is_empty() {
        let resolved_missing = resolve_missing_individually(&missing, api_key, ctrl).await?;
        for item in resolved_missing {
            match item {
                MissingOutcome::Ready(f, url, meta) => ready.push((f, url, meta)),
                MissingOutcome::Restricted(f, meta) => no_url.push((f, meta)),
            }
            emit(ready.len(), format!("解析整合包清单 {}/{total}", ready.len()));
        }
    }

    let zip_mod_ids: Vec<i64> = ready
        .iter()
        .map(|(f, _, m)| (f.project_id, m.file_name.as_str()))
        .chain(no_url.iter().map(|(f, m)| (f.project_id, m.file_name.as_str())))
        .filter(|(_, name)| name.to_ascii_lowercase().ends_with(".zip"))
        .map(|(pid, _)| pid)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let class_map = resolve_zip_class_ids(api_key, &zip_mod_ids).await;

    let subdir_for = |project_id: i64, safe_name: &str| -> &'static str {
        if safe_name.to_ascii_lowercase().ends_with(".zip") {
            match class_map.get(&project_id).copied() {
                Some(12) => "resourcepacks",
                Some(6552) => "shaderpacks",
                _ => "mods",
            }
        } else {
            "mods"
        }
    };

    let mut items = Vec::with_capacity(ready.len());
    let mut managed = Vec::with_capacity(ready.len());
    let mut created_dirs: HashSet<PathBuf> = HashSet::new();
    for (file, url, meta) in ready {
        let safe_name = validate_safe_file(&meta.file_name)?;
        let subdir = subdir_for(file.project_id, &safe_name);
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

    let restricted: Vec<RestrictedCurseFile> = no_url
        .into_iter()
        .map(|(file, meta)| {
            let safe_name = validate_safe_file(&meta.file_name).unwrap_or(meta.file_name);
            let subdir = subdir_for(file.project_id, &safe_name).to_string();
            RestrictedCurseFile {
                project_id: file.project_id,
                file_id: file.file_id,
                file_name: safe_name,
                subdir,
            }
        })
        .collect();

    emit(total, format!("解析整合包清单 {total}/{total}"));
    Ok(ResolvedCursePack {
        items,
        managed,
        restricted,
    })
}

enum MissingOutcome {
    Ready(crate::packs::CurseFileRef, String, crate::curseforge::CurseFile),
    Restricted(crate::packs::CurseFileRef, crate::curseforge::CurseFile),
}

async fn resolve_missing_individually(
    missing: &[crate::packs::CurseFileRef],
    api_key: &str,
    ctrl: &DownloadControl,
) -> Result<Vec<MissingOutcome>, String> {
    let sem = Arc::new(tokio::sync::Semaphore::new(8));
    let mut join_set = tokio::task::JoinSet::new();
    for file in missing.iter().cloned() {
        let permit = sem.clone().acquire_owned().await.map_err(|e| e.to_string())?;
        let key = api_key.to_string();
        let ctrl_c = ctrl.clone();
        join_set.spawn(async move {
            let _permit = permit;
            ctrl_c.wait_if_paused().await.map_err(|e| e.to_string())?;
            match crate::curseforge::resolve_download(&key, file.project_id, file.file_id).await {
                Ok((url, meta)) => Ok::<MissingOutcome, String>(MissingOutcome::Ready(file, url, meta)),
                Err(crate::error::PomeloError::Verify(_)) => {
                    let placeholder = crate::curseforge::CurseFile {
                        id: file.file_id,
                        display_name: format!("file-{}", file.file_id),
                        file_name: format!("curseforge-{}-{}.jar", file.project_id, file.file_id),
                        release_type: "release".into(),
                        date: String::new(),
                        game_versions: Vec::new(),
                        loaders: Vec::new(),
                        sha1: None,
                        size: 0,
                        required_mod_ids: Vec::new(),
                    };
                    Ok(MissingOutcome::Restricted(file, placeholder))
                }
                Err(e) => Err(e.to_string()),
            }
        });
    }
    let mut out = Vec::with_capacity(missing.len());
    while let Some(res) = join_set.join_next().await {
        if ctrl.is_cancelled() {
            join_set.abort_all();
            return Err("已取消".into());
        }
        match res {
            Ok(Ok(v)) => out.push(v),
            Ok(Err(e)) => {
                join_set.abort_all();
                return Err(e);
            }
            Err(e) => {
                join_set.abort_all();
                return Err(e.to_string());
            }
        }
    }
    Ok(out)
}

async fn resolve_zip_class_ids(api_key: &str, zip_mod_ids: &[i64]) -> HashMap<i64, i32> {
    if zip_mod_ids.is_empty() {
        return HashMap::new();
    }
    let mut class_map = match crate::curseforge::batch_project_class_ids(api_key, zip_mod_ids).await {
        Ok(map) => map,
        Err(e) => {
            tracing::warn!("CurseForge 批量查询 .zip 项目分类失败，回退逐项查询：{e}");
            HashMap::new()
        }
    };
    let missing_ids: Vec<i64> = zip_mod_ids
        .iter()
        .copied()
        .filter(|id| !class_map.contains_key(id))
        .collect();
    if !missing_ids.is_empty() {
        let sem = Arc::new(tokio::sync::Semaphore::new(8));
        let mut js = tokio::task::JoinSet::new();
        for mid in missing_ids {
            if let Ok(permit) = sem.clone().acquire_owned().await {
                let key = api_key.to_string();
                js.spawn(async move {
                    let _permit = permit;
                    (mid, crate::curseforge::project_class_id(&key, mid).await)
                });
            }
        }
        while let Some(res) = js.join_next().await {
            if let Ok((mid, Some(cid))) = res {
                class_map.insert(mid, cid);
            }
        }
    }
    class_map
}

/// 将作者限制第三方直链的极少数文件写入实例目录 `手动下载清单.txt`，方便用户直接打开网页下载放入。
pub(crate) fn write_restricted_manifest(game: &Path, restricted: &[RestrictedCurseFile]) {
    if restricted.is_empty() {
        return;
    }
    let mut lines = vec![
        "# 以下文件被 CurseForge 作者禁用了第三方启动器直接下载，且 Modrinth 上未找到同哈希版本：".to_string(),
        "# 请在浏览器打开对应链接手动下载后，放入下方标明的子目录中。".to_string(),
        String::new(),
    ];
    for r in restricted {
        lines.push(format!(
            "- [{}] {}  ->  https://www.curseforge.com/projects/{}/files/{}",
            r.subdir, r.file_name, r.project_id, r.file_id
        ));
    }
    let _ = std::fs::write(game.join("手动下载清单.txt"), lines.join("\n"));
}
