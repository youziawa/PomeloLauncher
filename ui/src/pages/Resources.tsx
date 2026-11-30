/* 资源中心：Modrinth 目录 + CurseForge 官方 API 搜索 */
import React, { useEffect, useState } from 'react'
import { useApp } from '../store'
import { Icon, Empty, ResourceIcon } from '../ui'
import { ResCategory, ResourceItem } from '../types'
import { searchCurseforge, searchModrinth } from '../desktop'

const CATS: { key: 'all' | ResCategory; label: string; icon: string }[] = [
  { key: 'all', label: '全部', icon: 'grid' },
  { key: 'mod', label: '模组', icon: 'package' },
  { key: 'resourcepack', label: '资源包', icon: 'image' },
  { key: 'shader', label: '光影', icon: 'sun' },
  { key: 'modpack', label: '整合包', icon: 'layers' },
  { key: 'world', label: '世界', icon: 'globe' },
]

function formatCount(n: number) {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`
  return String(n)
}

export default function Resources() {
  const app = useApp()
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
        <h1>资源中心</h1>
        <button type="button" className={`chip ${source === 'modrinth' ? 'primary' : 'outline'}`} onClick={() => setSource('modrinth')}>
          <Icon name="globe" size={12} />Modrinth
        </button>
        <button type="button" className={`chip ${source === 'curseforge' ? 'primary' : 'outline'}`} onClick={() => setSource('curseforge')}>
          CurseForge
        </button>
        <span className="spacer" />
        <span className="search-wrap">
          <Icon name="search" />
          <input className="input" style={{ width: 280 }} placeholder="搜索模组/光影（支持中文：钠、光影、机械动力）…" value={q} onChange={e => setQ(e.target.value)} />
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
            {fitInstance ? `仅 ${current.mcVersion}${current.loader !== 'Vanilla' ? ' · ' + current.loader : ''}` : '不限实例版本'}
          </button>
        )}
      </div>
      {loading && <p className="muted small">正在搜索{source === 'curseforge' ? ' CurseForge' : ' Modrinth'}…</p>}
      {err && (
        <div className="card"><Empty icon="alert" title="搜索失败" hint={err} /></div>
      )}
      {!err && hits.length === 0 && !loading ? (
        <div className="card">
          <Empty icon="search" title={q ? `没有找到与「${q}」相关的资源` : '没有符合条件的资源'} hint="换个关键词，或关掉「仅当前实例」再搜"
            action={<button className="btn soft sm" onClick={() => { setQ(''); setCat('all'); setFitInstance(false) }}>清除筛选</button>} />
        </div>
      ) : !err && (
        <div className="res-list">
          {hits.map(r => {
            const installed = app.installedIds.includes(r.id)
            return (
              <div key={r.id} className="card res-item">
                <ResourceIcon slug={r.source === 'modrinth' ? r.slug : undefined} iconUrl={r.iconUrl} tone={r.tone} category={r.category} />
                <div className="info">
                  <div className="name">{r.zhName}{r.zhName !== r.name && <span className="en">{r.name}</span>}</div>
                  <div className="desc">{r.desc}</div>
                  <div className="meta">
                    <span className="num"><Icon name="download" size={12} /> {r.downloads}</span>
                    {r.versions.slice(0, 3).map(v => <span key={v} className="chip outline num">{v}</span>)}
                    {r.loader && <span className="chip">{r.loader}</span>}
                    {r.source === 'curseforge' && <span className="chip outline">CurseForge</span>}
                    {r.deps && <span className="chip accent">需要前置</span>}
                  </div>
                </div>
                <div className="side">
                  {installed ? (
                    <span className="chip success"><Icon name="check" size={12} />已安装</span>
                  ) : (
                    <button className="btn soft sm" onClick={() => app.openModal({ type: 'install', res: r })}>
                      <Icon name="download" size={13} />安装
                    </button>
                  )}
                </div>
              </div>
            )
          })}
        </div>
      )}
      <p className="muted small" style={{ marginTop: 14 }}>
        搜索结果来自 Modrinth 和 CurseForge。这里安装的是单个文件。整合包用实例页的「导入整合包」。
      </p>
    </div>
  )
}
