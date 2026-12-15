//! 实例目录内容：模组启停/本地导入/更新、资源包优先级(options.txt)、光影(iris.properties)、截图、存档与服务器列表。

use base64::Engine as _;
use serde::Serialize;
use sha1::{Digest, Sha1};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct ModFile {
    pub name: String,
    pub enabled: bool,
    pub bytes: u64,
    pub mod_id: Option<String>,
    pub provides: Vec<String>,
    pub display_name: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    pub loaders: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResourcePackInfo {
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShaderInfo {
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveInfo {
    pub folder: String,
    pub name: String,
    pub modified_secs: u64,
}

pub fn safe_file_name(name: &str) -> Option<&str> {
    let name = name.trim();
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains("..")
        || name.contains(['/', '\\', ':', '\0', '*', '?', '"', '<', '>', '|'])
    {
        None
    } else {
        Some(name)
    }
}

/// 仅通过目录项统计模组文件数，不打开也不解压 `.jar`（供列表页 O(1) 卡片展示）。
pub fn count_mods(game_dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(game_dir.join("mods")) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| {
            entry.file_type().map(|t| t.is_file()).unwrap_or(false) && {
                let name = entry.file_name();
                let s = name.to_string_lossy();
                s.ends_with(".jar") || s.ends_with(".jar.disabled")
            }
        })
        .count()
}

pub fn list_mods(game_dir: &Path) -> Vec<ModFile> {
    let Ok(entries) = fs::read_dir(game_dir.join("mods")) else {
        return Vec::new();
    };
    let mut raw_items: Vec<(PathBuf, String, bool, u64, u64)> = Vec::new();
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let filename = entry.file_name().to_string_lossy().to_string();
        let (name, enabled) = if let Some(base) = filename.strip_suffix(".jar.disabled") {
            (format!("{base}.jar"), false)
        } else if filename.ends_with(".jar") {
            (filename.clone(), true)
        } else {
            continue;
        };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        raw_items.push((entry.path(), name, enabled, meta.len(), mtime));
    }

    static MOD_META_CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<PathBuf, (u64, u64, JarModMeta)>>,
    > = std::sync::OnceLock::new();
    let cache = MOD_META_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));

    let mut cached_hits: Vec<Option<JarModMeta>> = vec![None; raw_items.len()];
    let mut misses: Vec<(usize, PathBuf, u64, u64)> = Vec::new();
    if let Ok(guard) = cache.lock() {
        for (idx, (path, _, _, bytes, mtime)) in raw_items.iter().enumerate() {
            if let Some((cm, cb, meta)) = guard.get(path) {
                if *cm == *mtime && *cb == *bytes {
                    cached_hits[idx] = Some(meta.clone());
                    continue;
                }
            }
            misses.push((idx, path.clone(), *bytes, *mtime));
        }
    } else {
        for (idx, (path, _, _, bytes, mtime)) in raw_items.iter().enumerate() {
            misses.push((idx, path.clone(), *bytes, *mtime));
        }
    }

    if !misses.is_empty() {
        let parsed: Vec<(usize, PathBuf, u64, u64, JarModMeta)> = if misses.len() <= 4 {
            misses
                .into_iter()
                .map(|(idx, p, b, m)| {
                    let meta = inspect_mod_jar(&p);
                    (idx, p, b, m, meta)
                })
                .collect()
        } else {
            let workers = misses.len().min(8);
            let chunk_size = misses.len().div_ceil(workers);
            std::thread::scope(|s| {
                let mut handles = Vec::new();
                for chunk in misses.chunks(chunk_size) {
                    handles.push(s.spawn(move || {
                        chunk
                            .iter()
                            .map(|(idx, p, b, m)| (*idx, p.clone(), *b, *m, inspect_mod_jar(p)))
                            .collect::<Vec<_>>()
                    }));
                }
                handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
            })
        };
        if let Ok(mut guard) = cache.lock() {
            for (idx, p, b, m, meta) in parsed {
                cached_hits[idx] = Some(meta.clone());
                guard.insert(p, (m, b, meta));
            }
        } else {
            for (idx, _, _, _, meta) in parsed {
                cached_hits[idx] = Some(meta);
            }
        }
    }

    let mut out: Vec<ModFile> = raw_items
        .into_iter()
        .enumerate()
        .map(|(idx, (_, name, enabled, bytes, _))| {
            let meta_info = cached_hits[idx].take().unwrap_or_default();
            ModFile {
                name,
                enabled,
                bytes,
                mod_id: meta_info.mod_id,
                provides: meta_info.provides,
                display_name: meta_info.display_name,
                version: meta_info.version,
                description: meta_info.description,
                loaders: meta_info.loaders,
            }
        })
        .collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalModMatch {
    Enabled(String),
    Disabled(String),
}

