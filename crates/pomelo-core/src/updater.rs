//! 启动器自动更新模块：GitHub Releases 双通道（stable / beta）检查、SHA-256 校验与便携单文件热替换。

use crate::error::{PomeloError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const GITHUB_REPO: &str = "youziawa/PomeloLauncher";
pub const RELEASES_API_URL: &str = "https://api.github.com/repos/youziawa/PomeloLauncher/releases?per_page=15";
pub const RELEASES_ATOM_URL: &str = "https://github.com/youziawa/PomeloLauncher/releases.atom";
pub const RELEASES_WEB_URL: &str = "https://github.com/youziawa/PomeloLauncher/releases";
pub const CN_MIRROR_HOST: &str = "gitea.quters.top";
pub const CN_MIRROR_REPO_PREFIX: &str = "https://gitea.quters.top/youziawa/PomeloLauncher";
pub const CN_MIRROR_RELEASES_API_URL: &str =
    "https://gitea.quters.top/api/v1/repos/youziawa/PomeloLauncher/releases?limit=15";
pub const CN_MIRROR_RELEASES_WEB_URL: &str =
    "https://gitea.quters.top/youziawa/PomeloLauncher/releases";

/// 校验更新包下载地址是否属于受信任的官方源（GitHub Release 或中国大陆 Gitea 官方镜像仓库）。
pub fn is_trusted_update_url(raw: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(raw) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str().map(|h| h.to_ascii_lowercase()) else {
        return false;
    };
    if host == "github.com"
        || host.ends_with(".github.com")
        || host.ends_with(".githubusercontent.com")
    {
        return true;
    }
    if host == CN_MIRROR_HOST {
        return parsed
            .path()
            .to_ascii_lowercase()
            .starts_with("/youziawa/pomelolauncher/");
    }
    false
}

/// 当中国大陆 Gitea 镜像下载失败时，将镜像资产地址转换为 GitHub 官方 Release 回退地址。
pub fn fallback_github_download_url(raw: &str) -> Option<String> {
    let prefix = format!("{CN_MIRROR_REPO_PREFIX}/releases/download/");
    let tail = raw.strip_prefix(&prefix)?;
    if tail.is_empty() {
        return None;
    }
    Some(format!("https://github.com/{GITHUB_REPO}/releases/download/{tail}"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub prerelease: bool,
    pub published_at: String,
    pub notes: String,
    pub html_url: String,
    pub asset_name: Option<String>,
    pub download_url: Option<String>,
    pub asset_size: Option<u64>,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GhAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GhRelease {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub assets: Vec<GhAsset>,
}

/// 解析语义化版本 `(major, minor, patch, pre_release_parts)`。
fn parse_semver(raw: &str) -> (u64, u64, u64, Option<String>) {
    let s = raw.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p.split('+').next().unwrap_or(p).to_string())),
        None => (s.split('+').next().unwrap_or(s), None),
    };
    let mut nums = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    let major = nums.next().unwrap_or(0);
    let minor = nums.next().unwrap_or(0);
    let patch = nums.next().unwrap_or(0);
    (major, minor, patch, pre)
}

/// 比较两个语义化版本号：正式版 > 同版本号的预发布版（如 `0.2.0 > 0.2.0-beta.2 > 0.2.0-beta.1 > 0.1.0`）。
pub fn compare_semver(a: &str, b: &str) -> Ordering {
    let (ma, mia, pa, prea) = parse_semver(a);
    let (mb, mib, pb, preb) = parse_semver(b);
    match (ma, mia, pa).cmp(&(mb, mib, pb)) {
        Ordering::Equal => match (prea, preb) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(pa), Some(pb)) => {
                let mut ia = pa.split('.');
                let mut ib = pb.split('.');
                loop {
                    match (ia.next(), ib.next()) {
                        (None, None) => return Ordering::Equal,
                        (None, Some(_)) => return Ordering::Less,
                        (Some(_), None) => return Ordering::Greater,
                        (Some(sa), Some(sb)) => {
                            let ord = match (sa.parse::<u64>(), sb.parse::<u64>()) {
                                (Ok(na), Ok(nb)) => na.cmp(&nb),
                                (Ok(_), Err(_)) => Ordering::Less,
                                (Err(_), Ok(_)) => Ordering::Greater,
                                (Err(_), Err(_)) => sa.cmp(sb),
                            };
                            if ord != Ordering::Equal {
                                return ord;
                            }
                        }
                    }
                }
            }
        },
        other => other,
    }
}

