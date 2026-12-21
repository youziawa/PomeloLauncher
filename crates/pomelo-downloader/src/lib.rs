//! 下载引擎：官方源/镜像重写、并发/多线程分片、流式 `.part` 断点续传、SHA1 校验、natives 解压。

pub mod chunked;
pub mod control;
pub mod error;
pub mod mirror;
pub mod natives;
pub mod net;
pub mod stream;

#[cfg(test)]
mod tests;

pub use control::DownloadControl;
pub use error::{DlError, DlResult};
pub use mirror::{mirror_url, mirror_url_with_base};
pub use natives::extract_natives;
pub use net::{
    configure_client, mirror_base, net_config, set_direct, set_net_config, set_prefer_mirror,
    shared_api_client, shared_download_client, NetConfig,
};
pub use stream::{is_valid_zip_archive, part_path, sha1_file, sha1_hex};

use futures::stream::{self as fstream, StreamExt};
use mirror::{mirror_in_cooldown, record_mirror_outcome};
use net::shared_http_client;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use stream::requires_zip_check;

pub const BMCLAPI: &str = "https://bmclapi2.bangbang93.com";
pub const ASSET_BASE: &str = "https://resources.download.minecraft.net";
pub(crate) const CHUNK_THRESHOLD: u64 = 4 * 1024 * 1024;
pub(crate) const WRITE_BUF_SIZE: usize = 256 * 1024;
pub(crate) const PROGRESS_THROTTLE_MS: u64 = 80;
pub(crate) const CONNECT_TIMEOUT_SECS: u64 = 8;
pub(crate) const SMALL_HEADER_TIMEOUT_SECS: u64 = 10;
pub(crate) const SMALL_CHUNK_READ_TIMEOUT_SECS: u64 = 10;
pub(crate) const SMALL_FILE_MAX_SECS: u64 = 20;
pub(crate) const LARGE_HEADER_TIMEOUT_SECS: u64 = 10;
pub(crate) const LARGE_CHUNK_READ_TIMEOUT_SECS: u64 = 10;
pub(crate) const STALL_WINDOW_SECS: u64 = 8;
pub(crate) const STALL_MIN_BYTES_PER_WINDOW: u64 = 128 * 1024;
// 镜像源（如 BMCLAPI 社区节点）有官方源兜底，使用更激进的慢节点熔断阈值，5 秒内切回官方源。
pub(crate) const MIRROR_HEADER_TIMEOUT_SECS: u64 = 6;
pub(crate) const MIRROR_CHUNK_READ_TIMEOUT_SECS: u64 = 6;
pub(crate) const MIRROR_SMALL_FILE_MAX_SECS: u64 = 8;
pub(crate) const MIRROR_STALL_WINDOW_SECS: u64 = 5;
pub(crate) const MIRROR_STREAM_STALL_MIN_BYTES: u64 = 768 * 1024;
pub(crate) const MIRROR_CHUNK_STALL_MIN_BYTES: u64 = 512 * 1024;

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

pub struct Downloader {
    pub(crate) client: reqwest::Client,
    pub prefer_mirror: bool,
    pub concurrency: usize,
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
        let mut schedule: Vec<String> = if mirror != primary {
            let use_mirror_first = self.prefer_mirror && !mirror_in_cooldown();
            let (first, second) = if use_mirror_first {
                (mirror.clone(), primary.clone())
            } else {
                (primary.clone(), mirror.clone())
            };
            vec![first.clone(), second, first]
        } else {
            vec![primary.clone(), primary.clone(), primary.clone()]
        };

        let mut last_err: Option<DlError> = None;
        let mut idx = 0usize;
        while idx < schedule.len() {
            ctrl.wait_if_paused().await?;
            let url = schedule[idx].clone();
            let is_mirror_attempt = mirror != primary && url == mirror;
            let was_paused = AtomicBool::new(false);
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
                    is_mirror_attempt,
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
                    if idx < schedule.len() && schedule[idx] == url {
                        let backoff_ms = if idx >= 2 { 1000 } else { 300 };
                        tokio::select! {
                            biased;
                            _ = ctrl.wait_cancelled() => return Err(DlError::Cancelled),
                            _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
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
        saw_pause: &AtomicBool,
        probe_unknown_size: bool,
        is_mirror_attempt: bool,
    ) -> DlResult<()> {
        ctrl.wait_if_paused().await?;
        let part = part_path(&item.target);
        let have = if part.is_file() { std::fs::metadata(&part)?.len() } else { 0 };
        let is_known_small = item.size.is_some_and(|s| s < CHUNK_THRESHOLD);
        let header_timeout = Duration::from_secs(if is_mirror_attempt {
            MIRROR_HEADER_TIMEOUT_SECS
        } else if is_known_small {
            SMALL_HEADER_TIMEOUT_SECS
        } else {
            LARGE_HEADER_TIMEOUT_SECS
        });

        let should_try_chunked = have == 0
            && (item.size.is_some_and(|s| s >= CHUNK_THRESHOLD)
                || (item.size.is_none() && probe_unknown_size));
        if should_try_chunked {
            if let Ok((total, resolved_url)) = self.probe_range_size(url, ctrl, is_mirror_attempt).await {
                if let Some(dt) = discovered_total {
                    if total > 0 {
                        dt.store(total, Ordering::Relaxed);
                    }
                }
                if total >= CHUNK_THRESHOLD {
                    // BMCLAPI 等镜像会把 HEAD 302 到单个 OpenBMCLAPI 签名节点；固定该 URL 会让全部分片
                    // 打到同一社区节点并触发限流/卡死，因此镜像或带签名参数的跳转保持原 URL 以便负载均衡。
                    let chunk_url = if is_mirror_attempt || resolved_url.contains("sign=") {
                        url
                    } else {
                        resolved_url.as_str()
                    };
                    match self
                        .fetch_chunked_inplace(
                            chunk_url,
                            &part,
                            total,
                            bytes_done,
                            ctrl,
                            on_bytes,
                            is_mirror_attempt,
                        )
                        .await
                    {
                        Ok(()) => return self.finish_part_async(&part, item, None).await,
                        Err(DlError::Cancelled) => {
                            let _ = std::fs::remove_file(&part);
                            return Err(DlError::Cancelled);
                        }
                        Err(e) => {
                            let _ = std::fs::remove_file(&part);
                            if is_mirror_attempt {
                                return Err(e);
                            }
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
                    is_mirror_attempt,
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
                is_mirror_attempt,
                bytes_done,
                ctrl,
                on_bytes,
                discovered_total,
                saw_pause,
            )
            .await?;
        self.finish_part_async(&part, item, sha1).await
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
        let mut seen_targets = HashSet::new();
        let mut unique_items: Vec<DownloadItem> = items
            .into_iter()
            .filter(|item| seen_targets.insert(item.target.clone()))
            .collect();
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
        let results: Vec<DlResult<bool>> = fstream::iter(unique_items)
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
