//! 实例目录内容：模组启停/本地导入/更新、资源包优先级(options.txt)、光影(iris.properties)、截图、存档与服务器列表。

use base64::Engine as _;
use serde::Serialize;
use sha1::{Digest, Sha1};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModFile {
    pub name: String,
    pub enabled: bool,
    pub bytes: u64,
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
}
