//! Modrinth 公开的 `.mrpack` 格式（formatVersion 1）。
//! 只解析索引和 overrides，不依赖其他启动器的实现。

use crate::error::{PomeloError, Result};
use serde::Deserialize;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct MrIndex {
    pub name: String,
    pub minecraft: String,
    pub loader: String,
    pub loader_version: Option<String>,
    pub files: Vec<MrFile>,
}

#[derive(Debug, Clone)]
pub struct MrFile {
    pub path: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}

#[derive(Deserialize)]
struct RawIndex {
    #[serde(rename = "formatVersion")]
    format_version: u32,
    name: String,
    dependencies: std::collections::HashMap<String, String>,
    #[serde(default)]
    files: Vec<RawFile>,
}

#[derive(Deserialize)]
struct RawFile {
    path: String,
    hashes: std::collections::HashMap<String, String>,
    downloads: Vec<String>,
    #[serde(rename = "fileSize", default)]
    file_size: Option<u64>,
    #[serde(default)]
    env: Option<RawEnv>,
}

#[derive(Deserialize)]
struct RawEnv {
    #[serde(default)]
    client: String,
}

pub fn parse_index(json: &str) -> Result<MrIndex> {
    let raw: RawIndex = serde_json::from_str(json)?;
    if raw.format_version != 1 {
        return Err(PomeloError::Unsupported(format!("不认识的 mrpack 版本 {}", raw.format_version)));
    }
    let minecraft = raw.dependencies.get("minecraft").cloned().unwrap_or_default();
    if minecraft.is_empty() {
        return Err(PomeloError::NotFound("整合包没有 Minecraft 版本".into()));
    }
    let (loader, loader_version) = loader_of(&raw.dependencies);
    let mut files = Vec::new();
    for file in raw.files {
        if file.env.as_ref().map(|e| e.client == "unsupported").unwrap_or(false) {
            continue;
        }
        let Some(url) = file.downloads.into_iter().find(|u| u.starts_with("https://")) else {
            continue;
        };
        safe_rel(&file.path)?;
        files.push(MrFile {
            path: file.path,
            url,
            sha1: file.hashes.get("sha1").cloned(),
            size: file.file_size,
        });
    }
    Ok(MrIndex { name: raw.name, minecraft, loader, loader_version, files })
}

fn loader_of(deps: &std::collections::HashMap<String, String>) -> (String, Option<String>) {
    for (key, id) in [
        ("fabric-loader", "fabric"),
        ("quilt-loader", "quilt"),
        ("neoforge", "neoforge"),
        ("forge", "forge"),
    ] {
        if let Some(ver) = deps.get(key) {
            return (id.into(), Some(ver.clone()));
        }
    }
    ("vanilla".into(), None)
}

/// 把整合包内相对路径安全规范化为仅包含 `Normal` 组件的相对路径，彻底阻断 `..` 与 Windows 驱动器前缀（如 `C:foo`）。
pub fn safe_rel(path: &str) -> Result<PathBuf> {
    let norm = path.replace('\\', "/");
    let mut out = PathBuf::new();
    for comp in Path::new(&norm).components() {
        match comp {
            std::path::Component::Normal(seg) => {
                if seg.to_string_lossy().contains(':') {
                    return Err(PomeloError::Verify(format!("整合包路径不安全：{path}")));
                }
                out.push(seg);
            }
            std::path::Component::CurDir => {}
            _ => return Err(PomeloError::Verify(format!("整合包路径不安全：{path}"))),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(PomeloError::Verify(format!("整合包路径不安全：{path}")));
    }
    Ok(out)
}

/// 把 overrides 和 client-overrides 解进游戏目录，并返回提取的文件数。
pub fn extract_overrides(pack: &Path, game_dir: &Path) -> Result<usize> {
    Ok(extract_overrides_tracked(pack, game_dir, false)?.len())
}

/// 把 overrides 和 client-overrides 解进游戏目录，并返回全部相对路径列表。
/// 当 `preserve_existing_protected` 为 true 时，已存在的受保护用户文件（如 `options.txt`、`servers.dat`、`saves/`）不会被覆写。
pub fn extract_overrides_tracked(
    pack: &Path,
    game_dir: &Path,
    preserve_existing_protected: bool,
) -> Result<Vec<String>> {
    let file = File::open(pack)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| PomeloError::Verify(e.to_string()))?;
    let mut extracted = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| PomeloError::Verify(e.to_string()))?;
        let name = entry.name().replace('\\', "/");
        let rel = name
            .strip_prefix("overrides/")
            .or_else(|| name.strip_prefix("client-overrides/"));
        let Some(rel) = rel else { continue };
        if rel.is_empty() || rel.ends_with('/') {
            continue;
        }
        let safe = safe_rel(rel)?;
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

pub fn read_index(pack: &Path) -> Result<MrIndex> {
    let file = File::open(pack)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| PomeloError::Verify(e.to_string()))?;
    let mut index = archive
        .by_name("modrinth.index.json")
        .map_err(|e| PomeloError::NotFound(format!("不是 Modrinth 整合包（没有 modrinth.index.json）：{e}")))?;
    let mut json = String::new();
    index.read_to_string(&mut json)?;
    parse_index(&json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fabric_index_and_skips_server_only() {
        let json = r#"{
            "formatVersion": 1,
            "game": "minecraft",
            "versionId": "pack",
            "name": "柚子包",
            "dependencies": { "minecraft": "1.21.1", "fabric-loader": "0.16.9" },
            "files": [
                {
                    "path": "mods/sodium.jar",
                    "hashes": { "sha1": "abc" },
                    "downloads": ["https://cdn.modrinth.com/data/sodium.jar"],
                    "fileSize": 12,
                    "env": { "client": "required", "server": "required" }
                },
                {
                    "path": "mods/server.jar",
                    "hashes": { "sha1": "def" },
                    "downloads": ["https://cdn.modrinth.com/data/server.jar"],
                    "env": { "client": "unsupported", "server": "required" }
                }
            ]
        }"#;
        let index = parse_index(json).unwrap();
        assert_eq!(index.name, "柚子包");
        assert_eq!(index.minecraft, "1.21.1");
        assert_eq!(index.loader, "fabric");
        assert_eq!(index.loader_version.as_deref(), Some("0.16.9"));
        assert_eq!(index.files.len(), 1);
        assert_eq!(index.files[0].path, "mods/sodium.jar");
    }

    #[test]
    fn rejects_path_escape() {
        assert!(safe_rel("mods/a.jar").is_ok());
        assert!(safe_rel("../outside.jar").is_err());
        assert!(safe_rel("/abs.jar").is_err());
    }
}
