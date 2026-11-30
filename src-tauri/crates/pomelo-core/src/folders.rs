//! 多个游戏文件夹。每个文件夹有自己的实例和版本文件，账户仍在启动器数据目录。

use crate::error::{PomeloError, Result};
use crate::instance::{is_installed, validate_instance_id, Instance, InstanceStore};
use crate::meta::VersionJson;
use serde::{Deserialize, Serialize};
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

/// 从版本 JSON 及其 `inheritsFrom` 推导真实游戏版本、加载器与版本隔离模式（接轨 HMCL/SJMCL）。
fn inspect_version(versions_dir: &Path, id: &str) -> (String, String, Option<String>, Option<String>) {
    let mut mc_version = id.to_string();
    let mut loader = "vanilla".to_string();
    let mut loader_version: Option<String> = None;
    let mut launch_version: Option<String> = None;

    let json_path = versions_dir.join(id).join(format!("{id}.json"));
    let Ok(text) = std::fs::read_to_string(&json_path) else {
        return (mc_version, loader, loader_version, launch_version);
    };
    let Ok(vj) = serde_json::from_str::<VersionJson>(&text) else {
        return (mc_version, loader, loader_version, launch_version);
    };

    if let Some(parent) = &vj.inherits_from {
        mc_version = parent.clone();
        launch_version = Some(id.to_string());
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

/// 智能扫描外部 `.minecraft/versions/*` 目录，自动生成 `pomelo.json` 并兼容已有实例。
pub fn adopt_versions(store: &InstanceStore) -> usize {
    let Ok(entries) = std::fs::read_dir(store.versions_dir()) else { return 0 };
    let existing = store.list();
    let mut added = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if validate_instance_id(&name).is_err() {
            continue;
        }
        let ver_dir = entry.path();
        if !ver_dir.is_dir() {
            continue;
        }
        let json = ver_dir.join(format!("{name}.json"));
        if !json.is_file() || ver_dir.join("pomelo.json").is_file() {
            continue;
        }
        if existing
            .iter()
            .any(|i| i.id == name || i.id == format!("mc-{name}") || i.launch_version.as_deref() == Some(&name))
        {
            continue;
        }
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
            isolation: if isolated { "full".into() } else { "off".into() },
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
        };
        inst.installed = is_installed(store, &inst);
        if store.save(&inst).is_ok() {
            added += 1;
        }
    }
    added
}

fn read(launcher_root: &Path) -> Saved {
    let path = launcher_root.join("game-folders.json");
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
        let fixed = recognize(launcher_root, folder);
        if fixed != *folder {
            dirty = true;
            *folder = fixed;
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
            folder.instances = Some(pretty_path(&PathBuf::from(&shared).join("pomelo-instances")));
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

fn minecraft_dir(path: &Path) -> Option<PathBuf> {
    if has_version_json(&path.join("versions")) {
        return Some(path.to_path_buf());
    }
    for name in [".minecraft", "minecraft"] {
        let nested = path.join(name);
        if has_version_json(&nested.join("versions")) {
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
    std::fs::create_dir_all(launcher_root)?;
    std::fs::write(launcher_root.join("game-folders.json"), serde_json::to_vec_pretty(saved)?)?;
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
        let saved = std::fs::read_to_string(root.join("game-folders.json")).unwrap();
        assert!(!saved.contains(r"\\?\"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
