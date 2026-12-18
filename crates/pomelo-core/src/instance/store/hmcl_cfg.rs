//! `hmclversion.cfg` 双向无损读写与隔离模式规范化。

use super::Instance;
use std::path::Path;

pub fn normalize_isolation(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" | "none" | "false" | "0" | "root_folder" => "off".into(),
        "saves" | "save" => "saves".into(),
        "custom" | "2" => "custom".into(),
        _ => "full".into(),
    }
}

/// 将实例设置无损写入标准 `hmclversion.cfg`（保留专有扩展字段，确保跨启动器无缝互通）。
pub fn write_hmcl_cfg(version_dir: &Path, inst: &Instance) -> std::io::Result<()> {
    let cfg_path = version_dir.join("hmclversion.cfg");
    let mut map = std::fs::read_to_string(&cfg_path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    let iso = normalize_isolation(&inst.isolation);
    let game_dir_type: u64 = match iso.as_str() {
        "off" => 0,
        "custom" => 2,
        _ => 1,
    };

    map.insert("usesGlobal".into(), serde_json::Value::Bool(inst.uses_global));
    map.insert("gameDirType".into(), serde_json::Value::Number(game_dir_type.into()));
    map.insert(
        "gameDir".into(),
        serde_json::Value::String(inst.custom_game_dir.clone().unwrap_or_default()),
    );
    map.insert("maxMemory".into(), serde_json::Value::Number(inst.memory_mb.into()));
    map.insert(
        "autoMemory".into(),
        serde_json::Value::Bool(inst.auto_memory.unwrap_or(true)),
    );
    map.insert(
        "javaDir".into(),
        serde_json::Value::String(inst.java_path.clone().unwrap_or_default()),
    );
    map.insert(
        "javaArgs".into(),
        serde_json::Value::String(inst.jvm_args.clone().unwrap_or_default()),
    );
    map.insert(
        "width".into(),
        serde_json::Value::Number(inst.window_width.unwrap_or(854).into()),
    );
    map.insert(
        "height".into(),
        serde_json::Value::Number(inst.window_height.unwrap_or(480).into()),
    );
    map.insert("fullscreen".into(), serde_json::Value::Bool(inst.fullscreen));
    map.insert(
        "serverIp".into(),
        serde_json::Value::String(inst.auto_server.clone().unwrap_or_default()),
    );

    std::fs::create_dir_all(version_dir)?;
    let bytes = serde_json::to_vec_pretty(&serde_json::Value::Object(map))
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    std::fs::write(cfg_path, bytes)
}

/// 从 `hmclversion.cfg` 同步实例设置。
/// 当 `force == false` 时，仅在 `hmclversion.cfg` 的修改时间晚于 `pomelo.json` 时同步。
pub fn sync_from_hmcl_cfg(version_dir: &Path, inst: &mut Instance, force: bool) -> bool {
    let hmcl_path = version_dir.join("hmclversion.cfg");
    if !hmcl_path.is_file() {
        return false;
    }
    if !force {
        let pomelo_path = version_dir.join("pomelo.json");
        let hmcl_mtime = std::fs::metadata(&hmcl_path).and_then(|m| m.modified()).ok();
        let pomelo_mtime = std::fs::metadata(&pomelo_path).and_then(|m| m.modified()).ok();
        if let (Some(hm), Some(pm)) = (hmcl_mtime, pomelo_mtime) {
            if hm <= pm {
                return false;
            }
        }
    }
    let Ok(text) = std::fs::read_to_string(&hmcl_path) else {
        return false;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    let Some(obj) = val.as_object() else {
        return false;
    };

    if let Some(ug) = obj.get("usesGlobal").and_then(|v| v.as_bool()) {
        inst.uses_global = ug;
    }
    if let Some(gdt) = obj.get("gameDirType") {
        let mapped = match gdt {
            serde_json::Value::Number(n) => match n.as_u64() {
                Some(0) => Some("off"),
                Some(2) => Some("custom"),
                Some(1) => Some("full"),
                _ => None,
            },
            serde_json::Value::String(s) => Some(match s.trim().to_ascii_uppercase().as_str() {
                "ROOT_FOLDER" | "0" | "OFF" => "off",
                "CUSTOM" | "2" => "custom",
                _ => "full",
            }),
            _ => None,
        };
        if let Some(m) = mapped {
            if !(m == "full" && !force && normalize_isolation(&inst.isolation) == "saves") {
                inst.isolation = m.into();
            }
        }
    }
    if let Some(gd) = obj.get("gameDir").and_then(|v| v.as_str()) {
        let trimmed = gd.trim();
        inst.custom_game_dir = if trimmed.is_empty() { None } else { Some(trimmed.to_string()) };
    }
    if let Some(mm) = obj.get("maxMemory").and_then(|v| v.as_u64()) {
        if mm >= 512 {
            inst.memory_mb = (mm as u32).clamp(512, 65536);
        }
    }
    if let Some(am) = obj.get("autoMemory").and_then(|v| v.as_bool()) {
        inst.auto_memory = Some(am);
    }
    if let Some(jd) = obj.get("javaDir").and_then(|v| v.as_str()) {
        let trimmed = jd.trim();
        inst.java_path = if trimmed.is_empty() { None } else { Some(trimmed.to_string()) };
    }
    if let Some(ja) = obj.get("javaArgs").and_then(|v| v.as_str()) {
        let trimmed = ja.trim();
        inst.jvm_args = if trimmed.is_empty() { None } else { Some(trimmed.to_string()) };
    }
    if let Some(w) = obj.get("width").and_then(|v| v.as_u64()) {
        if w >= 320 {
            inst.window_width = Some(w as u32);
        }
    }
    if let Some(h) = obj.get("height").and_then(|v| v.as_u64()) {
        if h >= 240 {
            inst.window_height = Some(h as u32);
        }
    }
    if let Some(fs) = obj.get("fullscreen").and_then(|v| v.as_bool()) {
        inst.fullscreen = fs;
    }
    if let Some(srv) = obj.get("serverIp").and_then(|v| v.as_str()) {
        let trimmed = srv.trim();
        inst.auto_server = if trimmed.is_empty() { None } else { Some(trimmed.to_string()) };
    }
    true
}
