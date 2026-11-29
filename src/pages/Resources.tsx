/* 资源中心：Modrinth 目录 + CurseForge 官方 API 搜索 */
import React, { useEffect, useState } from 'react'
import { useApp } from '../store'
import { Icon, Empty, ResourceIcon } from '../ui'
import { resourceCatalog, ResCategory, ResourceItem } from '../mock'
import { isDesktop, searchCurseforge } from '../desktop'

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
  const desktop = isDesktop()
  const current = app.instances.find(i => i.id === app.currentId)
  const key = app.settings.curseforgeKey.trim()

  useEffect(() => {
    if (source !== 'curseforge' || !desktop || !key) return
    let on = true
    const timer = window.setTimeout(() => {
      setLoading(true)
      setErr('')
      const game = fitInstance ? current?.mcVersion : undefined
      const loader = fitInstance && current && current.loader !== 'Vanilla' ? current.loader : undefined
      searchCurseforge(key, q.trim(), cat, game, loader)
        .then(list => {
          if (!on) return
          setHits(list.map(p => ({
            id: `cf-${p.id}`,
            name: p.name,
            zhName: p.name,
            category: (p.category as ResCategory) || 'mod',
            desc: p.summary,
            downloads: formatCount(p.downloads),
            versions: [],
            tone: '#4A90D9',
            slug: p.slug,
            source: 'curseforge' as const,
            curseId: p.id,
            iconUrl: p.icon_url || undefined,
          })))
          setLoading(false)
        })
        .catch(e => { if (on) { setErr(String(e)); setHits([]); setLoading(false) } })
    }, 280)
    return () => { on = false; window.clearTimeout(timer) }
  }, [source, desktop, key, q, cat, fitInstance, current?.mcVersion, current?.loader])

  const catalog = resourceCatalog.filter(r =>
    (cat === 'all' || r.category === cat) &&
    (q === '' || r.name.toLowerCase().includes(q.toLowerCase()) || r.zhName.includes(q))
  )
  const list = source === 'curseforge' ? hits : catalog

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
          <input className="input" style={{ width: 260 }} placeholder={source === 'curseforge' ? '搜索 CurseForge：JEI / Sodium…' : '双语搜索：钠 / Sodium…'} value={q} onChange={e => setQ(e.target.value)} />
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
      {source === 'curseforge' && !desktop && (
        <div className="card"><Empty icon="globe" title="CurseForge 只在桌面版可用" hint="浏览器演示不能代你保管 API key，也不能替官方接口计数。" /></div>
      )}
      {source === 'curseforge' && desktop && !key && (
        <div className="card pad">
          <div style={{ fontWeight: 600, marginBottom: 8 }}>填写 CurseForge API key</div>
          <p className="small muted" style={{ marginBottom: 10 }}>到 console.curseforge.com 申请自己的 key。它只保存在本机设置里，下载走官方接口，会计入下载次数。</p>
          <input className="input" type="password" autoComplete="off" spellCheck={false} style={{ width: 'min(420px, 100%)' }}
            placeholder="粘贴 API key" value={app.settings.curseforgeKey}
            onChange={e => app.setSettings({ curseforgeKey: e.target.value })} />
        </div>
      )}
      {source === 'curseforge' && desktop && key && loading && <p className="muted small">正在搜索 CurseForge…</p>}
      {source === 'curseforge' && desktop && key && err && (
        <div className="card"><Empty icon="alert" title="CurseForge 搜索失败" hint={err} /></div>
      )}
      {!(source === 'curseforge' && (!desktop || !key)) && !err && list.length === 0 && !loading ? (
        <div className="card">
          <Empty icon="search" title={q ? `没有找到与「${q}」相关的资源` : '没有符合条件的资源'} hint="换个关键词，或关掉「仅当前实例」再搜"
            action={<button className="btn soft sm" onClick={() => { setQ(''); setCat('all'); setFitInstance(false) }}>清除筛选</button>} />
        </div>
      ) : !(source === 'curseforge' && (!desktop || !key || err)) && (
        <div className="res-list">
          {list.map(r => {
            const installed = app.installedIds.includes(r.id)
            return (
              <div key={r.id} className="card res-item">
                <ResourceIcon slug={r.source === 'curseforge' ? undefined : r.slug} iconUrl={r.iconUrl} tone={r.tone} category={r.category} />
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
                    <span className="chip success"><Icon name="check" size={12} />已加入队列</span>
                  ) : (
                    <button className="btn soft sm" onClick={() => app.openModal({ type: 'install', res: r })}>
                      <Icon name="download" size={13} />安装
                    </button>
                  )}
                  {r.source !== 'curseforge' && (
                    <button className="btn quiet sm" onClick={() => app.toast('已打开 Modrinth 页面（演示）')}><Icon name="external" size={13} />详情</button>
                  )}
                </div>
              </div>
            )
          })}
        </div>
      )}
      <p className="muted small" style={{ marginTop: 14 }}>
        Modrinth 这一栏仍是内置目录。CurseForge 走官方 API：搜索、选文件、再经 download-url 下载。整合包导入还没接上。
      </p>
    </div>
  )
}
