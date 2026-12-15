//! 实例存储与版本管理（接轨 HMCL / SJMCL 标准 `.minecraft/versions/<id>/` 布局）。
//!
//! - 公共基础池：`versions/`（各版本 json/jar）、`libraries/`、`assets/` 全实例共用。
//! - 新版实例元数据落在 `.minecraft/versions/<id>/pomelo.json`（同时兼容旧版 `instances/<id>/instance.json`）。
//! - 三档隔离：`off`（共用 `.minecraft/`）、`saves`（目录联接共享 mods/资源包/光影/配置，独立存档/日志）、`full`（全部内容独立在版本目录内）。

use crate::error::{PomeloError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

fn default_memory() -> u32 {
    4096
}

fn default_loader() -> String {
    "vanilla".into()
}

fn default_isolation() -> String {
    "full".into()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct ModpackMeta {
    /// "modrinth" | "curseforge"
    pub source: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default)]
    pub curse_mod_id: Option<i64>,
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default)]
    pub version_number: Option<String>,
    #[serde(default)]
    pub curse_file_id: Option<i64>,
    #[serde(default)]
    pub pack_name: String,
    /// 整合包托管的相对路径列表（相对于实例游戏目录），差量更新时仅清理旧包中已移除的托管文件。
    #[serde(default)]
    pub managed_files: Vec<String>,
}

fn normalize_managed_rel(raw: &str) -> String {
    let mut s = raw.replace('\\', "/");
    loop {
        if let Some(rest) = s.strip_prefix('/') {
            s = rest.to_string();
        } else if let Some(rest) = s.strip_prefix("./") {
            s = rest.to_string();
        } else {
            break;
        }
    }
    s
}

/// 保护用户个人数据路径：整合包差量更新绝不删除存档、截图、日志、游戏选项与服务器列表。
pub fn is_protected_user_path(rel: &str) -> bool {
    let lower = normalize_managed_rel(rel).to_ascii_lowercase();
    lower.starts_with("saves/")
        || lower == "saves"
        || lower.starts_with("screenshots/")
        || lower == "screenshots"
        || lower.starts_with("logs/")
        || lower == "logs"
        || lower.starts_with("crash-reports/")
        || lower == "crash-reports"
        || lower == "options.txt"
        || lower == "optionsof.txt"
        || lower == "servers.dat"
}

/// 计算整合包差量更新中需要移除的旧托管文件（规范化路径，忽略大小写并跳过受保护用户数据）。
pub fn compute_modpack_removed_files(old_managed: &[String], new_managed: &[String]) -> Vec<String> {
    let new_set: HashSet<String> = new_managed
        .iter()
        .map(|s| normalize_managed_rel(s).to_ascii_lowercase())
        .collect();
    let mut removed = Vec::new();
    let mut seen = HashSet::new();
    for raw in old_managed {
        let norm = normalize_managed_rel(raw);
        if norm.is_empty() || is_protected_user_path(&norm) {
            continue;
        }
        let key = norm.to_ascii_lowercase();
        if !new_set.contains(&key) && seen.insert(key) {
            removed.push(norm);
        }
    }
    removed
}

/// 安全移除差量更新淘汰的旧托管文件，不越界且不删除受保护目录。
pub fn remove_managed_files(game_dir: &Path, removed: &[String]) -> usize {
    let mut count = 0usize;
    for rel in removed {
        if is_protected_user_path(rel) {
            continue;
        }
        let Ok(safe) = crate::mrpack::safe_rel(rel) else {
            continue;
        };
        let target = game_dir.join(&safe);
        if target.is_file() && std::fs::remove_file(&target).is_ok() {
            count += 1;
            // 顺带尝试清理空父目录（不删 game_dir 本身）
            let mut cur = target.parent();
            while let Some(dir) = cur {
                if dir == game_dir {
                    break;
                }
                if std::fs::remove_dir(dir).is_err() {
                    break;
                }
                cur = dir.parent();
            }
        }
    }
    count
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub mc_version: String,
    /// vanilla | fabric | forge | neoforge | quilt
    #[serde(default = "default_loader")]
    pub loader: String,
    #[serde(default)]
    pub loader_version: Option<String>,
    pub created_at: String,
    #[serde(default = "default_memory")]
    pub memory_mb: u32,
    #[serde(default)]
    pub auto_memory: Option<bool>,
    #[serde(default)]
    pub java_path: Option<String>,
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub last_played: Option<String>,
    /// 实际启动的版本 id（Fabric/Forge/NeoForge/Quilt 等加载器 profile）；None 表示原版 mc_version
    #[serde(default)]
    pub launch_version: Option<String>,
    /// 是否使用全局游戏设置（对齐 HMCL `usesGlobal`；true 时隔离模式、内存、Java、JVM 参数、分辨率等均跟随全局设置）
    #[serde(default = "default_true")]
    pub uses_global: bool,
    /// off 不隔离，saves 只隔离存档和日志，full 隔离模组/存档/资源包/光影/配置，custom 自定义游戏目录。
    #[serde(default = "default_isolation")]
    pub isolation: String,
    /// 当 `isolation == "custom"` 时的自定义游戏目录路径（对齐 HMCL `gameDirType: 2` + `gameDir`）
    #[serde(default)]
    pub custom_game_dir: Option<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub play_time_secs: u64,
    #[serde(default)]
    pub gc: Option<String>,
    #[serde(default)]
    pub jvm_args: Option<String>,
    #[serde(default)]
    pub window_width: Option<u32>,
    #[serde(default)]
    pub window_height: Option<u32>,
    #[serde(default)]
    pub fullscreen: bool,
    #[serde(default)]
    pub auto_server: Option<String>,
    /// true：标准 HMCL/SJMCL 布局（`.minecraft/versions/<id>/pomelo.json`）；false：旧版 `instances/<id>/`
    #[serde(default)]
    pub version_isolated_layout: bool,
    /// 上次启动或为该实例选择的账号 UUID（用于记忆实例的登录方式）
    #[serde(default)]
    pub last_account_id: Option<String>,
    /// 整合包来源与托管文件清单（用于在线差量更新）
    #[serde(default)]
    pub modpack: Option<ModpackMeta>,
}

pub fn normalize_isolation(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" | "none" | "false" | "0" | "root_folder" => "off".into(),
        "saves" | "save" => "saves".into(),
        "custom" | "2" => "custom".into(),
        _ => "full".into(),
    }
}

/// 将实例设置无损写入 HMCL 标准 `hmclversion.cfg`（保留 HMCL 专有扩展字段，确保跨启动器无缝互通）。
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
/// 当 `force == false` 时，仅在 `hmclversion.cfg` 的修改时间晚于 `pomelo.json` 时同步（识别用户在 HMCL 中的外部改动）。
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
            // 若 Pomelo 原先是 saves 档且 HMCL 仍为 1 (VERSION_FOLDER)，非强制时保留 saves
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

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL",
    "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
    "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

