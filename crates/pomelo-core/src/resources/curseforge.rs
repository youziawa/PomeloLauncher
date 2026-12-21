//! CurseForge Core API（https://api.curseforge.com）。
//!
//! 必须使用调用方自己的 API key。下载地址只走官方 `download-url`，
//! 这样会计入下载次数，而不是直接拼 CDN 链接。

use crate::error::{PomeloError, Result};
use serde::{Deserialize, Serialize};

pub const CURSEFORGE_API: &str = "https://api.curseforge.com/v1";
pub const MINECRAFT_GAME_ID: i32 = 432;

/// 本项目自己的 key。调用方传入空字符串时使用；设置里填了别的 key 则覆盖。
const BUNDLED_API_KEY: &str = "$2a$10$Ce9QL4RXZPGRwnlkbfP3quAWSpZjQue9t.YJZlRLBWh0fUjmvnIL6";

#[derive(Debug, Clone)]
pub struct CurseProject {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub summary: String,
    pub downloads: i64,
    pub icon_url: String,
    pub category: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CurseSearchParams<'a> {
    pub query: &'a str,
    pub category: &'a str,
    pub game_version: Option<&'a str>,
    pub loader: Option<&'a str>,
    pub category_tag: Option<&'a str>,
    pub sort: Option<&'a str>,
}

#[derive(Debug, Clone)]
pub struct CurseFile {
    pub id: i64,
    pub display_name: String,
    pub file_name: String,
    pub release_type: String,
    pub date: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub sha1: Option<String>,
    pub size: u64,
    pub required_mod_ids: Vec<i64>,
}

/// 本项目分类 → CurseForge classId。空或 all 表示不限。
pub fn class_id(category: &str) -> Option<i32> {
    match category {
        "mod" => Some(6),
        "resourcepack" => Some(12),
        "world" => Some(17),
        "modpack" => Some(4471),
        "shader" => Some(6552),
        _ => None,
    }
}

pub fn category_of(class_id: i32) -> &'static str {
    match class_id {
        12 => "resourcepack",
        17 => "world",
        4471 => "modpack",
        6552 => "shader",
        _ => "mod",
    }
}

/// Forge=1，Fabric=4，Quilt=5，NeoForge=6。原版或未知返回 None。
pub fn mod_loader_type(loader: &str) -> Option<i32> {
    match loader.trim().to_ascii_lowercase().as_str() {
        "forge" => Some(1),
        "fabric" => Some(4),
        "quilt" => Some(5),
        "neoforge" => Some(6),
        _ => None,
    }
}

pub fn safe_file_name(name: &str) -> Result<String> {
    let name = name.trim();
    let bad = name.is_empty()
        || name.len() > 180
        || name.contains("..")
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']);
    if bad {
        return Err(PomeloError::Verify(format!("文件名不安全：{name}")));
    }
    Ok(name.to_string())
}

pub fn sort_field_of(sort: Option<&str>, has_query: bool) -> &'static str {
    match sort.map(str::trim).unwrap_or("") {
        "downloads" => "6",
        "popularity" => "2",
        "updated" => "3",
        _ => if has_query { "1" } else { "2" },
    }
}

pub async fn search(
    api_key: &str,
    query: &str,
    category: &str,
    game_version: Option<&str>,
    loader: Option<&str>,
) -> Result<Vec<CurseProject>> {
    search_filtered(
        api_key,
        &CurseSearchParams {
            query,
            category,
            game_version,
            loader,
            ..Default::default()
        },
    )
    .await
}

pub async fn search_filtered(
    api_key: &str,
    params: &CurseSearchParams<'_>,
) -> Result<Vec<CurseProject>> {
    let mut q = vec![
        ("gameId".to_string(), MINECRAFT_GAME_ID.to_string()),
        ("pageSize".to_string(), "24".to_string()),
    ];
    let query = params.query.trim();
    if !query.is_empty() {
        q.push(("searchFilter".into(), query.to_string()));
    }
    q.push(("sortField".into(), sort_field_of(params.sort, !query.is_empty()).into()));
    q.push(("sortOrder".into(), "desc".into()));

    let class = class_id(params.category);
    if let Some(id) = class {
        q.push(("classId".into(), id.to_string()));
    }
    if let Some(gv) = params.game_version.map(str::trim).filter(|s| !s.is_empty()) {
        q.push(("gameVersion".into(), gv.to_string()));
    }
    if matches!(params.category, "" | "all" | "mod" | "modpack") {
        if let Some(kind) = params.loader.and_then(mod_loader_type) {
            q.push(("modLoaderType".into(), kind.to_string()));
        }
    }
    if let Some(tag) = params
        .category_tag
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        if let Some(cat_id) = resolve_category_id(api_key, class, tag).await {
            q.push(("categoryId".into(), cat_id.to_string()));
        }
    }
    let url = format!("{CURSEFORGE_API}/mods/search");
    let wrapped: ApiList<CfMod> = get_json(api_key, &url, &q).await?;
    Ok(wrapped.data.into_iter().map(CurseProject::from).collect())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfCategory {
    id: i32,
    #[serde(default)]
    class_id: Option<i32>,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    is_class: bool,
}

