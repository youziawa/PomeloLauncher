/* 新闻订阅源管理弹窗（开关内置源、增删自定义 RSS / Atom / 社区 JSON 数据源并显示在线状态） */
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
  const metaByUrl = new Map(sources.map(s => [s.url, s]))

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

  const renderStatus = (online?: boolean) => {
    if (online === true) return <span className="news-status-pill online">{t('news.statusOnline')}</span>
    if (online === false) return <span className="news-status-pill offline">{t('news.statusOffline')}</span>
    return null
  }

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
                <div className="news-source-left">
                  <span className="news-source-icon-fallback">
                    <Icon name="globe" size={14} />
                  </span>
                  <div className="news-source-info">
                    <span className="news-source-name">{src.name}</span>
                    <span className="news-source-url">{src.url}</span>
                  </div>
                </div>
                <div className="news-source-right">
                  {enabled && renderStatus(src.online)}
                  <input
                    type="checkbox"
                    checked={enabled}
                    onChange={() => toggleSource(src.id)}
                  />
                </div>
              </label>
            )
          })}
        </div>

        <div className="news-sources-group">
          <div className="news-sources-label">{t('news.customSources')}</div>
          {settings.newsCustomFeeds.length === 0 ? (
            <div className="news-source-empty">{t('news.customEmpty')}</div>
          ) : (
            settings.newsCustomFeeds.map(feed => {
              const info = metaByUrl.get(feed.url)
              const displayName = info?.name || feed.name
              const enabled = !disabledSet.has(feed.id)
              return (
                <div key={feed.id} className="news-source-row">
                  <div className="news-source-left">
                    {info?.icon_url ? (
                      <img className="news-source-icon" src={info.icon_url} alt={displayName} />
                    ) : (
                      <span className="news-source-icon-fallback">
                        <Icon name="globe" size={14} />
                      </span>
                    )}
                    <div className="news-source-info">
                      <div className="news-source-head">
                        <span className="news-source-name">{displayName}</span>
                        {info?.full_name && info.full_name !== displayName && (
                          <span className="news-source-sub">{info.full_name}</span>
                        )}
                      </div>
                      <span className="news-source-url">{feed.url}</span>
                    </div>
                  </div>
                  <div className="news-source-right">
                    {enabled && renderStatus(info?.online)}
                    <input
                      type="checkbox"
                      checked={enabled}
                      onChange={() => toggleSource(feed.id)}
                    />
                    <button
                      type="button"
                      className="iconbtn danger"
                      aria-label={t('common.delete')}
                      onClick={() => removeCustomFeed(feed.id)}
                    >
                      <Icon name="trash" size={13} />
                    </button>
                  </div>
                </div>
              )
            })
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
              placeholder="https://mc.sjtu.cn/api-sjmcl/article"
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
