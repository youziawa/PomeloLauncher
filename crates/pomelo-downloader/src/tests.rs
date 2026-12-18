use super::*;
use std::path::Path;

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

    let small_payload: Arc<Vec<u8>> = Arc::new((0..(512 * 1024)).map(|i| (i & 0xff) as u8).collect());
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