fn category_cache() -> &'static std::sync::Mutex<Option<Vec<CfCategory>>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Option<Vec<CfCategory>>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(None))
}

fn candidate_slugs_for_tag(tag: &str) -> &'static [&'static str] {
    match tag.trim().to_ascii_lowercase().as_str() {
        "optimization" | "performance" => &["performance", "utility-qol"],
        "technology" => &["technology"],
        "adventure" => &["adventure-and-rpg", "adventure-rpg"],
        "magic" => &["magic"],
        "decoration" => &["cosmetic", "decoration"],
        "utility" => &["utility-qol", "server-utility"],
        "worldgen" => &["world-gen", "world-biomes"],
        "equipment" => &["armor-weapons-tools"],
        "food" => &["mc-food", "food"],
        "storage" => &["storage"],
        "library" => &["library-api"],
        "16x" => &["sixteen-x", "16x"],
        "32x" => &["thirty-two-x", "32x"],
        "64x" => &["sixty-four-x", "64x"],
        "realistic" => &["photo-realistic", "realistic"],
        "simplistic" => &["simplistic"],
        "gui" => &["font-packs", "gui"],
        "tweaks" => &["tweaks"],
        "vanilla-like" => &["vanilla", "vanilla-plus", "vanilla-like"],
        "fantasy" => &["fantasy"],
        "quests" => &["quests"],
        "lightweight" => &["small-light"],
        "kitchen-sink" => &["extra-large", "kitchen-sink"],
        "multiplayer" => &["multiplayer"],
        _ => &[],
    }
}

async fn resolve_category_id(api_key: &str, class: Option<i32>, tag: &str) -> Option<i32> {
    let cached = category_cache().lock().ok().and_then(|g| g.clone());
    let cats = match cached {
        Some(list) => list,
        None => {
            let url = format!("{CURSEFORGE_API}/categories");
            let q = [("gameId".to_string(), MINECRAFT_GAME_ID.to_string())];
            let list = get_json::<ApiList<CfCategory>>(api_key, &url, &q).await.ok()?.data;
            if let Ok(mut g) = category_cache().lock() {
                *g = Some(list.clone());
            }
            list
        }
    };
    let candidates = candidate_slugs_for_tag(tag);
    let norm_tag = tag.trim().to_ascii_lowercase();
    let matches_class = |c: &CfCategory| match class {
        Some(cid) => c.class_id == Some(cid),
        None => !c.is_class,
    };
    for cand in candidates {
        if let Some(hit) = cats.iter().find(|c| matches_class(c) && c.slug.eq_ignore_ascii_case(cand)) {
            return Some(hit.id);
        }
    }
    cats.iter()
        .find(|c| {
            matches_class(c)
                && (c.slug.eq_ignore_ascii_case(&norm_tag)
                    || c.name.to_ascii_lowercase().contains(&norm_tag))
        })
        .map(|c| c.id)
}

pub async fn list_files(
    api_key: &str,
    mod_id: i64,
    game_version: Option<&str>,
    loader: Option<&str>,
) -> Result<Vec<CurseFile>> {
    let mut q = vec![("pageSize".to_string(), "50".to_string())];
    if let Some(gv) = game_version.map(str::trim).filter(|s| !s.is_empty()) {
        q.push(("gameVersion".into(), gv.to_string()));
    }
    if let Some(kind) = loader.and_then(mod_loader_type) {
        q.push(("modLoaderType".into(), kind.to_string()));
    }
    let url = format!("{CURSEFORGE_API}/mods/{mod_id}/files");
    let wrapped: ApiList<CfFile> = get_json(api_key, &url, &q).await?;
    Ok(wrapped.data.into_iter().take(50).map(CurseFile::from).collect())
}