pub fn validate_instance_name(name: &str) -> Result<()> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(PomeloError::Verify("实例名称不能为空".into()));
    }
    if trimmed.chars().count() > 60 {
        return Err(PomeloError::Verify("实例名称不能超过 60 个字符".into()));
    }
    if trimmed == "."
        || trimmed == ".."
        || trimmed.contains("..")
        || trimmed.ends_with('.')
        || trimmed
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '\0' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return Err(PomeloError::Verify(
            "实例名称不能包含 / \\ : * ? \" < > | 或连续点号 (..)，且不能以点号结尾".into(),
        ));
    }
    let stem = trimmed.split('.').next().unwrap_or(trimmed).to_ascii_uppercase();
    if WINDOWS_RESERVED_NAMES.contains(&stem.as_str()) {
        return Err(PomeloError::Verify(format!("实例名称不能使用系统保留名称：{trimmed}")));
    }
    Ok(())
}

pub fn validate_instance_id(id: &str) -> Result<()> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains("..")
        || trimmed.contains(['/', '\\', ':', '\0', '*', '?', '"', '<', '>', '|'])
    {
        return Err(PomeloError::Verify(format!("实例 ID 不安全：{id}")));
    }
    Ok(())
}

pub fn sanitize_id_name(name: &str) -> String {
    let mut slug: String = name
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '\0' | '*' | '?' | '"' | '<' | '>' | '|') {
                '-'
            } else if c.is_whitespace() {
                '-'
            } else {
                c
            }
        })
        .collect();
    while slug.contains("..") {
        slug = slug.replace("..", "-");
    }
    let trimmed = slug.trim_matches(['.', '-', ' ']).to_string();
    if trimmed.is_empty() {
        "instance".into()
    } else {
        trimmed.chars().take(60).collect()
    }
}

pub struct InstanceStore {
    pub root: PathBuf,
    /// 版本文件不在 `root/.minecraft` 时使用，例如选中的目录本身就是 `.minecraft`。
    shared_override: Option<PathBuf>,
    /// 遗留实例记录不在 `root/instances` 时使用。
    instances_override: Option<PathBuf>,
}

