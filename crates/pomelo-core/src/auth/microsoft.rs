//! 账户：离线账户，以及 Microsoft 浏览器登录（授权码 + PKCE + 本机回跳）。

use crate::error::{PomeloError, Result};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use std::path::Path;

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

/* ---------------- Microsoft 设备码登录（实验性） ---------------- */

const DEVICE_CODE_ENDPOINT: &str =
    "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const TOKEN_ENDPOINT: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const SCOPE: &str = "XboxLive.signin offline_access";

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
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

fn http() -> Result<reqwest::Client> {
    crate::shared_http_client()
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

/// 设备码轮询结果（供 UI 逐步展示）
#[derive(Debug, Clone, serde::Serialize)]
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

/// 单次轮询：把 OAuth 错误码翻译为 UI 状态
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
        _ => DevicePoll::Error { message: if err.is_empty() { body } else { err } },
    }
}

/// 用已有 Microsoft 访问令牌走 XBL→XSTS→MC 链路。
/// `d_prefix`：Azure v2 令牌需要 `d=` 前缀；官方启动器的 MBI_SSL 令牌直接作为 RpsTicket。
pub async fn login_minecraft_with_token(ms_access_token: &str) -> Result<(McProfile, String)> {
    login_minecraft_rps(ms_access_token, true).await
}

async fn login_minecraft_rps(ms_access_token: &str, d_prefix: bool) -> Result<(McProfile, String)> {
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

/* ---------------- 浏览器登录：授权码 + PKCE + localhost 回跳 ---------------- */

const AUTH_ENDPOINT: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";

/// 微软公开的 Minecraft 登录应用。用户不需要自己注册 Azure 应用，也不需要输入任何代码。
const MSA_CLIENT_ID: &str = "00000000402b5328";
const MSA_REDIRECT: &str = "https://login.live.com/oauth20_desktop.srf";
const MSA_SCOPE: &str = "service::user.auth.xboxlive.com::MBI_SSL";
const MSA_AUTHORIZE: &str = "https://login.live.com/oauth20_authorize.srf";
const MSA_TOKEN: &str = "https://login.live.com/oauth20_token.srf";

pub fn msa_authorize_url() -> String {
    format!(
        "{MSA_AUTHORIZE}?client_id={MSA_CLIENT_ID}&response_type=code&redirect_uri={}&scope={}",
        form_encode(MSA_REDIRECT),
        form_encode(MSA_SCOPE),
    )
}

/// 只有真正跳到 desktop.srf 且带上 code/error 才算登录结束。
/// 授权地址的 query 里也会出现这段路径，不能当成回跳。
pub fn msa_callback_url(url: &str) -> Option<String> {
    let without_hash = url.split('#').next().unwrap_or(url);
    let base = without_hash.split('?').next().unwrap_or(without_hash).trim_end_matches('/');
    let base_l = base.to_ascii_lowercase();
    if !(base_l == MSA_REDIRECT || base_l.ends_with("login.live.com/oauth20_desktop.srf")) {
        return None;
    }
    let query = without_hash.split_once('?').map(|(_, q)| q).unwrap_or("");
    let params = parse_query(query);
    if params.contains_key("code") || params.contains_key("error") {
        Some(without_hash.to_string())
    } else {
        None
    }
}

pub fn msa_code_from_redirect(url: &str) -> Result<String> {
    let query = url.split_once('?').map(|(_, q)| q).unwrap_or("");
    let params = parse_query(query);
    if let Some(err) = params.get("error") {
        let desc = params.get("error_description").cloned().unwrap_or_default();
        return Err(PomeloError::Auth(if desc.is_empty() {
            format!("微软登录被取消：{err}")
        } else {
            format!("微软登录失败：{desc}")
        }));
    }
    params
        .get("code")
        .cloned()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| PomeloError::Auth("登录页没有返回授权码".into()))
}

