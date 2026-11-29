//! 实例存储。
//!
//! 版本文件（versions / libraries / assets）全实例共用一份 `.minecraft`。
//! 游戏内容按隔离档分开：不隔离、只隔离存档、完全隔离。

use crate::error::{PomeloError, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

fn default_memory() -> u32 {
    4096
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
    pub java_path: Option<String>,
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub last_played: Option<String>,
    /// 实际启动的版本 id（Fabric 等加载器 profile）；None 表示原版 mc_version
    #[serde(default)]
    pub launch_version: Option<String>,
    /// off 不隔离，saves 只隔离存档和日志，full 隔离模组/存档/资源包/光影/配置。
    /// 三种都不复制 versions、libraries、assets。
    #[serde(default = "default_isolation")]
    pub isolation: String,
}

fn default_loader() -> String {
    "vanilla".into()
}

fn default_isolation() -> String {
    "full".into()
}

pub fn normalize_isolation(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" | "none" | "false" | "0" => "off".into(),
        "saves" | "save" => "saves".into(),
        _ => "full".into(),
    }
}

pub struct InstanceStore {
    pub root: PathBuf,
}

impl InstanceStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        InstanceStore { root: root.into() }
    }

    /// 默认数据目录：POMELO_ROOT 环境变量 > portable.flag > 系统数据目录。
    pub fn default_root() -> PathBuf {
        if let Ok(root) = std::env::var("POMELO_ROOT") {
            if !root.trim().is_empty() {
                return PathBuf::from(root);
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if dir.join("portable.flag").exists() {
                    return dir.join("data");
                }
            }
        }
        dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("PomeloLauncher")
    }

    pub fn instances_dir(&self) -> PathBuf {
        self.root.join("instances")
    }
    pub fn instance_dir(&self, id: &str) -> PathBuf {
        self.instances_dir().join(id)
    }
    /// 公共游戏目录：versions、libraries、assets 只放这里。
    pub fn shared_dir(&self) -> PathBuf {
        self.root.join(".minecraft")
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

    /// 这次启动用的游戏目录（`--gameDir`）。不隔离时就是公共目录。
    pub fn game_dir_of(&self, inst: &Instance) -> PathBuf {
        if normalize_isolation(&inst.isolation) == "off" {
            self.shared_dir()
        } else {
            self.instance_dir(&inst.id).join("minecraft")
        }
    }

    pub fn game_dir(&self, id: &str) -> PathBuf {
        match self.load(id) {
            Ok(inst) => {
                let _ = self.ensure_layout(&inst);
                self.game_dir_of(&inst)
            }
            Err(_) => self.instance_dir(id).join("minecraft"),
        }
    }

    pub fn log_path(&self, id: &str) -> PathBuf {
        self.game_dir(id).join("logs").join("latest.log")
    }

    pub fn load(&self, id: &str) -> Result<Instance> {
        let path = self.instance_dir(id).join("instance.json");
        if !path.exists() {
            return Err(PomeloError::NotFound(format!("实例 {} 不存在", id)));
        }
        Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
    }

    pub fn save(&self, inst: &Instance) -> Result<()> {
        let dir = self.instance_dir(&inst.id);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("instance.json"), serde_json::to_vec_pretty(inst)?)?;
        Ok(())
    }

    pub fn list(&self) -> Vec<Instance> {
        let mut out = Vec::new();
        let Ok(entries) = std::fs::read_dir(self.instances_dir()) else {
            return out;
        };
        for entry in entries.flatten() {
            let path = entry.path().join("instance.json");
            if let Ok(text) = std::fs::read_to_string(path) {
                if let Ok(inst) = serde_json::from_str::<Instance>(&text) {
                    out.push(inst);
                }
            }
        }
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        for inst in &out {
            let _ = self.ensure_layout(inst);
        }
        out
    }

    pub fn create(&self, name: &str, mc_version: &str, loader: &str, isolation: &str) -> Result<Instance> {
        let slug: String = name
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
            .collect();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let id = format!("{}-{}", if slug.is_empty() { "instance" } else { &slug }, stamp);
        let inst = Instance {
            id,
            name: name.to_string(),
            mc_version: mc_version.to_string(),
            loader: loader.to_string(),
            loader_version: None,
            created_at: chrono_like_now(),
            memory_mb: default_memory(),
            java_path: None,
            installed: false,
            last_played: None,
            launch_version: None,
            isolation: normalize_isolation(isolation),
        };
        self.save(&inst)?;
        let _ = self.ensure_layout(&inst);
        Ok(inst)
    }

    /// 删实例目录。先拆掉指向公共目录的联接，避免把公共模组一起删掉。
    pub fn remove_instance(&self, id: &str) -> Result<()> {
        self.unlink_shared_links(id);
        let dir = self.instance_dir(id);
        if dir.exists() {
            std::fs::remove_dir_all(dir)?;
        }
        Ok(())
    }

    /// 把旧的「每实例一份 .minecraft」收进公共目录，并按隔离档准备游戏目录。
    pub fn ensure_layout(&self, inst: &Instance) -> std::io::Result<()> {
        std::fs::create_dir_all(self.shared_dir())?;
        self.adopt_legacy(inst)?;
        let mode = normalize_isolation(&inst.isolation);
        if mode == "off" {
            for name in ["mods", "saves", "resourcepacks", "shaderpacks", "config", "logs"] {
                let _ = std::fs::create_dir_all(self.shared_dir().join(name));
            }
            return Ok(());
        }
        let game = self.instance_dir(&inst.id).join("minecraft");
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

    fn adopt_legacy(&self, inst: &Instance) -> std::io::Result<()> {
        let old = self.instance_dir(&inst.id).join(".minecraft");
        if !old.is_dir() {
            return Ok(());
        }
        for name in ["versions", "libraries", "assets"] {
            merge_tree(&old.join(name), &self.shared_dir().join(name))?;
        }
        if normalize_isolation(&inst.isolation) != "off" {
            let dest = self.instance_dir(&inst.id).join("minecraft");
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
        let game = self.instance_dir(id).join("minecraft");
        for name in shared_link_names() {
            let path = game.join(name);
            if is_reparse(&path) {
                let _ = std::fs::remove_dir(&path);
            }
        }
    }
}

fn chrono_like_now() -> String {
    // 无 chrono 依赖：RFC3339 近似时间
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days as i64);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, m, d, rem / 3600, (rem % 3600) / 60, rem % 60)
}