impl InstanceStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        InstanceStore { root: root.into(), shared_override: None, instances_override: None }
    }

    pub fn with_shared(root: impl Into<PathBuf>, shared: impl Into<PathBuf>) -> Self {
        InstanceStore { root: root.into(), shared_override: Some(shared.into()), instances_override: None }
    }

    /// 版本目录和实例记录都放在用户选中的游戏目录里，不放到启动器数据目录。
    pub fn in_place(game_dir: impl Into<PathBuf>) -> Self {
        let game_dir = game_dir.into();
        InstanceStore {
            root: game_dir.clone(),
            shared_override: Some(game_dir.clone()),
            instances_override: Some(game_dir.join("pomelo-instances")),
        }
    }

    pub fn has_shared_override(&self) -> bool {
        self.shared_override.is_some()
    }

    /// 启动器数据根目录。
    /// - `POMELO_ROOT` 环境变量优先（仅供测试隔离覆盖）。
    /// - Windows 便携单文件默认使用 exe 所在目录（原地管理 `.minecraft`）。
    /// - macOS / Linux 打包安装目录通常只读，改用系统标准应用数据目录。
    pub fn default_root() -> PathBuf {
        if let Ok(root) = std::env::var("POMELO_ROOT") {
            if !root.trim().is_empty() {
                return PathBuf::from(root);
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("PomeloLauncher");
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
                return PathBuf::from(xdg).join("PomeloLauncher");
            }
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home)
                    .join(".local")
                    .join("share")
                    .join("PomeloLauncher");
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                return dir.to_path_buf();
            }
        }
        PathBuf::from(".")
    }

    pub fn instances_dir(&self) -> PathBuf {
        self.instances_override.clone().unwrap_or_else(|| self.root.join("instances"))
    }

    pub fn legacy_instance_dir(&self, id: &str) -> PathBuf {
        self.instances_dir().join(id)
    }

    /// 实例元数据和附属目录（backups/installer）：新版在 `versions/<id>/`，旧版在 `instances/<id>/`。
    pub fn instance_dir(&self, id: &str) -> PathBuf {
        let vdir = self.versions_dir().join(id);
        if vdir.join("pomelo.json").is_file() {
            return vdir;
        }
        let legacy = self.legacy_instance_dir(id);
        if legacy.join("instance.json").is_file() {
            return legacy;
        }
        vdir
    }

    /// 公共游戏目录：versions、libraries、assets 只放这里。
    pub fn shared_dir(&self) -> PathBuf {
        self.shared_override.clone().unwrap_or_else(|| self.root.join(".minecraft"))
    }
    pub fn versions_dir(&self) -> PathBuf {
        self.shared_dir().join("versions")
    }
    pub fn libraries_dir(&self) -> PathBuf {
        self.shared_dir().join("libraries")
    }
    pub fn assets_dir(&self) -> PathBuf {
        self.shared_dir().join("assets")
    }
    pub fn natives_dir(&self, version: &str) -> PathBuf {
        self.versions_dir().join(version).join("natives")
    }

    /// 这次启动用的游戏目录（`--gameDir`），按给定隔离模式与自定义目录解析。
    pub fn game_dir_of_resolved(&self, inst: &Instance, isolation: &str, custom_game_dir: Option<&str>) -> PathBuf {
        match normalize_isolation(isolation).as_str() {
            "off" => self.shared_dir(),
            "custom" => {
                if let Some(custom) = custom_game_dir.map(str::trim).filter(|s| !s.is_empty()) {
                    PathBuf::from(custom)
                } else if inst.version_isolated_layout {
                    self.versions_dir().join(&inst.id)
                } else {
                    self.legacy_instance_dir(&inst.id).join("minecraft")
                }
            }
            _ => {
                if inst.version_isolated_layout {
                    self.versions_dir().join(&inst.id)
                } else {
                    self.legacy_instance_dir(&inst.id).join("minecraft")
                }
            }
        }
    }

    /// 结合全局配置（`uses_global`）解析实例生效的游戏目录（`--gameDir`）。
    pub fn game_dir_with_config(&self, inst: &Instance, cfg: &crate::config::AppConfig) -> PathBuf {
        let (iso, custom) = crate::config::effective_isolation(cfg, inst);
        self.game_dir_of_resolved(inst, &iso, custom.as_deref())
    }

    /// 按实例自身字段解析游戏目录（无全局配置上下文时使用，如 CLI 或基础单测）。
    pub fn game_dir_of(&self, inst: &Instance) -> PathBuf {
        self.game_dir_of_resolved(inst, &inst.isolation, inst.custom_game_dir.as_deref())
    }

    /// 结合全局配置解析并准备实例游戏目录（桌面端推荐入口）。
    pub fn game_dir_for(&self, id: &str, cfg: &crate::config::AppConfig) -> PathBuf {
        if validate_instance_id(id).is_err() {
            return self.shared_dir();
        }
        match self.load(id) {
            Ok(inst) => {
                let _ = self.ensure_layout_with_config(&inst, cfg);
                self.game_dir_with_config(&inst, cfg)
            }
            Err(_) => self.versions_dir().join(id),
        }
    }

    pub fn game_dir(&self, id: &str) -> PathBuf {
        if validate_instance_id(id).is_err() {
            return self.shared_dir();
        }
        match self.load(id) {
            Ok(inst) => {
                let _ = self.ensure_layout(&inst);
                self.game_dir_of(&inst)
            }
            Err(_) => self.versions_dir().join(id),
        }
    }

    pub fn log_path_for(&self, id: &str, cfg: &crate::config::AppConfig) -> PathBuf {
        self.game_dir_for(id, cfg).join("logs").join("latest.log")
    }

    pub fn log_path(&self, id: &str) -> PathBuf {
        self.game_dir(id).join("logs").join("latest.log")
    }

    pub fn meta_file_of(&self, inst: &Instance) -> PathBuf {
        if inst.version_isolated_layout {
            self.versions_dir().join(&inst.id).join("pomelo.json")
        } else {
            self.legacy_instance_dir(&inst.id).join("instance.json")
        }
    }

    pub fn icon_path(&self, id: &str) -> PathBuf {
        self.instance_dir(id).join("icon.png")
    }

    pub fn read_icon_data_url(&self, id: &str) -> Option<String> {
        use base64::Engine as _;
        if validate_instance_id(id).is_err() {
            return None;
        }
        let path = self.icon_path(id);
        let bytes = std::fs::read(&path).ok()?;
        let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            "image/jpeg"
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            "image/webp"
        } else {
            "image/png"
        };
        Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
    }

    pub fn set_custom_icon(&self, id: &str, src: &Path) -> Result<()> {
        validate_instance_id(id)?;
        let meta = std::fs::metadata(src)?;
        if meta.len() > 10 * 1024 * 1024 {
            return Err(PomeloError::Verify("图标文件不能超过 10MB".into()));
        }
        let dst = self.icon_path(id);
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(src, dst)?;
        Ok(())
    }

    pub fn clear_custom_icon(&self, id: &str) -> Result<()> {
        validate_instance_id(id)?;
        let path = self.icon_path(id);
        if path.is_file() {
            std::fs::remove_file(path)?;
        }
        Ok(())
    }

    fn reconcile_version_dir(&self, dir_name: &str, vdir: &Path, inst: &mut Instance) {
        inst.version_isolated_layout = true;
        if inst.id != dir_name {
            let old_id = inst.id.clone();
            if inst.name == old_id {
                inst.name = dir_name.to_string();
            }
            if inst.launch_version.as_deref() == Some(old_id.as_str())
                && vdir.join(format!("{dir_name}.json")).is_file()
            {
                inst.launch_version = Some(dir_name.to_string());
            }
            inst.id = dir_name.to_string();
        }
        let _ = sync_from_hmcl_cfg(vdir, inst, false);
    }

    pub fn load(&self, id: &str) -> Result<Instance> {
        validate_instance_id(id)?;
        let vdir = self.versions_dir().join(id);
        let modern = vdir.join("pomelo.json");
        if modern.is_file() {
            let mut inst: Instance = serde_json::from_str(&std::fs::read_to_string(&modern)?)?;
            self.reconcile_version_dir(id, &vdir, &mut inst);
            return Ok(inst);
        }
        let legacy = self.legacy_instance_dir(id).join("instance.json");
        if legacy.is_file() {
            return Ok(serde_json::from_str(&std::fs::read_to_string(legacy)?)?);
        }
        Err(PomeloError::NotFound(format!("实例 {} 不存在", id)))
    }

    pub fn save(&self, inst: &Instance) -> Result<()> {
        validate_instance_id(&inst.id)?;
        let path = self.meta_file_of(inst);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, serde_json::to_vec_pretty(inst)?)?;
        if inst.version_isolated_layout {
            let vdir = self.versions_dir().join(&inst.id);
            let _ = write_hmcl_cfg(&vdir, inst);
        }
        Ok(())
    }

    pub fn list(&self) -> Vec<Instance> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        if let Ok(entries) = std::fs::read_dir(self.versions_dir()) {
            for entry in entries.flatten() {
                if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    continue;
                }
                let dir_name = entry.file_name().to_string_lossy().to_string();
                let vdir = entry.path();
                let path = vdir.join("pomelo.json");
                if let Ok(text) = std::fs::read_to_string(&path) {
                    if let Ok(mut inst) = serde_json::from_str::<Instance>(&text) {
                        self.reconcile_version_dir(&dir_name, &vdir, &mut inst);
                        if seen.insert(inst.id.clone()) {
                            out.push(inst);
                        }
                    }
                }
            }
        }
        if let Ok(entries) = std::fs::read_dir(self.instances_dir()) {
            for entry in entries.flatten() {
                let path = entry.path().join("instance.json");
                if let Ok(text) = std::fs::read_to_string(path) {
                    if let Ok(inst) = serde_json::from_str::<Instance>(&text) {
                        if seen.insert(inst.id.clone()) {
                            out.push(inst);
                        }
                    }
                }
            }
        }
        out.sort_by(|a, b| {
            b.favorite
                .cmp(&a.favorite)
                .then_with(|| b.last_played.as_deref().unwrap_or("").cmp(a.last_played.as_deref().unwrap_or("")))
                .then_with(|| b.created_at.cmp(&a.created_at))
        });
        out
    }

    /// 校验实例名称合法性并确保不与现有实例或非底座版本目录重名（忽略大小写）。
    pub fn ensure_name_available(
        &self,
        name: &str,
        exclude_id: Option<&str>,
        mc_version: Option<&str>,
        loader: Option<&str>,
    ) -> Result<String> {
        let name = name.trim();
        validate_instance_name(name)?;
        let id = sanitize_id_name(name);
        validate_instance_id(&id)?;

        let is_excluded = |cand: &str| {
            exclude_id.is_some_and(|ex| ex.eq_ignore_ascii_case(cand))
        };

        // 1. 已有实例（含 pomelo.json 与遗留目录）不允许重名或目录 ID 冲突（忽略大小写）
        for inst in self.list() {
            if is_excluded(&inst.id) {
                continue;
            }
            if inst.name.trim().eq_ignore_ascii_case(name)
                || inst.id.eq_ignore_ascii_case(&id)
                || sanitize_id_name(&inst.name).eq_ignore_ascii_case(&id)
            {
                return Err(PomeloError::Verify(format!(
                    "实例名称「{name}」已存在，请更换其他名称"
                )));
            }
        }

        // 2. 检查 versions/ 下是否存在同名目录（不区分大小写，适配 Windows NTFS）
        if let Ok(rd) = std::fs::read_dir(self.versions_dir()) {
            for entry in rd.flatten() {
                if !entry.path().is_dir() {
                    continue;
                }
                let dir_name = entry.file_name().to_string_lossy().to_string();
                if is_excluded(&dir_name) {
                    continue;
                }
                if dir_name.eq_ignore_ascii_case(&id) {
                    let has_meta = entry.path().join("pomelo.json").is_file()
                        || entry.path().join("hmclversion.cfg").is_file();
                    if has_meta {
                        return Err(PomeloError::Verify(format!(
                            "实例名称「{name}」已存在，请更换其他名称"
                        )));
                    }
                    // 若目录中已有原版底座 JSON，仅允许同名原版实例复用，避免加载器实例覆盖底座 JSON
                    let has_ver_json = entry.path().join(format!("{dir_name}.json")).is_file();
                    if has_ver_json {
                        let allows_base_reuse = mc_version.is_some_and(|v| v.eq_ignore_ascii_case(&dir_name))
                            && loader.is_some_and(|l| l.eq_ignore_ascii_case("vanilla"));
                        if !allows_base_reuse {
                            return Err(PomeloError::Verify(format!(
                                "目录 versions/{dir_name} 已被其他版本底座占用，请更换其他实例名称"
                            )));
                        }
                    }
                }
            }
        }

        // 3. 检查遗留实例记录
        if !is_excluded(&id) && self.legacy_instance_dir(&id).join("instance.json").is_file() {
            return Err(PomeloError::Verify(format!(
                "实例名称「{name}」已存在，请更换其他名称"
            )));
        }

        Ok(id)
    }

    pub fn create(&self, name: &str, mc_version: &str, loader: &str, isolation: &str) -> Result<Instance> {
        let name = name.trim();
        let id = self.ensure_name_available(name, None, Some(mc_version), Some(loader))?;
        let inst = Instance {
            id,
            name: name.to_string(),
            mc_version: mc_version.to_string(),
            loader: loader.to_string(),
            loader_version: None,
            created_at: chrono_like_now(),
            memory_mb: default_memory(),
            auto_memory: None,
            java_path: None,
            installed: false,
            last_played: None,
            launch_version: None,
            uses_global: true,
            isolation: normalize_isolation(isolation),
            custom_game_dir: None,
            favorite: false,
            tag: None,
            play_time_secs: 0,
            gc: None,
            jvm_args: None,
            window_width: None,
            window_height: None,
            fullscreen: false,
            auto_server: None,
            version_isolated_layout: true,
            last_account_id: None,
            modpack: None,
        };
        self.save(&inst)?;
        let _ = self.ensure_layout(&inst);
        Ok(inst)
    }

    /// 按 HMCL 规范重命名实例：同步重命名 `versions/<id>/` 目录及内部 `<id>.json` / `<id>.jar`。
    pub fn rename(&self, id: &str, new_name: &str) -> Result<Instance> {
        let new_name = new_name.trim();
        let mut inst = self.load(id)?;
        let new_id = self.ensure_name_available(
            new_name,
            Some(id),
            Some(&inst.mc_version),
            Some(&inst.loader),
        )?;

        if inst.version_isolated_layout && new_id != id {
            let old_dir = self.versions_dir().join(id);
            let new_dir = self.versions_dir().join(&new_id);
            let case_only = new_id.eq_ignore_ascii_case(id);
            if !case_only && new_dir.exists() {
                return Err(PomeloError::Verify(format!("实例名称「{new_name}」已存在，请更换其他名称")));
            }
            self.unlink_shared_links(id);
            if old_dir.is_dir() {
                std::fs::rename(&old_dir, &new_dir)?;
                let old_json = new_dir.join(format!("{id}.json"));
                let new_json = new_dir.join(format!("{new_id}.json"));
                let old_jar = new_dir.join(format!("{id}.jar"));
                let new_jar = new_dir.join(format!("{new_id}.jar"));
                let has_own_jar = old_jar.is_file();
                if has_own_jar {
                    std::fs::rename(&old_jar, &new_jar)?;
                }
                if old_json.is_file() {
                    if let Ok(raw) = std::fs::read_to_string(&old_json) {
                        if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw) {
                            if let Some(obj) = val.as_object_mut() {
                                obj.insert("id".into(), serde_json::Value::String(new_id.clone()));
                                let jar_matches_old = obj.get("jar").and_then(|v| v.as_str()) == Some(id);
                                if jar_matches_old || (has_own_jar && obj.get("inheritsFrom").is_none()) {
                                    obj.insert("jar".into(), serde_json::Value::String(new_id.clone()));
                                }
                            }
                            if let Ok(bytes) = serde_json::to_vec_pretty(&val) {
                                if case_only {
                                    let _ = std::fs::rename(&old_json, &new_json);
                                    std::fs::write(&new_json, bytes)?;
                                } else {
                                    std::fs::write(&new_json, bytes)?;
                                    let _ = std::fs::remove_file(&old_json);
                                }
                            }
                        } else {
                            let _ = std::fs::rename(&old_json, &new_json);
                        }
                    } else {
                        let _ = std::fs::rename(&old_json, &new_json);
                    }
                }
            }
            if inst.launch_version.as_deref() == Some(id)
                || new_dir.join(format!("{new_id}.json")).is_file()
            {
                inst.launch_version = Some(new_id.clone());
            }
            inst.id = new_id;
        }
        inst.name = new_name.to_string();
        self.save(&inst)?;
        let _ = self.ensure_layout(&inst);
        Ok(inst)
    }

    pub fn clone_instance(&self, id: &str, new_name: &str, include_saves: bool) -> Result<Instance> {
        let src = self.load(id)?;
        let mut cloned = self.create(new_name, &src.mc_version, &src.loader, &src.isolation)?;
        cloned.loader_version = src.loader_version.clone();
        cloned.memory_mb = src.memory_mb;
        cloned.auto_memory = src.auto_memory;
        cloned.java_path = src.java_path.clone();
        cloned.installed = src.installed;
        cloned.launch_version = src.launch_version.clone();
        cloned.uses_global = src.uses_global;
        cloned.custom_game_dir = src.custom_game_dir.clone();
        cloned.tag = src.tag.clone();
        cloned.gc = src.gc.clone();
        cloned.jvm_args = src.jvm_args.clone();
        cloned.window_width = src.window_width;
        cloned.window_height = src.window_height;
        cloned.fullscreen = src.fullscreen;
        cloned.auto_server = src.auto_server.clone();

        // 复制独立版本 JSON / JAR 至克隆实例目录（目录即实例）
        let src_lv = launch_id(&src);
        let src_json = self.versions_dir().join(&src_lv).join(format!("{src_lv}.json"));
        let dst_ver_dir = self.versions_dir().join(&cloned.id);
        let _ = std::fs::create_dir_all(&dst_ver_dir);
        if src_json.is_file() {
            if let Ok(raw) = std::fs::read_to_string(&src_json) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw) {
                    if let Some(obj) = val.as_object_mut() {
                        obj.insert("id".into(), serde_json::Value::String(cloned.id.clone()));
                        if obj.get("inheritsFrom").is_none() {
                            obj.insert("jar".into(), serde_json::Value::String(cloned.id.clone()));
                        }
                    }
                    if let Ok(bytes) = serde_json::to_vec_pretty(&val) {
                        let _ = std::fs::write(dst_ver_dir.join(format!("{}.json", cloned.id)), bytes);
                        cloned.launch_version = Some(cloned.id.clone());
                    }
                }
            }
        }
        let src_jar = self.versions_dir().join(&src_lv).join(format!("{src_lv}.jar"));
        let fallback_jar = self.versions_dir().join(&src.mc_version).join(format!("{}.jar", src.mc_version));
        let chosen_jar = if src_jar.is_file() { Some(src_jar) } else if fallback_jar.is_file() { Some(fallback_jar) } else { None };
        if let Some(sj) = chosen_jar {
            let _ = std::fs::copy(sj, dst_ver_dir.join(format!("{}.jar", cloned.id)));
        }

        cloned.installed = is_installed(self, &cloned);
        self.save(&cloned)?;
        self.ensure_layout(&cloned)?;

        if normalize_isolation(&src.isolation) != "off" && normalize_isolation(&cloned.isolation) != "off" {
            let src_dir = self.game_dir_of(&src);
            let dst_dir = self.game_dir_of(&cloned);
            let mut subdirs = vec!["mods", "resourcepacks", "shaderpacks", "config"];
            if include_saves {
                subdirs.push("saves");
            }
            for sub in subdirs {
                let s = src_dir.join(sub);
                let d = dst_dir.join(sub);
                if s.is_dir() && !is_reparse(&s) && !is_reparse(&d) {
                    let _ = copy_tree_skip_links(&s, &d);
                }
            }
            for file in ["options.txt", "servers.dat"] {
                let f = src_dir.join(file);
                if f.is_file() {
                    let _ = std::fs::copy(&f, dst_dir.join(file));
                }
            }
        }
        Ok(cloned)
    }

    /// 删实例记录及其专属内容；若为标准版本布局，保留版本 json/jar 给 `delete_version` 判断是否被共享引用。
    pub fn remove_instance(&self, id: &str) -> Result<()> {
        validate_instance_id(id)?;
        let inst = self.load(id).ok();
        self.unlink_shared_links(id);
        let legacy = self.legacy_instance_dir(id);
        if legacy.is_dir() {
            std::fs::remove_dir_all(&legacy)?;
        }
        let vdir = self.versions_dir().join(id);
        if vdir.is_dir() && inst.as_ref().is_some_and(|i| i.version_isolated_layout) {
            let _ = std::fs::remove_file(vdir.join("pomelo.json"));
            let _ = std::fs::remove_file(vdir.join("hmclversion.cfg"));
            for sub in ["mods", "saves", "resourcepacks", "shaderpacks", "config", "logs", "screenshots", "backups", "crash-reports"] {
                let p = vdir.join(sub);
                if p.is_dir() && !is_reparse(&p) {
                    let _ = std::fs::remove_dir_all(p);
                }
            }
            for file in ["options.txt", "servers.dat", "optionsshaders.txt"] {
                let p = vdir.join(file);
                if p.is_file() {
                    let _ = std::fs::remove_file(p);
                }
            }
            if dir_empty(&vdir) {
                let _ = std::fs::remove_dir(&vdir);
            }
        }
        Ok(())
    }

    /// 删除实例。若没有其他实例还在用同一版本，一并删掉 `versions/<版本>`。
    pub fn delete_version(&self, id: &str) -> Result<bool> {
        let inst = self.load(id)?;
        let version = launch_id(&inst);
        self.remove_instance(id)?;
        let still_used_by = |target_ver: &str, others: &[Instance]| {
            others
                .iter()
                .any(|other| launch_id(other) == target_ver || other.mc_version == target_ver)
        };
        let others = self.list();
        let mut removed_base = false;
        let mut candidates = vec![(version.clone(), true)];
        if id != version {
            candidates.push((id.to_string(), false));
        }
        for (ver, is_base) in candidates {
            if still_used_by(&ver, &others) {
                continue;
            }
            validate_instance_id(&ver)?;
            let versions = self.versions_dir();
            let dir = versions.join(&ver);
            if !dir.is_dir() {
                if is_base {
                    removed_base = true;
                }
                continue;
            }
            let canon_dir = std::fs::canonicalize(&dir)?;
            let canon_versions = std::fs::canonicalize(&versions)?;
            if canon_dir == canon_versions || !canon_dir.starts_with(&canon_versions) {
                return Err(PomeloError::Verify("版本路径不安全".into()));
            }
            std::fs::remove_dir_all(&canon_dir)?;
            if is_base {
                removed_base = true;
            }
        }
        Ok(removed_base)
    }

    /// 按指定隔离模式与自定义目录准备游戏目录布局。
    pub fn ensure_layout_resolved(
        &self,
        inst: &Instance,
        isolation: &str,
        custom_game_dir: Option<&str>,
    ) -> std::io::Result<()> {
        std::fs::create_dir_all(self.shared_dir())?;
        self.adopt_legacy(inst)?;
        let mode = normalize_isolation(isolation);
        if mode == "off" {
            for name in ["mods", "saves", "resourcepacks", "shaderpacks", "config", "logs"] {
                let _ = std::fs::create_dir_all(self.shared_dir().join(name));
            }
            return Ok(());
        }
        let game = self.game_dir_of_resolved(inst, &mode, custom_game_dir);
        std::fs::create_dir_all(&game)?;
        std::fs::create_dir_all(game.join("saves"))?;
        std::fs::create_dir_all(game.join("logs"))?;
        for name in shared_link_names() {
            let link = game.join(name);
            let target = self.shared_dir().join(name);
            std::fs::create_dir_all(&target)?;
            if mode == "saves" {
                ensure_shared_link(&link, &target)?;
            } else if is_reparse(&link) {
                let _ = std::fs::remove_dir(&link);
                std::fs::create_dir_all(&link)?;
            } else {
                std::fs::create_dir_all(&link)?;
            }
        }
        Ok(())
    }

    pub fn ensure_layout_with_config(&self, inst: &Instance, cfg: &crate::config::AppConfig) -> std::io::Result<()> {
        let (iso, custom) = crate::config::effective_isolation(cfg, inst);
        self.ensure_layout_resolved(inst, &iso, custom.as_deref())
    }

    /// 把旧的「每实例一份 .minecraft」收进公共目录，并按隔离档准备游戏目录。
    pub fn ensure_layout(&self, inst: &Instance) -> std::io::Result<()> {
        self.ensure_layout_resolved(inst, &inst.isolation, inst.custom_game_dir.as_deref())
    }

    pub fn adopt_legacy_if_needed(&self, inst: &Instance) {
        if self.legacy_instance_dir(&inst.id).join(".minecraft").is_dir() {
            let _ = self.adopt_legacy(inst);
        }
    }

    fn adopt_legacy(&self, inst: &Instance) -> std::io::Result<()> {
        let old = self.legacy_instance_dir(&inst.id).join(".minecraft");
        if !old.is_dir() {
            return Ok(());
        }
        for name in ["versions", "libraries", "assets"] {
            merge_tree(&old.join(name), &self.shared_dir().join(name))?;
        }
        if normalize_isolation(&inst.isolation) != "off" {
            let dest = self.game_dir_of(inst);
            std::fs::create_dir_all(&dest)?;
            for name in ["mods", "saves", "resourcepacks", "shaderpacks", "config", "logs", "screenshots"] {
                let from = old.join(name);
                let to = dest.join(name);
                if from.exists() && !is_reparse(&from) {
                    merge_tree(&from, &to)?;
                }
            }
            let options = old.join("options.txt");
            if options.is_file() && !dest.join("options.txt").exists() {
                let _ = std::fs::rename(&options, dest.join("options.txt"));
            }
        }
        Ok(())
    }

    fn unlink_shared_links(&self, id: &str) {
        for base in [
            self.versions_dir().join(id),
            self.legacy_instance_dir(id).join("minecraft"),
        ] {
            for name in shared_link_names() {
                let path = base.join(name);
                if is_reparse(&path) {
                    let _ = std::fs::remove_dir(&path);
                }
            }
        }
    }
}

