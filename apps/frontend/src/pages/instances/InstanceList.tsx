/* 实例列表（收藏 / 标签 / 加载器筛选 / 排序） */
import React, { useMemo, useState } from 'react'
import { useApp } from '../../store/AppStore'
import { Icon, InstanceIcon, LoaderChip, Empty, Select, TagDot } from '../../components/Primitives'
import { shouldShowMcVersionBadge } from '../../utils/mcVersion'
import { LoaderType, TagColor, TAG_COLORS, tagColorLabel, formatPlayTime } from '../../types'
import { GameFolderRail } from './GameFolderRail'
import { DeleteVersionButton } from './shared'

type FilterKey = 'all' | 'fav' | TagColor
type LoaderFilter = 'all' | LoaderType
type SortKey = 'default' | 'recent' | 'playtime' | 'name'

export function InstanceList() {
  const app = useApp()
  const t = app.t
  const [q, setQ] = useState('')
  const [filter, setFilter] = useState<FilterKey>('all')
  const [loaderFilter, setLoaderFilter] = useState<LoaderFilter>('all')
  const [sort, setSort] = useState<SortKey>('default')
  const [listGen, setListGen] = useState(0)

  const list = useMemo(() => {
    const lq = q.trim().toLowerCase()
    const filtered = app.instances.filter(i => {
      if (lq && !i.name.toLowerCase().includes(lq) && !i.mcVersion.toLowerCase().includes(lq)) return false
      if (loaderFilter !== 'all' && i.loader !== loaderFilter) return false
      if (filter === 'fav') return i.favorite
      if (filter !== 'all') return i.tag === filter
      return true
    })
    return [...filtered].sort((a, b) => {
      if (sort === 'default') {
        if (a.favorite !== b.favorite) return a.favorite ? -1 : 1
        return (b.lastPlayed || '').localeCompare(a.lastPlayed || '') || a.name.localeCompare(b.name)
      }
      if (sort === 'recent') return (b.lastPlayed || '').localeCompare(a.lastPlayed || '')
      if (sort === 'playtime') return (b.playTimeSecs || 0) - (a.playTimeSecs || 0)
      return a.name.localeCompare(b.name)
    })
  }, [app.instances, q, filter, loaderFilter, sort])

  return (
    <div>
      <div className="page-head">
        <h1>{t('inst.title')}</h1>
        <span className="spacer" />
        <button className="btn ghost" onClick={() => app.importPack()}><Icon name="layers" />{t('inst.importPack')}</button>
        <button className="btn primary" onClick={() => app.openModal({ type: 'new-instance' })}><Icon name="plus" />{t('inst.newInstance')}</button>
      </div>
      <div className="inst-shell">
        <GameFolderRail onSwitched={() => setListGen(n => n + 1)} />
        <div className="inst-main">
          <div key={listGen} className={listGen ? 'swap-next' : ''}>
            <div className="toolbar">
              <span className="search-wrap">
                <Icon name="search" />
                <input className="input" style={{ width: 200 }} placeholder={t('inst.searchPlaceholder')} value={q} onChange={e => setQ(e.target.value)} />
              </span>
              <div className="filter-chips">
                <button type="button" className={`filter-chip ${filter === 'all' ? 'active' : ''}`} onClick={() => setFilter('all')}>{t('common.all')}</button>
                <button type="button" className={`filter-chip ${filter === 'fav' ? 'active' : ''}`} onClick={() => setFilter('fav')}>{t('inst.filterFav')}</button>
                {(Object.keys(TAG_COLORS) as TagColor[]).map(tk => (
                  <button key={tk} type="button" className={`filter-chip ${filter === tk ? 'active' : ''}`}
                    style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}
                    onClick={() => setFilter(filter === tk ? 'all' : tk)}>
                    <span style={{ width: 8, height: 8, borderRadius: '50%', background: TAG_COLORS[tk].hex }} />
                    {tagColorLabel(tk)}
                  </button>
                ))}
              </div>
              <span className="grow" />
              <Select ariaLabel={t('inst.loaderFilterAria')} width={118} value={loaderFilter} onChange={v => setLoaderFilter(v as LoaderFilter)} options={[
                { value: 'all', label: t('inst.allLoaders') },
                { value: 'Vanilla', label: t('common.vanilla') },
                { value: 'Fabric', label: 'Fabric' },
                { value: 'Forge', label: 'Forge' },
                { value: 'NeoForge', label: 'NeoForge' },
                { value: 'Quilt', label: 'Quilt' },
              ]} />
              <Select ariaLabel={t('inst.sortAria')} width={132} value={sort} onChange={v => setSort(v as SortKey)} options={[
                { value: 'default', label: t('inst.sortDefault') },
                { value: 'recent', label: t('inst.sortRecent') },
                { value: 'playtime', label: t('inst.sortPlaytime') },
                { value: 'name', label: t('inst.sortName') },
              ]} />
            </div>
            {app.loadingInstances && app.instances.length === 0 ? (
              <div className="card">
                <Empty icon="folder" title={t('inst.loadingTitle')} hint={t('inst.loadingHint')} />
              </div>
            ) : list.length === 0 ? (
              <div className="card">
                <Empty
                  icon="grid"
                  title={q || filter !== 'all' || loaderFilter !== 'all' ? t('inst.noMatchTitle') : t('home.emptyTitle')}
                  hint={q || filter !== 'all' || loaderFilter !== 'all' ? t('inst.noMatchHint') : t('inst.emptyHint')}
                  action={q || filter !== 'all' || loaderFilter !== 'all'
                    ? <button className="btn soft sm" onClick={() => { setQ(''); setFilter('all'); setLoaderFilter('all') }}>{t('inst.clearFilter')}</button>
                    : <button className="btn primary sm" onClick={() => app.openModal({ type: 'new-instance' })}><Icon name="plus" size={13} />{t('inst.newInstance')}</button>}
                />
              </div>
            ) : (
              <div className="inst-grid">
                {list.map(i => (
                  <div key={i.id} className="card inst-tile" onClick={() => app.openDetail(i.id)} role="button" tabIndex={0}
                    onKeyDown={e => { if (e.key === 'Enter') app.openDetail(i.id) }}>
                    <div className="top">
                      <InstanceIcon kind={i.icon} version={i.mcVersion} size="sm" instanceId={i.id} hasCustomIcon={i.hasCustomIcon} />
                      <div style={{ flex: 1, minWidth: 0 }}>
                        <div style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
                          <TagDot tag={i.tag} />
                          <div className="name">{i.name}</div>
                        </div>
                        {shouldShowMcVersionBadge(i.name, i.mcVersion) && (
                          <div className="muted small num">{i.mcVersion}</div>
                        )}
                      </div>
                      <button type="button" className={`fav-star ${i.favorite ? 'on' : ''}`}
                        title={i.favorite ? t('inst.unfav') : t('inst.fav')}
                        aria-label={i.favorite ? t('inst.unfav') : t('inst.fav')}
                        onClick={e => { e.stopPropagation(); app.updateInstance(i.id, { favorite: !i.favorite }) }}>
                        <Icon name="star" size={16} />
                      </button>
                    </div>
                    <div className="chips">
                      <LoaderChip loader={i.loader} version={i.loaderVersion} />
                      {i.modsCount > 0 && <span className="chip num">{t('inst.modsShort', { count: i.modsCount })}</span>}
                      {i.installed === false && <span className="chip accent">{t('home.pendingInstall')}</span>}
                    </div>
                    <div className="facts">
                      <span>{i.lastPlayed ? t('inst.lastShort', { date: i.lastPlayed }) : t('inst.neverPlayed')}</span>
                      {formatPlayTime(i.playTimeSecs) && <span className="num">{formatPlayTime(i.playTimeSecs)}</span>}
                    </div>
                    <div className="actions">
                      {i.installed === false ? (
                        <button className="btn soft sm" onClick={e => { e.stopPropagation(); app.installGame(i.id) }}><Icon name="download" size={13} />{t('common.install')}</button>
                      ) : (
                        <button
                          className="btn soft sm"
                          disabled={!!app.launchProgress?.active}
                          onClick={e => { e.stopPropagation(); app.startLaunch(i.id) }}
                        >
                          {app.launchProgress?.active && app.launchProgress.instanceId === i.id
                            ? <><span className="spinner" style={{ width: 13, height: 13 }} />{t('launch.startingBtn')}</>
                            : <><Icon name="play" size={13} />{t('common.launch')}</>}
                        </button>
                      )}
                      <button className="btn ghost sm" onClick={e => { e.stopPropagation(); app.openDetail(i.id) }}>{t('common.details')}</button>
                      <DeleteVersionButton inst={i} />
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  )
}
