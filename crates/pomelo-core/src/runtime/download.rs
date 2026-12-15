//! Mojang `java-runtime` 清单，失败时改用 Foojay 的公开 JRE 包。
//! 产物放在数据目录 `java/` 下，供启动器在本机没有合适 Java 时选用。

use crate::error::{PomeloError, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

const ALL_JSON: &str = "https://piston-meta.mojang.com/v1/products/java-runtime/2ec0cc96c44e4a2ca1e4a0a0a0/all.json";
const ALL_JSON_FALLBACK: &str = "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e4a2ca1e4a0a0a0/all.json";

pub fn component_for(major: u32) -> &'static str {
    match major {
        0..=8 => "jre-legacy",
        9..=16 => "java-runtime-alpha",
        17 => "java-runtime-gamma",
        18..=21 => "java-runtime-delta",
        _ => "java-runtime-epsilon",
    }
}

fn os_key() -> &'static str {
    if cfg!(windows) {
        if cfg!(target_arch = "aarch64") { "windows-arm64" } else { "windows-x64" }
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") { "mac-os-arm64" } else { "mac-os" }
    } else if cfg!(target_arch = "aarch64") {
        "linux-arm64"
    } else {
        "linux"
    }
}

fn foojay_os() -> &'static str {
    if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "macos" } else { "linux" }
}

fn foojay_arch() -> &'static str {
    if cfg!(target_arch = "aarch64") { "aarch64" } else { "x64" }
}

fn client() -> Result<reqwest::Client> {
    crate::http_client(
        reqwest::Client::builder()
            .user_agent("PomeloLauncher/0.1 (+https://github.com/youziawa/PomeloLauncher)")
            .timeout(Duration::from_secs(180)),
    )
    .build()
    .map_err(PomeloError::Http)
}

pub fn find_java(dir: &Path) -> Option<PathBuf> {
    fn walk(dir: &Path, depth: u32) -> Option<PathBuf> {
        if depth > 6 {
            return None;
        }
        let names = if cfg!(windows) { ["javaw.exe", "java.exe"] } else { ["java", "java"] };
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
            let nested = dir.join("bin").join(name);
            if nested.is_file() {
                return Some(nested);
            }
        }
        let entries = std::fs::read_dir(dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(found) = walk(&path, depth + 1) {
                    return Some(found);
                }
            }
        }
        None
    }
    if dir.is_dir() { walk(dir, 0) } else { None }
}

pub async fn ensure_runtime(root: &Path, component: &str, major: u32) -> Result<PathBuf> {
    let dir = root.join("java").join(safe_component(component));
    if let Some(bin) = find_java(&dir) {
        return Ok(bin);
    }
    let foojay_dir = root.join("java").join(format!("foojay-{major}"));
    if let Some(bin) = find_java(&foojay_dir) {
        return Ok(bin);
    }
    std::fs::create_dir_all(&dir)?;
    let mojang_err = match download_mojang(&dir, component).await {
        Ok(()) => {
            if let Some(bin) = find_java(&dir) {
                return Ok(bin);
            }
            "清单下载完成但没有 java 可执行文件".to_string()
        }
        Err(e) => e.to_string(),
    };
    download_foojay(&foojay_dir, major).await.map_err(|e| {
        PomeloError::NotFound(format!("Mojang Java 清单失败（{mojang_err}），Foojay 也失败：{e}"))
    })?;
    find_java(&foojay_dir).ok_or_else(|| PomeloError::NotFound("Java 运行时下载后没有找到可执行文件".into()))
}

fn safe_component(component: &str) -> String {
    let cleaned: String = component
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    if cleaned.is_empty() { "java-runtime".into() } else { cleaned }
}

async fn download_mojang(dir: &Path, component: &str) -> Result<()> {
    let http = client()?;
    let manifest_url = runtime_manifest_url(&http, component).await?;
    let manifest: serde_json::Value = http.get(&manifest_url).send().await?.error_for_status()?.json().await?;
    let files = manifest
        .get("files")
        .and_then(|v| v.as_object())
        .ok_or_else(|| PomeloError::Verify("Java 运行时清单没有 files".into()))?;
    for (rel, meta) in files {
        if meta.get("type").and_then(|v| v.as_str()) != Some("file") {
            continue;
        }
        let url = meta.pointer("/downloads/raw/url").and_then(|v| v.as_str()).unwrap_or("");
        if !url.starts_with("https://") {
            continue;
        }
        let dest = dir.join(safe_rel(rel)?);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = http.get(url).send().await?.error_for_status()?.bytes().await?;
        std::fs::write(&dest, &bytes)?;
        #[cfg(unix)]
        if meta.get("executable").and_then(|v| v.as_bool()).unwrap_or(false) {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
        }
    }
    Ok(())
}

