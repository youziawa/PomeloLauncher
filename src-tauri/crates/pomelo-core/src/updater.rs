//! 启动器自动更新模块：GitHub Releases 双通道（stable / beta）检查、SHA-256 校验与便携单文件热替换。

use crate::error::{PomeloError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const GITHUB_REPO: &str = "youziawa/PomeloLauncher";
pub const RELEASES_API_URL: &str = "https://api.github.com/repos/youziawa/PomeloLauncher/releases?per_page=15";
pub const RELEASES_WEB_URL: &str = "https://github.com/youziawa/PomeloLauncher/releases";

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
    crate::http_client(
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .user_agent(format!("PomeloLauncher/{}", env!("CARGO_PKG_VERSION"))),
    )
    .build()
    .map_err(PomeloError::Http)
}

/// 查询 GitHub Releases 获取当前通道（`stable` | `beta`）最新版本信息。
pub async fn check_update(current_version: &str, channel: &str) -> Result<UpdateInfo> {
    let client = http_client()?;
    let resp = client
        .get(RELEASES_API_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(PomeloError::Http)?;

    if !resp.status().is_success() {
        let code = resp.status();
        if code.as_u16() == 404 {
            return Ok(UpdateInfo {
                current_version: current_version.to_string(),
                latest_version: current_version.to_string(),
                has_update: false,
                prerelease: false,
                published_at: String::new(),
                notes: String::new(),
                html_url: RELEASES_WEB_URL.into(),
                asset_name: None,
                download_url: None,
                asset_size: None,
                sha256: None,
            });
        }
        return Err(PomeloError::Verify(format!("更新检查返回异常状态码：{code}")));
    }

    let releases: Vec<GhRelease> = resp
        .json()
        .await
        .map_err(PomeloError::Http)?;

    let Some((mut info, sums_url)) = pick_release_for_channel(&releases, current_version, channel) else {
        return Ok(UpdateInfo {
            current_version: current_version.to_string(),
            latest_version: current_version.to_string(),
            has_update: false,
            prerelease: false,
            published_at: String::new(),
            notes: String::new(),
            html_url: RELEASES_WEB_URL.into(),
            asset_name: None,
            download_url: None,
            asset_size: None,
            sha256: None,
        });
    };

    if let (Some(url), Some(asset_name)) = (sums_url, info.asset_name.as_deref()) {
        if let Ok(r) = client.get(&url).send().await {
            if r.status().is_success() {
                if let Ok(text) = r.text().await {
                    info.sha256 = parse_sha256sums(&text, asset_name);
                }
            }
        }
    }

    Ok(info)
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
}