pub fn now_local_minute() -> String {
    chrono_like_now()
}

fn chrono_like_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days as i64);
    format!("{:04}-{:02}-{:02} {:02}:{:02}", y, m, d, rem / 3600, (rem % 3600) / 60)
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 校验实例目录结构是否完整（供 UI 显示“已安装”）。
/// 注意：非原版实例必须拥有 `launch_version` 且对应加载器 JSON 存在，否则不能误判为已安装而回退原版。
pub fn is_installed(store: &InstanceStore, inst: &Instance) -> bool {
    let self_json = store.versions_dir().join(&inst.id).join(format!("{}.json", inst.id));
    let self_jar = store.versions_dir().join(&inst.id).join(format!("{}.jar", inst.id));
    if self_json.is_file() && self_jar.is_file() {
        return true;
    }
    let base_jar = store
        .versions_dir()
        .join(&inst.mc_version)
        .join(format!("{}.jar", inst.mc_version));
    let base_json = store
        .versions_dir()
        .join(&inst.mc_version)
        .join(format!("{}.json", inst.mc_version));
    if inst.loader != "vanilla" {
        let Some(lv) = inst.launch_version.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
            return false;
        };
        let lv_json = store.versions_dir().join(lv).join(format!("{lv}.json"));
        let lv_jar = store.versions_dir().join(lv).join(format!("{lv}.jar"));
        return lv_json.is_file() && (lv_jar.is_file() || (base_jar.is_file() && base_json.is_file()));
    }
    let lv = launch_id(inst);
    let lv_json = store.versions_dir().join(&lv).join(format!("{lv}.json"));
    let lv_jar = store.versions_dir().join(&lv).join(format!("{lv}.jar"));
    lv_json.is_file() && (lv_jar.is_file() || (base_jar.is_file() && base_json.is_file()))
}

