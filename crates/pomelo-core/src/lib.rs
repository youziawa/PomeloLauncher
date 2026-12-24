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
pub use resources::{curseforge, mod_i18n as i18n_mods, modrinth, mrpack, news, packs};
pub use runtime::java;

// 单一来源网络配置与连接池（直接复用 pomelo-downloader::net，消除双 OnceLock 双写）
pub use pomelo_downloader::{
    mirror_base, net_config, set_direct, set_net_config, set_prefer_mirror, NetConfig,
};

pub fn http_client(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    pomelo_downloader::configure_client(builder)
}

/// 获取按代理配置自动复用的全局共享 API HTTP 客户端（HTTP/2 + 连接池 + 8s 连接超时）。
pub fn shared_http_client() -> Result<reqwest::Client> {
    pomelo_downloader::shared_api_client().map_err(PomeloError::Http)
}

/// 获取按代理配置自动复用的长超时共享下载客户端（用于运行时等大文件单流拉取）。
pub fn shared_download_client() -> Result<reqwest::Client> {
    pomelo_downloader::shared_download_client().map_err(PomeloError::Http)
}

pub use error::{PomeloError, Result};

#[cfg(test)]
mod net_tests {
    use super::*;

    #[test]
    fn shared_http_client_reuses_single_source_with_downloader() {
        set_net_config("direct", "", Some("https://mirror.example.com/"));
        assert_eq!(net_config(), pomelo_downloader::net_config());
        assert_eq!(mirror_base(), "https://mirror.example.com");
        let _c1 = shared_http_client().unwrap();
        let _c2 = shared_download_client().unwrap();

        set_net_config("system", "", None);
        assert_eq!(net_config().proxy_mode, "system");
        assert_eq!(pomelo_downloader::net_config().proxy_mode, "system");
    }
}
