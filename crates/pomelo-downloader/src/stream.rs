//! 流式写入 `.part`、边下边算 SHA-1、ZIP 结构校验与落盘重命名。

use crate::control::DownloadControl;
use crate::error::{DlError, DlResult};
use crate::{
    DownloadItem, Downloader, CHUNK_THRESHOLD, LARGE_CHUNK_READ_TIMEOUT_SECS,
    MIRROR_CHUNK_READ_TIMEOUT_SECS, MIRROR_SMALL_FILE_MAX_SECS, MIRROR_STALL_WINDOW_SECS,
    MIRROR_STREAM_STALL_MIN_BYTES, SMALL_CHUNK_READ_TIMEOUT_SECS, SMALL_FILE_MAX_SECS,
    STALL_MIN_BYTES_PER_WINDOW, STALL_WINDOW_SECS, WRITE_BUF_SIZE,
};
use futures::stream::StreamExt;
use sha1::{Digest, Sha1};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 在完整文件名后追加 `.part`（避免 `1.21.4.jar` 与 `1.21.4.json` 共用 `.part` 并发冲突）。
pub fn part_path(target: &Path) -> PathBuf {
    let mut os = target.as_os_str().to_os_string();
    os.push(".part");
    PathBuf::from(os)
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

pub(crate) fn requires_zip_check(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jar" | "zip" | "mrpack"))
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

impl Downloader {
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn stream_to_file(
        &self,
        resp: reqwest::Response,
        part: &Path,
        append: bool,
        expected_existing: u64,
        compute_sha1: bool,
        is_known_small: bool,
        is_mirror: bool,
        bytes_done: &AtomicU64,
        ctrl: &DownloadControl,
        on_bytes: Option<&Arc<dyn Fn(u64) + Send + Sync>>,
        discovered_total: Option<&AtomicU64>,
        saw_pause: &AtomicBool,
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
        let chunk_timeout = Duration::from_secs(if is_mirror {
            MIRROR_CHUNK_READ_TIMEOUT_SECS
        } else if treat_small {
            SMALL_CHUNK_READ_TIMEOUT_SECS
        } else {
            LARGE_CHUNK_READ_TIMEOUT_SECS
        });
        let small_max = Duration::from_secs(if is_mirror {
            MIRROR_SMALL_FILE_MAX_SECS
        } else {
            SMALL_FILE_MAX_SECS
        });
        let stall_window = Duration::from_secs(if is_mirror {
            MIRROR_STALL_WINDOW_SECS
        } else {
            STALL_WINDOW_SECS
        });
        let stall_min_bytes = if is_mirror {
            MIRROR_STREAM_STALL_MIN_BYTES
        } else {
            STALL_MIN_BYTES_PER_WINDOW
        };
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
            if treat_small && active_elapsed + active_since.elapsed() >= small_max {
                drop(writer);
                if !append {
                    let _ = std::fs::remove_file(part);
                }
                return Err(DlError::Verify("小文件下载超时，自动切换备用源".into()));
            }
            if !treat_small && win_start.elapsed() >= stall_window {
                if win_bytes < stall_min_bytes {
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

    pub(crate) async fn finish_part_async(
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
}