/// 跨游戏目录复制或迁移实例（含游戏内容、`pomelo.json` 与关联版本文件）。
pub fn migrate_instance(
    src: &InstanceStore,
    dst: &InstanceStore,
    id: &str,
    move_files: bool,
) -> Result<Instance> {
    let mut inst = src.load(id)?;
    let new_id = dst.ensure_name_available(&inst.name, None, Some(&inst.mc_version), Some(&inst.loader))?;
    inst.id = new_id.clone();
    inst.version_isolated_layout = true;
    dst.save(&inst)?;
    dst.ensure_layout(&inst)?;

    // 复制游戏内容（跳过联接点）
    if normalize_isolation(&inst.isolation) != "off" {
        let src_game = src.game_dir_of(&src.load(id)?);
        let dst_game = dst.game_dir_of(&inst);
        for sub in ["mods", "saves", "resourcepacks", "shaderpacks", "config", "screenshots"] {
            let s = src_game.join(sub);
            let d = dst_game.join(sub);
            if s.is_dir() && !is_reparse(&s) && !is_reparse(&d) {
                let _ = copy_tree_skip_links(&s, &d);
            }
        }
        for file in ["options.txt", "servers.dat", "optionsshaders.txt"] {
            let f = src_game.join(file);
            if f.is_file() {
                let _ = std::fs::copy(&f, dst_game.join(file));
            }
        }
    }
    let icon = src.icon_path(id);
    if icon.is_file() {
        let _ = std::fs::copy(&icon, dst.icon_path(&new_id));
    }

    // 复制关联版本 json/jar（若目标目录尚无）
    let lv = launch_id(&inst);
    for ver in [lv.as_str(), inst.mc_version.as_str()] {
        if validate_instance_id(ver).is_err() {
            continue;
        }
        let sdir = src.versions_dir().join(ver);
        let ddir = dst.versions_dir().join(ver);
        let _ = std::fs::create_dir_all(&ddir);
        for ext in ["json", "jar"] {
            let sf = sdir.join(format!("{ver}.{ext}"));
            let df = ddir.join(format!("{ver}.{ext}"));
            if sf.is_file() && !df.exists() {
                let _ = std::fs::copy(&sf, &df);
            }
        }
    }

    inst.installed = is_installed(dst, &inst);
    dst.save(&inst)?;
    if move_files {
        let _ = src.delete_version(id);
    }
    Ok(inst)
}

