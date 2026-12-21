//! CurseForge `manifest.json` 与 MultiMC `mmc-pack.json` 整合包。
//! `.mrpack` 仍由 `mrpack` 模块处理。

use crate::error::{PomeloError, Result};
use serde::Deserialize;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackKind {
    Mrpack,
    Curse,
    MultiMc,
}

#[derive(Debug, Clone)]
pub struct CurseFileRef {
    pub project_id: i64,
    pub file_id: i64,
}

#[derive(Debug, Clone)]
pub struct CursePack {
    pub name: String,
    pub minecraft: String,
    pub loader: String,
    pub loader_version: Option<String>,
    pub overrides: String,
    pub files: Vec<CurseFileRef>,
}

#[derive(Debug, Clone)]
pub struct MultiPack {
    pub name: String,
    pub minecraft: String,
    pub loader: String,
    pub loader_version: Option<String>,
}

pub fn sniff(pack: &Path) -> Result<PackKind> {
    let file = File::open(pack)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| PomeloError::Verify(e.to_string()))?;
    let mut names = Vec::new();
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| PomeloError::Verify(e.to_string()))?;
        names.push(entry.name().replace('\\', "/"));
    }
    if names.iter().any(|n| n == "modrinth.index.json") {
        return Ok(PackKind::Mrpack);
    }
    if names.iter().any(|n| n == "manifest.json" || n.ends_with("/manifest.json")) {
        return Ok(PackKind::Curse);
    }
    if names.iter().any(|n| n == "mmc-pack.json" || n.ends_with("/mmc-pack.json")) {
        return Ok(PackKind::MultiMc);
    }
    Err(PomeloError::NotFound("这个压缩包不是 Modrinth、CurseForge 或 MultiMC 整合包".into()))
}

pub fn read_curse(pack: &Path) -> Result<CursePack> {
    let json = read_named(pack, "manifest.json")?;
    parse_curse(&json)
}

pub fn read_multi(pack: &Path) -> Result<MultiPack> {
    let json = read_named(pack, "mmc-pack.json")?;
    let mut parsed = parse_multi(&json)?;
    if let Ok(cfg) = read_named(pack, "instance.cfg") {
        if let Some(name) = cfg.lines().find_map(|line| line.strip_prefix("name=")) {
            let name = name.trim();
            if !name.is_empty() {
                parsed.name = name.to_string();
            }
        }
    }
    if parsed.name.is_empty() {
        parsed.name = pack
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("MultiMC")
            .to_string();
    }
    Ok(parsed)
}

fn read_named(pack: &Path, wanted: &str) -> Result<String> {
    let file = File::open(pack)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| PomeloError::Verify(e.to_string()))?;
    let mut found = None;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| PomeloError::Verify(e.to_string()))?;
        let name = entry.name().replace('\\', "/");
        if name == wanted || name.ends_with(&format!("/{wanted}")) {
            found = Some(i);
            break;
        }
    }
    let index = found.ok_or_else(|| PomeloError::NotFound(format!("整合包里没有 {wanted}")))?;
    let mut entry = archive.by_index(index).map_err(|e| PomeloError::Verify(e.to_string()))?;
    let mut text = String::new();
    entry.read_to_string(&mut text)?;
    Ok(text)
}

