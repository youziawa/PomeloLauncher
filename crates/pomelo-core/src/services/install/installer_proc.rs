//! 运行 Forge / NeoForge 官方安装器子进程并实时回传日志进度。

use crate::progress::{InstallProgressEvent, ProgressSink};
use pomelo_downloader::{DlError, DownloadControl};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[allow(clippy::too_many_arguments)]
pub async fn execute_installer_process(
    sink: &Arc<dyn ProgressSink>,
    tid: &Option<String>,
    java_path: PathBuf,
    jar_path: PathBuf,
    game_dir: PathBuf,
    loader: String,
    use_forge_mirror: bool,
    ctrl: &DownloadControl,
) -> Result<(bool, String), String> {
    sink.emit_install(InstallProgressEvent {
        task_id: tid.clone(),
        phase: "resolve".into(),
        current: 0,
        total: 1,
        bytes: 0,
        message: format!("运行 {loader} 官方安装器"),
    });
    let ctrl_child = ctrl.clone();
    let sink_run = Arc::clone(sink);
    let tid_run = tid.clone();
    tokio::task::spawn_blocking(move || -> Result<(bool, String), String> {
        let mut cmd = std::process::Command::new(&java_path);
        cmd.arg("-jar")
            .arg(&jar_path)
            .arg("--installClient")
            .arg(&game_dir);
        if use_forge_mirror {
            cmd.arg("--mirror")
                .arg("https://bmclapi2.bangbang93.com/maven/");
        }
        cmd.current_dir(&game_dir)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd.spawn().map_err(|e| format!("无法启动安装器：{e}"))?;
        let lines_buf: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

        let out_handle = child.stdout.take().map(|stdout| {
            let buf = Arc::clone(&lines_buf);
            let sink_t = Arc::clone(&sink_run);
            let tid_t = tid_run.clone();
            let ldr_t = loader.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut raw = Vec::new();
                let mut last_emit = Instant::now() - Duration::from_millis(250);
                loop {
                    raw.clear();
                    match reader.read_until(b'\n', &mut raw) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let line = String::from_utf8_lossy(&raw).trim().to_string();
                            if line.is_empty() {
                                continue;
                            }
                            push_tail_line(&buf, line.clone());
                            if last_emit.elapsed() >= Duration::from_millis(200) {
                                last_emit = Instant::now();
                                let short: String = line.chars().take(64).collect();
                                sink_t.emit_install(InstallProgressEvent {
                                    task_id: tid_t.clone(),
                                    phase: "resolve".into(),
                                    current: 0,
                                    total: 1,
                                    bytes: 0,
                                    message: format!("运行 {ldr_t} 安装器：{short}"),
                                });
                            }
                        }
                    }
                }
            })
        });

        let err_handle = child.stderr.take().map(|stderr| {
            let buf = Arc::clone(&lines_buf);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stderr);
                let mut raw = Vec::new();
                loop {
                    raw.clear();
                    match reader.read_until(b'\n', &mut raw) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let line = String::from_utf8_lossy(&raw).trim().to_string();
                            if !line.is_empty() {
                                push_tail_line(&buf, line);
                            }
                        }
                    }
                }
            })
        });

        let status = loop {
            if ctrl_child.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                join_opt(out_handle);
                join_opt(err_handle);
                return Err(DlError::Cancelled.to_string());
            }
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                Err(e) => {
                    join_opt(out_handle);
                    join_opt(err_handle);
                    return Err(format!("安装器进程等待失败：{e}"));
                }
            }
        };
        join_opt(out_handle);
        join_opt(err_handle);
        let tail = lines_buf.lock().map(|g| g.join("\n")).unwrap_or_default();
        let tail: String = tail
            .chars()
            .rev()
            .take(600)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        Ok((status.success(), tail))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn push_tail_line(buf: &Arc<Mutex<Vec<String>>>, line: String) {
    if let Ok(mut g) = buf.lock() {
        if g.len() >= 60 {
            g.remove(0);
        }
        g.push(line);
    }
}

fn join_opt(handle: Option<std::thread::JoinHandle<()>>) {
    if let Some(h) = handle {
        let _ = h.join();
    }
}
