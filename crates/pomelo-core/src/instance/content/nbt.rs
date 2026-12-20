//! `servers.dat` 与 `level.dat` 的二进制 NBT 编解码（基于 `fastnbt`）。

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerEntry {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub ip: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct ServersNbt {
    #[serde(default)]
    servers: Vec<ServerEntry>,
}

#[derive(Debug, Deserialize)]
struct LevelNbt {
    #[serde(rename = "Data")]
    data: Option<LevelDataNbt>,
    #[serde(rename = "LevelName")]
    level_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LevelDataNbt {
    #[serde(rename = "LevelName")]
    level_name: Option<String>,
}

fn decode_maybe_gzip(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        let mut dec = flate2::read::GzDecoder::new(raw);
        let mut out = Vec::new();
        dec.read_to_end(&mut out).ok()?;
        Some(out)
    } else {
        Some(raw.to_vec())
    }
}

/// 读取 `servers.dat`（同时兼容 Minecraft 原版未压缩 NBT 与旧版 Gzip 压缩文件）。
pub fn list_servers(game_dir: &Path) -> Vec<ServerEntry> {
    let path = game_dir.join("servers.dat");
    let Ok(raw) = fs::read(path) else { return Vec::new() };
    let Some(data) = decode_maybe_gzip(&raw) else { return Vec::new() };
    servers_from_nbt(&data).unwrap_or_default()
}

/// 按 Minecraft 原版未压缩 NBT 格式保存 `servers.dat`。
pub fn save_servers(game_dir: &Path, servers: &[ServerEntry]) -> std::io::Result<()> {
    let raw = servers_to_nbt(servers);
    let path = game_dir.join("servers.dat");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, raw)
}

pub fn servers_to_nbt(servers: &[ServerEntry]) -> Vec<u8> {
    let payload = ServersNbt {
        servers: servers.to_vec(),
    };
    fastnbt::to_bytes(&payload).unwrap_or_default()
}

pub fn servers_from_nbt(data: &[u8]) -> Option<Vec<ServerEntry>> {
    let parsed: ServersNbt = fastnbt::from_bytes(data).ok()?;
    let out = parsed
        .servers
        .into_iter()
        .filter_map(|mut entry| {
            if entry.ip.is_empty() {
                return None;
            }
            if entry.name.is_empty() {
                entry.name = entry.ip.clone();
            }
            Some(entry)
        })
        .collect();
    Some(out)
}

pub fn read_level_name(path: &Path) -> Option<String> {
    let raw = fs::read(path).ok()?;
    let data = decode_maybe_gzip(&raw)?;
    level_name_from_nbt(&data)
}

pub fn level_name_from_nbt(data: &[u8]) -> Option<String> {
    let parsed: LevelNbt = fastnbt::from_bytes(data).ok()?;
    parsed.data.and_then(|d| d.level_name).or(parsed.level_name)
}
