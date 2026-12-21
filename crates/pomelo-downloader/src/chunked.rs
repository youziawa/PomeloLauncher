//! 大文件 Range 探测与原地并行分片下载（预分配 `.part` + `Seek` + 独立单片重试）。

use crate::control::DownloadControl;
use crate::error::{DlError, DlResult};
use crate::{
    Downloader, CHUNK_THRESHOLD, LARGE_CHUNK_READ_TIMEOUT_SECS, LARGE_HEADER_TIMEOUT_SECS,
    MIRROR_CHUNK_READ_TIMEOUT_SECS, MIRROR_CHUNK_STALL_MIN_BYTES, MIRROR_HEADER_TIMEOUT_SECS,
    MIRROR_STALL_WINDOW_SECS, SMALL_HEADER_TIMEOUT_SECS, STALL_MIN_BYTES_PER_WINDOW,
    STALL_WINDOW_SECS, WRITE_BUF_SIZE,
};
use futures::stream::StreamExt;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) fn chunk_parts_for(total: u64) -> u64 {
    if total >= 128 * 1024 * 1024 {
        10
    } else if total >= 32 * 1024 * 1024 {
        8
    } else if total >= 16 * 1024 * 1024 {
        6
    } else {
        4
    }
}

impl Downloader {
    pub(crate) async fn probe_range_size(
        &self,
        url: &str,
        ctrl: &DownloadControl,
        is_mirror: bool,
    ) -> DlResult<(u64, String)> {
        let head_timeout = Duration::from_secs(if is_mirror {
            MIRROR_HEADER_TIMEOUT_SECS
        } else {
            SMALL_HEADER_TIMEOUT_SECS
        });
        let resp = tokio::select! {
            biased;
            _ = ctrl.wait_cancelled() => return Err(DlError::Cancelled),
            r = tokio::time::timeout(head_timeout, self.client.head(url).send()) => {
                r.map_err(|_| DlError::Verify("HEAD 超时".into()))??
            }
        };
        if !resp.status().is_success() {
            return Err(DlError::Verify("HEAD failed".into()));
        }
        let final_url = resp.url().to_string();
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
            Ok((len, final_url))
        } else {
            Err(DlError::Verify("range unsupported".into()))
        }
    }

    /// 预分配目标 `.part` 文件，各分片通过独立句柄 `Seek` 原地并行写入，单分片支持独立重试与龟速看门狗。
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn fetch_chunked_inplace(
        &self,
        url: &str,
        part: &Path,
        total: u64,
        bytes_done: &AtomicU64,
        ctrl: &DownloadControl,
        on_bytes: Option<&Arc<dyn Fn(u64) + Send + Sync>>,
        is_mirror: bool,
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

        let header_timeout = Duration::from_secs(if is_mirror {
            MIRROR_HEADER_TIMEOUT_SECS
        } else {
            LARGE_HEADER_TIMEOUT_SECS
        });
        let read_timeout = Duration::from_secs(if is_mirror {
            MIRROR_CHUNK_READ_TIMEOUT_SECS
        } else {
            LARGE_CHUNK_READ_TIMEOUT_SECS
        });
        let stall_window = Duration::from_secs(if is_mirror {
            MIRROR_STALL_WINDOW_SECS
        } else {
            STALL_WINDOW_SECS
        });
        let stall_min_bytes = if is_mirror {
            MIRROR_CHUNK_STALL_MIN_BYTES
        } else {
            STALL_MIN_BYTES_PER_WINDOW
        };
        let part_buf = part.to_path_buf();
        let mut futs = futures::stream::FuturesUnordered::new();
        for (s, e) in ranges {
            let client = self.client.clone();
            let url = url.to_string();
            let part_path = part_buf.clone();
            let expected = (e - s) + 1;
            let ctrl = ctrl.clone();
            let on_bytes = on_bytes.cloned();
            futs.push(async move {
                let mut seg_err: Option<DlError> = None;
                for seg_attempt in 0..2usize {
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
                            header_timeout,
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
                        return Err(DlError::Verify(format!("missing 206 (HTTP {})", resp.status().as_u16())));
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
                            item = tokio::time::timeout(read_timeout, stream.next()) => item,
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
                        if win_start.elapsed() >= stall_window {
                            if win_bytes < stall_min_bytes {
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
            });
        }

        // fail-fast：任一分片耗尽重试或被拒立即取消其余分片，避免尾部分片长期卡在 0 MB/s。
        while let Some(res) = futs.next().await {
            if let Err(err) = res {
                drop(futs);
                let _ = std::fs::remove_file(part);
                return Err(err);
            }
        }
        Ok(())
    }
}
