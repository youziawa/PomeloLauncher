//! 加载器版本查询与 Fabric/Quilt profile。
//! 只调用各项目公开的元数据接口（Fabric Meta、Quilt Meta、BMCLAPI），不包含其他启动器的安装代码。

use crate::error::{PomeloError, Result};
use crate::meta::VersionJson;
use serde::Deserialize;

pub const FABRIC_META: &str = "https://meta.fabricmc.net/v2";
pub const QUILT_META: &str = "https://meta.quiltmc.org/v3";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderBuild {
    pub version: String,
    pub stable: bool,
}

#[derive(Debug, Deserialize)]
struct MetaEntry {
    loader: MetaLoader,
}

#[derive(Debug, Deserialize)]
struct MetaLoader {
    version: String,
    #[serde(default)]
    stable: bool,
}

#[derive(Debug, Deserialize)]
struct BmclRow {
    version: String,
}

fn client() -> Result<reqwest::Client> {
    crate::shared_http_client()
}

fn loader_mem_cache() -> &'static std::sync::Mutex<std::collections::HashMap<(String, String), (std::time::Instant, Vec<LoaderBuild>)>> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<(String, String), (std::time::Instant, Vec<LoaderBuild>)>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// 数字段优先比较，用于把 Forge / NeoForge 版本从新到旧排。
pub fn cmp_loader_version(a: &str, b: &str) -> std::cmp::Ordering {
    let ka = ver_key(a);
    let kb = ver_key(b);
    kb.cmp(&ka)
}

fn ver_key(s: &str) -> Vec<(u64, String)> {
    s.split(|c: char| c == '.' || c == '-' || c == '+' || c == '_')
        .filter(|p| !p.is_empty())
        .map(|part| {
            let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
            let n = digits.parse::<u64>().unwrap_or(0);
            (n, part.to_ascii_lowercase())
        })
        .collect()
}

pub fn choose_loader(list: &[LoaderBuild], want: Option<&str>) -> Result<String> {
    if let Some(w) = want.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(w.to_string());
    }
    list.iter()
        .find(|b| b.stable)
        .or_else(|| list.first())
        .map(|b| b.version.clone())
        .ok_or_else(|| PomeloError::NotFound("该游戏版本没有可用的加载器".into()))
}

pub async fn list_meta_loaders(base: &str, game_version: &str) -> Result<Vec<LoaderBuild>> {
    let c = client()?;
    let url = format!("{}/versions/loader/{}", base.trim_end_matches('/'), game_version);
    let resp = c
        .get(url)
        .timeout(std::time::Duration::from_secs(8))
        .send()
        .await?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    let resp = resp.error_for_status()?;
    let entries: Vec<MetaEntry> = resp.json().await?;
    Ok(entries
        .into_iter()
        .map(|e| LoaderBuild { version: e.loader.version, stable: e.loader.stable })
        .collect())
}

async fn list_meta_loaders_fallback(bases: &[String], game_version: &str) -> Result<Vec<LoaderBuild>> {
    let mut last: Option<PomeloError> = None;
    for base in bases {
        match list_meta_loaders(base, game_version).await {
            Ok(list) => return Ok(list),
            Err(e) => {
                tracing::warn!("加载器元数据源 {base} 不可用：{e}");
                last = Some(e);
            }
        }
    }
    Err(last.unwrap_or_else(|| PomeloError::NotFound("没有可用的加载器元数据源".into())))
}

pub async fn meta_profile(base: &str, game_version: &str, want: Option<&str>) -> Result<(String, VersionJson)> {
    let listed = list_meta_loaders(base, game_version).await?;
    let loader_version = choose_loader(&listed, want)?;
    let c = client()?;
    let url = format!(
        "{}/versions/loader/{}/{}/profile/json",
        base.trim_end_matches('/'),
        game_version,
        loader_version
    );
    let profile: VersionJson = c.get(url).send().await?.error_for_status()?.json().await?;
    let id = profile.id.clone();
    Ok((id, profile))
}

pub async fn list_bmcl_forge(game_version: &str) -> Result<Vec<LoaderBuild>> {
    list_bmcl(&format!(
        "{}/forge/minecraft/{}",
        crate::mirror_base(),
        game_version
    ))
    .await
}