/// 从 `SHA256SUMS.txt` 内容中提取指定资产的 64 位小写 hex 哈希。
pub fn parse_sha256sums(text: &str, asset_name: &str) -> Option<String> {
    let target = asset_name.trim().to_ascii_lowercase();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let (Some(hash), Some(raw_file)) = (parts.next(), parts.next()) else {
            continue;
        };
        let file = raw_file.trim_start_matches('*');
        let base = file.rsplit(['/', '\\']).next().unwrap_or(file).to_ascii_lowercase();
        if base == target && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn pick_platform_asset(assets: &[GhAsset]) -> Option<&GhAsset> {
    #[cfg(target_os = "windows")]
    {
        assets
            .iter()
            .find(|a| {
                let n = a.name.to_ascii_lowercase();
                n.ends_with(".exe") && (n.contains("pomelo") || n.contains("launcher"))
            })
            .or_else(|| assets.iter().find(|a| a.name.to_ascii_lowercase().ends_with(".exe")))
    }
    #[cfg(target_os = "macos")]
    {
        assets.iter().find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".dmg") || n.ends_with(".app.tar.gz")
        })
    }
    #[cfg(target_os = "linux")]
    {
        assets.iter().find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".appimage") || n.ends_with(".deb")
        })
    }
}

pub fn pick_release_for_channel(
    releases: &[GhRelease],
    current_version: &str,
    channel: &str,
) -> Option<(UpdateInfo, Option<String>)> {
    let allow_pre = channel.eq_ignore_ascii_case("beta");
    let best = releases
        .iter()
        .filter(|r| !r.draft && (allow_pre || !r.prerelease))
        .max_by(|a, b| compare_semver(&a.tag_name, &b.tag_name))?;

    let latest = best.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    let has_update = compare_semver(&latest, current_version) == Ordering::Greater;
    let asset = pick_platform_asset(&best.assets);
    let sums_url = best
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt") || a.name.eq_ignore_ascii_case("sha256sums.txt"))
        .map(|a| a.browser_download_url.clone());

    let info = UpdateInfo {
        current_version: current_version.trim().trim_start_matches(['v', 'V']).to_string(),
        latest_version: latest,
        has_update,
        prerelease: best.prerelease,
        published_at: best.published_at.clone().unwrap_or_default(),
        notes: best.body.clone().unwrap_or_default(),
        html_url: if best.html_url.is_empty() {
            RELEASES_WEB_URL.into()
        } else {
            best.html_url.clone()
        },
        asset_name: asset.map(|a| a.name.clone()),
        download_url: asset.map(|a| a.browser_download_url.clone()),
        asset_size: asset.map(|a| a.size),
        sha256: None,
    };
    Some((info, sums_url))
}

fn http_client() -> Result<reqwest::Client> {
    crate::shared_http_client()
}

fn default_platform_asset_name() -> Option<&'static str> {
    #[cfg(target_os = "windows")]
    {
        Some("pomelo-launcher-windows-x64.exe")
    }
    #[cfg(target_os = "macos")]
    {
        Some("pomelo-launcher-macos-aarch64.dmg")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Some("pomelo-launcher-linux-x64.AppImage")
    }
}

/// 解析 GitHub `releases.atom`（不经过 api.github.com，不受 60 次/小时匿名限流限制）。
/// 返回 `(tag_name, published_at, html_url)` 列表。
pub fn parse_releases_atom(xml: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for chunk in xml.split("<entry>").skip(1) {
        let entry = chunk.split("</entry>").next().unwrap_or(chunk);
        let href = entry
            .split("href=\"")
            .skip(1)
            .find_map(|s| {
                let u = s.split('"').next()?;
                if u.contains("/releases/tag/") {
                    Some(u.to_string())
                } else {
                    None
                }
            });
        let Some(html_url) = href else { continue };
        let Some(tag) = html_url.rsplit("/releases/tag/").next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let updated = entry
            .split("<updated>")
            .nth(1)
            .and_then(|s| s.split("</updated>").next())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        out.push((tag.to_string(), updated, html_url));
    }
    out
}

