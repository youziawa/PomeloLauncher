//! 多个游戏文件夹。每个文件夹有自己的实例和版本文件，账户仍在启动器数据目录。

use crate::error::{PomeloError, Result};
use crate::instance::{is_installed, validate_instance_id, Instance, InstanceStore};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const CURRENT: &str = "current";
const OFFICIAL: &str = "official";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GameFolder {
    pub id: String,
    pub name: String,
    pub root: String,
    #[serde(default)]
    pub shared: Option<String>,
    #[serde(default)]
    pub instances: Option<String>,
    #[serde(default)]
    pub builtin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Saved {
    active: String,
    folders: Vec<GameFolder>,
    #[serde(default)]
    hide_official: bool,
}

pub fn load(launcher_root: &Path) -> Vec<GameFolder> {
    read(launcher_root).folders
}

pub fn active_id(launcher_root: &Path) -> String {
    read(launcher_root).active
}

pub fn active_store(launcher_root: &Path) -> InstanceStore {
    let saved = read(launcher_root);
    let folder = saved
        .folders
        .iter()
        .find(|f| f.id == saved.active)
        .or_else(|| saved.folders.first())
        .cloned()
        .unwrap_or_else(|| current_folder(launcher_root));
    store_for(&folder)
}

fn store_for(folder: &GameFolder) -> InstanceStore {
    if let Some(shared) = &folder.shared {
        if folder.instances.is_some() || same_dir(shared, &folder.root) {
            return InstanceStore::in_place(shared);
        }
        return InstanceStore::with_shared(&folder.root, shared);
    }
    if let Some(mc) = minecraft_dir(Path::new(&folder.root)) {
        if same_dir(&mc, &folder.root) {
            return InstanceStore::in_place(mc);
        }
        return InstanceStore::with_shared(&folder.root, mc);
    }
    InstanceStore::new(&folder.root)
}

pub fn select(launcher_root: &Path, id: &str) -> Result<Vec<GameFolder>> {
    let mut saved = read(launcher_root);
    if !saved.folders.iter().any(|f| f.id == id) {
        return Err(PomeloError::NotFound("没有这个游戏文件夹".into()));
    }
    saved.active = id.to_string();
    write(launcher_root, &saved)?;
    Ok(saved.folders)
}

pub fn add(launcher_root: &Path, path: &Path, name: &str) -> Result<Vec<GameFolder>> {
    if !path.is_dir() {
        return Err(PomeloError::NotFound("请选择一个已有的文件夹".into()));
    }
    let path = PathBuf::from(pretty_path(path));
    let mut saved = read(launcher_root);
    if saved
        .folders
        .iter()
        .any(|f| same_dir(&f.root, &path) || f.shared.as_ref().is_some_and(|s| same_dir(s, &path)))
    {
        return Err(PomeloError::Verify("这个文件夹已经在列表里".into()));
    }
    let name = name.trim();
    if name.is_empty() {
        return Err(PomeloError::Verify("文件夹名称不能为空".into()));
    }
    let id = format!(
        "dir-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    );
    let (root, shared) = placement(launcher_root, &id, &path);
    saved.folders.push(GameFolder {
        id: id.clone(),
        name: name.chars().take(40).collect(),
        root,
        shared,
        instances: None,
        builtin: false,
    });
    saved.active = id;
    write(launcher_root, &saved)?;
    Ok(saved.folders)
}

pub fn rename(launcher_root: &Path, id: &str, new_name: &str) -> Result<Vec<GameFolder>> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err(PomeloError::Verify("文件夹名称不能为空".into()));
    }
    let mut saved = read(launcher_root);
    let slot = saved
        .folders
        .iter_mut()
        .find(|f| f.id == id)
        .ok_or_else(|| PomeloError::NotFound("没有这个游戏文件夹".into()))?;
    slot.name = trimmed.chars().take(40).collect();
    write(launcher_root, &saved)?;
    Ok(saved.folders)
}