pub async fn list_bmcl_neoforge(game_version: &str) -> Result<Vec<LoaderBuild>> {
    list_bmcl(&format!(
        "{}/neoforge/list/{}",
        crate::mirror_base(),
        game_version
    ))
    .await
}

async fn list_bmcl(url: &str) -> Result<Vec<LoaderBuild>> {
    let c = client()?;
    let resp = c
        .get(url)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    let resp = resp.error_for_status()?;
    let rows: Vec<BmclRow> = resp.json().await?;
    let mut versions: Vec<String> = rows.into_iter().map(|r| r.version).filter(|v| !v.is_empty()).collect();
    versions.sort_by(|a, b| cmp_loader_version(a, b));
    versions.dedup();
    Ok(versions
        .into_iter()
        .enumerate()
        .map(|(i, version)| LoaderBuild { version, stable: i == 0 })
        .collect())
}

/// 官方安装器下载地址：镜像在前，上游在后。只拼公开 Maven 坐标，不包含其他启动器的安装逻辑。
pub fn installer_urls(loader: &str, mc: &str, loader_version: &str) -> Vec<String> {
    match loader {
        "forge" => {
            let coord = format!("{mc}-{loader_version}");
            let name = format!("forge-{coord}-installer.jar");
            vec![
                format!("https://bmclapi2.bangbang93.com/maven/net/minecraftforge/forge/{coord}/{name}"),
                format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{coord}/{name}"),
            ]
        }
        "neoforge" => {
            let name = format!("neoforge-{loader_version}-installer.jar");
            vec![
                format!("https://bmclapi2.bangbang93.com/maven/net/neoforged/neoforge/{loader_version}/{name}"),
                format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{loader_version}/{name}"),
            ]
        }
        _ => Vec::new(),
    }
}

/// 安装器写入 versions/ 时常见的版本 id。按顺序探测。
pub fn installed_version_ids(loader: &str, mc: &str, loader_version: &str) -> Vec<String> {
    match loader {
        "forge" => vec![
            format!("{mc}-forge-{loader_version}"),
            format!("{mc}-forge-{mc}-{loader_version}"),
        ],
        "neoforge" => vec![format!("neoforge-{loader_version}")],
        _ => Vec::new(),
    }
}

pub async fn list_for(loader: &str, game_version: &str) -> Result<Vec<LoaderBuild>> {
    const TTL: std::time::Duration = std::time::Duration::from_secs(10 * 60);
    let key = (loader.to_string(), game_version.to_string());
    if let Ok(guard) = loader_mem_cache().lock() {
        if let Some((ts, ref list)) = guard.get(&key) {
            if ts.elapsed() < TTL {
                return Ok(list.clone());
            }
        }
    }

    let prefer_mirror = crate::net_config().prefer_mirror;
    let mirror = crate::mirror_base();
    let res = match loader {
        "fabric" => {
            let bases = if prefer_mirror {
                vec![format!("{mirror}/fabric-meta/v2"), FABRIC_META.to_string()]
            } else {
                vec![FABRIC_META.to_string()]
            };
            list_meta_loaders_fallback(&bases, game_version).await?
        }
        "quilt" => {
            let bases = if prefer_mirror {
                vec![format!("{mirror}/quilt-meta/v3"), QUILT_META.to_string()]
            } else {
                vec![QUILT_META.to_string()]
            };
            list_meta_loaders_fallback(&bases, game_version).await?
        }
        "forge" => list_bmcl_forge(game_version).await?,
        "neoforge" => list_bmcl_neoforge(game_version).await?,
        _ => return Ok(Vec::new()),
    };

    if let Ok(mut guard) = loader_mem_cache().lock() {
        if guard.len() >= 128 {
            guard.clear();
        }
        guard.insert(key, (std::time::Instant::now(), res.clone()));
    }
    Ok(res)
}

