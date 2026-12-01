/* 资源中心：Modrinth 目录 + CurseForge 官方 API 搜索 */
import React, { useEffect, useState } from 'react'
import { useApp } from '../store'
import { Icon, Empty, ResourceIcon } from '../ui'
import { ResCategory, ResourceItem } from '../types'
import { searchCurseforge, searchModrinth } from '../desktop'

function formatCount(n: number) {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`
  return String(n)
}

export default function Resources() {
  const app = useApp()
  const t = app.t
  const CATS: { key: 'all' | ResCategory; label: string; icon: string }[] = [
    { key: 'all', label: t('res.catAll'), icon: 'grid' },
    { key: 'mod', label: t('res.catMod'), icon: 'package' },
    { key: 'resourcepack', label: t('res.catRp'), icon: 'image' },
    { key: 'shader', label: t('res.catShader'), icon: 'sun' },
    { key: 'modpack', label: t('res.catModpack'), icon: 'layers' },
    { key: 'world', label: t('res.catWorld'), icon: 'globe' },
  ]

  const [q, setQ] = useState('')
  const [cat, setCat] = useState<'all' | ResCategory>('all')
  const [source, setSource] = useState<'modrinth' | 'curseforge'>('modrinth')
  const [fitInstance, setFitInstance] = useState(true)
  const [hits, setHits] = useState<ResourceItem[]>([])
  const [loading, setLoading] = useState(false)
  const [err, setErr] = useState('')
  const current = app.instances.find(i => i.id === app.currentId)
  const key = app.settings.curseforgeKey.trim()

  useEffect(() => {
    let on = true
    const timer = window.setTimeout(() => {
      setLoading(true)
      setErr('')
      const done = (list: ResourceItem[]) => {
        if (!on) return
        setHits(list)
        setLoading(false)
      }
      const fail = (e: unknown) => { if (on) { setErr(String(e)); setHits([]); setLoading(false) } }
      if (source === 'curseforge') {
        const game = fitInstance ? current?.mcVersion : undefined
        const loader = fitInstance && current && current.loader !== 'Vanilla' ? current.loader : undefined
        searchCurseforge(key, q.trim(), cat, game, loader)
          .then(list => done(list.map(p => ({
            id: `cf-${p.id}`,
            name: p.name,
            zhName: p.zh_name || p.name,
            category: (p.category as ResCategory) || 'mod',
            desc: p.summary,
            downloads: formatCount(p.downloads),
            versions: [],
            tone: '#4A90D9',
            slug: p.slug,
            source: 'curseforge' as const,
            curseId: p.id,
            iconUrl: p.icon_url || undefined,
          }))))
          .catch(fail)
      } else {
        searchModrinth(q.trim(), cat)
          .then(list => done(list.map(p => ({
            id: `mr-${p.slug}`,
            name: p.name,
            zhName: p.zh_name || p.name,
            category: (p.category as ResCategory) || 'mod',
            desc: p.summary,
            downloads: formatCount(p.downloads),
            versions: [],
            tone: '#7BA23F',
            slug: p.slug,
            source: 'modrinth' as const,
            iconUrl: p.icon_url || undefined,
          }))))
          .catch(fail)
      }
    }, 280)
    return () => { on = false; window.clearTimeout(timer) }
  }, [source, key, q, cat, fitInstance, current?.mcVersion, current?.loader])

  return (
    <div>
      <div className="page-head">
        <h1>{t('res.title')}</h1>
        <button type="button" className={`chip ${source === 'modrinth' ? 'primary' : 'outline'}`} onClick={() => setSource('modrinth')}>
          <Icon name="globe" size={12} />Modrinth
        </button>
        <button type="button" className={`chip ${source === 'curseforge' ? 'primary' : 'outline'}`} onClick={() => setSource('curseforge')}>
          CurseForge
        </button>
        <span className="spacer" />
        <span className="search-wrap">
          <Icon name="search" />
          <input className="input" style={{ width: 280 }} placeholder={t('res.searchPlaceholder')} value={q} onChange={e => setQ(e.target.value)} />
        </span>
      </div>
      <div className="tabs" style={{ marginBottom: 14 }}>
        {CATS.map(c => (
          <button key={c.key} className={`tab ${cat === c.key ? 'active' : ''}`} onClick={() => setCat(c.key)}>
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}><Icon name={c.icon} size={14} />{c.label}</span>
          </button>
        ))}
        {source === 'curseforge' && current && (
          <button type="button" className={`chip ${fitInstance ? 'primary' : 'outline'}`} style={{ marginLeft: 8 }} onClick={() => setFitInstance(v => !v)}>
            {fitInstance ? t('res.fitOnly', { ver: current.mcVersion, loader: current.loader !== 'Vanilla' ? ` · ${current.loader}` : '' }) : t('res.fitAll')}
          </button>
        )}
      </div>
      {loading && <p className="muted small">{t('res.searching', { source: source === 'curseforge' ? 'CurseForge' : 'Modrinth' })}</p>}
      {err && (
        <div className="card"><Empty icon="alert" title={t('res.searchFail')} hint={err} /></div>
      )}
      {!err && hits.length === 0 && !loading ? (
        <div className="card">
          <Empty icon="search" title={q ? t('res.emptyQuery', { q }) : t('res.emptyNone')} hint={t('res.emptyHint')}
            action={<button className="btn soft sm" onClick={() => { setQ(''); setCat('all'); setFitInstance(false) }}>{t('res.clearFilter')}</button>} />
        </div>
      ) : !err && (
        <div className="res-list">
          {hits.map(r => {
            const installed = app.installedIds.includes(r.id)
            const primaryTitle = app.locale === 'en' ? r.name : r.zhName
            return (
              <div key={r.id} className="card res-item">
                <ResourceIcon slug={r.source === 'modrinth' ? r.slug : undefined} iconUrl={r.iconUrl} tone={r.tone} category={r.category} />
                <div className="info">
                  <div className="name">{primaryTitle}{primaryTitle !== r.name && <span className="en">{r.name}</span>}</div>
                  <div className="desc">{r.desc}</div>
                  <div className="meta">
                    <span className="num"><Icon name="download" size={12} /> {r.downloads}</span>
                    {r.versions.slice(0, 3).map(v => <span key={v} className="chip outline num">{v}</span>)}
                    {r.loader && <span className="chip">{r.loader}</span>}
                    {r.source === 'curseforge' && <span className="chip outline">CurseForge</span>}
                    {r.deps && <span className="chip accent">{t('res.needsDep')}</span>}
                  </div>
                </div>
                <div className="side">
                  {installed ? (
                    <span className="chip success"><Icon name="check" size={12} />{t('res.installed')}</span>
                  ) : (
                    <button className="btn soft sm" onClick={() => app.openModal({ type: 'install', res: r })}>
                      <Icon name="download" size={13} />{t('common.install')}
                    </button>
                  )}
                </div>
              </div>
            )
          })}
        </div>
      )}
      <p className="muted small" style={{ marginTop: 14 }}>
        {t('res.footNote')}
      </p>
    </div>
  )
}
