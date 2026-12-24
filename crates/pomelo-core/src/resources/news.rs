//! Minecraft 多源新闻聚合（Mojang 官方新闻 / Java 更新日志 / Fabric / NeoForge / Modrinth / 自定义 RSS & Atom）。
//! 遵循 MIT clean-room 规范：仅消费公开官方 JSON 与标准 RSS/Atom 订阅源，无 UI 依赖。

use crate::config::{AppConfig, CustomNewsFeed};
use crate::error::{PomeloError, Result};
use futures::future::join_all;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MOJANG_CONTENT_BASE: &str = "https://launchercontent.mojang.com";
const MOJANG_NEWS_URL: &str = "https://launchercontent.mojang.com/v2/news.json";
const MOJANG_PATCH_URL: &str = "https://launchercontent.mojang.com/v2/javaPatchNotes.json";
const FABRIC_FEED_URL: &str = "https://fabricmc.net/feed.xml";
const NEOFORGE_FEED_URL: &str = "https://neoforged.net/news/index.xml";
const MODRINTH_FEED_URL: &str = "https://modrinth.com/news/feed/rss.xml";

const NEWS_CACHE_TTL_SECS: u64 = 1800;
const SOURCE_TIMEOUT_SECS: u64 = 12;
const MAX_ARTICLES_PER_SOURCE: usize = 25;
const MAX_TOTAL_ARTICLES: usize = 120;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewsSourceInfo {
    pub id: String,
    pub name: String,
    pub url: String,
    pub builtin: bool,
    pub enabled: bool,
    #[serde(default)]
    pub full_name: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub online: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewsArticle {
    pub id: String,
    pub source_id: String,
    pub source_name: String,
    pub category: String,
    pub title: String,
    pub summary: String,
    pub body_markdown: String,
    pub cover_url: Option<String>,
    pub url: String,
    pub published_at: String,
    pub published_ts: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewsFeedResult {
    pub articles: Vec<NewsArticle>,
    pub sources: Vec<NewsSourceInfo>,
    pub fetched_at: u64,
    pub from_cache: bool,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedNewsFile {
    fingerprint: String,
    result: NewsFeedResult,
}

pub fn builtin_sources() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("mojang_news", "Minecraft 官方新闻", MOJANG_NEWS_URL),
        ("mojang_patch", "Java 版更新日志", MOJANG_PATCH_URL),
        ("fabric", "Fabric 博客", FABRIC_FEED_URL),
        ("neoforge", "NeoForge 新闻", NEOFORGE_FEED_URL),
        ("modrinth", "Modrinth 博客", MODRINTH_FEED_URL),
    ]
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn cache_path(data_root: &Path) -> PathBuf {
    data_root.join("cache").join("news.json")
}

fn config_fingerprint(cfg: &AppConfig) -> String {
    let mut disabled = cfg.news_disabled_sources.clone();
    disabled.sort();
    let custom: Vec<String> = cfg
        .news_custom_feeds
        .iter()
        .map(|f| format!("{}|{}|{}", f.id.trim(), f.name.trim(), f.url.trim()))
        .collect();
    format!("d={};c={}", disabled.join(","), custom.join(","))
}

fn build_source_list(cfg: &AppConfig) -> Vec<NewsSourceInfo> {
    let disabled: HashSet<&str> = cfg.news_disabled_sources.iter().map(String::as_str).collect();
    let mut list: Vec<NewsSourceInfo> = builtin_sources()
        .into_iter()
        .map(|(id, name, url)| NewsSourceInfo {
            id: id.into(),
            name: name.into(),
            url: url.into(),
            builtin: true,
            enabled: !disabled.contains(id),
            full_name: None,
            icon_url: None,
            online: None,
        })
        .collect();
    for f in &cfg.news_custom_feeds {
        let url = f.url.trim();
        if !url.starts_with("https://") && !url.starts_with("http://") {
            continue;
        }
        let id = if f.id.trim().is_empty() {
            format!("custom-{}", list.len())
        } else {
            f.id.trim().to_string()
        };
        let name = if f.name.trim().is_empty() {
            url.to_string()
        } else {
            f.name.trim().to_string()
        };
        list.push(NewsSourceInfo {
            id,
            name,
            url: url.to_string(),
            builtin: false,
            enabled: !disabled.contains(f.id.as_str()),
            full_name: None,
            icon_url: None,
            online: None,
        });
    }
    list
}

/// 并发拉取所有已启用新闻源；支持 30 分钟磁盘缓存与单源失败隔离。
pub async fn fetch_news(
    data_root: &Path,
    cfg: &AppConfig,
    force_refresh: bool,
) -> Result<NewsFeedResult> {
    let fp = config_fingerprint(cfg);
    let path = cache_path(data_root);
    let now = now_secs();

    if !force_refresh {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(cached) = serde_json::from_str::<CachedNewsFile>(&raw) {
                if cached.fingerprint == fp
                    && now.saturating_sub(cached.result.fetched_at) < NEWS_CACHE_TTL_SECS
                {
                    let mut res = cached.result;
                    res.from_cache = true;
                    return Ok(res);
                }
            }
        }
    }

    let mut sources = build_source_list(cfg);
    let client = crate::shared_http_client()?;
    let tasks = sources
        .iter()
        .filter(|s| s.enabled)
        .cloned()
        .map(|src| {
            let cli = client.clone();
            async move {
                let res = tokio::time::timeout(
                    Duration::from_secs(SOURCE_TIMEOUT_SECS),
                    fetch_single_source(&cli, &src),
                )
                .await;
                match res {
                    Ok(Ok(fetched)) => (src.id, src.name, Ok(fetched)),
                    Ok(Err(e)) => (src.id, src.name, Err(e.to_string())),
                    Err(_) => (src.id, src.name, Err("请求超时".into())),
                }
            }
        });

    let outcomes = join_all(tasks).await;
    let mut articles = Vec::new();
    let mut errors = Vec::new();
    let mut seen = HashSet::new();

    for (src_id, src_name, outcome) in outcomes {
        match outcome {
            Ok((items, meta)) => {
                if let Some(info) = sources.iter_mut().find(|s| s.id == src_id) {
                    info.online = Some(true);
                    if let Some(m) = meta {
                        if !info.builtin && !m.name.is_empty() && (info.name == info.url || info.name.contains('.')) {
                            info.name = m.name;
                        }
                        if m.full_name.is_some() {
                            info.full_name = m.full_name;
                        }
                        if m.icon_url.is_some() {
                            info.icon_url = m.icon_url;
                        }
                    }
                }
                for art in items {
                    let key = format!("{}:{}", art.source_id, art.id);
                    if seen.insert(key) {
                        articles.push(art);
                    }
                }
            }
            Err(err) => {
                if let Some(info) = sources.iter_mut().find(|s| s.id == src_id) {
                    info.online = Some(false);
                }
                errors.push(format!("{}：{}", src_name, err));
            }
        }
    }

    articles.sort_by(|a, b| {
        b.published_ts
            .cmp(&a.published_ts)
            .then_with(|| a.title.cmp(&b.title))
    });
    articles.truncate(MAX_TOTAL_ARTICLES);

    let result = NewsFeedResult {
        articles,
        sources,
        fetched_at: now,
        from_cache: false,
        errors,
    };

    if !result.articles.is_empty() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let payload = CachedNewsFile {
            fingerprint: fp,
            result: result.clone(),
        };
        if let Ok(bytes) = serde_json::to_vec(&payload) {
            let _ = std::fs::write(&path, bytes);
        }
    }

    Ok(result)
}

