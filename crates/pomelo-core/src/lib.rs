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
pub mod resources;
pub mod runtime;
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
}

impl Default for NetConfig {
    fn default() -> Self {
        Self {
            proxy_mode: "system".into(),
            proxy_url: String::new(),
            mirror_base: None,
        }
    }
}

fn net_lock() -> &'static RwLock<NetConfig> {
    static NET: OnceLock<RwLock<NetConfig>> = OnceLock::new();
    NET.get_or_init(|| RwLock::new(NetConfig::default()))
}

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

pub use error::{PomeloError, Result};