fn up_to_date_info(current_version: &str) -> UpdateInfo {
    let cur = current_version.trim().trim_start_matches(['v', 'V']).to_string();
    UpdateInfo {
        current_version: cur.clone(),
        latest_version: cur,
        has_update: false,
        prerelease: false,
        published_at: String::new(),
        notes: String::new(),
        html_url: RELEASES_WEB_URL.into(),
        asset_name: None,
        download_url: None,
        asset_size: None,
        sha256: None,
    }
}

async fn check_update_via_atom(client: &reqwest::Client, current_version: &str, channel: &str) -> Result<UpdateInfo> {
    let resp = client
        .get(RELEASES_ATOM_URL)
        .timeout(std::time::Duration::from_secs(8))
        .send()
        .await
        .map_err(PomeloError::Http)?;
    if resp.status().as_u16() == 404 {
        return Ok(up_to_date_info(current_version));
    }
    if !resp.status().is_success() {
        return Err(PomeloError::Verify(format!(
            "更新服务暂时不可用（{}），请稍后重试或前往发布页查看",
            resp.status()
        )));
    }
    let xml = resp.text().await.map_err(PomeloError::Http)?;
    let allow_pre = channel.eq_ignore_ascii_case("beta");
    let entries = parse_releases_atom(&xml);
    let best = entries
        .into_iter()
        .filter(|(tag, _, _)| allow_pre || !tag.contains('-'))
        .max_by(|a, b| compare_semver(&a.0, &b.0));

    let Some((tag, published_at, html_url)) = best else {
        return Ok(up_to_date_info(current_version));
    };

    let latest = tag.trim().trim_start_matches(['v', 'V']).to_string();
    let has_update = compare_semver(&latest, current_version) == Ordering::Greater;
    let prerelease = tag.contains('-');
    let mut asset_name = default_platform_asset_name().map(str::to_string);
    let mut download_url = asset_name
        .as_ref()
        .map(|n| format!("https://github.com/{GITHUB_REPO}/releases/download/{tag}/{n}"));
    let mut sha256 = None;

    if has_update {
        if let Some(ref fname) = asset_name {
            let sums_url = format!("https://github.com/{GITHUB_REPO}/releases/download/{tag}/SHA256SUMS.txt");
            let sums_fut = async {
                let r = client
                    .get(&sums_url)
                    .timeout(std::time::Duration::from_secs(6))
                    .send()
                    .await
                    .ok()?;
                if !r.status().is_success() {
                    return None;
                }
                let text = r.text().await.ok()?;
                parse_sha256sums(&text, fname)
            };
            let head_fut = async {
                if let Some(ref durl) = download_url {
                    if let Ok(hr) = client
                        .head(durl)
                        .timeout(std::time::Duration::from_secs(6))
                        .send()
                        .await
                    {
                        return hr.status().as_u16() == 404;
                    }
                }
                false
            };
            let (parsed_sha, not_found) = futures::join!(sums_fut, head_fut);
            sha256 = parsed_sha;
            if not_found {
                asset_name = None;
                download_url = None;
            }
        }
    }

    Ok(UpdateInfo {
        current_version: current_version.trim().trim_start_matches(['v', 'V']).to_string(),
        latest_version: latest,
        has_update,
        prerelease,
        published_at,
        notes: String::new(),
        html_url,
        asset_name,
        download_url,
        asset_size: None,
        sha256,
    })
}

async fn populate_sha256(
    client: &reqwest::Client,
    info: &mut UpdateInfo,
    sums_url: Option<String>,
) {
    if let (Some(url), Some(asset_name)) = (sums_url, info.asset_name.as_deref()) {
        if let Ok(r) = client
            .get(&url)
            .timeout(std::time::Duration::from_secs(6))
            .send()
            .await
        {
            if r.status().is_success() {
                if let Ok(text) = r.text().await {
                    info.sha256 = parse_sha256sums(&text, asset_name);
                }
            }
        }
    }
}