pub async fn finish_msa_code(code: &str) -> Result<BrowserSession> {
    let resp = http()?
        .post(MSA_TOKEN)
        .form(&[
            ("client_id", MSA_CLIENT_ID),
            ("code", code),
            ("grant_type", "authorization_code"),
            ("redirect_uri", MSA_REDIRECT),
            ("scope", MSA_SCOPE),
        ])
        .send()
        .await?;
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(PomeloError::Auth(format!("换取微软令牌失败：{body}")));
    }
    let ms: MsToken = resp.json().await?;
    let (profile, access_token) = login_minecraft_rps(&ms.access_token, false).await?;
    Ok(BrowserSession {
        name: profile.name,
        uuid: profile.id,
        access_token,
        refresh_token: ms.refresh_token,
    })
}

/// 使用 refresh_token 静默续期微软正版令牌。
pub async fn refresh_msa_token(refresh_token: &str) -> Result<BrowserSession> {
    let rt = refresh_token.trim();
    if rt.is_empty() || rt == "keyring" {
        return Err(PomeloError::Auth("缺少可用的微软刷新令牌，请重新登录。".into()));
    }
    let resp = http()?
        .post(MSA_TOKEN)
        .form(&[
            ("client_id", MSA_CLIENT_ID),
            ("refresh_token", rt),
            ("grant_type", "refresh_token"),
            ("redirect_uri", MSA_REDIRECT),
            ("scope", MSA_SCOPE),
        ])
        .send()
        .await?;
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(PomeloError::Auth(format!("微软令牌续期失败（请重新登录）：{body}")));
    }
    let ms: MsToken = resp.json().await?;
    let (profile, access_token) = login_minecraft_rps(&ms.access_token, false).await?;
    Ok(BrowserSession {
        name: profile.name,
        uuid: profile.id,
        access_token,
        refresh_token: ms.refresh_token.or_else(|| Some(rt.to_string())),
    })
}

#[derive(Debug)]
pub struct PendingBrowserLogin {
    pub url: String,
    redirect_uri: String,
    verifier: String,
    state: String,
    listener: std::net::TcpListener,
}

#[derive(Debug, Clone, Serialize)]
pub struct BrowserSession {
    pub name: String,
    pub uuid: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
}

pub fn start_browser_login(client_id: &str) -> Result<PendingBrowserLogin> {
    let verifier = random_token(32);
    let challenge = pkce_challenge(&verifier);
    let state = random_token(16);
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    // Azure 把「http://localhost」视为特殊重定向：端口任意，路径必须一致（这里用根路径）。
    let redirect_uri = format!("http://localhost:{port}");
    let url = format!(
        "{AUTH_ENDPOINT}?client_id={}&response_type=code&redirect_uri={}&scope={}&code_challenge={}&code_challenge_method=S256&state={}&prompt=select_account",
        form_encode(client_id),
        form_encode(&redirect_uri),
        form_encode(SCOPE),
        form_encode(&challenge),
        form_encode(&state),
    );
    Ok(PendingBrowserLogin { url, redirect_uri, verifier, state, listener })
}

