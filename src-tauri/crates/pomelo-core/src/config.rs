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
    pub auto_memory: bool,
    pub preflight: bool,
    pub isolation: String,
    pub default_gc: String,
    pub java_path: String,
    pub jvm_args: String,
    pub window_width: u32,
    pub window_height: u32,
    pub fullscreen: bool,
    pub auto_server: String,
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
            auto_memory: true,
            preflight: true,
            isolation: "full".into(),
            default_gc: "g1".into(),
            java_path: String::new(),
            jvm_args: String::new(),
            window_width: 854,
            window_height: 480,
            fullscreen: false,
            auto_server: String::new(),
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
    cleaned.memory = cleaned.memory.clamp(512, 65536);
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

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SystemMemoryStats {
    pub total_mb: u64,
    pub available_mb: u64,
    pub used_mb: u64,
}

/// 查询本机物理内存占用与可用容量（MiB）。
pub fn query_system_memory() -> SystemMemoryStats {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct MemoryStatusEx {
            dw_length: u32,
            dw_memory_load: u32,
            ull_total_phys: u64,
            ull_avail_phys: u64,
            ull_total_page_file: u64,
            ull_avail_page_file: u64,
            ull_total_virtual: u64,
            ull_avail_virtual: u64,
            ull_avail_extended_virtual: u64,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
        }
        let mut st = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        if unsafe { GlobalMemoryStatusEx(&mut st) } != 0 && st.ull_total_phys > 0 {
            let total_mb = (st.ull_total_phys >> 20).max(1024);
            let available_mb = (st.ull_avail_phys >> 20).min(total_mb);
            let used_mb = total_mb.saturating_sub(available_mb);
            return SystemMemoryStats { total_mb, available_mb, used_mb };
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = std::fs::read_to_string("/proc/meminfo") {
            let mut total_kb = 0u64;
            let mut avail_kb = 0u64;
            for line in text.lines() {
                if let Some(rest) = line.strip_prefix("MemTotal:") {
                    total_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                    avail_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                }
            }
            if total_kb > 0 {
                let total_mb = (total_kb / 1024).max(1024);
                let available_mb = (avail_kb / 1024).min(total_mb);
                let used_mb = total_mb.saturating_sub(available_mb);
                return SystemMemoryStats { total_mb, available_mb, used_mb };
            }
        }
    }
    SystemMemoryStats { total_mb: 16384, available_mb: 8192, used_mb: 8192 }
}

/// 根据本机物理内存、当前可用内存、加载器与模组数自动推荐最佳堆内存（MiB，按 256 对齐）。
pub fn recommend_memory_mb(available_mb: u64, total_mb: u64, loader: &str, mods_count: usize) -> u32 {
    let reserve = (total_mb / 4).clamp(1536, 4096);
    let safe_cap = total_mb.saturating_sub(reserve).max(1024);
    let avail_cap = available_mb.saturating_sub(1024).max(1024);
    let target = if loader.eq_ignore_ascii_case("vanilla") && mods_count == 0 {
        (total_mb / 4).clamp(2048, 4096)
    } else if mods_count <= 35 {
        (total_mb * 3 / 8).clamp(3072, 6144)
    } else if mods_count <= 100 {
        (total_mb / 2).clamp(4096, 8192)
    } else {
        (total_mb * 5 / 8).clamp(6144, 12288)
    };
    let clamped = target.min(safe_cap).min(avail_cap.max(2048)).clamp(1024, 16384) as u32;
    ((clamped + 128) / 256) * 256
}