async fn check_update_via_cn_mirror(
    client: &reqwest::Client,
    current_version: &str,
    channel: &str,
) -> Result<UpdateInfo> {
    let resp = client
        .get(CN_MIRROR_RELEASES_API_URL)
        .header("Accept", "application/json")
        .timeout(std::time::Duration::from_secs(7))
        .send()
        .await
        .map_err(PomeloError::Http)?;
    if !resp.status().is_success() {
        return Err(PomeloError::Verify(format!(
            "国内镜像更新检查返回异常状态码：{}",
            resp.status()
        )));
    }
    let releases: Vec<GhRelease> = resp.json().await.map_err(PomeloError::Http)?;
    let Some((mut info, sums_url)) = pick_release_for_channel(&releases, current_version, channel)
    else {
        return Err(PomeloError::Verify("国内镜像暂无可用发布版本".into()));
    };
    if info.html_url == RELEASES_WEB_URL {
        info.html_url = CN_MIRROR_RELEASES_WEB_URL.into();
    }
    populate_sha256(client, &mut info, sums_url).await;
    Ok(info)
}

async fn check_update_via_github(
    client: &reqwest::Client,
    current_version: &str,
    channel: &str,
) -> Result<UpdateInfo> {
    let api_resp = client
        .get(RELEASES_API_URL)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .timeout(std::time::Duration::from_secs(8))
        .send()
        .await;

    let resp = match api_resp {
        Ok(r) if r.status().is_success() => r,
        Ok(r) if r.status().as_u16() == 404 => return Ok(up_to_date_info(current_version)),
        Ok(r) if matches!(r.status().as_u16(), 403 | 429) => {
            return check_update_via_atom(client, current_version, channel).await;
        }
        Ok(r) => {
            let code = r.status();
            if let Ok(fallback) = check_update_via_atom(client, current_version, channel).await {
                return Ok(fallback);
            }
            return Err(PomeloError::Verify(format!("更新检查返回异常状态码：{code}")));
        }
        Err(e) => {
            if let Ok(fallback) = check_update_via_atom(client, current_version, channel).await {
                return Ok(fallback);
            }
            return Err(PomeloError::Http(e));
        }
    };

    let releases: Vec<GhRelease> = resp.json().await.map_err(PomeloError::Http)?;
    let Some((mut info, sums_url)) = pick_release_for_channel(&releases, current_version, channel)
    else {
        return Ok(up_to_date_info(current_version));
    };
    populate_sha256(client, &mut info, sums_url).await;
    Ok(info)
}

/// 根据用户配置的启动器更新镜像源（`auto` | `gitea` | `github`）与全局镜像开关，决定是否优先走中国大陆 Gitea 镜像。
pub fn prefer_cn_mirror_for(update_mirror: &str, global_prefer_mirror: bool) -> bool {
    match update_mirror.trim().to_ascii_lowercase().as_str() {
        "gitea" => true,
        "github" => false,
        _ => global_prefer_mirror,
    }
}

/// 查询当前通道（`stable` | `beta`）最新版本信息（使用自动镜像策略）。
pub async fn check_update(current_version: &str, channel: &str) -> Result<UpdateInfo> {
    check_update_with_mirror(current_version, channel, "auto").await
}

/// 查询当前通道（`stable` | `beta`）最新版本信息，并遵循指定的启动器更新镜像源（`auto` | `gitea` | `github`）。
/// 当主源不可用时自动无感回退至另一来源（Gitea 国内镜像 ⇄ GitHub API / `releases.atom`）。
pub async fn check_update_with_mirror(
    current_version: &str,
    channel: &str,
    update_mirror: &str,
) -> Result<UpdateInfo> {
    let client = http_client()?;
    let prefer_cn = prefer_cn_mirror_for(update_mirror, crate::net_config().prefer_mirror);
    if prefer_cn {
        if let Ok(info) = check_update_via_cn_mirror(&client, current_version, channel).await {
            return Ok(info);
        }
        return check_update_via_github(&client, current_version, channel).await;
    }
    match check_update_via_github(&client, current_version, channel).await {
        Ok(info) => Ok(info),
        Err(gh_err) => check_update_via_cn_mirror(&client, current_version, channel)
            .await
            .map_err(|_| gh_err),
    }
}

