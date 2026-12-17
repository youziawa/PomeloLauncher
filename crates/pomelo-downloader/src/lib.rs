//! 下载引擎：官方源/镜像重写、并发/多线程分片、流式 `.part` 断点续传、SHA1 校验、natives 解压。

use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::collections::HashSet;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};
use thiserror::Error;

pub const BMCLAPI: &str = "https://bmclapi2.bangbang93.com";
pub const ASSET_BASE: &str = "https://resources.download.minecraft.net";
const CHUNK_THRESHOLD: u64 = 4 * 1024 * 1024;
const WRITE_BUF_SIZE: usize = 256 * 1024;
const PROGRESS_THROTTLE_MS: u64 = 80;
/// 连接超时（秒）：死节点快速失败，不傻等 20s
const CONNECT_TIMEOUT_SECS: u64 = 8;
/// 小文件（< 4MB）响应头与单块读取超时
const SMALL_HEADER_TIMEOUT_SECS: u64 = 10;
const SMALL_CHUNK_READ_TIMEOUT_SECS: u64 = 10;
const SMALL_FILE_MAX_SECS: u64 = 30;
/// 大文件 / 分片响应头与单块读取超时
const LARGE_HEADER_TIMEOUT_SECS: u64 = 12;
const LARGE_CHUNK_READ_TIMEOUT_SECS: u64 = 15;
/// 低速看门狗：连续 10 秒平均速率低于 8 KB/s 强制熔断换源
const STALL_WINDOW_SECS: u64 = 10;
const STALL_MIN_BYTES_PER_WINDOW: u64 = 80 * 1024;

fn chunk_parts_for(total: u64) -> u64 {
    if total >= 64 * 1024 * 1024 {
        8
    } else if total >= 16 * 1024 * 1024 {
        6
    } else {
        4
    }
}

#[derive(Debug, Error)]
pub enum DlError {
    #[error("IO：{0}")]
    Io(#[from] std::io::Error),
    #[error("网络：{0}")]
    Http(#[from] reqwest::Error),
    #[error("校验失败：{0}")]
    Verify(String),
    #[error("解压失败：{0}")]
    Zip(String),
    #[error("下载已取消")]
    Cancelled,
}

impl DlError {
    pub fn is_cancelled(&self) -> bool {
        matches!(self, DlError::Cancelled)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CtrlState {
    paused: bool,
    cancelled: bool,
}

/// 单个下载任务的并发控制令牌（暂停 / 恢复 / 取消）。
#[derive(Clone)]
pub struct DownloadControl {
    tx: Arc<tokio::sync::watch::Sender<CtrlState>>,
}

impl Default for DownloadControl {
    fn default() -> Self {
        Self::new()
    }
}

impl DownloadControl {
    pub fn new() -> Self {
        let (tx, _) = tokio::sync::watch::channel(CtrlState::default());
        Self { tx: Arc::new(tx) }
    }

    pub fn pause(&self) {
        self.tx.send_modify(|s| {
            if !s.cancelled {
                s.paused = true;
            }
        });
    }

    pub fn resume(&self) {
        self.tx.send_modify(|s| {
            s.paused = false;
        });
    }

    pub fn cancel(&self) {
        self.tx.send_modify(|s| {
            s.cancelled = true;
            s.paused = false;
        });
    }

    pub fn is_paused(&self) -> bool {
        self.tx.borrow().paused
    }

    pub fn is_cancelled(&self) -> bool {
        self.tx.borrow().cancelled
    }

    pub async fn wait_if_paused(&self) -> DlResult<()> {
        let mut rx = self.tx.subscribe();
        let state = *rx
            .wait_for(|s| s.cancelled || !s.paused)
            .await
            .map_err(|_| DlError::Cancelled)?;
        if state.cancelled {
            Err(DlError::Cancelled)
        } else {
            Ok(())
        }
    }

    pub async fn wait_cancelled(&self) {
        let mut rx = self.tx.subscribe();
        let _ = rx.wait_for(|s| s.cancelled).await;
    }
}

pub type DlResult<T> = std::result::Result<T, DlError>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadItem {
    pub url: String,
    pub target: PathBuf,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct DownloadSummary {
    pub total: usize,
    pub downloaded: usize,
    pub skipped: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, Default)]
struct NetConfig {
    proxy_mode: String,
    proxy_url: String,
    mirror_base: Option<String>,
}

fn net_lock() -> &'static RwLock<NetConfig> {
    static NET: OnceLock<RwLock<NetConfig>> = OnceLock::new();
    NET.get_or_init(|| {
        RwLock::new(NetConfig {
            proxy_mode: "system".into(),
            proxy_url: String::new(),
            mirror_base: None,
        })
    })
}

/// `direct` 为真时不走系统代理。
pub fn set_direct(direct: bool) {
    set_net_config(if direct { "direct" } else { "system" }, "", None);
}

pub fn set_net_config(proxy_mode: &str, proxy_url: &str, custom_mirror: Option<&str>) {
    let mode = match proxy_mode.trim().to_ascii_lowercase().as_str() {
        "direct" => "direct".to_string(),
        "manual" => "manual".to_string(),
        _ => "system".to_string(),
    };
    let mirror = custom_mirror
        .map(str::trim)
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .map(|u| u.trim_end_matches('/').to_string());
    if let Ok(mut g) = net_lock().write() {
        g.proxy_mode = mode;
        g.proxy_url = proxy_url.trim().to_string();
        g.mirror_base = mirror;
    }
}

pub fn mirror_base() -> String {
    net_lock()
        .read()
        .ok()
        .and_then(|g| g.mirror_base.clone())
        .unwrap_or_else(|| BMCLAPI.to_string())
}

pub fn configure_client(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    let cfg = net_lock().read().map(|g| g.clone()).unwrap_or_default();
    match cfg.proxy_mode.as_str() {
        "direct" => builder.no_proxy(),
        "manual" if !cfg.proxy_url.is_empty() => match reqwest::Proxy::all(&cfg.proxy_url) {
            Ok(proxy) => builder.proxy(proxy),
            Err(_) => builder,
        },
        _ => builder,
    }
}

/// 在完整文件名后追加 `.part`（避免 `1.21.4.jar` 与 `1.21.4.json` 共用 `.part` 并发冲突）。
pub fn part_path(target: &Path) -> PathBuf {
    let mut os = target.as_os_str().to_os_string();
    os.push(".part");
    PathBuf::from(os)
}

/// 官方 URL → 指定镜像基址（未知主机保持原样）
pub fn mirror_url_with_base(url: &str, base: &str) -> String {
    let base = base.trim_end_matches('/');
    const RULES: &[&str] = &[
        "https://piston-meta.mojang.com/",
        "https://launchermeta.mojang.com/",
        "https://piston-data.mojang.com/",
        "https://launcher.mojang.com/",
    ];
    for prefix in RULES {
        if let Some(rest) = url.strip_prefix(prefix) {
            return format!("{}/{}", base, rest);
        }
    }
    if let Some(rest) = url.strip_prefix("https://resources.download.minecraft.net/") {
        return format!("{}/assets/{}", base, rest);
    }
    if let Some(rest) = url.strip_prefix("https://libraries.minecraft.net/") {
        return format!("{}/maven/{}", base, rest);
    }
    if let Some(rest) = url.strip_prefix("https://maven.fabricmc.net/") {
        return format!("{}/maven/{}", base, rest);
    }
    if let Some(rest) = url.strip_prefix("https://maven.minecraftforge.net/") {
        return format!("{}/maven/{}", base, rest);
    }
    if let Some(rest) = url.strip_prefix("https://maven.neoforged.net/releases/") {
        return format!("{}/maven/{}", base, rest);
    }
    if let Some(rest) = url.strip_prefix("https://maven.quiltmc.org/repository/release/") {
        return format!("{}/maven/{}", base, rest);
    }
    if let Some(rest) = url.strip_prefix("https://files.minecraftforge.net/maven/") {
        return format!("{}/maven/{}", base, rest);
    }
    url.to_string()
}

/// 校验归档文件是否可完整解析中央目录（防止无 SHA-1 的 JAR 损坏后跳过重下）。
pub fn is_valid_zip_archive(path: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    if file.metadata().map(|m| m.len() == 0).unwrap_or(true) {
        return false;
    }
    zip::ZipArchive::new(file).is_ok()
}

fn requires_zip_check(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jar" | "zip" | "mrpack"))
}

/// 官方 URL → 当前配置的镜像 URL（默认 BMCLAPI）
pub fn mirror_url(url: &str) -> String {
    mirror_url_with_base(url, &mirror_base())
}

pub fn sha1_hex(data: &[u8]) -> String {
    let mut h = Sha1::new();
    h.update(data);
    hex::encode(h.finalize())
}

pub fn sha1_file(path: &Path) -> DlResult<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha1::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

static MIRROR_FAIL_STREAK: AtomicU64 = AtomicU64::new(0);
static MIRROR_COOLDOWN_UNTIL: AtomicU64 = AtomicU64::new(0);

fn unix_secs_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn mirror_in_cooldown() -> bool {
    unix_secs_now() < MIRROR_COOLDOWN_UNTIL.load(Ordering::Relaxed)
}

fn record_mirror_outcome(ok: bool) {
    if ok {
        MIRROR_FAIL_STREAK.store(0, Ordering::Relaxed);
    } else if MIRROR_FAIL_STREAK.fetch_add(1, Ordering::Relaxed) + 1 >= 6 {
        MIRROR_FAIL_STREAK.store(0, Ordering::Relaxed);
        MIRROR_COOLDOWN_UNTIL.store(unix_secs_now().saturating_add(45), Ordering::Relaxed);
    }
}

pub struct Downloader {
    client: reqwest::Client,
    pub prefer_mirror: bool,
    pub concurrency: usize,
}

struct CachedClient {
    proxy_mode: String,
    proxy_url: String,
    client: reqwest::Client,
}

fn shared_client_lock() -> &'static RwLock<Option<CachedClient>> {
    static CLIENT: OnceLock<RwLock<Option<CachedClient>>> = OnceLock::new();
    CLIENT.get_or_init(|| RwLock::new(None))
}

/// 获取按代理配置复用的共享 HTTP 客户端（保持 TCP/TLS 连接池与 HTTP/2 自适应窗口）。
fn shared_http_client() -> reqwest::Client {
    let cfg = net_lock().read().map(|g| g.clone()).unwrap_or_default();
    if let Ok(guard) = shared_client_lock().read() {
        if let Some(c) = guard.as_ref() {
            if c.proxy_mode == cfg.proxy_mode && c.proxy_url == cfg.proxy_url {
                return c.client.clone();
            }
        }
    }
    let client = configure_client(
        reqwest::Client::builder()
            .user_agent("PomeloLauncher/0.1")
            .pool_max_idle_per_host(64)
            .pool_idle_timeout(Duration::from_secs(60))
            .tcp_nodelay(true)
            .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS))
            .read_timeout(Duration::from_secs(LARGE_CHUNK_READ_TIMEOUT_SECS)),
    )
    .build()
    .expect("http client");
    if let Ok(mut guard) = shared_client_lock().write() {
        *guard = Some(CachedClient {
            proxy_mode: cfg.proxy_mode,
            proxy_url: cfg.proxy_url,
            client: client.clone(),
        });
    }
    client
}

