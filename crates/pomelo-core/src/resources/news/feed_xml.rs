//! 标准 RSS 2.0 / Atom 1.0 XML 订阅源解析（基于零依赖 `roxmltree`）。

use super::html_md::{
    collapse_whitespace, decode_entities, extract_attr, html_to_markdown,
    plain_summary_from_markdown, truncate_chars,
};
use super::{format_date_short, parse_timestamp, NewsArticle, MAX_ARTICLES_PER_SOURCE};
use crate::error::{PomeloError, Result};

pub fn parse_rss_or_atom(xml: &str, source_id: &str, source_name: &str) -> Result<Vec<NewsArticle>> {
    let cleaned = xml.trim_start_matches('\u{feff}').trim();
    let doc = roxmltree::Document::parse(cleaned)
        .map_err(|e| PomeloError::Verify(format!("RSS/Atom XML 解析失败：{e}")))?;
    let root = doc.root_element();
    if root.tag_name().name().eq_ignore_ascii_case("feed") {
        Ok(parse_atom_feed(root, source_id, source_name))
    } else {
        Ok(parse_rss_feed(root, source_id, source_name))
    }
}

fn child_text<'a>(node: roxmltree::Node<'a, 'a>, names: &[&str]) -> Option<String> {
    node.children()
        .filter(|n| n.is_element())
        .find(|n| names.iter().any(|wanted| n.tag_name().name().eq_ignore_ascii_case(wanted)))
        .and_then(|n| {
            let mut buf = String::new();
            for c in n.descendants().filter(|d| d.is_text()) {
                if let Some(t) = c.text() {
                    buf.push_str(t);
                }
            }
            let t = buf.trim();
            (!t.is_empty()).then(|| t.to_string())
        })
}

fn parse_rss_feed(
    root: roxmltree::Node<'_, '_>,
    source_id: &str,
    source_name: &str,
) -> Vec<NewsArticle> {
    let mut out = Vec::new();
    for item in root
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("item"))
        .take(MAX_ARTICLES_PER_SOURCE)
    {
        let title = match child_text(item, &["title"]) {
            Some(t) => decode_entities(&t),
            None => continue,
        };
        let url = child_text(item, &["link"])
            .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
            .unwrap_or_default();
        let id = child_text(item, &["guid"]).unwrap_or_else(|| {
            if !url.is_empty() { url.clone() } else { title.clone() }
        });
        let raw_date = child_text(item, &["pubDate", "date", "published"]).unwrap_or_default();
        let published_ts = parse_timestamp(&raw_date);
        let published_at = format_date_short(&raw_date, published_ts);
        let category = child_text(item, &["category"]).unwrap_or_else(|| source_name.into());

        let content_html = child_text(item, &["encoded", "content", "description"]).unwrap_or_default();
        let desc_html = child_text(item, &["description"]).unwrap_or_default();
        let cover_url = find_feed_image(item, &content_html);
        let body_markdown = html_to_markdown(&content_html, None);
        let summary_md = if !desc_html.is_empty() && desc_html.len() < content_html.len() {
            html_to_markdown(&desc_html, None)
        } else {
            body_markdown.clone()
        };
        let summary = truncate_chars(&plain_summary_from_markdown(&summary_md), 160);

        out.push(NewsArticle {
            id,
            source_id: source_id.into(),
            source_name: source_name.into(),
            category,
            title: collapse_whitespace(&title),
            summary,
            body_markdown,
            cover_url,
            url,
            published_at,
            published_ts,
        });
    }
    out
}

fn parse_atom_feed(
    root: roxmltree::Node<'_, '_>,
    source_id: &str,
    source_name: &str,
) -> Vec<NewsArticle> {
    let mut out = Vec::new();
    for entry in root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("entry"))
        .take(MAX_ARTICLES_PER_SOURCE)
    {
        let title = match child_text(entry, &["title"]) {
            Some(t) => decode_entities(&t),
            None => continue,
        };
        let url = entry
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("link"))
            .find_map(|n| {
                let rel = n.attribute("rel").unwrap_or("alternate");
                let href = n.attribute("href")?;
                if (rel == "alternate" || rel.is_empty())
                    && (href.starts_with("https://") || href.starts_with("http://"))
                {
                    Some(href.to_string())
                } else {
                    None
                }
            })
            .unwrap_or_default();
        let id = child_text(entry, &["id"]).unwrap_or_else(|| {
            if !url.is_empty() { url.clone() } else { title.clone() }
        });
        let raw_date = child_text(entry, &["published", "updated"]).unwrap_or_default();
        let published_ts = parse_timestamp(&raw_date);
        let published_at = format_date_short(&raw_date, published_ts);
        let category = entry
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("category"))
            .find_map(|n| n.attribute("label").or_else(|| n.attribute("term")))
            .map(str::to_string)
            .unwrap_or_else(|| source_name.into());

        let content_html = child_text(entry, &["content", "summary"]).unwrap_or_default();
        let summary_html = child_text(entry, &["summary"]).unwrap_or_default();
        let cover_url = find_feed_image(entry, &content_html);
        let body_markdown = html_to_markdown(&content_html, None);
        let summary_md = if !summary_html.is_empty() {
            html_to_markdown(&summary_html, None)
        } else {
            body_markdown.clone()
        };
        let summary = truncate_chars(&plain_summary_from_markdown(&summary_md), 160);

        out.push(NewsArticle {
            id,
            source_id: source_id.into(),
            source_name: source_name.into(),
            category,
            title: collapse_whitespace(&title),
            summary,
            body_markdown,
            cover_url,
            url,
            published_at,
            published_ts,
        });
    }
    out
}

fn find_feed_image(node: roxmltree::Node<'_, '_>, html: &str) -> Option<String> {
    for child in node.children().filter(|n| n.is_element()) {
        let name = child.tag_name().name();
        if name.eq_ignore_ascii_case("enclosure")
            || name.eq_ignore_ascii_case("content")
            || name.eq_ignore_ascii_case("thumbnail")
        {
            if let Some(url) = child.attribute("url") {
                let mime = child.attribute("type").unwrap_or("");
                if url.starts_with("https://")
                    && (mime.is_empty()
                        || mime.starts_with("image/")
                        || name.eq_ignore_ascii_case("thumbnail"))
                {
                    return Some(url.to_string());
                }
            }
        }
    }
    extract_first_img_src(html)
}

fn extract_first_img_src(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let img_idx = lower.find("<img")?;
    let rest = &html[img_idx..];
    let end = rest.find('>')?;
    extract_attr(&rest[..end], "src").filter(|u| u.starts_with("https://"))
}