async fn runtime_manifest_url(http: &reqwest::Client, component: &str) -> Result<String> {
    let mut last = String::from("清单不可用");
    for endpoint in [ALL_JSON, ALL_JSON_FALLBACK] {
        match http.get(endpoint).send().await {
            Ok(resp) => match resp.error_for_status() {
                Ok(ok) => match ok.json::<serde_json::Value>().await {
                    Ok(all) => {
                        if let Some(url) = all
                            .get(os_key())
                            .and_then(|os| os.get(component))
                            .and_then(|list| list.as_array())
                            .and_then(|list| list.first())
                            .and_then(|item| item.pointer("/manifest/url"))
                            .and_then(|v| v.as_str())
                        {
                            if url.starts_with("https://") {
                                return Ok(url.to_string());
                            }
                        }
                        last = format!("{component} 不在 {endpoint} 的 {} 列表里", os_key());
                    }
                    Err(e) => last = e.to_string(),
                },
                Err(e) => last = e.to_string(),
            },
            Err(e) => last = e.to_string(),
        }
    }
    Err(PomeloError::NotFound(last))
}

fn safe_rel(path: &str) -> Result<PathBuf> {
    if path.is_empty() || path.contains("..") || path.starts_with('/') || path.starts_with('\\') {
        return Err(PomeloError::Verify(format!("Java 运行时路径不安全：{path}")));
    }
    Ok(PathBuf::from(path))
}

async fn download_foojay(dir: &Path, major: u32) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let http = client()?;
    let url = format!(
        "https://api.foojay.io/disco/v3.0/packages?package_type=jre&javafx_bundled=false&latest=available&release_status=ga&directly_downloadable=true&os={}&architecture={}&archive_type=zip&version={major}",
        foojay_os(),
        foojay_arch()
    );
    let body: serde_json::Value = http.get(&url).send().await?.error_for_status()?.json().await?;
    let item = body
        .get("result")
        .and_then(|v| v.as_array())
        .and_then(|list| list.first())
        .ok_or_else(|| PomeloError::NotFound(format!("Foojay 没有 Java {major} 的 Windows/当前平台包")))?;
    let link = item
        .get("direct_download_uri")
        .and_then(|v| v.as_str())
        .or_else(|| item.pointer("/links/pkg_download_redirect").and_then(|v| v.as_str()))
        .ok_or_else(|| PomeloError::NotFound("Foojay 没有给出下载地址".into()))?;
    if !link.starts_with("https://") {
        return Err(PomeloError::Verify("Foojay 下载地址不是 https".into()));
    }
    let bytes = http.get(link).send().await?.error_for_status()?.bytes().await?;
    let cursor = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|e| PomeloError::Verify(e.to_string()))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| PomeloError::Verify(e.to_string()))?;
        let name = entry.name().replace('\\', "/");
        if name.ends_with('/') || name.contains("..") {
            continue;
        }
        let dest = dir.join(&name);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::fs::File::create(&dest)?;
        std::io::copy(&mut entry, &mut out)?;
        #[cfg(unix)]
        apply_unix_zip_mode(&dest, &name, entry.unix_mode());
    }
    Ok(())
}

pub const ZULU_MAJORS: &[u32] = &[21, 17, 8, 25, 11];

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ZuluPackage {
    pub package_uuid: String,
    pub major: u32,
    pub java_version: String,
    pub zulu_version: String,
    pub package_type: String,
    pub name: String,
    pub download_url: String,
    pub os: String,
    pub arch: String,
    pub sha256: Option<String>,
    pub size: Option<u64>,
}

pub fn normalize_zulu_pkg_type(raw: &str) -> &'static str {
    if raw.trim().eq_ignore_ascii_case("jre") {
        "jre"
    } else {
        "jdk"
    }
}

pub fn zulu_install_dir(root: &Path, major: u32, package_type: &str) -> PathBuf {
    root.join("java")
        .join(format!("zulu-{major}-{}", normalize_zulu_pkg_type(package_type)))
}

fn format_ver_parts(parts: &[u32]) -> String {
    parts.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(".")
}