fn norm_mod_token(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn expand_mod_aliases(norm: &str) -> Vec<String> {
    let mut keys = Vec::new();
    if norm.is_empty() {
        return keys;
    }
    keys.push(norm.to_string());
    const GROUPS: &[&[&str]] = &[
        &["fabricapi", "fabric", "fabricapibase"],
        &["qsl", "qfapi", "quiltbase", "quiltedfabricapi"],
        &["architecturyapi", "architectury"],
        &["clothconfig", "clothconfig2"],
        &["owolib", "owo"],
        &["yacl", "yetanotherconfiglib", "yetanotherconfiglibv3"],
        &["moonlight", "selene"],
        &["cardinalcomponentsapi", "cardinalcomponents", "cardinalcomponentsbase"],
        &["curioscontinuation", "curios"],
        &["geckolib", "geckolib3", "geckolib4"],
    ];
    for group in GROUPS {
        if group.contains(&norm) {
            for &alias in *group {
                if !keys.iter().any(|k| k == alias) {
                    keys.push(alias.to_string());
                }
            }
        }
    }
    keys
}

fn filename_stem_before_version(name: &str) -> &str {
    let base = name
        .strip_suffix(".disabled")
        .unwrap_or(name)
        .strip_suffix(".jar")
        .unwrap_or(name);
    let bytes = base.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if matches!(b, b'-' | b'_' | b'+') {
            if let Some(&next) = bytes.get(idx + 1) {
                if next.is_ascii_digit() {
                    return &base[..idx];
                }
            }
        }
    }
    base
}

/// 检查目标实例的已扫描模组列表中是否已存在目标前置模组。
pub fn find_local_mod_match(mods: &[ModFile], slug: &str, title: Option<&str>) -> Option<LocalModMatch> {
    let mut wanted = expand_mod_aliases(&norm_mod_token(slug));
    if let Some(t) = title {
        let tn = norm_mod_token(t);
        if tn.len() >= 4 {
            for k in expand_mod_aliases(&tn) {
                if !wanted.iter().any(|w| w == &k) {
                    wanted.push(k);
                }
            }
        }
    }
    if wanted.is_empty() {
        return None;
    }

    let matches_mod = |m: &ModFile| -> bool {
        if let Some(mid) = &m.mod_id {
            for k in expand_mod_aliases(&norm_mod_token(mid)) {
                if wanted.contains(&k) {
                    return true;
                }
            }
        }
        for p in &m.provides {
            for k in expand_mod_aliases(&norm_mod_token(p)) {
                if wanted.contains(&k) {
                    return true;
                }
            }
        }
        if let Some(dn) = &m.display_name {
            let dn_norm = norm_mod_token(dn);
            if dn_norm.len() >= 4 && wanted.contains(&dn_norm) {
                return true;
            }
        }
        let stem_norm = norm_mod_token(filename_stem_before_version(&m.name));
        if stem_norm.len() >= 4 {
            for k in expand_mod_aliases(&stem_norm) {
                if wanted.contains(&k) {
                    return true;
                }
            }
        }
        false
    };

    if let Some(enabled) = mods.iter().find(|m| m.enabled && matches_mod(m)) {
        return Some(LocalModMatch::Enabled(enabled.name.clone()));
    }
    if let Some(disabled) = mods.iter().find(|m| !m.enabled && matches_mod(m)) {
        return Some(LocalModMatch::Disabled(disabled.name.clone()));
    }
    None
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
                    out.mod_id = out.mod_id.clone().or_else(|| clean_opt(item.get("modId").and_then(|v| v.as_str())));
                    out.display_name = out
                        .display_name
                        .clone()
                        .or_else(|| clean_opt(item.get("displayName").and_then(|v| v.as_str())));
                    out.version = out.version.clone().or_else(|| clean_opt(item.get("version").and_then(|v| v.as_str())));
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
            out.mod_id = out.mod_id.or_else(|| clean_opt(ql.and_then(|q| q.get("id")).and_then(|x| x.as_str())));
            out.version = out.version.or_else(|| clean_opt(ql.and_then(|q| q.get("version")).and_then(|x| x.as_str())));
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
    // 收集 Jar-in-Jar（META-INF/jars/*.jar）内嵌子模组提供的 mod_id，避免误报缺失前置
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
    let mut enabled_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut disabled_map: std::collections::HashMap<String, String> = std::collections::HashMap::new();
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
            for alias in expand_mod_aliases(&norm) {
                tokens.push(alias);
            }
        }
        for p in &meta.provides {
            let norm = norm_mod_token(p);
            tokens.push(p.to_ascii_lowercase());
            tokens.push(norm.clone());
            for alias in expand_mod_aliases(&norm) {
                tokens.push(alias);
            }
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

    let mut missing_by_key: std::collections::BTreeMap<String, MissingModDep> = std::collections::BTreeMap::new();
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

pub fn set_mod_enabled(game_dir: &Path, name: &str, enabled: bool) -> std::io::Result<()> {
    let file = safe_file_name(name).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法文件名"))?;
    let jar = if let Some(base) = file.strip_suffix(".jar.disabled") {
        format!("{base}.jar")
    } else if file.ends_with(".jar") {
        file.to_string()
    } else {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "只能切换 .jar 模组"));
    };
    let mods = game_dir.join("mods");
    let on = mods.join(&jar);
    let off = mods.join(format!("{jar}.disabled"));
    if enabled {
        if off.is_file() && !on.exists() {
            fs::rename(&off, &on)?;
        }
    } else if on.is_file() && !off.exists() {
        fs::rename(&on, &off)?;
    }
    Ok(())
}

