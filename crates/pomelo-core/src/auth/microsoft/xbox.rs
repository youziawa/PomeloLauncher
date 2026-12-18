//! Microsoft 设备码登录与 Xbox Live → XSTS → Minecraft 令牌交换链路。

use super::http;
use crate::error::{PomeloError, Result};
use serde::{Deserialize, Serialize};

pub(crate) const TOKEN_ENDPOINT: &str =
    "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
pub(crate) const SCOPE: &str = "XboxLive.signin offline_access";
const DEVICE_CODE_ENDPOINT: &str =
    "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MsToken {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct XboxToken {
    #[serde(rename = "Token")]
    token: String,
    #[serde(rename = "DisplayClaims")]
    display_claims: DisplayClaims,
}

#[derive(Debug, Clone, Deserialize)]
struct DisplayClaims {
    xui: Vec<Xui>,
}

#[derive(Debug, Clone, Deserialize)]
struct Xui {
    uhs: String,
}

#[derive(Debug, Clone, Deserialize)]
struct McLogin {
    access_token: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct McProfile {
    pub id: String,
    pub name: String,
}

/// 发起设备码流程
pub async fn start_device_code(client_id: &str) -> Result<DeviceCode> {
    let resp = http()?
        .post(DEVICE_CODE_ENDPOINT)
        .form(&[("client_id", client_id), ("scope", SCOPE)])
        .send()
        .await?
        .error_for_status()?;
    Ok(resp.json::<DeviceCode>().await?)
}

/// 轮询授权结果（调用方按 interval 秒循环），返回 Microsoft 访问令牌
pub async fn poll_token(client_id: &str, device_code: &str) -> Result<MsToken> {
    let resp = http()?
        .post(TOKEN_ENDPOINT)
        .form(&[
            ("client_id", client_id),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", device_code),
        ])
        .send()
        .await?;
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(PomeloError::Auth(format!("授权未完成或失败：{}", body)));
    }
    Ok(resp.json::<MsToken>().await?)
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DevicePoll {
    Pending,
    SlowDown,
    Expired,
    Declined,
    Success {
        name: String,
        uuid: String,
        access_token: String,
        refresh_token: Option<String>,
    },
    Error { message: String },
}

pub async fn poll_device(client_id: &str, device_code: &str) -> DevicePoll {
    let resp = match http() {
        Ok(c) => c,
        Err(e) => return DevicePoll::Error { message: e.to_string() },
    };
    let resp = match resp
        .post(TOKEN_ENDPOINT)
        .form(&[
            ("client_id", client_id),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", device_code),
        ])
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return DevicePoll::Error { message: e.to_string() },
    };
    if resp.status().is_success() {
        let ms: MsToken = match resp.json().await {
            Ok(t) => t,
            Err(e) => return DevicePoll::Error { message: e.to_string() },
        };
        return match login_minecraft_with_token(&ms.access_token).await {
            Ok((profile, token)) => DevicePoll::Success {
                name: profile.name,
                uuid: profile.id,
                access_token: token,
                refresh_token: ms.refresh_token,
            },
            Err(e) => DevicePoll::Error { message: e.to_string() },
        };
    }
    let body = resp.text().await.unwrap_or_default();
    let err: String = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(String::from))
        .unwrap_or_default();
    match err.as_str() {
        "authorization_pending" => DevicePoll::Pending,
        "slow_down" => DevicePoll::SlowDown,
        "expired_token" => DevicePoll::Expired,
        "authorization_declined" => DevicePoll::Declined,
        _ => DevicePoll::Error {
            message: if err.is_empty() { body } else { err },
        },
    }
}

/// 用已有 Microsoft 访问令牌走 XBL→XSTS→MC 链路。
pub async fn login_minecraft_with_token(ms_access_token: &str) -> Result<(McProfile, String)> {
    login_minecraft_rps(ms_access_token, true).await
}

pub(crate) async fn login_minecraft_rps(
    ms_access_token: &str,
    d_prefix: bool,
) -> Result<(McProfile, String)> {
    let ticket = if d_prefix {
        format!("d={ms_access_token}")
    } else {
        ms_access_token.to_string()
    };
    let client = http()?;
    let xbl: XboxToken = client
        .post("https://user.auth.xboxlive.com/user/authenticate")
        .json(&serde_json::json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": ticket
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let xsts_resp = client
        .post("https://xsts.auth.xboxlive.com/xsts/authorize")
        .json(&serde_json::json!({
            "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl.token] },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        }))
        .send()
        .await?;
    if !xsts_resp.status().is_success() {
        let body = xsts_resp.text().await.unwrap_or_default();
        let xerr = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| v.get("XErr").and_then(|x| x.as_u64()));
        return Err(PomeloError::Auth(match xerr {
            Some(2148916233) => "该 Microsoft 账户尚未创建 Xbox 档案。请先登录 xbox.com 创建 Xbox 玩家代号后重试。".into(),
            Some(2148916235) => "当前账户所在国家/地区暂不支持 Xbox Live 服务。".into(),
            Some(2148916236) | Some(2148916237) => "该账户需要完成成人验证后才能登录 Xbox Live。".into(),
            Some(2148916238) => "该账户属于未成年人账户，需要家长在 Microsoft 家庭组中将其添加并允许游戏权限。".into(),
            _ => format!("Xbox XSTS 授权失败：{body}"),
        }));
    }
    let xsts: XboxToken = xsts_resp.json().await?;
    let uhs = xbl.display_claims.xui.first().map(|x| x.uhs.clone()).unwrap_or_default();
    let mc: McLogin = client
        .post("https://api.minecraftservices.com/authentication/login_with_xbox")
        .json(&serde_json::json!({ "identityToken": format!("XBL3.0 x={};{}", uhs, xsts.token) }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let prof_resp = client
        .get("https://api.minecraftservices.com/minecraft/profile")
        .bearer_auth(&mc.access_token)
        .send()
        .await?;
    if prof_resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(PomeloError::Auth(
            "该微软账户尚未购买 Minecraft Java 版，或还未在 minecraft.net / 官方启动器设置过游戏昵称。".into(),
        ));
    }
    let profile: McProfile = prof_resp.error_for_status()?.json().await?;
    Ok((profile, mc.access_token))
}

/// 完整链路：MS 令牌 → Xbox Live → XSTS → Minecraft 令牌 → 档案
pub async fn login_minecraft(client_id: &str, device_code: &str) -> Result<(McProfile, String)> {
    let ms = poll_token(client_id, device_code).await?;
    login_minecraft_with_token(&ms.access_token).await
}
