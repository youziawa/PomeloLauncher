//! 实例目录内容：模组启停、资源包/光影文件名、存档（level.dat 的 LevelName）。
//! level.dat 是公开的 gzip NBT，这里只读世界名，不依赖其他启动器的实现。

use std::fs;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModFile {
    pub name: String,
    pub enabled: bool,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveInfo {
    pub folder: String,
    pub name: String,
    pub modified_secs: u64,
}

pub fn list_mods(game_dir: &Path) -> Vec<ModFile> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(game_dir.join("mods")) else {
        return out;
    };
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
        out.push(ModFile { name, enabled, bytes: meta.len() });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// 启用/禁用：`name.jar` ↔ `name.jar.disabled`。`name` 必须是单个文件名。
pub fn set_mod_enabled(game_dir: &Path, name: &str, enabled: bool) -> std::io::Result<()> {
    let file = safe_file_name(name).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法文件名"))?;
    let jar = if let Some(base) = file.strip_suffix(".disabled") {
        base.to_string()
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

/// 删除 mods 目录里的这一个模组（启用中的 `.jar` 和禁用中的 `.jar.disabled`）。
pub fn delete_mod(game_dir: &Path, name: &str) -> std::io::Result<()> {
    let file = safe_file_name(name).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法文件名"))?;
    let jar = if let Some(base) = file.strip_suffix(".disabled") {
        base.to_string()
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

fn safe_file_name(name: &str) -> Option<&str> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        None
    } else {
        Some(name)
    }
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
        // compound "" { compound "Data" { string "LevelName" = "柚子小镇" } }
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
        assert!(mods.join("keep.jar").is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
