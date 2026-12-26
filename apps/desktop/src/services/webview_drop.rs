//! Windows WebView2 原生拖拽路径桥接。
//!
//! 为兼容外置登录按钮的 `text/plain` 拖拽，主窗口保持 `dragDropEnabled: false`。
//! 当用户拖入本地文件时，前端在 `drop` 同步帧通过 `chrome.webview.postMessageWithAdditionalObjects`
//! 将 `File` 对象发给宿主，本模块通过 `ICoreWebView2WebMessageReceivedEventArgs2::AdditionalObjects()`
//! 与 `ICoreWebView2File::Path()` 直接提取本地绝对路径，避免前端 `file.arrayBuffer()` 触发
//! `NotReadableError` 或大整合包内存膨胀。

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DroppedFilePathsEvent {
    pub paths: Vec<String>,
    pub drop_category: Option<String>,
    pub drop_instance: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DropBridgeMessage {
    #[serde(rename = "type")]
    kind: String,
    drop_category: Option<String>,
    drop_instance: Option<String>,
}

/// 仅放行本地 Tauri 应用来源，拦截任何外部网页源发送的拖拽桥接消息。
fn is_trusted_drop_source(source: &str) -> bool {
    let lower = source.trim().to_ascii_lowercase();
    let matches_origin = |origin: &str| {
        lower == origin
            || lower
                .strip_prefix(origin)
                .is_some_and(|rest| rest.starts_with('/'))
    };
    if matches_origin("http://tauri.localhost")
        || matches_origin("https://tauri.localhost")
        || matches_origin("tauri://localhost")
    {
        return true;
    }
    #[cfg(debug_assertions)]
    {
        if lower.starts_with("http://localhost:") || lower.starts_with("http://127.0.0.1:") {
            return true;
        }
    }
    false
}

#[cfg(windows)]
pub(crate) fn install_webview_drop_bridge(app: &AppHandle) {
    use tauri::{Emitter, Manager};
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2File, ICoreWebView2WebMessageReceivedEventArgs2,
    };
    use webview2_com::{take_pwstr, WebMessageReceivedEventHandler};
    use windows_core::{Interface, PWSTR};

    let Some(webview) = app.get_webview_window("main") else {
        return;
    };
    let app_handle = app.clone();
    let _ = webview.with_webview(move |platform_wv| unsafe {
        let Ok(core) = platform_wv.controller().CoreWebView2() else {
            return;
        };
        let handler = WebMessageReceivedEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut raw_src = PWSTR::null();
            if args.Source(&mut raw_src).is_err() {
                return Ok(());
            }
            let src_str = take_pwstr(raw_src);
            if !is_trusted_drop_source(&src_str) {
                return Ok(());
            }
            let mut raw_msg = PWSTR::null();
            if args.TryGetWebMessageAsString(&mut raw_msg).is_err() {
                return Ok(());
            }
            let msg_str = take_pwstr(raw_msg);
            let Ok(parsed) = serde_json::from_str::<DropBridgeMessage>(&msg_str) else {
                return Ok(());
            };
            if parsed.kind != "pomelo:drop-files" {
                return Ok(());
            }

            let mut paths = Vec::new();
            if let Ok(args2) = args.cast::<ICoreWebView2WebMessageReceivedEventArgs2>() {
                if let Ok(objs) = args2.AdditionalObjects() {
                    let mut count = 0u32;
                    if objs.Count(&mut count).is_ok() {
                        for idx in 0..count {
                            if let Ok(item) = objs.GetValueAtIndex(idx) {
                                if let Ok(file) = item.cast::<ICoreWebView2File>() {
                                    let mut raw_path = PWSTR::null();
                                    if file.Path(&mut raw_path).is_ok() {
                                        let p = take_pwstr(raw_path);
                                        if !p.is_empty() {
                                            paths.push(p);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let _ = app_handle.emit(
                "dropped-file-paths",
                DroppedFilePathsEvent {
                    paths,
                    drop_category: parsed.drop_category,
                    drop_instance: parsed.drop_instance,
                },
            );
            Ok(())
        }));
        let mut token = 0i64;
        let _ = core.add_WebMessageReceived(&handler, &mut token);
    });
}

#[cfg(not(windows))]
pub(crate) fn install_webview_drop_bridge(_app: &AppHandle) {}

#[cfg(test)]
mod tests {
    use super::is_trusted_drop_source;

    #[test]
    fn trusts_only_local_tauri_origins() {
        assert!(is_trusted_drop_source("http://tauri.localhost/"));
        assert!(is_trusted_drop_source("https://tauri.localhost/index.html"));
        assert!(is_trusted_drop_source("tauri://localhost"));
        assert!(!is_trusted_drop_source("https://tauri.localhost.evil.com/"));
        assert!(!is_trusted_drop_source("https://example.com/"));
        assert!(!is_trusted_drop_source("file:///C:/test.html"));
    }
}
