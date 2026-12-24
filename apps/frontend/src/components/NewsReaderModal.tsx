/* 新闻订阅源管理弹窗（开关内置官方源与增删自定义 RSS/Atom 订阅源） */
import React, { useState } from 'react'
import type { CustomNewsFeed, NewsSourceInfo } from '../api/desktop'
import { useSettings, useUi } from '../store/AppStore'
import { Icon, Modal } from './Primitives'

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

  if (!open) return null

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
