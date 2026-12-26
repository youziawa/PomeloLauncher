//! 模组列表扫描、别名匹配、启停/删除、本地/拖拽导入与哈希指纹计算。

use super::jar_meta::{inspect_mod_jar, JarModMeta};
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalModMatch {
    Enabled(String),
    Disabled(String),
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

pub(crate) fn norm_mod_token(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub(crate) fn expand_mod_aliases(norm: &str) -> Vec<String> {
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

pub fn set_mod_enabled(game_dir: &Path, name: &str, enabled: bool) -> std::io::Result<()> {
    let file = safe_file_name(name)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法文件名"))?;
    let jar = if let Some(base) = file.strip_suffix(".jar.disabled") {
        format!("{base}.jar")
    } else if file.ends_with(".jar") {
        file.to_string()
    } else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "只能切换 .jar 模组",
        ));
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
    let file = safe_file_name(name)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法文件名"))?;
    let jar = if let Some(base) = file.strip_suffix(".jar.disabled") {
        format!("{base}.jar")
    } else if file.ends_with(".jar") {
        file.to_string()
    } else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "只能删除 .jar 模组",
        ));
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
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "模组文件不存在",
        ));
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

fn resolve_dropped_target(category: &str, file_name: &str) -> std::io::Result<(&'static str, String)> {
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
    Ok((subdir, safe.to_string()))
}

/// 将拖拽上传的二进制文件内容安全写入实例对应内容子目录（mods / resourcepacks / shaderpacks）。
pub fn install_dropped_bytes(
    game_dir: &Path,
    category: &str,
    file_name: &str,
    bytes: &[u8],
) -> std::io::Result<String> {
    let (subdir, safe) = resolve_dropped_target(category, file_name)?;
    let dir = game_dir.join(subdir);
    fs::create_dir_all(&dir)?;
    fs::write(dir.join(&safe), bytes)?;
    Ok(safe)
}

/// 将本地拖入的文件直接复制到实例对应内容子目录（零内存拷贝，支持大资源包/光影包）。
pub fn install_dropped_file(
    game_dir: &Path,
    category: &str,
    src: &Path,
) -> std::io::Result<String> {
    if !src.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("找不到文件：{}", src.display()),
        ));
    }
    let file_name = src
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "文件名不合法"))?;
    let (subdir, safe) = resolve_dropped_target(category, file_name)?;
    let dir = game_dir.join(subdir);
    fs::create_dir_all(&dir)?;
    fs::copy(src, dir.join(&safe))?;
    Ok(safe)
}