/// 解析 Azul Metadata API v1 返回的包列表，按 `ZULU_MAJORS` 顺序各取最新一个非 CRaC/CP 正式包。
pub fn parse_zulu_packages(raw_json: &str, package_type: &str) -> Result<Vec<ZuluPackage>> {
    #[derive(serde::Deserialize)]
    struct ApiEntry {
        package_uuid: String,
        name: String,
        download_url: String,
        #[serde(default)]
        java_version: Vec<u32>,
        #[serde(default)]
        distro_version: Vec<u32>,
        #[serde(default)]
        sha256_hash: Option<String>,
        #[serde(default)]
        size: Option<u64>,
    }

    let entries: Vec<ApiEntry> = serde_json::from_str(raw_json)?;
    let pkg = normalize_zulu_pkg_type(package_type).to_string();
    let os = foojay_os().to_string();
    let arch = foojay_arch().to_string();

    let mut out = Vec::new();
    for &major in ZULU_MAJORS {
        if let Some(item) = entries.iter().find(|e| {
            e.java_version.first() == Some(&major)
                && !e.name.contains("-crac-")
                && !e.name.contains("-cp")
                && e.download_url.starts_with("https://")
        }) {
            out.push(ZuluPackage {
                package_uuid: item.package_uuid.clone(),
                major,
                java_version: format_ver_parts(&item.java_version),
                zulu_version: format_ver_parts(&item.distro_version),
                package_type: pkg.clone(),
                name: item.name.clone(),
                download_url: item.download_url.clone(),
                os: os.clone(),
                arch: arch.clone(),
                sha256: item.sha256_hash.clone(),
                size: item.size,
            });
        }
    }
    Ok(out)
}

pub async fn list_zulu_packages(package_type: &str) -> Result<Vec<ZuluPackage>> {
    let pkg = normalize_zulu_pkg_type(package_type);
    let url = format!(
        "https://api.azul.com/metadata/v1/zulu/packages/?os={}&arch={}&archive_type=zip&java_package_type={}&javafx_bundled=false&crac_supported=false&latest=true&release_status=ga&availability_types=CA&page_size=60",
        foojay_os(),
        foojay_arch(),
        pkg
    );
    let http = client()?;
    let raw = http.get(&url).send().await?.error_for_status()?.text().await?;
    parse_zulu_packages(&raw, pkg)
}

pub async fn fetch_zulu_package_detail(package_uuid: &str) -> Result<(Option<String>, Option<u64>)> {
    let clean = package_uuid.trim();
    if clean.is_empty() || !clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(PomeloError::Verify("无效的 Azul package_uuid".into()));
    }
    let url = format!("https://api.azul.com/metadata/v1/zulu/packages/{clean}");
    let http = client()?;
    let val: serde_json::Value = http.get(&url).send().await?.error_for_status()?.json().await?;
    let sha256 = val
        .get("sha256_hash")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let size = val.get("size").and_then(|v| v.as_u64());
    Ok((sha256, size))
}

pub fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<bool> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual = hex::encode(hasher.finalize());
    Ok(actual.eq_ignore_ascii_case(expected_hex.trim()))
}

/// 安全解压 Zulu ZIP 归档到 `target_dir`（自动剥离唯一顶层目录，拒绝路径穿越）。
pub fn extract_zulu_zip(zip_path: &Path, target_dir: &Path) -> Result<PathBuf> {
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| PomeloError::Verify(format!("无法打开 Zulu 压缩包：{e}")))?;

    let mut top_dirs: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut valid_entries: Vec<(usize, String)> = Vec::new();
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| PomeloError::Verify(e.to_string()))?;
        let raw = entry.name().replace('\\', "/");
        let trimmed = raw.trim_start_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        let _ = safe_rel(trimmed)?;
        let rel = trimmed.to_string();
        let first = rel.split('/').next().unwrap_or("").to_string();
        if !first.is_empty() {
            top_dirs.insert(first);
        }
        if !raw.ends_with('/') {
            valid_entries.push((i, rel));
        }
    }
    if valid_entries.is_empty() {
        return Err(PomeloError::Verify("Zulu 压缩包内容为空".into()));
    }
    let strip_prefix = if top_dirs.len() == 1 {
        top_dirs.into_iter().next().map(|d| format!("{d}/"))
    } else {
        None
    };

    if target_dir.exists() {
        std::fs::remove_dir_all(target_dir)?;
    }
    std::fs::create_dir_all(target_dir)?;

    for (idx, rel) in valid_entries {
        let mut entry = archive.by_index(idx).map_err(|e| PomeloError::Verify(e.to_string()))?;
        let final_rel = match &strip_prefix {
            Some(prefix) => rel.strip_prefix(prefix.as_str()).unwrap_or(&rel),
            None => &rel,
        };
        if final_rel.is_empty() {
            continue;
        }
        let dest = target_dir.join(final_rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::fs::File::create(&dest)?;
        std::io::copy(&mut entry, &mut out)?;
        #[cfg(unix)]
        apply_unix_zip_mode(&dest, final_rel, entry.unix_mode());
    }

    find_java(target_dir)
        .ok_or_else(|| PomeloError::NotFound("Zulu 解压完成，但未找到 java 可执行文件".into()))
}

