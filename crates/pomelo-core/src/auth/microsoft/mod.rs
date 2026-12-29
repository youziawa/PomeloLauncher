//! 账户：离线账户、Microsoft/Xbox OAuth、皮肤与披风管理、纹理缓存、网络诊断与持久化。

pub mod diagnose;
pub mod oauth;
pub mod skin;
pub mod texture_cache;
pub mod xbox;

#[cfg(test)]
mod tests;

pub use diagnose::{classify_auth_error, diagnose_msa_network, MsaNetworkDiagnosis, MsaProbeItem};
pub use oauth::{
    finish_browser_login, finish_msa_code, msa_authorize_url, msa_callback_url,
    msa_code_from_redirect, refresh_msa_token, start_browser_login, wait_browser_code,
    BrowserSession, PendingBrowserLogin,
};
pub use skin::{
    fetch_full_profile, reset_mc_skin, set_mc_cape, upload_mc_skin, validate_skin_png,
    McFullProfile, McProfileCape, McProfileSkin,
};
pub use texture_cache::{fetch_png_data_url_cached, fetch_png_data_urls_concurrent};
pub use xbox::{
    login_minecraft, login_minecraft_with_token, poll_device, poll_token, start_device_code,
    DeviceCode, DevicePoll, McProfile, MsToken,
};

use crate::error::Result;
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub(crate) fn http() -> Result<reqwest::Client> {
    crate::shared_http_client()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineAccount {
    pub name: String,
    pub uuid: String,
    pub access_token: String,
}

impl OfflineAccount {
    pub fn new(name: &str) -> Self {
        OfflineAccount {
            name: name.to_string(),
            uuid: offline_uuid(name),
            access_token: "0".repeat(32),
        }
    }
}

/// 离线 UUID：MD5("OfflinePlayer:<name>")，设置 v3 版本位与 RFC4122 变体位。
pub fn offline_uuid(name: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(format!("OfflinePlayer:{}", name).as_bytes());
    let mut bytes = hasher.finalize();
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let h = hex::encode(bytes);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredAccount {
    pub name: String,
    pub uuid: String,
    pub kind: String,
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// 离线账户皮肤：steve / alex。旧存档没有该字段时按 steve 显示。
    #[serde(default)]
    pub skin: Option<String>,
    /// 外置登录的 Yggdrasil API 根。只存地址和令牌，不存密码。
    #[serde(default)]
    pub yggdrasil: Option<String>,
    /// 外置登录（Yggdrasil）绑定的 clientToken，用于 `/authserver/validate` 与 `/authserver/refresh`。
    #[serde(default)]
    pub client_token: Option<String>,
}

/// 判断账号列表中是否存在至少一个已完成验证的微软正版账号（用于 EULA 门禁判定）。
pub fn has_verified_msa_account(accounts: &[StoredAccount]) -> bool {
    accounts
        .iter()
        .any(|a| a.kind == "microsoft" && !a.uuid.trim().is_empty())
}

pub fn load_accounts(root: &Path) -> Result<Vec<StoredAccount>> {
    let path = root.join("accounts.json");
    if !path.exists() {
        return Ok(Vec::new());
    }
    Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
}

pub fn save_accounts(root: &Path, accounts: &[StoredAccount]) -> Result<()> {
    std::fs::create_dir_all(root)?;
    std::fs::write(root.join("accounts.json"), serde_json::to_vec_pretty(accounts)?)?;
    Ok(())
}
