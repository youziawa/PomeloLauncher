//! 全局配置持久化（config.json）与缓存统计清理。

use crate::error::{PomeloError, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

fn empty_str() -> String {
    String::new()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme: String,
    pub accent: String,
    pub language: String,
    pub wallpaper: bool,
    #[serde(default = "empty_str")]
    pub wallpaper_mode: String,
    pub wallpaper_opacity: u32,
    pub wallpaper_blur: u32,
    pub wallpaper_folder: String,
    pub motion: bool,
    pub font_scale: u32,
    pub visibility: String,
    pub memory: u32,
    pub auto_memory: bool,
    pub preflight: bool,
    pub isolation: String,
    #[serde(default = "empty_str")]
    pub custom_game_dir: String,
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
    #[serde(default = "default_update_channel")]
    pub update_channel: String,
    #[serde(default = "default_true_cfg")]
    pub auto_check_update: bool,
    #[serde(default = "default_true_cfg")]
    pub auto_update_crash_rules: bool,
    #[serde(default)]
    pub onboarding_completed: bool,
}

fn default_update_channel() -> String {
    "stable".into()
}

fn default_true_cfg() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: "light".into(),
            accent: "green".into(),
            language: "zh-Hans".into(),
            wallpaper: false,
            wallpaper_mode: "off".into(),
            wallpaper_opacity: 18,
            wallpaper_blur: 0,
            wallpaper_folder: String::new(),
            motion: true,
            font_scale: 100,
            visibility: "hide".into(),
            memory: 4096,
            auto_memory: true,
            preflight: true,
            isolation: "full".into(),
            custom_game_dir: String::new(),
            default_gc: "g1".into(),
            java_path: String::new(),
            jvm_args: String::new(),
            window_width: 854,
            window_height: 480,
            fullscreen: false,
            auto_server: String::new(),
            source: "bmclapi".into(),
            custom_mirror: String::new(),
            concurrency: 32,
            proxy: "system".into(),
            proxy_url: String::new(),
            telemetry: false,
            redact: true,
            curseforge_key: String::new(),
            update_channel: "stable".into(),
            auto_check_update: true,
            auto_update_crash_rules: true,
            onboarding_completed: false,
        }
    }
}

impl AppConfig {
    pub fn normalized(mut self) -> Self {
        if self.wallpaper_mode.trim().is_empty() {
            self.wallpaper_mode = if self.wallpaper { "builtin".into() } else { "off".into() };
        }
        if !matches!(self.wallpaper_mode.as_str(), "off" | "builtin" | "custom" | "folder") {
            self.wallpaper_mode = "off".into();
        }
        self.wallpaper = self.wallpaper_mode != "off";
        if !matches!(self.language.as_str(), "system" | "zh-Hans" | "zh-Hant" | "en") {
            self.language = "zh-Hans".into();
        }
        self.wallpaper_opacity = if self.wallpaper_opacity == 0 {
            18
        } else {
            self.wallpaper_opacity.clamp(5, 85)
        };
        self.wallpaper_blur = self.wallpaper_blur.min(24);
        self.concurrency = self.concurrency.clamp(1, 64);
        self.font_scale = self.font_scale.clamp(85, 115);
        self.memory = self.memory.clamp(512, 65536);
        self.isolation = crate::instance::normalize_isolation(&self.isolation);
        self.custom_game_dir = self.custom_game_dir.trim().to_string();
        if !matches!(self.update_channel.as_str(), "stable" | "beta") {
            self.update_channel = "stable".into();
        }
        self
    }
}

/// 启动器专属数据文件夹名（存放全部 JSON 配置、Java 运行时、规则库、缓存、求助包等）。
pub const PMCL_DIR_NAME: &str = "PMCL";

/// 返回 `<launcher_root>/PMCL` 路径。
pub fn pmcl_dir(launcher_root: &Path) -> PathBuf {
    launcher_root.join(PMCL_DIR_NAME)
}

