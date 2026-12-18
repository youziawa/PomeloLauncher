//! 模组 `.jar` 元数据解析（Fabric / Quilt / Forge / NeoForge / Jar-in-Jar）与启动前前置依赖检测。

use super::mods::{expand_mod_aliases, norm_mod_token};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::Path;

#[derive(Default, Clone)]
pub struct JarModMeta {
    pub mod_id: Option<String>,
    pub provides: Vec<String>,
    pub depends: Vec<String>,
    pub depends_by_loader: Vec<(String, String)>,
    pub display_name: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    pub loaders: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MissingModDep {
    pub dep_id: String,
    pub required_by: Vec<String>,
    /// 若该前置模组已安装在 `mods/` 但处于 `.disabled` 禁用状态，记录其文件名以便一键启用
    pub disabled_file: Option<String>,
}

fn clean_opt(s: Option<&str>) -> Option<String> {
    let t = s?.trim();
    if t.is_empty() || t.starts_with("${") {
        None
    } else {
        Some(t.to_string())
    }
}

fn read_zip_text(archive: &mut zip::ZipArchive<fs::File>, name: &str) -> Option<String> {
    let mut file = archive.by_name(name).ok()?;
    if file.size() > 2 * 1024 * 1024 {
        return None;
    }
    let mut s = String::new();
    file.read_to_string(&mut s).ok()?;
    Some(s)
}

fn manifest_impl_version(archive: &mut zip::ZipArchive<fs::File>) -> Option<String> {
    let text = read_zip_text(archive, "META-INF/MANIFEST.MF")?;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("Implementation-Version:") {
            if let Some(clean) = clean_opt(Some(v)) {
                return Some(clean);
            }
        }
    }
    None
}

fn parse_mods_toml(text: &str, default_loader: &str, out: &mut JarModMeta) {
    if let Ok(val) = toml::from_str::<toml::Value>(text) {
        if let Some(arr) = val.get("mods").and_then(|v| v.as_array()) {
            for (idx, item) in arr.iter().enumerate() {
                if idx == 0 {
                    out.mod_id = out
                        .mod_id
                        .clone()
                        .or_else(|| clean_opt(item.get("modId").and_then(|v| v.as_str())));
                    out.display_name = out
                        .display_name
                        .clone()
                        .or_else(|| clean_opt(item.get("displayName").and_then(|v| v.as_str())));
                    out.version = out
                        .version
                        .clone()
                        .or_else(|| clean_opt(item.get("version").and_then(|v| v.as_str())));
                    out.description = out
                        .description
                        .clone()
                        .or_else(|| clean_opt(item.get("description").and_then(|v| v.as_str())));
                } else if let Some(extra_id) = clean_opt(item.get("modId").and_then(|v| v.as_str())) {
                    if !out.provides.contains(&extra_id) {
                        out.provides.push(extra_id);
                    }
                }
            }
        }
        if let Some(deps_table) = val.get("dependencies").and_then(|v| v.as_table()) {
            for (_owner, entries) in deps_table {
                if let Some(arr) = entries.as_array() {
                    for dep in arr {
                        let mandatory = dep
                            .get("mandatory")
                            .and_then(|v| v.as_bool())
                            .or_else(|| {
                                dep.get("type")
                                    .and_then(|v| v.as_str())
                                    .map(|s| s.eq_ignore_ascii_case("required"))
                            })
                            .unwrap_or(default_loader == "neoforge");
                        let side = dep.get("side").and_then(|v| v.as_str()).unwrap_or("BOTH");
                        if !mandatory || side.eq_ignore_ascii_case("SERVER") {
                            continue;
                        }
                        if let Some(dep_id) = clean_opt(dep.get("modId").and_then(|v| v.as_str())) {
                            if !out.depends.contains(&dep_id) {
                                out.depends.push(dep_id.clone());
                            }
                            let pair = (default_loader.to_string(), dep_id);
                            if !out.depends_by_loader.contains(&pair) {
                                out.depends_by_loader.push(pair);
                            }
                        }
                    }
                }
            }
        }
    }
    if !out.loaders.iter().any(|l| l == default_loader) {
        out.loaders.push(default_loader.into());
    }
    if default_loader == "forge"
        && text.contains("neoforge")
        && !out.loaders.iter().any(|l| l == "neoforge")
    {
        out.loaders.push("neoforge".into());
    }
}