/// 流式计算文件 SHA-256（小写 hex）。
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// 校验下载的更新二进制文件：非空、Windows PE 头 (`MZ`) 合法、且若提供期望 SHA-256 则必须完全匹配。
pub fn verify_update_binary(path: &Path, expected_sha256: Option<&str>) -> Result<()> {
    let meta = std::fs::metadata(path)
        .map_err(|e| PomeloError::Verify(format!("更新文件不存在：{e}")))?;
    if meta.len() < 1024 * 64 {
        return Err(PomeloError::Verify("更新文件体积异常，可能下载不完整".into()));
    }
    #[cfg(target_os = "windows")]
    {
        let mut head = [0u8; 2];
        let mut f = std::fs::File::open(path)?;
        f.read_exact(&mut head)?;
        if &head != b"MZ" {
            return Err(PomeloError::Verify("更新文件不是有效的 Windows 可执行程序".into()));
        }
    }
    if let Some(expected) = expected_sha256.map(str::trim).filter(|s| !s.is_empty()) {
        let actual = sha256_file(path)?;
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(PomeloError::Verify(format!(
                "更新文件 SHA-256 校验失败（期望 {expected}，实际 {actual}）"
            )));
        }
    }
    Ok(())
}

fn escape_cmd_path(p: &Path) -> String {
    let raw = p.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    stripped.replace('"', "").replace('%', "%%")
}

