//! 资源包优先级（`options.txt`）、光影启停（`iris.properties` / `optionsshaders.txt`）与截图读取删除。

use super::mods::safe_file_name;
use base64::Engine as _;
use serde::Serialize;
use std::fs;
use std::path::Path;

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
        .rev()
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

pub fn read_screenshot_data_url(game_dir: &Path, name: &str) -> std::io::Result<String> {
    let safe = safe_file_name(name)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法截图文件名"))?;
    let lower = safe.to_ascii_lowercase();
    let mime = if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "仅支持 PNG/JPG 截图",
        ));
    };
    let path = game_dir.join("screenshots").join(safe);
    let meta = fs::metadata(&path)?;
    if meta.len() > 20 * 1024 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "截图超过 20MB 限制",
        ));
    }
    let bytes = fs::read(&path)?;
    Ok(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    ))
}

pub fn delete_screenshot(game_dir: &Path, name: &str) -> std::io::Result<()> {
    let safe = safe_file_name(name)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "非法截图文件名"))?;
    let path = game_dir.join("screenshots").join(safe);
    if !path.is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "截图不存在"));
    }
    fs::remove_file(path)
}