impl Downloader {
    pub fn new(prefer_mirror: bool, concurrency: usize) -> Self {
        Downloader {
            client: shared_http_client(),
            prefer_mirror,
            concurrency: concurrency.clamp(1, 64),
        }
    }

    pub async fn download(&self, item: &DownloadItem) -> DlResult<bool> {
        let ctrl = DownloadControl::new();
        self.download_controlled(item, &ctrl).await
    }

    pub async fn download_controlled(&self, item: &DownloadItem, ctrl: &DownloadControl) -> DlResult<bool> {
        self.download_into(item, &AtomicU64::new(0), ctrl, None, None, true, None).await
    }

    pub async fn download_controlled_with_progress<F>(
        &self,
        item: &DownloadItem,
        ctrl: &DownloadControl,
        on_bytes: F,
    ) -> DlResult<bool>
    where
        F: Fn(u64, Option<u64>) + Send + Sync + 'static,
    {
        let discovered_total = Arc::new(AtomicU64::new(item.size.unwrap_or(0)));
        let cb: Arc<dyn Fn(u64) + Send + Sync> = {
            let discovered_total = Arc::clone(&discovered_total);
            Arc::new(move |b| {
                let tot = discovered_total.load(Ordering::Relaxed);
                on_bytes(b, (tot > 0).then_some(tot));
            })
        };
        self.download_into(
            item,
            &AtomicU64::new(0),
            ctrl,
            Some(&cb),
            Some(discovered_total.as_ref()),
            true,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn download_into(
        &self,
        item: &DownloadItem,
        counted: &AtomicU64,
        ctrl: &DownloadControl,
        on_bytes: Option<&Arc<dyn Fn(u64) + Send + Sync>>,
        discovered_total: Option<&AtomicU64>,
        probe_unknown_size: bool,
        created_dirs: Option<&Arc<Mutex<HashSet<PathBuf>>>>,
    ) -> DlResult<bool> {
        ctrl.wait_if_paused().await?;
        if item.target.exists() {
            let target = item.target.clone();
            let expected_size = item.size;
            let expected_sha1 = item.sha1.clone();
            let content_ok = tokio::task::spawn_blocking(move || {
                let size_ok = match expected_size {
                    Some(exp) => std::fs::metadata(&target).map(|m| m.len() == exp).unwrap_or(false),
                    None => true,
                };
                if !size_ok {
                    return false;
                }
                match expected_sha1 {
                    Some(expected) => sha1_file(&target)
                        .map(|h| h.eq_ignore_ascii_case(&expected))
                        .unwrap_or(false),
                    None if requires_zip_check(&target) => is_valid_zip_archive(&target),
                    None => std::fs::metadata(&target).map(|m| m.len() > 0).unwrap_or(false),
                }
            })
            .await
            .unwrap_or(false);
            if content_ok {
                return Ok(false);
            }
            let _ = std::fs::remove_file(&item.target);
        }
        if let Some(dir) = item.target.parent() {
            let need_create = match created_dirs {
                Some(cache) => cache.lock().map(|mut s| s.insert(dir.to_path_buf())).unwrap_or(true),
                None => true,
            };
            if need_create {
                std::fs::create_dir_all(dir)?;
            }
        }
        let primary = item.url.clone();
        let mirror = mirror_url(&item.url);
        // 交错轮询源顺序：[主源, 备用源, 主源, 备用源]，单节点抽风第一次失败立刻毫秒级切换备用源；
        // 若镜像连续失败触发短时熔断冷却，则优先官方源并将镜像降级为备源，避免批量小文件逐一超时。
        let mut schedule: Vec<String> = if mirror != primary {
            let use_mirror_first = self.prefer_mirror && !mirror_in_cooldown();
            let (first, second) = if use_mirror_first {
                (mirror.clone(), primary.clone())
            } else {
                (primary.clone(), mirror.clone())
            };
            vec![first.clone(), second.clone(), first, second]
        } else {
            vec![primary.clone(), primary.clone()]
        };

        let mut last_err: Option<DlError> = None;
        let mut idx = 0usize;
        while idx < schedule.len() {
            ctrl.wait_if_paused().await?;
            let url = schedule[idx].clone();
            let is_mirror_attempt = mirror != primary && url == mirror;
            let was_paused = std::sync::atomic::AtomicBool::new(false);
            match self
                .fetch_one(
                    &url,
                    item,
                    counted,
                    ctrl,
                    on_bytes,
                    discovered_total,
                    &was_paused,
                    probe_unknown_size,
                )
                .await
            {
                Ok(()) => {
                    if is_mirror_attempt {
                        record_mirror_outcome(true);
                    }
                    return Ok(true);
                }
                Err(DlError::Cancelled) => return Err(DlError::Cancelled),
                Err(e) => {
                    if is_mirror_attempt && !was_paused.load(Ordering::Relaxed) {
                        record_mirror_outcome(false);
                    }
                    if was_paused.load(Ordering::Relaxed) && schedule.len() < 8 {
                        schedule.push(url.clone());
                    }
                    last_err = Some(e);
                    idx += 1;
                    if idx < schedule.len() {
                        // 切换到不同源时零等待立即发起；同源重试仅短暂退避 150ms
                        if schedule[idx] == url {
                            tokio::select! {
                                biased;
                                _ = ctrl.wait_cancelled() => return Err(DlError::Cancelled),
                                _ = tokio::time::sleep(Duration::from_millis(150)) => {}
                            }
                        }
                    }
                }
            }
        }
        Err(last_err.unwrap_or_else(|| DlError::Verify("无可用下载源".into())))
    }

    #[allow(clippy::too_many_arguments)]
    async fn fetch_one(
        &self,
        url: &str,
        item: &DownloadItem,
        bytes_done: &AtomicU64,
        ctrl: &DownloadControl,
        on_bytes: Option<&Arc<dyn Fn(u64) + Send + Sync>>,
        discovered_total: Option<&AtomicU64>,
        saw_pause: &std::sync::atomic::AtomicBool,
        probe_unknown_size: bool,
    ) -> DlResult<()> {
        ctrl.wait_if_paused().await?;
        let part = part_path(&item.target);
        let have = if part.is_file() { std::fs::metadata(&part)?.len() } else { 0 };
        let is_known_small = item.size.is_some_and(|s| s < CHUNK_THRESHOLD);
        let header_timeout = Duration::from_secs(if is_known_small {
            SMALL_HEADER_TIMEOUT_SECS
        } else {
            LARGE_HEADER_TIMEOUT_SECS
        });

        // 无续传残片且为已知大文件（或单文件未知大小经 HEAD 探测 >= 4MB）时，启用原地并行分片下载
        let should_try_chunked = have == 0
            && (item.size.is_some_and(|s| s >= CHUNK_THRESHOLD)
                || (item.size.is_none() && probe_unknown_size));
        if should_try_chunked {
            if let Ok(total) = self.probe_range_size(url, ctrl).await {
                if let Some(dt) = discovered_total {
                    if total > 0 {
                        dt.store(total, Ordering::Relaxed);
                    }
                }
                if total >= CHUNK_THRESHOLD {
                    match self.fetch_chunked_inplace(url, &part, total, bytes_done, ctrl, on_bytes).await {
                        Ok(()) => return self.finish_part_async(&part, item, None).await,
                        Err(DlError::Cancelled) => {
                            let _ = std::fs::remove_file(&part);
                            return Err(DlError::Cancelled);
                        }
                        Err(_) => {
                            let _ = std::fs::remove_file(&part);
                        }
                    }
                }
            }
        }

        let mut req = self.client.get(url);
        if have > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
        }
        let resp = tokio::select! {
            biased;
            _ = ctrl.wait_cancelled() => return Err(DlError::Cancelled),
            r = tokio::time::timeout(header_timeout, req.send()) => {
                r.map_err(|_| DlError::Verify("响应头超时".into()))??
            }
        };
        let status = resp.status();
        if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && have > 0 {
            let _ = std::fs::remove_file(&part);
            let again = tokio::select! {
                biased;
                _ = ctrl.wait_cancelled() => return Err(DlError::Cancelled),
                r = tokio::time::timeout(header_timeout, self.client.get(url).send()) => {
                    r.map_err(|_| DlError::Verify("响应头超时".into()))??
                }
            };
            if !again.status().is_success() {
                return Err(DlError::Verify(format!("HTTP {}", again.status().as_u16())));
            }
            let sha1 = self
                .stream_to_file(
                    again,
                    &part,
                    false,
                    0,
                    item.sha1.is_some(),
                    is_known_small,
                    bytes_done,
                    ctrl,
                    on_bytes,
                    discovered_total,
                    saw_pause,
                )
                .await?;
            return self.finish_part_async(&part, item, sha1).await;
        }
        if !status.is_success() {
            return Err(DlError::Verify(format!("HTTP {}", status.as_u16())));
        }
        let append = have > 0 && status == reqwest::StatusCode::PARTIAL_CONTENT;
        let expected_existing = if append { have } else { 0 };
        let sha1 = self
            .stream_to_file(
                resp,
                &part,
                append,
                expected_existing,
                item.sha1.is_some(),
                is_known_small,
                bytes_done,
                ctrl,
                on_bytes,
                discovered_total,
                saw_pause,
            )
            .await?;
        self.finish_part_async(&part, item, sha1).await
    }

    async fn probe_range_size(&self, url: &str, ctrl: &DownloadControl) -> DlResult<u64> {
        let resp = tokio::select! {
            biased;
            _ = ctrl.wait_cancelled() => return Err(DlError::Cancelled),
            r = tokio::time::timeout(Duration::from_secs(SMALL_HEADER_TIMEOUT_SECS), self.client.head(url).send()) => {
                r.map_err(|_| DlError::Verify("HEAD 超时".into()))??
            }
        };
        if !resp.status().is_success() {
            return Err(DlError::Verify("HEAD failed".into()));
        }
        let accepts = resp
            .headers()
            .get(reqwest::header::ACCEPT_RANGES)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("bytes"));
        let len = resp
            .headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        if accepts && len >= CHUNK_THRESHOLD {
            Ok(len)
        } else {
            Err(DlError::Verify("range unsupported".into()))
        }
    }