pub fn delete_mod(game_dir: &Path, name: &str) -> std::io::Result<()> {
    let file = safe_file_name(name).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法文件名"))?;
    let jar = if let Some(base) = file.strip_suffix(".jar.disabled") {
        format!("{base}.jar")
    } else if file.ends_with(".jar") {
        file.to_string()
    } else {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "只能删除 .jar 模组"));
    };
    let mods = game_dir.join("mods");
    let mut removed = false;
    for path in [mods.join(&jar), mods.join(format!("{jar}.disabled"))] {
        if path.is_file() {
            fs::remove_file(&path)?;
            removed = true;
        }
    }
    if !removed {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "模组文件不存在"));
    }
    Ok(())
}

/// 将用户选择的本地 `.jar` 复制到实例 `mods/` 目录。
pub fn install_local_mods(game_dir: &Path, paths: &[PathBuf]) -> std::io::Result<usize> {
    let mods_dir = game_dir.join("mods");
    fs::create_dir_all(&mods_dir)?;
    let mut copied = 0;
    for src in paths {
        if !src.is_file() {
            continue;
        }
        let Some(raw_name) = src.file_name().and_then(|s| s.to_str()) else { continue };
        let Some(name) = safe_file_name(raw_name) else { continue };
        if !name.to_ascii_lowercase().ends_with(".jar") {
            continue;
        }
        fs::copy(src, mods_dir.join(name))?;
        copied += 1;
    }
    Ok(copied)
}

pub fn sha1_of_mod(game_dir: &Path, name: &str) -> std::io::Result<Option<String>> {
    let Some(file) = safe_file_name(name) else { return Ok(None) };
    let mods = game_dir.join("mods");
    let path = [mods.join(file), mods.join(format!("{file}.disabled"))]
        .into_iter()
        .find(|p| p.is_file());
    let Some(path) = path else { return Ok(None) };
    let mut f = fs::File::open(path)?;
    let mut h = Sha1::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(Some(hex::encode(h.finalize())))
}

/// 计算实例内模组的 CurseForge MurmurHash2 指纹。
pub fn murmur2_of_mod(game_dir: &Path, name: &str) -> std::io::Result<Option<u32>> {
    let Some(file) = safe_file_name(name) else { return Ok(None) };
    let mods = game_dir.join("mods");
    let path = [mods.join(file), mods.join(format!("{file}.disabled"))]
        .into_iter()
        .find(|p| p.is_file());
    let Some(path) = path else { return Ok(None) };
    crate::resources::curseforge::murmur2_fingerprint_file(&path).map(Some)
}

/// 将拖拽上传的二进制文件内容安全写入实例对应内容子目录（mods / resourcepacks / shaderpacks）。
pub fn install_dropped_bytes(
    game_dir: &Path,
    category: &str,
    file_name: &str,
    bytes: &[u8],
) -> std::io::Result<String> {
    let Some(safe) = safe_file_name(file_name) else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "文件名不合法",
        ));
    };
    let lower = safe.to_ascii_lowercase();
    let (subdir, ok_ext) = match category {
        "mods" => ("mods", lower.ends_with(".jar")),
        "resourcepacks" => ("resourcepacks", lower.ends_with(".zip")),
        "shaderpacks" => ("shaderpacks", lower.ends_with(".zip")),
        _ => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "不支持的目标分类",
            ));
        }
    };
    if !ok_ext {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("文件格式与目标分类不匹配：{safe}"),
        ));
    }
    let dir = game_dir.join(subdir);
    fs::create_dir_all(&dir)?;
    fs::write(dir.join(safe), bytes)?;
    Ok(safe.to_string())
}

