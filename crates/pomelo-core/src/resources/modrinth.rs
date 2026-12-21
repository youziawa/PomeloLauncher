//! Modrinth 开放 API：项目版本查询与文件下载信息（无需 API key）。

use crate::error::{PomeloError, Result};
use serde::{Deserialize, Deserializer};
use std::collections::HashMap;
use std::time::Duration;

pub const MODRINTH_API: &str = "https://api.modrinth.com/v2";

fn null_to_default<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModrinthFile {
    pub url: String,
    pub filename: String,
    #[serde(default, deserialize_with = "null_to_default")]
    pub primary: bool,
    #[serde(default, deserialize_with = "null_to_default")]
    pub size: u64,
    #[serde(default, deserialize_with = "null_to_default")]
    pub hashes: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModrinthVersion {
    pub id: String,
    #[serde(default, deserialize_with = "null_to_default")]
    pub project_id: String,
    #[serde(default, deserialize_with = "null_to_default")]
    pub name: String,
    #[serde(default, deserialize_with = "null_to_default")]
    pub version_number: String,
    #[serde(default, deserialize_with = "null_to_default")]
    pub files: Vec<ModrinthFile>,
    #[serde(default, deserialize_with = "null_to_default")]
    pub game_versions: Vec<String>,
    #[serde(default, deserialize_with = "null_to_default")]
    pub loaders: Vec<String>,
    #[serde(rename = "version_type", default, deserialize_with = "null_to_default")]
    pub version_type: String,
    #[serde(rename = "date_published", default, deserialize_with = "null_to_default")]
    pub date_published: String,
    #[serde(default, deserialize_with = "null_to_default")]
    pub dependencies: Vec<ModDependency>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModDependency {
    #[serde(default, deserialize_with = "null_to_default")]
    pub project_id: String,
    #[serde(default, deserialize_with = "null_to_default")]
    pub dependency_type: String,
}

impl ModrinthVersion {
    pub fn primary_file(&self) -> Option<&ModrinthFile> {
        self.files.iter().find(|f| f.primary).or_else(|| self.files.first())
    }
}

fn client() -> Result<reqwest::Client> {
    crate::shared_http_client()
}

/// 弹性 GET JSON：区分网络/流解码瞬断与 JSON 结构错误，瞬断时自动重试并在重试时回退 `Accept-Encoding: identity`。
async fn get_json_resilient<T: serde::de::DeserializeOwned>(
    url: &str,
    query: &[(&str, String)],
) -> Result<T> {
    let cli = client()?;
    let mut last_err: Option<PomeloError> = None;
    for attempt in 0..3usize {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(200 * attempt as u64)).await;
        }
        let mut req = cli.get(url).timeout(Duration::from_secs(20));
        if !query.is_empty() {
            req = req.query(query);
        }
        if attempt > 0 {
            req = req.header(reqwest::header::ACCEPT_ENCODING, "identity");
        }
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(PomeloError::Http(e));
                continue;
            }
        };
        let resp = match resp.error_for_status() {
            Ok(r) => r,
            Err(e) => return Err(PomeloError::Http(e)),
        };
        let bytes = match resp.bytes().await {
            Ok(b) => b,
            Err(e) => {
                last_err = Some(PomeloError::Http(e));
                continue;
            }
        };
        return serde_json::from_slice(&bytes).map_err(PomeloError::Json);
    }
    Err(last_err.unwrap_or_else(|| PomeloError::Verify("Modrinth 请求失败".into())))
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
    get_json_resilient(&url, &[]).await
}