    /// 预分配目标 `.part` 文件，各分片通过独立句柄 `Seek` 原地并行写入，单分片支持独立重试与龟速看门狗。
    async fn fetch_chunked_inplace(
        &self,
        url: &str,
        part: &Path,
        total: u64,
        bytes_done: &AtomicU64,
        ctrl: &DownloadControl,
        on_bytes: Option<&Arc<dyn Fn(u64) + Send + Sync>>,
    ) -> DlResult<()> {
        {
            let f = std::fs::File::create(part)?;
            f.set_len(total)?;
        }

        let parts = chunk_parts_for(total);
        let chunk_size = total.div_ceil(parts);
        let mut ranges = Vec::with_capacity(parts as usize);
        let mut start = 0u64;
        while start < total {
            let end = (start + chunk_size - 1).min(total - 1);
            ranges.push((start, end));
            start = end + 1;
        }

        let part_buf = part.to_path_buf();
        let results: Vec<DlResult<()>> = futures::future::join_all(ranges.iter().map(|(s, e)| {
            let client = self.client.clone();
            let url = url.to_string();
            let part_path = part_buf.clone();
            let s = *s;
            let e = *e;
            let expected = (e - s) + 1;
            let ctrl = ctrl.clone();
            let on_bytes = on_bytes.cloned();
            async move {
                // 单个分片独立支持最多 2 次重试，不再因单片抖动作废整个大文件
                let mut seg_err: Option<DlError> = None;
                for seg_attempt in 0..3usize {
                    if seg_attempt > 0 {
                        tokio::select! {
                            biased;
                            _ = ctrl.wait_cancelled() => return Err(DlError::Cancelled),
                            _ = tokio::time::sleep(Duration::from_millis(200)) => {}
                        }
                    }
                    ctrl.wait_if_paused().await?;
                    let resp = match tokio::select! {
                        biased;
                        _ = ctrl.wait_cancelled() => return Err(DlError::Cancelled),
                        r = tokio::time::timeout(
                            Duration::from_secs(LARGE_HEADER_TIMEOUT_SECS),
                            client
                                .get(&url)
                                .header(reqwest::header::RANGE, format!("bytes={s}-{e}"))
                                .send()
                        ) => r,
                    } {
                        Ok(Ok(r)) => r,
                        Ok(Err(e)) => {
                            seg_err = Some(DlError::Http(e));
                            continue;
                        }
                        Err(_) => {
                            seg_err = Some(DlError::Verify("分片响应头超时".into()));
                            continue;
                        }
                    };
                    if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
                        return Err(DlError::Verify("missing 206".into()));
                    }
                    let mut raw_file = std::fs::OpenOptions::new().write(true).open(&part_path)?;
                    raw_file.seek(SeekFrom::Start(s))?;
                    let mut writer = BufWriter::with_capacity(WRITE_BUF_SIZE, raw_file);
                    let mut written = 0u64;
                    let mut pending = 0u64;
                    let mut win_start = Instant::now();
                    let mut win_bytes = 0u64;
                    let mut stream = resp.bytes_stream();
                    let mut failed_seg: Option<DlError> = None;
                    loop {
                        if ctrl.is_cancelled() {
                            return Err(DlError::Cancelled);
                        }
                        if ctrl.is_paused() {
                            writer.flush()?;
                            ctrl.wait_if_paused().await?;
                            win_start = Instant::now();
                            win_bytes = 0;
                        }
                        let next = tokio::select! {
                            biased;
                            _ = ctrl.wait_cancelled() => return Err(DlError::Cancelled),
                            item = tokio::time::timeout(
                                Duration::from_secs(LARGE_CHUNK_READ_TIMEOUT_SECS),
                                stream.next()
                            ) => item,
                        };
                        let chunk = match next {
                            Ok(Some(c)) => c,
                            Ok(None) => break,
                            Err(_) => {
                                failed_seg = Some(DlError::Verify("分片读取超时".into()));
                                break;
                            }
                        };
                        let bytes = match chunk {
                            Ok(b) => b,
                            Err(e) => {
                                failed_seg = Some(DlError::Http(e));
                                break;
                            }
                        };
                        let len = bytes.len() as u64;
                        if written + len > expected {
                            failed_seg = Some(DlError::Verify("segment overflow".into()));
                            break;
                        }
                        writer.write_all(&bytes)?;
                        written += len;
                        win_bytes += len;
                        let total_now = bytes_done.fetch_add(len, Ordering::Relaxed) + len;
                        pending += len;
                        if let Some(cb) = &on_bytes {
                            if pending >= 131_072 {
                                pending = 0;
                                cb(total_now);
                            }
                        }
                        // 龟速看门狗：连续 10s 均速 < 8 KB/s 主动断流重试
                        if win_start.elapsed() >= Duration::from_secs(STALL_WINDOW_SECS) {
                            if win_bytes < STALL_MIN_BYTES_PER_WINDOW {
                                failed_seg = Some(DlError::Verify("分片连接过慢，自动重试".into()));
                                break;
                            }
                            win_start = Instant::now();
                            win_bytes = 0;
                        }
                    }
                    let _ = writer.flush();
                    if let Some(cb) = &on_bytes {
                        if pending > 0 {
                            cb(bytes_done.load(Ordering::Relaxed));
                        }
                    }
                    if let Some(err) = failed_seg {
                        seg_err = Some(err);
                        continue;
                    }
                    if written != expected {
                        seg_err = Some(DlError::Verify("segment length mismatch".into()));
                        continue;
                    }
                    return Ok(());
                }
                Err(seg_err.unwrap_or_else(|| DlError::Verify("segment failed".into())))
            }
        }))
        .await;

