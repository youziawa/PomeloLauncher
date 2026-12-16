/* 资源中心：Modrinth / CurseForge 多维筛选搜索 + 直接安装模组/资源包/光影/整合包 */
import React, { useEffect, useMemo, useRef, useState } from 'react'
import { useApp } from '../store/AppStore'
import { Icon, Empty, ResourceIcon, Select, Modal } from '../components/Primitives'
import { ResCategory, ResourceItem } from '../types'
import {
  listVersions, searchCurseforge, searchModrinth,
  listZuluPackages, openZuluDir, uninstallZuluJava, ZuluPackageInfo,
} from '../api/desktop'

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

const RES_CACHE_TTL_MS = 3 * 60 * 1000
const META_CACHE_TTL_MS = 10 * 60 * 1000
let cachedReleaseVers: { ts: number; data: string[] } | null = null
const searchCache = new Map<string, { ts: number; data: ResourceItem[] }>()
const zuluCache = new Map<'jdk' | 'jre', { ts: number; data: ZuluPackageInfo[] }>()

function putSearchCache(key: string, data: ResourceItem[]) {
  if (searchCache.size >= 40) {
    const oldest = searchCache.keys().next().value
    if (oldest !== undefined) searchCache.delete(oldest)
  }
  searchCache.set(key, { ts: Date.now(), data })
}