/// 零 JSON 解析的轻量目录实例计数：直接统计 `versions/` 与遗留 `instances/` 有效目录项。
pub fn folder_instance_count(folder: &GameFolder) -> usize {
    let store = store_for(folder);
    let mut ids = HashSet::new();
    if let Ok(entries) = std::fs::read_dir(store.versions_dir()) {
        for entry in entries.flatten() {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let dir = entry.path();
            if dir.join("pomelo.json").is_file() || dir.join(format!("{name}.json")).is_file() {
                ids.insert(name);
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(store.instances_dir()) {
        for entry in entries.flatten() {
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false)
                && entry.path().join("instance.json").is_file()
            {
                ids.insert(entry.file_name().to_string_lossy().to_string());
            }
        }
    }
    ids.len()
}

pub fn folder_shared_path(folder: &GameFolder) -> PathBuf {
    store_for(folder).shared_dir()
}

pub fn remove(launcher_root: &Path, id: &str) -> Result<Vec<GameFolder>> {
    if id == CURRENT {
        return Err(PomeloError::Verify("当前文件夹不能从列表里移除".into()));
    }
    let mut saved = read(launcher_root);
    let before = saved.folders.len();
    if id == OFFICIAL {
        saved.hide_official = true;
    }
    saved.folders.retain(|f| f.id != id);
    if saved.folders.len() == before {
        return Err(PomeloError::NotFound("没有这个游戏文件夹".into()));
    }
    if !saved.folders.iter().any(|f| f.id == saved.active) {
        saved.active = CURRENT.into();
    }
    write(launcher_root, &saved)?;
    Ok(saved.folders)
}

/// 探测系统官方 `.minecraft` 路径（不自动挂入默认列表，仅在用户主动触发时使用）。
pub fn official_minecraft_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let candidate = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(".minecraft"));
    #[cfg(target_os = "macos")]
    let candidate = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Library/Application Support/minecraft"));
    #[cfg(all(unix, not(target_os = "macos")))]
    let candidate = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".minecraft"));

    candidate.filter(|p| p.is_dir())
}

#[derive(Deserialize, Default)]
struct LightVersionJson {
    #[serde(rename = "inheritsFrom", default)]
    inherits_from: Option<String>,
    #[serde(rename = "mainClass", default)]
    main_class: Option<String>,
    #[serde(default)]
    libraries: Vec<LightLib>,
    #[serde(default)]
    patches: Vec<LightPatch>,
}

#[derive(Deserialize, Default)]
struct LightLib {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize, Default)]
struct LightPatch {
    #[serde(default)]
    id: String,
    #[serde(default)]
    version: Option<String>,
}

/// 从版本 JSON 及其 `inheritsFrom` 推导真实游戏版本、加载器与版本隔离模式（接轨 HMCL/SJMCL，轻量反序列化）。
fn inspect_version(versions_dir: &Path, id: &str) -> (String, String, Option<String>, Option<String>) {
    let mut mc_version = id.to_string();
    let mut loader = "vanilla".to_string();
    let mut loader_version: Option<String> = None;
    let mut launch_version: Option<String> = None;

    let json_path = versions_dir.join(id).join(format!("{id}.json"));
    let Ok(text) = std::fs::read_to_string(&json_path) else {
        return (mc_version, loader, loader_version, launch_version);
    };
    let Ok(vj) = serde_json::from_str::<LightVersionJson>(&text) else {
        return (mc_version, loader, loader_version, launch_version);
    };

    if let Some(parent) = &vj.inherits_from {
        mc_version = parent.clone();
        launch_version = Some(id.to_string());
    }

    // 兼容 HMCL patches 数组格式（id: game / fabric / quilt / forge / neoforge）
    for patch in &vj.patches {
        match patch.id.as_str() {
            "game" => {
                if let Some(v) = &patch.version {
                    mc_version = v.clone();
                }
            }
            "fabric" | "quilt" | "forge" | "neoforge" => {
                loader = patch.id.clone();
                if let Some(v) = &patch.version {
                    loader_version = Some(v.clone());
                }
                launch_version = Some(id.to_string());
            }
            _ => {}
        }
    }

    for lib in &vj.libraries {
        if let Some(ver) = lib.name.strip_prefix("net.fabricmc:fabric-loader:") {
            loader = "fabric".into();
            loader_version = Some(ver.split(':').next().unwrap_or(ver).to_string());
            launch_version = Some(id.to_string());
            break;
        }
        if let Some(ver) = lib.name.strip_prefix("org.quiltmc:quilt-loader:") {
            loader = "quilt".into();
            loader_version = Some(ver.split(':').next().unwrap_or(ver).to_string());
            launch_version = Some(id.to_string());
            break;
        }
        if lib.name.starts_with("net.neoforged:neoforge:") {
            loader = "neoforge".into();
            loader_version = lib.name.split(':').nth(2).map(str::to_string);
            launch_version = Some(id.to_string());
            break;
        }
        if lib.name.starts_with("net.minecraftforge:forge:") || lib.name.starts_with("net.minecraftforge:fmlloader:") {
            loader = "forge".into();
            if let Some(v) = lib.name.split(':').nth(2) {
                loader_version = Some(v.split('-').nth(1).unwrap_or(v).to_string());
            }
            launch_version = Some(id.to_string());
            break;
        }
    }

    if loader == "vanilla" {
        if let Some(mc) = &vj.main_class {
            if mc.contains("fabricmc") {
                loader = "fabric".into();
                launch_version = Some(id.to_string());
            } else if mc.contains("quiltmc") {
                loader = "quilt".into();
                launch_version = Some(id.to_string());
            } else if mc.contains("neoforge") || id.to_ascii_lowercase().contains("neoforge") {
                loader = "neoforge".into();
                launch_version = Some(id.to_string());
            } else if mc.contains("cpw.mods") || mc.contains("minecraftforge") || id.to_ascii_lowercase().contains("forge") {
                loader = "forge".into();
                launch_version = Some(id.to_string());
            }
        }
    }

    (mc_version, loader, loader_version, launch_version)
}