/// 等到浏览器把授权码跳回本机。超时或用户拒绝时返回错误。
pub fn wait_browser_code(login: PendingBrowserLogin, timeout: std::time::Duration) -> Result<(String, String, String)> {
    let started = std::time::Instant::now();
    let mut buf = [0u8; 8192];
    loop {
        if started.elapsed() > timeout {
            return Err(PomeloError::Auth("登录超时。请重新点击「在浏览器中登录」。".into()));
        }
        match login.listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                let n = match stream.read(&mut buf) {
                    Ok(n) => n,
                    Err(_) => continue,
                };
                let req = String::from_utf8_lossy(&buf[..n]);
                let Some(target) = req.lines().next().and_then(|l| l.split_whitespace().nth(1)) else {
                    let _ = write_page(&mut stream, false);
                    continue;
                };
                let is_callback = target.starts_with("/callback") || target.starts_with("/?");
                if !is_callback {
                    let _ = write_page(&mut stream, false);
                    continue;
                }
                let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
                let params = parse_query(query);
                let _ = write_page(&mut stream, true);
                if let Some(err) = params.get("error") {
                    let desc = params.get("error_description").map(|s| s.replace('+', " ")).unwrap_or_default();
                    return Err(PomeloError::Auth(if desc.is_empty() {
                        format!("微软登录被取消或拒绝：{err}")
                    } else {
                        format!("微软登录失败：{desc}")
                    }));
                }
                if params.get("state").map(String::as_str) != Some(login.state.as_str()) {
                    return Err(PomeloError::Auth("登录回跳的 state 不匹配，已中止。".into()));
                }
                let code = params.get("code").cloned().filter(|s| !s.is_empty())
                    .ok_or_else(|| PomeloError::Auth("浏览器回跳里没有授权码。".into()))?;
                return Ok((code, login.redirect_uri, login.verifier));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

pub async fn finish_browser_login(client_id: &str, code: &str, redirect_uri: &str, verifier: &str) -> Result<BrowserSession> {
    let resp = http()?
        .post(TOKEN_ENDPOINT)
        .form(&[
            ("client_id", client_id),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", verifier),
        ])
        .send()
        .await?;
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        let hint = if body.contains("AADSTS50011") {
            "Azure 应用需要把重定向 URI 设为 http://localhost（移动和桌面应用，不带端口）。"
        } else if body.contains("AADSTS7000218") {
            "请在 Azure 应用里打开「允许公共客户端流」。"
        } else {
            ""
        };
        return Err(PomeloError::Auth(format!("换取令牌失败：{body} {hint}")));
    }
    let ms: MsToken = resp.json().await?;
    let (profile, access_token) = login_minecraft_with_token(&ms.access_token).await?;
    Ok(BrowserSession {
        name: profile.name,
        uuid: profile.id,
        access_token,
        refresh_token: ms.refresh_token,
    })
}

fn random_token(nbytes: usize) -> String {
    let mut buf = vec![0u8; nbytes];
    getrandom::getrandom(&mut buf).expect("系统随机数不可用");
    b64url(&buf)
}

fn pkce_challenge(verifier: &str) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(verifier.as_bytes());
    b64url(&hash)
}

fn b64url(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8) | data[i + 2] as u32;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(T[((n >> 6) & 63) as usize] as char);
        out.push(T[(n & 63) as usize] as char);
        i += 3;
    }
    if i < data.len() {
        let b0 = data[i] as u32;
        let b1 = if i + 1 < data.len() { data[i + 1] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8);
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        if i + 1 < data.len() {
            out.push(T[((n >> 6) & 63) as usize] as char);
        }
    }
    out
}

