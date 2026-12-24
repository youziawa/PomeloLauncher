/* 新闻阅读器弹窗（原生毛玻璃 Markdown 渲染 + 内置 Tauri WebView 窗口）与订阅源管理弹窗 */
import React, { useState } from 'react'
import type { CustomNewsFeed, NewsArticle, NewsSourceInfo } from '../api/desktop'
import { openExternalUrl, openNewsWebview } from '../api/desktop'
import { useSettings, useUi } from '../store/AppStore'
import { Icon, Modal } from './Primitives'
import { MarkdownView } from './MarkdownView'

export function NewsReaderModal({
  article,
  onClose,
}: {
  article: NewsArticle | null
  onClose: () => void
}) {
  const { t } = useSettings()
  const { toast } = useUi()
  const [openingWebview, setOpeningWebview] = useState(false)

  if (!article) return null

  const canOpenWeb = article.url.startsWith('https://')

  const handleOpenWebview = async () => {
    if (!canOpenWeb) return
    setOpeningWebview(true)
    try {
      await openNewsWebview(article.url, article.title)
    } catch (err) {
      toast(String(err), 'danger')
    } finally {
      setOpeningWebview(false)
    }
  }

  const handleOpenExternal = () => {
    if (!article.url) return
    void openExternalUrl(article.url).catch(err => toast(String(err), 'danger'))
  }

  const body = article.body_markdown.trim() || article.summary.trim()

  return (
    <Modal
      onClose={onClose}
      title={article.source_name}
      wide
      footer={
        <>
          <button type="button" className="btn ghost sm" onClick={onClose}>
            {t('common.close')}
          </button>
          {article.url && (
            <button type="button" className="btn soft sm" onClick={handleOpenExternal}>
              <Icon name="external" size={13} />
              {t('news.openBrowser')}
            </button>
          )}
          {canOpenWeb && (
            <button
              type="button"
              className="btn primary sm"
              disabled={openingWebview}
              onClick={handleOpenWebview}
            >
              <Icon name="globe" size={13} />
              {t('news.openWebview')}
            </button>
          )}
        </>
      }
    >
      <div className="news-reader">
        {article.cover_url && (
          <div className="news-reader-cover">
            <img src={article.cover_url} alt={article.title} />
          </div>
        )}
        <div className="news-reader-meta">
          <span className="chip primary">{article.source_name}</span>
          {article.category && article.category !== article.source_name && (
            <span className="chip outline">{article.category}</span>
          )}
          {article.published_at && (
            <span className="news-reader-date">{article.published_at}</span>
          )}
        </div>
        <h2 className="news-reader-title">{article.title}</h2>
        <div className="news-reader-body">
          {body ? (
            <MarkdownView content={body} />
          ) : (
            <p className="news-reader-empty">{t('news.noBodyHint')}</p>
          )}
        </div>
      </div>
    </Modal>
  )
}

export function NewsSourcesModal({
  open,
  sources,
  onClose,
  onSaved,
}: {
  open: boolean
  sources: NewsSourceInfo[]
  onClose: () => void
  onSaved: () => void
}) {
  const { settings, setSettings, t } = useSettings()
  const { toast } = useUi()
  const [name, setName] = useState('')
  const [url, setUrl] = useState('')

  const disabledSet = new Set(settings.newsDisabledSources)

  const toggleSource = (id: string) => {
    const next = new Set(disabledSet)
    if (next.has(id)) next.delete(id)
    else next.add(id)
    setSettings({ newsDisabledSources: Array.from(next) })
    onSaved()
  }

  const addCustomFeed = (e: React.FormEvent) => {
    e.preventDefault()
    const cleanUrl = url.trim()
    if (!/^https?:\/\/.+/i.test(cleanUrl)) {
      toast(t('news.invalidFeedUrl'), 'warning')
      return
    }
    if (settings.newsCustomFeeds.some(f => f.url === cleanUrl)) {
      toast(t('news.duplicateFeed'), 'warning')
      return
    }
    const cleanName = name.trim() || new URL(cleanUrl).hostname
    const next: CustomNewsFeed[] = [
      ...settings.newsCustomFeeds,
      { id: `custom-${Date.now()}`, name: cleanName, url: cleanUrl },
    ]
    setSettings({ newsCustomFeeds: next })
    setName('')
    setUrl('')
    toast(t('news.feedAdded', { name: cleanName }), 'success')
    onSaved()
  }

  const removeCustomFeed = (id: string) => {
    setSettings({
      newsCustomFeeds: settings.newsCustomFeeds.filter(f => f.id !== id),
      newsDisabledSources: settings.newsDisabledSources.filter(s => s !== id),
    })
    onSaved()
  }

  if (!open) return null

  const builtins = sources.filter(s => s.builtin)

  return (
    <Modal
      onClose={onClose}
      title={t('news.manageSources')}
      footer={
        <button type="button" className="btn primary sm" onClick={onClose}>
          {t('common.close')}
        </button>
      }
    >
      <div className="news-sources-mgr">
        <div className="news-sources-group">
          <div className="news-sources-label">{t('news.builtinSources')}</div>
          {builtins.map(src => {
            const enabled = !disabledSet.has(src.id)
            return (
              <label key={src.id} className="news-source-row">
                <div className="news-source-info">
                  <span className="news-source-name">{src.name}</span>
                  <span className="news-source-url">{src.url}</span>
                </div>
                <input
                  type="checkbox"
                  checked={enabled}
                  onChange={() => toggleSource(src.id)}
                />
              </label>
            )
          })}
        </div>

        <div className="news-sources-group">
          <div className="news-sources-label">{t('news.customSources')}</div>
          {settings.newsCustomFeeds.length === 0 ? (
            <div className="news-source-empty">{t('news.customEmpty')}</div>
          ) : (
            settings.newsCustomFeeds.map(feed => (
              <div key={feed.id} className="news-source-row">
                <div className="news-source-info">
                  <span className="news-source-name">{feed.name}</span>
                  <span className="news-source-url">{feed.url}</span>
                </div>
                <button
                  type="button"
                  className="iconbtn danger"
                  aria-label={t('common.delete')}
                  onClick={() => removeCustomFeed(feed.id)}
                >
                  <Icon name="trash" size={13} />
                </button>
              </div>
            ))
          )}

          <form className="news-add-form" onSubmit={addCustomFeed}>
            <input
              className="input"
              type="text"
              placeholder={t('news.feedNamePlaceholder')}
              value={name}
              onChange={e => setName(e.target.value)}
            />
            <input
              className="input"
              type="url"
              placeholder="https://example.com/feed.xml"
              value={url}
              onChange={e => setUrl(e.target.value)}
            />
            <button type="submit" className="btn soft sm">
              <Icon name="plus" size={13} />
              {t('common.add')}
            </button>
          </form>
        </div>
      </div>
    </Modal>
  )
}