pub fn list_named_files(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else { return out };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        out.push(name);
    }
    out.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    out
}

/* ---------------- 资源包启停与优先级（options.txt） ---------------- */

pub fn read_enabled_resourcepacks(game_dir: &Path) -> Vec<String> {
    let Ok(text) = fs::read_to_string(game_dir.join("options.txt")) else {
        return Vec::new();
    };
    let Some(line) = text.lines().find(|l| l.starts_with("resourcePacks:")) else {
        return Vec::new();
    };
    let raw = line.trim_start_matches("resourcePacks:").trim();
    let Ok(arr) = serde_json::from_str::<Vec<String>>(raw) else {
        return Vec::new();
    };
    arr.into_iter()
        .filter_map(|item| item.strip_prefix("file/").map(str::to_string))
        .rev() // options.txt 靠后者优先级更高，反转使 UI 顶部为最高优先级
        .collect()
}

pub fn write_enabled_resourcepacks(game_dir: &Path, enabled_top_first: &[String]) -> std::io::Result<()> {
    let mut entries = vec!["vanilla".to_string()];
    for name in enabled_top_first.iter().rev() {
        if let Some(safe) = safe_file_name(name) {
            entries.push(format!("file/{safe}"));
        }
    }
    let val = serde_json::to_string(&entries).unwrap_or_else(|_| "[\"vanilla\"]".into());
    let new_line = format!("resourcePacks:{val}");
    let path = game_dir.join("options.txt");
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = existing.lines().map(str::to_string).collect();
    if let Some(pos) = lines.iter().position(|l| l.starts_with("resourcePacks:")) {
        lines[pos] = new_line;
    } else {
        lines.push(new_line);
    }
    fs::create_dir_all(game_dir)?;
    fs::write(path, format!("{}\n", lines.join("\n")))?;
    Ok(())
}

pub fn list_resourcepacks(game_dir: &Path) -> Vec<ResourcePackInfo> {
    let files = list_named_files(&game_dir.join("resourcepacks"));
    let enabled = read_enabled_resourcepacks(game_dir);
    let mut out = Vec::new();
    for name in &enabled {
        if files.iter().any(|f| f == name) {
            out.push(ResourcePackInfo { name: name.clone(), enabled: true });
        }
    }
    for name in files {
        if !enabled.iter().any(|e| e == &name) {
            out.push(ResourcePackInfo { name, enabled: false });
        }
    }
    out
}

/* ---------------- 光影启停（config/iris.properties & optionsshaders.txt） ---------------- */

pub fn read_active_shader(game_dir: &Path) -> Option<String> {
    if let Ok(text) = fs::read_to_string(game_dir.join("config").join("iris.properties")) {
        let mut enabled = true;
        let mut pack: Option<String> = None;
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("enableShaders=") {
                enabled = v.trim() != "false";
            } else if let Some(v) = line.strip_prefix("shaderPack=") {
                let v = v.trim();
                if !v.is_empty() && v != "(internal)" && v != "OFF" {
                    pack = Some(v.to_string());
                }
            }
        }
        if enabled && pack.is_some() {
            return pack;
        }
    }
    if let Ok(text) = fs::read_to_string(game_dir.join("optionsshaders.txt")) {
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("shaderPack=") {
                let v = v.trim();
                if !v.is_empty() && v != "(internal)" && v != "OFF" {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

pub fn set_active_shader(game_dir: &Path, name: Option<&str>) -> std::io::Result<()> {
    let chosen = match name {
        Some(n) if !n.trim().is_empty() => Some(
            safe_file_name(n)
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法光影文件名"))?
                .to_string(),
        ),
        _ => None,
    };
    let iris_path = game_dir.join("config").join("iris.properties");
    fs::create_dir_all(iris_path.parent().unwrap())?;
    let existing = fs::read_to_string(&iris_path).unwrap_or_default();
    let mut lines: Vec<String> = existing
        .lines()
        .filter(|l| !l.starts_with("shaderPack=") && !l.starts_with("enableShaders="))
        .map(str::to_string)
        .collect();
    if let Some(pack) = &chosen {
        lines.push(format!("shaderPack={pack}"));
        lines.push("enableShaders=true".into());
    } else {
        lines.push("shaderPack=".into());
        lines.push("enableShaders=false".into());
    }
    fs::write(iris_path, format!("{}\n", lines.join("\n")))?;

    let opt_path = game_dir.join("optionsshaders.txt");
    if opt_path.is_file() {
        let old = fs::read_to_string(&opt_path).unwrap_or_default();
        let mut opt_lines: Vec<String> = old
            .lines()
            .filter(|l| !l.starts_with("shaderPack="))
            .map(str::to_string)
            .collect();
        opt_lines.push(format!("shaderPack={}", chosen.as_deref().unwrap_or("OFF")));
        fs::write(opt_path, format!("{}\n", opt_lines.join("\n")))?;
    }
    Ok(())
}

pub fn list_shaders(game_dir: &Path) -> Vec<ShaderInfo> {
    let active = read_active_shader(game_dir);
    list_named_files(&game_dir.join("shaderpacks"))
        .into_iter()
        .map(|name| ShaderInfo {
            enabled: active.as_deref() == Some(&name),
            name,
        })
        .collect()
}

/* ---------------- 截图预览与删除 ---------------- */

pub fn read_screenshot_data_url(game_dir: &Path, name: &str) -> std::io::Result<String> {
    let safe = safe_file_name(name).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法截图文件名"))?;
    let lower = safe.to_ascii_lowercase();
    let mime = if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "仅支持 PNG/JPG 截图"));
    };
    let path = game_dir.join("screenshots").join(safe);
    let meta = fs::metadata(&path)?;
    if meta.len() > 20 * 1024 * 1024 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "截图超过 20MB 限制"));
    }
    let bytes = fs::read(&path)?;
    Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)))
}