/// 读取文件信息，并用官方 download-url 拿到会计数的下载地址。
pub async fn resolve_download(api_key: &str, mod_id: i64, file_id: i64) -> Result<(String, CurseFile)> {
    let meta_url = format!("{CURSEFORGE_API}/mods/{mod_id}/files/{file_id}");
    let wrapped: ApiOne<CfFile> = get_json(api_key, &meta_url, &[]).await?;
    let mut file = CurseFile::from(wrapped.data);
    file.file_name = safe_file_name(&file.file_name)?;
    let dl_url = format!("{CURSEFORGE_API}/mods/{mod_id}/files/{file_id}/download-url");
    let restricted_err = || {
        PomeloError::Verify(format!(
            "文件「{}」已被作者限制第三方启动器直接下载，请在 CurseForge 网页手动下载或更换其他版本",
            file.file_name
        ))
    };
    let owned = {
        let trimmed = api_key.trim();
        if trimmed.is_empty() { BUNDLED_API_KEY.to_string() } else { trimmed.to_string() }
    };
    let resp = client()?
        .get(&dl_url)
        .header("x-api-key", owned.as_str())
        .header("Accept", "application/json")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await?;
    let status = resp.status();
    if status.as_u16() == 401 {
        return Err(PomeloError::Auth(
            "CurseForge 拒绝了当前 API key。可以在设置 → 下载里换成另一把。".into(),
        ));
    }
    // CurseForge 对作者禁用第三方分发的模组在 `/download-url` 返回 HTTP 403，并非 API key 无效。
    if status.as_u16() == 403 {
        return Err(restricted_err());
    }
    if !status.is_success() {
        return Err(PomeloError::NotFound(format!("CurseForge 返回 HTTP {status}")));
    }
    let link: ApiOne<Option<String>> = resp.json().await?;
    let url = link
        .data
        .filter(|u| u.starts_with("https://"))
        .ok_or_else(restricted_err)?;
    Ok((url, file))
}

/// 批量查询 CurseForge 文件元信息与官方 `downloadUrl`（`POST /v1/mods/files`，每批最多 200 个）。
/// 返回 `file_id -> (官方 downloadUrl, CurseFile)`；`downloadUrl` 为 `None` 表示作者限制第三方直接下载。
pub async fn batch_resolve_files(
    api_key: &str,
    file_ids: &[i64],
) -> Result<std::collections::HashMap<i64, (Option<String>, CurseFile)>> {
    let mut out = std::collections::HashMap::with_capacity(file_ids.len());
    if file_ids.is_empty() {
        return Ok(out);
    }
    let url = format!("{CURSEFORGE_API}/mods/files");
    for chunk in file_ids.chunks(200) {
        let body = serde_json::json!({ "fileIds": chunk });
        let wrapped: ApiList<CfFile> = post_json(api_key, &url, &body).await?;
        for raw in wrapped.data {
            let dl_url = raw
                .download_url
                .as_deref()
                .map(str::trim)
                .filter(|u| u.starts_with("https://"))
                .map(str::to_string);
            let mut file = CurseFile::from(raw);
            if let Ok(safe) = safe_file_name(&file.file_name) {
                file.file_name = safe;
                out.insert(file.id, (dl_url, file));
            }
        }
    }
    Ok(out)
}

/// 批量查询 CurseForge 项目的 `classId`（`POST /v1/mods`，用于识别整合包内的材质包/光影 `.zip`）。
pub async fn batch_project_class_ids(
    api_key: &str,
    mod_ids: &[i64],
) -> Result<std::collections::HashMap<i64, i32>> {
    let mut out = std::collections::HashMap::with_capacity(mod_ids.len());
    if mod_ids.is_empty() {
        return Ok(out);
    }
    let url = format!("{CURSEFORGE_API}/mods");
    for chunk in mod_ids.chunks(200) {
        let body = serde_json::json!({ "modIds": chunk });
        let wrapped: ApiList<CfMod> = post_json(api_key, &url, &body).await?;
        for m in wrapped.data {
            out.insert(m.id, m.class_id);
        }
    }
    Ok(out)
}

