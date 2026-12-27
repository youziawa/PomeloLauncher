//! 实例模组双平台更新检测（Modrinth SHA-1 + CurseForge MurmurHash2）与单模组更新（UI 无关）。

use super::{download_single_resource, validate_safe_file};
use crate::config::AppConfig;
use crate::instance::InstanceStore;
use crate::progress::ProgressSink;
use pomelo_downloader::{DownloadControl, DownloadItem};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize)]
pub struct ModUpdateInfo {
    pub name: String,
    pub source: String,
    pub latest_version_id: String,
    pub latest_version_number: String,
    pub filename: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curse_mod_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curse_file_id: Option<i64>,
}

pub async fn check_mod_updates(
    store: &InstanceStore,
    cfg: &AppConfig,
    id: &str,
) -> Result<Vec<ModUpdateInfo>, String> {
    let inst = store.load(id).map_err(|e| e.to_string())?;
    let game_dir = store.game_dir_for(&inst.id, cfg);
    let mods = crate::content::list_mods(&game_dir);
    if mods.is_empty() {
        return Ok(Vec::new());
    }

    let game_dir_sha = game_dir.clone();
    let mod_names: Vec<String> = mods.iter().map(|m| m.name.clone()).collect();
    let (hash_to_name, hashes) = tokio::task::spawn_blocking(move || {
        let mut map = HashMap::new();
        let mut list = Vec::new();
        for name in mod_names {
            if let Ok(Some(h)) = crate::content::sha1_of_mod(&game_dir_sha, &name) {
                map.insert(h.clone(), name);
                list.push(h);
            }
        }
        (map, list)
    })
    .await
    .map_err(|e| format!("计算模组哈希失败：{e}"))?;

    let mut out = Vec::new();
    let mut matched_names = HashSet::new();
    let mut attempted_platforms: usize = 0;
    let mut succeeded_platforms: usize = 0;
    let mut platform_errors: Vec<String> = Vec::new();

    if !hashes.is_empty() {
        attempted_platforms += 1;
        match crate::modrinth::check_updates(&hashes, &inst.mc_version, Some(&inst.loader)).await {
            Ok(updates) => {
                succeeded_platforms += 1;
                for (hash, ver) in updates {
                    let Some(old_name) = hash_to_name.get(&hash) else { continue };
                    matched_names.insert(old_name.clone());
                    let Some(file) = ver.primary_file() else { continue };
                    let remote_sha1 = file.hashes.get("sha1").map(String::as_str).unwrap_or("");
                    if !remote_sha1.is_empty() && remote_sha1 != hash {
                        out.push(ModUpdateInfo {
                            name: old_name.clone(),
                            source: "modrinth".into(),
                            latest_version_id: ver.id.clone(),
                            latest_version_number: ver.version_number.clone(),
                            filename: file.filename.clone(),
                            curse_mod_id: None,
                            curse_file_id: None,
                        });
                    }
                }
            }
            Err(e) => {
                tracing::warn!("Modrinth 模组更新检测失败：{e}");
                platform_errors.push(format!("Modrinth: {e}"));
            }
        }
    }

    let unmatched: Vec<String> = mods
        .iter()
        .map(|m| m.name.clone())
        .filter(|n| !matched_names.contains(n))
        .collect();
    if !unmatched.is_empty() {
        let game_dir_fp = game_dir.clone();
        let (fp_to_name, fps) = tokio::task::spawn_blocking(move || {
            let mut map = HashMap::new();
            let mut list = Vec::new();
            for name in unmatched {
                if let Ok(Some(fp)) = crate::content::murmur2_of_mod(&game_dir_fp, &name) {
                    map.insert(fp, name);
                    list.push(fp);
                }
            }
            (map, list)
        })
        .await
        .map_err(|e| format!("计算 CurseForge 指纹失败：{e}"))?;

        if !fps.is_empty() {
            attempted_platforms += 1;
            match crate::curseforge::match_fingerprints(&cfg.curseforge_key, &fps).await {
                Ok(matches) => {
                    succeeded_platforms += 1;
                    let api_key = cfg.curseforge_key.clone();
                    let mc_ver = inst.mc_version.clone();
                    let loader = inst.loader.clone();
                    let sem = Arc::new(tokio::sync::Semaphore::new(6));
                    let mut join_set = tokio::task::JoinSet::new();
                    for (fp, m) in matches {
                        let Some(old_name) = fp_to_name.get(&fp).cloned() else { continue };
                        let key = api_key.clone();
                        let mv = mc_ver.clone();
                        let ld = loader.clone();
                        let sem = Arc::clone(&sem);
                        join_set.spawn(async move {
                            let Ok(_permit) = sem.acquire_owned().await else {
                                return (old_name, m.mod_id, None);
                            };
                            let latest = crate::curseforge::find_latest_compatible_file(
                                &key,
                                m.mod_id,
                                &mv,
                                &ld,
                                m.file_id,
                                &m.latest_files,
                            )
                            .await;
                            (old_name, m.mod_id, latest)
                        });
                    }
                    while let Some(joined) = join_set.join_next().await {
                        match joined {
                            Ok((old_name, mod_id, Some(latest))) => {
                                let ver_label = if latest.display_name.is_empty() {
                                    latest.file_name.clone()
                                } else {
                                    latest.display_name.clone()
                                };
                                out.push(ModUpdateInfo {
                                    name: old_name,
                                    source: "curseforge".into(),
                                    latest_version_id: latest.id.to_string(),
                                    latest_version_number: ver_label,
                                    filename: latest.file_name,
                                    curse_mod_id: Some(mod_id),
                                    curse_file_id: Some(latest.id),
                                });
                            }
                            Ok((_, _, None)) => {}
                            Err(join_err) => {
                                tracing::warn!("CurseForge 更新检测子任务异常：{join_err}");
                            }
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!("CurseForge 指纹更新检测失败：{e}");
                    platform_errors.push(format!("CurseForge: {e}"));
                }
            }
        }
    }

    resolve_platform_outcomes(attempted_platforms, succeeded_platforms, &platform_errors)?;
    Ok(out)
}

fn resolve_platform_outcomes(
    attempted: usize,
    succeeded: usize,
    errors: &[String],
) -> Result<(), String> {
    if attempted > 0 && succeeded == 0 {
        return Err(format!("模组更新检测失败：{}", errors.join("；")));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn update_instance_mod(
    sink: &Arc<dyn ProgressSink>,
    store: &InstanceStore,
    cfg: &AppConfig,
    id: &str,
    old_name: &str,
    version_id: &str,
    source: Option<&str>,
    curse_mod_id: Option<i64>,
    curse_file_id: Option<i64>,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
) -> Result<String, String> {
    let inst = store.load(id).map_err(|e| e.to_string())?;
    let game_dir = store.game_dir_for(&inst.id, cfg);
    let was_enabled = crate::content::list_mods(&game_dir)
        .into_iter()
        .find(|m| m.name == old_name)
        .map(|m| m.enabled)
        .unwrap_or(true);

    let (dl_url, safe_name, sha1, size) = if source == Some("curseforge") {
        let mod_id = curse_mod_id.ok_or_else(|| "缺少 CurseForge 模组 ID".to_string())?;
        let file_id = curse_file_id
            .or_else(|| version_id.parse::<i64>().ok())
            .ok_or_else(|| "缺少 CurseForge 文件 ID".to_string())?;
        let (url, file) = crate::curseforge::resolve_download(&cfg.curseforge_key, mod_id, file_id)
            .await
            .map_err(|e| e.to_string())?;
        let safe = validate_safe_file(&file.file_name)?;
        (url, safe, file.sha1, if file.size > 0 { Some(file.size) } else { None })
    } else {
        let ver = crate::modrinth::version_by_id(version_id)
            .await
            .map_err(|e| e.to_string())?;
        let file = ver
            .primary_file()
            .ok_or_else(|| "新版没有可下载文件".to_string())?;
        let safe = validate_safe_file(&file.filename)?;
        (
            file.url.clone(),
            safe,
            file.hashes.get("sha1").cloned(),
            Some(file.size),
        )
    };

    let target = game_dir.join("mods").join(if was_enabled {
        safe_name.clone()
    } else {
        format!("{safe_name}.disabled")
    });
    let item = DownloadItem {
        url: dl_url,
        target,
        sha1,
        size,
    };
    download_single_resource(
        sink,
        &item,
        &safe_name,
        task_id,
        ctrl,
        cfg.source != "official",
        cfg.concurrency.max(4),
    )
    .await?;
    if safe_name != old_name {
        let _ = crate::content::delete_mod(&game_dir, old_name);
    }
    Ok(safe_name)
}

#[cfg(test)]
mod tests {
    use super::resolve_platform_outcomes;

    #[test]
    fn zero_attempts_returns_ok() {
        assert!(resolve_platform_outcomes(0, 0, &[]).is_ok());
    }

    #[test]
    fn single_platform_failure_returns_err() {
        let errors = vec!["Modrinth: connection refused".to_string()];
        let err = resolve_platform_outcomes(1, 0, &errors).unwrap_err();
        assert!(err.contains("模组更新检测失败"));
        assert!(err.contains("Modrinth: connection refused"));
    }

    #[test]
    fn both_platforms_failure_returns_err_with_all_reasons() {
        let errors = vec![
            "Modrinth: request timeout".to_string(),
            "CurseForge: HTTP 429".to_string(),
        ];
        let err = resolve_platform_outcomes(2, 0, &errors).unwrap_err();
        assert!(err.contains("Modrinth: request timeout"));
        assert!(err.contains("CurseForge: HTTP 429"));
        assert!(err.contains("；"));
    }

    #[test]
    fn partial_success_returns_ok() {
        let errors = vec!["CurseForge: HTTP 429".to_string()];
        assert!(resolve_platform_outcomes(2, 1, &errors).is_ok());
    }
}