/// 按 HMCL 规则合并有效游戏设置：
/// - `isolation == "off"`（未开启版本隔离）→ 使用全局游戏设置 (`AppConfig`)；
/// - `isolation == "full" | "saves"`（开启版本隔离）→ 使用实例独立设置 (`Instance`)。
/// 返回 `(有效 Instance 快照, 有效内存 MiB, 是否使用全局设置)`。
pub fn resolve_effective_instance(
    cfg: &AppConfig,
    inst: &crate::instance::Instance,
    sys_mem: &SystemMemoryStats,
    mods_count: usize,
) -> (crate::instance::Instance, u32, bool) {
    let uses_global = crate::instance::normalize_isolation(&inst.isolation) == "off";
    let mut eff = inst.clone();
    if uses_global {
        let mem = if cfg.auto_memory {
            recommend_memory_mb(sys_mem.available_mb, sys_mem.total_mb, &inst.loader, mods_count)
        } else {
            cfg.memory.max(512)
        };
        eff.memory_mb = mem;
        eff.auto_memory = Some(cfg.auto_memory);
        eff.java_path = if cfg.java_path.trim().is_empty() {
            None
        } else {
            Some(cfg.java_path.trim().to_string())
        };
        eff.gc = Some(cfg.default_gc.clone());
        eff.jvm_args = if cfg.jvm_args.trim().is_empty() {
            None
        } else {
            Some(cfg.jvm_args.trim().to_string())
        };
        eff.window_width = if cfg.window_width >= 320 { Some(cfg.window_width) } else { None };
        eff.window_height = if cfg.window_height >= 240 { Some(cfg.window_height) } else { None };
        eff.fullscreen = cfg.fullscreen;
        eff.auto_server = if cfg.auto_server.trim().is_empty() {
            None
        } else {
            Some(cfg.auto_server.trim().to_string())
        };
        (eff, mem, true)
    } else {
        let mem = if inst.auto_memory.unwrap_or(false) {
            recommend_memory_mb(sys_mem.available_mb, sys_mem.total_mb, &inst.loader, mods_count)
        } else {
            inst.memory_mb.max(512)
        };
        eff.memory_mb = mem;
        (eff, mem, false)
    }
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

    #[test]
    fn resolves_global_when_unisolated_and_independent_when_isolated() {
        let sys = query_system_memory();
        assert!(sys.total_mb >= 1024);
        assert!(sys.available_mb <= sys.total_mb);

        let rec_vanilla = recommend_memory_mb(12000, 16384, "vanilla", 0);
        let rec_heavy = recommend_memory_mb(12000, 16384, "fabric", 120);
        assert!(rec_heavy > rec_vanilla);

        let mut cfg = AppConfig::default();
        cfg.auto_memory = false;
        cfg.memory = 6144;
        cfg.default_gc = "zgc".into();
        cfg.jvm_args = "-XX:+AlwaysPreTouch".into();
        cfg.window_width = 1280;
        cfg.window_height = 720;
        cfg.fullscreen = true;
        cfg.auto_server = "play.global.mc".into();

        let inst = crate::instance::Instance {
            id: "off-inst".into(),
            name: "Off".into(),
            mc_version: "1.21.1".into(),
            loader: "fabric".into(),
            loader_version: None,
            created_at: "2026-12-01 00:00".into(),
            memory_mb: 2048,
            auto_memory: Some(false),
            java_path: Some("C:/custom/java.exe".into()),
            installed: true,
            last_played: None,
            launch_version: Some("fabric-1.21.1".into()),
            isolation: "off".into(),
            favorite: false,
            tag: None,
            play_time_secs: 0,
            gc: Some("g1".into()),
            jvm_args: Some("-Dlocal=1".into()),
            window_width: Some(800),
            window_height: Some(600),
            fullscreen: false,
            auto_server: Some("local.mc".into()),
            version_isolated_layout: true,
        };

        let (eff_global, mem_g, uses_g) = resolve_effective_instance(&cfg, &inst, &sys, 10);
        assert!(uses_g);
        assert_eq!(mem_g, 6144);
        assert_eq!(eff_global.gc.as_deref(), Some("zgc"));
        assert_eq!(eff_global.jvm_args.as_deref(), Some("-XX:+AlwaysPreTouch"));
        assert!(eff_global.fullscreen);
        assert_eq!(eff_global.auto_server.as_deref(), Some("play.global.mc"));

        let mut isolated = inst;
        isolated.isolation = "full".into();
        let (eff_iso, mem_i, uses_i) = resolve_effective_instance(&cfg, &isolated, &sys, 10);
        assert!(!uses_i);
        assert_eq!(mem_i, 2048);
        assert_eq!(eff_iso.gc.as_deref(), Some("g1"));
        assert_eq!(eff_iso.jvm_args.as_deref(), Some("-Dlocal=1"));
        assert!(!eff_iso.fullscreen);
        assert_eq!(eff_iso.auto_server.as_deref(), Some("local.mc"));
    }
}
