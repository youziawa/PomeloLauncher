//! 桌面端新闻中心命令薄封装：拉取多源新闻流与在内置 WebView 窗口中打开原网页。

use crate::state::*;
use pomelo_core::news::NewsFeedResult;
use tauri::{Manager, State, WebviewUrl, WebviewWindowBuilder};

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

#[tauri::command]
pub(crate) async fn open_news_webview(
    app: tauri::AppHandle,
    url: String,
    title: Option<String>,
) -> IpcResult<()> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        return Err(IpcError::from("内置浏览窗口仅支持打开 https:// 链接"));
    }
    let parsed: tauri::Url = trimmed
        .parse()
        .map_err(|e| IpcError::from(format!("无效的文章链接：{e}")))?;
    let win_title = title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("{s} · PomeloLauncher"))
        .unwrap_or_else(|| "新闻阅读 · PomeloLauncher".into());

    if let Some(existing) = app.get_webview_window("news-viewer") {
        let _ = existing.set_title(&win_title);
        existing
            .navigate(parsed)
            .map_err(|e| IpcError::from(format!("切换内置窗口页面失败：{e}")))?;
        let _ = existing.unminimize();
        let _ = existing.set_focus();
        return Ok(());
    }

    WebviewWindowBuilder::new(&app, "news-viewer", WebviewUrl::External(parsed))
        .title(&win_title)
        .inner_size(1060.0, 740.0)
        .min_inner_size(640.0, 480.0)
        .center()
        .build()
        .map_err(|e| IpcError::from(format!("打开内置阅读窗口失败：{e}")))?;
    Ok(())
}