/// 并行轻量扫描外部 `.minecraft/versions/*` 目录，自动生成 `pomelo.json` 并兼容已有实例。
pub fn adopt_versions(store: &InstanceStore) -> usize {
    let Ok(entries) = std::fs::read_dir(store.versions_dir()) else { return 0 };
    let mut known = HashSet::new();
    for i in store.list() {
        known.insert(i.id.clone());
        if let Some(stripped) = i.id.strip_prefix("mc-") {
            known.insert(stripped.to_string());
        }
        if let Some(lv) = i.launch_version {
            known.insert(lv);
        }
    }

    let mut candidates: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if validate_instance_id(&name).is_err() {
            continue;
        }
        let ver_dir = entry.path();
        let ver_json = ver_dir.join(format!("{name}.json"));
        let pomelo_json = ver_dir.join("pomelo.json");
        if pomelo_json.is_file() {
            // 若用户在 HMCL 等其他启动器中修改了 <name>.json（例如安装/更换了加载器），同步刷新元数据
            if ver_json.is_file() {
                let json_mtime = std::fs::metadata(&ver_json).and_then(|m| m.modified()).ok();
                let meta_mtime = std::fs::metadata(&pomelo_json).and_then(|m| m.modified()).ok();
                if let (Some(jm), Some(mm)) = (json_mtime, meta_mtime) {
                    if jm > mm {
                        if let Ok(mut inst) = store.load(&name) {
                            let (mc_version, loader, loader_version, launch_version) =
                                inspect_version(&store.versions_dir(), &name);
                            if inst.mc_version != mc_version
                                || inst.loader != loader
                                || inst.loader_version != loader_version
                                || inst.launch_version != launch_version
                            {
                                inst.mc_version = mc_version;
                                inst.loader = loader;
                                inst.loader_version = loader_version;
                                inst.launch_version = launch_version;
                                inst.installed = is_installed(store, &inst);
                                let _ = store.save(&inst);
                            }
                        }
                    }
                }
            }
            continue;
        }
        if known.contains(&name) || !ver_json.is_file() {
            continue;
        }
        candidates.push((name, ver_dir));
    }
    if candidates.is_empty() {
        return 0;
    }

    let adopt_one = |name: String, ver_dir: PathBuf| -> usize {
        let (mc_version, loader, loader_version, launch_version) = inspect_version(&store.versions_dir(), &name);
        let isolated = ver_dir.join("mods").is_dir() || ver_dir.join("saves").is_dir() || ver_dir.join("config").is_dir();

        let mut inst = Instance {
            id: name.clone(),
            name: name.clone(),
            mc_version,
            loader,
            loader_version,
            created_at: "1970-01-01 00:00".into(),
            memory_mb: 4096,
            java_path: None,
            installed: false,
            last_played: None,
            launch_version,
            uses_global: true,
            isolation: if isolated { "full".into() } else { "off".into() },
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
            auto_memory: None,
            version_isolated_layout: true,
            last_account_id: None,
            modpack: None,
        };
        // 完整同步 HMCL hmclversion.cfg（若存在）
        crate::instance::sync_from_hmcl_cfg(&ver_dir, &mut inst, true);
        inst.installed = is_installed(store, &inst);
        usize::from(store.save(&inst).is_ok())
    };

    if candidates.len() <= 4 {
        candidates.into_iter().map(|(n, d)| adopt_one(n, d)).sum()
    } else {
        let workers = candidates.len().min(8);
        let chunk_size = candidates.len().div_ceil(workers);
        std::thread::scope(|s| {
            let mut handles = Vec::new();
            for chunk in candidates.chunks(chunk_size) {
                handles.push(s.spawn(move || {
                    chunk.iter().map(|(n, d)| adopt_one(n.clone(), d.clone())).sum::<usize>()
                }));
            }
            handles.into_iter().map(|h| h.join().unwrap_or(0)).sum()
        })
    }
}