/// Howard Hinnant's civil_from_days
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

/// 校验实例目录结构是否完整（供 UI 显示“已安装”）
pub fn is_installed(store: &InstanceStore, inst: &Instance) -> bool {
    let jar = store
        .versions_dir()
        .join(&inst.mc_version)
        .join(format!("{}.jar", inst.mc_version));
    let json = store
        .versions_dir()
        .join(&inst.mc_version)
        .join(format!("{}.json", inst.mc_version));
    let base_ok = jar.exists() && json.exists();
    match &inst.launch_version {
        Some(lv) => base_ok && store.versions_dir().join(lv).join(format!("{}.json", lv)).exists(),
        None => base_ok,
    }
}

/// 实例实际启动的版本 id
pub fn launch_id(inst: &Instance) -> String {
    inst.launch_version.clone().unwrap_or_else(|| inst.mc_version.clone())
}

const fn shared_link_names() -> [&'static str; 4] {
    ["mods", "resourcepacks", "shaderpacks", "config"]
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

fn is_reparse(path: &Path) -> bool {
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
    fn versions_are_shared_and_game_dirs_follow_isolation() {
        let (store, root) = temp_store("paths");
        let full = store.create("完全", "1.21.1", "fabric", "full").unwrap();
        let off = store.create("共用", "1.21.1", "vanilla", "off").unwrap();
        assert_eq!(store.versions_dir(), root.join(".minecraft").join("versions"));
        assert_ne!(store.game_dir(&full.id), store.game_dir(&off.id));
        assert_eq!(store.game_dir(&off.id), store.shared_dir());
        assert!(store.game_dir(&full.id).ends_with("minecraft"));
        assert!(!store.game_dir(&full.id).ends_with(".minecraft"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_per_instance_minecraft_moves_into_shared_versions() {
        let (store, root) = temp_store("legacy");
        let inst = store.create("旧实例", "1.20.1", "vanilla", "full").unwrap();
        let old = store.instance_dir(&inst.id).join(".minecraft");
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
}