async fn fetch_versions(
    slug: &str,
    game_version: Option<&str>,
    loader: Option<&str>,
) -> Result<Vec<ModrinthVersion>> {
    let url = format!("{}/project/{}/version", MODRINTH_API, slug);
    let mut query: Vec<(&str, String)> = Vec::new();
    if let Some(gv) = game_version.filter(|s| !s.is_empty()) {
        query.push(("game_versions", format!("[\"{gv}\"]")));
    }
    if let Some(l) = loader.filter(|s| !s.is_empty()) {
        query.push(("loaders", format!("[\"{l}\"]")));
    }
    get_json_resilient(&url, &query).await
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
    let url = format!("{MODRINTH_API}/projects");
    let projects: Vec<ProjectBrief> = get_json_resilient(&url, &[("ids", packed)]).await?;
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
    #[serde(default, deserialize_with = "null_to_default")]
    slug: String,
    #[serde(default, deserialize_with = "null_to_default")]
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
    pub versions: Vec<String>,
    pub categories: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ModrinthSearchParams<'a> {
    pub query: &'a str,
    pub project_type: Option<&'a str>,
    pub game_version: Option<&'a str>,
    pub loader: Option<&'a str>,
    pub category_tag: Option<&'a str>,
    pub sort: Option<&'a str>,
}

pub fn map_sort_index(sort: Option<&str>) -> &'static str {
    match sort.map(str::trim).unwrap_or("") {
        "downloads" => "downloads",
        "popularity" | "follows" => "follows",
        "updated" => "updated",
        "newest" => "newest",
        _ => "relevance",
    }
}

pub fn build_search_facets(
    project_type: Option<&str>,
    game_version: Option<&str>,
    loader: Option<&str>,
    category_tag: Option<&str>,
) -> Option<String> {
    let mut facets: Vec<Vec<String>> = Vec::new();
    if let Some(kind) = project_type.map(str::trim).filter(|s| !s.is_empty()) {
        facets.push(vec![format!("project_type:{kind}")]);
    }
    if let Some(gv) = game_version.map(str::trim).filter(|s| !s.is_empty()) {
        facets.push(vec![format!("versions:{gv}")]);
    }
    if let Some(l) = loader
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("vanilla") && !s.eq_ignore_ascii_case("all"))
    {
        facets.push(vec![format!("categories:{}", l.to_ascii_lowercase())]);
    }
    if let Some(tag) = category_tag.map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all")) {
        facets.push(vec![format!("categories:{}", tag.to_ascii_lowercase())]);
    }
    if facets.is_empty() {
        None
    } else {
        serde_json::to_string(&facets).ok()
    }
}

/// 站内搜索。`project_type` 为空则不限类型。
pub async fn search_projects(query: &str, project_type: Option<&str>) -> Result<Vec<ModrinthHit>> {
    search_projects_filtered(&ModrinthSearchParams {
        query,
        project_type,
        ..Default::default()
    })
    .await
}

/// 带版本、加载器、分类标签与排序的 Modrinth 搜索。
pub async fn search_projects_filtered(params: &ModrinthSearchParams<'_>) -> Result<Vec<ModrinthHit>> {
    let index = map_sort_index(params.sort);
    let mut query = vec![
        ("limit", "24".to_string()),
        ("query", params.query.trim().to_string()),
        ("index", index.to_string()),
    ];
    if let Some(facets) = build_search_facets(
        params.project_type,
        params.game_version,
        params.loader,
        params.category_tag,
    ) {
        query.push(("facets", facets));
    }
    let url = format!("{MODRINTH_API}/search");
    let body: SearchBody = get_json_resilient(&url, &query).await?;
    Ok(body.hits.into_iter().map(ModrinthHit::from).collect())
}

#[derive(Deserialize)]
struct SearchBody {
    #[serde(default, deserialize_with = "null_to_default")]
    hits: Vec<SearchHit>,
}

