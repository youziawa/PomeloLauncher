//! 桌面端新闻中心命令薄封装：拉取多源新闻流与主窗口内嵌子 WebView 浏览。

use crate::state::*;
use pomelo_core::news::NewsFeedResult;
use serde::Serialize;
use tauri::webview::PageLoadEvent;
use tauri::window::Color;
use tauri::{Emitter, LogicalPosition, LogicalSize, Manager, State, WebviewBuilder, WebviewUrl};

const NEWS_WEBVIEW_LABEL: &str = "news-embed";

#[derive(Debug, Clone, Serialize)]
struct NewsWebviewLoadPayload {
    stage: &'static str,
    url: String,
}

#[tauri::command]
pub(crate) async fn fetch_news(
    state: State<'_, AppState>,
    force_refresh: Option<bool>,
) -> IpcResult<NewsFeedResult> {
    let cfg = cfg_of(&state);
    pomelo_core::news::fetch_news(&state.data_root, &cfg, force_refresh.unwrap_or(false))
        .await
        .map_err(|e| IpcError::from(e.to_string()))
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn open_news_webview(
    app: tauri::AppHandle,
    url: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    dark: Option<bool>,
) -> IpcResult<()> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        return Err(IpcError::from("内置浏览视图仅支持打开 https:// 链接"));
    }
    let parsed: tauri::Url = trimmed
        .parse()
        .map_err(|e| IpcError::from(format!("无效的文章链接：{e}")))?;

    let pos = LogicalPosition::new(x.max(0.0), y.max(0.0));
    let size = LogicalSize::new(width.max(120.0), height.max(120.0));
    let bg = if dark.unwrap_or(false) {
        Color(24, 26, 23, 255)
    } else {
        Color(247, 249, 245, 255)
    };

    let _ = app.emit(
        "news-webview-load",
        NewsWebviewLoadPayload {
            stage: "started",
            url: trimmed.to_string(),
        },
    );

    if let Some(existing) = app.get_webview(NEWS_WEBVIEW_LABEL) {
        let _ = existing.hide();
        let _ = existing.set_background_color(Some(bg));
        let _ = existing.set_position(pos);
        let _ = existing.set_size(size);
        existing
            .navigate(parsed)
            .map_err(|e| IpcError::from(format!("切换内嵌页面失败：{e}")))?;
        return Ok(());
    }

    let main_win = app
        .get_window("main")
        .or_else(|| app.windows().into_values().next())
        .ok_or_else(|| IpcError::from("未找到启动器主窗口"))?;

    let app_cb = app.clone();
    let builder = WebviewBuilder::new(NEWS_WEBVIEW_LABEL, WebviewUrl::External(parsed))
        .background_color(bg)
        .on_navigation(|url| url.scheme() == "https")
        .on_page_load(move |wv, payload| {
            let u = payload.url().to_string();
            match payload.event() {
                PageLoadEvent::Started => {
                    let _ = app_cb.emit(
                        "news-webview-load",
                        NewsWebviewLoadPayload {
                            stage: "started",
                            url: u,
                        },
                    );
                }
                PageLoadEvent::Finished => {
                    let _ = wv.show();
                    let _ = app_cb.emit(
                        "news-webview-load",
                        NewsWebviewLoadPayload {
                            stage: "finished",
                            url: u,
                        },
                    );
                }
            }
        });

    let child = main_win
        .add_child(builder, pos, size)
        .map_err(|e| IpcError::from(format!("创建主窗口内嵌阅读视图失败：{e}")))?;
    // 首屏渲染完成前先隐藏原生 WebView 层，避免出现未绘制的纯黑块
    let _ = child.hide();
    Ok(())
}

#[tauri::command]
pub(crate) async fn resize_news_webview(
    app: tauri::AppHandle,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> IpcResult<()> {
    if let Some(existing) = app.get_webview(NEWS_WEBVIEW_LABEL) {
        let _ = existing.set_position(LogicalPosition::new(x.max(0.0), y.max(0.0)));
        let _ = existing.set_size(LogicalSize::new(width.max(120.0), height.max(120.0)));
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn close_news_webview(app: tauri::AppHandle) -> IpcResult<()> {
    if let Some(existing) = app.get_webview(NEWS_WEBVIEW_LABEL) {
        let _ = existing.close();
    }
    Ok(())
}