pub fn parse_curse(json: &str) -> Result<CursePack> {
    let raw: RawCurse = serde_json::from_str(json)?;
    if raw
        .manifest_type
        .as_deref()
        .is_some_and(|kind| kind != "minecraftModpack" && kind != "MCBBS")
    {
        return Err(PomeloError::Verify("manifest.json 不是 Minecraft 整合包".into()));
    }
    let mut minecraft = raw.minecraft.version;
    if minecraft.is_empty() {
        if let Some(game) = raw.addons.iter().find(|a| a.id == "game") {
            minecraft = game.version.clone();
        }
    }
    if minecraft.is_empty() {
        return Err(PomeloError::Verify("整合包没有 Minecraft 版本".into()));
    }
    let chosen = raw
        .minecraft
        .mod_loaders
        .iter()
        .find(|l| l.primary)
        .or_else(|| raw.minecraft.mod_loaders.first());
    let (mut loader, mut loader_version) = match chosen {
        Some(item) => split_loader(&item.id),
        None => ("vanilla".into(), None),
    };
    if loader == "vanilla" {
        for addon in &raw.addons {
            let mapped = match addon.id.as_str() {
                "neoforge" => Some("neoforge"),
                "forge" => Some("forge"),
                "fabric" => Some("fabric"),
                "quilt" => Some("quilt"),
                _ => None,
            };
            if let Some(name) = mapped {
                loader = name.into();
                loader_version = (!addon.version.trim().is_empty()).then(|| addon.version.clone());
                break;
            }
        }
    }
    let files = raw
        .files
        .into_iter()
        .filter(|f| f.required && f.project_id > 0 && f.file_id > 0)
        .map(|f| CurseFileRef { project_id: f.project_id, file_id: f.file_id })
        .collect();
    let overrides = if raw.overrides.is_empty() { "overrides".into() } else { raw.overrides };
    let name = if raw.name.is_empty() { "CurseForge".into() } else { raw.name };
    Ok(CursePack { name, minecraft, loader, loader_version, overrides, files })
}

fn split_loader(id: &str) -> (String, Option<String>) {
    for (prefix, name) in [("neoforge-", "neoforge"), ("forge-", "forge"), ("fabric-", "fabric"), ("quilt-", "quilt")] {
        if let Some(ver) = id.trim().strip_prefix(prefix) {
            return (name.into(), Some(ver.to_string()));
        }
    }
    ("vanilla".into(), None)
}

#[derive(Deserialize)]
struct RawCurse {
    #[serde(default, rename = "manifestType")]
    manifest_type: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    overrides: String,
    #[serde(default)]
    minecraft: RawMc,
    #[serde(default)]
    addons: Vec<RawAddon>,
    #[serde(default)]
    files: Vec<RawCurseFile>,
}

#[derive(Default, Deserialize)]
struct RawMc {
    #[serde(default)]
    version: String,
    #[serde(default, rename = "modLoaders")]
    mod_loaders: Vec<RawLoader>,
}

#[derive(Deserialize)]
struct RawAddon {
    id: String,
    #[serde(default)]
    version: String,
}

#[derive(Deserialize)]
struct RawLoader {
    id: String,
    #[serde(default)]
    primary: bool,
}

#[derive(Deserialize)]
struct RawCurseFile {
    #[serde(default, rename = "projectID")]
    project_id: i64,
    #[serde(default, rename = "fileID")]
    file_id: i64,
    #[serde(default = "yes")]
    required: bool,
}

fn yes() -> bool { true }

#[derive(Deserialize)]
struct RawMulti {
    #[serde(default)]
    components: Vec<RawComponent>,
}

#[derive(Deserialize)]
struct RawComponent {
    uid: String,
    #[serde(default)]
    version: String,
}

pub fn parse_multi(json: &str) -> Result<MultiPack> {
    let raw: RawMulti = serde_json::from_str(json)?;
    let mut minecraft = String::new();
    let mut loader = "vanilla".to_string();
    let mut loader_version = None;
    for comp in raw.components {
        match comp.uid.as_str() {
            "net.minecraft" => minecraft = comp.version,
            "net.fabricmc.fabric-loader" => {
                loader = "fabric".into();
                loader_version = Some(comp.version);
            }
            "org.quiltmc.quilt-loader" => {
                loader = "quilt".into();
                loader_version = Some(comp.version);
            }
            "net.minecraftforge" => {
                loader = "forge".into();
                loader_version = Some(comp.version);
            }
            "net.neoforged" | "net.neoforged.neoforge" => {
                loader = "neoforge".into();
                loader_version = Some(comp.version);
            }
            _ => {}
        }
    }
    if minecraft.is_empty() {
        return Err(PomeloError::Verify("mmc-pack.json 没有 Minecraft 版本".into()));
    }
    Ok(MultiPack { name: String::new(), minecraft, loader, loader_version })
}