pub fn delete_screenshot(game_dir: &Path, name: &str) -> std::io::Result<()> {
    let safe = safe_file_name(name).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法截图文件名"))?;
    let path = game_dir.join("screenshots").join(safe);
    if !path.is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "截图不存在"));
    }
    fs::remove_file(path)
}

/* ---------------- 存档与服务器 ---------------- */

pub fn list_saves(game_dir: &Path) -> Vec<SaveInfo> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(game_dir.join("saves")) else {
        return out;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_dir() {
            continue;
        }
        let folder = entry.file_name().to_string_lossy().to_string();
        let level = entry.path().join("level.dat");
        let name = read_level_name(&level).unwrap_or_else(|| folder.clone());
        let modified_secs = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        out.push(SaveInfo { folder, name, modified_secs });
    }
    out.sort_by(|a, b| b.modified_secs.cmp(&a.modified_secs));
    out
}

pub fn delete_save(game_dir: &Path, folder: &str) -> std::io::Result<()> {
    let name = safe_file_name(folder).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法存档名"))?;
    let path = game_dir.join("saves").join(name);
    if !path.is_dir() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "存档不存在"));
    }
    fs::remove_dir_all(path)
}

/// 把存档目录复制到实例的 `backups/`，目录名带时间。
pub fn backup_save(instance_dir: &Path, game_dir: &Path, folder: &str) -> std::io::Result<PathBuf> {
    let name = safe_file_name(folder).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法存档名"))?;
    let src = game_dir.join("saves").join(name);
    if !src.is_dir() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "存档不存在"));
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let dest = instance_dir.join("backups").join(format!("{name}-{stamp}"));
    copy_dir(&src, &dest)?;
    Ok(dest)
}

