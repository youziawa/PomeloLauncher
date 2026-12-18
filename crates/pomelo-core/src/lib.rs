//! PomeloLauncher 核心库
//!
//! 覆盖：版本清单/版本 JSON 解析与合并（inheritsFrom）、规则求值、
//! 实例存储（接轨 HMCL/SJMCL 标准版本隔离）、多游戏目录、Java 扫描与自动下载、
//! 账户（离线/微软 OAuth/外置 Yggdrasil）、Modrinth/CurseForge 搜索与整合包导入导出、
//! TOML 崩溃规则诊断与脱敏求助包、全局配置与双语译名。

pub mod auth;
pub mod config;
pub mod diagnostics;
pub mod error;
pub mod instance;
pub mod minecraft;
pub mod progress;
pub mod resources;
pub mod runtime;
pub mod services;
pub mod updater;

// Re-export domain submodules at crate root for ergonomic access
pub use auth::yggdrasil;
pub use diagnostics::crash;
pub use instance::{content, export, folders};
pub use minecraft::{fabric, launch, loader as loaders, version as meta};
pub use resources::{curseforge, mod_i18n as i18n_mods, modrinth, mrpack, packs};
pub use runtime::java;

use std::sync::{OnceLock, RwLock};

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

fn net_lock() -> &'static RwLock<NetConfig> {
    static NET: OnceLock<RwLock<NetConfig>> = OnceLock::new();
    NET.get_or_init(|| RwLock::new(NetConfig::default()))
}

struct CachedHttpClient {
    proxy_mode: String,
    proxy_url: String,
    client: reqwest::Client,
}

fn api_client_lock() -> &'static RwLock<Option<CachedHttpClient>> {
    static CLIENT: OnceLock<RwLock<Option<CachedHttpClient>>> = OnceLock::new();
    CLIENT.get_or_init(|| RwLock::new(None))
}

fn download_client_lock() -> &'static RwLock<Option<CachedHttpClient>> {
    static CLIENT: OnceLock<RwLock<Option<CachedHttpClient>>> = OnceLock::new();
    CLIENT.get_or_init(|| RwLock::new(None))
}

pub fn set_direct(direct: bool) {
    set_net_config(if direct { "direct" } else { "system" }, "", None);
}

pub fn set_prefer_mirror(prefer: bool) {
    if let Ok(mut g) = net_lock().write() {
        g.prefer_mirror = prefer;
    }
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
    let next_url = proxy_url.trim().to_string();
    let mut proxy_changed = false;
    if let Ok(mut g) = net_lock().write() {
        proxy_changed = g.proxy_mode != mode || g.proxy_url != next_url;
        g.proxy_mode = mode;
        g.proxy_url = next_url;
        g.mirror_base = mirror;
    }
    if proxy_changed {
        if let Ok(mut slot) = api_client_lock().write() {
            *slot = None;
        }
        if let Ok(mut slot) = download_client_lock().write() {
            *slot = None;
        }
    }
}

pub fn net_config() -> NetConfig {
    net_lock().read().map(|g| g.clone()).unwrap_or_default()
}

pub fn mirror_base() -> String {
    net_config()
        .mirror_base
        .unwrap_or_else(|| "https://bmclapi2.bangbang93.com".to_string())
}

pub fn http_client(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    let cfg = net_config();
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

fn build_shared_client(
    lock: &'static RwLock<Option<CachedHttpClient>>,
    timeout_secs: u64,
) -> Result<reqwest::Client> {
    let cfg = net_config();
    if let Ok(guard) = lock.read() {
        if let Some(c) = guard.as_ref() {
            if c.proxy_mode == cfg.proxy_mode && c.proxy_url == cfg.proxy_url {
                return Ok(c.client.clone());
            }
        }
    }
    let client = http_client(
        reqwest::Client::builder()
            .user_agent(format!(
                "PomeloLauncher/{} (+https://github.com/youziawa/PomeloLauncher)",
                env!("CARGO_PKG_VERSION")
            ))
            .pool_max_idle_per_host(16)
            .pool_idle_timeout(std::time::Duration::from_secs(60))
            .tcp_nodelay(true)
            .connect_timeout(std::time::Duration::from_secs(8))
            .timeout(std::time::Duration::from_secs(timeout_secs)),
    )
    .build()
    .map_err(PomeloError::Http)?;
    if let Ok(mut guard) = lock.write() {
        *guard = Some(CachedHttpClient {
            proxy_mode: cfg.proxy_mode,
            proxy_url: cfg.proxy_url,
            client: client.clone(),
        });
    }
    Ok(client)
}

/// 获取按代理配置自动复用的全局共享 API HTTP 客户端（HTTP/2 + 连接池 + 8s 连接超时）。
pub fn shared_http_client() -> Result<reqwest::Client> {
    build_shared_client(api_client_lock(), 25)
}

/// 获取按代理配置自动复用的长超时共享下载客户端（用于运行时等大文件单流拉取）。
pub fn shared_download_client() -> Result<reqwest::Client> {
    build_shared_client(download_client_lock(), 180)
}

pub use error::{PomeloError, Result};

#[cfg(test)]
mod net_tests {
    use super::*;

    #[test]
    fn shared_http_client_reuses_and_rebuilds_on_proxy_change() {
        set_net_config("system", "", None);
        let c1 = shared_http_client().unwrap();
        let c2 = shared_http_client().unwrap();
        assert!(api_client_lock().read().unwrap().is_some());
        drop((c1, c2));

        set_net_config("direct", "", None);
        assert!(api_client_lock().read().unwrap().is_none());
        let _c3 = shared_http_client().unwrap();
        assert_eq!(
            api_client_lock().read().unwrap().as_ref().unwrap().proxy_mode,
            "direct"
        );
        set_net_config("system", "", None);
    }
}