/// 从模组 `.jar` 内提取真实的 Fabric/Quilt/Forge/NeoForge 元信息；损坏或缺失时静默降级。
pub fn inspect_mod_jar(path: &Path) -> JarModMeta {
    let mut out = JarModMeta::default();
    let Ok(file) = fs::File::open(path) else {
        return out;
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return out;
    };

    if let Some(text) = read_zip_text(&mut archive, "fabric.mod.json") {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            out.mod_id = clean_opt(v.get("id").and_then(|x| x.as_str()));
            out.display_name = clean_opt(v.get("name").and_then(|x| x.as_str()));
            out.version = clean_opt(v.get("version").and_then(|x| x.as_str()));
            out.description = clean_opt(v.get("description").and_then(|x| x.as_str()));
            if let Some(arr) = v.get("provides").and_then(|x| x.as_array()) {
                for p in arr {
                    if let Some(id) = clean_opt(p.as_str()) {
                        if !out.provides.contains(&id) {
                            out.provides.push(id);
                        }
                    }
                }
            }
            if let Some(deps) = v.get("depends").and_then(|x| x.as_object()) {
                for (dep_id, _) in deps {
                    if let Some(clean) = clean_opt(Some(dep_id.as_str())) {
                        if !out.depends.contains(&clean) {
                            out.depends.push(clean.clone());
                        }
                        let pair = ("fabric".to_string(), clean);
                        if !out.depends_by_loader.contains(&pair) {
                            out.depends_by_loader.push(pair);
                        }
                    }
                }
            }
        }
        out.loaders.push("fabric".into());
    }
    if let Some(text) = read_zip_text(&mut archive, "quilt.mod.json") {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            let ql = v.get("quilt_loader");
            let meta = ql.and_then(|q| q.get("metadata"));
            out.mod_id = out
                .mod_id
                .or_else(|| clean_opt(ql.and_then(|q| q.get("id")).and_then(|x| x.as_str())));
            out.version = out
                .version
                .or_else(|| clean_opt(ql.and_then(|q| q.get("version")).and_then(|x| x.as_str())));
            out.display_name = out
                .display_name
                .or_else(|| clean_opt(meta.and_then(|m| m.get("name")).and_then(|x| x.as_str())));
            out.description = out
                .description
                .or_else(|| clean_opt(meta.and_then(|m| m.get("description")).and_then(|x| x.as_str())));
            if let Some(arr) = ql.and_then(|q| q.get("provides")).and_then(|x| x.as_array()) {
                for p in arr {
                    let id = p.as_str().or_else(|| p.get("id").and_then(|x| x.as_str()));
                    if let Some(clean) = clean_opt(id) {
                        if !out.provides.contains(&clean) {
                            out.provides.push(clean);
                        }
                    }
                }
            }
            if let Some(arr) = ql.and_then(|q| q.get("depends")).and_then(|x| x.as_array()) {
                for d in arr {
                    let optional = d.get("optional").and_then(|x| x.as_bool()).unwrap_or(false);
                    if optional {
                        continue;
                    }
                    let id = d.as_str().or_else(|| d.get("id").and_then(|x| x.as_str()));
                    if let Some(clean) = clean_opt(id) {
                        if !out.depends.contains(&clean) {
                            out.depends.push(clean.clone());
                        }
                        let pair = ("quilt".to_string(), clean);
                        if !out.depends_by_loader.contains(&pair) {
                            out.depends_by_loader.push(pair);
                        }
                    }
                }
            }
        }
        if !out.loaders.iter().any(|l| l == "quilt") {
            out.loaders.push("quilt".into());
        }
    }
    if let Some(text) = read_zip_text(&mut archive, "META-INF/neoforge.mods.toml") {
        parse_mods_toml(&text, "neoforge", &mut out);
    }
    if let Some(text) = read_zip_text(&mut archive, "META-INF/mods.toml") {
        parse_mods_toml(&text, "forge", &mut out);
    }
    if out.loaders.is_empty() {
        if let Some(text) = read_zip_text(&mut archive, "mcmod.info") {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                let first = v
                    .as_array()
                    .and_then(|a| a.first())
                    .or_else(|| v.get("modList").and_then(|m| m.as_array()).and_then(|a| a.first()));
                if let Some(m) = first {
                    out.mod_id = clean_opt(m.get("modid").and_then(|x| x.as_str()));
                    out.display_name = clean_opt(m.get("name").and_then(|x| x.as_str()));
                    out.version = clean_opt(m.get("version").and_then(|x| x.as_str()));
                    out.description = clean_opt(m.get("description").and_then(|x| x.as_str()));
                }
            }
            out.loaders.push("forge".into());
        }
    }
    if out.version.is_none() {
        out.version = manifest_impl_version(&mut archive);
    }
    collect_nested_jar_provides(&mut archive, &mut out.provides);
    out
}

