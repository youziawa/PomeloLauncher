//! 外置登录：Yggdrasil `/authserver/authenticate` 与 authlib-injector 发行包。
//! 密码只出现在这一次请求里，不写入实例或账户文件。

use crate::error::{PomeloError, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct YggProfile {
    pub name: String,
    pub uuid: String,
    pub access_token: String,
}

fn client() -> Result<reqwest::Client> {
    crate::http_client(
        reqwest::Client::builder()
            .user_agent("PomeloLauncher/0.1 (+https://github.com/youziawa/PomeloLauncher)")
            .timeout(Duration::from_secs(60)),
    )
    .build()
    .map_err(PomeloError::Http)
}

/// authlib-injector 启动器技术规范里的拖拽载荷前缀。
pub const DND_PREFIX: &str = "authlib-injector:yggdrasil-server:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YggDrop {
    pub api_root: String,
    pub server_name: String,
    pub insecure: bool,
}

/// 从拖拽文本里取出 API 根。只认规范里的 `authlib-injector:yggdrasil-server:` URI。
pub fn parse_dnd_payload(raw: &str) -> Result<String> {
    let text = raw.trim().trim_start_matches('\u{feff}');
    let Some(encoded) = text.find(DND_PREFIX).map(|i| {
        let rest = text[i + DND_PREFIX.len()..].trim_start();
        let end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')'))
            .unwrap_or(rest.len());
        rest[..end].trim()
    }) else {
        return Err(PomeloError::Auth("这不是皮肤站的拖拽配置".into()));
    };
    if encoded.is_empty() {
        return Err(PomeloError::Auth("拖拽配置里没有皮肤站地址".into()));
    }
    let url = percent_decode(encoded).trim().trim_end_matches('/').to_string();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(PomeloError::Auth("拖拽配置里的地址不是 http(s) URL".into()));
    }
    let host = url.split("://").nth(1).unwrap_or("");
    if host.is_empty() || host.starts_with('/') {
        return Err(PomeloError::Auth("拖拽配置里的地址没有主机名".into()));
    }
    Ok(url)
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `X-Authlib-Injector-API-Indication` 的下一跳。与当前地址相同（忽略末尾斜杠）时返回 None。
pub fn indication_target(page_url: &str, header: Option<&str>) -> Option<String> {
    let header = header?.trim();
    if header.is_empty() {
        return None;
    }
    let next = if header.starts_with("https://") || header.starts_with("http://") {
        header.to_string()
    } else {
        join_url(page_url, header)
    };
    let next = next.trim().trim_end_matches('/').to_string();
    let page = page_url.trim().trim_end_matches('/');
    if next.is_empty() || next == page {
        None
    } else {
        Some(next)
    }
}

fn join_url(base: &str, rel: &str) -> String {
    if rel.starts_with('/') {
        let Some(scheme) = base.find("://") else { return rel.to_string() };
        let host_start = scheme + 3;
        let host_end = base[host_start..].find('/').map(|i| host_start + i).unwrap_or(base.len());
        return format!("{}{}", &base[..host_end], rel);
    }
    let slash = base.rfind('/').unwrap_or(base.len());
    format!("{}/{}", &base[..slash], rel.trim_start_matches("./"))
}

pub async fn describe_drop(raw: &str) -> Result<YggDrop> {
    let parsed = parse_dnd_payload(raw)?;
    let api_root = follow_indication(&parsed).await.unwrap_or(parsed);
    let insecure = api_root.starts_with("http://");
    let server_name = server_name_of(&api_root).await.unwrap_or_else(|| display_host(&api_root));
    Ok(YggDrop { api_root, server_name, insecure })
}

async fn follow_indication(start: &str) -> Result<String> {
    let http = client()?;
    let mut current = start.trim().trim_end_matches('/').to_string();
    for _ in 0..4 {
        let resp = http.get(&current).send().await?;
        let final_url = resp.url().as_str().trim_end_matches('/').to_string();
        let header = resp
            .headers()
            .get("x-authlib-injector-api-indication")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        if let Some(next) = indication_target(&final_url, header.as_deref()) {
            current = next;
            continue;
        }
        return Ok(final_url);
    }
    Ok(current)
}