/// 查询 CurseForge 项目的 classId（用于识别整合包内的材质包/光影 `.zip`）。
pub async fn project_class_id(api_key: &str, mod_id: i64) -> Option<i32> {
    let url = format!("{CURSEFORGE_API}/mods/{mod_id}");
    get_json::<ApiOne<CfMod>>(api_key, &url, &[])
        .await
        .ok()
        .map(|w| w.data.class_id)
}

/// 查询 CurseForge 指定文件声明的必需前置模组（relationType == 3）。
pub async fn required_projects(api_key: &str, mod_id: i64, file_id: i64) -> Result<Vec<CurseProject>> {
    let meta_url = format!("{CURSEFORGE_API}/mods/{mod_id}/files/{file_id}");
    let wrapped: ApiOne<CfFile> = get_json(api_key, &meta_url, &[]).await?;
    let file = CurseFile::from(wrapped.data);
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for dep_id in file.required_mod_ids {
        if dep_id <= 0 || dep_id == mod_id || !seen.insert(dep_id) {
            continue;
        }
        let dep_url = format!("{CURSEFORGE_API}/mods/{dep_id}");
        if let Ok(wrapped_mod) = get_json::<ApiOne<CfMod>>(api_key, &dep_url, &[]).await {
            out.push(CurseProject::from(wrapped_mod.data));
        }
    }
    Ok(out)
}

#[inline]
fn is_cf_whitespace(b: u8) -> bool {
    matches!(b, 0x09 | 0x0A | 0x0D | 0x20)
}

/// 计算 CurseForge 标准 MurmurHash2 指纹（32-bit，seed=1，忽略 `\t`/`\n`/`\r`/` ` 空白字节）。
pub fn murmur2_fingerprint(bytes: &[u8]) -> u32 {
    const M: u32 = 0x5bd1_e995;
    const R: u32 = 24;
    const SEED: u32 = 1;

    let filtered_len = bytes.iter().filter(|&&b| !is_cf_whitespace(b)).count() as u32;
    let mut h: u32 = SEED ^ filtered_len;
    let mut chunk: u32 = 0;
    let mut shift: u32 = 0;

    for &b in bytes {
        if is_cf_whitespace(b) {
            continue;
        }
        chunk |= (b as u32) << shift;
        shift += 8;
        if shift == 32 {
            let mut k = chunk.wrapping_mul(M);
            k ^= k >> R;
            k = k.wrapping_mul(M);
            h = h.wrapping_mul(M);
            h ^= k;
            chunk = 0;
            shift = 0;
        }
    }

    if shift > 0 {
        h ^= chunk;
        h = h.wrapping_mul(M);
    }

    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^= h >> 15;
    h
}

/// 流式计算本地文件的 CurseForge MurmurHash2 指纹（零大内存分配）。
pub fn murmur2_fingerprint_file(path: &std::path::Path) -> std::io::Result<u32> {
    use std::io::{Read, Seek, SeekFrom};

    const M: u32 = 0x5bd1_e995;
    const R: u32 = 24;
    const SEED: u32 = 1;

    let mut f = std::fs::File::open(path)?;
    let mut buf = [0u8; 64 * 1024];

    let mut filtered_len: u32 = 0;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if !is_cf_whitespace(b) {
                filtered_len = filtered_len.wrapping_add(1);
            }
        }
    }

    f.seek(SeekFrom::Start(0))?;
    let mut h: u32 = SEED ^ filtered_len;
    let mut chunk: u32 = 0;
    let mut shift: u32 = 0;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if is_cf_whitespace(b) {
                continue;
            }
            chunk |= (b as u32) << shift;
            shift += 8;
            if shift == 32 {
                let mut k = chunk.wrapping_mul(M);
                k ^= k >> R;
                k = k.wrapping_mul(M);
                h = h.wrapping_mul(M);
                h ^= k;
                chunk = 0;
                shift = 0;
            }
        }
    }
    if shift > 0 {
        h ^= chunk;
        h = h.wrapping_mul(M);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^= h >> 15;
    Ok(h)
}

#[derive(Debug, Clone)]
pub struct FingerprintMatch {
    pub mod_id: i64,
    pub file_id: i64,
    pub file_name: String,
    pub latest_files: Vec<CurseFile>,
}

