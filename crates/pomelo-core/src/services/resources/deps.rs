//! 模组前置依赖解析与本地已安装/已禁用状态匹配（Modrinth / CurseForge，UI 无关）。

use crate::config::AppConfig;
use crate::instance::InstanceStore;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
pub struct DepInfo {
    pub slug: String,
    pub title: String,
    pub project_id: String,
    pub curse_id: Option<i64>,
    pub installed: bool,
    pub installed_file: Option<String>,
    pub disabled_file: Option<String>,
}

pub async fn list_mod_deps(
    store: &InstanceStore,
    cfg: &AppConfig,
    version_id: &str,
    instance_id: Option<&str>,
    source: Option<&str>,
    curse_mod_id: Option<i64>,
    api_key: Option<&str>,
) -> Result<Vec<DepInfo>, String> {
    let game_dir = instance_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|id| store.load(id).ok().map(|inst| store.game_dir_with_config(&inst, cfg)));
    let local_mods = game_dir
        .as_ref()
        .map(|gd| crate::content::list_mods(gd))
        .unwrap_or_default();

    if source == Some("curseforge") {
        let Some(mod_id) = curse_mod_id else {
            return Ok(Vec::new());
        };
        let Ok(file_id) = version_id.trim().parse::<i64>() else {
            return Ok(Vec::new());
        };
        let projects = crate::curseforge::required_projects(api_key.unwrap_or(""), mod_id, file_id)
            .await
            .map_err(|e| e.to_string())?;
        return Ok(projects
            .into_iter()
            .map(|p| {
                let m = crate::content::find_local_mod_match(&local_mods, &p.slug, Some(&p.name));
                let (installed, installed_file, disabled_file) = match m {
                    Some(crate::content::LocalModMatch::Enabled(f)) => (true, Some(f), None),
                    Some(crate::content::LocalModMatch::Disabled(f)) => (false, None, Some(f)),
                    None => (false, None, None),
                };
                DepInfo {
                    slug: p.slug,
                    title: p.name,
                    project_id: p.id.to_string(),
                    curse_id: Some(p.id),
                    installed,
                    installed_file,
                    disabled_file,
                }
            })
            .collect());
    }

    let list = crate::modrinth::required_projects(version_id.trim())
        .await
        .map_err(|e| e.to_string())?;

    let mut by_project: HashMap<String, (String, bool)> = HashMap::new();
    if let Some(gd) = &game_dir {
        if !list.is_empty() && !local_mods.is_empty() {
            let mut hash_to_mod: HashMap<String, (String, bool)> = HashMap::new();
            let mut hashes = Vec::new();
            for m in &local_mods {
                if let Ok(Some(h)) = crate::content::sha1_of_mod(gd, &m.name) {
                    hash_to_mod.insert(h.clone(), (m.name.clone(), m.enabled));
                    hashes.push(h);
                }
            }
            if !hashes.is_empty() {
                if let Ok(found) = crate::modrinth::lookup_hashes(&hashes).await {
                    for (hash, ver) in found {
                        if let Some((fname, enabled)) = hash_to_mod.get(&hash) {
                            let entry = by_project
                                .entry(ver.project_id)
                                .or_insert_with(|| (fname.clone(), *enabled));
                            if !entry.1 && *enabled {
                                *entry = (fname.clone(), true);
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(list
        .into_iter()
        .map(|d| {
            let (installed, installed_file, disabled_file) =
                if let Some((fname, enabled)) = by_project.get(&d.project_id) {
                    if *enabled {
                        (true, Some(fname.clone()), None)
                    } else {
                        (false, None, Some(fname.clone()))
                    }
                } else {
                    match crate::content::find_local_mod_match(&local_mods, &d.slug, Some(&d.title)) {
                        Some(crate::content::LocalModMatch::Enabled(f)) => (true, Some(f), None),
                        Some(crate::content::LocalModMatch::Disabled(f)) => (false, None, Some(f)),
                        None => (false, None, None),
                    }
                };
            DepInfo {
                slug: d.slug,
                title: d.title,
                project_id: d.project_id,
                curse_id: None,
                installed,
                installed_file,
                disabled_file,
            }
        })
        .collect())
}
