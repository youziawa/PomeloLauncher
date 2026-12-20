//! Microsoft 浏览器 OAuth 登录（官方桌面流 + PKCE localhost 回跳）与令牌静默刷新。

use super::http;
use super::xbox::{login_minecraft_rps, login_minecraft_with_token, MsToken, SCOPE, TOKEN_ENDPOINT};
use crate::error::{PomeloError, Result};
use serde::Serialize;
use std::collections::HashMap;
use std::io::Read;

const AUTH_ENDPOINT: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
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
    let redirect_uri = format!("http://localhost:{port}");
    let url = format!(
        "{AUTH_ENDPOINT}?client_id={}&response_type=code&redirect_uri={}&scope={}&code_challenge={}&code_challenge_method=S256&state={}&prompt=select_account",
        form_encode(client_id),
        form_encode(&redirect_uri),
        form_encode(SCOPE),
        form_encode(&challenge),
        form_encode(&state),
    );
    Ok(PendingBrowserLogin {
        url,
        redirect_uri,
        verifier,
        state,
        listener,
    })
}

pub fn wait_browser_code(
    login: PendingBrowserLogin,
    timeout: std::time::Duration,
) -> Result<(String, String, String)> {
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
                    let desc = params
                        .get("error_description")
                        .map(|s| s.replace('+', " "))
                        .unwrap_or_default();
                    return Err(PomeloError::Auth(if desc.is_empty() {
                        format!("微软登录被取消或拒绝：{err}")
                    } else {
                        format!("微软登录失败：{desc}")
                    }));
                }
                if params.get("state").map(String::as_str) != Some(login.state.as_str()) {
                    return Err(PomeloError::Auth("登录回跳的 state 不匹配，已中止。".into()));
                }
                let code = params
                    .get("code")
                    .cloned()
                    .filter(|s| !s.is_empty())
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

pub async fn finish_browser_login(
    client_id: &str,
    code: &str,
    redirect_uri: &str,
    verifier: &str,
) -> Result<BrowserSession> {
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

pub(crate) fn random_token(nbytes: usize) -> String {
    use base64::Engine;
    let mut buf = vec![0u8; nbytes];
    getrandom::getrandom(&mut buf).expect("系统随机数不可用");
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&buf)
}

pub(crate) fn pkce_challenge(verifier: &str) -> String {
    use base64::Engine;
    use sha2::Digest;
    let hash = sha2::Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hash)
}

const RFC3986_UNRESERVED: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

fn form_encode(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, RFC3986_UNRESERVED).to_string()
}

pub(crate) fn parse_query(q: &str) -> HashMap<String, String> {
    form_urlencoded::parse(q.as_bytes()).into_owned().collect()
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
