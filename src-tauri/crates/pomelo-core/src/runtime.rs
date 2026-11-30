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
    }
    Ok(())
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
}