fn folders_file(launcher_root: &Path) -> PathBuf {
    crate::config::pmcl_dir(launcher_root).join("game-folders.json")
}

fn read(launcher_root: &Path) -> Saved {
    let primary = folders_file(launcher_root);
    let path = if primary.is_file() {
        primary
    } else {
        launcher_root.join("game-folders.json")
    };
    let mut saved = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Saved>(&t).ok())
        .unwrap_or_else(|| Saved { active: CURRENT.into(), folders: Vec::new(), hide_official: false });
    let current = current_folder(launcher_root);
    if let Some(slot) = saved.folders.iter_mut().find(|f| f.id == CURRENT) {
        slot.root = current.root.clone();
        slot.shared = current.shared.clone();
        slot.instances = None;
        slot.builtin = true;
        if slot.name.trim().is_empty() {
            slot.name = current.name.clone();
        }
    } else {
        saved.folders.insert(0, current);
    }
    if !saved.folders.iter().any(|f| f.id == saved.active) {
        saved.active = CURRENT.into();
    }
    let mut dirty = false;
    for folder in &mut saved.folders {
        if folder.id == CURRENT {
            let root = pretty_path(launcher_root);
            let shared = Some(pretty_path(&launcher_root.join(".minecraft")));
            if folder.root != root || folder.shared != shared || folder.instances.is_some() {
                dirty = true;
                folder.root = root;
                folder.shared = shared;
                folder.instances = None;
            }
            continue;
        }
        if folder.shared.is_none()
            || Path::new(&folder.root).starts_with(launcher_root.join("game-folders"))
            || folder.root.starts_with(r"\\?\")
        {
            let fixed = recognize(launcher_root, folder);
            if fixed != *folder {
                dirty = true;
                *folder = fixed;
            }
        }
    }
    if dirty {
        let _ = write(launcher_root, &saved);
    }
    saved
}

fn placement(launcher_root: &Path, id: &str, picked: &Path) -> (String, Option<String>) {
    let picked_pretty = pretty_path(picked);
    if let Some(mc) = minecraft_dir(Path::new(&picked_pretty)) {
        let mc_pretty = pretty_path(&mc);
        if same_dir(&mc, Path::new(&picked_pretty)) {
            let _ = (launcher_root, id);
            return (mc_pretty.clone(), Some(mc_pretty));
        }
        return (picked_pretty, Some(mc_pretty));
    }
    (picked_pretty, None)
}

fn recognize(launcher_root: &Path, folder: &GameFolder) -> GameFolder {
    let mut folder = folder.clone();
    folder.root = pretty_path(Path::new(&folder.root));
    if let Some(shared) = folder.shared.take() {
        let shared = pretty_path(Path::new(&shared));
        let root = pretty_path(Path::new(&folder.root));
        let parked = launcher_root.join("game-folders");
        if Path::new(&root).starts_with(&parked) || same_dir(Path::new(&root), Path::new(&shared)) {
            folder.root = shared.clone();
            folder.instances = None;
        } else {
            folder.root = root;
        }
        folder.shared = Some(shared);
        return folder;
    }
    let (root, shared) = placement(launcher_root, &folder.id, Path::new(&folder.root));
    folder.root = root;
    folder.shared = shared;
    folder
}

