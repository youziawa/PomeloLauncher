//! 下载引擎：官方源/镜像重写、并发/多线程分片、流式 `.part` 断点续传、SHA1 校验、natives 解压。

use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use thiserror::Error;

pub const BMCLAPI: &str = "https://bmclapi2.bangbang93.com";
pub const ASSET_BASE: &str = "https://resources.download.minecraft.net";
const CHUNK_THRESHOLD: u64 = 4 * 1024 * 1024;
const CHUNK_PARTS: u64 = 4;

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

pub struct Downloader {
    client: reqwest::Client,
    pub prefer_mirror: bool,
    pub concurrency: usize,
}

impl Downloader {
    pub fn new(prefer_mirror: bool, concurrency: usize) -> Self {
        let client = configure_client(
            reqwest::Client::builder()
                .user_agent("PomeloLauncher/0.1")
                .connect_timeout(std::time::Duration::from_secs(20))
                .read_timeout(std::time::Duration::from_secs(60)),
        )
        .build()
        .expect("http client");
        Downloader {
            client,
            prefer_mirror,
            concurrency: concurrency.clamp(1, 64),
        }
    }

    pub async fn download(&self, item: &DownloadItem) -> DlResult<bool> {
        let ctrl = DownloadControl::new();
        self.download_controlled(item, &ctrl).await
    }

    pub async fn download_controlled(&self, item: &DownloadItem, ctrl: &DownloadControl) -> DlResult<bool> {
        self.download_into(item, &AtomicU64::new(0), ctrl, None).await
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
        let cb: Arc<dyn Fn(u64) + Send + Sync> = Arc::new({
            let total = item.size;
            move |b| on_bytes(b, total)
        });
        self.download_into(item, &AtomicU64::new(0), ctrl, Some(&cb)).await
    }

    async fn download_into(
        &self,
        item: &DownloadItem,
        counted: &AtomicU64,
        ctrl: &DownloadControl,
        on_bytes: Option<&Arc<dyn Fn(u64) + Send + Sync>>,
    ) -> DlResult<bool> {
        ctrl.wait_if_paused().await?;
        if item.target.exists() {
            let size_ok = match item.size {
                Some(expected_size) => std::fs::metadata(&item.target)
                    .map(|m| m.len() == expected_size)
                    .unwrap_or(false),
                None => true,
            };
            let content_ok = if size_ok {
                match &item.sha1 {
                    Some(expected) => sha1_file(&item.target).map(|h| h == *expected).unwrap_or(false),
                    None if requires_zip_check(&item.target) => is_valid_zip_archive(&item.target),
                    None => std::fs::metadata(&item.target).map(|m| m.len() > 0).unwrap_or(false),
                }
            } else {
                false
            };
            if content_ok {
                return Ok(false);
            }
            let _ = std::fs::remove_file(&item.target);
        }
        if let Some(dir) = item.target.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let primary = item.url.clone();
        let mirror = mirror_url(&item.url);
        let urls: Vec<String> = if self.prefer_mirror && mirror != primary {
            vec![mirror, primary]
        } else if mirror != primary {
            vec![primary, mirror]
        } else {
            vec![primary]
        };

        let mut last_err: Option<DlError> = None;
        for url in &urls {
            let mut attempt = 0usize;
            let mut max_attempts = 2usize;
            while attempt < max_attempts {
                ctrl.wait_if_paused().await?;
                let was_paused = std::sync::atomic::AtomicBool::new(false);
                match self.fetch_one(url, item, counted, ctrl, on_bytes, &was_paused).await {
                    Ok(()) => return Ok(true),
                    Err(DlError::Cancelled) => return Err(DlError::Cancelled),
                    Err(e) => {
                        if was_paused.load(Ordering::Relaxed) && max_attempts < 6 {
                            max_attempts += 1;
                        }
                        last_err = Some(e);
                        attempt += 1;
                        if attempt < max_attempts {
                            tokio::select! {
                                biased;
                                _ = ctrl.wait_cancelled() => return Err(DlError::Cancelled),
                                _ = tokio::time::sleep(std::time::Duration::from_millis(350)) => {}
                            }
                        }
                    }
                }
            }
        }
        Err(last_err.unwrap_or_else(|| DlError::Verify("无可用下载源".into())))
    }

