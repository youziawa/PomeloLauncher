//! 版本元数据：清单、版本 JSON 模型、inheritsFrom 合并、规则求值、下载清单生成。

use crate::error::{PomeloError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

pub const OFFICIAL_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const BMCLAPI_MANIFEST: &str = "https://bmclapi2.bangbang93.com/mc/game/version_manifest_v2.json";
pub const ASSET_BASE: &str = "https://resources.download.minecraft.net";

#[derive(Debug, Clone, Deserialize)]
pub struct VersionManifest {
    pub latest: LatestVersions,
    pub versions: Vec<VersionSummary>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LatestVersions {
    pub release: String,
    pub snapshot: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VersionSummary {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    #[serde(rename = "releaseTime", default)]
    pub release_time: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct VersionPatch {
    pub id: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(rename = "mainClass", default)]
    pub main_class: Option<String>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(default)]
    pub arguments: Option<Arguments>,
    #[serde(rename = "minecraftArguments", default)]
    pub minecraft_arguments: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct VersionJson {
    pub id: String,
    #[serde(rename = "inheritsFrom", default, skip_serializing_if = "Option::is_none")]
    pub inherits_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jar: Option<String>,
    #[serde(rename = "mainClass", default)]
    pub main_class: Option<String>,
    #[serde(default)]
    pub assets: Option<String>,
    #[serde(rename = "assetIndex", default)]
    pub asset_index: Option<AssetIndexRef>,
    #[serde(default)]
    pub downloads: Option<VersionDownloads>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(default)]
    pub arguments: Option<Arguments>,
    #[serde(rename = "minecraftArguments", default)]
    pub minecraft_arguments: Option<String>,
    #[serde(rename = "javaVersion", default)]
    pub java_version: Option<JavaVersion>,
    #[serde(default)]
    pub logging: Option<Logging>,
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    #[serde(rename = "releaseTime", default)]
    pub release_time: Option<String>,
    #[serde(default)]
    pub patches: Vec<VersionPatch>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct AssetIndexRef {
    pub id: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(rename = "totalSize", default)]
    pub total_size: Option<u64>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct VersionDownloads {
    #[serde(default)]
    pub client: Option<Artifact>,
    #[serde(default)]
    pub server: Option<Artifact>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct Artifact {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    pub url: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct Library {
    pub name: String,
    #[serde(default)]
    pub downloads: Option<LibraryDownloads>,
    /// Fabric 等安装器profile使用 name+url(maven 基址)+sha1+size 形式
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    #[serde(default)]
    pub natives: Option<HashMap<String, String>>,
    #[serde(default)]
    pub extract: Option<Extract>,
}

/// 统一取库的下载信息：优先 downloads.artifact，否则由 name+url 合成（Fabric profile 形式）
pub fn artifact_of(lib: &Library) -> Option<Artifact> {
    if let Some(a) = lib.downloads.as_ref().and_then(|d| d.artifact.as_ref()) {
        return Some(a.clone());
    }
    let base = lib.url.as_deref().map(str::trim).filter(|s| !s.is_empty())?;
    let path = library_path(&lib.name)?;
    Some(Artifact {
        path: Some(path.clone()),
        sha1: lib.sha1.clone(),
        size: lib.size,
        url: format!("{}/{}", base.trim_end_matches('/'), path),
    })
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct LibraryDownloads {
    #[serde(default)]
    pub artifact: Option<Artifact>,
    #[serde(default)]
    pub classifiers: HashMap<String, Artifact>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct Extract {
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct Rule {
    pub action: String,
    #[serde(default)]
    pub os: Option<OsRule>,
    #[serde(default)]
    pub features: Option<HashMap<String, bool>>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct OsRule {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct Arguments {
    #[serde(default)]
    pub game: Vec<Value>,
    #[serde(default)]
    pub jvm: Vec<Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct JavaVersion {
    #[serde(default)]
    pub component: Option<String>,
    #[serde(rename = "majorVersion", default)]
    pub major_version: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct Logging {
    #[serde(default)]
    pub client: Option<LoggingClient>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct LoggingClient {
    pub argument: String,
    pub file: Artifact,
}

/// 运行环境（规则求值用）
#[derive(Debug, Clone)]
pub struct Env {
    pub os: String,
    pub arch: String,
    pub os_version: String,
}

impl Env {
    pub fn current() -> Self {
        let os = if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "macos") {
            "osx"
        } else {
            "linux"
        }
        .to_string();
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x86_64",
            "aarch64" => "arm64",
            "x86" => "x86",
            other => other,
        }
        .to_string();
        Env { os, arch, os_version: String::new() }
    }
}

/// 规则求值：无规则=允许；有规则时按顺序最后匹配项生效（默认拒绝）。
pub fn rules_allow(rules: &[Rule], env: &Env) -> bool {
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for r in rules {
        if !rule_matches(r, env) {
            continue;
        }
        allowed = r.action == "allow";
    }
    allowed
}

fn rule_matches(r: &Rule, env: &Env) -> bool {
    if let Some(features) = &r.features {
        // M0 不启用任何特性开关（demo 用户 / 快速试玩等），要求特性的规则一律不匹配
        if features.values().any(|v| *v) {
            return false;
        }
    }
    if let Some(os) = &r.os {
        if let Some(name) = &os.name {
            if name != &env.os {
                return false;
            }
        }
        if let Some(arch) = &os.arch {
            if arch != &env.arch {
                return false;
            }
        }
        if let Some(ver) = &os.version {
            if !ver.is_empty() && !env.os_version.is_empty() && !env.os_version.contains(ver) {
                return false;
            }
        }
    }
    true
}

#[derive(Debug, Clone)]
pub struct ResolvedVersion {
    pub id: String,
    /// 客户端 jar 所在版本（inheritsFrom 链的根）
    pub jar_id: String,
    pub main_class: String,
    pub assets: String,
    pub asset_index: Option<AssetIndexRef>,
    pub downloads: Option<VersionDownloads>,
    pub libraries: Vec<Library>,
    pub arguments: Arguments,
    pub minecraft_arguments: Option<String>,
    pub java_version: Option<JavaVersion>,
    pub logging: Option<Logging>,
    pub kind: Option<String>,
}

/// 合并 inheritsFrom 链（chain[0] 为最子版本，末尾为根）。
pub fn resolve_chain(chain: &[VersionJson]) -> Result<ResolvedVersion> {
    let first = chain.first().ok_or_else(|| PomeloError::NotFound("版本链为空".into()))?;
    let root = chain.last().unwrap();
    let main_class = chain
        .iter()
        .find_map(|v| {
            v.main_class
                .clone()
                .or_else(|| v.patches.iter().rev().find_map(|p| p.main_class.clone()))
        })
        .ok_or_else(|| PomeloError::Launch(format!("版本 {} 缺少 mainClass", first.id)))?;
    let assets = chain.iter().find_map(|v| v.assets.clone()).unwrap_or_else(|| "legacy".into());
    let asset_index = chain.iter().find_map(|v| v.asset_index.clone());
    let downloads = chain.iter().find_map(|v| v.downloads.clone());
    let java_version = chain.iter().find_map(|v| v.java_version.clone());
    let logging = chain.iter().find_map(|v| v.logging.clone());
    let minecraft_arguments = chain.iter().find_map(|v| {
        v.minecraft_arguments
            .clone()
            .or_else(|| v.patches.iter().rev().find_map(|p| p.minecraft_arguments.clone()))
    });

    // 库：根版本在前，子版本（及 HMCL patches）覆盖同 group:artifact[:classifier] 的条目
    let mut libs: Vec<Library> = Vec::new();
    let mut push_lib = |lib: &Library| {
        let key = library_key(&lib.name);
        match libs.iter().position(|l| library_key(&l.name) == key) {
            Some(pos) => libs[pos] = lib.clone(),
            None => libs.push(lib.clone()),
        }
    };
    for v in chain.iter().rev() {
        for lib in &v.libraries {
            push_lib(lib);
        }
        if v.libraries.is_empty() && !v.patches.is_empty() {
            for patch in &v.patches {
                for lib in &patch.libraries {
                    push_lib(lib);
                }
            }
        }
    }

    // 参数：根在前，子版本追加
    let mut arguments = Arguments::default();
    for v in chain.iter().rev() {
        if let Some(a) = &v.arguments {
            arguments.game.extend(a.game.iter().cloned());
            arguments.jvm.extend(a.jvm.iter().cloned());
        } else if !v.patches.is_empty() {
            for patch in &v.patches {
                if let Some(a) = &patch.arguments {
                    arguments.game.extend(a.game.iter().cloned());
                    arguments.jvm.extend(a.jvm.iter().cloned());
                }
            }
        }
    }

    let jar_id = chain
        .iter()
        .find_map(|v| v.jar.clone().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| root.id.clone());

    Ok(ResolvedVersion {
        id: first.id.clone(),
        jar_id,
        main_class,
        assets,
        asset_index,
        downloads,
        libraries: libs,
        arguments,
        minecraft_arguments,
        java_version,
        logging,
        kind: first.kind.clone().or_else(|| root.kind.clone()),
    })
}

/// 剥离 Maven 坐标末尾可选的 `@ext` 后缀，返回 `(坐标, 扩展名)`
fn split_maven_ext(name: &str) -> (&str, &str) {
    match name.rsplit_once('@') {
        Some((coord, ext)) if !ext.is_empty() && !ext.contains(':') => (coord, ext),
        _ => (name, "jar"),
    }
}

/// maven 坐标 key：group:artifact[:classifier][@ext]（用于去重；不同 classifier/ext 是不同文件）
pub fn library_key(name: &str) -> String {
    let (coord, ext) = split_maven_ext(name);
    let parts: Vec<&str> = coord.split(':').collect();
    let base = match parts.len() {
        n if n >= 4 => format!("{}:{}:{}", parts[0], parts[1], parts[3]),
        n if n >= 2 => format!("{}:{}", parts[0], parts[1]),
        _ => coord.to_string(),
    };
    if ext == "jar" {
        base
    } else {
        format!("{base}@{ext}")
    }
}

/// 取 maven 坐标的 classifier（第 4 段，不含 @ext）
pub fn classifier_of(name: &str) -> Option<&str> {
    split_maven_ext(name).0.split(':').nth(3)
}

/// 现代版本 JSON 的 natives 变体按架构后缀区分：natives-windows / -arm64 / -x86
fn arch_matches_classifier(classifier: &str, env: &Env) -> bool {
    let Some(rest) = classifier.strip_prefix("natives-") else {
        return true;
    };
    if rest.ends_with("-arm64") {
        env.arch == "arm64"
    } else if rest.ends_with("-x86") {
        env.arch == "x86"
    } else {
        // 无后缀的 natives-{os} 为 x86_64 版本
        env.arch == "x86_64"
    }
}

/// 库在当前平台是否可用（规则 + 架构变体）
pub fn library_usable(lib: &Library, env: &Env) -> bool {
    if !rules_allow(&lib.rules, env) {
        return false;
    }
    match classifier_of(&lib.name) {
        Some(c) if c.starts_with("natives-") => arch_matches_classifier(c, env),
        _ => true,
    }
}

/// 从 maven 坐标推导相对路径（支持 `@ext`，默认 `.jar`）
pub fn library_path(name: &str) -> Option<String> {
    let (coord, ext) = split_maven_ext(name);
    let parts: Vec<&str> = coord.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group = parts[0];
    let artifact = parts[1];
    let version = parts[2];
    let classifier = parts.get(3).map(|s| format!("-{}", s)).unwrap_or_default();
    Some(format!(
        "{}/{}/{}/{}-{}{}.{}",
        group.replace('.', "/"),
        artifact,
        version,
        artifact,
        version,
        classifier,
        ext
    ))
}

/// 生效库（规则允许且存在 artifact），用于 classpath
pub fn classpath_libraries<'a>(resolved: &'a ResolvedVersion, env: &Env) -> Vec<&'a Library> {
    resolved
        .libraries
        .iter()
        .filter(|l| library_usable(l, env))
        .filter(|l| l.natives.is_none())
        .collect()
}

/// 当前平台需要解压的 natives：(classifier, artifact, extract_excludes)
pub fn native_artifacts<'a>(resolved: &'a ResolvedVersion, env: &Env) -> Vec<(String, &'a Artifact, Vec<String>)> {
    let arch_bits = if env.arch == "x86" { "32" } else { "64" };
    let mut out = Vec::new();
    for lib in &resolved.libraries {
        if !library_usable(lib, env) {
            continue;
        }
        let Some(natives) = &lib.natives else { continue };
        let Some(raw_classifier) = natives.get(&env.os) else { continue };
        let classifier = raw_classifier.replace("${arch}", arch_bits);
        let art = lib
            .downloads
            .as_ref()
            .and_then(|d| {
                d.classifiers
                    .get(&classifier)
                    .or_else(|| d.classifiers.get(raw_classifier))
                    .or_else(|| d.classifiers.get(&format!("{}-{}", classifier, env.arch)))
            });
        if let Some(a) = art {
            let excludes = lib.extract.as_ref().map(|e| e.exclude.clone()).unwrap_or_default();
            out.push((classifier, a, excludes));
        }
    }
    out
}

/* ---------------- 网络 ---------------- */

fn client() -> Result<reqwest::Client> {
    crate::shared_http_client()
}

fn manifest_mem_cache() -> &'static std::sync::Mutex<Option<(std::time::Instant, VersionManifest)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Option<(std::time::Instant, VersionManifest)>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(None))
}

async fn fetch_manifest_with_timeout(url: &str, timeout: std::time::Duration) -> Result<(VersionManifest, String)> {
    let resp = client()?.get(url).timeout(timeout).send().await?.error_for_status()?;
    let raw = resp.text().await?;
    let parsed = serde_json::from_str::<VersionManifest>(&raw)?;
    Ok((parsed, raw))
}

pub async fn fetch_manifest(url: &str) -> Result<VersionManifest> {
    let (parsed, _) = fetch_manifest_with_timeout(url, std::time::Duration::from_secs(15)).await?;
    Ok(parsed)
}

/// 清单获取：按顺序尝试多个源（如 BMCLAPI → 官方），任一成功即返回。
pub async fn fetch_manifest_fallback(urls: &[&str]) -> Result<VersionManifest> {
    let per_url = if urls.len() > 1 {
        std::time::Duration::from_secs(8)
    } else {
        std::time::Duration::from_secs(15)
    };
    let mut last: Option<PomeloError> = None;
    for url in urls {
        match fetch_manifest_with_timeout(url, per_url).await {
            Ok((m, _)) => return Ok(m),
            Err(e) => {
                tracing::warn!("清单源 {url} 不可用：{e}");
                last = Some(e);
            }
        }
    }
    Err(last.unwrap_or_else(|| PomeloError::NotFound("没有可用的版本清单源".into())))
}

/// 带内存（10 分钟 TTL）与磁盘（`cache/meta/version_manifest_v2.json`，24 小时 TTL + 断网兜底）的两级清单查询。
pub async fn fetch_manifest_cached(
    data_root: &Path,
    urls: &[&str],
    force_refresh: bool,
) -> Result<VersionManifest> {
    const MEM_TTL: std::time::Duration = std::time::Duration::from_secs(10 * 60);
    const DISK_TTL: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);
    let cache_path = data_root.join("cache").join("meta").join("version_manifest_v2.json");

    if !force_refresh {
        if let Ok(guard) = manifest_mem_cache().lock() {
            if let Some((ts, ref cached)) = *guard {
                if ts.elapsed() < MEM_TTL {
                    return Ok(cached.clone());
                }
            }
        }
        if let Ok(meta) = std::fs::metadata(&cache_path) {
            let fresh = meta
                .modified()
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|e| e < DISK_TTL);
            if fresh {
                if let Ok(raw) = std::fs::read(&cache_path) {
                    if let Ok(parsed) = serde_json::from_slice::<VersionManifest>(&raw) {
                        if let Ok(mut guard) = manifest_mem_cache().lock() {
                            *guard = Some((std::time::Instant::now(), parsed.clone()));
                        }
                        return Ok(parsed);
                    }
                }
            }
        }
    }

    let per_url = if urls.len() > 1 {
        std::time::Duration::from_secs(8)
    } else {
        std::time::Duration::from_secs(15)
    };
    let mut last: Option<PomeloError> = None;
    for url in urls {
        match fetch_manifest_with_timeout(url, per_url).await {
            Ok((parsed, raw)) => {
                if let Some(parent) = cache_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let tmp = cache_path.with_extension("json.tmp");
                if std::fs::write(&tmp, raw.as_bytes()).is_ok() {
                    let _ = std::fs::rename(&tmp, &cache_path);
                }
                if let Ok(mut guard) = manifest_mem_cache().lock() {
                    *guard = Some((std::time::Instant::now(), parsed.clone()));
                }
                return Ok(parsed);
            }
            Err(e) => {
                tracing::warn!("清单源 {url} 不可用：{e}");
                last = Some(e);
            }
        }
    }

    if let Ok(raw) = std::fs::read(&cache_path) {
        if let Ok(parsed) = serde_json::from_slice::<VersionManifest>(&raw) {
            tracing::warn!("版本清单联网失败，回退使用本地过期缓存");
            return Ok(parsed);
        }
    }
    Err(last.unwrap_or_else(|| PomeloError::NotFound("没有可用的版本清单源".into())))
}

pub async fn fetch_version_json(url: &str) -> Result<VersionJson> {
    let resp = client()?.get(url).send().await?.error_for_status()?;
    Ok(resp.json::<VersionJson>().await?)
}

/// 从清单拉取指定版本 JSON（仅返回内存对象，不向 `versions/<mc_version>` 落盘）。
pub async fn fetch_version_from_manifest(version_id: &str, manifest_url: &str) -> Result<VersionJson> {
    let manifest = fetch_manifest_fallback(&[manifest_url, OFFICIAL_MANIFEST]).await?;
    let summary = manifest
        .versions
        .iter()
        .find(|v| v.id == version_id)
        .ok_or_else(|| PomeloError::NotFound(format!("版本 {} 不在清单中", version_id)))?;
    fetch_version_json_with_mirror(&summary.url, manifest_url).await
}

/// 将 `inheritsFrom` 链（`chain[0]` 为加载器子版本，末尾为原版）合并为独立自包含的「目录即实例」版本 JSON。
/// 同时写入 HMCL 兼容的 `patches` 元信息，便于 HMCL / PCL / BakaXL 等启动器直接识别游戏版本与加载器。
pub fn merge_chain_to_standalone(
    instance_id: &str,
    mc_version: &str,
    loader: &str,
    loader_version: Option<&str>,
    chain: &[VersionJson],
) -> Result<VersionJson> {
    let resolved = resolve_chain(chain)?;
    let root = chain.last().ok_or_else(|| PomeloError::NotFound("版本链为空".into()))?;
    let first = chain.first().unwrap();
    let mut patches = vec![VersionPatch {
        id: "game".into(),
        version: Some(mc_version.to_string()),
        ..Default::default()
    }];
    if loader != "vanilla" {
        patches.push(VersionPatch {
            id: loader.to_string(),
            version: loader_version.map(str::to_string),
            ..Default::default()
        });
    }
    Ok(VersionJson {
        id: instance_id.to_string(),
        inherits_from: None,
        jar: Some(instance_id.to_string()),
        main_class: Some(resolved.main_class),
        assets: Some(resolved.assets),
        asset_index: resolved.asset_index,
        downloads: resolved.downloads,
        libraries: resolved.libraries,
        arguments: Some(resolved.arguments),
        minecraft_arguments: resolved.minecraft_arguments,
        java_version: resolved.java_version,
        logging: resolved.logging,
        kind: resolved.kind,
        release_time: first.release_time.clone().or_else(|| root.release_time.clone()),
        patches,
    })
}

/// 当使用镜像清单（如 BMCLAPI）时，清单内 `versions[].url` 仍可能指向官方 `piston-meta.mojang.com`，
/// 将其改写为同源镜像地址（如 `https://bmclapi2.bangbang93.com/v1/packages/...`）。
pub fn mirror_meta_url(url: &str, manifest_url: &str) -> Option<String> {
    if manifest_url == OFFICIAL_MANIFEST {
        return None;
    }
    let base = manifest_url
        .strip_suffix("/mc/game/version_manifest_v2.json")?
        .trim_end_matches('/');
    const META_HOSTS: &[&str] = &[
        "https://piston-meta.mojang.com/",
        "https://launchermeta.mojang.com/",
        "https://piston-data.mojang.com/",
        "https://launcher.mojang.com/",
    ];
    for prefix in META_HOSTS {
        if let Some(rest) = url.strip_prefix(prefix) {
            return Some(format!("{base}/{rest}"));
        }
    }
    None
}

async fn fetch_version_json_with_mirror(url: &str, manifest_url: &str) -> Result<VersionJson> {
    if let Some(mirrored) = mirror_meta_url(url, manifest_url) {
        match fetch_version_json(&mirrored).await {
            Ok(json) => return Ok(json),
            Err(e) => {
                tracing::warn!("镜像版本 JSON {mirrored} 不可用，回退官方源：{e}");
            }
        }
    }
    fetch_version_json(url).await
}

/// 拉取（或读取缓存）版本完整链：versions/<id>/<id>.json + inheritsFrom 父级。
/// 本地已存在全部 JSON 时完全离线读取，不触发清单网络请求。
pub async fn load_version_chain(
    versions_dir: &Path,
    version_id: &str,
    manifest_url: &str,
) -> Result<Vec<VersionJson>> {
    let mut chain = Vec::new();
    let mut current = version_id.to_string();
    let mut manifest: Option<VersionManifest> = None;
    loop {
        let dir = versions_dir.join(&current);
        let path = dir.join(format!("{}.json", current));
        let json: VersionJson = if path.exists() {
            serde_json::from_str(&std::fs::read_to_string(&path)?)?
        } else {
            if manifest.is_none() {
                manifest = Some(fetch_manifest_fallback(&[manifest_url, OFFICIAL_MANIFEST]).await?);
            }
            let summary = manifest
                .as_ref()
                .unwrap()
                .versions
                .iter()
                .find(|v| v.id == current)
                .ok_or_else(|| PomeloError::NotFound(format!("版本 {} 不在清单中", current)))?;
            let json = fetch_version_json_with_mirror(&summary.url, manifest_url).await?;
            std::fs::create_dir_all(&dir)?;
            std::fs::write(&path, serde_json::to_vec_pretty(&json)?)?;
            json
        };
        let parent = json.inherits_from.clone();
        chain.push(json);
        match parent {
            Some(p) => current = p,
            None => break,
        }
        if chain.len() > 8 {
            return Err(PomeloError::Launch("版本继承链过深".into()));
        }
    }
    Ok(chain)
}

/// 生成下载清单需要的资产索引对象
#[derive(Debug, Clone, Deserialize)]
pub struct AssetIndex {
    pub objects: HashMap<String, AssetObject>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetObject {
    pub hash: String,
    pub size: u64,
}

pub async fn fetch_asset_index(url: &str) -> Result<AssetIndex> {
    let resp = client()?.get(url).send().await?.error_for_status()?;
    Ok(resp.json::<AssetIndex>().await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_version_json_url_when_using_mirror_manifest() {
        let official_url = "https://piston-meta.mojang.com/v1/packages/e41741935dd/1.21.8.json";
        assert_eq!(
            mirror_meta_url(official_url, BMCLAPI_MANIFEST).as_deref(),
            Some("https://bmclapi2.bangbang93.com/v1/packages/e41741935dd/1.21.8.json")
        );
        assert_eq!(
            mirror_meta_url(
                "https://launchermeta.mojang.com/v1/packages/abc/1.16.5.json",
                "https://mirror.example.com/mc/game/version_manifest_v2.json"
            )
            .as_deref(),
            Some("https://mirror.example.com/v1/packages/abc/1.16.5.json")
        );
        assert_eq!(mirror_meta_url(official_url, OFFICIAL_MANIFEST), None);
    }

    #[test]
    fn merges_loader_and_vanilla_into_standalone_instance_json() {
        let vanilla = VersionJson {
            id: "1.21.1".into(),
            main_class: Some("net.minecraft.client.main.Main".into()),
            assets: Some("17".into()),
            libraries: vec![Library { name: "com.mojang:brigadier:1.0.18".into(), ..Default::default() }],
            ..Default::default()
        };
        let fabric = VersionJson {
            id: "fabric-loader-0.20.1-1.21.1".into(),
            inherits_from: Some("1.21.1".into()),
            main_class: Some("net.fabricmc.loader.impl.launch.knot.KnotClient".into()),
            libraries: vec![Library { name: "net.fabricmc:fabric-loader:0.20.1".into(), ..Default::default() }],
            ..Default::default()
        };
        let merged = merge_chain_to_standalone(
            "My-Fabric-Pack",
            "1.21.1",
            "fabric",
            Some("0.20.1"),
            &[fabric, vanilla],
        )
        .unwrap();
        assert_eq!(merged.id, "My-Fabric-Pack");
        assert!(merged.inherits_from.is_none());
        assert_eq!(merged.jar.as_deref(), Some("My-Fabric-Pack"));
        assert_eq!(
            merged.main_class.as_deref(),
            Some("net.fabricmc.loader.impl.launch.knot.KnotClient")
        );
        assert_eq!(merged.patches.len(), 2);
        assert_eq!(merged.patches[0].id, "game");
        assert_eq!(merged.patches[0].version.as_deref(), Some("1.21.1"));
        assert_eq!(merged.patches[1].id, "fabric");
        assert_eq!(merged.patches[1].version.as_deref(), Some("0.20.1"));
        assert_eq!(merged.libraries.len(), 2);
    }

    #[tokio::test]
    async fn manifest_disk_cache_hits_without_network() {
        let dir = std::env::temp_dir().join(format!("pomelo-manifest-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let meta_dir = dir.join("cache").join("meta");
        std::fs::create_dir_all(&meta_dir).unwrap();
        let sample = r#"{"latest":{"release":"1.21.4","snapshot":"25w02a"},"versions":[{"id":"1.21.4","type":"release","url":"https://example.invalid/1.21.4.json","releaseTime":"2024-12-03T00:00:00+00:00"}]}"#;
        std::fs::write(meta_dir.join("version_manifest_v2.json"), sample).unwrap();

        let manifest = fetch_manifest_cached(&dir, &["http://127.0.0.1:9/unreachable"], false)
            .await
            .unwrap();
        assert_eq!(manifest.latest.release, "1.21.4");
        assert_eq!(manifest.versions.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