fn looks_like_minecraft_dir(path: &Path) -> bool {
    let name_match = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(".minecraft") || n.eq_ignore_ascii_case("minecraft"));
    name_match
        || has_version_json(&path.join("versions"))
        || path.join("versions").is_dir()
        || path.join("libraries").is_dir()
        || path.join("assets").is_dir()
        || path.join("launcher_profiles.json").is_file()
}

fn minecraft_dir(path: &Path) -> Option<PathBuf> {
    if looks_like_minecraft_dir(path) {
        return Some(path.to_path_buf());
    }
    for name in [".minecraft", "minecraft"] {
        let nested = path.join(name);
        if nested.is_dir() && looks_like_minecraft_dir(&nested) {
            return Some(nested);
        }
    }
    None
}

fn has_version_json(versions: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(versions) else { return false };
    entries.flatten().any(|entry| {
        if !entry.path().is_dir() {
            return false;
        }
        let name = entry.file_name();
        entry.path().join(format!("{}.json", name.to_string_lossy())).is_file()
    })
}

fn pretty_path(path: &Path) -> String {
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = canon.display().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}

fn write(launcher_root: &Path, saved: &Saved) -> Result<()> {
    let file = folders_file(launcher_root);
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(file, serde_json::to_vec_pretty(saved)?)?;
    Ok(())
}

fn current_folder(launcher_root: &Path) -> GameFolder {
    GameFolder {
        id: CURRENT.into(),
        name: "当前文件夹".into(),
        root: launcher_root.display().to_string(),
        shared: Some(launcher_root.join(".minecraft").display().to_string()),
        instances: None,
        builtin: true,
    }
}

