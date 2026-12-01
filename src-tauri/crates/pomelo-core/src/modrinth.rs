//! Modrinth 开放 API：项目版本查询与文件下载信息（无需 API key）。

use crate::error::{PomeloError, Result};
use serde::Deserialize;
use std::collections::HashMap;

pub const MODRINTH_API: &str = "https://api.modrinth.com/v2";

#[derive(Debug, Clone, Deserialize)]
pub struct ModrinthFile {
    pub url: String,
    pub filename: String,
    #[serde(default)]
    pub primary: bool,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub hashes: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModrinthVersion {
    pub id: String,
    #[serde(default)]
    pub project_id: String,
    #[serde(default)]
    pub name: String,
    pub version_number: String,
    pub files: Vec<ModrinthFile>,
    #[serde(default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub loaders: Vec<String>,
    #[serde(rename = "version_type", default)]
    pub version_type: String,
    #[serde(rename = "date_published", default)]
    pub date_published: String,
    #[serde(default)]
    pub dependencies: Vec<ModDependency>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModDependency {
    pub project_id: String,
    #[serde(default)]
    pub dependency_type: String,
}

impl ModrinthVersion {
    pub fn primary_file(&self) -> Option<&ModrinthFile> {
        self.files.iter().find(|f| f.primary).or_else(|| self.files.first())
    }
}

fn client() -> Result<reqwest::Client> {
    crate::http_client(reqwest::Client::builder()
        .user_agent("PomeloLauncher/0.1 (+https://github.com/youziawa/PomeloLauncher)")
        .timeout(std::time::Duration::from_secs(30)))
        .build()
        .map_err(PomeloError::Http)
}

/// 列出项目版本。`game_version` / `loader` 为空则不过滤。最多返回 80 条，新的在前。
pub async fn list_versions(
    slug: &str,
    game_version: Option<&str>,
    loader: Option<&str>,
) -> Result<Vec<ModrinthVersion>> {
    let list = fetch_versions(slug, game_version, loader).await?;
    Ok(list.into_iter().take(80).collect())
}

pub async fn version_by_id(id: &str) -> Result<ModrinthVersion> {
    let url = format!("{}/version/{}", MODRINTH_API, id);
    let resp = client()?.get(&url).send().await?.error_for_status()?;
    Ok(resp.json().await?)
}

async fn fetch_versions(
    slug: &str,
    game_version: Option<&str>,
    loader: Option<&str>,
) -> Result<Vec<ModrinthVersion>> {
    let mut url = format!("{}/project/{}/version", MODRINTH_API, slug);
    let mut params: Vec<String> = Vec::new();
    if let Some(gv) = game_version.filter(|s| !s.is_empty()) {
        params.push(format!("game_versions=[\"{}\"]", gv));
    }
    if let Some(l) = loader.filter(|s| !s.is_empty()) {
        params.push(format!("loaders=[\"{}\"]", l));
    }
    if !params.is_empty() {
        url.push('?');
        url.push_str(&params.join("&"));
    }
    let resp = client()?.get(&url).send().await?.error_for_status()?;
    Ok(resp.json().await?)
}

/// 查询项目兼容指定 MC 版本/加载器的最新版本（列表第一项）
pub async fn latest_version(
    slug: &str,
    game_version: Option<&str>,
    loader: Option<&str>,
) -> Result<ModrinthVersion> {
    let list = fetch_versions(slug, game_version, loader).await?;
    list.into_iter()
        .next()
        .ok_or_else(|| PomeloError::NotFound(format!("{} 没有兼容 {} 的版本", slug, game_version.unwrap_or("任意"))))
}

#[derive(Debug, Clone)]
pub struct RequiredProject {
    pub project_id: String,
    pub slug: String,
    pub title: String,
}

/// 某个版本声明的 required 前置，换成可安装的项目 slug。
pub async fn required_projects(version_id: &str) -> Result<Vec<RequiredProject>> {
    let version = version_by_id(version_id).await?;
    let ids: Vec<String> = version
        .dependencies
        .into_iter()
        .filter(|d| d.dependency_type == "required" && !d.project_id.is_empty())
        .map(|d| d.project_id)
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let packed = serde_json::to_string(&ids)?;
    let resp = client()?
        .get(format!("{MODRINTH_API}/projects"))
        .query(&[("ids", packed)])
        .send()
        .await?
        .error_for_status()?;
    let projects: Vec<ProjectBrief> = resp.json().await?;
    Ok(projects
        .into_iter()
        .map(|p| RequiredProject {
            project_id: p.id,
            slug: p.slug,
            title: p.title,
        })
        .collect())
}

#[derive(Deserialize)]
struct ProjectBrief {
    id: String,
    slug: String,
    title: String,
}

#[derive(Debug, Clone)]
pub struct ModrinthHit {
    pub slug: String,
    pub title: String,
    pub description: String,
    pub downloads: i64,
    pub icon_url: String,
    pub project_type: String,
}

/// 站内搜索。`project_type` 为空则不限类型。
pub async fn search_projects(query: &str, project_type: Option<&str>) -> Result<Vec<ModrinthHit>> {
    let mut req = client()?.get(format!("{MODRINTH_API}/search")).query(&[("limit", "24"), ("query", query.trim())]);
    if let Some(kind) = project_type.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.query(&[("facets", format!("[[\"project_type:{kind}\"]]"))]);
    }
    let resp = req.send().await?.error_for_status()?;
    let body: SearchBody = resp.json().await?;
    Ok(body.hits.into_iter().map(ModrinthHit::from).collect())
}

#[derive(Deserialize)]
struct SearchBody {
    hits: Vec<SearchHit>,
}

#[derive(Deserialize)]
struct SearchHit {
    slug: String,
    title: String,
    description: String,
    downloads: i64,
    #[serde(default)]
    icon_url: String,
    #[serde(default)]
    project_type: String,
}

impl From<SearchHit> for ModrinthHit {
    fn from(h: SearchHit) -> Self {
        Self {
            slug: h.slug,
            title: h.title,
            description: h.description,
            downloads: h.downloads,
            icon_url: h.icon_url,
            project_type: h.project_type,
        }
    }
}

/// 批量按本地模组 SHA1 检查 Modrinth 是否有新版可用（POST /v2/version_files/update）。
pub async fn check_updates(
    hashes: &[String],
    game_version: &str,
    loader: Option<&str>,
) -> Result<HashMap<String, ModrinthVersion>> {
    if hashes.is_empty() {
        return Ok(HashMap::new());
    }
    let loaders: Vec<&str> = loader
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("vanilla"))
        .into_iter()
        .collect();
    let body = serde_json::json!({
        "hashes": hashes,
        "algorithm": "sha1",
        "loaders": if loaders.is_empty() { vec!["fabric", "forge", "neoforge", "quilt"] } else { loaders },
        "game_versions": [game_version],
    });
    let resp = client()?
        .post(format!("{MODRINTH_API}/version_files/update"))
        .json(&body)
        .send()
        .await?
        .error_for_status()?;
    Ok(resp.json().await?)
}

/// 批量按本地模组 SHA1 反查对应的 Modrinth 版本与所属项目 ID（POST /v2/version_files）。
pub async fn lookup_hashes(hashes: &[String]) -> Result<HashMap<String, ModrinthVersion>> {
    if hashes.is_empty() {
        return Ok(HashMap::new());
    }
    let body = serde_json::json!({
        "hashes": hashes,
        "algorithm": "sha1",
    });
    let resp = client()?
        .post(format!("{MODRINTH_API}/version_files"))
        .json(&body)
        .send()
        .await?
        .error_for_status()?;
    Ok(resp.json().await?)
}