        let cancelled = results.iter().any(|r| matches!(r, Err(DlError::Cancelled)));
        let ok = results.iter().all(|r| r.is_ok());
        if !ok {
            let _ = std::fs::remove_file(part);
            if cancelled {
                return Err(DlError::Cancelled);
            }
            return Err(DlError::Verify("chunked download failed".into()));
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn stream_to_file(
        &self,
        resp: reqwest::Response,
        part: &Path,
        append: bool,
        expected_existing: u64,
        compute_sha1: bool,
        is_known_small: bool,
        bytes_done: &AtomicU64,
        ctrl: &DownloadControl,
        on_bytes: Option<&Arc<dyn Fn(u64) + Send + Sync>>,
        discovered_total: Option<&AtomicU64>,
        saw_pause: &std::sync::atomic::AtomicBool,
    ) -> DlResult<Option<String>> {
        let raw_file = if append {
            let f = match std::fs::OpenOptions::new().write(true).append(true).open(part) {
                Ok(f) => f,
                Err(_) => {
                    let _ = std::fs::remove_file(part);
                    return Err(DlError::Verify("续传分片已失效，重新完整下载".into()));
                }
            };
            if f.metadata().map(|m| m.len()).unwrap_or(u64::MAX) != expected_existing {
                drop(f);
                let _ = std::fs::remove_file(part);
                return Err(DlError::Verify("续传分片长度不一致，重新完整下载".into()));
            }
            f
        } else {
            std::fs::File::create(part)?
        };
        let mut writer = BufWriter::with_capacity(WRITE_BUF_SIZE, raw_file);
        let mut hasher = if !append && compute_sha1 {
            Some(Sha1::new())
        } else {
            None
        };
        let expected_chunk_len = resp.content_length();
        if let (Some(dt), Some(len)) = (discovered_total, expected_chunk_len) {
            let full_len = expected_existing.saturating_add(len);
            if full_len > 0 {
                dt.store(full_len, Ordering::Relaxed);
            }
        }
        let treat_small = is_known_small
            || expected_chunk_len.is_some_and(|len| len < CHUNK_THRESHOLD);
        let chunk_timeout = Duration::from_secs(if treat_small {
            SMALL_CHUNK_READ_TIMEOUT_SECS
        } else {
            LARGE_CHUNK_READ_TIMEOUT_SECS
        });
        let mut active_elapsed = Duration::ZERO;
        let mut active_since = Instant::now();
        let mut win_start = Instant::now();
        let mut win_bytes = 0u64;
        let mut written = 0u64;
        let mut stream = resp.bytes_stream();
        let mut pending = 0u64;
        loop {
            if ctrl.is_cancelled() {
                drop(writer);
                let _ = std::fs::remove_file(part);
                return Err(DlError::Cancelled);
            }
            if ctrl.is_paused() {
                saw_pause.store(true, Ordering::Relaxed);
                active_elapsed += active_since.elapsed();
                writer.flush()?;
                if let Err(e) = ctrl.wait_if_paused().await {
                    drop(writer);
                    let _ = std::fs::remove_file(part);
                    return Err(e);
                }
                active_since = Instant::now();
                win_start = Instant::now();
                win_bytes = 0;
            }
            let next = tokio::select! {
                biased;
                _ = ctrl.wait_cancelled() => {
                    drop(writer);
                    let _ = std::fs::remove_file(part);
                    return Err(DlError::Cancelled);
                }
                item = tokio::time::timeout(chunk_timeout, stream.next()) => item,
            };
            let chunk = match next {
                Ok(Some(c)) => c,
                Ok(None) => break,
                Err(_) => {
                    drop(writer);
                    if !append {
                        let _ = std::fs::remove_file(part);
                    }
                    return Err(DlError::Verify("读取响应流超时".into()));
                }
            };
            let bytes = chunk?;
            if let Some(h) = hasher.as_mut() {
                h.update(&bytes);
            }
            writer.write_all(&bytes)?;
            let len = bytes.len() as u64;
            written += len;
            win_bytes += len;
            let total_now = bytes_done.fetch_add(len, Ordering::Relaxed) + len;
            pending += len;
            if let Some(cb) = on_bytes {
                if pending >= 131_072 {
                    pending = 0;
                    cb(total_now);
                }
            }
            // 小文件总时长上限保护（防止龟速滴水连接永久卡住 99%）
            if treat_small && active_elapsed + active_since.elapsed() >= Duration::from_secs(SMALL_FILE_MAX_SECS) {
                drop(writer);
                if !append {
                    let _ = std::fs::remove_file(part);
                }
                return Err(DlError::Verify("小文件下载超时，自动切换备用源".into()));
            }
            // 大文件龟速看门狗
            if !treat_small && win_start.elapsed() >= Duration::from_secs(STALL_WINDOW_SECS) {
                if win_bytes < STALL_MIN_BYTES_PER_WINDOW {
                    drop(writer);
                    return Err(DlError::Verify("连接速率过低，自动切换备用源".into()));
                }
                win_start = Instant::now();
                win_bytes = 0;
            }
        }
        if let Some(cb) = on_bytes {
            if pending > 0 {
                cb(bytes_done.load(Ordering::Relaxed));
            }
        }
        writer.flush()?;
        drop(writer);
        if let Some(exp) = expected_chunk_len {
            if written != exp {
                if !append {
                    let _ = std::fs::remove_file(part);
                }
                return Err(DlError::Verify(format!("响应流提前中断：{written}/{exp} 字节")));
            }
        }
        Ok(hasher.map(|h| hex::encode(h.finalize())))
    }

    async fn finish_part_async(
        &self,
        part: &Path,
        item: &DownloadItem,
        precomputed_sha1: Option<String>,
    ) -> DlResult<()> {
        let part = part.to_path_buf();
        let target = item.target.clone();
        let expected_size = item.size;
        let expected_sha1 = item.sha1.clone();
        tokio::task::spawn_blocking(move || {
            if let Some(expected_size) = expected_size {
                let actual_size = std::fs::metadata(&part)?.len();
                if actual_size != expected_size {
                    let _ = std::fs::remove_file(&part);
                    return Err(DlError::Verify(format!(
                        "{} 文件大小不匹配：期望 {}，实际 {}",
                        target.display(),
                        expected_size,
                        actual_size
                    )));
                }
            }
            if let Some(expected) = &expected_sha1 {
                let actual = match precomputed_sha1 {
                    Some(h) => h,
                    None => sha1_file(&part)?,
                };
                if !actual.eq_ignore_ascii_case(expected) {
                    let _ = std::fs::remove_file(&part);
                    return Err(DlError::Verify(format!(
                        "{} 校验失败：期望 {}，实际 {}",
                        target.display(),
                        expected,
                        actual
                    )));
                }
            } else if requires_zip_check(&target) && !is_valid_zip_archive(&part) {
                let _ = std::fs::remove_file(&part);
                return Err(DlError::Verify(format!(
                    "{} 归档结构损坏（非合法 JAR/ZIP）",
                    target.display()
                )));
            }
            if target.exists() {
                let _ = std::fs::remove_file(&target);
            }
            std::fs::rename(&part, &target)?;
            Ok(())
        })
        .await
        .map_err(|e| DlError::Verify(format!("校验任务异常：{e}")))?
    }

    /// 批量下载（带并发），返回汇总
    pub async fn download_all(&self, items: Vec<DownloadItem>) -> DlResult<DownloadSummary> {
        self.download_all_with_progress(items, |_, _, _| {}).await
    }

    /// 批量下载 + 进度回调（完成文件数，累计字节）
    pub async fn download_all_with_progress<F>(
        &self,
        items: Vec<DownloadItem>,
        on_progress: F,
    ) -> DlResult<DownloadSummary>
    where
        F: Fn(usize, usize, u64) + Send + Sync + 'static,
    {
        let ctrl = DownloadControl::new();
        self.download_all_controlled_with_progress(items, &ctrl, on_progress).await
    }

    /// 批量下载 + 暂停/恢复/取消控制 + 进度回调（LPT 大文件优先调度 + 80ms 节流降 CPU）
    pub async fn download_all_controlled_with_progress<F>(
        &self,
        items: Vec<DownloadItem>,
        ctrl: &DownloadControl,
        on_progress: F,
    ) -> DlResult<DownloadSummary>
    where
        F: Fn(usize, usize, u64) + Send + Sync + 'static,
    {
        let mut seen_targets = std::collections::HashSet::new();
        let mut unique_items: Vec<DownloadItem> = items
            .into_iter()
            .filter(|item| seen_targets.insert(item.target.clone()))
            .collect();
        // LPT 调度：大文件优先启动，小文件填缝，消除尾部单个大文件长尾等待
        unique_items.sort_by(|a, b| b.size.unwrap_or(0).cmp(&a.size.unwrap_or(0)));
        let total = unique_items.len();
        let probe_unknown = total <= 4;
        let created_dirs: Arc<Mutex<HashSet<PathBuf>>> = Arc::new(Mutex::new(HashSet::new()));
        let done = Arc::new(AtomicUsize::new(0));
        let bytes = Arc::new(AtomicU64::new(0));
        let started = Instant::now();
        let last_emit_ms = Arc::new(AtomicU64::new(0));
        let cb: Arc<F> = Arc::new(on_progress);
        let emit_throttled = {
            let last_emit_ms = last_emit_ms.clone();
            let cb = cb.clone();
            Arc::new(move |n: usize, b: u64, force: bool| {
                let now_ms = started.elapsed().as_millis() as u64;
                if force {
                    last_emit_ms.store(now_ms, Ordering::Relaxed);
                    cb(n, total, b);
                    return;
                }
                let prev = last_emit_ms.load(Ordering::Relaxed);
                if now_ms.saturating_sub(prev) >= PROGRESS_THROTTLE_MS
                    && last_emit_ms
                        .compare_exchange(prev, now_ms, Ordering::Relaxed, Ordering::Relaxed)
                        .is_ok()
                {
                    cb(n, total, b);
                }
            })
        };
        let byte_cb: Arc<dyn Fn(u64) + Send + Sync> = Arc::new({
            let done = done.clone();
            let emit_throttled = emit_throttled.clone();
            move |b: u64| {
                emit_throttled(done.load(Ordering::Relaxed), b, false);
            }
        });
        let results: Vec<DlResult<bool>> = stream::iter(unique_items)
            .map(|item| {
                let done = done.clone();
                let bytes = bytes.clone();
                let ctrl = ctrl.clone();
                let byte_cb = byte_cb.clone();
                let emit_throttled = emit_throttled.clone();
                let created_dirs = created_dirs.clone();
                async move {
                    if ctrl.is_cancelled() {
                        return Err(DlError::Cancelled);
                    }
                    let result = self
                        .download_into(&item, &bytes, &ctrl, Some(&byte_cb), None, probe_unknown, Some(&created_dirs))
                        .await;
                    if !matches!(result, Err(DlError::Cancelled)) {
                        let n = done.fetch_add(1, Ordering::SeqCst) + 1;
                        emit_throttled(n, bytes.load(Ordering::Relaxed), n == total);
                    }
                    result
                }
            })
            .buffer_unordered(self.concurrency)
            .collect()
            .await;

        if ctrl.is_cancelled() || results.iter().any(|r| matches!(r, Err(DlError::Cancelled))) {
            return Err(DlError::Cancelled);
        }

        let mut summary = DownloadSummary { total, ..Default::default() };
        for r in results {
            match r {
                Ok(true) => summary.downloaded += 1,
                Ok(false) => summary.skipped += 1,
                Err(e) => {
                    summary.failed += 1;
                    tracing::warn!("下载失败：{e}");
                }
            }
        }
        Ok(summary)
    }
}

/// 解压 natives（跳过 META-INF、排除规则命中项），拒绝路径穿越。
pub fn extract_natives(jar: &Path, out_dir: &Path, excludes: &[String]) -> DlResult<()> {
    std::fs::create_dir_all(out_dir)?;
    let file = std::fs::File::open(jar)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| DlError::Zip(e.to_string()))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| DlError::Zip(e.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        if name.starts_with("META-INF/") {
            continue;
        }
        if excludes.iter().any(|ex| name.starts_with(ex)) {
            continue;
        }
        if name.starts_with("__MACOSX") || name.contains("/.") {
            continue;
        }
        let Some(enclosed) = entry.enclosed_name() else { continue };
        let dest = out_dir.join(enclosed);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::fs::File::create(&dest)?;
        std::io::copy(&mut entry, &mut out)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_of_hello() {
        assert_eq!(sha1_hex(b"hello"), "aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d");
    }

    #[test]
    fn part_paths_keep_full_filename_distinct() {
        let jar = part_path(Path::new("versions/1.21.4/1.21.4.jar"));
        let json = part_path(Path::new("versions/1.21.4/1.21.4.json"));
        assert_ne!(jar, json);
        assert_eq!(jar, PathBuf::from("versions/1.21.4/1.21.4.jar.part"));
        assert_eq!(json, PathBuf::from("versions/1.21.4/1.21.4.json.part"));
    }

    #[test]
    fn mirror_rewrite_supports_default_and_custom_base() {
        assert_eq!(
            mirror_url("https://piston-data.mojang.com/v1/objects/abc/client.jar"),
            "https://bmclapi2.bangbang93.com/v1/objects/abc/client.jar"
        );
        assert_eq!(
            mirror_url("https://resources.download.minecraft.net/ab/abcdef"),
            "https://bmclapi2.bangbang93.com/assets/ab/abcdef"
        );
        assert_eq!(
            mirror_url("https://libraries.minecraft.net/org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar"),
            "https://bmclapi2.bangbang93.com/maven/org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar"
        );
        assert_eq!(
            mirror_url_with_base("https://libraries.minecraft.net/a/b.jar", "https://mirror.example.com/"),
            "https://mirror.example.com/maven/a/b.jar"
        );
        assert_eq!(
            mirror_url("https://maven.fabricmc.net/net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar"),
            "https://bmclapi2.bangbang93.com/maven/net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar"
        );
        assert_eq!(mirror_url("https://example.com/x"), "https://example.com/x");
    }

    #[test]
    fn corrupt_jar_without_sha1_is_rejected_by_zip_check() {
        let root = std::env::temp_dir().join(format!("pomelo-zip-chk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let bad_jar = root.join("broken.jar");
        std::fs::write(&bad_jar, b"not-a-valid-zip-central-directory").unwrap();
        assert!(!is_valid_zip_archive(&bad_jar));

        let good_jar = root.join("valid.jar");
        let file = std::fs::File::create(&good_jar).unwrap();
        let mut zw = zip::ZipWriter::new(file);
        zw.start_file("META-INF/MANIFEST.MF", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut zw, b"Manifest-Version: 1.0\r\n").unwrap();
        zw.finish().unwrap();
        assert!(is_valid_zip_archive(&good_jar));

        let _ = std::fs::remove_dir_all(&root);
    }

    async fn spawn_slow_server(payload: &'static [u8], chunk: usize, delay_ms: u64) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let _ = sock.read(&mut buf).await;
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload.len()
                    );
                    if sock.write_all(header.as_bytes()).await.is_err() {
                        return;
                    }
                    for part in payload.chunks(chunk) {
                        if sock.write_all(part).await.is_err() {
                            return;
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                    }
                });
            }
        });
        format!("http://{addr}/test.bin")
    }

    #[tokio::test]
    async fn pause_and_resume_completes_download_and_verifies_sha1() {
        set_net_config("direct", "", None);
        let payload = b"pomelo-pause-resume-payload-0123456789abcdef";
        let url = spawn_slow_server(payload, 8, 25).await;
        let root = std::env::temp_dir().join(format!("pomelo-dl-pause-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let target = root.join("file.bin");
        let item = DownloadItem {
            url,
            target: target.clone(),
            sha1: Some(sha1_hex(payload)),
            size: Some(payload.len() as u64),
        };

        let ctrl = DownloadControl::new();
        let ctrl2 = ctrl.clone();
        let handle = tokio::spawn(async move {
            let dl = Downloader::new(false, 1);
            dl.download_controlled(&item, &ctrl2).await
        });

        tokio::time::sleep(std::time::Duration::from_millis(35)).await;
        ctrl.pause();
        assert!(ctrl.is_paused());
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        assert!(!target.exists(), "暂停期间不应完成写入目标文件");

        ctrl.resume();
        let res = handle.await.unwrap();
        assert!(matches!(res, Ok(true)));
        assert_eq!(std::fs::read(&target).unwrap(), payload);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn cancel_aborts_inflight_download_and_removes_part() {
        set_net_config("direct", "", None);
        let payload = b"pomelo-cancel-payload-0123456789abcdefghijklmnopqrstuvwxyz";
        let url = spawn_slow_server(payload, 4, 40).await;
        let root = std::env::temp_dir().join(format!("pomelo-dl-cancel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let target = root.join("cancel.bin");
        let part = part_path(&target);
        let item = DownloadItem {
            url,
            target: target.clone(),
            sha1: None,
            size: Some(payload.len() as u64),
        };

        let ctrl = DownloadControl::new();
        let ctrl2 = ctrl.clone();
        let handle = tokio::spawn(async move {
            let dl = Downloader::new(false, 1);
            dl.download_controlled(&item, &ctrl2).await
        });

        tokio::time::sleep(std::time::Duration::from_millis(45)).await;
        ctrl.cancel();
        let res = handle.await.unwrap();
        assert!(matches!(res, Err(DlError::Cancelled)));
        assert!(!target.exists());
        assert!(!part.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rewrites_neoforge_quilt_and_files_forge_maven_urls() {
        let base = "https://bmclapi2.bangbang93.com";
        assert_eq!(
            mirror_url_with_base(
                "https://maven.neoforged.net/releases/net/neoforged/neoforge/21.1.1/neoforge-21.1.1.jar",
                base
            ),
            "https://bmclapi2.bangbang93.com/maven/net/neoforged/neoforge/21.1.1/neoforge-21.1.1.jar"
        );
        assert_eq!(
            mirror_url_with_base(
                "https://maven.quiltmc.org/repository/release/org/quiltmc/quilt-loader/0.26.0/quilt-loader-0.26.0.jar",
                base
            ),
            "https://bmclapi2.bangbang93.com/maven/org/quiltmc/quilt-loader/0.26.0/quilt-loader-0.26.0.jar"
        );
        assert_eq!(
            mirror_url_with_base(
                "https://files.minecraftforge.net/maven/net/minecraftforge/forge/1.21.1-52.1.21/forge-1.21.1-52.1.21.jar",
                base
            ),
            "https://bmclapi2.bangbang93.com/maven/net/minecraftforge/forge/1.21.1-52.1.21/forge-1.21.1-52.1.21.jar"
        );
    }

    #[tokio::test]
    async fn chunked_inplace_download_with_unknown_size_verifies_sha1() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        set_net_config("direct", "", None);
        // 4.5 MiB 合成负载，确保触发 Range 原地并行分片且无需预先提供 item.size
        let total_len = (4 * 1024 * 1024 + 512 * 1024) as usize;
        let payload: Arc<Vec<u8>> = Arc::new((0..total_len).map(|i| ((i * 31 + 7) & 0xff) as u8).collect());
        let expected_sha1 = sha1_hex(&payload);
        let range_hits = Arc::new(AtomicUsize::new(0));

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let payload_srv = payload.clone();
        let range_hits_srv = range_hits.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let data = payload_srv.clone();
                let hits = range_hits_srv.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = match sock.read(&mut buf).await {
                        Ok(n) if n > 0 => n,
                        _ => return,
                    };
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if req.starts_with("HEAD ") {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        return;
                    }
                    if let Some(line) = req.lines().find(|l| l.to_ascii_lowercase().starts_with("range: bytes=")) {
                        let spec = line.split('=').nth(1).unwrap_or("").trim();
                        let mut parts = spec.split('-');
                        let s = parts.next().unwrap_or("0").parse::<usize>().unwrap_or(0);
                        let e = parts.next().unwrap_or("0").parse::<usize>().unwrap_or(data.len() - 1);
                        let slice = &data[s..=e];
                        hits.fetch_add(1, Ordering::Relaxed);
                        let resp = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {s}-{e}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            data.len(),
                            slice.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        let _ = sock.write_all(slice).await;
                    }
                });
            }
        });

        let root = std::env::temp_dir().join(format!("pomelo-dl-chunked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let target = root.join("large.bin");
        let item = DownloadItem {
            url: format!("http://{addr}/large.bin"),
            target: target.clone(),
            sha1: Some(expected_sha1),
            size: None,
        };
        let dl = Downloader::new(false, 4);
        let res = dl.download(&item).await.unwrap();
        assert!(res);
        assert_eq!(range_hits.load(Ordering::Relaxed), 4, "4.5MiB 应触发 4 分片原地并行下载");
        assert_eq!(std::fs::read(&target).unwrap(), *payload);
        // 确认无残留临时文件
        let leftovers: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(leftovers, vec!["large.bin"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn chunked_segment_retries_independently_without_restarting_whole_file() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        set_net_config("direct", "", None);
        let total_len = (4 * 1024 * 1024 + 256 * 1024) as usize;
        let payload: Arc<Vec<u8>> = Arc::new((0..total_len).map(|i| ((i * 17 + 3) & 0xff) as u8).collect());
        let expected_sha1 = sha1_hex(&payload);
        let range_hits = Arc::new(AtomicUsize::new(0));
        let failed_once = Arc::new(std::sync::atomic::AtomicBool::new(false));

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let payload_srv = payload.clone();
        let range_hits_srv = range_hits.clone();
        let failed_once_srv = failed_once.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let data = payload_srv.clone();
                let hits = range_hits_srv.clone();
                let failed = failed_once_srv.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = match sock.read(&mut buf).await {
                        Ok(n) if n > 0 => n,
                        _ => return,
                    };
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if req.starts_with("HEAD ") {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        return;
                    }
                    if let Some(line) = req.lines().find(|l| l.to_ascii_lowercase().starts_with("range: bytes=")) {
                        let spec = line.split('=').nth(1).unwrap_or("").trim();
                        let mut parts = spec.split('-');
                        let s = parts.next().unwrap_or("0").parse::<usize>().unwrap_or(0);
                        let e = parts.next().unwrap_or("0").parse::<usize>().unwrap_or(data.len() - 1);
                        hits.fetch_add(1, Ordering::Relaxed);
                        // 模拟某一个分片首次连接被中断（返回截断流），仅该分片重试即可恢复
                        if s > 0 && !failed.swap(true, Ordering::SeqCst) {
                            let resp = format!(
                                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {s}-{e}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                data.len(),
                                (e - s) + 1
                            );
                            let _ = sock.write_all(resp.as_bytes()).await;
                            let _ = sock.write_all(&data[s..s + 1024]).await;
                            return;
                        }
                        let slice = &data[s..=e];
                        let resp = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {s}-{e}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            data.len(),
                            slice.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        let _ = sock.write_all(slice).await;
                    }
                });
            }
        });

        let root = std::env::temp_dir().join(format!("pomelo-dl-seg-retry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let target = root.join("retry.bin");
        let item = DownloadItem {
            url: format!("http://{addr}/retry.bin"),
            target: target.clone(),
            sha1: Some(expected_sha1),
            size: Some(total_len as u64),
        };
        let dl = Downloader::new(false, 4);
        assert!(dl.download(&item).await.unwrap());
        assert_eq!(range_hits.load(Ordering::Relaxed), 5, "4 分片中仅 1 片重试一次，总请求数应为 5");
        assert_eq!(std::fs::read(&target).unwrap(), *payload);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn download_controlled_with_progress_reports_discovered_total_for_unknown_size() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        set_net_config("direct", "", None);

        // 1) 流式小文件（无 item.size）：通过 GET Content-Length 自动发现总大小
        let small_payload: Arc<Vec<u8>> = Arc::new((0..(512 * 1024)).map(|i| (i & 0xff) as u8).collect());
        // 2) 分片大文件（无 item.size）：通过 HEAD Content-Length 自动发现总大小
        let large_payload: Arc<Vec<u8>> =
            Arc::new((0..(4 * 1024 * 1024 + 256 * 1024)).map(|i| ((i * 7) & 0xff) as u8).collect());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let small_srv = small_payload.clone();
        let large_srv = large_payload.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let small = small_srv.clone();
                let large = large_srv.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = match sock.read(&mut buf).await {
                        Ok(n) if n > 0 => n,
                        _ => return,
                    };
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let is_large = first_line.contains("/large.bin");
                    let data = if is_large { large } else { small };
                    if first_line.starts_with("HEAD ") {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        return;
                    }
                    if let Some(line) = req.lines().find(|l| l.to_ascii_lowercase().starts_with("range: bytes=")) {
                        let spec = line.split('=').nth(1).unwrap_or("").trim();
                        let mut parts = spec.split('-');
                        let s = parts.next().unwrap_or("0").parse::<usize>().unwrap_or(0);
                        let e = parts.next().unwrap_or("0").parse::<usize>().unwrap_or(data.len() - 1);
                        let slice = &data[s..=e];
                        let resp = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {s}-{e}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            data.len(),
                            slice.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        let _ = sock.write_all(slice).await;
                        return;
                    }
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        data.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.write_all(&data).await;
                });
            }
        });

        let root = std::env::temp_dir().join(format!("pomelo-dl-prog-total-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dl = Downloader::new(false, 4);

        for (name, expected_len) in [("small.bin", small_payload.len() as u64), ("large.bin", large_payload.len() as u64)] {
            let item = DownloadItem {
                url: format!("http://{addr}/{name}"),
                target: root.join(name),
                sha1: None,
                size: None,
            };
            let ctrl = DownloadControl::new();
            let seen: Arc<Mutex<Vec<(u64, Option<u64>)>>> = Arc::new(Mutex::new(Vec::new()));
            let seen_cb = seen.clone();
            dl.download_controlled_with_progress(&item, &ctrl, move |bytes, total| {
                seen_cb.lock().unwrap().push((bytes, total));
            })
            .await
            .unwrap();
            let events = seen.lock().unwrap();
            assert!(!events.is_empty(), "{name} 应触发进度回调");
            assert!(
                events.iter().all(|(_, tot)| *tot == Some(expected_len)),
                "{name} 每次进度回调都应包含真实总大小 {expected_len}，实际：{events:?}"
            );
            assert_eq!(events.last().map(|(b, _)| *b), Some(expected_len));
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}