function formatCount(n: number) {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`
  return String(n)
}

export default function Resources() {
  const app = useApp()
  const t = app.t

  const [q, setQ] = useState('')
  const [cat, setCat] = useState<'all' | ResCategory | 'java'>('all')
  const [source, setSource] = useState<'modrinth' | 'curseforge'>('modrinth')
  const [zuluPkgType, setZuluPkgType] = useState<'jdk' | 'jre'>('jdk')
  const [zuluList, setZuluList] = useState<ZuluPackageInfo[]>([])
  const [zuluLoading, setZuluLoading] = useState(false)
  const [zuluErr, setZuluErr] = useState('')
  const [zuluReload, setZuluReload] = useState(0)
  const [confirmUninstall, setConfirmUninstall] = useState<ZuluPackageInfo | null>(null)
  const [gameVersion, setGameVersion] = useState('')
  const [loader, setLoader] = useState('')
  const [tag, setTag] = useState('')
  const [sort, setSort] = useState<'relevance' | 'downloads' | 'popularity' | 'updated'>('relevance')
  const [releaseVers, setReleaseVers] = useState<string[]>(() => cachedReleaseVers?.data ?? FALLBACK_VERSIONS)
  const [hits, setHits] = useState<ResourceItem[]>([])
  const [loading, setLoading] = useState(false)
  const [err, setErr] = useState('')
  const reqSeqRef = useRef(0)
  const current = app.instances.find(i => i.id === app.currentId)
  const key = app.settings.curseforgeKey.trim()

  const CATS: { key: 'all' | ResCategory | 'java'; label: string; icon: string }[] = [
    { key: 'all', label: t('res.catAll'), icon: 'grid' },
    { key: 'mod', label: t('res.catMod'), icon: 'package' },
    { key: 'resourcepack', label: t('res.catRp'), icon: 'image' },
    { key: 'shader', label: t('res.catShader'), icon: 'sun' },
    { key: 'modpack', label: t('res.catModpack'), icon: 'layers' },
    ...(source === 'curseforge' ? [{ key: 'world' as const, label: t('res.catWorld'), icon: 'globe' }] : []),
    { key: 'java', label: t('res.catJava'), icon: 'cpu' },
  ]

  useEffect(() => {
    if (app.pendingResCat === 'java') {
      app.consumePendingResCat()
      setCat('java')
    }
  }, [app.pendingResCat])

  useEffect(() => {
    if (cachedReleaseVers && Date.now() - cachedReleaseVers.ts < META_CACHE_TTL_MS) {
      setReleaseVers(cachedReleaseVers.data)
      return
    }
    let on = true
    listVersions(0, 'release')
      .then(list => {
        if (!on || list.length === 0) return
        const ids = list.map(v => v.id).slice(0, 40)
        cachedReleaseVers = { ts: Date.now(), data: ids }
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
  const availableTags = cat === 'java' ? [] : (TAG_SLUGS_BY_CAT[cat] ?? [])

  useEffect(() => {
    if (cat !== 'java') return
    if (zuluReload === 0) {
      const hit = zuluCache.get(zuluPkgType)
      if (hit && Date.now() - hit.ts < META_CACHE_TTL_MS) {
        setZuluList(hit.data)
        setZuluLoading(false)
        setZuluErr('')
        return
      }
    }
    let on = true
    setZuluLoading(true)
    setZuluErr('')
    listZuluPackages(zuluPkgType)
      .then(list => {
        if (!on) return
        zuluCache.set(zuluPkgType, { ts: Date.now(), data: list })
        setZuluList(list)
        setZuluLoading(false)
      })
      .catch(e => { if (on) { setZuluErr(String(e)); setZuluLoading(false) } })
    return () => { on = false }
  }, [cat, zuluPkgType, zuluReload])

  useEffect(() => {
    if (tag && !availableTags.includes(tag)) {
      setTag('')
    }
  }, [cat, tag, availableTags])

  useEffect(() => {
    if (cat === 'java') return
    const cacheKey = `${source}|${cat}|${q.trim()}|${gameVersion}|${supportsLoader ? loader : ''}|${tag}|${sort}`
    const cached = searchCache.get(cacheKey)
    if (cached && Date.now() - cached.ts < RES_CACHE_TTL_MS) {
      reqSeqRef.current += 1
      setHits(cached.data)
      setLoading(false)
      setErr('')
      return
    }
    let on = true
    const seq = ++reqSeqRef.current
    const timer = window.setTimeout(() => {
      setLoading(true)
      setErr('')
      const done = (list: ResourceItem[]) => {
        if (!on || reqSeqRef.current !== seq) return
        putSearchCache(cacheKey, list)
        setHits(list)
        setLoading(false)
      }
      const fail = (e: unknown) => {
        if (on && reqSeqRef.current === seq) {
          setErr(String(e))
          setHits([])
          setLoading(false)
        }
      }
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

  const mcHintFor = (major: number) => {
    if (major === 21) return t('zulu.mcHint21')
    if (major === 17) return t('zulu.mcHint17')
    if (major === 8) return t('zulu.mcHint8')
    if (major === 25) return t('zulu.mcHint25')
    return t('zulu.mcHint11')
  }

  return (
    <div>
      <div className="page-head">
        <h1>{t('res.title')}</h1>
        {cat !== 'java' ? (
          <>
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
          </>
        ) : (
          <>
            <button type="button" className={`chip ${zuluPkgType === 'jdk' ? 'primary' : 'outline'}`} onClick={() => setZuluPkgType('jdk')}>JDK</button>
            <button type="button" className={`chip ${zuluPkgType === 'jre' ? 'primary' : 'outline'}`} onClick={() => setZuluPkgType('jre')}>JRE</button>
            <span className="spacer" />
            <button type="button" className="btn quiet sm" disabled={zuluLoading} onClick={() => { zuluCache.delete(zuluPkgType); setZuluReload(n => n + 1) }}>
              <Icon name="refresh" size={13} />{t('zulu.refresh')}
            </button>
          </>
        )}
      </div>
      <div className="tabs" style={{ marginBottom: 10 }}>
        {CATS.map(c => (
          <button key={c.key} className={`tab ${cat === c.key ? 'active' : ''}`} onClick={() => setCat(c.key)}>
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}><Icon name={c.icon} size={14} />{c.label}</span>
          </button>
        ))}
      </div>
      {cat === 'java' ? (
        <>
          {zuluLoading && <p className="muted small">{t('zulu.loading')}</p>}
          {zuluErr && (
            <div className="card">
              <Empty
                icon="alert"
                title={t('zulu.loadFail')}
                hint={zuluErr}
                action={<button className="btn soft sm" onClick={() => setZuluReload(n => n + 1)}>{t('zulu.retry')}</button>}
              />
            </div>
          )}
          {!zuluErr && zuluList.length > 0 && (
            <div className="zulu-grid">
              {zuluList.map(pkg => {
                const taskId = `zulu-${pkg.major}-${pkg.package_type}`
                const task = app.downloads.find(d => d.id === taskId)
                const busy = task?.status === 'downloading' || task?.status === 'paused'
                const isGlobal = !!pkg.managed_path && app.settings.javaPath === pkg.managed_path
                return (
                  <div key={pkg.package_uuid} className="card zulu-card">
                    <div className="zulu-head">
                      <div className="zulu-major num">{pkg.major}</div>
                      <div style={{ minWidth: 0, flex: 1 }}>
                        <div className="zulu-title">Azul Zulu {pkg.major} ({pkg.package_type.toUpperCase()})</div>
                        <div className="muted small">{mcHintFor(pkg.major)}</div>
                      </div>
                    </div>
                    <div className="zulu-meta">
                      <span className="chip outline num">Java {pkg.java_version}</span>
                      <span className="chip outline num">Zulu {pkg.zulu_version}</span>
                      {pkg.installed_managed && <span className="chip primary">{t('zulu.installedManaged')}</span>}
                      {!pkg.installed_managed && pkg.system_installed && (
                        <span className="chip info">{t('zulu.installedSys', { ver: pkg.system_version ?? pkg.major })}</span>
                      )}
                    </div>
                    {busy && task && (
                      <div className="zulu-progress">
                        <div className="progress"><i style={{ width: `${Math.max(4, task.progress)}%` }} /></div>
                        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: '0.78rem' }}>
                          <span className="muted truncate" style={{ maxWidth: '62%' }}>{task.name}</span>
                          <span className="muted num">
                            {task.status === 'paused' ? t('dl.paused') : `${task.speedMBs.toFixed(1)} MB/s`}
                          </span>
                        </div>
                      </div>
                    )}
                    <div className="zulu-ops">
                      {busy && task ? (
                        <>
                          {task.status === 'downloading' ? (
                            <button className="btn quiet sm" onClick={() => app.pauseDownload(task.id)}>
                              <Icon name="pause" size={13} />{t('dl.pause')}
                            </button>
                          ) : (
                            <button className="btn soft sm" onClick={() => app.resumeDownload(task.id)}>
                              <Icon name="play" size={13} />{t('dl.resume')}
                            </button>
                          )}
                          <button className="btn ghost sm" onClick={() => app.cancelDownload(task.id)}>
                            <Icon name="x" size={13} />{t('common.cancel')}
                          </button>
                        </>
                      ) : (
                        <>
                          <button
                            className={pkg.installed_managed ? 'btn quiet sm' : 'btn primary sm'}
                            onClick={() => app.installZulu(pkg, () => setZuluReload(n => n + 1))}
                          >
                            <Icon name="download" size={13} />
                            {pkg.installed_managed ? t('zulu.reinstall') : t('zulu.install')}
                          </button>
                          {pkg.installed_managed && pkg.managed_path && (
                            <>
                              <button
                                className={isGlobal ? 'btn soft sm' : 'btn quiet sm'}
                                disabled={isGlobal}
                                onClick={() => {
                                  app.setSettings({ javaPath: pkg.managed_path! })
                                  app.toast(t('zulu.setGlobalToast', { major: pkg.major }), 'success')
                                }}
                              >
                                <Icon name="check" size={13} />
                                {isGlobal ? t('zulu.isGlobal') : t('zulu.setGlobal')}
                              </button>
                              <button
                                className="iconbtn"
                                title={t('zulu.openDir')}
                                onClick={() => openZuluDir(pkg.major, pkg.package_type).catch(e => app.toast(String(e), 'danger'))}
                              >
                                <Icon name="folder" size={14} />
                              </button>
                              <button
                                className="iconbtn"
                                title={t('zulu.uninstall')}
                                onClick={() => setConfirmUninstall(pkg)}
                              >
                                <Icon name="trash" size={14} />
                              </button>
                            </>
                          )}
                        </>
                      )}
                    </div>
                  </div>
                )
              })}
            </div>
          )}
          <p className="muted small" style={{ marginTop: 14 }}>{t('zulu.footNote')}</p>
        </>
      ) : (
        <>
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
        </>
      )}
      {confirmUninstall && (
        <Modal
          title={t('zulu.uninstallTitle', { major: confirmUninstall.major })}
          onClose={() => setConfirmUninstall(null)}
          footer={<>
            <span className="spacer" />
            <button className="btn ghost" onClick={() => setConfirmUninstall(null)}>{t('common.cancel')}</button>
            <button
              className="btn danger-soft"
              onClick={() => {
                const target = confirmUninstall
                setConfirmUninstall(null)
                uninstallZuluJava(target.major, target.package_type)
                  .then(() => {
                    app.toast(t('zulu.uninstalledToast', { major: target.major }), 'info')
                    setZuluReload(n => n + 1)
                  })
                  .catch(e => app.toast(String(e), 'danger'))
              }}
            >
              {t('zulu.uninstall')}
            </button>
          </>}
        >
          <p className="muted">{t('zulu.uninstallBody', { major: confirmUninstall.major, pkg: confirmUninstall.package_type.toUpperCase() })}</p>
        </Modal>
      )}
    </div>
  )
}