fn form_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn parse_query(q: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for pair in q.split('&') {
        if pair.is_empty() { continue; }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        map.insert(percent_decode(k), percent_decode(v));
    }
    map
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn write_page(stream: &mut std::net::TcpStream, ok: bool) -> std::io::Result<()> {
    use std::io::Write;
    let body = if ok {
        "<!doctype html><meta charset=utf-8><title>柚子启动器</title><body style=\"font-family:sans-serif;padding:48px\"><h1>登录完成</h1><p>可以关闭此页面，回到柚子启动器。</p>"
    } else {
        "<!doctype html><meta charset=utf-8><title>柚子启动器</title><body style=\"font-family:sans-serif;padding:48px\"><p>这个地址不是登录回跳。</p>"
    };
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream.write_all(resp.as_bytes())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McProfileSkin {
    pub id: String,
    pub state: String,
    pub url: String,
    pub variant: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McProfileCape {
    pub id: String,
    pub state: String,
    pub url: String,
    #[serde(default)]
    pub alias: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McFullProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub skins: Vec<McProfileSkin>,
    #[serde(default)]
    pub capes: Vec<McProfileCape>,
}

/// 校验 Mojang 正版皮肤 PNG：必须为合法 PNG，尺寸为 64×64 或 64×32，且不超过 24 KiB。
pub fn validate_skin_png(png_bytes: &[u8]) -> Result<(u32, u32)> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if png_bytes.len() < 24 || &png_bytes[..8] != PNG_SIG || &png_bytes[12..16] != b"IHDR" {
        return Err(PomeloError::Verify("所选文件不是有效的 PNG 图片".into()));
    }
    if png_bytes.len() > 24 * 1024 {
        return Err(PomeloError::Verify("正版皮肤 PNG 文件不能超过 24 KB".into()));
    }
    let width = u32::from_be_bytes([png_bytes[16], png_bytes[17], png_bytes[18], png_bytes[19]]);
    let height = u32::from_be_bytes([png_bytes[20], png_bytes[21], png_bytes[22], png_bytes[23]]);
    if width != 64 || (height != 64 && height != 32) {
        return Err(PomeloError::Verify(format!(
            "正版皮肤尺寸必须为 64×64 或 64×32，当前图片为 {width}×{height}"
        )));
    }
    Ok((width, height))
}

fn build_skin_multipart_body(boundary: &str, variant: &str, png_bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(png_bytes.len() + 256);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"variant\"\r\n\r\n{variant}\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"skin.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(png_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// 获取完整 Minecraft 正版档案（含当前皮肤列表与所有可用披风）。
pub async fn fetch_full_profile(mc_access_token: &str) -> Result<McFullProfile> {
    let client = http()?;
    let resp = client
        .get("https://api.minecraftservices.com/minecraft/profile")
        .bearer_auth(mc_access_token)
        .send()
        .await?;
    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(PomeloError::Auth("正版登录令牌已过期，请刷新账户或重新登录".into()));
    }
    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(PomeloError::Auth(format!("获取正版档案失败 ({code})：{body}")));
    }
    Ok(resp.json().await?)
}

/// 上传并更换正版皮肤（`variant`: `"classic"` | `"slim"`）。
pub async fn upload_mc_skin(
    mc_access_token: &str,
    variant: &str,
    png_bytes: &[u8],
) -> Result<McFullProfile> {
    validate_skin_png(png_bytes)?;
    let norm_variant = if variant.eq_ignore_ascii_case("slim") {
        "slim"
    } else {
        "classic"
    };
    let boundary = format!("----PomeloSkinBoundary{}", random_token(12));
    let body = build_skin_multipart_body(&boundary, norm_variant, png_bytes);
    let client = http()?;
    let resp = client
        .post("https://api.minecraftservices.com/minecraft/profile/skins")
        .bearer_auth(mc_access_token)
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await?;
    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(PomeloError::Auth("正版登录令牌已过期，请先刷新账户后重试".into()));
    }
    if !resp.status().is_success() {
        let code = resp.status();
        let txt = resp.text().await.unwrap_or_default();
        return Err(PomeloError::Auth(format!("上传正版皮肤失败 ({code})：{txt}")));
    }
    Ok(resp.json().await?)
}

/// 重置正版皮肤为默认皮肤。
pub async fn reset_mc_skin(mc_access_token: &str) -> Result<()> {
    let client = http()?;
    let resp = client
        .delete("https://api.minecraftservices.com/minecraft/profile/skins/active")
        .bearer_auth(mc_access_token)
        .send()
        .await?;
    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(PomeloError::Auth("正版登录令牌已过期，请先刷新账户后重试".into()));
    }
    if !resp.status().is_success() {
        let code = resp.status();
        let txt = resp.text().await.unwrap_or_default();
        return Err(PomeloError::Auth(format!("重置正版皮肤失败 ({code})：{txt}")));
    }
    Ok(())
}