fn rewrite_legacy_java_path(raw: &str, old_java_dir: &Path, new_java_dir: &Path) -> Option<String> {
    let p = Path::new(raw);
    let rel = p.strip_prefix(old_java_dir).ok()?;
    let candidate = new_java_dir.join(rel);
    if candidate.exists() {
        Some(candidate.display().to_string())
    } else {
        None
    }
}

/// 启动时无感迁移：将旧版散落在 `launcher_root` 下的 JSON 配置与附属目录迁入 `PMCL/`，
/// 并自动修正 `config.json`、`java-custom.json` 及 `.minecraft/versions/*/pomelo.json` 中指向旧 `java/` 的路径。
pub fn migrate_legacy_layout(launcher_root: &Path) -> PathBuf {
    let pmcl = pmcl_dir(launcher_root);
    let _ = std::fs::create_dir_all(&pmcl);

    const LEGACY_ITEMS: &[&str] = &[
        "config.json",
        "accounts.json",
        "game-folders.json",
        "java-custom.json",
        "yggdrasil-servers.json",
        "wallpaper.img",
        "authlib-injector.jar",
        "java",
        "rules",
        "cache",
        "help",
    ];

    for name in LEGACY_ITEMS {
        let old = launcher_root.join(name);
        let new = pmcl.join(name);
        if old.exists() && !new.exists() {
            let _ = std::fs::rename(&old, &new);
        }
    }

    let old_java_dir = launcher_root.join("java");
    let new_java_dir = pmcl.join("java");
    if new_java_dir.is_dir() {
        // 1. 修正 PMCL/config.json 中的全局 java_path
        let cfg_file = config_path(&pmcl);
        if cfg_file.is_file() {
            let mut cfg = load_config(&pmcl);
            if !cfg.java_path.is_empty() {
                if let Some(updated) = rewrite_legacy_java_path(&cfg.java_path, &old_java_dir, &new_java_dir) {
                    cfg.java_path = updated;
                    let _ = save_config(&pmcl, &cfg);
                }
            }
        }
        // 2. 修正 PMCL/java-custom.json 中的自定义 Java 路径
        let custom_file = pmcl.join("java-custom.json");
        if let Ok(raw) = std::fs::read_to_string(&custom_file) {
            if let Ok(mut list) = serde_json::from_str::<Vec<PathBuf>>(&raw) {
                let mut changed = false;
                for item in &mut list {
                    if let Some(updated) = rewrite_legacy_java_path(&item.display().to_string(), &old_java_dir, &new_java_dir) {
                        *item = PathBuf::from(updated);
                        changed = true;
                    }
                }
                if changed {
                    if let Ok(body) = serde_json::to_vec_pretty(&list) {
                        let _ = std::fs::write(&custom_file, body);
                    }
                }
            }
        }
        // 3. 修正默认 .minecraft/versions/*/pomelo.json 中指向旧 java/ 的路径
        let versions_dir = launcher_root.join(".minecraft").join("versions");
        if let Ok(entries) = std::fs::read_dir(&versions_dir) {
            for entry in entries.flatten() {
                let meta = entry.path().join("pomelo.json");
                if !meta.is_file() {
                    continue;
                }
                let Ok(raw) = std::fs::read_to_string(&meta) else {
                    continue;
                };
                let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                    continue;
                };
                let old_jp = val
                    .get("java_path")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                if let Some(jp) = old_jp {
                    if let Some(updated) = rewrite_legacy_java_path(&jp, &old_java_dir, &new_java_dir) {
                        if let Some(obj) = val.as_object_mut() {
                            obj.insert("java_path".into(), serde_json::Value::String(updated));
                            if let Ok(bytes) = serde_json::to_vec_pretty(&val) {
                                let _ = std::fs::write(&meta, bytes);
                            }
                        }
                    }
                }
            }
        }
    }

    pmcl
}

pub fn config_path(root: &Path) -> PathBuf {
    root.join("config.json")
}

pub fn wallpaper_file_path(root: &Path) -> PathBuf {
    root.join("wallpaper.img")
}

