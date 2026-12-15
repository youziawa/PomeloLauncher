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

/// 把 API 根的响应预先交给 authlib-injector，好让它换上皮肤站的签名公钥和允许的材质域名。
pub async fn prefetch_config(api_root: &str) -> Option<String> {
    let root = api_root.trim().trim_end_matches('/');
    let resp = client().ok()?.get(root).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    if !bytes.starts_with(b"{") || bytes.len() > 512 * 1024 {
        return None;
    }
    Some(format!(
        "-Dorg.to2mbn.authlibinjector.config.prefetched={}",
        standard_b64(&bytes)
    ))
}

#[derive(Debug, Clone)]
pub struct YggSkin {
    pub model: String,
    pub data_url: String,
}

/// 从会话服务器读角色材质。没有皮肤时返回错误，调用方继续显示 Steve。
pub async fn fetch_skin(api_root: &str, uuid: &str) -> Result<YggSkin> {
    let root = api_root.trim().trim_end_matches('/');
    let id = bare_uuid(uuid)?;
    if !(root.starts_with("https://") || root.starts_with("http://")) {
        return Err(PomeloError::Auth("皮肤站地址或角色 ID 不正确".into()));
    }
    skin_image(&format!("{root}/sessionserver/session/minecraft/profile/{id}")).await
}

/// 正版档案。`metadata.model == slim` 才是纤细手臂，没有这个字段就是粗手臂。
pub async fn fetch_mojang_skin(uuid: &str) -> Result<YggSkin> {
    let id = bare_uuid(uuid)?;
    skin_image(&format!("https://sessionserver.mojang.com/session/minecraft/profile/{id}")).await
}

fn bare_uuid(uuid: &str) -> Result<String> {
    let id: String = uuid.chars().filter(|c| *c != '-').collect();
    if id.len() == 32 && id.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(id)
    } else {
        Err(PomeloError::Auth("角色 ID 不是 UUID".into()))
    }
}

async fn skin_image(profile_url: &str) -> Result<YggSkin> {
    let profile: serde_json::Value = client()?.get(profile_url).send().await?.error_for_status()?.json().await?;
    let (texture_url, slim) = skin_from_profile(&profile).ok_or_else(|| PomeloError::NotFound("这个角色没有上传皮肤".into()))?;
    if !(texture_url.starts_with("https://") || texture_url.starts_with("http://")) {
        return Err(PomeloError::Verify("皮肤地址不是 http(s)".into()));
    }
    let png = client()?.get(&texture_url).send().await?.error_for_status()?.bytes().await?;
    if png.len() < 16 || png.len() > 2 * 1024 * 1024 || !png.starts_with(b"\x89PNG") {
        return Err(PomeloError::Verify("皮肤站没有返回 PNG".into()));
    }
    Ok(YggSkin {
        model: if slim { "slim".into() } else { "default".into() },
        data_url: format!("data:image/png;base64,{}", standard_b64(&png)),
    })
}

fn skin_from_profile(profile: &serde_json::Value) -> Option<(String, bool)> {
    let props = profile.get("properties")?.as_array()?;
    let encoded = props.iter().find(|p| p.get("name").and_then(|n| n.as_str()) == Some("textures"))?;
    let value = encoded.get("value").and_then(|v| v.as_str())?;
    let json = standard_b64_decode(value)?;
    let textures: serde_json::Value = serde_json::from_slice(&json).ok()?;
    let skin = textures.pointer("/textures/SKIN")?;
    let url = skin.get("url").and_then(|v| v.as_str())?.to_string();
    let slim = skin.pointer("/metadata/model").and_then(|v| v.as_str()) == Some("slim");
    Some((url, slim))
}

fn standard_b64(data: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8) | data[i + 2] as u32;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
        i += 3;
    }
    let rest = data.len() - i;
    if rest == 1 {
        let n = (data[i] as u32) << 16;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rest == 2 {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push('=');
    }
    out
}

fn standard_b64_decode(input: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 <= bytes.len() {
        let n = ((val(bytes[i])? as u32) << 18)
            | ((val(bytes[i + 1])? as u32) << 12)
            | ((val(bytes[i + 2])? as u32) << 6)
            | val(bytes[i + 3])? as u32;
        out.push((n >> 16) as u8);
        out.push((n >> 8) as u8);
        out.push(n as u8);
        i += 4;
    }
    let rest = bytes.len() - i;
    if rest == 2 {
        let n = ((val(bytes[i])? as u32) << 18) | ((val(bytes[i + 1])? as u32) << 12);
        out.push((n >> 16) as u8);
    } else if rest == 3 {
        let n = ((val(bytes[i])? as u32) << 18) | ((val(bytes[i + 1])? as u32) << 12) | ((val(bytes[i + 2])? as u32) << 6);
        out.push((n >> 16) as u8);
        out.push((n >> 8) as u8);
    } else if rest == 1 {
        return None;
    }
    Some(out)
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
    fn reads_slim_skin_from_profile() {
        let payload = r#"{"textures":{"SKIN":{"url":"https://example.com/a.png","metadata":{"model":"slim"}}}}"#;
        let profile = serde_json::json!({
            "properties": [{ "name": "textures", "value": standard_b64(payload.as_bytes()) }]
        });
        let (url, slim) = skin_from_profile(&profile).unwrap();
        assert_eq!(url, "https://example.com/a.png");
        assert!(slim);
    }

    #[test]
    fn classic_skin_has_no_slim_flag() {
        let payload = r#"{"textures":{"SKIN":{"url":"https://textures.minecraft.net/texture/abc"}}}"#;
        let profile = serde_json::json!({
            "properties": [{ "name": "textures", "value": standard_b64(payload.as_bytes()) }]
        });
        let (url, slim) = skin_from_profile(&profile).unwrap();
        assert_eq!(url, "https://textures.minecraft.net/texture/abc");
        assert!(!slim);
    }

    #[test]
    fn follows_relative_api_indication() {
        let next = indication_target("https://littleskin.cn/dashboard", Some("/api/yggdrasil")).unwrap();
        assert_eq!(next, "https://littleskin.cn/api/yggdrasil");
        assert!(indication_target("https://littleskin.cn/api/yggdrasil/", Some("https://littleskin.cn/api/yggdrasil")).is_none());
    }
}