/// 实例实际启动的版本 id
pub fn launch_id(inst: &Instance) -> String {
    inst.launch_version.clone().unwrap_or_else(|| inst.mc_version.clone())
}

const fn shared_link_names() -> [&'static str; 4] {
    ["mods", "resourcepacks", "shaderpacks", "config"]
}

fn copy_tree_skip_links(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)?.flatten() {
        let p = entry.path();
        if is_reparse(&p) {
            continue;
        }
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_tree_skip_links(&p, &target)?;
        } else if p.is_file() {
            std::fs::copy(&p, &target)?;
        }
    }
    Ok(())
}

fn merge_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    if !from.exists() || is_reparse(from) {
        return Ok(());
    }
    if !to.exists() {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        return std::fs::rename(from, to);
    }
    if from.is_dir() {
        for entry in std::fs::read_dir(from)?.flatten() {
            merge_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        if dir_empty(from) {
            let _ = std::fs::remove_dir(from);
        }
    }
    Ok(())
}

fn dir_empty(path: &Path) -> bool {
    std::fs::read_dir(path).map(|mut it| it.next().is_none()).unwrap_or(false)
}

pub fn is_reparse(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        path.symlink_metadata()
            .map(|m| m.file_attributes() & 0x400 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        path.symlink_metadata().map(|m| m.file_type().is_symlink()).unwrap_or(false)
    }
}

fn ensure_shared_link(link: &Path, target: &Path) -> std::io::Result<()> {
    if is_reparse(link) || link.symlink_metadata().map(|m| m.file_type().is_symlink()).unwrap_or(false) {
        return Ok(());
    }
    if link.exists() {
        if link.is_dir() && dir_empty(link) {
            std::fs::remove_dir(link)?;
        } else {
            return Ok(());
        }
    }
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent)?;
    }
    link_dir(link, target)
}

fn link_dir(link: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .creation_flags(0x0800_0000)
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other("无法建立目录联接"))
        }
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, link)
    }
}

