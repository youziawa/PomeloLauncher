/* 主页第二屏：多源 Minecraft 探索新闻流 */
import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type { NewsArticle, NewsFeedResult } from '../../api/desktop'
import { fetchNews } from '../../api/desktop'
import { useSettings, useUi } from '../../store/AppStore'
import { Empty, Icon } from '../../components/Primitives'
import { NewsReaderModal, NewsSourcesModal } from '../../components/NewsReaderModal'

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
  const { toast } = useUi()

  const [data, setData] = useState<NewsFeedResult | null>(null)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [selectedSource, setSelectedSource] = useState<string>('all')
  const [query, setQuery] = useState('')
  const [reading, setReading] = useState<NewsArticle | null>(null)
  const [sourcesOpen, setSourcesOpen] = useState(false)

  const scrollRef = useRef<HTMLDivElement>(null)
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

  // 在新闻页滚动到顶部时，继续向上滚轮平滑回到主页
  useEffect(() => {
    if (!active) return
    const el = scrollRef.current
    if (!el) return
    const onWheel = (e: WheelEvent) => {
      if (reading || sourcesOpen) return
      if (e.deltaY >= 0 || Math.abs(e.deltaY) < Math.abs(e.deltaX)) {
        backWheelAccumRef.current = 0
        return
      }
      if (el.scrollTop > 2) {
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
    el.addEventListener('wheel', onWheel, { passive: false })
    return () => el.removeEventListener('wheel', onWheel)
  }, [active, reading, sourcesOpen, onBackHome])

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
    <div className="news-screen" aria-hidden={!active}>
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
                  onClick={() => setReading(art)}
                  onKeyDown={e => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault()
                      setReading(art)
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

      <NewsReaderModal article={reading} onClose={() => setReading(null)} />
      <NewsSourcesModal
        open={sourcesOpen}
        sources={data?.sources ?? []}
        onClose={() => setSourcesOpen(false)}
        onSaved={() => { /* configSig effect 会自动刷新 */ }}
      />
    </div>
  )
}
