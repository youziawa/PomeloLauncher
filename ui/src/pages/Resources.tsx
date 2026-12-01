/* 资源中心：Modrinth / CurseForge 多维筛选搜索 + 直接安装模组/资源包/光影/整合包 */
import React, { useEffect, useMemo, useState } from 'react'
import { useApp } from '../store'
import { Icon, Empty, ResourceIcon, Select } from '../ui'
import { ResCategory, ResourceItem } from '../types'
import { listVersions, searchCurseforge, searchModrinth } from '../desktop'

const FALLBACK_VERSIONS = [
  '1.21.4', '1.21.3', '1.21.1', '1.21',
  '1.20.6', '1.20.4', '1.20.1', '1.19.4', '1.19.2',
  '1.18.2', '1.16.5', '1.12.2', '1.8.9', '1.7.10',
]

const TAG_SLUGS_BY_CAT: Record<'all' | ResCategory, string[]> = {
  all: ['optimization', 'technology', 'adventure', 'magic', 'decoration', 'utility'],
  mod: ['optimization', 'technology', 'adventure', 'magic', 'decoration', 'utility', 'worldgen', 'equipment', 'food', 'storage', 'library'],
  resourcepack: ['16x', '32x', '64x', 'realistic', 'simplistic', 'gui', 'tweaks', 'vanilla-like'],
  shader: ['realistic', 'vanilla-like', 'fantasy', 'performance'],
  modpack: ['optimization', 'technology', 'adventure', 'magic', 'quests', 'lightweight', 'kitchen-sink', 'multiplayer'],
  world: [],
}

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
    ...(sourceIsCurseOnly() ? [{ key: 'world' as const, label: t('res.catWorld'), icon: 'globe' }] : []),
  ]

  const [q, setQ] = useState('')
  const [cat, setCat] = useState<'all' | ResCategory>('all')
  const [source, setSource] = useState<'modrinth' | 'curseforge'>('modrinth')
  const [gameVersion, setGameVersion] = useState('')
  const [loader, setLoader] = useState('')
  const [tag, setTag] = useState('')
  const [sort, setSort] = useState<'relevance' | 'downloads' | 'popularity' | 'updated'>('relevance')
  const [releaseVers, setReleaseVers] = useState<string[]>(FALLBACK_VERSIONS)
  const [hits, setHits] = useState<ResourceItem[]>([])
  const [loading, setLoading] = useState(false)
  const [err, setErr] = useState('')
  const current = app.instances.find(i => i.id === app.currentId)
  const key = app.settings.curseforgeKey.trim()

  function sourceIsCurseOnly() {
    return source === 'curseforge'
  }

  useEffect(() => {
    let on = true
    listVersions(0, 'release')
      .then(list => {
        if (!on || list.length === 0) return
        const ids = list.map(v => v.id).slice(0, 40)
        setReleaseVers(ids)
      })
      .catch(() => {})
    return () => { on = false }
  }, [])

  useEffect(() => {
    if (source === 'modrinth' && cat === 'world') {
      setCat('all')
    }
  }, [source, cat])

  const supportsLoader = cat === 'all' || cat === 'mod' || cat === 'modpack'
  const availableTags = TAG_SLUGS_BY_CAT[cat]

  useEffect(() => {
    if (tag && !availableTags.includes(tag)) {
      setTag('')
    }
  }, [cat, tag, availableTags])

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
      const opts = {
        gameVersion: gameVersion || undefined,
        loader: supportsLoader && loader ? loader : undefined,
        tag: tag || undefined,
        sort,
      }
      if (source === 'curseforge') {
        searchCurseforge(key, q.trim(), cat, opts)
          .then(list => done(list.map(p => ({
            id: `cf-${p.id}`,
            name: p.name,
            zhName: p.zh_name || p.name,
            category: (p.category as ResCategory) || 'mod',
            desc: p.summary,
            downloads: formatCount(p.downloads),
            versions: p.game_versions ?? [],
            loaders: p.loaders ?? [],
            tone: '#4A90D9',
            slug: p.slug,
            source: 'curseforge' as const,
            curseId: p.id,
            iconUrl: p.icon_url || undefined,
          }))))
          .catch(fail)
      } else {
        searchModrinth(q.trim(), cat, opts)
          .then(list => done(list.map(p => ({
            id: `mr-${p.slug}`,
            name: p.name,
            zhName: p.zh_name || p.name,
            category: (p.category as ResCategory) || 'mod',
            desc: p.summary,
            downloads: formatCount(p.downloads),
            versions: p.game_versions ?? [],
            loaders: p.loaders ?? [],
            tone: '#7BA23F',
            slug: p.slug,
            source: 'modrinth' as const,
            iconUrl: p.icon_url || undefined,
          }))))
          .catch(fail)
      }
    }, 280)
    return () => { on = false; window.clearTimeout(timer) }
  }, [source, key, q, cat, gameVersion, loader, tag, sort, supportsLoader])

  const versionOptions = useMemo(() => {
    const base = gameVersion && !releaseVers.includes(gameVersion)
      ? [gameVersion, ...releaseVers]
      : releaseVers
    return [
      { value: '', label: t('res.filterVerAll') },
      ...base.map(v => ({ value: v, label: v })),
    ]
  }, [releaseVers, gameVersion, t])

  const currentLoader = current && current.loader !== 'Vanilla' ? current.loader : ''
  const isMatchingCurrent = Boolean(
    cat === 'mod'
    && current
    && gameVersion === current.mcVersion
    && loader === currentLoader,
  )
  const hasActiveFilters = Boolean(q || gameVersion || (supportsLoader && loader) || tag || sort !== 'relevance')

  const resetFilters = () => {
    setQ('')
    setGameVersion('')
    setLoader('')
    setTag('')
    setSort('relevance')
  }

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
      <div className="tabs" style={{ marginBottom: 10 }}>
        {CATS.map(c => (
          <button key={c.key} className={`tab ${cat === c.key ? 'active' : ''}`} onClick={() => setCat(c.key)}>
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}><Icon name={c.icon} size={14} />{c.label}</span>
          </button>
        ))}
      </div>
      <div className="res-filter-bar">
        <Icon name="filter" size={14} />
        <Select
          ariaLabel={t('res.filterVerAll')}
          width={124}
          value={gameVersion}
          onChange={setGameVersion}
          options={versionOptions}
        />
        {supportsLoader && (
          <Select
            ariaLabel={t('res.filterLoaderAll')}
            width={126}
            value={loader}
            onChange={setLoader}
            options={[
              { value: '', label: t('res.filterLoaderAll') },
              { value: 'Fabric', label: 'Fabric' },
              { value: 'Forge', label: 'Forge' },
              { value: 'NeoForge', label: 'NeoForge' },
              { value: 'Quilt', label: 'Quilt' },
            ]}
          />
        )}
        {availableTags.length > 0 && (
          <Select
            ariaLabel={t('res.filterTagAll')}
            width={132}
            value={tag}
            onChange={setTag}
            options={[
              { value: '', label: t('res.filterTagAll') },
              ...availableTags.map(slug => ({ value: slug, label: t(`res.tag.${slug}` as Parameters<typeof t>[0]) })),
            ]}
          />
        )}
        <Select
          ariaLabel={t('res.sortRelevance')}
          width={122}
          value={sort}
          onChange={v => setSort(v as typeof sort)}
          options={[
            { value: 'relevance', label: t('res.sortRelevance') },
            { value: 'downloads', label: t('res.sortDownloads') },
            { value: 'popularity', label: t('res.sortPopular') },
            { value: 'updated', label: t('res.sortUpdated') },
          ]}
        />
        {cat === 'mod' && current && (
          <button
            type="button"
            className={`chip ${isMatchingCurrent ? 'primary' : 'outline'}`}
            onClick={() => {
              if (isMatchingCurrent) {
                setGameVersion('')
                setLoader('')
              } else {
                setGameVersion(current.mcVersion)
                setLoader(currentLoader)
              }
            }}
          >
            {t('res.matchCurrent', {
              ver: current.mcVersion,
              loader: current.loader !== 'Vanilla' ? ` · ${current.loader}` : '',
            })}
          </button>
        )}
        {hasActiveFilters && (
          <button type="button" className="btn ghost sm" style={{ marginLeft: 'auto' }} onClick={resetFilters}>
            <Icon name="x" size={13} />{t('res.resetFilter')}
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
            action={<button className="btn soft sm" onClick={() => { setCat('all'); resetFilters() }}>{t('res.clearFilter')}</button>} />
        </div>
      ) : !err && (
        <div className="res-list">
          {hits.map(r => {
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
                    {r.loaders?.slice(0, 3).map(l => <span key={l} className="chip">{l}</span>)}
                    {r.source === 'curseforge' && <span className="chip outline">CurseForge</span>}
                    {r.deps && <span className="chip accent">{t('res.needsDep')}</span>}
                  </div>
                </div>
                <div className="side">
                  <button className="btn soft sm" onClick={() => app.openModal({ type: 'install', res: r })}>
                    <Icon name={r.category === 'modpack' ? 'layers' : 'download'} size={13} />
                    {r.category === 'modpack' ? t('res.installPack') : t('common.install')}
                  </button>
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