#[derive(Debug, Clone)]
struct DiscoveredSourceMeta {
    name: String,
    full_name: Option<String>,
    icon_url: Option<String>,
}

fn append_page_query(url: &str) -> String {
    if url.contains("page=") {
        url.to_string()
    } else if url.contains('?') {
        format!("{url}&page=1&pageSize={MAX_ARTICLES_PER_SOURCE}")
    } else {
        format!("{url}?page=1&pageSize={MAX_ARTICLES_PER_SOURCE}")
    }
}

async fn fetch_single_source(
    client: &reqwest::Client,
    src: &NewsSourceInfo,
) -> Result<(Vec<NewsArticle>, Option<DiscoveredSourceMeta>)> {
    let accept = "application/json, application/rss+xml, application/atom+xml, application/xml, text/xml;q=0.9, */*;q=0.8";
    if src.id == "mojang_news" {
        let text = client.get(&src.url).header("Accept", accept).send().await?.error_for_status()?.text().await?;
        return Ok((parse_mojang_news(&text, &src.id, &src.name)?, None));
    }
    if src.id == "mojang_patch" {
        let text = client.get(&src.url).header("Accept", accept).send().await?.error_for_status()?.text().await?;
        return Ok((parse_mojang_patch_notes(&text, &src.id, &src.name)?, None));
    }

    let resp = client.get(&src.url).header("Accept", accept).send().await?;
    let mut text = if resp.status() == reqwest::StatusCode::BAD_REQUEST && !src.url.contains("page=") {
        // 兼容公开社区文章 JSON 协议（需分页参数 page=1&pageSize=...）
        let paged = append_page_query(&src.url);
        client.get(&paged).header("Accept", accept).send().await?.error_for_status()?.text().await?
    } else {
        resp.error_for_status()?.text().await?
    };

    let trimmed = text.trim_start_matches('\u{feff}').trim();
    if trimmed.starts_with('{') {
        let (mut items, mut meta) = parse_community_json(trimmed, &src.id, &src.name)?;
        if items.is_empty() && !src.url.contains("page=") {
            let paged = append_page_query(&src.url);
            if let Ok(r) = client.get(&paged).header("Accept", accept).send().await {
                if let Ok(ok_r) = r.error_for_status() {
                    if let Ok(paged_text) = ok_r.text().await {
                        let pt = paged_text.trim_start_matches('\u{feff}').trim();
                        if pt.starts_with('{') {
                            if let Ok((p_items, p_meta)) = parse_community_json(pt, &src.id, &src.name) {
                                if !p_items.is_empty() {
                                    items = p_items;
                                }
                                if meta.is_none() {
                                    meta = p_meta;
                                }
                            }
                        }
                    }
                }
            }
        }
        let _ = &mut text;
        return Ok((items, meta));
    }

    Ok((parse_rss_or_atom(trimmed, &src.id, &src.name)?, None))
}

