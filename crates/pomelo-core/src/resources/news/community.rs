//! 公开社区文章 JSON 协议解析（兼容 SJMC / MUA / JSUMC 等 `posts` + `sourceInfo` 接口）。

use super::html_md::{
    collapse_whitespace, decode_entities, html_to_markdown, plain_summary_from_markdown, truncate_chars,
};
use super::{format_date_short, parse_timestamp, NewsArticle, MAX_ARTICLES_PER_SOURCE};
use crate::error::Result;
use serde::Deserialize;

#[derive(Debug, Clone)]
pub(crate) struct DiscoveredSourceMeta {
    pub name: String,
    pub full_name: Option<String>,
    pub icon_url: Option<String>,
}

pub(crate) fn append_page_query(url: &str) -> String {
    if url.contains("page=") {
        url.to_string()
    } else if url.contains('?') {
        format!("{url}&page=1&pageSize={MAX_ARTICLES_PER_SOURCE}")
    } else {
        format!("{url}?page=1&pageSize={MAX_ARTICLES_PER_SOURCE}")
    }
}

#[derive(Deserialize)]
struct CommunityJsonResp {
    #[serde(default)]
    posts: Vec<CommunityPost>,
    #[serde(default, rename = "sourceInfo")]
    source_info: Option<CommunitySourceMeta>,
}

#[derive(Deserialize)]
struct CommunitySourceMeta {
    #[serde(default)]
    name: String,
    #[serde(default, rename = "fullName")]
    full_name: String,
    #[serde(default, rename = "iconSrc")]
    icon_src: String,
}

#[derive(Deserialize)]
struct CommunityPost {
    #[serde(default)]
    id: serde_json::Value,
    #[serde(default)]
    title: String,
    #[serde(default, rename = "abstract")]
    abstract_html: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    link: String,
    #[serde(default, rename = "createAt")]
    create_at: String,
    #[serde(default, rename = "updateAt")]
    update_at: String,
    #[serde(default)]
    keywords: String,
    #[serde(default, rename = "imageSrc")]
    image_src: Option<serde_json::Value>,
    #[serde(default)]
    source: Option<CommunitySourceMeta>,
}

fn extract_community_image(v: &Option<serde_json::Value>) -> Option<String> {
    let val = v.as_ref()?;
    let raw = match val {
        serde_json::Value::String(s) => s.as_str(),
        serde_json::Value::Array(arr) => arr.first()?.as_str()?,
        _ => return None,
    };
    let trimmed = raw.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        Some(trimmed.to_string())
    } else {
        None
    }
}

pub(crate) fn parse_community_json(
    json: &str,
    source_id: &str,
    fallback_source_name: &str,
) -> Result<(Vec<NewsArticle>, Option<DiscoveredSourceMeta>)> {
    let resp: CommunityJsonResp = serde_json::from_str(json)?;
    let meta_src = resp
        .source_info
        .as_ref()
        .or_else(|| resp.posts.first().and_then(|p| p.source.as_ref()));
    let discovered = meta_src.map(|m| DiscoveredSourceMeta {
        name: m.name.trim().to_string(),
        full_name: (!m.full_name.trim().is_empty()).then(|| m.full_name.trim().to_string()),
        icon_url: (m.icon_src.trim().starts_with("https://") || m.icon_src.trim().starts_with("http://"))
            .then(|| m.icon_src.trim().to_string()),
    });
    let resolved_name = discovered
        .as_ref()
        .map(|m| m.name.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_source_name);

    let mut out = Vec::new();
    for post in resp.posts.into_iter().take(MAX_ARTICLES_PER_SOURCE) {
        let title = collapse_whitespace(&decode_entities(&post.title));
        if title.is_empty() {
            continue;
        }
        let raw_id = match &post.id {
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::String(s) if !s.trim().is_empty() => s.trim().to_string(),
            _ => if !post.link.is_empty() { post.link.clone() } else { title.clone() },
        };
        let raw_date = if !post.create_at.trim().is_empty() {
            &post.create_at
        } else {
            &post.update_at
        };
        let published_ts = parse_timestamp(raw_date);
        let published_at = format_date_short(raw_date, published_ts);
        let body_src = if !post.content.trim().is_empty() {
            &post.content
        } else {
            &post.abstract_html
        };
        let body_markdown = html_to_markdown(body_src, None);
        let summary_md = html_to_markdown(&post.abstract_html, None);
        let summary = truncate_chars(
            &plain_summary_from_markdown(if summary_md.is_empty() { &body_markdown } else { &summary_md }),
            160,
        );
        let category = post
            .keywords
            .split([',', '，'])
            .map(str::trim)
            .find(|s| !s.is_empty())
            .unwrap_or(resolved_name)
            .to_string();
        let post_source_name = post
            .source
            .as_ref()
            .map(|s| s.name.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(resolved_name);

        out.push(NewsArticle {
            id: raw_id,
            source_id: source_id.into(),
            source_name: post_source_name.into(),
            category,
            title,
            summary,
            body_markdown,
            cover_url: extract_community_image(&post.image_src),
            url: post.link.trim().to_string(),
            published_at,
            published_ts,
        });
    }
    Ok((out, discovered))
}
