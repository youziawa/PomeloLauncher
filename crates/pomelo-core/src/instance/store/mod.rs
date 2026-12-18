//! 实例存储与版本管理（接轨标准 `.minecraft/versions/<id>/` 布局）。

pub mod hmcl_cfg;
pub mod junction;
pub mod layout;
pub mod modpack_state;
pub mod ops;

#[cfg(test)]
mod tests;

pub use hmcl_cfg::{normalize_isolation, sync_from_hmcl_cfg, write_hmcl_cfg};
pub use junction::{ensure_dir, is_reparse};
pub use layout::{is_installed, launch_id, migrate_instance, now_local_minute};
pub use modpack_state::{
    compute_modpack_removed_files, is_protected_user_path, remove_managed_files, ModpackMeta,
};

use crate::error::{PomeloError, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub(crate) fn default_memory() -> u32 {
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
    #[serde(default = "default_true")]
    pub uses_global: bool,
    /// off 不隔离，saves 只隔离存档和日志，full 隔离模组/存档/资源包/光影/配置，custom 自定义游戏目录。
    #[serde(default = "default_isolation")]
    pub isolation: String,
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
    #[serde(default)]
    pub version_isolated_layout: bool,
    #[serde(default)]
    pub last_account_id: Option<String>,
    #[serde(default)]
    pub modpack: Option<ModpackMeta>,
}

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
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
        || trimmed.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '\0' | '*' | '?' | '"' | '<' | '>' | '|')
        })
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
    pub(crate) shared_override: Option<PathBuf>,
    pub(crate) instances_override: Option<PathBuf>,
}

impl InstanceStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        InstanceStore {
            root: root.into(),
            shared_override: None,
            instances_override: None,
        }
    }

    pub fn with_shared(root: impl Into<PathBuf>, shared: impl Into<PathBuf>) -> Self {
        InstanceStore {
            root: root.into(),
            shared_override: Some(shared.into()),
            instances_override: None,
        }
    }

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
}