/* ==================== 公开社区文章 JSON 协议解析（SJMC / MUA / JSUMC 等） ==================== */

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

fn parse_community_json(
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

/* ==================== Mojang 官方 JSON 解析 ==================== */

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

/* ==================== 标准 RSS 2.0 / Atom 1.0 解析 ==================== */

pub fn parse_rss_or_atom(xml: &str, source_id: &str, source_name: &str) -> Result<Vec<NewsArticle>> {
    let cleaned = xml.trim_start_matches('\u{feff}').trim();
    let doc = roxmltree::Document::parse(cleaned)
        .map_err(|e| PomeloError::Verify(format!("RSS/Atom XML 解析失败：{e}")))?;
    let root = doc.root_element();
    let root_name = root.tag_name().name();

    if root_name.eq_ignore_ascii_case("feed") {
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
    let tag = &rest[..end];
    extract_attr(tag, "src").filter(|u| u.starts_with("https://"))
}

/* ==================== HTML -> 安全 Markdown 清洗器 ==================== */

pub fn html_to_markdown(html: &str, base_url: Option<&str>) -> String {
    let mut out = String::with_capacity(html.len().min(8192));
    let bytes = html.as_bytes();
    let mut i = 0;
    let mut skip_tag: Option<&'static str> = None;
    let mut in_pre = false;
    let mut link_href: Option<String> = None;
    let mut link_buf = String::new();

    while i < bytes.len() {
        if bytes[i] == b'<' {
            let Some(rel_end) = html[i..].find('>') else {
                break;
            };
            let raw_tag = &html[i + 1..i + rel_end];
            i += rel_end + 1;

            let trimmed = raw_tag.trim();
            if trimmed.starts_with("!--") {
                continue;
            }
            let is_close = trimmed.starts_with('/');
            let tag_body = trimmed.trim_start_matches('/').trim_end_matches('/').trim();
            let tag_name = tag_body
                .split(|c: char| c.is_ascii_whitespace() || c == '/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();

            if let Some(skip) = skip_tag {
                if is_close && tag_name == skip {
                    skip_tag = None;
                }
                continue;
            }
            if !is_close && (tag_name == "script" || tag_name == "style") {
                skip_tag = Some(if tag_name == "script" { "script" } else { "style" });
                continue;
            }

            let target = if link_href.is_some() { &mut link_buf } else { &mut out };
            match (tag_name.as_str(), is_close) {
                ("h1", false) => push_block(target, "# "),
                ("h2", false) => push_block(target, "## "),
                ("h3", false) => push_block(target, "### "),
                ("h4" | "h5" | "h6", false) => push_block(target, "#### "),
                ("h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "div" | "section", true) => {
                    ensure_newlines(target, 2);
                }
                ("p", false) => ensure_newlines(target, 2),
                ("br", _) => target.push('\n'),
                ("hr", _) => {
                    ensure_newlines(target, 2);
                    target.push_str("---\n\n");
                }
                ("li", false) => {
                    ensure_newlines(target, 1);
                    target.push_str("- ");
                }
                ("li", true) => ensure_newlines(target, 1),
                ("ul" | "ol", true) => ensure_newlines(target, 2),
                ("blockquote", false) => {
                    ensure_newlines(target, 2);
                    target.push_str("> ");
                }
                ("blockquote", true) => ensure_newlines(target, 2),
                ("strong" | "b", _) => target.push_str("**"),
                ("em" | "i", _) => target.push('*'),
                ("pre", false) => {
                    in_pre = true;
                    ensure_newlines(target, 2);
                    target.push_str("```\n");
                }
                ("pre", true) => {
                    in_pre = false;
                    ensure_newlines(target, 1);
                    target.push_str("```\n\n");
                }
                ("code", _) if !in_pre => target.push('`'),
                ("a", false) => {
                    if let Some(href) = extract_attr(tag_body, "href")
                        .and_then(|u| resolve_safe_url(&u, base_url))
                    {
                        link_href = Some(href);
                        link_buf.clear();
                    }
                }
                ("a", true) => {
                    if let Some(href) = link_href.take() {
                        let label = collapse_whitespace(&link_buf);
                        link_buf.clear();
                        if !label.is_empty() {
                            out.push('[');
                            out.push_str(&label);
                            out.push_str("](");
                            out.push_str(&href);
                            out.push(')');
                        }
                    }
                }
                ("img", false) => {
                    if let Some(src) = extract_attr(tag_body, "src")
                        .and_then(|u| resolve_safe_url(&u, base_url))
                    {
                        let alt = extract_attr(tag_body, "alt")
                            .map(|a| collapse_whitespace(&decode_entities(&a)))
                            .unwrap_or_default();
                        ensure_newlines(target, 2);
                        target.push_str("![");
                        target.push_str(&alt);
                        target.push_str("](");
                        target.push_str(&src);
                        target.push_str(")\n\n");
                    }
                }
                _ => {}
            }
        } else {
            let next_lt = html[i..].find('<').map(|p| i + p).unwrap_or(bytes.len());
            if skip_tag.is_none() {
                let raw_text = &html[i..next_lt];
                let decoded = decode_entities(raw_text);
                let target = if link_href.is_some() { &mut link_buf } else { &mut out };
                if in_pre {
                    target.push_str(&decoded);
                } else {
                    let mut prev_space = target.ends_with([' ', '\n', '\t']);
                    for ch in decoded.chars() {
                        if ch.is_whitespace() {
                            if !prev_space {
                                target.push(' ');
                                prev_space = true;
                            }
                        } else {
                            target.push(ch);
                            prev_space = false;
                        }
                    }
                }
            }
            i = next_lt;
        }
    }

    if let Some(href) = link_href.take() {
        let label = collapse_whitespace(&link_buf);
        if !label.is_empty() {
            out.push_str(&format!("[{label}]({href})"));
        }
    }

    normalize_markdown_spacing(&out)
}

fn push_block(buf: &mut String, prefix: &str) {
    ensure_newlines(buf, 2);
    buf.push_str(prefix);
}

fn ensure_newlines(buf: &mut String, count: usize) {
    if buf.trim().is_empty() {
        return;
    }
    while buf.ends_with(' ') {
        buf.pop();
    }
    let trailing = buf.chars().rev().take_while(|&c| c == '\n').count();
    for _ in trailing..count {
        buf.push('\n');
    }
}

fn normalize_markdown_spacing(raw: &str) -> String {
    let mut lines = Vec::new();
    let mut blank_run = 0usize;
    for line in raw.replace("\r\n", "\n").lines() {
        let trimmed = line.trim_end();
        if trimmed.trim().is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !lines.is_empty() {
                lines.push(String::new());
            }
        } else {
            blank_run = 0;
            lines.push(trimmed.to_string());
        }
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

fn resolve_safe_url(raw: &str, base: Option<&str>) -> Option<String> {
    let u = decode_entities(raw.trim());
    if u.starts_with("https://") {
        Some(u)
    } else if u.starts_with('/') {
        base.map(|b| format!("{}{u}", b.trim_end_matches('/')))
    } else {
        None
    }
}

fn extract_attr(tag_body: &str, attr: &str) -> Option<String> {
    let lower = tag_body.to_ascii_lowercase();
    let needle = format!("{attr}=");
    let mut pos = 0;
    while let Some(idx) = lower[pos..].find(&needle) {
        let start = pos + idx;
        let boundary_ok = start == 0
            || tag_body.as_bytes()[start - 1].is_ascii_whitespace();
        let val_start = start + needle.len();
        if boundary_ok && val_start < tag_body.len() {
            let rest = &tag_body[val_start..];
            if let Some(q) = rest.chars().next().filter(|&c| c == '"' || c == '\'') {
                let inner = &rest[1..];
                let end = inner.find(q)?;
                return Some(inner[..end].to_string());
            } else {
                let end = rest
                    .find(|c: char| c.is_ascii_whitespace() || c == '>')
                    .unwrap_or(rest.len());
                return Some(rest[..end].to_string());
            }
        }
        pos = val_start;
    }
    None
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        if let Some(semi) = rest.find(';').filter(|&p| p <= 10) {
            let ent = &rest[1..semi];
            let replaced = match ent {
                "amp" => Some("&".to_string()),
                "lt" => Some("<".to_string()),
                "gt" => Some(">".to_string()),
                "quot" => Some("\"".to_string()),
                "apos" | "#39" => Some("'".to_string()),
                "nbsp" => Some(" ".to_string()),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                        .map(|c| c.to_string())
                }
                _ if ent.starts_with('#') => ent[1..]
                    .parse::<u32>()
                    .ok()
                    .and_then(char::from_u32)
                    .map(|c| c.to_string()),
                _ => None,
            };
            if let Some(val) = replaced {
                out.push_str(&val);
                rest = &rest[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

/* ==================== 日期与摘要工具 ==================== */

fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn plain_summary_from_markdown(md: &str) -> String {
    let mut parts = Vec::new();
    for line in md.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("![")
            || trimmed.starts_with("```")
            || trimmed == "---"
        {
            continue;
        }
        let clean = trimmed
            .trim_start_matches('#')
            .trim_start_matches('>')
            .trim_start_matches('-')
            .trim_start_matches('*')
            .replace("**", "")
            .replace('`', "");
        let clean = collapse_whitespace(&clean);
        if !clean.is_empty() {
            parts.push(clean);
            if parts.iter().map(String::len).sum::<usize>() > 220 {
                break;
            }
        }
    }
    parts.join(" ")
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn parse_timestamp(raw: &str) -> i64 {
    let s = raw.trim();
    if s.is_empty() {
        return 0;
    }
    // ISO 8601 / RFC 3339: YYYY-MM-DD[THH:MM:SS...]
    if s.len() >= 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-' {
        if let (Ok(y), Ok(m), Ok(d)) = (
            s[0..4].parse::<i64>(),
            s[5..7].parse::<u32>(),
            s[8..10].parse::<u32>(),
        ) {
            let (hh, mm, ss) = if s.len() >= 19 {
                (
                    s[11..13].parse::<u32>().unwrap_or(0),
                    s[14..16].parse::<u32>().unwrap_or(0),
                    s[17..19].parse::<u32>().unwrap_or(0),
                )
            } else {
                (0, 0, 0)
            };
            return ymd_hms_to_unix(y, m, d, hh, mm, ss);
        }
    }
    // RFC 2822: "Mon, 21 Dec 2026 12:34:56 GMT"
    let tokens: Vec<&str> = s.split_whitespace().collect();
    let start = if tokens.first().is_some_and(|t| t.ends_with(',')) { 1 } else { 0 };
    if tokens.len() >= start + 3 {
        if let (Ok(d), Some(m), Ok(y)) = (
            tokens[start].parse::<u32>(),
            parse_month_abbr(tokens[start + 1]),
            tokens[start + 2].parse::<i64>(),
        ) {
            let (hh, mm, ss) = tokens
                .get(start + 3)
                .map(|t| {
                    let p: Vec<&str> = t.split(':').collect();
                    (
                        p.first().and_then(|v| v.parse().ok()).unwrap_or(0),
                        p.get(1).and_then(|v| v.parse().ok()).unwrap_or(0),
                        p.get(2).and_then(|v| v.parse().ok()).unwrap_or(0),
                    )
                })
                .unwrap_or((0, 0, 0));
            return ymd_hms_to_unix(y, m, d, hh, mm, ss);
        }
    }
    0
}

fn parse_month_abbr(m: &str) -> Option<u32> {
    match m.get(..3)?.to_ascii_lowercase().as_str() {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

/// Howard Hinnant civil-from-days / days-from-civil 算法（精确到秒）。
fn ymd_hms_to_unix(year: i64, month: u32, day: u32, hh: u32, mm: u32, ss: u32) -> i64 {
    let m = month as i64;
    let d = day as i64;
    let y = year - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    days * 86400 + (hh as i64) * 3600 + (mm as i64) * 60 + (ss as i64)
}

fn format_date_short(raw: &str, ts: i64) -> String {
    if ts > 0 {
        let z = ts / 86400 + 719468;
        let era = if z >= 0 { z } else { z - 146096 } / 146097;
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = mp + if mp < 10 { 3 } else { -9 };
        let y = y + if m <= 2 { 1 } else { 0 };
        return format!("{y:04}-{m:02}-{d:02}");
    }
    raw.trim().chars().take(10).collect()
}

pub fn sanitize_custom_feeds(feeds: Vec<CustomNewsFeed>) -> Vec<CustomNewsFeed> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for f in feeds {
        let url = f.url.trim().to_string();
        if (!url.starts_with("https://") && !url.starts_with("http://")) || !seen.insert(url.clone()) {
            continue;
        }
        let name = f.name.trim().to_string();
        let id = if f.id.trim().is_empty() {
            format!("custom-{}", out.len() + 1)
        } else {
            f.id.trim().to_string()
        };
        out.push(CustomNewsFeed {
            id,
            name: if name.is_empty() { url.clone() } else { name },
            url,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mojang_news_and_patch_notes() {
        let news_json = r#"{
            "entries": [{
                "id": "n1",
                "title": "Spring Drop Released",
                "category": "Minecraft: Java Edition",
                "date": "2026-03-25",
                "text": "Explore new biomes and mobs.",
                "readMoreLink": "https://www.minecraft.net/en-us/article/spring-drop",
                "newsPageImage": { "url": "/images/spring.jpg" }
            }]
        }"#;
        let items = parse_mojang_news(news_json, "mojang_news", "Minecraft 官方新闻").unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].cover_url.as_deref(), Some("https://launchercontent.mojang.com/images/spring.jpg"));
        assert_eq!(items[0].published_at, "2026-03-25");

        let patch_json = r#"{
            "entries": [{
                "id": "p1",
                "title": "Minecraft Java Edition 1.21.5",
                "version": "1.21.5",
                "type": "release",
                "date": "2026-03-25T14:00:00Z",
                "body": "<h2>Changes</h2><p>Added <strong>new</strong> blocks.</p><script>alert(1)</script><ul><li>Item A</li></ul>"
            }]
        }"#;
        let patches = parse_mojang_patch_notes(patch_json, "mojang_patch", "Java 版更新日志").unwrap();
        assert_eq!(patches.len(), 1);
        assert_eq!(patches[0].category, "正式版");
        assert!(patches[0].body_markdown.contains("## Changes"));
        assert!(patches[0].body_markdown.contains("**new**"));
        assert!(!patches[0].body_markdown.contains("alert(1)"));
    }

    #[test]
    fn parses_rss_and_atom_feeds() {
        let rss = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0"><channel><title>NeoForge</title>
            <item>
                <title>NeoForge 21.4 &amp; More</title>
                <link>https://neoforged.net/news/21.4/</link>
                <pubDate>Mon, 21 Dec 2026 10:00:00 GMT</pubDate>
                <description><![CDATA[<p>Hello <a href="https://neoforged.net">world</a></p><img src="https://neoforged.net/cover.png" alt="cover"/>]]></description>
            </item>
        </channel></rss>"#;
        let rss_items = parse_rss_or_atom(rss, "neoforge", "NeoForge 新闻").unwrap();
        assert_eq!(rss_items.len(), 1);
        assert_eq!(rss_items[0].title, "NeoForge 21.4 & More");
        assert_eq!(rss_items[0].published_at, "2026-12-21");
        assert_eq!(rss_items[0].cover_url.as_deref(), Some("https://neoforged.net/cover.png"));
        assert!(rss_items[0].body_markdown.contains("[world](https://neoforged.net)"));

        let atom = r#"<?xml version="1.0" encoding="utf-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
            <entry>
                <id>tag:fabricmc.net,2026:1</id>
                <title>Fabric for 1.21.5</title>
                <link rel="alternate" href="https://fabricmc.net/2026/03/25/1215.html"/>
                <published>2026-03-25T12:00:00Z</published>
                <content type="html">&lt;p&gt;Fabric is ready.&lt;/p&gt;</content>
            </entry>
        </feed>"#;
        let atom_items = parse_rss_or_atom(atom, "fabric", "Fabric 博客").unwrap();
        assert_eq!(atom_items.len(), 1);
        assert_eq!(atom_items[0].title, "Fabric for 1.21.5");
        assert_eq!(atom_items[0].url, "https://fabricmc.net/2026/03/25/1215.html");
        assert_eq!(atom_items[0].published_at, "2026-03-25");
    }

    #[test]
    fn parses_community_article_json_protocol() {
        assert_eq!(
            append_page_query("https://mc.sjtu.cn/api-sjmcl/article"),
            "https://mc.sjtu.cn/api-sjmcl/article?page=1&pageSize=25"
        );
        assert_eq!(
            append_page_query("https://api.jsumc.fun/sjmcl?type=tribee&src=535"),
            "https://api.jsumc.fun/sjmcl?type=tribee&src=535&page=1&pageSize=25"
        );

        let sample = r#"{
            "next": 2682,
            "posts": [{
                "id": 3303,
                "title": "正交方圆 第3、4期",
                "abstract": "<p>上海交通大学 Minecraft 社社刊发布。</p>",
                "createAt": "2026-12-11T21:43:12",
                "link": "https://mc.sjtu.cn/2026/12/11/journal3_4/",
                "imageSrc": ["https://mc.sjtu.cn/cover.jpg", 1200, 1697],
                "keywords": "上海交通大学,社刊",
                "source": {
                    "name": "SJMC",
                    "fullName": "上海交通大学 Minecraft 社",
                    "iconSrc": "https://mc.sjtu.cn/icon.png"
                }
            }]
        }"#;
        let (items, meta) = parse_community_json(sample, "custom-1", "mc.sjtu.cn").unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "正交方圆 第3、4期");
        assert_eq!(items[0].source_name, "SJMC");
        assert_eq!(items[0].cover_url.as_deref(), Some("https://mc.sjtu.cn/cover.jpg"));
        assert_eq!(items[0].published_at, "2026-12-11");
        let meta = meta.unwrap();
        assert_eq!(meta.name, "SJMC");
        assert_eq!(meta.full_name.as_deref(), Some("上海交通大学 Minecraft 社"));
        assert_eq!(meta.icon_url.as_deref(), Some("https://mc.sjtu.cn/icon.png"));
    }
}
