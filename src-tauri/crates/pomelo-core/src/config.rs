//! 全局配置持久化（config.json）与缓存统计清理。

use crate::error::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme: String,
    pub accent: String,
    pub wallpaper: bool,
    pub motion: bool,
    pub font_scale: u32,
    pub visibility: String,
    pub memory: u32,
    pub preflight: bool,
    pub isolation: String,
    pub default_gc: String,
    pub source: String,
    pub custom_mirror: String,
    pub concurrency: usize,
    pub proxy: String,
    pub proxy_url: String,
    pub telemetry: bool,
    pub redact: bool,
    pub curseforge_key: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: "light".into(),
            accent: "green".into(),
            wallpaper: false,
            motion: true,
            font_scale: 100,
            visibility: "hide".into(),
            memory: 4096,
            preflight: true,
            isolation: "full".into(),
            default_gc: "g1".into(),
            source: "bmclapi".into(),
            custom_mirror: String::new(),
            concurrency: 8,
            proxy: "system".into(),
            proxy_url: String::new(),
            telemetry: false,
            redact: true,
            curseforge_key: String::new(),
        }
    }
}

pub fn config_path(root: &Path) -> PathBuf {
    root.join("config.json")
}

pub fn load_config(root: &Path) -> AppConfig {
    let path = config_path(root);
    let Ok(text) = std::fs::read_to_string(path) else {
        return AppConfig::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_config(root: &Path, cfg: &AppConfig) -> Result<()> {
    std::fs::create_dir_all(root)?;
    let mut cleaned = cfg.clone();
    cleaned.concurrency = cleaned.concurrency.clamp(1, 64);
    cleaned.font_scale = cleaned.font_scale.clamp(85, 115);
    cleaned.memory = cleaned.memory.clamp(512, 32768);
    std::fs::write(config_path(root), serde_json::to_vec_pretty(&cleaned)?)?;
    Ok(())
}

/// 导出不含敏感 API Key 的配置 JSON。
pub fn export_config_to(root: &Path, dest: &Path) -> Result<()> {
    let mut cfg = load_config(root);
    cfg.curseforge_key.clear();
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(dest, serde_json::to_vec_pretty(&cfg)?)?;
    Ok(())
}

pub fn import_config_from(root: &Path, src: &Path) -> Result<AppConfig> {
    let text = std::fs::read_to_string(src)?;
    let mut imported: AppConfig = serde_json::from_str(&text)?;
    let current = load_config(root);
    if imported.curseforge_key.trim().is_empty() {
        imported.curseforge_key = current.curseforge_key;
    }
    save_config(root, &imported)?;
    Ok(imported)
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct CacheStats {
    pub part_bytes: u64,
    pub part_files: usize,
    pub help_bytes: u64,
    pub help_files: usize,
    pub assets_bytes: u64,
    pub libraries_bytes: u64,
}

fn dir_size(path: &Path) -> (u64, usize) {
    let mut bytes = 0u64;
    let mut files = 0usize;
    if !path.is_dir() {
        return (0, 0);
    }
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(p);
            } else if meta.is_file() {
                bytes += meta.len();
                files += 1;
            }
        }
    }
    (bytes, files)
}

fn scan_parts(path: &Path) -> (u64, usize) {
    let mut bytes = 0u64;
    let mut files = 0usize;
    if !path.is_dir() {
        return (0, 0);
    }
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(p);
            } else if meta.is_file() && p.extension().is_some_and(|e| e == "part") {
                bytes += meta.len();
                files += 1;
            }
        }
    }
    (bytes, files)
}

pub fn cache_stats(root: &Path, shared_dir: &Path) -> CacheStats {
    let (part_bytes, part_files) = scan_parts(shared_dir);
    let (help_bytes, help_files) = dir_size(&root.join("help"));
    let (assets_bytes, _) = dir_size(&shared_dir.join("assets"));
    let (libraries_bytes, _) = dir_size(&shared_dir.join("libraries"));
    CacheStats {
        part_bytes,
        part_files,
        help_bytes,
        help_files,
        assets_bytes,
        libraries_bytes,
    }
}

/// 清理 `.part` 下载临时残片与历史 `help/` 导出包，不误删游戏本体资产。
pub fn clear_temp_cache(root: &Path, shared_dir: &Path) -> Result<u64> {
    let mut freed = 0u64;
    let mut stack = vec![shared_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(p);
            } else if meta.is_file() && p.extension().is_some_and(|e| e == "part") {
                if std::fs::remove_file(&p).is_ok() {
                    freed += meta.len();
                }
            }
        }
    }
    let help = root.join("help");
    if help.is_dir() {
        let (b, _) = dir_size(&help);
        if std::fs::remove_dir_all(&help).is_ok() {
            freed += b;
        }
    }
    Ok(freed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_and_export_strips_key() {
        let root = std::env::temp_dir().join(format!("pomelo-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut cfg = AppConfig::default();
        cfg.curseforge_key = "secret-key".into();
        cfg.concurrency = 99;
        save_config(&root, &cfg).unwrap();
        let loaded = load_config(&root);
        assert_eq!(loaded.concurrency, 64);
        assert_eq!(loaded.curseforge_key, "secret-key");

        let exported = root.join("export.json");
        export_config_to(&root, &exported).unwrap();
        let raw = std::fs::read_to_string(&exported).unwrap();
        assert!(!raw.contains("secret-key"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