pub fn encode_image_data_url(bytes: &[u8]) -> Option<String> {
    use base64::Engine as _;
    let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "image/gif"
    } else {
        return None;
    };
    Some(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

pub fn set_custom_wallpaper(root: &Path, src: &Path) -> Result<String> {
    const MAX_WALLPAPER_BYTES: u64 = 25 * 1024 * 1024;
    let meta = std::fs::metadata(src)?;
    if meta.len() > MAX_WALLPAPER_BYTES {
        return Err(PomeloError::Verify("背景图片不能超过 25MB".into()));
    }
    let bytes = std::fs::read(src)?;
    let data_url = encode_image_data_url(&bytes)
        .ok_or_else(|| PomeloError::Verify("不支持的图片格式（支持 PNG / JPG / WEBP / GIF）".into()))?;
    std::fs::create_dir_all(root)?;
    std::fs::write(wallpaper_file_path(root), &bytes)?;
    let mut cfg = load_config(root);
    cfg.wallpaper_mode = "custom".into();
    cfg.wallpaper = true;
    save_config(root, &cfg)?;
    Ok(data_url)
}

pub fn clear_custom_wallpaper(root: &Path) -> Result<()> {
    let dst = wallpaper_file_path(root);
    if dst.is_file() {
        let _ = std::fs::remove_file(dst);
    }
    let mut cfg = load_config(root);
    if cfg.wallpaper_mode == "custom" {
        cfg.wallpaper_mode = "off".into();
        cfg.wallpaper = false;
        save_config(root, &cfg)?;
    }
    Ok(())
}

pub fn read_wallpaper_data_url(root: &Path) -> Option<String> {
    const MAX_WALLPAPER_BYTES: u64 = 25 * 1024 * 1024;
    let cfg = load_config(root);
    match cfg.wallpaper_mode.as_str() {
        "custom" => {
            let bytes = std::fs::read(wallpaper_file_path(root)).ok()?;
            encode_image_data_url(&bytes)
        }
        "folder" => {
            let folder = cfg.wallpaper_folder.trim();
            if folder.is_empty() {
                return None;
            }
            let entries = std::fs::read_dir(folder).ok()?;
            let mut candidates: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    if !p.is_file() {
                        return false;
                    }
                    let Ok(meta) = std::fs::metadata(p) else { return false };
                    if meta.len() == 0 || meta.len() > MAX_WALLPAPER_BYTES {
                        return false;
                    }
                    p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif"))
                })
                .collect();
            if candidates.is_empty() {
                return None;
            }
            candidates.sort();
            let mut buf = [0u8; 8];
            let _ = getrandom::getrandom(&mut buf);
            let idx = (u64::from_le_bytes(buf) as usize) % candidates.len();
            let bytes = std::fs::read(&candidates[idx]).ok()?;
            encode_image_data_url(&bytes)
        }
        _ => None,
    }
}

pub fn load_config(root: &Path) -> AppConfig {
    let path = config_path(root);
    let Ok(text) = std::fs::read_to_string(path) else {
        return AppConfig::default().normalized();
    };
    let had_onboarding_key = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v.as_object().map(|o| o.contains_key("onboarding_completed")))
        .unwrap_or(false);
    let mut cfg = serde_json::from_str::<AppConfig>(&text)
        .unwrap_or_default()
        .normalized();
    // 老用户升级到带首次运行向导的新版本时，已有 config.json 自动视为已完成引导，不打扰
    if !had_onboarding_key {
        cfg.onboarding_completed = true;
    }
    cfg
}