/// 批量按 MurmurHash2 指纹查询 CurseForge Minecraft (432) 模组匹配结果。
pub async fn match_fingerprints(
    api_key: &str,
    fingerprints: &[u32],
) -> Result<std::collections::HashMap<u32, FingerprintMatch>> {
    let mut out = std::collections::HashMap::new();
    if fingerprints.is_empty() {
        return Ok(out);
    }
    let url = format!("{CURSEFORGE_API}/fingerprints/{MINECRAFT_GAME_ID}");
    for chunk in fingerprints.chunks(200) {
        #[derive(Serialize)]
        struct Body<'a> {
            fingerprints: &'a [u32],
        }
        let wrapped: ApiOne<CfFingerprintsResult> =
            post_json(api_key, &url, &Body { fingerprints: chunk }).await?;
        for m in wrapped.data.exact_matches {
            let Some(fp) = m.file.file_fingerprint else {
                continue;
            };
            let latest_files = m.latest_files.into_iter().map(CurseFile::from).collect();
            out.insert(
                fp,
                FingerprintMatch {
                    mod_id: m.id,
                    file_id: m.file.id,
                    file_name: m.file.file_name,
                    latest_files,
                },
            );
        }
    }
    Ok(out)
}

/// 查找指定 CurseForge 模组在目标 MC 版本和加载器下比 `current_file_id` 更新的兼容文件。
pub async fn find_latest_compatible_file(
    api_key: &str,
    mod_id: i64,
    mc_version: &str,
    loader: &str,
    current_file_id: i64,
    latest_files: &[CurseFile],
) -> Option<CurseFile> {
    let want_loader = mod_loader_type(loader).map(|_| loader);
    let matches_env = |f: &CurseFile| {
        let ver_ok = mc_version.is_empty() || f.game_versions.iter().any(|v| v == mc_version);
        let loader_ok = match want_loader {
            Some(l) => f.loaders.is_empty() || f.loaders.iter().any(|x| x.eq_ignore_ascii_case(l)),
            None => true,
        };
        ver_ok && loader_ok && f.id > current_file_id
    };

    if let Some(best) = latest_files
        .iter()
        .filter(|f| matches_env(f))
        .max_by(|a, b| a.date.cmp(&b.date).then_with(|| a.id.cmp(&b.id)))
    {
        return Some(best.clone());
    }

    // `latestFiles` 只含少量最近文件，未命中时再向 `/mods/{id}/files` 精准查询
    let files = list_files(api_key, mod_id, Some(mc_version), want_loader).await.ok()?;
    files
        .into_iter()
        .filter(|f| f.id > current_file_id)
        .max_by(|a, b| a.date.cmp(&b.date).then_with(|| a.id.cmp(&b.id)))
}

fn client() -> Result<reqwest::Client> {
    crate::shared_http_client()
}

async fn get_json<T: serde::de::DeserializeOwned>(
    api_key: &str,
    url: &str,
    query: &[(String, String)],
) -> Result<T> {
    let owned = {
        let trimmed = api_key.trim();
        if trimmed.is_empty() { BUNDLED_API_KEY.to_string() } else { trimmed.to_string() }
    };
    let cli = client()?;
    let mut last_err: Option<PomeloError> = None;
    for attempt in 0..3usize {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(250 * attempt as u64)).await;
        }
        let resp = match cli
            .get(url)
            .header("x-api-key", owned.as_str())
            .header("Accept", "application/json")
            .query(query)
            .timeout(std::time::Duration::from_secs(15))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(PomeloError::Http(e));
                continue;
            }
        };
        let status = resp.status();
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err(PomeloError::Auth(
                "CurseForge 拒绝了当前 API key。可以在设置 → 下载里换成另一把。".into(),
            ));
        }
        if status.as_u16() == 429 || status.is_server_error() {
            last_err = Some(PomeloError::NotFound(format!("CurseForge 返回 HTTP {status}")));
            continue;
        }
        if !status.is_success() {
            return Err(PomeloError::NotFound(format!("CurseForge 返回 HTTP {status}")));
        }
        let bytes = match resp.bytes().await {
            Ok(b) => b,
            Err(e) => {
                last_err = Some(PomeloError::Http(e));
                continue;
            }
        };
        return serde_json::from_slice(&bytes).map_err(PomeloError::Json);
    }
    Err(last_err.unwrap_or_else(|| PomeloError::Verify("CurseForge 请求失败".into())))
}

