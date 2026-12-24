//! Minecraft 多源新闻聚合调度与缓存（Mojang 官方 / Java 更新日志 / Fabric / NeoForge / Modrinth / 自定义 RSS & 社区 JSON）。
//! 遵循 MIT clean-room 规范：仅消费公开官方 JSON 与标准 RSS/Atom/社区协议，无 UI 依赖。

mod community;
mod feed_xml;
mod html_md;
mod mojang;

pub use feed_xml::parse_rss_or_atom;
pub use html_md::html_to_markdown;
pub use mojang::{parse_mojang_news, parse_mojang_patch_notes};

use crate::config::{AppConfig, CustomNewsFeed};
use crate::error::Result;
use community::{append_page_query, parse_community_json, DiscoveredSourceMeta};
use futures::future::join_all;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use time::format_description::well_known::{Rfc2822, Rfc3339};
use time::{Date, OffsetDateTime, PrimitiveDateTime};

pub(crate) const MOJANG_CONTENT_BASE: &str = "https://launchercontent.mojang.com";
const MOJANG_NEWS_URL: &str = "https://launchercontent.mojang.com/v2/news.json";
const MOJANG_PATCH_URL: &str = "https://launchercontent.mojang.com/v2/javaPatchNotes.json";
const FABRIC_FEED_URL: &str = "https://fabricmc.net/feed.xml";
const NEOFORGE_FEED_URL: &str = "https://neoforged.net/news/index.xml";
const MODRINTH_FEED_URL: &str = "https://modrinth.com/news/feed/rss.xml";

const NEWS_CACHE_TTL_SECS: u64 = 1800;
const SOURCE_TIMEOUT_SECS: u64 = 12;
pub(crate) const MAX_ARTICLES_PER_SOURCE: usize = 25;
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
        let enabled = !disabled.contains(id.as_str());
        list.push(NewsSourceInfo {
            id,
            name,
            url: url.to_string(),
            builtin: false,
            enabled,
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
                errors.push(format!("{src_name}：{err}"));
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
    let text = if resp.status() == reqwest::StatusCode::BAD_REQUEST && !src.url.contains("page=") {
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
        return Ok((items, meta));
    }

    Ok((parse_rss_or_atom(trimmed, &src.id, &src.name)?, None))
}

/// 基于 `time` crate 解析 RFC 3339 / RFC 2822 / 本地无时区 ISO / 纯 `YYYY-MM-DD` 日期。
pub(crate) fn parse_timestamp(raw: &str) -> i64 {
    let s = raw.trim();
    if s.is_empty() {
        return 0;
    }
    if let Ok(dt) = OffsetDateTime::parse(s, &Rfc3339) {
        return dt.unix_timestamp();
    }
    if let Ok(dt) = OffsetDateTime::parse(s, &Rfc2822) {
        return dt.unix_timestamp();
    }
    if let Ok(fmt) = time::format_description::parse_borrowed::<2>("[year]-[month]-[day]T[hour]:[minute]:[second]") {
        if let Ok(dt) = PrimitiveDateTime::parse(s, &fmt) {
            return dt.assume_utc().unix_timestamp();
        }
    }
    if let Ok(fmt) = time::format_description::parse_borrowed::<2>("[year]-[month]-[day]") {
        if let Ok(d) = Date::parse(s.get(..10).unwrap_or(s), &fmt) {
            return d.midnight().assume_utc().unix_timestamp();
        }
    }
    0
}

pub(crate) fn format_date_short(raw: &str, ts: i64) -> String {
    if ts > 0 {
        if let Ok(dt) = OffsetDateTime::from_unix_timestamp(ts) {
            if let Ok(fmt) = time::format_description::parse_borrowed::<2>("[year]-[month]-[day]") {
                if let Ok(formatted) = dt.format(&fmt) {
                    return formatted;
                }
            }
        }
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
    fn parses_community_article_json_protocol_and_normalized_disabled_id() {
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

        let mut cfg = AppConfig::default();
        cfg.news_custom_feeds.push(CustomNewsFeed {
            id: "  c1  ".into(),
            name: "Test".into(),
            url: "https://example.com/feed".into(),
        });
        cfg.news_disabled_sources.push("c1".into());
        let list = build_source_list(&cfg);
        let c1 = list.iter().find(|s| s.id == "c1").unwrap();
        assert!(!c1.enabled);
    }
}