/// 生成 Windows 便携单文件原子替换与自动重启脚本（在当前进程退出后执行，含杀软文件锁重试与失败回滚重启）。
pub fn write_windows_replace_script(
    script_dir: &Path,
    new_exe: &Path,
    target_exe: &Path,
    pid: u32,
) -> Result<PathBuf> {
    std::fs::create_dir_all(script_dir)?;
    let script_path = script_dir.join(format!("pomelo-update-{pid}.cmd"));
    let src = escape_cmd_path(new_exe);
    let dst = escape_cmd_path(target_exe);
    let bak = format!("{dst}.old");
    let content = format!(
        "@echo off\r\n\
chcp 65001 >nul\r\n\
set \"PID={pid}\"\r\n\
set \"SRC={src}\"\r\n\
set \"DST={dst}\"\r\n\
set \"BAK={bak}\"\r\n\
for /L %%i in (1,1,60) do (\r\n\
  tasklist /FI \"PID eq %PID%\" 2>nul | find \"%PID%\" >nul\r\n\
  if errorlevel 1 goto replace\r\n\
  ping -n 2 127.0.0.1 >nul\r\n\
)\r\n\
:replace\r\n\
set \"OK=0\"\r\n\
for /L %%r in (1,1,10) do (\r\n\
  if exist \"%BAK%\" del /F /Q \"%BAK%\" >nul 2>&1\r\n\
  if exist \"%DST%\" move /Y \"%DST%\" \"%BAK%\" >nul 2>&1\r\n\
  move /Y \"%SRC%\" \"%DST%\" >nul 2>&1\r\n\
  if not errorlevel 1 (\r\n\
    set \"OK=1\"\r\n\
    goto done\r\n\
  )\r\n\
  if exist \"%BAK%\" if not exist \"%DST%\" move /Y \"%BAK%\" \"%DST%\" >nul 2>&1\r\n\
  ping -n 2 127.0.0.1 >nul\r\n\
)\r\n\
:done\r\n\
if \"%OK%\"==\"1\" (\r\n\
  if exist \"%BAK%\" del /F /Q \"%BAK%\" >nul 2>&1\r\n\
)\r\n\
if exist \"%DST%\" start \"\" \"%DST%\"\r\n\
start \"\" /b cmd /c del /F /Q \"%~f0\" >nul 2>&1\r\n\
exit /b 0\r\n"
    );
    std::fs::write(&script_path, content)?;
    Ok(script_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_prerelease_and_v_prefix() {
        assert_eq!(compare_semver("v0.2.0", "0.1.0"), Ordering::Greater);
        assert_eq!(compare_semver("0.2.0", "0.2.0-beta.1"), Ordering::Greater);
        assert_eq!(compare_semver("0.2.0-beta.10", "0.2.0-beta.2"), Ordering::Greater);
        assert_eq!(compare_semver("v1.0.0", "1.0.0"), Ordering::Equal);
        assert_eq!(compare_semver("0.1.0", "0.1.1"), Ordering::Less);
    }

    #[test]
    fn validates_trusted_update_urls_and_cn_mirror_fallback() {
        let mirror_url =
            "https://gitea.quters.top/youziawa/PomeloLauncher/releases/download/v0.4.1/pomelo-launcher-windows-x64.exe";
        assert!(is_trusted_update_url(mirror_url));
        assert!(is_trusted_update_url(
            "https://github.com/youziawa/PomeloLauncher/releases/download/v0.4.1/pomelo-launcher-windows-x64.exe"
        ));
        assert!(is_trusted_update_url(
            "https://objects.githubusercontent.com/github-production-release-asset-123/test.exe"
        ));
        assert!(!is_trusted_update_url(
            "http://gitea.quters.top/youziawa/PomeloLauncher/releases/download/v0.4.1/a.exe"
        ));
        assert!(!is_trusted_update_url(
            "https://gitea.quters.top/other/repo/releases/download/v0.4.1/a.exe"
        ));
        assert!(!is_trusted_update_url("https://evil.example.com/a.exe"));

        assert_eq!(
            fallback_github_download_url(mirror_url).as_deref(),
            Some("https://github.com/youziawa/PomeloLauncher/releases/download/v0.4.1/pomelo-launcher-windows-x64.exe")
        );
        assert_eq!(
            fallback_github_download_url("https://github.com/youziawa/PomeloLauncher/releases/download/v0.4.1/a.exe"),
            None
        );

        assert!(prefer_cn_mirror_for("gitea", false));
        assert!(!prefer_cn_mirror_for("github", true));
        assert!(prefer_cn_mirror_for("auto", true));
        assert!(!prefer_cn_mirror_for("auto", false));
    }

    #[test]
    fn parses_sha256sums_and_picks_channel_release() {
        let sums = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  pomelo-launcher-windows-x64.exe\n\
                    bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb *other.zip\n";
        assert_eq!(
            parse_sha256sums(sums, "pomelo-launcher-windows-x64.exe").as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(parse_sha256sums(sums, "missing.exe"), None);

        let releases = vec![
            GhRelease {
                tag_name: "v0.2.0".into(),
                name: Some("v0.2.0".into()),
                body: Some("Stable release".into()),
                html_url: "https://example.com/v0.2.0".into(),
                draft: false,
                prerelease: false,
                published_at: Some("2026-12-10T00:00:00Z".into()),
                assets: vec![GhAsset {
                    name: "pomelo-launcher-windows-x64.exe".into(),
                    browser_download_url: "https://example.com/v0.2.0.exe".into(),
                    size: 20_000_000,
                }],
            },
            GhRelease {
                tag_name: "v0.3.0-beta.1".into(),
                name: Some("v0.3.0-beta.1".into()),
                body: Some("Beta release".into()),
                html_url: "https://example.com/v0.3.0-beta.1".into(),
                draft: false,
                prerelease: true,
                published_at: Some("2026-12-14T00:00:00Z".into()),
                assets: vec![GhAsset {
                    name: "pomelo-launcher-windows-x64.exe".into(),
                    browser_download_url: "https://example.com/v0.3.0-beta.1.exe".into(),
                    size: 20_500_000,
                }],
            },
        ];

        let (stable, _) = pick_release_for_channel(&releases, "0.1.0", "stable").unwrap();
        assert_eq!(stable.latest_version, "0.2.0");
        assert!(stable.has_update);
        assert!(!stable.prerelease);

        let (beta, _) = pick_release_for_channel(&releases, "0.2.0", "beta").unwrap();
        assert_eq!(beta.latest_version, "0.3.0-beta.1");
        assert!(beta.has_update);
        assert!(beta.prerelease);
    }

    #[test]
    fn parses_releases_atom_feed() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <entry>
    <id>tag:github.com,2008:Repository/1/v0.2.0-beta.1</id>
    <updated>2026-12-14T10:00:00Z</updated>
    <link rel="alternate" type="text/html" href="https://github.com/youziawa/PomeloLauncher/releases/tag/v0.2.0-beta.1"/>
    <title>v0.2.0-beta.1</title>
  </entry>
  <entry>
    <id>tag:github.com,2008:Repository/1/v0.1.5</id>
    <updated>2026-12-12T08:00:00Z</updated>
    <link rel="alternate" type="text/html" href="https://github.com/youziawa/PomeloLauncher/releases/tag/v0.1.5"/>
    <title>v0.1.5</title>
  </entry>
</feed>"#;
        let parsed = parse_releases_atom(xml);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].0, "v0.2.0-beta.1");
        assert_eq!(parsed[1].0, "v0.1.5");
        assert_eq!(parsed[1].1, "2026-12-12T08:00:00Z");
    }
}
