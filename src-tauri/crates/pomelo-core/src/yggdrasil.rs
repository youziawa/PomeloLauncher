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
}
