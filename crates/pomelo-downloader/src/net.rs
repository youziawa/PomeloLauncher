//! 代理配置与按代理复用的共享 HTTP 连接池。

use crate::{BMCLAPI, CONNECT_TIMEOUT_SECS, LARGE_CHUNK_READ_TIMEOUT_SECS};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

#[derive(Debug, Clone, Default)]
struct NetConfig {
    proxy_mode: String,
    proxy_url: String,
    mirror_base: Option<String>,
}

fn net_lock() -> &'static RwLock<NetConfig> {
    static NET: OnceLock<RwLock<NetConfig>> = OnceLock::new();
    NET.get_or_init(|| {
        RwLock::new(NetConfig {
            proxy_mode: "system".into(),
            proxy_url: String::new(),
            mirror_base: None,
        })
    })
}

/// `direct` 为真时不走系统代理。
pub fn set_direct(direct: bool) {
    set_net_config(if direct { "direct" } else { "system" }, "", None);
}

pub fn set_net_config(proxy_mode: &str, proxy_url: &str, custom_mirror: Option<&str>) {
    let mode = match proxy_mode.trim().to_ascii_lowercase().as_str() {
        "direct" => "direct".to_string(),
        "manual" => "manual".to_string(),
        _ => "system".to_string(),
    };
    let mirror = custom_mirror
        .map(str::trim)
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .map(|u| u.trim_end_matches('/').to_string());
    if let Ok(mut g) = net_lock().write() {
        g.proxy_mode = mode;
        g.proxy_url = proxy_url.trim().to_string();
        g.mirror_base = mirror;
    }
}

pub fn mirror_base() -> String {
    net_lock()
        .read()
        .ok()
        .and_then(|g| g.mirror_base.clone())
        .unwrap_or_else(|| BMCLAPI.to_string())
}

pub fn configure_client(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    let cfg = net_lock().read().map(|g| g.clone()).unwrap_or_default();
    match cfg.proxy_mode.as_str() {
        "direct" => builder.no_proxy(),
        "manual" if !cfg.proxy_url.is_empty() => match reqwest::Proxy::all(&cfg.proxy_url) {
            Ok(proxy) => builder.proxy(proxy),
            Err(_) => builder,
        },
        _ => builder,
    }
}

struct CachedClient {
    proxy_mode: String,
    proxy_url: String,
    client: reqwest::Client,
}

fn shared_client_lock() -> &'static RwLock<Option<CachedClient>> {
    static CLIENT: OnceLock<RwLock<Option<CachedClient>>> = OnceLock::new();
    CLIENT.get_or_init(|| RwLock::new(None))
}

/// 获取按代理配置复用的共享 HTTP 客户端（保持 TCP/TLS 连接池与 HTTP/2 自适应窗口）。
pub(crate) fn shared_http_client() -> reqwest::Client {
    let cfg = net_lock().read().map(|g| g.clone()).unwrap_or_default();
    if let Ok(guard) = shared_client_lock().read() {
        if let Some(c) = guard.as_ref() {
            if c.proxy_mode == cfg.proxy_mode && c.proxy_url == cfg.proxy_url {
                return c.client.clone();
            }
        }
    }
    let client = configure_client(
        reqwest::Client::builder()
            .user_agent("PomeloLauncher/0.1")
            .pool_max_idle_per_host(64)
            .pool_idle_timeout(Duration::from_secs(60))
            .tcp_nodelay(true)
            .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS))
            .read_timeout(Duration::from_secs(LARGE_CHUNK_READ_TIMEOUT_SECS)),
    )
    .build()
    .expect("http client");
    if let Ok(mut guard) = shared_client_lock().write() {
        *guard = Some(CachedClient {
            proxy_mode: cfg.proxy_mode,
            proxy_url: cfg.proxy_url,
            client: client.clone(),
        });
    }
    client
}