/// 切换或隐藏正版官方披风（`cape_id = None` 表示隐藏当前披风）。
pub async fn set_mc_cape(mc_access_token: &str, cape_id: Option<&str>) -> Result<()> {
    let client = http()?;
    let resp = match cape_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => {
            client
                .put("https://api.minecraftservices.com/minecraft/profile/capes/active")
                .bearer_auth(mc_access_token)
                .json(&serde_json::json!({ "capeId": id }))
                .send()
                .await?
        }
        None => {
            client
                .delete("https://api.minecraftservices.com/minecraft/profile/capes/active")
                .bearer_auth(mc_access_token)
                .send()
                .await?
        }
    };
    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(PomeloError::Auth("正版登录令牌已过期，请先刷新账户后重试".into()));
    }
    if !resp.status().is_success() {
        let code = resp.status();
        let txt = resp.text().await.unwrap_or_default();
        return Err(PomeloError::Auth(format!("设置正版披风失败 ({code})：{txt}")));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MsaProbeItem {
    pub name: String,
    pub host: String,
    pub ok: bool,
    pub latency_ms: Option<u64>,
    pub status: Option<u16>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MsaNetworkDiagnosis {
    pub ok: bool,
    pub summary: String,
    pub suggestion: String,
    pub probes: Vec<MsaProbeItem>,
}

/// 并发探测微软正版登录链路的 4 个关键服务端点连通性与延迟。
pub async fn diagnose_msa_network() -> MsaNetworkDiagnosis {
    let client = crate::shared_http_client().ok();

    async fn probe_one(
        client: Option<&reqwest::Client>,
        name: &str,
        host: &str,
        url: &str,
    ) -> MsaProbeItem {
        let Some(cli) = client else {
            return MsaProbeItem {
                name: name.into(),
                host: host.into(),
                ok: false,
                latency_ms: None,
                status: None,
                error: Some("无法初始化网络客户端（请检查代理 URL 格式）".into()),
            };
        };
        let started = std::time::Instant::now();
        match cli.head(url).timeout(std::time::Duration::from_secs(8)).send().await {
            Ok(resp) => MsaProbeItem {
                name: name.into(),
                host: host.into(),
                ok: true,
                latency_ms: Some(started.elapsed().as_millis() as u64),
                status: Some(resp.status().as_u16()),
                error: None,
            },
            Err(e) => MsaProbeItem {
                name: name.into(),
                host: host.into(),
                ok: false,
                latency_ms: None,
                status: None,
                error: Some(e.to_string()),
            },
        }
    }

    let c = client.as_ref();
    let f1 = probe_one(c, "Microsoft Live", "login.live.com", "https://login.live.com/oauth20_desktop.srf");
    let f2 = probe_one(c, "Microsoft OAuth", "login.microsoftonline.com", "https://login.microsoftonline.com/consumers/v2.0/.well-known/openid-configuration");
    let f3 = probe_one(c, "Xbox Live", "user.auth.xboxlive.com", "https://user.auth.xboxlive.com/user/authenticate");
    let f4 = probe_one(c, "Minecraft Services", "api.minecraftservices.com", "https://api.minecraftservices.com/minecraft/profile");
    let (p1, p2, p3, p4) = (f1.await, f2.await, f3.await, f4.await);
    let probes = vec![p1, p2, p3, p4];

    let ok_count = probes.iter().filter(|p| p.ok).count();
    let all_ok = ok_count == probes.len();
    let (summary, suggestion) = if all_ok {
        (
            "所有微软与 Minecraft 正版认证服务均可正常访问。".into(),
            "若登录仍失败，请检查账号是否已购买 Minecraft Java 版、是否已在 xbox.com 创建玩家代号，或尝试重新点击登录。".into(),
        )
    } else if ok_count == 0 {
        (
            "无法连接到任何微软正版认证服务器。".into(),
            "请检查本机网络连接，或前往「设置 → 网络与下载」切换为「系统代理」或配置 HTTP/SOCKS5 代理后重试。".into(),
        )
    } else {
        let failed: Vec<&str> = probes.iter().filter(|p| !p.ok).map(|p| p.host.as_str()).collect();
        (
            format!("部分认证节点不可达：{}", failed.join("、")),
            "当前网络访问微软或 Xbox 节点不稳定，建议在「设置 → 网络与下载」中启用代理或更换 DNS 后重试。".into(),
        )
    };

    MsaNetworkDiagnosis {
        ok: all_ok,
        summary,
        suggestion,
        probes,
    }
}

/// 分类正版登录错误，便于前端展示精准的排查指引。
pub fn classify_auth_error(err: &str) -> &'static str {
    let lower = err.to_ascii_lowercase();
    if lower.contains("取消") || lower.contains("cancel") {
        "cancelled"
    } else if lower.contains("尚未购买") || lower.contains("not_found") || lower.contains("404") {
        "not_owned"
    } else if lower.contains("xbox") || lower.contains("xsts") || lower.contains("未成年") || lower.contains("成人验证") {
        "xbox_profile"
    } else if lower.contains("过期") || lower.contains("unauthorized") || lower.contains("401") {
        "token_expired"
    } else if lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("dns")
        || lower.contains("connect")
        || lower.contains("network")
        || lower.contains("proxy")
        || lower.contains("tls")
        || lower.contains("reset")
    {
        "network"
    } else {
        "unknown"
    }
}

use std::io::Read;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_rfc7636_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(pkce_challenge(verifier), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn msa_redirect_extracts_code() {
        let url = "https://login.live.com/oauth20_desktop.srf?code=M.C1_abc&lc=2052";
        assert_eq!(msa_code_from_redirect(url).unwrap(), "M.C1_abc");
    }

    #[test]
    fn authorize_url_is_not_a_callback() {
        let auth = msa_authorize_url();
        assert!(msa_callback_url(&auth).is_none());
        assert!(msa_callback_url("https://login.live.com/oauth20_desktop.srf?code=abc").is_some());
    }

    #[test]
    fn query_keeps_code_and_state() {
        let q = parse_query("code=abc%2F1&state=s1&error_description=a+b");
        assert_eq!(q.get("code").map(String::as_str), Some("abc/1"));
        assert_eq!(q.get("state").map(String::as_str), Some("s1"));
        assert_eq!(q.get("error_description").map(String::as_str), Some("a b"));
    }

    #[test]
    fn validates_skin_png_and_builds_multipart_and_classifies_errors() {
        // 合法 64x64 PNG 头
        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&64u32.to_be_bytes());
        png.extend_from_slice(&64u32.to_be_bytes());
        assert_eq!(validate_skin_png(&png).unwrap(), (64, 64));

        // 尺寸不对（128x128）拒绝
        let mut bad_dim = png.clone();
        bad_dim[16..20].copy_from_slice(&128u32.to_be_bytes());
        assert!(validate_skin_png(&bad_dim).is_err());

        // 非 PNG 拒绝
        assert!(validate_skin_png(b"not-a-png").is_err());

        // multipart 结构检查
        let body = build_skin_multipart_body("BOUND", "slim", &png);
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("name=\"variant\"\r\n\r\nslim\r\n"));
        assert!(text.contains("filename=\"skin.png\""));

        // 错误分类检查
        assert_eq!(classify_auth_error("该微软账户尚未购买 Minecraft Java 版"), "not_owned");
        assert_eq!(classify_auth_error("Xbox XSTS 授权失败"), "xbox_profile");
        assert_eq!(classify_auth_error("error sending request: connection timed out"), "network");
    }

    #[tokio::test]
    async fn png_texture_cache_hits_disk_without_network() {
        let dir = std::env::temp_dir().join(format!("pomelo-tex-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let url = "https://textures.minecraft.net/texture/unit-test-fake-hash";
        let key = texture_cache_key(url);
        let tex_dir = dir.join("cache").join("textures");
        std::fs::create_dir_all(&tex_dir).unwrap();
        let raw = b"\x89PNG\r\n\x1a\nfake";
        std::fs::write(tex_dir.join(format!("{key}.png")), raw).unwrap();

        let got = fetch_png_data_url_cached(&dir, url).await.unwrap();
        assert!(got.starts_with("data:image/png;base64,"));
        let decoded = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            got.trim_start_matches("data:image/png;base64,"),
        )
        .unwrap();
        assert_eq!(decoded, raw);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

fn texture_cache_key(url: &str) -> String {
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

fn texture_mem_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, String>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, String>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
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

/* ---------------- 账户存储（M0 明文；正式版迁移系统密钥环） ---------------- */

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
