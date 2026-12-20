//! 单一来源的全局网络配置与按代理复用的共享 HTTP 连接池。
//!
//! 同时为 `pomelo-downloader` 与 `pomelo-core` 提供：
//! - 唯一 `NetStore`（全局仅 1 个 `OnceLock`），统一托管 `NetConfig` 与三类共享 `reqwest::Client`：
//!   1. `shared_http_client()`：高并发下载专用客户端；
//!   2. `shared_api_client()`：API / 元数据请求客户端（25s 超时）；
//!   3. `shared_download_client()`：长超时单流下载客户端（180s 超时）。

use crate::{BMCLAPI, CONNECT_TIMEOUT_SECS, LARGE_CHUNK_READ_TIMEOUT_SECS};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetConfig {
    pub proxy_mode: String,
    pub proxy_url: String,
    pub mirror_base: Option<String>,
    pub prefer_mirror: bool,
}

impl Default for NetConfig {
    fn default() -> Self {
        Self {
            proxy_mode: "system".into(),
            proxy_url: String::new(),
            mirror_base: None,
            prefer_mirror: true,
        }
    }
}

struct CachedClient {
    proxy_mode: String,
    proxy_url: String,
    client: reqwest::Client,
}

struct NetStore {
    config: RwLock<NetConfig>,
    downloader: RwLock<Option<CachedClient>>,
    api: RwLock<Option<CachedClient>>,
    long_download: RwLock<Option<CachedClient>>,
}

impl NetStore {
    fn new() -> Self {
        Self {
            config: RwLock::new(NetConfig::default()),
            downloader: RwLock::new(None),
            api: RwLock::new(None),
            long_download: RwLock::new(None),
        }
    }

    fn set_prefer_mirror(&self, prefer: bool) {
        if let Ok(mut g) = self.config.write() {
            g.prefer_mirror = prefer;
        }
    }

    fn set_net_config(&self, proxy_mode: &str, proxy_url: &str, custom_mirror: Option<&str>) {
        let mode = match proxy_mode.trim().to_ascii_lowercase().as_str() {
            "direct" => "direct".to_string(),
            "manual" => "manual".to_string(),
            _ => "system".to_string(),
        };
        let mirror = custom_mirror
            .map(str::trim)
            .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
            .map(|u| u.trim_end_matches('/').to_string());
        let next_url = proxy_url.trim().to_string();
        let mut proxy_changed = false;
        if let Ok(mut g) = self.config.write() {
            proxy_changed = g.proxy_mode != mode || g.proxy_url != next_url;
            g.proxy_mode = mode;
            g.proxy_url = next_url;
            g.mirror_base = mirror;
        }
        if proxy_changed {
            for lock in [&self.downloader, &self.api, &self.long_download] {
                if let Ok(mut slot) = lock.write() {
                    *slot = None;
                }
            }
        }
    }

    fn config(&self) -> NetConfig {
        self.config.read().map(|g| g.clone()).unwrap_or_default()
    }

    fn configure_client(&self, builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
        let cfg = self.config();
        match cfg.proxy_mode.as_str() {
            "direct" => builder.no_proxy(),
            "manual" if !cfg.proxy_url.is_empty() => match reqwest::Proxy::all(&cfg.proxy_url) {
                Ok(proxy) => builder.proxy(proxy),
                Err(e) => {
                    tracing::warn!("手动代理地址无效 ({})：{e}", cfg.proxy_url);
                    builder
                }
            },
            _ => builder,
        }
    }

    fn get_or_build<F>(
        &self,
        lock: &RwLock<Option<CachedClient>>,
        build_fn: F,
    ) -> Result<reqwest::Client, reqwest::Error>
    where
        F: FnOnce() -> reqwest::ClientBuilder,
    {
        let cfg = self.config();
        if let Ok(guard) = lock.read() {
            if let Some(c) = guard.as_ref() {
                if c.proxy_mode == cfg.proxy_mode && c.proxy_url == cfg.proxy_url {
                    return Ok(c.client.clone());
                }
            }
        }
        let client = self.configure_client(build_fn()).build()?;
        if let Ok(mut guard) = lock.write() {
            *guard = Some(CachedClient {
                proxy_mode: cfg.proxy_mode,
                proxy_url: cfg.proxy_url,
                client: client.clone(),
            });
        }
        Ok(client)
    }

