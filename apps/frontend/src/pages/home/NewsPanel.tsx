/* 主页第二屏：多源 Minecraft 探索新闻流 + 主窗口内嵌原生网页浏览 */
import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type { NewsArticle, NewsFeedResult } from '../../api/desktop'
import {
  closeNewsWebview,
  fetchNews,
  onNewsWebviewLoad,
  openExternalUrl,
  openNewsWebview,
  resizeNewsWebview,
} from '../../api/desktop'
import { useSettings, useUi } from '../../store/AppStore'
import { Empty, Icon } from '../../components/Primitives'
import { MarkdownView } from '../../components/MarkdownView'
import { NewsSourcesModal } from '../../components/NewsReaderModal'

const SOURCE_ACCENTS: Record<string, string> = {
  mojang_news: '#4d9a3e',
  mojang_patch: '#3d82c4',
  fabric: '#c48f45',
  neoforge: '#d46b3b',
  modrinth: '#1bd96a',
}

export function NewsPanel({
  active,
  onBackHome,
}: {
  active: boolean
  onBackHome: () => void
}) {
  const { t, settings } = useSettings()
  const { toast, modal } = useUi()

  const [data, setData] = useState<NewsFeedResult | null>(null)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [selectedSource, setSelectedSource] = useState<string>('all')
  const [query, setQuery] = useState('')
  const [activeArticle, setActiveArticle] = useState<NewsArticle | null>(null)
  const [viewMode, setViewMode] = useState<'webview' | 'reader'>('webview')
  const [webLoadState, setWebLoadState] = useState<'loading' | 'ready' | 'slow'>('loading')
  const [webLoadPct, setWebLoadPct] = useState(0)
  const [reloadSeq, setReloadSeq] = useState(0)
  const [sourcesOpen, setSourcesOpen] = useState(false)

  const screenRef = useRef<HTMLDivElement>(null)
  const scrollRef = useRef<HTMLDivElement>(null)
  const webviewHostRef = useRef<HTMLDivElement>(null)
  const loadedOnceRef = useRef(false)
  const backWheelAccumRef = useRef(0)
  const lastWheelAtRef = useRef(0)

  const loadNews = useCallback(async (forceRefresh = false) => {
    setLoading(true)
    setError(null)
    try {
      const res = await fetchNews(forceRefresh)
      setData(res)
      if (forceRefresh && res.errors.length > 0 && res.articles.length > 0) {
        toast(t('news.partialFailed', { count: res.errors.length }), 'warning')
      }
    } catch (err) {
      setError(String(err))
    } finally {
      setLoading(false)
    }
  }, [t, toast])

  // 仅在首次滑入新闻页时懒加载，零影响启动器冷启动
  useEffect(() => {
    if (active && !loadedOnceRef.current) {
      loadedOnceRef.current = true
      void loadNews(false)
    }
  }, [active, loadNews])

  // 订阅源配置变更后自动刷新
  const configSig = `${settings.newsDisabledSources.join(',')}|${settings.newsCustomFeeds.map(f => f.url).join(',')}`
  const prevConfigSigRef = useRef(configSig)
  useEffect(() => {
    if (prevConfigSigRef.current !== configSig) {
      prevConfigSigRef.current = configSig
      if (loadedOnceRef.current) {
        void loadNews(true)
      }
    }
  }, [configSig, loadNews])

  const openArticle = useCallback((art: NewsArticle) => {
    setActiveArticle(art)
    setViewMode(art.url.startsWith('https://') ? 'webview' : 'reader')
  }, [])

  const closeArticle = useCallback(() => {
    setActiveArticle(null)
    void closeNewsWebview().catch(() => {})
  }, [])

  // 挂载/同步/销毁主窗口内嵌原生子 WebView（避免切页、弹窗或切到纯净阅读时残留遮挡）
  const shouldShowWebview =
    active
    && !!activeArticle
    && viewMode === 'webview'
    && activeArticle.url.startsWith('https://')
    && !sourcesOpen
    && modal === null

  useEffect(() => {
    if (!shouldShowWebview || !activeArticle) {
      void closeNewsWebview().catch(() => {})
      return
    }
    const host = webviewHostRef.current
    if (!host) return

    let cancelled = false
    setWebLoadState('loading')
    setWebLoadPct(14)

    let offLoad: (() => void) | undefined
    void onNewsWebviewLoad(ev => {
      if (cancelled) return
      if (ev.stage === 'started') {
        setWebLoadState('loading')
        setWebLoadPct(p => (p < 20 ? 22 : p))
      } else if (ev.stage === 'finished') {
        setWebLoadPct(100)
        setWebLoadState('ready')
      }
    }).then(fn => {
      if (cancelled) fn()
      else offLoad = fn
    })

    const pctTimer = window.setInterval(() => {
      setWebLoadPct(prev => (prev >= 90 ? prev : Math.min(90, prev + Math.max(2, (90 - prev) * 0.16))))
    }, 320)
    const slowTimer = window.setTimeout(() => {
      if (!cancelled) setWebLoadState(s => (s === 'ready' ? 'ready' : 'slow'))
    }, 8000)

    const isDark = document.documentElement.dataset.theme === 'dark'
    const syncRect = (isInit: boolean) => {
      if (cancelled) return
      const r = host.getBoundingClientRect()
      if (r.width < 40 || r.height < 40) return
      if (isInit) {
        void openNewsWebview(activeArticle.url, r.left, r.top, r.width, r.height, isDark).catch(err => {
          if (!cancelled) {
            toast(String(err), 'warning')
            setViewMode('reader')
          }
        })
      } else {
        void resizeNewsWebview(r.left, r.top, r.width, r.height).catch(() => {})
      }
    }

    // 等双屏滑轨过渡稳定或首帧布局完成后定位贴合
    const raf = requestAnimationFrame(() => syncRect(true))
    const timer = window.setTimeout(() => syncRect(false), 480)
    const ro = new ResizeObserver(() => syncRect(false))
    ro.observe(host)
    const onWinResize = () => syncRect(false)
    window.addEventListener('resize', onWinResize)

    return () => {
      cancelled = true
      offLoad?.()
      cancelAnimationFrame(raf)
      window.clearTimeout(timer)
      window.clearTimeout(slowTimer)
      window.clearInterval(pctTimer)
      ro.disconnect()
      window.removeEventListener('resize', onWinResize)
      void closeNewsWebview().catch(() => {})
    }
  }, [shouldShowWebview, activeArticle, reloadSeq, toast])

  // 组件卸载时兜底清理子 WebView
  useEffect(() => () => { void closeNewsWebview().catch(() => {}) }, [])

  // Esc 快捷键：阅读中先退回列表，列表中退回主页
  useEffect(() => {
    if (!active) return
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || sourcesOpen || modal !== null) return
      if (activeArticle) {
        closeArticle()
      } else {
        onBackHome()
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [active, activeArticle, sourcesOpen, modal, closeArticle, onBackHome])

  // 整个新闻页任意区域（含顶栏、筛选栏、空白处与列表顶部）向上滚轮平滑回到主页
  useEffect(() => {
    if (!active) return
    const screen = screenRef.current
    if (!screen) return
    const onWheel = (e: WheelEvent) => {
      if (activeArticle || sourcesOpen || modal !== null) {
        backWheelAccumRef.current = 0
        return
      }
      if (e.deltaY >= 0 || Math.abs(e.deltaY) < Math.abs(e.deltaX)) {
        backWheelAccumRef.current = 0
        return
      }
      const scroller = scrollRef.current
      const insideScroller = scroller ? scroller.contains(e.target as Node) : false
      if (insideScroller && scroller && scroller.scrollTop > 2) {
        backWheelAccumRef.current = 0
        return
      }
      const now = performance.now()
      if (now - lastWheelAtRef.current > 240) backWheelAccumRef.current = 0
      lastWheelAtRef.current = now
      backWheelAccumRef.current += -e.deltaY
      if (backWheelAccumRef.current >= 70) {
        e.preventDefault()
        backWheelAccumRef.current = 0
        onBackHome()
      }
    }
    screen.addEventListener('wheel', onWheel, { passive: false })
    return () => screen.removeEventListener('wheel', onWheel)
  }, [active, activeArticle, sourcesOpen, modal, onBackHome])

  const enabledSources = useMemo(
    () => (data?.sources ?? []).filter(s => s.enabled),
    [data?.sources],
  )

  const filtered = useMemo(() => {
    const items = data?.articles ?? []
    const q = query.trim().toLowerCase()
    return items.filter(a => {
      if (selectedSource !== 'all' && a.source_id !== selectedSource) return false
      if (!q) return true
      return (
        a.title.toLowerCase().includes(q)
        || a.summary.toLowerCase().includes(q)
        || a.source_name.toLowerCase().includes(q)
      )
    })
  }, [data?.articles, selectedSource, query])

  return (
    <div className="news-screen" ref={screenRef} aria-hidden={!active}>
      {activeArticle ? (
        <div className="news-embedded">
          <div className="card news-embedded-bar">
            <button type="button" className="btn soft sm" onClick={closeArticle}>
              <Icon name="chevron-left" size={14} />
              {t('news.backList')}
            </button>
            <div className="news-embedded-title">
              <span className="chip primary">{activeArticle.source_name}</span>
              <strong title={activeArticle.title}>{activeArticle.title}</strong>
            </div>
            <div className="news-embedded-ops">
              {viewMode === 'webview' && activeArticle.url.startsWith('https://') && (
                <button
                  type="button"
                  className="iconbtn"
                  title={t('common.refresh')}
                  aria-label={t('common.refresh')}
                  onClick={() => setReloadSeq(n => n + 1)}
                >
                  <Icon name="refresh" size={14} className={webLoadState === 'loading' ? 'spin' : undefined} />
                </button>
              )}
              {activeArticle.url.startsWith('https://') && (
                <button
                  type="button"
                  className="btn soft sm"
                  onClick={() => setViewMode(m => (m === 'webview' ? 'reader' : 'webview'))}
                >
                  <Icon name={viewMode === 'webview' ? 'book' : 'globe'} size={13} />
                  {viewMode === 'webview' ? t('news.pureReader') : t('news.webViewMode')}
                </button>
              )}
              {activeArticle.url && (
                <button
                  type="button"
                  className="btn ghost sm"
                  title={t('news.openBrowser')}
                  onClick={() => void openExternalUrl(activeArticle.url).catch(err => toast(String(err), 'danger'))}
                >
                  <Icon name="external" size={13} />
                  {t('news.openBrowser')}
                </button>
              )}
            </div>
          </div>

          <div className="news-embedded-stage">
            {viewMode === 'webview' && activeArticle.url.startsWith('https://') ? (
              <div className="news-webview-host" ref={webviewHostRef}>
                <div className={`news-load-bar${webLoadState === 'ready' ? ' done' : ''}`}>
                  <i style={{ width: `${Math.round(webLoadPct)}%` }} />
                </div>
                <div className="news-load-preview">
                  {activeArticle.cover_url && (
                    <img
                      className="news-load-preview-cover"
                      src={activeArticle.cover_url}
                      alt={activeArticle.title}
                    />
                  )}
                  <h3>{activeArticle.title}</h3>
                  {activeArticle.summary && <p>{activeArticle.summary}</p>}
                  <div className="news-load-status">
                    <Icon name="refresh" size={14} className="spin" />
                    <span>{t('news.loadingPage')} {Math.round(webLoadPct)}%</span>
                  </div>
                  {webLoadState === 'slow' && (
                    <div className="news-slow-hint">
                      <span>{t('news.slowLoadHint')}</span>
                      <div className="news-slow-ops">
                        <button type="button" className="btn soft sm" onClick={() => setViewMode('reader')}>
                          <Icon name="book" size={13} />
                          {t('news.pureReader')}
                        </button>
                        <button
                          type="button"
                          className="btn ghost sm"
                          onClick={() => void openExternalUrl(activeArticle.url).catch(err => toast(String(err), 'danger'))}
                        >
                          <Icon name="external" size={13} />
                          {t('news.openBrowser')}
                        </button>
                      </div>
                    </div>
                  )}
                </div>
              </div>
            ) : (
              <div className="news-inline-reader">
                {activeArticle.cover_url && (
                  <div className="news-reader-cover">
                    <img src={activeArticle.cover_url} alt={activeArticle.title} />
                  </div>
                )}
                <div className="news-reader-meta">
                  <span className="chip primary">{activeArticle.source_name}</span>
                  {activeArticle.category && activeArticle.category !== activeArticle.source_name && (
                    <span className="chip outline">{activeArticle.category}</span>
                  )}
                  {activeArticle.published_at && (
                    <span className="news-reader-date">{activeArticle.published_at}</span>
                  )}
                </div>
                <h2 className="news-reader-title">{activeArticle.title}</h2>
                {activeArticle.body_markdown.trim() || activeArticle.summary.trim() ? (
                  <MarkdownView content={activeArticle.body_markdown.trim() || activeArticle.summary.trim()} />
                ) : (
                  <p className="news-reader-empty">{t('news.noBodyHint')}</p>
                )}
              </div>
            )}
          </div>
        </div>
      ) : (
        <>
          {/* 顶部返回主页轻盈小箭头 */}
          <div className="news-top-cue-wrap">
            <button
              type="button"
              className="home-slide-cue up"
              onClick={onBackHome}
              title={t('news.backHome')}
              aria-label={t('news.backHome')}
            >
              <Icon name="chevron-up" size={16} />
              <span>{t('news.backHome')}</span>
            </button>
          </div>

          {/* 顶部工具栏：标题 + 搜索 + 刷新 + 订阅源管理 */}
          <div className="news-header">
            <div className="news-header-title">
              <h2>{t('news.title')}</h2>
              {data && (
                <span className="news-count-badge">
                  {t('news.articleCount', { count: filtered.length })}
                </span>
              )}
            </div>
            <div className="news-header-actions">
              <div className="news-search-wrap">
                <Icon name="search" size={14} />
                <input
                  className="input news-search-input"
                  type="search"
                  placeholder={t('news.searchPlaceholder')}
                  value={query}
                  onChange={e => setQuery(e.target.value)}
                />
              </div>
              <button
                type="button"
                className="btn soft sm"
                disabled={loading}
                onClick={() => void loadNews(true)}
                title={t('common.refresh')}
              >
                <Icon name="refresh" size={13} className={loading ? 'spin' : undefined} />
                {t('common.refresh')}
              </button>
              <button
                type="button"
                className="btn soft sm"
                onClick={() => setSourcesOpen(true)}
              >
                <Icon name="settings" size={13} />
                {t('news.sourcesBtn')}
              </button>
            </div>
          </div>

          {/* 源筛选胶囊栏 */}
          <div className="news-source-bar">
            <button
              type="button"
              className={`news-filter-pill${selectedSource === 'all' ? ' active' : ''}`}
              onClick={() => setSelectedSource('all')}
            >
              {t('news.allSources')}
            </button>
            {enabledSources.map(src => (
              <button
                key={src.id}
                type="button"
                className={`news-filter-pill${selectedSource === src.id ? ' active' : ''}`}
                onClick={() => setSelectedSource(src.id)}
              >
                <span
                  className="news-source-dot"
                  style={{ background: SOURCE_ACCENTS[src.id] ?? 'var(--primary)' }}
                />
                {src.name}
              </button>
            ))}
          </div>

          {/* 单源部分拉取失败提示条 */}
          {data && data.errors.length > 0 && (
            <div className="news-warn-bar">
              <Icon name="alert" size={13} />
              <span>{t('news.partialFailedDetail', { list: data.errors.slice(0, 2).join('；') })}</span>
            </div>
          )}

          {/* 可滚动新闻卡片网格 */}
          <div className="news-scroll" ref={scrollRef}>
            {loading && !data ? (
              <div className="news-grid">
                {Array.from({ length: 6 }).map((_, idx) => (
                  <div key={idx} className="card news-card news-card-skeleton">
                    <div className="news-card-cover skel" />
                    <div className="news-card-body">
                      <div className="skel-line short" />
                      <div className="skel-line" />
                      <div className="skel-line mid" />
                    </div>
                  </div>
                ))}
              </div>
            ) : error && !data ? (
              <div className="card">
                <Empty
                  icon="alert"
                  title={t('news.loadFailed')}
                  hint={error}
                  action={
                    <button type="button" className="btn primary sm" onClick={() => void loadNews(true)}>
                      <Icon name="refresh" size={13} />
                      {t('common.refresh')}
                    </button>
                  }
                />
              </div>
            ) : filtered.length === 0 ? (
              <div className="card">
                <Empty
                  icon="globe"
                  title={t('news.emptyTitle')}
                  hint={t('news.emptyHint')}
                  action={
                    <button type="button" className="btn soft sm" onClick={() => { setSelectedSource('all'); setQuery('') }}>
                      {t('news.resetFilter')}
                    </button>
                  }
                />
              </div>
            ) : (
              <div className="news-grid">
                {filtered.map(art => {
                  const accent = SOURCE_ACCENTS[art.source_id] ?? 'var(--primary)'
                  return (
                    <article
                      key={`${art.source_id}:${art.id}`}
                      className="card news-card"
                      role="button"
                      tabIndex={0}
                      onClick={() => openArticle(art)}
                      onKeyDown={e => {
                        if (e.key === 'Enter' || e.key === ' ') {
                          e.preventDefault()
                          openArticle(art)
                        }
                      }}
                    >
                      <div className="news-card-cover">
                        {art.cover_url ? (
                          <img src={art.cover_url} alt={art.title} loading="lazy" />
                        ) : (
                          <div
                            className="news-card-cover-placeholder"
                            style={{ '--news-accent': accent } as React.CSSProperties}
                          >
                            <Icon name="globe" size={26} />
                            <span>{art.source_name}</span>
                          </div>
                        )}
                        <span className="news-card-source-tag" style={{ '--news-accent': accent } as React.CSSProperties}>
                          {art.source_name}
                        </span>
                      </div>
                      <div className="news-card-body">
                        <div className="news-card-meta">
                          {art.category && art.category !== art.source_name && (
                            <span className="news-card-cat">{art.category}</span>
                          )}
                          {art.published_at && <span className="news-card-date">{art.published_at}</span>}
                        </div>
                        <h3 className="news-card-title">{art.title}</h3>
                        {art.summary && <p className="news-card-summary">{art.summary}</p>}
                      </div>
                    </article>
                  )
                })}
              </div>
            )}
          </div>
        </>
      )}

      <NewsSourcesModal
        open={sourcesOpen}
        sources={data?.sources ?? []}
        onClose={() => setSourcesOpen(false)}
        onSaved={() => { /* configSig effect 会自动刷新 */ }}
      />
    </div>
  )
}