fn copy_dir(src: &Path, dest: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let to = dest.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerEntry {
    pub name: String,
    pub ip: String,
}

pub fn list_servers(game_dir: &Path) -> Vec<ServerEntry> {
    let path = game_dir.join("servers.dat");
    let Ok(file) = fs::File::open(path) else { return Vec::new() };
    let mut dec = flate2::read::GzDecoder::new(file);
    let mut data = Vec::new();
    if dec.read_to_end(&mut data).is_err() {
        return Vec::new();
    }
    servers_from_nbt(&data).unwrap_or_default()
}

pub fn save_servers(game_dir: &Path, servers: &[ServerEntry]) -> std::io::Result<()> {
    let raw = servers_to_nbt(servers);
    let path = game_dir.join("servers.dat");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = fs::File::create(path)?;
    let mut enc = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    std::io::Write::write_all(&mut enc, &raw)?;
    enc.finish()?;
    Ok(())
}

pub fn servers_to_nbt(servers: &[ServerEntry]) -> Vec<u8> {
    let mut buf = vec![10, 0, 0];
    buf.push(9);
    write_nbt_str(&mut buf, "servers");
    buf.push(10);
    buf.extend_from_slice(&(servers.len() as i32).to_be_bytes());
    for server in servers {
        write_string_tag(&mut buf, "name", &server.name);
        write_string_tag(&mut buf, "ip", &server.ip);
        buf.push(0);
    }
    buf.push(0);
    buf
}

pub fn servers_from_nbt(data: &[u8]) -> Option<Vec<ServerEntry>> {
    if data.first().copied() != Some(10) {
        return None;
    }
    let mut i = 1usize;
    let _ = read_string(data, &mut i)?;
    find_server_list(data, &mut i)
}

fn find_server_list(data: &[u8], i: &mut usize) -> Option<Vec<ServerEntry>> {
    loop {
        if *i >= data.len() {
            return None;
        }
        let tag = data[*i];
        *i += 1;
        if tag == 0 {
            return None;
        }
        let name = read_string(data, i)?;
        if tag == 9 && name == "servers" {
            let elem = *data.get(*i)?;
            *i += 1;
            let n = read_i32(data, i)?;
            if elem != 10 {
                return None;
            }
            let mut out = Vec::new();
            for _ in 0..n {
                out.push(read_server_compound(data, i)?);
            }
            return Some(out);
        }
        if tag == 10 {
            if let Some(found) = find_server_list(data, i) {
                return Some(found);
            }
            continue;
        }
        skip_payload(tag, data, i)?;
    }
}

fn read_server_compound(data: &[u8], i: &mut usize) -> Option<ServerEntry> {
    let mut name = String::new();
    let mut ip = String::new();
    loop {
        let tag = *data.get(*i)?;
        *i += 1;
        if tag == 0 {
            break;
        }
        let key = read_string(data, i)?;
        if tag == 8 {
            let value = read_string(data, i)?;
            if key == "name" {
                name = value;
            } else if key == "ip" {
                ip = value;
            }
        } else if tag == 10 {
            let _ = find_server_list(data, i);
        } else {
            skip_payload(tag, data, i)?;
        }
    }
    if ip.is_empty() {
        None
    } else {
        if name.is_empty() {
            name = ip.clone();
        }
        Some(ServerEntry { name, ip })
    }
}

fn write_nbt_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    buf.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    buf.extend_from_slice(bytes);
}

fn write_string_tag(buf: &mut Vec<u8>, name: &str, value: &str) {
    buf.push(8);
    write_nbt_str(buf, name);
    write_nbt_str(buf, value);
}

pub fn read_level_name(path: &Path) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let mut dec = flate2::read::GzDecoder::new(file);
    let mut data = Vec::new();
    dec.read_to_end(&mut data).ok()?;
    level_name_from_nbt(&data)
}

pub fn level_name_from_nbt(data: &[u8]) -> Option<String> {
    if data.first().copied() != Some(10) {
        return None;
    }
    let mut i = 1usize;
    let _ = read_string(data, &mut i)?;
    find_level_name(data, &mut i)
}

fn find_level_name(data: &[u8], i: &mut usize) -> Option<String> {
    loop {
        if *i >= data.len() {
            return None;
        }
        let tag = data[*i];
        *i += 1;
        if tag == 0 {
            return None;
        }
        let name = read_string(data, i)?;
        if tag == 8 && name == "LevelName" {
            return Some(read_string(data, i)?);
        }
        if tag == 10 {
            if let Some(found) = find_level_name(data, i) {
                return Some(found);
            }
            continue;
        }
        skip_payload(tag, data, i)?;
    }
}

fn skip_payload(tag: u8, data: &[u8], i: &mut usize) -> Option<()> {
    match tag {
        1 => *i += 1,
        2 => *i += 2,
        3 | 5 => *i += 4,
        4 | 6 => *i += 8,
        7 => {
            let n = read_i32(data, i)? as usize;
            *i += n;
        }
        8 => {
            let _ = read_string(data, i)?;
        }
        9 => {
            let elem = *data.get(*i)?;
            *i += 1;
            let n = read_i32(data, i)?;
            for _ in 0..n {
                if elem == 0 {
                    break;
                }
                if elem == 10 {
                    find_level_name(data, i);
                } else {
                    skip_payload(elem, data, i)?;
                }
            }
        }
        11 => {
            let n = read_i32(data, i)? as usize;
            *i += n.saturating_mul(4);
        }
        12 => {
            let n = read_i32(data, i)? as usize;
            *i += n.saturating_mul(8);
        }
        _ => return None,
    }
    if *i > data.len() {
        None
    } else {
        Some(())
    }
}