async fn server_name_of(api: &str) -> Option<String> {
    let value: serde_json::Value = client().ok()?.get(api).send().await.ok()?.json().await.ok()?;
    value
        .pointer("/meta/serverName")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn display_host(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or(url).to_string()
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct YggServerRecord {
    pub name: String,
    pub url: String,
}

pub fn load_servers(root: &Path) -> Vec<YggServerRecord> {
    let path = root.join("yggdrasil-servers.json");
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn remember_server(root: &Path, name: &str, url: &str) -> Result<Vec<YggServerRecord>> {
    let url = url.trim().trim_end_matches('/').to_string();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(PomeloError::Auth("皮肤站地址不是 http(s) URL".into()));
    }
    let name = {
        let trimmed = name.trim();
        if trimmed.is_empty() { display_host(&url) } else { trimmed.to_string() }
    };
    let mut list = load_servers(root);
    list.retain(|s| s.url != url);
    list.insert(0, YggServerRecord { name, url });
    list.truncate(20);
    std::fs::create_dir_all(root)?;
    std::fs::write(root.join("yggdrasil-servers.json"), serde_json::to_vec_pretty(&list)?)?;
    Ok(list)
}

/// 把无连字符的 32 位 id 补成标准 UUID。已经带连字符的原样返回。
pub fn dashed_uuid(id: &str) -> String {
    let hex: String = id.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return id.to_string();
    }
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

pub async fn authenticate(api_root: &str, username: &str, password: &str) -> Result<YggProfile> {
    let root = api_root.trim().trim_end_matches('/');
    if !root.starts_with("https://") && !root.starts_with("http://") {
        return Err(PomeloError::Auth("皮肤站地址需要以 http:// 或 https:// 开头".into()));
    }
    if username.trim().is_empty() || password.is_empty() {
        return Err(PomeloError::Auth("邮箱和密码都不能为空".into()));
    }
    let url = format!("{root}/authserver/authenticate");
    let body = serde_json::json!({
        "agent": { "name": "Minecraft", "version": 1 },
        "username": username.trim(),
        "password": password,
        "requestUser": true
    });
    let resp = client()?.post(&url).json(&body).send().await?;
    let status = resp.status();
    let text = resp.text().await?;
    if !status.is_success() {
        let hint = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v.get("errorMessage").and_then(|m| m.as_str()).map(str::to_string))
            .unwrap_or(text);
        return Err(PomeloError::Auth(if hint.is_empty() { format!("皮肤站返回 HTTP {}", status.as_u16()) } else { hint }));
    }
    let value: serde_json::Value = serde_json::from_str(&text)?;
    let token = value.get("accessToken").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let profile = value.get("selectedProfile").cloned().unwrap_or(serde_json::Value::Null);
    let name = profile.get("name").and_then(|v| v.as_str()).unwrap_or(username.trim()).to_string();
    let id = profile.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if token.is_empty() || id.is_empty() {
        return Err(PomeloError::Auth("皮肤站没有返回角色或令牌".into()));
    }
    Ok(YggProfile { name, uuid: dashed_uuid(&id), access_token: token })
}

/// 下载 authlib-injector 官方发行包到数据目录。已有足够大的 jar 则直接复用。
pub async fn ensure_agent(root: &Path) -> Result<PathBuf> {
    let dest = root.join("authlib-injector.jar");
    if dest.is_file() && std::fs::metadata(&dest).map(|m| m.len() > 10_000).unwrap_or(false) {
        return Ok(dest);
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let http = client()?;
    let meta: serde_json::Value = http
        .get("https://authlib-injector.yushi.moe/artifact/latest.json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let url = meta
        .get("download_url")
        .and_then(|v| v.as_str())
        .ok_or_else(|| PomeloError::NotFound("authlib-injector 清单没有下载地址".into()))?;
    if !url.starts_with("https://") {
        return Err(PomeloError::Verify("authlib-injector 下载地址不是 https".into()));
    }
    let bytes = http.get(url).send().await?.error_for_status()?.bytes().await?;
    std::fs::write(&dest, &bytes)?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashes_a_compact_uuid() {
        assert_eq!(
            dashed_uuid("853c80ef3c3749fdaa651916498c2eab"),
            "853c80ef-3c37-49fd-aa65-1916498c2eab"
        );
    }

    #[test]
    fn reads_encoded_dnd_uri() {
        let raw = "authlib-injector:yggdrasil-server:https%3A%2F%2Flittleskin.cn%2Fapi%2Fyggdrasil";
        assert_eq!(parse_dnd_payload(raw).unwrap(), "https://littleskin.cn/api/yggdrasil");
    }

    #[test]
    fn reads_plain_dnd_uri_and_ignores_other_text() {
        let raw = "请拖到启动器 authlib-injector:yggdrasil-server:https://skin.example.com/api/yggdrasil\n";
        assert_eq!(parse_dnd_payload(raw).unwrap(), "https://skin.example.com/api/yggdrasil");
        assert!(parse_dnd_payload("https://littleskin.cn/api/yggdrasil").is_err());
    }

    #[test]
    fn follows_relative_api_indication() {
        let next = indication_target("https://littleskin.cn/dashboard", Some("/api/yggdrasil")).unwrap();
        assert_eq!(next, "https://littleskin.cn/api/yggdrasil");
        assert!(indication_target("https://littleskin.cn/api/yggdrasil/", Some("https://littleskin.cn/api/yggdrasil")).is_none());
    }
}
