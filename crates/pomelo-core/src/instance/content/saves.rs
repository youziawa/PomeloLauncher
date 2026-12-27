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
    let backups_dir = instance_dir.join("backups");
    let prefix = format!("{name}-{stamp}");
    let mut max_existing_seq: Option<u32> = None;
    if let Ok(entries) = fs::read_dir(&backups_dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().to_string();
            if fname == prefix {
                max_existing_seq = Some(max_existing_seq.unwrap_or(0).max(1));
            } else if let Some(seq_str) = fname.strip_prefix(&format!("{prefix}-")) {
                if !seq_str.is_empty() && seq_str.bytes().all(|b| b.is_ascii_digit()) {
                    if let Ok(s) = seq_str.parse::<u32>() {
                        if s < 1_000_000 {
                            max_existing_seq = Some(max_existing_seq.unwrap_or(0).max(s));
                        }
                    }
                }
            }
        }
    }
    let mut seq = max_existing_seq.map(|s| s.saturating_add(1).max(2)).unwrap_or(1);
    let mut dest = if seq == 1 {
        seq = 2;
        backups_dir.join(&prefix)
    } else {
        backups_dir.join(format!("{prefix}-{seq}"))
    };
    while dest.exists() {
        dest = backups_dir.join(format!("{prefix}-{seq}"));
        seq += 1;
    }
    if let Err(e) = copy_dir(&src, &dest) {
        let _ = fs::remove_dir_all(&dest);
        return Err(e);
    }
    Ok(dest)
}

fn parse_backup_suffix(rest: &str) -> Option<(u64, u32)> {
    if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
        return Some((rest.parse::<u64>().ok()?, 0));
    }
    let (ts_str, seq_str) = rest.split_once('-')?;
    if ts_str.is_empty()
        || seq_str.is_empty()
        || !ts_str.bytes().all(|b| b.is_ascii_digit())
        || !seq_str.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let ts = ts_str.parse::<u64>().ok()?;
    let seq = seq_str.parse::<u32>().ok()?;
    if !(2..1_000_000).contains(&seq) {
        return None;
    }
    Some((ts, seq))
}

/// 清理指定存档的旧备份目录，仅保留最新的 `max_keep` 份（按时间戳与同秒序号倒序）。
pub fn prune_save_backups(instance_dir: &Path, folder: &str, max_keep: usize) -> std::io::Result<usize> {
    let name = safe_file_name(folder)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法存档名"))?;
    let backups_dir = instance_dir.join("backups");
    if !backups_dir.is_dir() {
        return Ok(0);
    }
    let prefix = format!("{name}-");
    let mut entries: Vec<(u64, u32, PathBuf)> = Vec::new();
    for entry in fs::read_dir(&backups_dir)? {
        let entry = entry?;
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let fname = entry.file_name().to_string_lossy().to_string();
        let Some(rest) = fname.strip_prefix(&prefix) else {
            continue;
        };
        if let Some((stamp, seq)) = parse_backup_suffix(rest) {
            entries.push((stamp, seq, entry.path()));
        }
    }
    entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut removed = 0usize;
    for (_, _, path) in entries.into_iter().skip(max_keep) {
        fs::remove_dir_all(path)?;
        removed += 1;
    }
    Ok(removed)
}

/// 备份 `game_dir/saves` 下所有世界存档，并对每个存档仅保留最新 `max_keep` 份备份。
/// 若 `saves/` 不存在或为空，直接返回空列表而不创建 `backups/` 目录。
pub fn backup_all_saves_with_retention(
    instance_dir: &Path,
    game_dir: &Path,
    max_keep: usize,
) -> std::io::Result<Vec<PathBuf>> {
    let saves = list_saves(game_dir);
    if saves.is_empty() {
        return Ok(Vec::new());
    }
    let keep = max_keep.max(1);
    let mut out = Vec::with_capacity(saves.len());
    for save in saves {
        let dest = backup_save(instance_dir, game_dir, &save.folder)?;
        out.push(dest);
        prune_save_backups(instance_dir, &save.folder, keep)?;
    }
    Ok(out)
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
