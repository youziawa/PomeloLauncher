//! 实例生命周期 CRUD（load/save/list/create/rename/clone/remove/delete_version）与跨目录迁移。

use super::hmcl_cfg::{normalize_isolation, sync_from_hmcl_cfg, write_hmcl_cfg};
use super::junction::{copy_tree_skip_links, dir_empty, is_reparse};
use super::layout::{chrono_like_now, is_installed, launch_id};
use super::{
    default_memory, sanitize_id_name, validate_instance_id, validate_instance_name, Instance,
    InstanceStore,
};
use crate::error::{PomeloError, Result};
use std::collections::HashSet;
use std::path::Path;

impl InstanceStore {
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
                .then_with(|| {
                    b.last_played
                        .as_deref()
                        .unwrap_or("")
                        .cmp(a.last_played.as_deref().unwrap_or(""))
                })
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

        let is_excluded = |cand: &str| exclude_id.is_some_and(|ex| ex.eq_ignore_ascii_case(cand));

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

    /// 同步重命名 `versions/<id>/` 目录及内部 `<id>.json` / `<id>.jar`。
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
                return Err(PomeloError::Verify(format!(
                    "实例名称「{new_name}」已存在，请更换其他名称"
                )));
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
                                let jar_matches_old =
                                    obj.get("jar").and_then(|v| v.as_str()) == Some(id);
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
        let fallback_jar = self
            .versions_dir()
            .join(&src.mc_version)
            .join(format!("{}.jar", src.mc_version));
        let chosen_jar = if src_jar.is_file() {
            Some(src_jar)
        } else if fallback_jar.is_file() {
            Some(fallback_jar)
        } else {
            None
        };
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
            for sub in [
                "mods",
                "saves",
                "resourcepacks",
                "shaderpacks",
                "config",
                "logs",
                "screenshots",
                "backups",
                "crash-reports",
            ] {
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
}
