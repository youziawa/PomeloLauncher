//! 实例目录布局、隔离解析、图标读写、旧版迁移收编与时间戳工具。

use super::hmcl_cfg::normalize_isolation;
use super::junction::{copy_tree_skip_links, ensure_shared_link, is_reparse, merge_tree, shared_link_names};
use super::{validate_instance_id, Instance, InstanceStore};
use crate::error::{PomeloError, Result};
use std::path::{Path, PathBuf};

impl InstanceStore {
    pub fn instances_dir(&self) -> PathBuf {
        self.instances_override
            .clone()
            .unwrap_or_else(|| self.root.join("instances"))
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
        self.shared_override
            .clone()
            .unwrap_or_else(|| self.root.join(".minecraft"))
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
    pub fn game_dir_of_resolved(
        &self,
        inst: &Instance,
        isolation: &str,
        custom_game_dir: Option<&str>,
    ) -> PathBuf {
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
        Some(format!(
            "data:{mime};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ))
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

    pub fn ensure_layout_with_config(
        &self,
        inst: &Instance,
        cfg: &crate::config::AppConfig,
    ) -> std::io::Result<()> {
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

    pub(crate) fn unlink_shared_links(&self, id: &str) {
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

pub(crate) fn chrono_like_now() -> String {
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

/// 实例实际启动的版本 id
pub fn launch_id(inst: &Instance) -> String {
    inst.launch_version.clone().unwrap_or_else(|| inst.mc_version.clone())
}

/// 跨游戏目录复制或迁移实例（含游戏内容、`pomelo.json` 与关联版本文件）。
pub fn migrate_instance(
    src: &InstanceStore,
    dst: &InstanceStore,
    id: &str,
    move_files: bool,
) -> Result<Instance> {
    let mut inst = src.load(id)?;
    let new_id =
        dst.ensure_name_available(&inst.name, None, Some(&inst.mc_version), Some(&inst.loader))?;
    inst.id = new_id.clone();
    inst.version_isolated_layout = true;
    dst.save(&inst)?;
    dst.ensure_layout(&inst)?;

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