    fn downloader_client(&self) -> reqwest::Client {
        self.get_or_build(&self.downloader, || {
            // 下载专用客户端使用 HTTP/1.1：避免高并发文件/分片在 Cloudflare/S3 等国际 CDN 上
            // 被 HTTP/2 复用到同一条 TCP 连接，从而突破单连接拥塞窗口导致的 2~3MB/s 限速。
            reqwest::Client::builder()
                .user_agent("PomeloLauncher/0.1")
                .http1_only()
                .pool_max_idle_per_host(64)
                .pool_idle_timeout(Duration::from_secs(60))
                .tcp_nodelay(true)
                .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS))
                .read_timeout(Duration::from_secs(LARGE_CHUNK_READ_TIMEOUT_SECS))
        })
        .expect("http client")
    }

    fn api_client(&self) -> Result<reqwest::Client, reqwest::Error> {
        self.get_or_build(&self.api, || {
            // 使用 HTTP/1.1 连接池，规避系统代理（如 Clash）经 Cloudflare 访问 Modrinth API 时
            // 偶发 HTTP/2 流重置导致的 `error decoding response body`。
            reqwest::Client::builder()
                .user_agent(core_user_agent())
                .http1_only()
                .pool_max_idle_per_host(16)
                .pool_idle_timeout(Duration::from_secs(60))
                .tcp_nodelay(true)
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(25))
        })
    }

    fn long_download_client(&self) -> Result<reqwest::Client, reqwest::Error> {
        self.get_or_build(&self.long_download, || {
            reqwest::Client::builder()
                .user_agent(core_user_agent())
                .pool_max_idle_per_host(16)
                .pool_idle_timeout(Duration::from_secs(60))
                .tcp_nodelay(true)
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(180))
        })
    }
}

fn store() -> &'static NetStore {
    static STORE: OnceLock<NetStore> = OnceLock::new();
    STORE.get_or_init(NetStore::new)
}

fn core_user_agent() -> String {
    format!(
        "PomeloLauncher/{} (+https://github.com/youziawa/PomeloLauncher)",
        env!("CARGO_PKG_VERSION")
    )
}

/// `direct` 为真时不走系统代理。
pub fn set_direct(direct: bool) {
    set_net_config(if direct { "direct" } else { "system" }, "", None);
}

pub fn set_prefer_mirror(prefer: bool) {
    store().set_prefer_mirror(prefer);
}

pub fn set_net_config(proxy_mode: &str, proxy_url: &str, custom_mirror: Option<&str>) {
    store().set_net_config(proxy_mode, proxy_url, custom_mirror);
}

pub fn net_config() -> NetConfig {
    store().config()
}

pub fn mirror_base() -> String {
    net_config()
        .mirror_base
        .unwrap_or_else(|| BMCLAPI.to_string())
}

pub fn configure_client(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    store().configure_client(builder)
}

/// 获取按代理配置复用的高并发下载共享 HTTP 客户端（保持 TCP/TLS 连接池与 HTTP/2 自适应窗口）。
pub(crate) fn shared_http_client() -> reqwest::Client {
    store().downloader_client()
}

/// 获取按代理配置自动复用的全局共享 API HTTP 客户端（HTTP/2 + 连接池 + 8s 连接超时 + 25s 总超时）。
pub fn shared_api_client() -> Result<reqwest::Client, reqwest::Error> {
    store().api_client()
}

/// 获取按代理配置自动复用的长超时共享下载客户端（180s 总超时，用于运行时等大文件单流拉取）。
pub fn shared_download_client() -> Result<reqwest::Client, reqwest::Error> {
    store().long_download_client()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_change_invalidates_all_cached_clients_atomically() {
        let s = NetStore::new();
        s.set_net_config("system", "", None);
        let _d = s.downloader_client();
        let _a = s.api_client().unwrap();
        let _l = s.long_download_client().unwrap();
        assert!(s.downloader.read().unwrap().is_some());
        assert!(s.api.read().unwrap().is_some());
        assert!(s.long_download.read().unwrap().is_some());

        s.set_net_config("direct", "", None);
        assert!(s.downloader.read().unwrap().is_none());
        assert!(s.api.read().unwrap().is_none());
        assert!(s.long_download.read().unwrap().is_none());

        let _a2 = s.api_client().unwrap();
        assert_eq!(s.api.read().unwrap().as_ref().unwrap().proxy_mode, "direct");
    }
}