fn collect_nested_jar_provides(archive: &mut zip::ZipArchive<fs::File>, provides: &mut Vec<String>) {
    let nested_names: Vec<String> = (0..archive.len())
        .filter_map(|i| {
            let name = archive.by_index(i).ok()?.name().to_string();
            let norm = name.replace('\\', "/");
            if (norm.starts_with("META-INF/jars/") || norm.starts_with("META-INF/jarjar/"))
                && norm.ends_with(".jar")
            {
                Some(name)
            } else {
                None
            }
        })
        .collect();
    for name in nested_names {
        let Ok(mut entry) = archive.by_name(&name) else {
            continue;
        };
        if entry.size() > 8 * 1024 * 1024 {
            continue;
        }
        let mut bytes = Vec::new();
        if entry.read_to_end(&mut bytes).is_err() {
            continue;
        }
        let Ok(mut inner) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else {
            continue;
        };
        if let Ok(mut f) = inner.by_name("fabric.mod.json") {
            let mut s = String::new();
            if f.read_to_string(&mut s).is_ok() {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
                    if let Some(id) = clean_opt(v.get("id").and_then(|x| x.as_str())) {
                        if !provides.contains(&id) {
                            provides.push(id);
                        }
                    }
                    if let Some(arr) = v.get("provides").and_then(|x| x.as_array()) {
                        for p in arr {
                            if let Some(id) = clean_opt(p.as_str()) {
                                if !provides.contains(&id) {
                                    provides.push(id);
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Ok(mut f) = inner.by_name("quilt.mod.json") {
            let mut s = String::new();
            if f.read_to_string(&mut s).is_ok() {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
                    let ql = v.get("quilt_loader");
                    if let Some(id) = clean_opt(ql.and_then(|q| q.get("id")).and_then(|x| x.as_str())) {
                        if !provides.contains(&id) {
                            provides.push(id);
                        }
                    }
                    if let Some(arr) = ql.and_then(|q| q.get("provides")).and_then(|x| x.as_array()) {
                        for p in arr {
                            let id = p.as_str().or_else(|| p.get("id").and_then(|x| x.as_str()));
                            if let Some(clean) = clean_opt(id) {
                                if !provides.contains(&clean) {
                                    provides.push(clean);
                                }
                            }
                        }
                    }
                }
            }
        }
        for toml_path in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
            if let Ok(mut f) = inner.by_name(toml_path) {
                let mut s = String::new();
                if f.read_to_string(&mut s).is_ok() {
                    if let Ok(val) = toml::from_str::<toml::Value>(&s) {
                        if let Some(arr) = val.get("mods").and_then(|v| v.as_array()) {
                            for item in arr {
                                if let Some(id) = clean_opt(item.get("modId").and_then(|v| v.as_str())) {
                                    if !provides.contains(&id) {
                                        provides.push(id);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn is_builtin_mod_dep(dep_id: &str) -> bool {
    let norm = dep_id.trim().to_ascii_lowercase();
    matches!(
        norm.as_str(),
        "*"
            | "minecraft"
            | "java"
            | "forge"
            | "neoforge"
            | "fml"
            | "fmlcore"
            | "javafmllanguage"
            | "lowcodelanguage"
            | "mclanguage"
            | "fabricloader"
            | "fabric-loader"
            | "quilt_loader"
            | "quilt-loader"
            | "mixinextras"
            | "com_llamalad7_mixinextras"
            | "org_jetbrains_annotations"
    )
}

fn dep_matches_loader(dep_loader: &str, instance_loader: &str) -> bool {
    let il = instance_loader.trim().to_ascii_lowercase();
    if il.is_empty() || il == "vanilla" {
        return true;
    }
    match il.as_str() {
        "quilt" => dep_loader == "quilt" || dep_loader == "fabric",
        "neoforge" => dep_loader == "neoforge" || dep_loader == "forge",
        other => dep_loader == other,
    }
}

/// 启动前检测实例 `mods/` 中所有已启用模组的必需前置依赖（按实例加载器过滤，并兼容 Jar-in-Jar 与常见别名）。
pub fn check_missing_mod_deps(game_dir: &Path, instance_loader: &str) -> Vec<MissingModDep> {
    let dir = game_dir.join("mods");
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut enabled_ids: HashSet<String> = HashSet::new();
    let mut disabled_map: HashMap<String, String> = HashMap::new();
    let mut requirements: Vec<(String, Vec<String>)> = Vec::new();

    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let enabled = name.ends_with(".jar");
        let disabled = name.ends_with(".jar.disabled");
        if !enabled && !disabled {
            continue;
        }
        let meta = inspect_mod_jar(&path);
        let mut tokens = Vec::new();
        if let Some(ref mid) = meta.mod_id {
            let norm = norm_mod_token(mid);
            tokens.push(mid.to_ascii_lowercase());
            tokens.push(norm.clone());
            tokens.extend(expand_mod_aliases(&norm));
        }
        for p in &meta.provides {
            let norm = norm_mod_token(p);
            tokens.push(p.to_ascii_lowercase());
            tokens.push(norm.clone());
            tokens.extend(expand_mod_aliases(&norm));
        }
        if enabled {
            for t in tokens {
                if !t.is_empty() {
                    enabled_ids.insert(t);
                }
            }
            let filtered_deps: Vec<String> = if !meta.depends_by_loader.is_empty() {
                meta.depends_by_loader
                    .iter()
                    .filter(|(dl, _)| dep_matches_loader(dl, instance_loader))
                    .map(|(_, dep)| dep.clone())
                    .collect()
            } else {
                meta.depends.clone()
            };
            if !filtered_deps.is_empty() {
                let owner = meta
                    .display_name
                    .clone()
                    .or(meta.mod_id.clone())
                    .unwrap_or(name);
                requirements.push((owner, filtered_deps));
            }
        } else {
            for t in tokens {
                if !t.is_empty() {
                    disabled_map.entry(t).or_insert_with(|| name.clone());
                }
            }
        }
    }

    let mut missing_by_key: BTreeMap<String, MissingModDep> = BTreeMap::new();
    for (owner, deps) in requirements {
        for dep in deps {
            if is_builtin_mod_dep(&dep) {
                continue;
            }
            let lower = dep.to_ascii_lowercase();
            let norm = norm_mod_token(&dep);
            let aliases = expand_mod_aliases(&norm);
            if enabled_ids.contains(&lower)
                || enabled_ids.contains(&norm)
                || aliases.iter().any(|a| enabled_ids.contains(a))
            {
                continue;
            }
            if (lower == "fabric" || lower.starts_with("fabric-"))
                && (enabled_ids.contains("fabric-api") || enabled_ids.contains("fabricapi"))
            {
                continue;
            }
            let disabled_file = disabled_map
                .get(&lower)
                .or_else(|| disabled_map.get(&norm))
                .or_else(|| aliases.iter().find_map(|a| disabled_map.get(a)))
                .cloned();
            let entry = missing_by_key.entry(lower).or_insert_with(|| MissingModDep {
                dep_id: dep.clone(),
                required_by: Vec::new(),
                disabled_file,
            });
            if !entry.required_by.contains(&owner) {
                entry.required_by.push(owner.clone());
            }
        }
    }

    missing_by_key.into_values().collect()
}