pub fn uninstall_zulu(root: &Path, major: u32, package_type: &str) -> Result<()> {
    let dir = zulu_install_dir(root, major, package_type);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    Ok(())
}

#[cfg(unix)]
fn apply_unix_zip_mode(dest: &Path, rel: &str, unix_mode: Option<u32>) {
    use std::os::unix::fs::PermissionsExt;
    let is_exec = rel.contains("/bin/")
        || rel.starts_with("bin/")
        || rel.ends_with("/jspawnhelper");
    let mode = match unix_mode.map(|m| m & 0o777) {
        Some(m) if m != 0 => if is_exec { m | 0o755 } else { m },
        _ if is_exec => 0o755,
        _ => return,
    };
    let _ = std::fs::set_permissions(dest, std::fs::Permissions::from_mode(mode));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_major_to_mojang_component() {
        assert_eq!(component_for(8), "jre-legacy");
        assert_eq!(component_for(17), "java-runtime-gamma");
        assert_eq!(component_for(21), "java-runtime-delta");
        assert_eq!(component_for(25), "java-runtime-epsilon");
    }

    #[test]
    fn rejects_runtime_path_escape() {
        assert!(safe_rel("../java.exe").is_err());
        assert!(safe_rel("bin/java.exe").is_ok());
    }

    #[test]
    fn parses_zulu_packages_and_skips_crac() {
        let raw = r#"[
            {"package_uuid":"crac-21","name":"zulu21.54.203-ca-crac-jdk21.0.13.1.1-win_x64.zip","download_url":"https://cdn.azul.com/crac.zip","java_version":[21,0,13],"distro_version":[21,54,203]},
            {"package_uuid":"ok-21","name":"zulu21.54.201-ca-jdk21.0.13.1-win_x64.zip","download_url":"https://cdn.azul.com/ok21.zip","java_version":[21,0,13,1],"distro_version":[21,54,201]},
            {"package_uuid":"ok-17","name":"zulu17.70.201-ca-jdk17.0.21.1-win_x64.zip","download_url":"https://cdn.azul.com/ok17.zip","java_version":[17,0,21,1],"distro_version":[17,70,201]},
            {"package_uuid":"ok-8","name":"zulu8.98.0.201-ca-jdk8.0.514-win_x64.zip","download_url":"https://cdn.azul.com/ok8.zip","java_version":[8,0,514],"distro_version":[8,98,0]}
        ]"#;
        let parsed = parse_zulu_packages(raw, "jdk").unwrap();
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].major, 21);
        assert_eq!(parsed[0].package_uuid, "ok-21");
        assert_eq!(parsed[1].major, 17);
        assert_eq!(parsed[2].major, 8);
    }

    #[test]
    fn extracts_zulu_zip_and_strips_top_dir() {
        use std::io::Write;
        let root = std::env::temp_dir().join(format!("pomelo-zulu-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let zip_path = root.join("zulu.zip");
        {
            let f = std::fs::File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            let exe = if cfg!(windows) { "zulu21-win/bin/javaw.exe" } else { "zulu21-lin/bin/java" };
            zw.start_file(exe, opts).unwrap();
            zw.write_all(b"dummy-java").unwrap();
            zw.finish().unwrap();
        }
        let target = zulu_install_dir(&root, 21, "jdk");
        let bin = extract_zulu_zip(&zip_path, &target).unwrap();
        assert!(bin.is_file());
        assert!(bin.starts_with(&target));
        assert!(target.join("bin").is_dir());
        uninstall_zulu(&root, 21, "jdk").unwrap();
        assert!(!target.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