    async fn fetch_one(
        &self,
        url: &str,
        item: &DownloadItem,
        bytes_done: &AtomicU64,
        ctrl: &DownloadControl,
        on_bytes: Option<&Arc<dyn Fn(u64) + Send + Sync>>,
        saw_pause: &std::sync::atomic::AtomicBool,
    ) -> DlResult<()> {
        ctrl.wait_if_paused().await?;
        let part = part_path(&item.target);
        let have = if part.is_file() { std::fs::metadata(&part)?.len() } else { 0 };

        // 无续传残片且已知为大文件时，尝试 Range 多线程分片下载
        if have == 0 && item.size.is_some_and(|s| s >= CHUNK_THRESHOLD) {
            if let Ok(total) = self.probe_range_size(url).await {
                if total >= CHUNK_THRESHOLD {
                    match self.fetch_chunked(url, &part, total, item, bytes_done, ctrl, on_bytes).await {
                        Ok(()) => return self.finish_part(&part, item),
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
            r = req.send() => r?,
        };
        let status = resp.status();
        if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && have > 0 {
            let _ = std::fs::remove_file(&part);
            let again = tokio::select! {
                biased;
                _ = ctrl.wait_cancelled() => return Err(DlError::Cancelled),
                r = self.client.get(url).send() => r?,
            };
        if !again.status().is_success() {
                return Err(DlError::Verify(format!("HTTP {}", again.status().as_u16())));
            }
            self.stream_to_file(again, &part, false, 0, bytes_done, ctrl, on_bytes, saw_pause).await?;
            return self.finish_part(&part, item);
        }
        if !status.is_success() {
            return Err(DlError::Verify(format!("HTTP {}", status.as_u16())));
        }
        let append = have > 0 && status == reqwest::StatusCode::PARTIAL_CONTENT;
        let expected_existing = if append { have } else { 0 };
        self.stream_to_file(resp, &part, append, expected_existing, bytes_done, ctrl, on_bytes, saw_pause).await?;
        self.finish_part(&part, item)
    }

    async fn probe_range_size(&self, url: &str) -> DlResult<u64> {
        let resp = self.client.head(url).send().await?;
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

    async fn fetch_chunked(
        &self,
        url: &str,
        part: &Path,
        total: u64,
        item: &DownloadItem,
        bytes_done: &AtomicU64,
        ctrl: &DownloadControl,
        on_bytes: Option<&Arc<dyn Fn(u64) + Send + Sync>>,
    ) -> DlResult<()> {
        let chunk_size = total.div_ceil(CHUNK_PARTS);
        let mut ranges = Vec::new();
        let mut start = 0u64;
        let mut idx = 0usize;
        while start < total {
            let end = (start + chunk_size - 1).min(total - 1);
            let seg = item.target.with_extension(format!("seg{idx}.part"));
            ranges.push((idx, start, end, seg));
            start = end + 1;
            idx += 1;
        }

        let results: Vec<DlResult<()>> = futures::future::join_all(ranges.iter().map(|(_, s, e, seg)| {
            let client = self.client.clone();
            let url = url.to_string();
            let seg = seg.clone();
            let expected = (*e - *s) + 1;
            let ctrl = ctrl.clone();
            let on_bytes = on_bytes.cloned();
            async move {
                ctrl.wait_if_paused().await?;
                let resp = tokio::select! {
                    biased;
                    _ = ctrl.wait_cancelled() => return Err(DlError::Cancelled),
                    r = client
                        .get(&url)
                        .header(reqwest::header::RANGE, format!("bytes={s}-{e}"))
                        .send() => r?,
                };
                if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
                    return Err(DlError::Verify("missing 206".into()));
                }
                let mut file = std::fs::File::create(&seg)?;
                let mut written = 0u64;
                let mut pending = 0u64;
                let mut stream = resp.bytes_stream();
                loop {
                    if ctrl.is_cancelled() {
                        drop(file);
                        let _ = std::fs::remove_file(&seg);
                        return Err(DlError::Cancelled);
                    }
                    if ctrl.is_paused() {
                        file.flush()?;
                        ctrl.wait_if_paused().await?;
                    }
                    let next = tokio::select! {
                        biased;
                        _ = ctrl.wait_cancelled() => {
                            drop(file);
                            let _ = std::fs::remove_file(&seg);
                            return Err(DlError::Cancelled);
                        }
                        item = stream.next() => item,
                    };
                    let Some(chunk) = next else { break };
                    let bytes = chunk?;
                    file.write_all(&bytes)?;
                    let len = bytes.len() as u64;
                    written += len;
                    let total_now = bytes_done.fetch_add(len, Ordering::Relaxed) + len;
                    pending += len;
                    if let Some(cb) = &on_bytes {
                        if pending >= 65_536 {
                            pending = 0;
                            cb(total_now);
                        }
                    }
                }
                if let Some(cb) = &on_bytes {
                    if pending > 0 {
                        cb(bytes_done.load(Ordering::Relaxed));
                    }
                }
                if written != expected {
                    return Err(DlError::Verify("segment length mismatch".into()));
                }
                Ok(())
            }
        }))
        .await;

        let cancelled = results.iter().any(|r| matches!(r, Err(DlError::Cancelled)));
        let ok = results.iter().all(|r| r.is_ok());
        if !ok {
            for (_, _, _, seg) in &ranges {
                let _ = std::fs::remove_file(seg);
            }
            if cancelled {
                return Err(DlError::Cancelled);
            }
            return Err(DlError::Verify("chunked download failed".into()));
        }

        let mut merged = std::fs::File::create(part)?;
        for (_, _, _, seg) in &ranges {
            let mut seg_file = std::fs::File::open(seg)?;
            std::io::copy(&mut seg_file, &mut merged)?;
            drop(seg_file);
            let _ = std::fs::remove_file(seg);
        }
        Ok(())
    }

    async fn stream_to_file(
        &self,
        resp: reqwest::Response,
        part: &Path,
        append: bool,
        expected_existing: u64,
        bytes_done: &AtomicU64,
        ctrl: &DownloadControl,
        on_bytes: Option<&Arc<dyn Fn(u64) + Send + Sync>>,
        saw_pause: &std::sync::atomic::AtomicBool,
    ) -> DlResult<()> {
        let mut file = if append {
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
        let expected_chunk_len = resp.content_length();
        let mut written = 0u64;
        let mut stream = resp.bytes_stream();
        let mut pending = 0u64;
        loop {
            if ctrl.is_cancelled() {
                drop(file);
                let _ = std::fs::remove_file(part);
                return Err(DlError::Cancelled);
            }
            if ctrl.is_paused() {
                saw_pause.store(true, Ordering::Relaxed);
                file.flush()?;
                if let Err(e) = ctrl.wait_if_paused().await {
                    drop(file);
                    let _ = std::fs::remove_file(part);
                    return Err(e);
                }
            }
            let next = tokio::select! {
                biased;
                _ = ctrl.wait_cancelled() => {
                    drop(file);
                    let _ = std::fs::remove_file(part);
                    return Err(DlError::Cancelled);
                }
                item = stream.next() => item,
            };
            let Some(chunk) = next else { break };
            let bytes = chunk?;
            file.write_all(&bytes)?;
            let len = bytes.len() as u64;
            written += len;
            let total_now = bytes_done.fetch_add(len, Ordering::Relaxed) + len;
            pending += len;
            if let Some(cb) = on_bytes {
                if pending >= 65_536 {
                    pending = 0;
                    cb(total_now);
                }
            }
        }
        if let Some(cb) = on_bytes {
            if pending > 0 {
                cb(bytes_done.load(Ordering::Relaxed));
            }
        }
        file.flush()?;
        if let Some(exp) = expected_chunk_len {
            if written != exp {
                drop(file);
                if !append {
                    let _ = std::fs::remove_file(part);
                }
                return Err(DlError::Verify(format!("响应流提前中断：{written}/{exp} 字节")));
            }
        }
        Ok(())
    }

    fn finish_part(&self, part: &Path, item: &DownloadItem) -> DlResult<()> {
        if let Some(expected_size) = item.size {
            let actual_size = std::fs::metadata(part)?.len();
            if actual_size != expected_size {
                let _ = std::fs::remove_file(part);
                return Err(DlError::Verify(format!(
                    "{} 文件大小不匹配：期望 {}，实际 {}",
                    item.target.display(),
                    expected_size,
                    actual_size
                )));
            }
        }
        if let Some(expected) = &item.sha1 {
            let actual = sha1_file(part)?;
            if actual != *expected {
                let _ = std::fs::remove_file(part);
                return Err(DlError::Verify(format!(
                    "{} 校验失败：期望 {}，实际 {}",
                    item.target.display(),
                    expected,
                    actual
                )));
            }
        } else if requires_zip_check(&item.target) && !is_valid_zip_archive(part) {
            let _ = std::fs::remove_file(part);
            return Err(DlError::Verify(format!(
                "{} 归档结构损坏（非合法 JAR/ZIP）",
                item.target.display()
            )));
        }
        if item.target.exists() {
            let _ = std::fs::remove_file(&item.target);
        }
        std::fs::rename(part, &item.target)?;
        Ok(())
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

    /// 批量下载 + 暂停/恢复/取消控制 + 进度回调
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
        let unique_items: Vec<DownloadItem> = items
            .into_iter()
            .filter(|item| seen_targets.insert(item.target.clone()))
            .collect();
        let total = unique_items.len();
        let done = Arc::new(AtomicUsize::new(0));
        let bytes = Arc::new(AtomicU64::new(0));
        let last_reported = Arc::new(AtomicU64::new(0));
        let cb: Arc<F> = Arc::new(on_progress);
        let byte_cb: Arc<dyn Fn(u64) + Send + Sync> = Arc::new({
            let done = done.clone();
            let last_reported = last_reported.clone();
            let cb = cb.clone();
            move |b: u64| {
                let prev = last_reported.load(Ordering::Relaxed);
                if b.saturating_sub(prev) >= 262_144
                    && last_reported
                        .compare_exchange(prev, b, Ordering::Relaxed, Ordering::Relaxed)
                        .is_ok()
                {
                    cb(done.load(Ordering::Relaxed), total, b);
                }
            }
        });
        let results: Vec<DlResult<bool>> = stream::iter(unique_items)
            .map(|item| {
                let done = done.clone();
                let bytes = bytes.clone();
                let cb = cb.clone();
                let ctrl = ctrl.clone();
                let byte_cb = byte_cb.clone();
                async move {
                    if ctrl.is_cancelled() {
                        return Err(DlError::Cancelled);
                    }
                    let result = self.download_into(&item, &bytes, &ctrl, Some(&byte_cb)).await;
                    if !matches!(result, Err(DlError::Cancelled)) {
                        let n = done.fetch_add(1, Ordering::SeqCst) + 1;
                        cb(n, total, bytes.load(Ordering::Relaxed));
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
}