/// 从 Forge / NeoForge 官方安装器 JAR 内的 `install_profile.json` 与 `version.json` 提取依赖库列表并去重。
pub fn extract_installer_libraries(jar_path: &std::path::Path) -> Result<Vec<crate::meta::Library>> {
    use std::collections::HashSet;
    use std::io::Read;

    #[derive(Deserialize)]
    struct LibList {
        #[serde(default)]
        libraries: Vec<crate::meta::Library>,
    }

    let file = std::fs::File::open(jar_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| PomeloError::Verify(format!("读取安装器压缩包失败：{e}")))?;

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for entry_name in ["install_profile.json", "version.json"] {
        let Ok(mut entry) = archive.by_name(entry_name) else {
            continue;
        };
        let mut raw = String::new();
        entry.read_to_string(&mut raw)?;
        let Ok(parsed) = serde_json::from_str::<LibList>(&raw) else {
            continue;
        };
        for lib in parsed.libraries {
            let Some(art) = crate::meta::artifact_of(&lib) else {
                continue;
            };
            if art.url.trim().is_empty() {
                continue;
            }
            let key = format!(
                "{}|{}",
                lib.name,
                art.path.as_deref().unwrap_or("")
            );
            if seen.insert(key) {
                out.push(lib);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installer_urls_use_public_maven() {
        let urls = installer_urls("forge", "1.20.1", "47.3.0");
        assert!(urls[0].contains("bmclapi2.bangbang93.com"));
        assert!(urls[1].ends_with("forge-1.20.1-47.3.0-installer.jar"));
        let neo = installer_urls("neoforge", "1.21.1", "21.1.172");
        assert!(neo[0].contains("/neoforge/21.1.172/neoforge-21.1.172-installer.jar"));
        assert_eq!(installed_version_ids("forge", "1.20.1", "47.3.0")[0], "1.20.1-forge-47.3.0");
        assert_eq!(installed_version_ids("neoforge", "1.21.1", "21.1.172")[0], "neoforge-21.1.172");
    }

    #[test]
    fn extracts_libraries_from_installer_jar() {
        use std::io::Write;
        let root = std::env::temp_dir().join(format!("pomelo-installer-libs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let jar = root.join("test-installer.jar");
        {
            let f = std::fs::File::create(&jar).unwrap();
            let mut zip = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("install_profile.json", opts).unwrap();
            zip.write_all(br#"{"libraries":[
                {"name":"net.example:shared:1.0","downloads":{"artifact":{"path":"net/example/shared/1.0/shared-1.0.jar","url":"https://maven.minecraftforge.net/net/example/shared/1.0/shared-1.0.jar"}}},
                {"name":"net.example:local-only:1.0","downloads":{"artifact":{"path":"net/example/local-only/1.0/local-only-1.0.jar","url":""}}}
            ]}"#).unwrap();
            zip.start_file("version.json", opts).unwrap();
            zip.write_all(br#"{"libraries":[
                {"name":"net.example:shared:1.0","downloads":{"artifact":{"path":"net/example/shared/1.0/shared-1.0.jar","url":"https://maven.minecraftforge.net/net/example/shared/1.0/shared-1.0.jar"}}},
                {"name":"net.example:runtime:2.0","downloads":{"artifact":{"path":"net/example/runtime/2.0/runtime-2.0.jar","url":"https://libraries.minecraft.net/net/example/runtime/2.0/runtime-2.0.jar"}}}
            ]}"#).unwrap();
            zip.finish().unwrap();
        }
        let libs = extract_installer_libraries(&jar).unwrap();
        let names: Vec<&str> = libs.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, vec!["net.example:shared:1.0", "net.example:runtime:2.0"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn newer_loader_sorts_first() {
        assert_eq!(cmp_loader_version("47.3.0", "47.2.20"), std::cmp::Ordering::Less);
        assert_eq!(cmp_loader_version("21.1.9", "21.1.10"), std::cmp::Ordering::Greater);
        assert_eq!(cmp_loader_version("0.16.9", "0.16.10"), std::cmp::Ordering::Greater);
    }

    #[test]
    fn choose_prefers_requested_then_stable() {
        let list = vec![
            LoaderBuild { version: "0.16.14".into(), stable: false },
            LoaderBuild { version: "0.16.9".into(), stable: true },
        ];
        assert_eq!(choose_loader(&list, Some("0.15.0")).unwrap(), "0.15.0");
        assert_eq!(choose_loader(&list, None).unwrap(), "0.16.9");
        assert_eq!(choose_loader(&list, Some("  ")).unwrap(), "0.16.9");
    }
}
