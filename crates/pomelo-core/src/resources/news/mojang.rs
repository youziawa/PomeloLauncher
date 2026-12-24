//! Mojang 官方 Launcher Content API 解析（news.json & javaPatchNotes.json）。

use super::html_md::{collapse_whitespace, html_to_markdown, plain_summary_from_markdown, truncate_chars};
use super::{format_date_short, parse_timestamp, NewsArticle, MAX_ARTICLES_PER_SOURCE, MOJANG_CONTENT_BASE};
use crate::error::Result;
use serde::Deserialize;

#[derive(Deserialize)]
struct MojangNewsResp {
    #[serde(default)]
    entries: Vec<MojangNewsEntry>,
}

#[derive(Deserialize)]
struct MojangNewsEntry {
    #[serde(default)]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    date: String,
    #[serde(default)]
    text: String,
    #[serde(default, rename = "readMoreLink")]
    read_more_link: String,
    #[serde(default, rename = "playPageImage")]
    play_page_image: Option<MojangImage>,
    #[serde(default, rename = "newsPageImage")]
    news_page_image: Option<MojangImage>,
}

#[derive(Deserialize)]
struct MojangImage {
    #[serde(default)]
    url: String,
}

fn absolutize_mojang_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("https://") {
        Some(trimmed.to_string())
    } else if trimmed.starts_with('/') {
        Some(format!("{MOJANG_CONTENT_BASE}{trimmed}"))
    } else {
        None
    }
}

pub fn parse_mojang_news(json: &str, source_id: &str, source_name: &str) -> Result<Vec<NewsArticle>> {
    let resp: MojangNewsResp = serde_json::from_str(json)?;
    let mut out = Vec::new();
    for entry in resp.entries.into_iter().take(MAX_ARTICLES_PER_SOURCE) {
        if entry.title.trim().is_empty() {
            continue;
        }
        let cover_url = entry
            .news_page_image
            .as_ref()
            .and_then(|i| absolutize_mojang_url(&i.url))
            .or_else(|| {
                entry
                    .play_page_image
                    .as_ref()
                    .and_then(|i| absolutize_mojang_url(&i.url))
            });
        let published_ts = parse_timestamp(&entry.date);
        let published_at = format_date_short(&entry.date, published_ts);
        let summary = collapse_whitespace(&entry.text);
        let url = if entry.read_more_link.starts_with("https://") {
            entry.read_more_link.clone()
        } else {
            "https://www.minecraft.net/articles".into()
        };
        let id = if entry.id.trim().is_empty() {
            format!("{}-{}", entry.date, entry.title)
        } else {
            entry.id
        };
        out.push(NewsArticle {
            id,
            source_id: source_id.into(),
            source_name: source_name.into(),
            category: if entry.category.trim().is_empty() {
                "News".into()
            } else {
                entry.category
            },
            title: entry.title.trim().to_string(),
            summary: truncate_chars(&summary, 160),
            body_markdown: summary,
            cover_url,
            url,
            published_at,
            published_ts,
        });
    }
    Ok(out)
}

#[derive(Deserialize)]
struct MojangPatchResp {
    #[serde(default)]
    entries: Vec<MojangPatchEntry>,
}

#[derive(Deserialize)]
struct MojangPatchEntry {
    #[serde(default)]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    version: String,
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    date: String,
    #[serde(default)]
    body: String,
    #[serde(default, rename = "shortText")]
    short_text: String,
    #[serde(default)]
    image: Option<MojangImage>,
}

pub fn parse_mojang_patch_notes(
    json: &str,
    source_id: &str,
    source_name: &str,
) -> Result<Vec<NewsArticle>> {
    let resp: MojangPatchResp = serde_json::from_str(json)?;
    let mut out = Vec::new();
    for entry in resp.entries.into_iter().take(MAX_ARTICLES_PER_SOURCE) {
        if entry.title.trim().is_empty() {
            continue;
        }
        let cover_url = entry
            .image
            .as_ref()
            .and_then(|i| absolutize_mojang_url(&i.url));
        let body_markdown = html_to_markdown(&entry.body, Some(MOJANG_CONTENT_BASE));
        let summary_src = if !entry.short_text.trim().is_empty() {
            collapse_whitespace(&entry.short_text)
        } else {
            plain_summary_from_markdown(&body_markdown)
        };
        let published_ts = parse_timestamp(&entry.date);
        let published_at = format_date_short(&entry.date, published_ts);
        let category = match entry.kind.as_str() {
            "release" => "正式版".into(),
            "snapshot" => "快照".into(),
            other if !other.is_empty() => other.into(),
            _ => "更新日志".into(),
        };
        let slug = entry.version.trim().replace('.', "-").replace(' ', "-");
        let url = if slug.is_empty() {
            "https://www.minecraft.net/en-us/articles".into()
        } else {
            format!("https://www.minecraft.net/en-us/article/minecraft-java-edition-{slug}")
        };
        let id = if entry.id.trim().is_empty() {
            format!("patch-{}", entry.version)
        } else {
            entry.id
        };
        out.push(NewsArticle {
            id,
            source_id: source_id.into(),
            source_name: source_name.into(),
            category,
            title: entry.title.trim().to_string(),
            summary: truncate_chars(&summary_src, 160),
            body_markdown,
            cover_url,
            url,
            published_at,
            published_ts,
        });
    }
    Ok(out)
}