async fn post_json<B: Serialize, T: serde::de::DeserializeOwned>(
    api_key: &str,
    url: &str,
    body: &B,
) -> Result<T> {
    let owned = {
        let trimmed = api_key.trim();
        if trimmed.is_empty() { BUNDLED_API_KEY.to_string() } else { trimmed.to_string() }
    };
    let cli = client()?;
    let mut last_err: Option<PomeloError> = None;
    for attempt in 0..3usize {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(250 * attempt as u64)).await;
        }
        let resp = match cli
            .post(url)
            .header("x-api-key", owned.as_str())
            .header("Accept", "application/json")
            .json(body)
            .timeout(std::time::Duration::from_secs(20))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(PomeloError::Http(e));
                continue;
            }
        };
        let status = resp.status();
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err(PomeloError::Auth(
                "CurseForge 拒绝了当前 API key。可以在设置 → 下载里换成另一把。".into(),
            ));
        }
        if status.as_u16() == 429 || status.is_server_error() {
            last_err = Some(PomeloError::NotFound(format!("CurseForge 返回 HTTP {status}")));
            continue;
        }
        if !status.is_success() {
            return Err(PomeloError::NotFound(format!("CurseForge 返回 HTTP {status}")));
        }
        let bytes = match resp.bytes().await {
            Ok(b) => b,
            Err(e) => {
                last_err = Some(PomeloError::Http(e));
                continue;
            }
        };
        return serde_json::from_slice(&bytes).map_err(PomeloError::Json);
    }
    Err(last_err.unwrap_or_else(|| PomeloError::Verify("CurseForge 请求失败".into())))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfFingerprintsResult {
    #[serde(default)]
    exact_matches: Vec<CfFingerprintMatch>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfFingerprintMatch {
    id: i64,
    file: CfFile,
    #[serde(default)]
    latest_files: Vec<CfFile>,
}

#[derive(Deserialize)]
struct ApiList<T> {
    data: Vec<T>,
}

#[derive(Deserialize)]
struct ApiOne<T> {
    data: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfMod {
    id: i64,
    name: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    download_count: i64,
    #[serde(default)]
    class_id: i32,
    #[serde(default)]
    logo: Option<CfLogo>,
    #[serde(default)]
    latest_files_indexes: Vec<CfFileIndex>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfFileIndex {
    #[serde(default)]
    game_version: String,
    #[serde(default)]
    mod_loader: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfLogo {
    #[serde(default)]
    thumbnail_url: String,
    #[serde(default)]
    url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfFile {
    id: i64,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    file_name: String,
    #[serde(default)]
    release_type: i32,
    #[serde(default)]
    file_date: String,
    #[serde(default)]
    file_length: u64,
    #[serde(default)]
    file_fingerprint: Option<u32>,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    hashes: Vec<CfHash>,
    #[serde(default)]
    dependencies: Vec<CfDependency>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfDependency {
    #[serde(default)]
    mod_id: i64,
    #[serde(default)]
    relation_type: i32,
}

#[derive(Deserialize)]
struct CfHash {
    #[serde(default)]
    algo: i32,
    #[serde(default)]
    value: String,
}

impl From<CfMod> for CurseProject {
    fn from(m: CfMod) -> Self {
        let icon_url = m
            .logo
            .map(|l| if l.thumbnail_url.is_empty() { l.url } else { l.thumbnail_url })
            .unwrap_or_default();
        let mut game_versions = Vec::new();
        let mut loaders = Vec::new();
        for idx in m.latest_files_indexes {
            if !idx.game_version.is_empty() && !game_versions.contains(&idx.game_version) {
                game_versions.push(idx.game_version);
            }
            if let Some(loader) = idx.mod_loader.and_then(|id| match id {
                1 => Some("Forge"),
                4 => Some("Fabric"),
                5 => Some("Quilt"),
                6 => Some("NeoForge"),
                _ => None,
            }) {
                let s = loader.to_string();
                if !loaders.contains(&s) {
                    loaders.push(s);
                }
            }
        }
        game_versions.truncate(6);
        Self {
            category: category_of(m.class_id).to_string(),
            id: m.id,
            slug: m.slug,
            name: m.name,
            summary: m.summary,
            downloads: m.download_count,
            icon_url,
            game_versions,
            loaders,
        }
    }
}

impl From<CfFile> for CurseFile {
    fn from(f: CfFile) -> Self {
        let (game_versions, loaders) = split_game_versions(f.game_versions);
        let sha1 = f.hashes.into_iter().find(|h| h.algo == 1).map(|h| h.value);
        let required_mod_ids = f
            .dependencies
            .into_iter()
            .filter(|d| d.relation_type == 3 && d.mod_id > 0)
            .map(|d| d.mod_id)
            .collect();
        Self {
            id: f.id,
            display_name: if f.display_name.is_empty() { f.file_name.clone() } else { f.display_name },
            file_name: f.file_name,
            release_type: match f.release_type {
                2 => "beta",
                3 => "alpha",
                _ => "release",
            }
            .to_string(),
            date: f.file_date.chars().take(10).collect(),
            game_versions,
            loaders,
            sha1,
            size: f.file_length,
            required_mod_ids,
        }
    }
}

fn split_game_versions(raw: Vec<String>) -> (Vec<String>, Vec<String>) {
    let mut versions = Vec::new();
    let mut loaders = Vec::new();
    for v in raw {
        let low = v.to_ascii_lowercase();
        if matches!(low.as_str(), "forge" | "fabric" | "quilt" | "neoforge" | "liteloader") {
            loaders.push(v);
        } else if v.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            versions.push(v);
        }
    }
    (versions, loaders)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_class_and_loader() {
        assert_eq!(class_id("mod"), Some(6));
        assert_eq!(class_id("shader"), Some(6552));
        assert_eq!(class_id("all"), None);
        assert_eq!(mod_loader_type("Fabric"), Some(4));
        assert_eq!(mod_loader_type("NeoForge"), Some(6));
        assert_eq!(mod_loader_type("Vanilla"), None);
        assert_eq!(category_of(4471), "modpack");
    }

    #[test]
    fn rejects_path_in_file_name() {
        assert!(safe_file_name("sodium.jar").is_ok());
        assert!(safe_file_name("../sodium.jar").is_err());
        assert!(safe_file_name("a/b.jar").is_err());
    }

    #[test]
    fn parses_file_payload() {
        let raw = r#"{
            "id": 7,
            "displayName": "Sodium 0.5",
            "fileName": "sodium.jar",
            "releaseType": 2,
            "fileDate": "2026-11-28T01:02:03Z",
            "fileLength": 42,
            "gameVersions": ["1.21.1", "Fabric"],
            "hashes": [{"algo": 1, "value": "abc"}, {"algo": 2, "value": "md5"}]
        }"#;
        let file = CurseFile::from(serde_json::from_str::<CfFile>(raw).unwrap());
        assert_eq!(file.release_type, "beta");
        assert_eq!(file.date, "2026-11-28");
        assert_eq!(file.game_versions, vec!["1.21.1"]);
        assert_eq!(file.loaders, vec!["Fabric"]);
        assert_eq!(file.sha1.as_deref(), Some("abc"));
        assert_eq!(file.size, 42);
    }

    #[test]
    fn maps_sort_and_extracts_versions_from_mod_indexes() {
        assert_eq!(sort_field_of(Some("downloads"), false), "6");
        assert_eq!(sort_field_of(Some("updated"), true), "3");
        assert_eq!(sort_field_of(Some("relevance"), true), "1");
        assert_eq!(sort_field_of(Some("relevance"), false), "2");

        let raw = r#"{
            "id": 99,
            "name": "Sodium",
            "slug": "sodium",
            "summary": "Fast",
            "downloadCount": 1000,
            "classId": 6,
            "latestFilesIndexes": [
                {"gameVersion": "1.21.1", "modLoader": 4},
                {"gameVersion": "1.21.1", "modLoader": 6},
                {"gameVersion": "1.20.1", "modLoader": 4}
            ]
        }"#;
        let proj = CurseProject::from(serde_json::from_str::<CfMod>(raw).unwrap());
        assert_eq!(proj.game_versions, vec!["1.21.1", "1.20.1"]);
        assert_eq!(proj.loaders, vec!["Fabric", "NeoForge"]);
    }

    #[test]
    fn computes_curseforge_murmur2_fingerprint_ignoring_whitespace() {
        let a = murmur2_fingerprint(b"hello world\r\n\t!");
        let b = murmur2_fingerprint(b"helloworld!");
        assert_eq!(a, b);
        assert_ne!(a, 0);

        let dir = std::env::temp_dir().join(format!("pomelo-cf-fp-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("sample.jar");
        std::fs::write(&file, b"hello \t world\r\n!").unwrap();
        let file_fp = murmur2_fingerprint_file(&file).unwrap();
        assert_eq!(file_fp, a);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
