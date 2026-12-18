//! 皮肤与披风 PNG 纹理的内存 + 磁盘两级缓存与并发拉取。

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

pub(crate) fn texture_cache_key(url: &str) -> String {
    use sha1::Digest as _;
    let mut hasher = sha1::Sha1::new();
    hasher.update(url.as_bytes());
    hex::encode(hasher.finalize())
}

fn encode_png_data_url(bytes: &[u8]) -> String {
    use base64::Engine as _;
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

fn texture_mem_cache() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 获取皮肤/披风 PNG Data URL：内存缓存 → 磁盘 `cache/textures/<sha1>.png` → 共享 HTTP 客户端拉取（10s 超时）。
pub async fn fetch_png_data_url_cached(data_root: &Path, url: &str) -> Option<String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return None;
    }
    let key = texture_cache_key(url);
    if let Ok(guard) = texture_mem_cache().lock() {
        if let Some(hit) = guard.get(&key) {
            return Some(hit.clone());
        }
    }
    let disk_path = data_root.join("cache").join("textures").join(format!("{key}.png"));
    if let Ok(bytes) = std::fs::read(&disk_path) {
        if !bytes.is_empty() {
            let data_url = encode_png_data_url(&bytes);
            if let Ok(mut guard) = texture_mem_cache().lock() {
                if guard.len() >= 128 {
                    guard.clear();
                }
                guard.insert(key, data_url.clone());
            }
            return Some(data_url);
        }
    }
    let client = crate::shared_http_client().ok()?;
    let bytes = client
        .get(url)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .bytes()
        .await
        .ok()?;
    if bytes.is_empty() {
        return None;
    }
    if let Some(parent) = disk_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&disk_path, &bytes);
    let data_url = encode_png_data_url(&bytes);
    if let Ok(mut guard) = texture_mem_cache().lock() {
        if guard.len() >= 128 {
            guard.clear();
        }
        guard.insert(key, data_url.clone());
    }
    Some(data_url)
}

/// 并发批量拉取皮肤与披风纹理（复用 HTTP/2 连接池与两级缓存）。
pub async fn fetch_png_data_urls_concurrent(data_root: &Path, urls: &[String]) -> Vec<Option<String>> {
    let tasks = urls.iter().map(|u| fetch_png_data_url_cached(data_root, u));
    futures::future::join_all(tasks).await
}