fn same_dir(a: impl AsRef<Path>, b: impl AsRef<Path>) -> bool {
    let a = a.as_ref();
    let b = b.as_ref();
    let left = std::fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
    let right = std::fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    left == right
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pomelo-folders-{}-{}", label, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn current_folder_cannot_be_removed_and_added_folder_becomes_active() {
        let root = temp("active");
        let extra = root.join("disk");
        std::fs::create_dir_all(&extra).unwrap();
        let listed = add(&root, &extra, "QUTC").unwrap();
        assert!(listed.iter().any(|f| f.name == "QUTC"));
        assert_eq!(active_id(&root), listed.iter().find(|f| f.name == "QUTC").unwrap().id);
        assert!(remove(&root, CURRENT).is_err());
        let id = listed.iter().find(|f| f.name == "QUTC").unwrap().id.clone();
        let left = remove(&root, &id).unwrap();
        assert!(!left.iter().any(|f| f.name == "QUTC"));
        assert_eq!(active_id(&root), CURRENT);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn adopt_versions_detects_vanilla_and_fabric_with_isolation() {
        let root = temp("adopt");
        let shared = root.join("official-mc");
        let base = shared.join("versions").join("1.21.1");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("1.21.1.json"), b"{}").unwrap();
        std::fs::write(base.join("1.21.1.jar"), b"jar").unwrap();

        let fab = shared.join("versions").join("fabric-1.21.1");
        std::fs::create_dir_all(fab.join("mods")).unwrap();
        std::fs::write(
            fab.join("fabric-1.21.1.json"),
            r#"{"id":"fabric-1.21.1","inheritsFrom":"1.21.1","libraries":[{"name":"net.fabricmc:fabric-loader:0.16.9"}]}"#,
        )
        .unwrap();

        let store = InstanceStore::in_place(&shared);
        assert_eq!(adopt_versions(&store), 2);
        assert_eq!(adopt_versions(&store), 0);
        let list = store.list();
        assert_eq!(list.len(), 2);
        let f_inst = list.iter().find(|i| i.id == "fabric-1.21.1").unwrap();
        assert_eq!(f_inst.mc_version, "1.21.1");
        assert_eq!(f_inst.loader, "fabric");
        assert_eq!(f_inst.loader_version.as_deref(), Some("0.16.9"));
        assert_eq!(f_inst.isolation, "full");
        assert!(f_inst.installed);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn adding_a_minecraft_folder_adopts_its_versions() {
        let root = temp("mc");
        let mc = root.join("pack").join(".minecraft");
        let ver = mc.join("versions").join("1.21.1");
        std::fs::create_dir_all(&ver).unwrap();
        std::fs::write(ver.join("1.21.1.json"), b"{}").unwrap();
        add(&root, &mc, ".minecraft").unwrap();
        let store = active_store(&root);
        assert!(store.has_shared_override());
        assert_eq!(adopt_versions(&store), 1);
        assert_eq!(store.list()[0].mc_version, "1.21.1");
        let saved = std::fs::read_to_string(crate::config::pmcl_dir(&root).join("game-folders.json")).unwrap();
        assert!(!saved.contains(r"\\?\"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn adopts_hmcl_patches_and_cfg_and_renames_folder() {
        let root = temp("hmcl");
        let shared = root.join("hmcl-mc");
        let ver = shared.join("versions").join("1.20.1-Forge");
        std::fs::create_dir_all(&ver).unwrap();
        std::fs::write(
            ver.join("1.20.1-Forge.json"),
            r#"{"id":"1.20.1-Forge","patches":[{"id":"game","version":"1.20.1"},{"id":"forge","version":"47.3.0"}]}"#,
        )
        .unwrap();
        std::fs::write(ver.join("1.20.1-Forge.jar"), b"jar").unwrap();
        std::fs::write(
            ver.join("hmclversion.cfg"),
            r#"{"usesGlobal":false,"gameDirType":1,"maxMemory":6144,"serverIp":"play.example.com"}"#,
        )
        .unwrap();
        let store = InstanceStore::in_place(&shared);
        assert_eq!(adopt_versions(&store), 1);
        let inst = store.load("1.20.1-Forge").unwrap();
        assert_eq!(inst.mc_version, "1.20.1");
        assert_eq!(inst.loader, "forge");
        assert_eq!(inst.loader_version.as_deref(), Some("47.3.0"));
        assert_eq!(inst.isolation, "full");
        assert_eq!(inst.memory_mb, 6144);
        assert_eq!(inst.auto_server.as_deref(), Some("play.example.com"));
        assert!(inst.installed);

        let extra = root.join("extra-dir");
        std::fs::create_dir_all(&extra).unwrap();
        let folders = add(&root, &extra, "旧名字").unwrap();
        let id = folders.iter().find(|f| f.name == "旧名字").unwrap().id.clone();
        let renamed = rename(&root, &id, "新名字").unwrap();
        assert!(renamed.iter().any(|f| f.id == id && f.name == "新名字"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn adopts_many_versions_and_counts_mods_quickly() {
        let root = temp("perf");
        let shared = root.join("large-mc");
        let versions = shared.join("versions");
        for i in 0..50 {
            let id = format!("1.21.1-v{i}");
            let vdir = versions.join(&id);
            std::fs::create_dir_all(&vdir).unwrap();
            std::fs::write(
                vdir.join(format!("{id}.json")),
                r#"{"id":"x","inheritsFrom":"1.21.1","libraries":[{"name":"net.fabricmc:fabric-loader:0.16.9"}]}"#,
            )
            .unwrap();
        }
        let mods_dir = shared.join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        for i in 0..100 {
            std::fs::write(mods_dir.join(format!("mod-{i}.jar")), b"dummy").unwrap();
        }
        let t0 = std::time::Instant::now();
        let store = InstanceStore::in_place(&shared);
        assert_eq!(adopt_versions(&store), 50);
        assert_eq!(adopt_versions(&store), 0);
        assert_eq!(crate::content::count_mods(&shared), 100);
        let folder = GameFolder {
            id: "test".into(),
            name: "test".into(),
            root: shared.display().to_string(),
            shared: Some(shared.display().to_string()),
            instances: Some(shared.join("pomelo-instances").display().to_string()),
            builtin: false,
        };
        assert_eq!(folder_instance_count(&folder), 50);
        assert!(t0.elapsed().as_millis() < 2000);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn adding_empty_dot_minecraft_uses_in_place_without_nesting() {
        let root = temp("empty-mc");
        let empty_mc = root.join("hmcl-profile").join(".minecraft");
        std::fs::create_dir_all(&empty_mc).unwrap();
        add(&root, &empty_mc, "HMCL 空目录").unwrap();
        let store = active_store(&root);
        assert!(same_dir(store.shared_dir(), &empty_mc));
        let _ = std::fs::remove_dir_all(&root);
    }
}
