//! Minecraft 正版皮肤上传/重置与官方披风切换 API。

use super::http;
use super::oauth::random_token;
use crate::error::{PomeloError, Result};
use serde::{Deserialize, Serialize};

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

pub(crate) fn build_skin_multipart_body(boundary: &str, variant: &str, png_bytes: &[u8]) -> Vec<u8> {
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