#[derive(Deserialize)]
struct SearchHit {
    #[serde(default, deserialize_with = "null_to_default")]
    slug: String,
    #[serde(default, deserialize_with = "null_to_default")]
    title: String,
    #[serde(default, deserialize_with = "null_to_default")]
    description: String,
    #[serde(default, deserialize_with = "null_to_default")]
    downloads: i64,
    #[serde(default, deserialize_with = "null_to_default")]
    icon_url: String,
    #[serde(default, deserialize_with = "null_to_default")]
    project_type: String,
    #[serde(default, deserialize_with = "null_to_default")]
    versions: Vec<String>,
    #[serde(default, deserialize_with = "null_to_default")]
    categories: Vec<String>,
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
            versions: h.versions,
            categories: h.categories,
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

/// 批量按本地模组 SHA1 反查对应的 Modrinth 版本与所属项目 ID（POST /v2/version_files，自动分块与重试）。
pub async fn lookup_hashes(hashes: &[String]) -> Result<HashMap<String, ModrinthVersion>> {
    let mut out = HashMap::new();
    if hashes.is_empty() {
        return Ok(out);
    }
    let cli = client()?;
    let url = format!("{MODRINTH_API}/version_files");
    for chunk in hashes.chunks(200) {
        let body = serde_json::json!({
            "hashes": chunk,
            "algorithm": "sha1",
        });
        let mut last_err: Option<PomeloError> = None;
        let mut batch: Option<HashMap<String, ModrinthVersion>> = None;
        for attempt in 0..3usize {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(250 * attempt as u64)).await;
            }
            let mut req = cli.post(&url).json(&body).timeout(Duration::from_secs(20));
            if attempt > 0 {
                req = req.header(reqwest::header::ACCEPT_ENCODING, "identity");
            }
            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) => {
                    last_err = Some(PomeloError::Http(e));
                    continue;
                }
            };
            let resp = match resp.error_for_status() {
                Ok(r) => r,
                Err(e) => {
                    last_err = Some(PomeloError::Http(e));
                    continue;
                }
            };
            let bytes = match resp.bytes().await {
                Ok(b) => b,
                Err(e) => {
                    last_err = Some(PomeloError::Http(e));
                    continue;
                }
            };
            batch = Some(serde_json::from_slice(&bytes).map_err(PomeloError::Json)?);
            break;
        }
        match batch {
            Some(map) => out.extend(map),
            None => return Err(last_err.unwrap_or_else(|| PomeloError::Verify("Modrinth SHA1 反查失败".into()))),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_multidimensional_search_facets() {
        let facets = build_search_facets(
            Some("mod"),
            Some("1.21.1"),
            Some("Fabric"),
            Some("optimization"),
        )
        .unwrap();
        assert_eq!(
            facets,
            r#"[["project_type:mod"],["versions:1.21.1"],["categories:fabric"],["categories:optimization"]]"#
        );
        assert!(build_search_facets(None, None, Some("Vanilla"), Some("all")).is_none());
    }

    #[test]
    fn maps_sort_indices() {
        assert_eq!(map_sort_index(Some("downloads")), "downloads");
        assert_eq!(map_sort_index(Some("popularity")), "follows");
        assert_eq!(map_sort_index(Some("updated")), "updated");
        assert_eq!(map_sort_index(Some("relevance")), "relevance");
        assert_eq!(map_sort_index(None), "relevance");
    }

    #[test]
    fn tolerates_null_fields_in_search_and_dependencies() {
        let raw_search = r#"{
            "hits": [{
                "slug": "no-icon-pack",
                "title": "No Icon Pack",
                "description": null,
                "downloads": null,
                "icon_url": null,
                "project_type": "modpack",
                "versions": null,
                "categories": null
            }]
        }"#;
        let body: SearchBody = serde_json::from_str(raw_search).unwrap();
        assert_eq!(body.hits.len(), 1);
        assert_eq!(body.hits[0].slug, "no-icon-pack");
        assert_eq!(body.hits[0].icon_url, "");
        assert_eq!(body.hits[0].description, "");
        assert!(body.hits[0].versions.is_empty());

        let raw_dep = r#"{"project_id": null, "dependency_type": "required"}"#;
        let dep: ModDependency = serde_json::from_str(raw_dep).unwrap();
        assert_eq!(dep.project_id, "");
        assert_eq!(dep.dependency_type, "required");
    }
}
