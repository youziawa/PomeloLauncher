//! 世界存档列表、备份与删除。

use super::mods::safe_file_name;
use super::nbt::read_level_name;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveInfo {
    pub folder: String,
    pub name: String,
    pub modified_secs: u64,
}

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
        let modified_secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        out.push(SaveInfo {
            folder,
            name,
            modified_secs,
        });
    }
    out.sort_by(|a, b| b.modified_secs.cmp(&a.modified_secs));
    out
}

pub fn delete_save(game_dir: &Path, folder: &str) -> std::io::Result<()> {
    let name = safe_file_name(folder)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法存档名"))?;
    let path = game_dir.join("saves").join(name);
    if !path.is_dir() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "存档不存在"));
    }
    fs::remove_dir_all(path)
}

/// 把存档目录复制到实例的 `backups/`，目录名带时间。
pub fn backup_save(instance_dir: &Path, game_dir: &Path, folder: &str) -> std::io::Result<PathBuf> {
    let name = safe_file_name(folder)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法存档名"))?;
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
