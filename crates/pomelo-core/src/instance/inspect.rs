//! 从版本 JSON 与客户端 JAR 内 `version.json` 反推真实 Minecraft 版本、加载器与启动版本 ID。

use serde::Deserialize;
use std::io::Read;
use std::path::Path;

#[derive(Deserialize, Default)]
struct LightVersionJson {
    #[serde(rename = "inheritsFrom", default)]
    inherits_from: Option<String>,
    #[serde(rename = "clientVersion", default)]
    client_version: Option<String>,
    #[serde(default)]
    jar: Option<String>,
    #[serde(rename = "mainClass", default)]
    main_class: Option<String>,
    #[serde(default)]
    libraries: Vec<LightLib>,
    #[serde(default)]
    patches: Vec<LightPatch>,
    #[serde(default)]
    arguments: Option<LightArguments>,
}

#[derive(Deserialize, Default)]
struct LightArguments {
    #[serde(default)]
    game: Vec<serde_json::Value>,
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

#[derive(Deserialize, Default)]
struct JarVersionJson {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

/// 判断字符串是否符合纯 Minecraft 版本号格式（如 `1.21.1`、`26.1`、`24w14a`、`1.21.4-rc1`），
/// 排除带实例名/加载器后缀的目录名（如 `1.21-QUTC`、`1.21.1-Fabric 0.19.3`）。
pub fn looks_like_mc_version(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    let bytes = lower.as_bytes();

    if bytes.len() == 6
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[2] == b'w'
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
        && bytes[5].is_ascii_lowercase()
    {
        return true;
    }

    if (lower.starts_with("a1.") || lower.starts_with("b1.")) && lower.len() >= 4 {
        let rest = &lower[3..];
        return rest
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.' || b == b'_');
    }

    let (core, suffix) = match lower.split_once('-') {
        Some((c, suf)) => (c, Some(suf)),
        None => (lower.as_str(), None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if !(2..=3).contains(&parts.len())
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    let Ok(major) = parts[0].parse::<u32>() else {
        return false;
    };
    if major != 1 && major < 26 {
        return false;
    }
    match suffix {
        None => true,
        Some(suf) => {
            if let Some(n) = suf.strip_prefix("pre").or_else(|| suf.strip_prefix("rc")) {
                !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
            } else if let Some(n) = suf
                .strip_prefix("snapshot-")
                .or_else(|| suf.strip_prefix("snapshot"))
            {
                !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
            } else {
                false
            }
        }
    }
}

fn extract_mc_from_jar(jar_path: &Path) -> Option<String> {
    let file = std::fs::File::open(jar_path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let mut entry = archive.by_name("version.json").ok()?;
    let mut buf = String::new();
    if entry.read_to_string(&mut buf).is_err() {
        return None;
    }
    let parsed: JarVersionJson = serde_json::from_str(&buf).ok()?;
    parsed
        .id
        .or(parsed.name)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn extract_mc_from_neoforge_version(nf_ver: &str) -> Option<String> {
    let core = nf_ver.trim().split('-').next()?;
    let mut it = core.split('.');
    let major: u32 = it.next()?.parse().ok()?;
    let minor: u32 = it.next()?.parse().ok()?;
    if major < 20 {
        return None;
    }
    if minor == 0 {
        Some(format!("1.{major}"))
    } else {
        Some(format!("1.{major}.{minor}"))
    }
}

/// 从版本 JSON（含 `patches` / `clientVersion` / `inheritsFrom` / `jar` / `arguments` / `libraries`）
/// 及客户端 JAR 内 `version.json` 推导真实 Minecraft 版本、加载器与启动版本 ID。
pub fn inspect_version(versions_dir: &Path, id: &str) -> (String, String, Option<String>, Option<String>) {
    let mut detected_mc: Option<String> = None;
    let mut loader = "vanilla".to_string();
    let mut loader_version: Option<String> = None;
    let mut launch_version: Option<String> = None;

    let json_path = versions_dir.join(id).join(format!("{id}.json"));
    let Ok(text) = std::fs::read_to_string(&json_path) else {
        return (id.to_string(), loader, loader_version, launch_version);
    };
    let Ok(vj) = serde_json::from_str::<LightVersionJson>(&text) else {
        return (id.to_string(), loader, loader_version, launch_version);
    };

    for patch in &vj.patches {
        match patch.id.as_str() {
            "game" => {
                if let Some(v) = patch.version.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    detected_mc = Some(v.to_string());
                }
            }
            "fabric" | "quilt" | "forge" | "neoforge" => {
                loader = patch.id.clone();
                if let Some(v) = patch.version.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    loader_version = Some(v.to_string());
                }
                launch_version = Some(id.to_string());
            }
            _ => {}
        }
    }

    if detected_mc.is_none() {
        if let Some(v) = vj.client_version.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            detected_mc = Some(v.to_string());
        }
    }
    if let Some(parent) = vj.inherits_from.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if detected_mc.is_none() {
            detected_mc = Some(parent.to_string());
        }
        launch_version = Some(id.to_string());
    }
    if detected_mc.is_none() {
        if let Some(j) = vj.jar.as_deref().map(str::trim).filter(|s| !s.is_empty() && *s != id) {
            if looks_like_mc_version(j) {
                detected_mc = Some(j.to_string());
            }
        }
    }

    let mut fml_forge_group: Option<String> = None;
    let mut fml_forge_ver: Option<String> = None;
    let mut neoforge_ver: Option<String> = None;
    if let Some(args) = &vj.arguments {
        for win in args.game.windows(2) {
            let key = win[0].as_str();
            let val = win[1].as_str().map(str::trim).filter(|s| !s.is_empty());
            match (key, val) {
                (Some("--fml.mcVersion"), Some(v)) if detected_mc.is_none() => {
                    detected_mc = Some(v.to_string());
                }
                (Some("--fml.neoForgeVersion"), Some(v)) => {
                    loader = "neoforge".into();
                    neoforge_ver = Some(v.to_string());
                    loader_version = Some(v.to_string());
                    launch_version = Some(id.to_string());
                }
                (Some("--fml.forgeGroup"), Some(v)) => {
                    fml_forge_group = Some(v.to_string());
                }
                (Some("--fml.forgeVersion"), Some(v)) => {
                    fml_forge_ver = Some(v.to_string());
                }
                _ => {}
            }
        }
    }
    if loader == "vanilla" {
        if fml_forge_group.as_deref() == Some("net.neoforged") {
            loader = "neoforge".into();
            if let Some(v) = fml_forge_ver.clone() {
                neoforge_ver = Some(v.clone());
                loader_version = Some(v);
            }
            launch_version = Some(id.to_string());
        } else if let Some(v) = fml_forge_ver {
            loader = "forge".into();
            loader_version = Some(v);
            launch_version = Some(id.to_string());
        }
    }

    let mut lib_mc: Option<String> = None;
    let mut saw_neoforged_lib = false;
    let mut lib_neoforge_ver: Option<String> = None;
    let mut lib_forge_ver: Option<String> = None;
    let mut saw_forge_lib = false;
    for lib in &vj.libraries {
        if loader == "vanilla" {
            if let Some(ver) = lib.name.strip_prefix("net.fabricmc:fabric-loader:") {
                loader = "fabric".into();
                loader_version = Some(ver.split(':').next().unwrap_or(ver).to_string());
                launch_version = Some(id.to_string());
            } else if let Some(ver) = lib.name.strip_prefix("org.quiltmc:quilt-loader:") {
                loader = "quilt".into();
                loader_version = Some(ver.split(':').next().unwrap_or(ver).to_string());
                launch_version = Some(id.to_string());
            }
        }
        if lib.name.starts_with("net.neoforged:neoforge:")
            || lib.name.starts_with("net.neoforged:forge:")
        {
            saw_neoforged_lib = true;
            if lib_neoforge_ver.is_none() {
                lib_neoforge_ver = lib.name.split(':').nth(2).map(str::to_string);
            }
        } else if lib.name.starts_with("net.neoforged:") || lib.name.starts_with("net.neoforged.") {
            saw_neoforged_lib = true;
        } else if lib.name.starts_with("net.minecraftforge:forge:")
            || lib.name.starts_with("net.minecraftforge:fmlloader:")
        {
            saw_forge_lib = true;
            if lib_forge_ver.is_none() {
                if let Some(v) = lib.name.split(':').nth(2) {
                    lib_forge_ver = Some(v.split('-').nth(1).unwrap_or(v).to_string());
                }
            }
        }
        if detected_mc.is_none() && lib_mc.is_none() {
            if let Some(ver) = lib.name.strip_prefix("net.fabricmc:intermediary:") {
                let v = ver.split(':').next().unwrap_or(ver).trim();
                if !v.is_empty() {
                    lib_mc = Some(v.to_string());
                }
            } else if let Some(ver) = lib.name.strip_prefix("org.quiltmc:hashed:") {
                let v = ver.split(':').next().unwrap_or(ver).trim();
                if !v.is_empty() {
                    lib_mc = Some(v.to_string());
                }
            } else if lib.name.starts_with("net.minecraftforge:forge:")
                || lib.name.starts_with("net.minecraftforge:fmlloader:")
            {
                if let Some(mc) = lib.name.split(':').nth(2).and_then(|v| v.split('-').next()) {
                    if looks_like_mc_version(mc) {
                        lib_mc = Some(mc.to_string());
                    }
                }
            }
        }
    }
    if saw_neoforged_lib && (loader == "vanilla" || loader == "forge") {
        loader = "neoforge".into();
        if loader_version.is_none() {
            loader_version = lib_neoforge_ver.clone();
        }
        if neoforge_ver.is_none() {
            neoforge_ver = lib_neoforge_ver;
        }
        launch_version = Some(id.to_string());
    } else if saw_forge_lib && loader == "vanilla" {
        loader = "forge".into();
        if loader_version.is_none() {
            loader_version = lib_forge_ver;
        }
        launch_version = Some(id.to_string());
    }
    if detected_mc.is_none() {
        detected_mc = lib_mc;
    }

    if detected_mc.is_none() {
        let jar_path = versions_dir.join(id).join(format!("{id}.jar"));
        if jar_path.is_file() {
            detected_mc = extract_mc_from_jar(&jar_path);
        }
    }

    if detected_mc.is_none() {
        if let Some(nf) = neoforge_ver.as_deref() {
            detected_mc = extract_mc_from_neoforge_version(nf);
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
            } else if mc.contains("cpw.mods")
                || mc.contains("minecraftforge")
                || id.to_ascii_lowercase().contains("forge")
            {
                loader = "forge".into();
                launch_version = Some(id.to_string());
            }
        }
    }

    let mc_version = detected_mc.unwrap_or_else(|| id.to_string());
    if mc_version != id {
        launch_version = Some(id.to_string());
    }

    (mc_version, loader, loader_version, launch_version)
}
