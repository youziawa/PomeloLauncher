//! 资源中心搜索、单模组/资源包/光影安装与前置依赖解析（UI 无关）。

pub mod deps;
pub mod updates;

pub use deps::{list_mod_deps, DepInfo};
pub use updates::{check_mod_updates, update_instance_mod, ModUpdateInfo};

use crate::config::AppConfig;
use crate::instance::InstanceStore;
use crate::progress::{InstallProgressEvent, ProgressSink};
use pomelo_downloader::{DownloadControl, DownloadItem, Downloader};
use serde::Serialize;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize)]
pub struct ModVersionInfo {
    pub id: String,
    pub version_number: String,
    pub version_type: String,
    pub date: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub filename: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CurseHit {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub zh_name: Option<String>,
    pub summary: String,
    pub downloads: i64,
    pub icon_url: String,
    pub category: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
}

pub fn format_modrinth_loaders(categories: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for (raw, label) in [
        ("fabric", "Fabric"),
        ("forge", "Forge"),
        ("neoforge", "NeoForge"),
        ("quilt", "Quilt"),
    ] {
        if categories.iter().any(|c| c.eq_ignore_ascii_case(raw)) {
            out.push(label.to_string());
        }
    }
    out
}

pub fn recent_release_versions(versions: &[String]) -> Vec<String> {
    let mut releases: Vec<String> = versions
        .iter()
        .filter(|v| v.chars().next().is_some_and(|c| c.is_ascii_digit()) && !v.contains('-'))
        .cloned()
        .collect();
    if releases.is_empty() {
        releases = versions.iter().cloned().collect();
    }
    releases.reverse();
    releases.truncate(4);
    releases
}

pub(crate) fn validate_safe_file(name: &str) -> Result<String, String> {
    crate::content::safe_file_name(name)
        .map(str::to_string)
        .ok_or_else(|| format!("远端返回了不安全的文件名：{name}"))
}

#[allow(clippy::too_many_arguments)]
pub async fn install_mod(
    sink: &Arc<dyn ProgressSink>,
    store: &InstanceStore,
    cfg: &AppConfig,
    instance_id: &str,
    slug: &str,
    category: &str,
    version_id: Option<&str>,
    task_id: Option<&str>,
    skip_if_installed: bool,
    ctrl: &DownloadControl,
) -> Result<String, String> {
    let inst = store.load(instance_id).map_err(|e| e.to_string())?;
    let game_dir = store.game_dir_for(&inst.id, cfg);
    let skip_dup = skip_if_installed && category == "mod";
    if skip_dup {
        let local_mods = crate::content::list_mods(&game_dir);
        match crate::content::find_local_mod_match(&local_mods, slug, None) {
            Some(crate::content::LocalModMatch::Enabled(f)) => return Ok(f),
            Some(crate::content::LocalModMatch::Disabled(f)) => {
                let _ = crate::content::set_mod_enabled(&game_dir, &f, true);
                return Ok(f);
            }
            None => {}
        }
    }
    let version = if let Some(id) = version_id.map(str::trim).filter(|s| !s.is_empty()) {
        crate::modrinth::version_by_id(id).await.map_err(|e| e.to_string())?
    } else {
        let gv_filter = if category == "mod" { Some(inst.mc_version.as_str()) } else { None };
        let loader_filter = if category == "mod" && inst.loader != "vanilla" {
            Some(inst.loader.as_str())
        } else {
            None
        };
        crate::modrinth::latest_version(slug, gv_filter, loader_filter)
            .await
            .map_err(|e| e.to_string())?
    };
    let file = version
        .primary_file()
        .ok_or_else(|| "该版本没有可下载文件".to_string())?;
    let safe_name = validate_safe_file(&file.filename)?;
    if skip_dup {
        if let Some(target_sha1) = file.hashes.get("sha1") {
            let local_mods = crate::content::list_mods(&game_dir);
            for m in local_mods {
                if let Ok(Some(h)) = crate::content::sha1_of_mod(&game_dir, &m.name) {
                    if &h == target_sha1 {
                        if !m.enabled {
                            let _ = crate::content::set_mod_enabled(&game_dir, &m.name, true);
                        }
                        return Ok(m.name);
                    }
                }
            }
        }
    }
    let subdir = match category {
        "resourcepack" => "resourcepacks",
        "shader" => "shaderpacks",
        _ => "mods",
    };
    let target = game_dir.join(subdir).join(&safe_name);
    let item = DownloadItem {
        url: file.url.clone(),
        target,
        sha1: file.hashes.get("sha1").cloned(),
        size: Some(file.size),
    };
    download_single_resource(sink, &item, &safe_name, task_id, ctrl, true, 4).await?;
    Ok(file.filename.clone())
}

#[allow(clippy::too_many_arguments)]
pub async fn install_curse_dep(
    sink: &Arc<dyn ProgressSink>,
    store: &InstanceStore,
    cfg: &AppConfig,
    instance_id: &str,
    mod_id: i64,
    slug: &str,
    title: Option<&str>,
    api_key: &str,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
) -> Result<String, String> {
    let inst = store.load(instance_id).map_err(|e| e.to_string())?;
    let game_dir = store.game_dir_for(&inst.id, cfg);
    let local_mods = crate::content::list_mods(&game_dir);
    match crate::content::find_local_mod_match(&local_mods, slug, title) {
        Some(crate::content::LocalModMatch::Enabled(f)) => return Ok(f),
        Some(crate::content::LocalModMatch::Disabled(f)) => {
            let _ = crate::content::set_mod_enabled(&game_dir, &f, true);
            return Ok(f);
        }
        None => {}
    }
    let loader_filter = if inst.loader != "vanilla" {
        Some(inst.loader.as_str())
    } else {
        None
    };
    let files = crate::curseforge::list_files(api_key, mod_id, Some(&inst.mc_version), loader_filter)
        .await
        .map_err(|e| e.to_string())?;
    let chosen = files.into_iter().next().ok_or_else(|| {
        format!(
            "{} 没有兼容 {} 的 CurseForge 文件",
            title.unwrap_or(slug),
            inst.mc_version
        )
    })?;
    let (url, meta) = crate::curseforge::resolve_download(api_key, mod_id, chosen.id)
        .await
        .map_err(|e| e.to_string())?;
    let safe_name = validate_safe_file(&meta.file_name)?;
    let item = DownloadItem {
        url,
        target: game_dir.join("mods").join(&safe_name),
        sha1: meta.sha1,
        size: if meta.size > 0 { Some(meta.size) } else { None },
    };
    download_single_resource(sink, &item, &safe_name, task_id, ctrl, true, 4).await?;
    Ok(meta.file_name)
}

#[allow(clippy::too_many_arguments)]
pub async fn install_curse_file(
    sink: &Arc<dyn ProgressSink>,
    store: &InstanceStore,
    cfg: &AppConfig,
    instance_id: &str,
    mod_id: i64,
    file_id: i64,
    category: &str,
    api_key: &str,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
) -> Result<String, String> {
    if category == "modpack" || category == "world" {
        return Err("整合包和世界还不能直接装进实例目录".into());
    }
    let (url, file) = crate::curseforge::resolve_download(api_key, mod_id, file_id)
        .await
        .map_err(|e| e.to_string())?;
    let safe_name = validate_safe_file(&file.file_name)?;
    let inst = store.load(instance_id).map_err(|e| e.to_string())?;
    let subdir = match category {
        "resourcepack" => "resourcepacks",
        "shader" => "shaderpacks",
        _ => "mods",
    };
    let item = DownloadItem {
        url,
        target: store.game_dir_for(&inst.id, cfg).join(subdir).join(&safe_name),
        sha1: file.sha1,
        size: if file.size > 0 { Some(file.size) } else { None },
    };
    download_single_resource(sink, &item, &safe_name, task_id, ctrl, true, 4).await?;
    Ok(file.file_name)
}

pub(crate) async fn download_single_resource(
    sink: &Arc<dyn ProgressSink>,
    item: &DownloadItem,
    label: &str,
    task_id: Option<&str>,
    ctrl: &DownloadControl,
    mirror: bool,
    concurrency: usize,
) -> Result<(), String> {
    let sink_cb = Arc::clone(sink);
    let tid_cb = task_id.map(str::to_string);
    let fname = label.to_string();
    Downloader::new(mirror, concurrency)
        .download_controlled_with_progress(item, ctrl, move |bytes, total| {
            let tot = total.unwrap_or(0) as usize;
            let cur = if tot > 0 { (bytes as usize).min(tot) } else { 0 };
            sink_cb.emit_install(InstallProgressEvent {
                task_id: tid_cb.clone(),
                phase: "download".into(),
                current: cur,
                total: tot,
                bytes,
                message: fname.clone(),
            });
        })
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn list_mod_versions(
    slug: &str,
    game_version: Option<&str>,
    loader: Option<&str>,
) -> Result<Vec<ModVersionInfo>, String> {
    let list = crate::modrinth::list_versions(slug.trim(), game_version, loader)
        .await
        .map_err(|e| e.to_string())?;
    Ok(list
        .into_iter()
        .map(|v| {
            let filename = v.primary_file().map(|f| f.filename.clone()).unwrap_or_default();
            ModVersionInfo {
                id: v.id,
                version_number: v.version_number,
                version_type: if v.version_type.is_empty() { "release".into() } else { v.version_type },
                date: v.date_published.chars().take(10).collect(),
                game_versions: v.game_versions,
                loaders: v.loaders,
                filename,
            }
        })
        .collect())
}

pub async fn search_modrinth(
    query: &str,
    category: &str,
    game_version: Option<&str>,
    loader: Option<&str>,
    tag: Option<&str>,
    sort: Option<&str>,
) -> Result<Vec<CurseHit>, String> {
    if category == "world" {
        return Ok(Vec::new());
    }
    let kind = match category {
        "mod" | "resourcepack" | "shader" | "modpack" => Some(category),
        _ => None,
    };
    let loader_filter = if matches!(category, "" | "all" | "mod" | "modpack") {
        loader
    } else {
        None
    };
    let translated = crate::i18n_mods::translate_query(query);
    let list = crate::modrinth::search_projects_filtered(&crate::modrinth::ModrinthSearchParams {
        query: &translated,
        project_type: kind,
        game_version,
        loader: loader_filter,
        category_tag: tag,
        sort,
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(list
        .into_iter()
        .map(|p| CurseHit {
            id: 0,
            zh_name: crate::i18n_mods::zh_name_for(&p.slug, &p.title).map(str::to_string),
            loaders: format_modrinth_loaders(&p.categories),
            game_versions: recent_release_versions(&p.versions),
            slug: p.slug,
            name: p.title,
            summary: p.description,
            downloads: p.downloads,
            icon_url: p.icon_url,
            category: match p.project_type.as_str() {
                "resourcepack" => "resourcepack".into(),
                "shader" => "shader".into(),
                "modpack" => "modpack".into(),
                _ => "mod".into(),
            },
        })
        .collect())
}

#[allow(clippy::too_many_arguments)]
pub async fn search_curseforge(
    api_key: &str,
    query: &str,
    category: &str,
    game_version: Option<&str>,
    loader: Option<&str>,
    tag: Option<&str>,
    sort: Option<&str>,
) -> Result<Vec<CurseHit>, String> {
    let translated = crate::i18n_mods::translate_query(query);
    let list = crate::curseforge::search_filtered(
        api_key,
        &crate::curseforge::CurseSearchParams {
            query: &translated,
            category,
            game_version,
            loader,
            category_tag: tag,
            sort,
        },
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(list
        .into_iter()
        .map(|p| CurseHit {
            zh_name: crate::i18n_mods::zh_name_for(&p.slug, &p.name).map(str::to_string),
            id: p.id,
            slug: p.slug,
            name: p.name,
            summary: p.summary,
            downloads: p.downloads,
            icon_url: p.icon_url,
            category: p.category,
            game_versions: p.game_versions,
            loaders: p.loaders,
        })
        .collect())
}

pub async fn list_curse_files(
    api_key: &str,
    mod_id: i64,
    game_version: Option<&str>,
    loader: Option<&str>,
) -> Result<Vec<ModVersionInfo>, String> {
    let list = crate::curseforge::list_files(api_key, mod_id, game_version, loader)
        .await
        .map_err(|e| e.to_string())?;
    Ok(list
        .into_iter()
        .map(|f| ModVersionInfo {
            id: f.id.to_string(),
            version_number: f.display_name,
            version_type: f.release_type,
            date: f.date,
            game_versions: f.game_versions,
            loaders: f.loaders,
            filename: f.file_name,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_modrinth_loaders_extracts_known_loaders_in_display_case() {
        let cats = vec![
            "optimization".to_string(),
            "fabric".to_string(),
            "neoforge".to_string(),
            "quilt".to_string(),
            "forge".to_string(),
        ];
        assert_eq!(
            format_modrinth_loaders(&cats),
            vec!["Fabric", "Forge", "NeoForge", "Quilt"]
        );
    }

    #[test]
    fn recent_release_versions_filters_snapshots_and_caps_at_four() {
        let versions = vec![
            "1.20.4".to_string(),
            "24w14a".to_string(),
            "1.21".to_string(),
            "1.21.1".to_string(),
            "1.21.2-rc1".to_string(),
            "1.21.3".to_string(),
            "1.21.4".to_string(),
            "1.21.5".to_string(),
            "1.21.6".to_string(),
        ];
        assert_eq!(
            recent_release_versions(&versions),
            vec!["1.21.6", "1.21.5", "1.21.4", "1.21.3"]
        );
    }
}