fn read_i32(data: &[u8], i: &mut usize) -> Option<i32> {
    let b = data.get(*i..*i + 4)?;
    *i += 4;
    Some(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn read_string(data: &[u8], i: &mut usize) -> Option<String> {
    let b = data.get(*i..*i + 2)?;
    let n = u16::from_be_bytes([b[0], b[1]]) as usize;
    *i += 2;
    let bytes = data.get(*i..*i + n)?;
    *i += n;
    Some(String::from_utf8_lossy(bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_level_name_inside_data_compound() {
        let world = "柚子小镇".as_bytes();
        let mut nbt = vec![10, 0, 0];
        nbt.push(10);
        nbt.extend_from_slice(&4u16.to_be_bytes());
        nbt.extend_from_slice(b"Data");
        nbt.push(8);
        nbt.extend_from_slice(&9u16.to_be_bytes());
        nbt.extend_from_slice(b"LevelName");
        nbt.extend_from_slice(&(world.len() as u16).to_be_bytes());
        nbt.extend_from_slice(world);
        nbt.push(0);
        nbt.push(0);
        assert_eq!(level_name_from_nbt(&nbt).as_deref(), Some("柚子小镇"));
    }

    #[test]
    fn deletes_named_jar_and_rejects_path_escape() {
        let dir = std::env::temp_dir().join(format!("pomelo-mod-del-{}", std::process::id()));
        let mods = dir.join("mods");
        fs::create_dir_all(&mods).unwrap();
        fs::write(mods.join("keep.jar"), b"a").unwrap();
        fs::write(mods.join("gone.jar.disabled"), b"b").unwrap();
        delete_mod(&dir, "gone.jar").unwrap();
        assert!(!mods.join("gone.jar").exists());
        assert!(!mods.join("gone.jar.disabled").exists());
        assert!(mods.join("keep.jar").is_file());
        assert!(delete_mod(&dir, "../keep.jar").is_err());
        assert!(safe_file_name("C:evil.jar").is_none());
        assert!(mods.join("keep.jar").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resourcepack_and_shader_roundtrip() {
        let dir = std::env::temp_dir().join(format!("pomelo-rp-sh-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("resourcepacks")).unwrap();
        fs::create_dir_all(dir.join("shaderpacks")).unwrap();
        fs::write(dir.join("resourcepacks").join("a.zip"), b"a").unwrap();
        fs::write(dir.join("resourcepacks").join("b.zip"), b"b").unwrap();
        fs::write(dir.join("options.txt"), "fov:70.0\n").unwrap();

        write_enabled_resourcepacks(&dir, &["b.zip".into(), "a.zip".into()]).unwrap();
        let list = list_resourcepacks(&dir);
        assert_eq!(list[0], ResourcePackInfo { name: "b.zip".into(), enabled: true });
        assert_eq!(list[1], ResourcePackInfo { name: "a.zip".into(), enabled: true });
        assert!(fs::read_to_string(dir.join("options.txt")).unwrap().contains("fov:70.0"));

        fs::write(dir.join("shaderpacks").join("bsl.zip"), b"s").unwrap();
        set_active_shader(&dir, Some("bsl.zip")).unwrap();
        assert_eq!(read_active_shader(&dir).as_deref(), Some("bsl.zip"));
        set_active_shader(&dir, None).unwrap();
        assert_eq!(read_active_shader(&dir), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn servers_dat_roundtrip() {
        let raw = servers_to_nbt(&[
            ServerEntry { name: "柚子".into(), ip: "mc.example:25565".into() },
            ServerEntry { name: "本地".into(), ip: "127.0.0.1".into() },
        ]);
        let list = servers_from_nbt(&raw).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "柚子");
        assert_eq!(list[1].ip, "127.0.0.1");
    }

    #[test]
    fn inspects_fabric_and_forge_mod_jars() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("pomelo-mod-meta-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mods = dir.join("mods");
        fs::create_dir_all(&mods).unwrap();

        let write_jar = |fname: &str, entry: &str, body: &str| {
            let f = fs::File::create(mods.join(fname)).unwrap();
            let mut zip = zip::ZipWriter::new(f);
            zip.start_file(entry, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
            zip.finish().unwrap();
        };

        write_jar(
            "sodium.jar",
            "fabric.mod.json",
            r#"{"id":"sodium","name":"Sodium","version":"0.6.13","description":"Fast renderer"}"#,
        );
        write_jar(
            "jei.jar",
            "META-INF/mods.toml",
            "[[mods]]\nmodId=\"jei\"\ndisplayName=\"Just Enough Items\"\nversion=\"15.2.0\"",
        );
        write_jar(
            "neo.jar.disabled",
            "META-INF/neoforge.mods.toml",
            "[[mods]]\nmodId=\"mekanism\"\ndisplayName=\"Mekanism\"\nversion=\"10.7.0\"",
        );

        let listed = list_mods(&dir);
        assert_eq!(listed.len(), 3);
        let jei = listed.iter().find(|m| m.name == "jei.jar").unwrap();
        assert_eq!(jei.display_name.as_deref(), Some("Just Enough Items"));
        assert_eq!(jei.loaders, vec!["forge"]);

        let neo = listed.iter().find(|m| m.name == "neo.jar").unwrap();
        assert!(!neo.enabled);
        assert_eq!(neo.mod_id.as_deref(), Some("mekanism"));
        assert_eq!(neo.loaders, vec!["neoforge"]);

        let sod = listed.iter().find(|m| m.name == "sodium.jar").unwrap();
        assert_eq!(sod.version.as_deref(), Some("0.6.13"));
        assert_eq!(sod.loaders, vec!["fabric"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_installed_and_disabled_dependency_mods() {
        let mods = vec![
            ModFile {
                name: "fabric-api-0.105.0+1.21.1.jar".into(),
                enabled: true,
                bytes: 100,
                mod_id: Some("fabric-api".into()),
                provides: vec!["fabric".into()],
                display_name: Some("Fabric API".into()),
                version: Some("0.105.0".into()),
                description: None,
                loaders: vec!["fabric".into()],
            },
            ModFile {
                name: "architectury-13.0.8-fabric.jar".into(),
                enabled: true,
                bytes: 100,
                mod_id: Some("architectury".into()),
                provides: vec![],
                display_name: Some("Architectury".into()),
                version: Some("13.0.8".into()),
                description: None,
                loaders: vec!["fabric".into()],
            },
            ModFile {
                name: "yet_another_config_lib_v3-3.6.1.jar".into(),
                enabled: false,
                bytes: 100,
                mod_id: Some("yet_another_config_lib_v3".into()),
                provides: vec![],
                display_name: Some("YetAnotherConfigLib".into()),
                version: Some("3.6.1".into()),
                description: None,
                loaders: vec!["fabric".into()],
            },
        ];

        assert_eq!(
            find_local_mod_match(&mods, "fabric-api", Some("Fabric API")),
            Some(LocalModMatch::Enabled("fabric-api-0.105.0+1.21.1.jar".into()))
        );
        assert_eq!(
            find_local_mod_match(&mods, "architectury-api", Some("Architectury API")),
            Some(LocalModMatch::Enabled("architectury-13.0.8-fabric.jar".into()))
        );
        assert_eq!(
            find_local_mod_match(&mods, "yacl", Some("YetAnotherConfigLib")),
            Some(LocalModMatch::Disabled("yet_another_config_lib_v3-3.6.1.jar".into()))
        );
        assert_eq!(
            find_local_mod_match(&mods, "cloth-config", Some("Cloth Config API")),
            None
        );
    }

    #[test]
    fn detects_missing_and_disabled_mod_deps_and_respects_nested_jars() {
        use std::io::Write;
        let root = std::env::temp_dir().join(format!("pomelo-preflight-{}", std::process::id()));
        let mods = root.join("mods");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&mods).unwrap();

        let make_jar = |path: &Path, entries: &[(&str, &[u8])]| {
            let file = fs::File::create(path).unwrap();
            let mut z = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            for (name, data) in entries {
                z.start_file(*name, opts).unwrap();
                z.write_all(data).unwrap();
            }
            z.finish().unwrap();
        };

        let mut nested_buf = std::io::Cursor::new(Vec::new());
        {
            let mut nz = zip::ZipWriter::new(&mut nested_buf);
            nz.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
            nz.write_all(br#"{"id":"embedded-lib","version":"1.0.0"}"#).unwrap();
            nz.finish().unwrap();
        }
        make_jar(
            &mods.join("cool-mod.jar"),
            &[
                (
                    "fabric.mod.json",
                    br#"{"id":"cool-mod","name":"Cool Mod","depends":{"minecraft":">=1.21","fabricloader":">=0.16","cloth-config":"*","architectury":"*","embedded-lib":"*"}}"#,
                ),
                ("META-INF/jars/embedded-lib.jar", nested_buf.get_ref()),
            ],
        );
        make_jar(
            &mods.join("cloth-config-15.0.jar.disabled"),
            &[("fabric.mod.json", br#"{"id":"cloth-config","version":"15.0"}"#)],
        );

        let missing = check_missing_mod_deps(&root, "fabric");
        assert_eq!(missing.len(), 2);
        let arch = missing.iter().find(|m| m.dep_id == "architectury").unwrap();
        assert_eq!(arch.disabled_file, None);
        assert_eq!(arch.required_by, vec!["Cool Mod".to_string()]);

        let cloth = missing.iter().find(|m| m.dep_id == "cloth-config").unwrap();
        assert_eq!(cloth.disabled_file.as_deref(), Some("cloth-config-15.0.jar.disabled"));

        let _ = fs::remove_dir_all(&root);
    }
}