pub fn save_config(root: &Path, cfg: &AppConfig) -> Result<()> {
    std::fs::create_dir_all(root)?;
    let cleaned = cfg.clone().normalized();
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
    let (mut part_bytes, mut part_files) = scan_parts(shared_dir);
    for sub in ["meta", "textures", "update"] {
        let (b, f) = dir_size(&root.join("cache").join(sub));
        part_bytes += b;
        part_files += f;
    }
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

/// 清理 `.part` 下载临时残片、元数据/纹理缓存与历史 `help/` 导出包，不误删游戏本体资产。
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
    for sub in ["meta", "textures", "update"] {
        let dir = root.join("cache").join(sub);
        if dir.is_dir() {
            let (b, _) = dir_size(&dir);
            if std::fs::remove_dir_all(&dir).is_ok() {
                freed += b;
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
    #[cfg(target_os = "macos")]
    {
        let total_bytes = std::process::Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        if total_bytes > 0 {
            let total_mb = (total_bytes >> 20).max(1024);
            let mut avail_mb = total_mb / 2;
            if let Ok(out) = std::process::Command::new("vm_stat").output() {
                if let Ok(text) = String::from_utf8(out.stdout) {
                    let mut page_size: u64 = 4096;
                    let mut free_pages: u64 = 0;
                    for line in text.lines() {
                        if let Some(pos) = line.find("page size of ") {
                            let rest = &line[pos + 13..];
                            if let Some(n) = rest.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                                page_size = n;
                            }
                        } else if line.starts_with("Pages free:")
                            || line.starts_with("Pages inactive:")
                            || line.starts_with("Pages speculative:")
                        {
                            if let Some(val) = line.split(':').nth(1) {
                                let num = val.trim().trim_end_matches('.').parse::<u64>().unwrap_or(0);
                                free_pages = free_pages.saturating_add(num);
                            }
                        }
                    }
                    let calc = (free_pages.saturating_mul(page_size)) >> 20;
                    if calc > 0 {
                        avail_mb = calc.min(total_mb);
                    }
                }
            }
            let used_mb = total_mb.saturating_sub(avail_mb);
            return SystemMemoryStats { total_mb, available_mb: avail_mb, used_mb };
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

/// 计算实例生效的版本隔离模式与自定义游戏目录（完全遵循 HMCL 规则）：
/// - `inst.uses_global == true` → 使用全局游戏设置的 `isolation` / `custom_game_dir`；
/// - `inst.uses_global == false` → 使用实例独立的 `isolation` / `custom_game_dir`。
pub fn effective_isolation(cfg: &AppConfig, inst: &crate::instance::Instance) -> (String, Option<String>) {
    if inst.uses_global {
        let iso = crate::instance::normalize_isolation(&cfg.isolation);
        let custom = if cfg.custom_game_dir.trim().is_empty() {
            None
        } else {
            Some(cfg.custom_game_dir.trim().to_string())
        };
        (iso, custom)
    } else {
        let iso = crate::instance::normalize_isolation(&inst.isolation);
        let custom = inst
            .custom_game_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        (iso, custom)
    }
}

/// 按 HMCL 规则合并有效游戏设置：
/// - `inst.uses_global == true`（使用全局设置）→ 沿用全局游戏设置 (`AppConfig`)，含版本隔离、内存、Java、JVM 参数、分辨率、服务器；
/// - `inst.uses_global == false`（启用版本特定设置）→ 使用实例独立设置 (`Instance`)。
/// 返回 `(有效 Instance 快照, 有效内存 MiB, 是否使用全局设置)`。
pub fn resolve_effective_instance(
    cfg: &AppConfig,
    inst: &crate::instance::Instance,
    sys_mem: &SystemMemoryStats,
    mods_count: usize,
) -> (crate::instance::Instance, u32, bool) {
    let uses_global = inst.uses_global;
    let mut eff = inst.clone();
    let (eff_iso, eff_custom) = effective_isolation(cfg, inst);
    eff.isolation = eff_iso;
    eff.custom_game_dir = eff_custom;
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
        cfg.isolation = "off".into();
        cfg.default_gc = "zgc".into();
        cfg.jvm_args = "-XX:+AlwaysPreTouch".into();
        cfg.window_width = 1280;
        cfg.window_height = 720;
        cfg.fullscreen = true;
        cfg.auto_server = "play.global.mc".into();

        let inst = crate::instance::Instance {
            id: "global-inst".into(),
            name: "Global".into(),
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
            uses_global: true,
            isolation: "full".into(),
            custom_game_dir: None,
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
            last_account_id: None,
            modpack: None,
        };

        let (eff_global, mem_g, uses_g) = resolve_effective_instance(&cfg, &inst, &sys, 10);
        assert!(uses_g);
        assert_eq!(eff_global.isolation, "off");
        assert_eq!(mem_g, 6144);
        assert_eq!(eff_global.gc.as_deref(), Some("zgc"));
        assert_eq!(eff_global.jvm_args.as_deref(), Some("-XX:+AlwaysPreTouch"));
        assert!(eff_global.fullscreen);
        assert_eq!(eff_global.auto_server.as_deref(), Some("play.global.mc"));

        let mut specific = inst;
        specific.uses_global = false;
        specific.isolation = "full".into();
        let (eff_iso, mem_i, uses_i) = resolve_effective_instance(&cfg, &specific, &sys, 10);
        assert!(!uses_i);
        assert_eq!(eff_iso.isolation, "full");
        assert_eq!(mem_i, 2048);
        assert_eq!(eff_iso.gc.as_deref(), Some("g1"));
        assert_eq!(eff_iso.jvm_args.as_deref(), Some("-Dlocal=1"));
        assert!(!eff_iso.fullscreen);
        assert_eq!(eff_iso.auto_server.as_deref(), Some("local.mc"));
    }

    #[test]
    fn legacy_wallpaper_upgrades_and_custom_wallpaper_roundtrips() {
        let root = std::env::temp_dir().join(format!("pomelo-wp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        std::fs::write(config_path(&root), r#"{"wallpaper":true,"language":"en"}"#).unwrap();
        let upgraded = load_config(&root);
        assert_eq!(upgraded.wallpaper_mode, "builtin");
        assert!(upgraded.wallpaper);
        assert_eq!(upgraded.language, "en");
        assert_eq!(upgraded.wallpaper_opacity, 18);

        let png = root.join("sample.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR").unwrap();
        let url = set_custom_wallpaper(&root, &png).unwrap();
        assert!(url.starts_with("data:image/png;base64,"));
        assert_eq!(load_config(&root).wallpaper_mode, "custom");
        assert_eq!(read_wallpaper_data_url(&root).as_deref(), Some(url.as_str()));

        let bad = root.join("not_img.txt");
        std::fs::write(&bad, b"hello world").unwrap();
        assert!(set_custom_wallpaper(&root, &bad).is_err());

        clear_custom_wallpaper(&root).unwrap();
        assert_eq!(load_config(&root).wallpaper_mode, "off");
        assert!(read_wallpaper_data_url(&root).is_none());

        let folder = root.join("wallpapers");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("bg1.png"), b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR").unwrap();
        let mut cfg = load_config(&root);
        cfg.wallpaper_mode = "folder".into();
        cfg.wallpaper_folder = folder.display().to_string();
        save_config(&root, &cfg).unwrap();
        assert!(read_wallpaper_data_url(&root).is_some());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cache_stats_and_clear_cover_meta_and_textures() {
        let root = std::env::temp_dir().join(format!("pomelo-cache-meta-{}", std::process::id()));
        let shared = root.join(".minecraft");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("cache").join("meta")).unwrap();
        std::fs::create_dir_all(root.join("cache").join("textures")).unwrap();
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(root.join("cache").join("meta").join("version_manifest_v2.json"), b"{}").unwrap();
        std::fs::write(root.join("cache").join("textures").join("abc.png"), b"123456").unwrap();

        let stats = cache_stats(&root, &shared);
        assert_eq!(stats.part_files, 2);
        assert_eq!(stats.part_bytes, 8);

        let freed = clear_temp_cache(&root, &shared).unwrap();
        assert_eq!(freed, 8);
        assert!(!root.join("cache").join("meta").exists());
        assert!(!root.join("cache").join("textures").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