pub fn ensure_dir(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(label: &str) -> (InstanceStore, PathBuf) {
        let root = std::env::temp_dir().join(format!("pomelo-iso-{}-{}", label, std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        (InstanceStore::new(&root), root)
    }

    #[test]
    fn rejects_unsafe_instance_ids() {
        assert!(validate_instance_id("").is_err());
        assert!(validate_instance_id("..").is_err());
        assert!(validate_instance_id("../evil").is_err());
        assert!(validate_instance_id("a/b").is_err());
        assert!(validate_instance_id("C:drive").is_err());
        assert!(validate_instance_id("my-survival-1.21").is_ok());
    }

    #[test]
    fn versions_are_shared_and_game_dirs_follow_isolation() {
        let (store, root) = temp_store("paths");
        let full = store.create("完全", "1.21.1", "fabric", "full").unwrap();
        let off = store.create("共用", "1.21.1", "vanilla", "off").unwrap();
        assert_eq!(store.versions_dir(), root.join(".minecraft").join("versions"));
        assert_eq!(store.game_dir(&full.id), root.join(".minecraft").join("versions").join(&full.id));
        assert!(store.versions_dir().join(&full.id).join("pomelo.json").is_file());
        assert_eq!(store.game_dir(&off.id), store.shared_dir());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clone_and_rename_preserve_config_and_mods() {
        let (store, root) = temp_store("clone");
        let src = store.create("原版服", "1.21.4", "fabric", "full").unwrap();
        std::fs::create_dir_all(store.game_dir(&src.id).join("mods")).unwrap();
        std::fs::write(store.game_dir(&src.id).join("mods").join("sodium.jar"), b"jar").unwrap();
        let renamed = store.rename(&src.id, "生存服").unwrap();
        assert_eq!(renamed.name, "生存服");
        assert_eq!(renamed.id, "生存服");
        assert!(store.versions_dir().join("生存服").join("pomelo.json").is_file());
        assert!(store.versions_dir().join("生存服").join("hmclversion.cfg").is_file());
        let cloned = store.clone_instance(&renamed.id, "生存服副本", false).unwrap();
        assert_eq!(cloned.mc_version, "1.21.4");
        assert!(store.game_dir(&cloned.id).join("mods").join("sodium.jar").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_per_instance_minecraft_moves_into_shared_versions() {
        let (store, root) = temp_store("legacy");
        let inst = store.create("旧实例", "1.20.1", "vanilla", "full").unwrap();
        let old = store.legacy_instance_dir(&inst.id).join(".minecraft");
        let version = old.join("versions").join("1.20.1");
        std::fs::create_dir_all(&version).unwrap();
        std::fs::write(version.join("1.20.1.jar"), b"jar").unwrap();
        std::fs::create_dir_all(old.join("mods")).unwrap();
        std::fs::write(old.join("mods").join("demo.jar"), b"mod").unwrap();
        store.ensure_layout(&inst).unwrap();
        assert!(store.versions_dir().join("1.20.1").join("1.20.1.jar").is_file());
        assert!(store.game_dir(&inst.id).join("mods").join("demo.jar").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn saves_mode_links_mods_to_the_shared_folder() {
        let (store, root) = temp_store("saves");
        let inst = store.create("存档隔离", "1.21.4", "vanilla", "saves").unwrap();
        store.ensure_layout(&inst).unwrap();
        let mods = store.game_dir(&inst.id).join("mods");
        assert!(is_reparse(&mods), "mods 应该联到公共目录");
        std::fs::write(store.shared_dir().join("mods").join("shared.jar"), b"s").unwrap();
        assert!(mods.join("shared.jar").is_file());
        store.remove_instance(&inst.id).unwrap();
        assert!(store.shared_dir().join("mods").join("shared.jar").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_version_removes_files_only_when_unused() {
        let (store, root) = temp_store("delver");
        let keep = store.create("留下", "1.20.1", "vanilla", "full").unwrap();
        let drop_one = store.create("删掉", "1.20.1", "vanilla", "full").unwrap();
        let ver = store.versions_dir().join("1.20.1");
        std::fs::create_dir_all(&ver).unwrap();
        std::fs::write(ver.join("1.20.1.json"), b"{}").unwrap();
        assert!(!store.delete_version(&drop_one.id).unwrap());
        assert!(ver.join("1.20.1.json").is_file());
        assert!(store.delete_version(&keep.id).unwrap());
        assert!(!ver.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn modded_without_launch_version_is_not_installed_and_migration_copies_files() {
        let (src, root_src) = temp_store("mig-src");
        let (dst, root_dst) = temp_store("mig-dst");

        let mut fab = src.create("模组服", "1.21.1", "fabric", "full").unwrap();
        let vbase = src.versions_dir().join("1.21.1");
        std::fs::create_dir_all(&vbase).unwrap();
        std::fs::write(vbase.join("1.21.1.json"), b"{}").unwrap();
        std::fs::write(vbase.join("1.21.1.jar"), b"jar").unwrap();
        // 没有 launch_version 时，绝不能判为已安装
        assert!(!is_installed(&src, &fab));

        let flv = src.versions_dir().join("fabric-loader-0.16.9-1.21.1");
        std::fs::create_dir_all(&flv).unwrap();
        std::fs::write(flv.join("fabric-loader-0.16.9-1.21.1.json"), b"{}").unwrap();
        fab.launch_version = Some("fabric-loader-0.16.9-1.21.1".into());
        src.save(&fab).unwrap();
        assert!(is_installed(&src, &fab));

        let mod_file = src.game_dir(&fab.id).join("mods").join("sodium.jar");
        std::fs::write(&mod_file, b"mod").unwrap();

        let migrated = migrate_instance(&src, &dst, &fab.id, false).unwrap();
        assert!(migrated.installed);
        assert!(dst.game_dir(&migrated.id).join("mods").join("sodium.jar").is_file());
        assert!(src.load(&fab.id).is_ok());

        // 目标目录已存在同名实例时禁止重复迁移
        assert!(migrate_instance(&src, &dst, &fab.id, true).is_err());

        let (dst2, root_dst2) = temp_store("mig-dst2");
        let moved = migrate_instance(&src, &dst2, &fab.id, true).unwrap();
        assert!(dst2.game_dir(&moved.id).join("mods").join("sodium.jar").is_file());
        assert!(src.load(&fab.id).is_err());

        let _ = std::fs::remove_dir_all(&root_src);
        let _ = std::fs::remove_dir_all(&root_dst);
        let _ = std::fs::remove_dir_all(&root_dst2);
    }

    #[test]
    fn hmcl_cfg_bidirectional_sync_preserves_unknown_fields_and_global_isolation() {
        let (store, root) = temp_store("hmcl-sync");
        let mut inst = store.create("互通测试", "1.21.1", "fabric", "full").unwrap();
        assert!(inst.uses_global);

        // 全局隔离模式动态控制 uses_global=true 实例的 gameDir
        let mut cfg = crate::config::AppConfig::default();
        cfg.isolation = "off".into();
        assert_eq!(store.game_dir_with_config(&inst, &cfg), store.shared_dir());
        cfg.isolation = "full".into();
        assert_eq!(store.game_dir_with_config(&inst, &cfg), store.versions_dir().join(&inst.id));
        let custom_dir = root.join("custom-mc");
        cfg.isolation = "custom".into();
        cfg.custom_game_dir = custom_dir.display().to_string();
        assert_eq!(store.game_dir_with_config(&inst, &cfg), custom_dir);

        // 注入 HMCL 专有扩展字段，Pomelo 保存时必须无损保留
        let hmcl_path = store.versions_dir().join(&inst.id).join("hmclversion.cfg");
        let mut raw: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&hmcl_path).unwrap()).unwrap();
        raw.as_object_mut().unwrap().insert("wrapper".into(), serde_json::Value::String("mangohud".into()));
        std::fs::write(&hmcl_path, serde_json::to_vec_pretty(&raw).unwrap()).unwrap();

        inst.memory_mb = 6144;
        store.save(&inst).unwrap();
        let after: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&hmcl_path).unwrap()).unwrap();
        assert_eq!(after.get("wrapper").and_then(|v| v.as_str()), Some("mangohud"));
        assert_eq!(after.get("maxMemory").and_then(|v| v.as_u64()), Some(6144));

        // 模拟 HMCL 外部修改 hmclversion.cfg（强制晚于 pomelo.json）
        std::thread::sleep(std::time::Duration::from_millis(50));
        let ext_custom = root.join("hmcl-custom");
        std::fs::write(
            &hmcl_path,
            serde_json::json!({
                "usesGlobal": false,
                "gameDirType": 2,
                "gameDir": ext_custom.display().to_string(),
                "maxMemory": 8192,
                "fullscreen": true,
                "wrapper": "mangohud"
            })
            .to_string(),
        )
        .unwrap();
        let reloaded = store.load(&inst.id).unwrap();
        assert!(!reloaded.uses_global);
        assert_eq!(reloaded.isolation, "custom");
        assert_eq!(reloaded.memory_mb, 8192);
        assert!(reloaded.fullscreen);
        assert_eq!(store.game_dir_with_config(&reloaded, &cfg), ext_custom);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rename_updates_version_dir_json_jar_and_reconciles_external_rename() {
        let (store, root) = temp_store("hmcl-rename");
        let inst = store.create("OldVer", "1.21.1", "vanilla", "full").unwrap();
        let old_dir = store.versions_dir().join(&inst.id);
        std::fs::write(old_dir.join("OldVer.json"), r#"{"id":"OldVer","jar":"OldVer"}"#).unwrap();
        std::fs::write(old_dir.join("OldVer.jar"), b"fake-jar").unwrap();

        let renamed = store.rename(&inst.id, "NewVer").unwrap();
        assert_eq!(renamed.id, "NewVer");
        assert!(!old_dir.exists());
        let new_dir = store.versions_dir().join("NewVer");
        assert!(new_dir.join("NewVer.jar").is_file());
        let json_val: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(new_dir.join("NewVer.json")).unwrap()).unwrap();
        assert_eq!(json_val.get("id").and_then(|v| v.as_str()), Some("NewVer"));
        assert_eq!(json_val.get("jar").and_then(|v| v.as_str()), Some("NewVer"));

        // 模拟用户在 HMCL/资源管理器中直接重命名目录
        let ext_dir = store.versions_dir().join("RenamedByHMCL");
        std::fs::rename(&new_dir, &ext_dir).unwrap();
        let listed = store.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "RenamedByHMCL");
        assert_eq!(listed[0].name, "RenamedByHMCL");
        assert!(store.load("RenamedByHMCL").is_ok());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn duplicate_and_invalid_instance_names_are_rejected() {
        let (store, root) = temp_store("name-validation");
        let a = store.create("MyPack", "1.21.1", "fabric", "full").unwrap();
        assert_eq!(a.id, "MyPack");

        // 同名与仅大小写不同均拒绝
        assert!(store.create("MyPack", "1.21.1", "vanilla", "full").is_err());
        assert!(store.create("mypack", "1.21.1", "fabric", "full").is_err());
        assert!(store.create("  MyPack  ", "1.21.4", "neoforge", "full").is_err());

        // 空名、非法字符、保留名、超长名均拒绝
        assert!(store.create("   ", "1.21.1", "vanilla", "full").is_err());
        assert!(store.create("a/b", "1.21.1", "vanilla", "full").is_err());
        assert!(store.create("pack:1", "1.21.1", "vanilla", "full").is_err());
        assert!(store.create("pack..", "1.21.1", "vanilla", "full").is_err());
        assert!(store.create("CON", "1.21.1", "vanilla", "full").is_err());
        assert!(store.create(&"a".repeat(61), "1.21.1", "vanilla", "full").is_err());

        // 克隆重名与重命名冲突均拒绝
        assert!(store.clone_instance(&a.id, "mypack", false).is_err());
        let b = store.create("OtherPack", "1.21.1", "vanilla", "full").unwrap();
        assert!(store.rename(&b.id, "MyPack").is_err());
        assert!(store.rename(&b.id, "mypack").is_err());

        // 存在纯原版底座目录 versions/1.21.1/1.21.1.json 时：
        // 允许原版 1.21.1 复用，拒绝 Fabric 1.21.1 覆盖底座
        let base_dir = store.versions_dir().join("1.21.1");
        std::fs::create_dir_all(&base_dir).unwrap();
        std::fs::write(base_dir.join("1.21.1.json"), r#"{"id":"1.21.1"}"#).unwrap();
        assert!(store.create("1.21.1", "1.21.1", "fabric", "full").is_err());
        assert!(store.create("1.21.1", "1.21.1", "vanilla", "full").is_ok());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn modpack_delta_removes_only_obsolete_unprotected_files() {
        let (_store, root) = temp_store("modpack-delta");
        let game = root.join("game");
        std::fs::create_dir_all(game.join("mods")).unwrap();
        std::fs::create_dir_all(game.join("saves/world1")).unwrap();
        std::fs::write(game.join("mods/old-mod.jar"), b"old").unwrap();
        std::fs::write(game.join("mods/kept-mod.jar"), b"kept").unwrap();
        std::fs::write(game.join("mods/user-extra.jar"), b"user").unwrap();
        std::fs::write(game.join("saves/world1/level.dat"), b"save").unwrap();
        std::fs::write(game.join("options.txt"), b"opts").unwrap();

        let old_managed = vec![
            "mods/old-mod.jar".into(),
            "mods/kept-mod.jar".into(),
            "saves/world1/level.dat".into(),
            "options.txt".into(),
        ];
        let new_managed = vec!["mods/kept-mod.jar".into(), "mods/new-mod.jar".into()];
        let removed = compute_modpack_removed_files(&old_managed, &new_managed);
        assert_eq!(removed, vec!["mods/old-mod.jar".to_string()]);

        let count = remove_managed_files(&game, &removed);
        assert_eq!(count, 1);
        assert!(!game.join("mods/old-mod.jar").exists());
        assert!(game.join("mods/kept-mod.jar").is_file());
        assert!(game.join("mods/user-extra.jar").is_file());
        assert!(game.join("saves/world1/level.dat").is_file());
        assert!(game.join("options.txt").is_file());

        let _ = std::fs::remove_dir_all(&root);
    }
}