/// 把指定前缀下的文件解进游戏目录，返回提取文件数。
pub fn extract_prefixes(pack: &Path, game_dir: &Path, prefixes: &[&str]) -> Result<usize> {
    Ok(extract_prefixes_tracked(pack, game_dir, prefixes, false)?.len())
}

/// 把指定前缀下的文件解进游戏目录，并返回全部相对路径列表（兼容带顶层包裹目录的压缩包）。
pub fn extract_prefixes_tracked(
    pack: &Path,
    game_dir: &Path,
    prefixes: &[&str],
    preserve_existing_protected: bool,
) -> Result<Vec<String>> {
    let file = File::open(pack)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| PomeloError::Verify(e.to_string()))?;
    let mut extracted = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| PomeloError::Verify(e.to_string()))?;
        let name = entry.name().replace('\\', "/");
        let stripped = name.trim_start_matches('/');
        let rel = prefixes.iter().find_map(|prefix| {
            let clean = prefix.trim_matches('/');
            if clean.is_empty() {
                return None;
            }
            let direct = format!("{clean}/");
            if let Some(s) = stripped.strip_prefix(&direct) {
                return Some(s.to_string());
            }
            // 兼容带一层顶层包裹目录（如 `MyPack/overrides/...`）
            if let Some((_top, rest)) = stripped.split_once('/') {
                if let Some(s) = rest.strip_prefix(&direct) {
                    return Some(s.to_string());
                }
            }
            None
        });
        let Some(rel) = rel else { continue };
        if rel.is_empty() || rel.ends_with('/') {
            continue;
        }
        let Ok(safe) = crate::mrpack::safe_rel(&rel) else { continue };
        let norm_rel = safe.to_string_lossy().replace('\\', "/");
        let dest = game_dir.join(&safe);
        if preserve_existing_protected && crate::instance::is_protected_user_path(&norm_rel) && dest.exists() {
            continue;
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&dest)?;
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
        out.write_all(&buf)?;
        extracted.push(norm_rel);
    }
    Ok(extracted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_curse_forge_loader() {
        let json = r#"{
            "minecraft": { "version": "1.20.1", "modLoaders": [{ "id": "forge-47.3.0", "primary": true }] },
            "manifestType": "minecraftModpack",
            "manifestVersion": 1,
            "name": "柚子包",
            "overrides": "overrides",
            "files": [{ "projectID": 238222, "fileID": 4600000, "required": true }]
        }"#;
        let pack = parse_curse(json).unwrap();
        assert_eq!(pack.name, "柚子包");
        assert_eq!(pack.minecraft, "1.20.1");
        assert_eq!(pack.loader, "forge");
        assert_eq!(pack.loader_version.as_deref(), Some("47.3.0"));
        assert_eq!(pack.files.len(), 1);
    }

    #[test]
    fn parses_mcbbs_addons_loader() {
        let json = r#"{
            "manifestType": "MCBBS",
            "manifestVersion": 2,
            "name": "HMCL整合包",
            "addons": [
                { "id": "game", "version": "1.20.1" },
                { "id": "neoforge", "version": "21.1.72" }
            ],
            "files": []
        }"#;
        let pack = parse_curse(json).unwrap();
        assert_eq!(pack.name, "HMCL整合包");
        assert_eq!(pack.minecraft, "1.20.1");
        assert_eq!(pack.loader, "neoforge");
        assert_eq!(pack.loader_version.as_deref(), Some("21.1.72"));
    }

    #[test]
    fn parses_mmc_fabric() {
        let json = r#"{
            "formatVersion": 1,
            "components": [
                { "uid": "net.minecraft", "version": "1.21.1" },
                { "uid": "net.fabricmc.fabric-loader", "version": "0.16.9" }
            ]
        }"#;
        let pack = parse_multi(json).unwrap();
        assert_eq!(pack.minecraft, "1.21.1");
        assert_eq!(pack.loader, "fabric");
        assert_eq!(pack.loader_version.as_deref(), Some("0.16.9"));
    }
}
