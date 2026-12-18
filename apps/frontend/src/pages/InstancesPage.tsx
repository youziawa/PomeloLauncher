/* 实例页：多游戏目录 + 筛选排序列表 + 真实目录详情（模组/资源包/光影/存档/服务器/截图/日志/设置） */
import React, { useEffect, useMemo, useRef, useState } from 'react'
import { useApp } from '../store/AppStore'
import { Icon, InstanceIcon, LoaderChip, Toggle, Empty, Select, DropdownMenu, Modal, TagDot, PingChip, MemoryAllocator, invalidateInstanceIcon } from '../components/Primitives'
import { formatInstanceNameError, validateInstanceName } from '../utils/instanceName'
import { shouldShowMcVersionBadge } from '../utils/mcVersion'
import {
  readLog, listInstanceContent, setModEnabled, deleteMod, deleteSave, backupSave,
  addGameServer, removeGameServer, probeGameServer, openInstanceSubdir, deleteInstance,
  listGameFolders, pickGameFolder, addGameFolder, removeGameFolder, selectGameFolder,
  renameGameFolder, openGameFolder, rescanGameFolder, listLoaderVersions, migrateInstance,
  pickInstanceIcon, clearInstanceIcon, createDesktopShortcut,
  detectOfficialFolder, listJava, pickAndAddJava, pickAndInstallMods, checkModUpdates, updateInstanceMod,
  checkModpackUpdate, ModpackUpdateInfo,
  setResourcepacks, setActiveShader, readScreenshot, deleteScreenshot,
  InstanceContent, DesktopModFile, DesktopResourcePack, GameFolderInfo, JavaInfo, LoaderBuild, ModUpdateInfo, VerifyReport,
} from '../api/desktop'
import { Instance, LoaderType, TagColor, IsolationMode, TAG_COLORS, tagColorLabel, formatPlayTime, isolationLabel } from '../types'
import { t as translate } from '../i18n'

export default function Instances() {
  const app = useApp()
  if (app.detailId) return <Detail id={app.detailId} />
  return <List />
}

/* ---------------- 推荐 Java 兼容性辅助 ---------------- */
function recommendedJavaMajor(mcVersion: string): { min: number; max?: number; rec: number } {
  const m = mcVersion.match(/^1\.(\d+)(?:\.(\d+))?/)
  if (!m) return { min: 21, rec: 21 }
  const minor = parseInt(m[1], 10)
  const patch = parseInt(m[2] ?? '0', 10)
  if (minor > 20 || (minor === 20 && patch >= 5)) return { min: 21, rec: 21 }
  if (minor >= 18) return { min: 17, rec: 17 }
  if (minor === 17) return { min: 16, rec: 17 }
  return { min: 8, max: 11, rec: 8 }
}

function javaCompatLabel(major: number, mcVersion: string): string {
  const { min, max, rec } = recommendedJavaMajor(mcVersion)
  if (major < min || (max !== undefined && major > max)) return translate('iset.javaCompatBad')
  if (major === rec) return translate('iset.javaCompatRec')
  return translate('iset.javaCompatOk')
}

/* ---------------- 删除实例确认弹窗 ---------------- */
function DeleteVersionButton({ inst, block }: { inst: Instance; block?: boolean }) {
  const app = useApp()
  const t = app.t
  const [open, setOpen] = useState(false)
  const ask = (e: React.MouseEvent) => {
    e.stopPropagation()
    setOpen(true)
  }
  const confirm = () => {
    setOpen(false)
    app.dropInstance(inst.id)
    deleteInstance(inst.id)
      .then(() => app.reloadInstances())
      .then(() => app.toast(t('inst.deleted', { name: inst.name }), 'success'))
      .catch(e => {
        app.reloadInstances()
        app.toast(String(e), 'danger')
      })
  }
  const eff = app.resolveInstanceDisplay(inst)
  const isoMode = eff.effectiveIsolation
  const hintText = isoMode === 'off'
    ? t('inst.deleteHintOff')
    : isoMode === 'saves'
      ? t('inst.deleteHintSaves')
      : isoMode === 'custom'
        ? t('inst.deleteHintCustom')
        : t('inst.deleteHintFull')
  return (
    <>
      {block
        ? <button type="button" className="btn danger sm" onClick={ask}><Icon name="trash" size={14} />{t('inst.deleteVersion')}</button>
        : <button type="button" className="iconbtn danger" aria-label={`${t('inst.deleteVersion')} ${inst.name}`} onClick={ask}><Icon name="trash" size={14} /></button>}
      {open && (
        <Modal
          className="confirm-dialog"
          title={
            <span className="confirm-title">
              <span className="confirm-badge danger"><Icon name="trash" size={15} /></span>
              <span>{t('inst.deleteTitle')}</span>
            </span>
          }
          onClose={() => setOpen(false)}
          footer={<>
            <button type="button" className="btn ghost" onClick={() => setOpen(false)}>{t('common.cancel')}</button>
            <button type="button" className="btn danger" onClick={confirm}><Icon name="trash" size={14} />{t('inst.deleteVersion')}</button>
          </>}
        >
          <p className="confirm-lead">{t('inst.deleteConfirm', { name: inst.name })}</p>
          <div className="confirm-target">
            <InstanceIcon kind={inst.icon} version={inst.mcVersion} size="sm" instanceId={inst.id} hasCustomIcon={inst.hasCustomIcon} />
            <div className="confirm-target-meta">
              <div className="confirm-target-name">{inst.name}</div>
              <div className="confirm-target-chips">
                {inst.name !== inst.mcVersion && <span className="chip num">{inst.mcVersion}</span>}
                <LoaderChip loader={inst.loader} version={inst.loaderVersion} />
                {inst.modsCount > 0 && <span className="chip num">{t('inst.modsShort', { count: inst.modsCount })}</span>}
              </div>
            </div>
          </div>
          <div className="confirm-warn">
            <Icon name="alert" size={15} />
            <span>{hintText}</span>
          </div>
        </Modal>
      )}
    </>
  )
}

function folderBase(path: string) {
  const parts = path.split(/[\\/]/).filter(Boolean)
  return parts[parts.length - 1] || translate('folder.defaultName')
}

/* ---------------- 左侧游戏文件夹栏 ---------------- */
function GameFolderRail({ onSwitched }: { onSwitched?: () => void }) {
  const app = useApp()
  const t = app.t
  const [folders, setFolders] = useState<GameFolderInfo[]>([])
  const [draft, setDraft] = useState<string | null>(null)
  const [name, setName] = useState('')
  const [editingId, setEditingId] = useState<string | null>(null)
  const [editName, setEditName] = useState('')
  const [switching, setSwitching] = useState<string | null>(null)
  const [rescanning, setRescanning] = useState(false)
  const load = () => { listGameFolders().then(setFolders).catch(e => app.toast(String(e), 'danger')) }
  useEffect(() => { load() }, [])
  useEffect(() => {
    if (app.loadingInstances) return
    setFolders(prev => prev.map(f => f.active ? { ...f, instance_count: app.instances.length } : f))
  }, [app.instances.length, app.loadingInstances])
  const useFolder = (id: string) => {
    if (folders.some(f => f.id === id && f.active) || switching) return
    setSwitching(id)
    setFolders(list => list.map(f => ({ ...f, active: f.id === id })))
    selectGameFolder(id)
      .then(list => { setFolders(list); onSwitched?.(); return app.reloadInstances() })
      .catch(e => { app.toast(String(e), 'danger'); return load() })
      .finally(() => setSwitching(null))
  }
  const linkOfficial = () => {
    detectOfficialFolder()
      .then(path => {
        if (!path) { app.toast(t('folder.officialNotFound'), 'info'); return }
        return addGameFolder(path, t('folder.officialName'))
          .then(async list => {
            setFolders(list)
            onSwitched?.()
            await app.reloadInstances()
            app.toast(t('folder.officialLinked', { path }), 'success')
          })
      })
      .catch(e => app.toast(String(e), 'danger'))
  }
  const rescan = () => {
    setRescanning(true)
    rescanGameFolder()
      .then(async added => {
        await app.reloadInstances()
        load()
        app.toast(added > 0 ? t('folder.rescanFound', { count: added }) : t('folder.rescanNone'), added > 0 ? 'success' : 'info')
      })
      .catch(e => app.toast(String(e), 'danger'))
      .finally(() => setRescanning(false))
  }
  const submitRename = (id: string) => {
    const trimmed = editName.trim()
    setEditingId(null)
    if (!trimmed) return
    renameGameFolder(id, trimmed)
      .then(setFolders)
      .catch(e => app.toast(String(e), 'danger'))
  }
  return (
    <aside className="game-folders" aria-label={t('folder.aria')}>
      {folders.map(f => (
        <div key={f.id} className={`gf-item${f.active ? ' active' : ''}`}>
          {editingId === f.id ? (
            <form style={{ display: 'flex', gap: 4, flex: 1, padding: '4px 6px' }} onSubmit={e => { e.preventDefault(); submitRename(f.id) }}>
              <input className="input" style={{ height: 28, fontSize: '0.8rem' }} value={editName} autoFocus
                onChange={e => setEditName(e.target.value)} onBlur={() => submitRename(f.id)} />
            </form>
          ) : (
            <>
              <button type="button" className="gf-main" onClick={() => useFolder(f.id)} aria-current={f.active ? 'true' : undefined}>
                <Icon name="folder" size={16} />
                <span className="gf-text">
                  <span className="gf-name" style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis' }}>{f.name}</span>
                    <span className="chip outline num" style={{ fontSize: '0.68rem', padding: '0 5px', height: 17 }}>{f.instance_count}</span>
                  </span>
                  <span className="gf-path" title={f.path}>{f.path}</span>
                </span>
              </button>
              <button type="button" className="iconbtn" title={t('folder.openTip')} aria-label={`${t('common.open')} ${f.name}`}
                onClick={e => { e.stopPropagation(); openGameFolder(f.id).catch(err => app.toast(String(err), 'danger')) }}>
                <Icon name="external" size={12} />
              </button>
              <button type="button" className="iconbtn" title={t('folder.renameTip')} aria-label={`${t('iset.rename')} ${f.name}`}
                onClick={e => { e.stopPropagation(); setEditingId(f.id); setEditName(f.name) }}>
                <Icon name="edit" size={12} />
              </button>
              {!f.builtin && (
                <button type="button" className="iconbtn" title={t('folder.removeTip')} aria-label={`${t('dl.remove')} ${f.name}`}
                  onClick={e => { e.stopPropagation(); removeGameFolder(f.id).then(async list => { setFolders(list); await app.reloadInstances() }).catch(err => app.toast(String(err), 'danger')) }}>
                  <Icon name="x" size={13} />
                </button>
              )}
            </>
          )}
        </div>
      ))}
      {draft && (
        <form className="gf-draft" onSubmit={e => {
          e.preventDefault()
          addGameFolder(draft, name.trim() || folderBase(draft))
            .then(async list => { setFolders(list); setDraft(null); onSwitched?.(); await app.reloadInstances(); app.toast(t('folder.added'), 'success') })
            .catch(err => app.toast(String(err), 'danger'))
        }}>
          <input className="input" value={name} onChange={e => setName(e.target.value)} aria-label={t('folder.nameAria')} autoFocus />
          <span className="gf-path" title={draft}>{draft}</span>
          <div className="gf-draft-ops">
            <button type="button" className="btn ghost sm" onClick={() => setDraft(null)}>{t('common.cancel')}</button>
            <button type="submit" className="btn primary sm">{t('common.add')}</button>
          </div>
        </form>
      )}
      <button type="button" className="gf-add" onClick={() => {
        pickGameFolder()
          .then(path => { setDraft(path); setName(folderBase(path)) })
          .catch(e => { if (String(e) !== '已取消') app.toast(String(e), 'danger') })
      }}>
        <Icon name="plus" size={14} />{t('folder.addBtn')}
      </button>
      <button type="button" className="gf-add" onClick={linkOfficial} title={t('folder.linkOfficialTip')}>
        <Icon name="globe" size={14} />{t('folder.linkOfficial')}
      </button>
      <button type="button" className="gf-add" onClick={rescan} disabled={rescanning} title={t('folder.rescanTip')}>
        <Icon name="refresh" size={14} />{rescanning ? t('folder.rescanning') : t('folder.rescanBtn')}
      </button>
    </aside>
  )
}

/* ---------------- 实例列表（收藏 / 标签 / 加载器筛选 / 排序） ---------------- */
type FilterKey = 'all' | 'fav' | TagColor
type LoaderFilter = 'all' | LoaderType
type SortKey = 'default' | 'recent' | 'playtime' | 'name'

function List() {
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

/* ---------------- 实例详情页（8 个真文件系统 Tab） ---------------- */
type TabId = 'mods' | 'resourcepacks' | 'shaders' | 'saves' | 'servers' | 'screenshots' | 'logs' | 'settings'

function Detail({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const inst = app.instances.find(i => i.id === id)
  const [tab, setTab] = useState<TabId>('mods')
  if (!inst) return <Empty title={t('detail.notFound')} action={<button className="btn soft" onClick={() => app.openDetail(null)}>{t('detail.backList')}</button>} />

  const openSub = (sub: string) => {
    openInstanceSubdir(id, sub).catch(e => app.toast(String(e), 'danger'))
  }

  const TABS: { id: TabId; label: string }[] = [
    { id: 'mods', label: t('tab.mods') },
    { id: 'resourcepacks', label: t('tab.resourcepacks') },
    { id: 'shaders', label: t('tab.shaders') },
    { id: 'saves', label: t('tab.saves') },
    { id: 'servers', label: t('tab.servers') },
    { id: 'screenshots', label: t('tab.screenshots') },
    { id: 'logs', label: t('tab.logs') },
    { id: 'settings', label: t('tab.settings') },
  ]

  const eff = app.resolveInstanceDisplay(inst)

  return (
    <div>
      <div className="detail-head">
        <button className="iconbtn" onClick={() => app.openDetail(null)} aria-label={t('detail.backAria')}><Icon name="chevron-left" /></button>
        <InstanceIcon kind={inst.icon} version={inst.mcVersion} size="sm" instanceId={inst.id} hasCustomIcon={inst.hasCustomIcon} />
        <div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <TagDot tag={inst.tag} />
            <div className="name">{inst.name}</div>
            {inst.favorite && <span style={{ color: 'var(--warning)' }}>★</span>}
          </div>
          <div className="chips">
            {shouldShowMcVersionBadge(inst.name, inst.mcVersion) && (
              <span className="chip outline num">{inst.mcVersion}</span>
            )}
            <LoaderChip loader={inst.loader} version={inst.loaderVersion} />
            <span className={`chip ${eff.usesGlobal ? 'primary' : 'outline'}`}>
              {eff.usesGlobal
                ? `${t('home.globalBadge')} · ${isolationLabel(eff.effectiveIsolation)}`
                : isolationLabel(eff.effectiveIsolation)}
            </span>
            <span className="chip">{eff.javaLabel}</span>
            <span className="chip outline num">{t('mem.chipFixed', { val: (eff.memoryMB / 1024).toFixed(1) })}</span>
            {formatPlayTime(inst.playTimeSecs) && <span className="chip outline num">{formatPlayTime(inst.playTimeSecs)}</span>}
          </div>
        </div>
        <span className="spacer" />
        <DropdownMenu
          label={t('detail.openDir')}
          icon="folder"
          ariaLabel={t('detail.openDir')}
          minWidth={184}
          onSelect={openSub}
          items={[
            { key: 'root', label: t('detail.dirRoot'), icon: 'folder' },
            { key: 'mods', label: t('detail.dirMods'), icon: 'package' },
            { key: 'saves', label: t('detail.dirSaves'), icon: 'globe' },
            { key: 'resourcepacks', label: t('detail.dirRes'), icon: 'image' },
            { key: 'shaderpacks', label: t('detail.dirShader'), icon: 'sun' },
            { key: 'config', label: t('detail.dirConfig'), icon: 'settings' },
            { key: 'logs', label: t('detail.dirLogs'), icon: 'terminal' },
            { key: 'screenshots', label: t('detail.dirShots'), icon: 'eye' },
          ]}
        />
        {inst.installed === false && (
          <button className="btn primary" onClick={() => app.installGame(id)}><Icon name="download" />{t('home.installFiles')}</button>
        )}
        <button
          className="btn primary"
          disabled={inst.installed === false || !!app.launchProgress?.active}
          onClick={() => app.startLaunch(id)}
        >
          {app.launchProgress?.active && app.launchProgress.instanceId === id
            ? <><span className="spinner" style={{ width: 14, height: 14, borderTopColor: '#fff', borderColor: 'rgba(255,255,255,0.35)' }} />{t('launch.startingBtn')}</>
            : <><Icon name="play" />{t('common.launch')}</>}
        </button>
      </div>
      <div className="tabs" role="tablist">
        {TABS.map(tb => (
          <button key={tb.id} role="tab" aria-selected={tab === tb.id} className={`tab ${tab === tb.id ? 'active' : ''}`} onClick={() => setTab(tb.id)}>
            {tb.label}
          </button>
        ))}
      </div>
      <div style={{ paddingTop: 14 }}>
        {tab === 'mods' && <RealMods id={id} inst={inst} onGoSettings={() => setTab('settings')} />}
        {tab === 'resourcepacks' && <RealResourcePacks id={id} />}
        {tab === 'shaders' && <RealShaders id={id} />}
        {tab === 'saves' && <RealSaves id={id} />}
        {tab === 'servers' && <RealServers id={id} />}
        {tab === 'screenshots' && <RealScreenshots id={id} />}
        {tab === 'logs' && <RealLogs id={id} />}
        {tab === 'settings' && <InstSettings id={id} />}
      </div>
    </div>
  )
}

function useContent(id: string) {
  const [data, setData] = useState<InstanceContent | null>(null)
  const [err, setErr] = useState('')
  const reload = () => {
    listInstanceContent(id).then(d => { setData(d); setErr('') }).catch(e => setErr(String(e)))
  }
  useEffect(() => { reload() }, [id])
  useEffect(() => {
    const onChanged = (e: Event) => {
      const detail = (e as CustomEvent<{ id?: string }>).detail
      if (!detail?.id || detail.id === id) reload()
    }
    window.addEventListener('pomelo:instance-content-changed', onChanged)
    return () => window.removeEventListener('pomelo:instance-content-changed', onChanged)
  }, [id])
  return { data, err, reload }
}

/* Tab 1: 模组 */
function RealMods({ id, inst, onGoSettings }: { id: string; inst: Instance; onGoSettings: () => void }) {
  const app = useApp()
  const t = app.t
  const { data, err, reload } = useContent(id)
  const [q, setQ] = useState('')
  const [updates, setUpdates] = useState<Record<string, ModUpdateInfo>>({})
  const [checking, setChecking] = useState(false)
  const [updatingName, setUpdatingName] = useState<string | null>(null)
  const [updatingAll, setUpdatingAll] = useState(false)
  const [confirmMod, setConfirmMod] = useState<DesktopModFile | null>(null)

  const allMods = data?.mods ?? []
  const lq = q.trim().toLowerCase()
  const mods = allMods.filter(m =>
    lq === ''
    || m.name.toLowerCase().includes(lq)
    || (m.display_name?.toLowerCase().includes(lq) ?? false)
    || (m.mod_id?.toLowerCase().includes(lq) ?? false),
  )
  const enabled = allMods.filter(m => m.enabled).length

  const toggle = (m: DesktopModFile) => {
    setModEnabled(id, m.name, !m.enabled).then(reload).catch(e => app.toast(String(e), 'danger'))
  }
  const setAll = (enable: boolean) => {
    const todo = allMods.filter(m => m.enabled !== enable)
    if (todo.length === 0) return
    Promise.all(todo.map(m => setModEnabled(id, m.name, enable)))
      .then(() => { app.toast(enable ? t('mods.enabledToast', { count: todo.length }) : t('mods.disabledToast', { count: todo.length }), 'success'); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }
  const importLocal = () => {
    pickAndInstallMods(id)
      .then(n => { if (n > 0) { app.toast(t('mods.importedToast', { count: n }), 'success'); reload() } })
      .catch(e => { if (String(e) !== '已取消') app.toast(String(e), 'danger') })
  }
  const checkUpdates = () => {
    setChecking(true)
    checkModUpdates(id)
      .then(list => {
        const map: Record<string, ModUpdateInfo> = {}
        for (const u of list) map[u.name] = u
        setUpdates(map)
        app.toast(list.length > 0 ? t('mods.updatesFound', { count: list.length }) : t('mods.upToDate'), list.length > 0 ? 'info' : 'success')
      })
      .catch(e => app.toast(t('mods.checkFailed', { err: String(e) }), 'danger'))
      .finally(() => setChecking(false))
  }
  const applyUpdate = (m: DesktopModFile, u: ModUpdateInfo) => {
    setUpdatingName(m.name)
    updateInstanceMod(id, m.name, u.latest_version_id, {
      source: u.source,
      curseModId: u.curse_mod_id,
      curseFileId: u.curse_file_id,
    })
      .then(fn => {
        app.toast(t('mods.updatedToast', { name: fn }), 'success')
        setUpdates(prev => { const n = { ...prev }; delete n[m.name]; return n })
        reload()
      })
      .catch(e => app.toast(t('mods.updateFailed', { err: String(e) }), 'danger'))
      .finally(() => setUpdatingName(null))
  }
  const updateList = Object.values(updates)
  const applyAllUpdates = async () => {
    if (updatingAll || updateList.length === 0) return
    setUpdatingAll(true)
    let ok = 0
    let fail = 0
    for (const u of updateList) {
      setUpdatingName(u.name)
      try {
        await updateInstanceMod(id, u.name, u.latest_version_id, {
          source: u.source,
          curseModId: u.curse_mod_id,
          curseFileId: u.curse_file_id,
        })
        ok++
        setUpdates(prev => { const n = { ...prev }; delete n[u.name]; return n })
      } catch {
        fail++
      }
    }
    setUpdatingName(null)
    setUpdatingAll(false)
    reload()
    if (fail === 0) {
      app.toast(t('mods.updatedAllToast', { count: ok }), 'success')
    } else {
      app.toast(t('mods.updatedPartialToast', { ok, fail }), 'warning')
    }
  }
  const confirmDelete = () => {
    if (!confirmMod) return
    const target = confirmMod
    setConfirmMod(null)
    deleteMod(id, target.name)
      .then(() => { app.toast(t('mods.deletedToast', { name: target.name }), 'success'); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }

  return (
    <div data-drop-category="mods" data-drop-instance={id}>
      <div className="toolbar">
        <span className="muted small num">{t('mods.enabledCount', { enabled, total: allMods.length })}</span>
        <span className="search-wrap">
          <Icon name="search" />
          <input className="input" style={{ width: 190 }} placeholder={t('mods.searchPlaceholder')} value={q} onChange={e => setQ(e.target.value)} />
        </span>
        <span className="grow" />
        <button className="btn ghost sm" onClick={() => setAll(true)} disabled={allMods.length === 0}>{t('mods.enableAll')}</button>
        <button className="btn ghost sm" onClick={() => setAll(false)} disabled={allMods.length === 0}>{t('mods.disableAll')}</button>
        <button className="btn soft sm" onClick={importLocal}><Icon name="plus" size={13} />{t('mods.importJar')}</button>
        {updateList.length > 0 && (
          <button className="btn primary sm" onClick={applyAllUpdates} disabled={updatingAll || updatingName !== null}>
            <Icon name="download" size={13} />{updatingAll ? t('mods.updating') : t('mods.updateAllBtn', { count: updateList.length })}
          </button>
        )}
        <button className="btn ghost sm" onClick={checkUpdates} disabled={checking || updatingAll || allMods.length === 0}>
          <Icon name="refresh" size={13} />{checking ? t('mods.checking') : t('mods.checkUpdates')}
        </button>
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />{t('common.refresh')}</button>
      </div>
      {inst.loader === 'Vanilla' && allMods.length > 0 && (
        <div className="card pad" style={{ background: 'var(--warning-soft)', borderColor: 'transparent', marginBottom: 12, display: 'flex', alignItems: 'center', gap: 12 }}>
          <Icon name="alert" size={18} />
          <div className="grow small">
            <b>{t('mods.vanillaWarnTitle')}</b> — {t('mods.vanillaWarnBody')}
          </div>
          <button className="btn primary sm" onClick={onGoSettings}>{t('mods.goInstallLoader')}</button>
        </div>
      )}
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {mods.length === 0 ? (
            <Empty icon="package" title={q ? t('mods.noMatch') : t('mods.empty')} hint={t('mods.emptyHint')} />
          ) : mods.map(m => {
            const u = updates[m.name]
            const instLoader = inst.loader.toLowerCase()
            const modLoaders = m.loaders ?? []
            const mismatch = inst.loader !== 'Vanilla' && modLoaders.length > 0 && !modLoaders.includes(instLoader)
            return (
              <div key={m.name} className={`row ${m.enabled ? '' : 'mod-off'}`}>
                <Toggle checked={m.enabled} onChange={() => toggle(m)} label={m.name} />
                <div className="grow" style={{ minWidth: 0 }}>
                  <div className="mod-name">
                    <span className="title">{m.display_name || m.name.replace(/\.jar$/, '')}</span>
                    {m.version && <span className="chip outline num">{m.version}</span>}
                    {modLoaders.map(l => (
                      <span key={l} className="chip">{l}</span>
                    ))}
                    {mismatch && <span className="chip accent">{t('mods.mismatch')}</span>}
                    {u && (
                      <span className="chip accent">
                        {u.source === 'curseforge' ? 'CF · ' : 'MR · '}
                        {t('mods.updatable', { ver: u.latest_version_number })}
                      </span>
                    )}
                  </div>
                  <div className="mod-meta">
                    <span className="num">{(m.bytes / 1024 / 1024).toFixed(2)} MB</span>
                    {m.mod_id && <span className="mono">{m.mod_id}</span>}
                    <span className="muted" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {m.description || m.name}
                    </span>
                  </div>
                </div>
                {u && (
                  <button className="btn soft sm" disabled={updatingAll || updatingName === m.name} onClick={() => applyUpdate(m, u)}>
                    <Icon name="download" size={13} />{updatingName === m.name ? t('mods.updating') : t('mods.updateBtn')}
                  </button>
                )}
                <button className="iconbtn danger" onClick={() => setConfirmMod(m)} aria-label={`${t('common.delete')} ${m.name}`}><Icon name="trash" /></button>
              </div>
            )
          })}
        </div>
      )}
      {confirmMod && (
        <Modal title={t('mods.deleteTitle')} onClose={() => setConfirmMod(null)}
          footer={<>
            <button type="button" className="btn ghost" onClick={() => setConfirmMod(null)}>{t('common.cancel')}</button>
            <button type="button" className="btn danger" onClick={confirmDelete}>{t('common.delete')}</button>
          </>}>
          <p style={{ marginTop: 0 }}>{t('mods.deleteConfirm', { name: confirmMod.display_name || confirmMod.name })}</p>
          <p className="muted small mono">{confirmMod.name}</p>
        </Modal>
      )}
    </div>
  )
}

/* Tab 2: 资源包 */
function RealResourcePacks({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const { data, err, reload } = useContent(id)
  const packs = data?.resourcepacks ?? []

  const applyEnabledList = (nextEnabled: string[]) => {
    setResourcepacks(id, nextEnabled)
      .then(() => reload())
      .catch(e => app.toast(String(e), 'danger'))
  }
  const toggle = (p: DesktopResourcePack) => {
    const enabled = packs.filter(x => x.enabled).map(x => x.name)
    const next = p.enabled ? enabled.filter(n => n !== p.name) : [...enabled, p.name]
    applyEnabledList(next)
  }
  const move = (idx: number, dir: -1 | 1) => {
    const enabled = packs.filter(x => x.enabled).map(x => x.name)
    const name = packs[idx].name
    const pos = enabled.indexOf(name)
    if (pos < 0) return
    const target = pos + dir
    if (target < 0 || target >= enabled.length) return
    const next = [...enabled]
    const [item] = next.splice(pos, 1)
    next.splice(target, 0, item)
    applyEnabledList(next)
  }

  return (
    <div data-drop-category="resourcepacks" data-drop-instance={id}>
      <div className="toolbar">
        <span className="muted small num">{t('rp.countHint', { enabled: packs.filter(p => p.enabled).length, total: packs.length })}</span>
        <span className="grow" />
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />{t('common.refresh')}</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {packs.length === 0 ? <Empty icon="image" title={t('rp.empty')} hint={t('rp.emptyHint')} /> : packs.map((p, idx) => (
            <div key={p.name} className={`row ${p.enabled ? '' : 'mod-off'}`}>
              <Toggle checked={p.enabled} onChange={() => toggle(p)} label={p.name} />
              <div className="grow">
                <div className="mod-name"><span className="title">{p.name}</span>{p.enabled && <span className="chip success">{t('rp.loaded')}</span>}</div>
              </div>
              {p.enabled && (
                <>
                  <button className="iconbtn" onClick={() => move(idx, -1)} title={t('rp.moveUp')}><Icon name="arrow-up" size={14} /></button>
                  <button className="iconbtn" onClick={() => move(idx, 1)} title={t('rp.moveDown')}><Icon name="arrow-down" size={14} /></button>
                </>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  )
}

/* Tab 3: 光影 */
function RealShaders({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const { data, err, reload } = useContent(id)
  const shaders = data?.shaders ?? []
  const choose = (name?: string) => {
    setActiveShader(id, name)
      .then(() => { app.toast(name ? t('shader.enabledToast', { name }) : t('shader.disabledToast'), 'success'); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }
  return (
    <div data-drop-category="shaderpacks" data-drop-instance={id}>
      <div className="toolbar">
        <span className="muted small num">{t('shader.countHint', { count: shaders.length })}</span>
        <span className="grow" />
        {shaders.some(s => s.enabled) && (
          <button className="btn ghost sm" onClick={() => choose(undefined)}>{t('shader.turnOff')}</button>
        )}
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />{t('common.refresh')}</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {shaders.length === 0 ? <Empty icon="sun" title={t('shader.empty')} hint={t('shader.emptyHint')} /> : shaders.map(sh => (
            <div key={sh.name} className="row">
              <div className="grow">
                <div className="mod-name">
                  <span className="title">{sh.name}</span>
                  {sh.enabled && <span className="chip success">{t('shader.active')}</span>}
                </div>
              </div>
              <button className={`btn sm ${sh.enabled ? 'ghost' : 'soft'}`} onClick={() => choose(sh.enabled ? undefined : sh.name)}>
                {sh.enabled ? t('shader.disable') : t('shader.use')}
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  )
}

/* Tab 4: 存档 */
function RealSaves({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const { data, err, reload } = useContent(id)
  const [confirmSave, setConfirmSave] = useState<{ folder: string; name: string } | null>(null)
  const saves = data?.saves ?? []
  const confirmDelete = () => {
    if (!confirmSave) return
    const target = confirmSave
    setConfirmSave(null)
    deleteSave(id, target.folder)
      .then(() => { app.toast(t('saves.deletedToast', { name: target.name }), 'success'); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }
  return (
    <div>
      <div className="toolbar">
        <span className="muted small num">{t('saves.countHint', { count: saves.length })}</span>
        <span className="grow" />
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />{t('common.refresh')}</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {saves.length === 0 ? <Empty icon="globe" title={t('saves.empty')} hint={t('saves.emptyHint')} /> : saves.map(s => (
            <div key={s.folder} className="row">
              <div className="grow">
                <div className="mod-name"><span className="title">{s.name}</span></div>
                <div className="mod-meta">
                  <span>{s.folder}</span>
                  {s.modified_secs > 0 && <span>{t('saves.modifiedAt', { time: new Date(s.modified_secs * 1000).toLocaleString() })}</span>}
                </div>
              </div>
              <button className="iconbtn" title={t('saves.backupTip')} onClick={() => backupSave(id, s.folder).then(path => app.toast(t('saves.backupToast', { path }), 'success')).catch(e => app.toast(String(e), 'danger'))} aria-label={`${t('saves.backupTip')} ${s.name}`}><Icon name="copy" /></button>
              <button className="iconbtn danger" title={t('saves.deleteTip')} onClick={() => setConfirmSave({ folder: s.folder, name: s.name })} aria-label={`${t('saves.deleteTip')} ${s.name}`}><Icon name="trash" /></button>
            </div>
          ))}
        </div>
      )}
      {confirmSave && (
        <Modal title={t('saves.deleteTitle')} onClose={() => setConfirmSave(null)}
          footer={<>
            <button type="button" className="btn ghost" onClick={() => setConfirmSave(null)}>{t('common.cancel')}</button>
            <button type="button" className="btn danger" onClick={confirmDelete}>{t('common.delete')}</button>
          </>}>
          <p style={{ marginTop: 0 }}>{t('saves.deleteConfirm', { name: confirmSave.name })}</p>
        </Modal>
      )}
    </div>
  )
}

/* Tab 5: 服务器 */
function RealServers({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const { data, err, reload } = useContent(id)
  const [name, setName] = useState('')
  const [address, setAddress] = useState('')
  const [pings, setPings] = useState<Record<string, number | 'probing' | 'err'>>({})
  const servers = data?.servers ?? []
  const add = () => {
    addGameServer(id, name.trim() || address.trim(), address.trim())
      .then(() => { setName(''); setAddress(''); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }
  const probe = (ip: string) => {
    setPings(p => ({ ...p, [ip]: 'probing' }))
    probeGameServer(ip)
      .then(ms => setPings(p => ({ ...p, [ip]: ms })))
      .catch(() => setPings(p => ({ ...p, [ip]: 'err' })))
  }
  return (
    <div>
      <div className="toolbar">
        <span className="muted small num">{t('srv.countHint', { count: servers.length })}</span>
        <span className="grow" />
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />{t('common.refresh')}</button>
      </div>
      <div className="card pad" style={{ marginBottom: 12, display: 'flex', gap: 8, flexWrap: 'wrap' }}>
        <input className="input" style={{ width: 160 }} placeholder={t('srv.namePlaceholder')} value={name} onChange={e => setName(e.target.value)} />
        <input className="input" style={{ width: 220 }} placeholder={t('srv.addrPlaceholder')} value={address} onChange={e => setAddress(e.target.value)} />
        <button className="btn soft sm" disabled={!address.trim()} onClick={add}><Icon name="plus" size={13} />{t('common.add')}</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {servers.length === 0 ? <Empty icon="globe" title={t('srv.empty')} hint={t('srv.emptyHint')} /> : servers.map(s => {
            const p = pings[s.ip]
            return (
              <div key={s.ip + s.name} className="row">
                <div className="grow">
                  <div className="mod-name">
                    <span className="title">{s.name}</span>
                    {typeof p === 'number' && <PingChip ping={p} />}
                    {p === 'probing' && <span className="chip outline">{t('srv.probing')}</span>}
                    {p === 'err' && <span className="chip danger">{t('srv.err')}</span>}
                  </div>
                  <div className="mod-meta"><span className="mono">{s.ip}</span></div>
                </div>
                <button className="btn soft sm" onClick={() => app.startLaunch(id, s.ip)} title={t('srv.directTip')}>
                  <Icon name="play" size={13} />{t('srv.directLaunch')}
                </button>
                <button className="btn ghost sm" onClick={() => probe(s.ip)}>{t('srv.ping')}</button>
                <button className="iconbtn danger" onClick={() => removeGameServer(id, s.ip).then(reload).catch(e => app.toast(String(e), 'danger'))} aria-label={`${t('common.delete')} ${s.name}`}><Icon name="trash" /></button>
              </div>
            )
          })}
        </div>
      )}
    </div>
  )
}

/* Tab 6: 截图 */
function RealScreenshots({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const { data, err, reload } = useContent(id)
  const names = data?.screenshots ?? []
  const [thumbs, setThumbs] = useState<Record<string, string>>({})
  const [preview, setPreview] = useState<{ name: string; src: string } | null>(null)
  const [confirmShot, setConfirmShot] = useState<string | null>(null)

  useEffect(() => {
    let active = true
    names.slice(0, 24).forEach(name => {
      if (thumbs[name]) return
      readScreenshot(id, name)
        .then(src => { if (active) setThumbs(prev => ({ ...prev, [name]: src })) })
        .catch(() => {})
    })
    return () => { active = false }
  }, [id, names.join('|')])

  const confirmDelete = () => {
    if (!confirmShot) return
    const name = confirmShot
    setConfirmShot(null)
    deleteScreenshot(id, name)
      .then(() => { app.toast(t('shot.deletedToast', { name }), 'success'); setPreview(null); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }

  return (
    <div>
      <div className="toolbar">
        <span className="muted small num">{t('shot.countHint', { count: names.length })}</span>
        <span className="grow" />
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />{t('common.refresh')}</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : names.length === 0 ? (
        <div className="card"><Empty icon="image" title={t('shot.empty')} hint={t('shot.emptyHint')} /></div>
      ) : (
        <div className="screenshot-grid">
          {names.map(name => (
            <div key={name} className="shot-card">
              <button
                type="button"
                className="shot"
                style={{ border: 0 }}
                onClick={() => {
                  if (thumbs[name]) {
                    setPreview({ name, src: thumbs[name] })
                  } else {
                    readScreenshot(id, name)
                      .then(src => {
                        setThumbs(prev => ({ ...prev, [name]: src }))
                        setPreview({ name, src })
                      })
                      .catch(e => app.toast(String(e), 'danger'))
                  }
                }}
              >
                {thumbs[name]
                  ? <img className="shot-thumb" src={thumbs[name]} alt={name} />
                  : <div className="shot-thumb" style={{ display: 'grid', placeItems: 'center', color: 'var(--muted)', fontSize: '0.78rem' }}>{t('common.loading')}</div>}
              </button>
              <div className="cap-row">
                <span title={name}>{name}</span>
                <button className="iconbtn danger" onClick={() => setConfirmShot(name)} aria-label={`${t('common.delete')} ${name}`}><Icon name="trash" size={13} /></button>
              </div>
            </div>
          ))}
        </div>
      )}
      {preview && (
        <Modal title={preview.name} wide onClose={() => setPreview(null)}
          footer={<>
            <button className="btn danger" onClick={() => setConfirmShot(preview.name)}><Icon name="trash" size={14} />{t('shot.deleteBtn')}</button>
            <button className="btn ghost" onClick={() => setPreview(null)}>{t('common.close')}</button>
          </>}>
          <img className="lightbox-img" src={preview.src} alt={preview.name} />
        </Modal>
      )}
      {confirmShot && (
        <Modal title={t('shot.deleteTitle')} onClose={() => setConfirmShot(null)}
          footer={<>
            <button type="button" className="btn ghost" onClick={() => setConfirmShot(null)}>{t('common.cancel')}</button>
            <button type="button" className="btn danger" onClick={confirmDelete}>{t('common.delete')}</button>
          </>}>
          <p style={{ marginTop: 0 }}>{t('shot.deleteConfirm', { name: confirmShot })}</p>
        </Modal>
      )}
    </div>
  )
}

/* Tab 7: 日志 */
function RealLogs({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const [diskText, setDiskText] = useState('')
  const [err, setErr] = useState('')
  const [q, setQ] = useState('')
  const [level, setLevel] = useState<'ALL' | 'ERROR' | 'WARN' | 'INFO'>('ALL')
  const [autoScroll, setAutoScroll] = useState(true)
  const boxRef = useRef<HTMLDivElement>(null)

  const load = () => {
    readLog(id, 500)
      .then(tx => { setDiskText(tx); setErr('') })
      .catch(e => setErr(String(e)))
  }
  useEffect(() => { load() }, [id])

  const live = app.liveLogs[id] ?? []
  const combinedLines = useMemo(() => {
    const base = diskText ? diskText.split(/\r?\n/) : []
    return live.length > 0 ? [...base, ...live] : base
  }, [diskText, live])

  const shown = useMemo(() => {
    const lq = q.trim().toLowerCase()
    return combinedLines.filter(line => {
      if (lq && !line.toLowerCase().includes(lq)) return false
      if (level === 'ERROR') return line.includes('/ERROR]') || line.includes('/FATAL]') || line.includes('Exception')
      if (level === 'WARN') return line.includes('/WARN]')
      if (level === 'INFO') return line.includes('/INFO]')
      return true
    })
  }, [combinedLines, q, level])

  useEffect(() => {
    if (autoScroll && boxRef.current) {
      boxRef.current.scrollTop = boxRef.current.scrollHeight
    }
  }, [shown.length, autoScroll])

  const lineClass = (line: string) => {
    if (line.includes('/FATAL]')) return 'logline FATAL'
    if (line.includes('/ERROR]') || line.includes('Exception')) return 'logline ERROR'
    if (line.includes('/WARN]')) return 'logline WARN'
    if (line.includes('/INFO]')) return 'logline INFO'
    return 'logline'
  }

  return (
    <div>
      <div className="toolbar">
        <span className="search-wrap">
          <Icon name="search" />
          <input className="input" style={{ width: 180 }} placeholder={t('log.searchPlaceholder')} value={q} onChange={e => setQ(e.target.value)} />
        </span>
        <div className="filter-chips">
          {(['ALL', 'ERROR', 'WARN', 'INFO'] as const).map(lv => (
            <button key={lv} type="button" className={`filter-chip ${level === lv ? 'active' : ''}`} onClick={() => setLevel(lv)}>
              {lv === 'ALL' ? t('common.all') : lv}
            </button>
          ))}
        </div>
        <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontSize: '0.82rem', color: 'var(--muted)' }}>
          <input type="checkbox" checked={autoScroll} onChange={e => setAutoScroll(e.target.checked)} />
          {t('log.autoScroll')}
        </label>
        <span className="grow" />
        <button className="btn ghost sm" onClick={load}><Icon name="refresh" size={13} />{t('common.refresh')}</button>
        <button className="btn ghost sm" onClick={() => { navigator.clipboard?.writeText(shown.join('\n')); app.toast(t('log.copied'), 'success') }}><Icon name="copy" size={13} />{t('log.copy')}</button>
        <button className="btn soft sm" onClick={() => app.exportHelp(id)}><Icon name="download" size={13} />{t('log.exportHelp')}</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="logview" ref={boxRef}>
          {shown.length === 0
            ? <span className="muted">{t('log.empty')}</span>
            : shown.map((line, i) => <div key={i} className={lineClass(line)}>{line}</div>)}
        </div>
      )}
    </div>
  )
}

/* Tab 8: 实例设置与生命周期动作 */
function InstSettings({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const inst = app.instances.find(i => i.id === id)!
  const [nameInput, setNameInput] = useState(inst.name)
  const [jvmArgs, setJvmArgs] = useState(inst.jvmArgs ?? '')
  const [winW, setWinW] = useState(inst.windowWidth ? String(inst.windowWidth) : '')
  const [winH, setWinH] = useState(inst.windowHeight ? String(inst.windowHeight) : '')
  const [autoServer, setAutoServer] = useState(inst.autoServer ?? '')
  const [customDir, setCustomDir] = useState(inst.customGameDir ?? '')
  const [javas, setJavas] = useState<JavaInfo[]>([])
  const [verifyRes, setVerifyRes] = useState<VerifyReport | null>(null)
  const [checking, setChecking] = useState(false)
  const [cloneName, setCloneName] = useState('')
  const [cloneSaves, setCloneSaves] = useState(false)
  const [cloneOpen, setCloneOpen] = useState(false)
  const [nextLoader, setNextLoader] = useState<LoaderType>(inst.loader)
  const [loaderBuilds, setLoaderBuilds] = useState<LoaderBuild[]>([])
  const [nextLoaderVer, setNextLoaderVer] = useState(inst.loaderVersion ?? '')
  const [loadingBuilds, setLoadingBuilds] = useState(false)
  const [withApi, setWithApi] = useState(false)
  const [applyingLoader, setApplyingLoader] = useState(false)
  const [migrateOpen, setMigrateOpen] = useState(false)
  const [folders, setFolders] = useState<GameFolderInfo[]>([])
  const [targetFolderId, setTargetFolderId] = useState('')
  const [moveFiles, setMoveFiles] = useState(false)
  const [migrating, setMigrating] = useState(false)
  const [mpChecking, setMpChecking] = useState(false)
  const [mpUpdate, setMpUpdate] = useState<ModpackUpdateInfo | null>(null)
  const mpReqIdRef = useRef(id)
  mpReqIdRef.current = id
  const mpUpdating = app.downloads.some(
    d => d.id.startsWith(`mp-update-${id}-`) && (d.status === 'downloading' || d.status === 'paused'),
  )

  useEffect(() => {
    setMpUpdate(null)
  }, [inst.id, inst.modpack?.version_id, inst.modpack?.curse_file_id])

  const checkPackUpdate = () => {
    const reqId = id
    setMpChecking(true)
    checkModpackUpdate(reqId)
      .then(res => {
        if (mpReqIdRef.current !== reqId) return
        setMpUpdate(res)
        if (!res.has_update) app.toast(t('mp.upToDate'), 'success')
      })
      .catch(e => {
        if (mpReqIdRef.current === reqId) app.toast(String(e), 'danger')
      })
      .finally(() => {
        if (mpReqIdRef.current === reqId) setMpChecking(false)
      })
  }

  useEffect(() => {
    setNameInput(inst.name)
    setJvmArgs(inst.jvmArgs ?? '')
    setWinW(inst.windowWidth ? String(inst.windowWidth) : '')
    setWinH(inst.windowHeight ? String(inst.windowHeight) : '')
    setAutoServer(inst.autoServer ?? '')
    setCustomDir(inst.customGameDir ?? '')
    setNextLoader(inst.loader)
    setNextLoaderVer(inst.loaderVersion ?? '')
  }, [inst.id, inst.loader, inst.loaderVersion])

  useEffect(() => {
    if (nextLoader === 'Vanilla') {
      setLoaderBuilds([])
      setNextLoaderVer('')
      return
    }
    let alive = true
    setLoadingBuilds(true)
    listLoaderVersions(inst.mcVersion, nextLoader.toLowerCase())
      .then(list => {
        if (!alive) return
        setLoaderBuilds(list)
        if (nextLoader === inst.loader && inst.loaderVersion && list.some(b => b.version === inst.loaderVersion)) {
          setNextLoaderVer(inst.loaderVersion)
        } else {
          setNextLoaderVer((list.find(b => b.stable) ?? list[0])?.version ?? '')
        }
      })
      .catch(() => { if (alive) setLoaderBuilds([]) })
      .finally(() => { if (alive) setLoadingBuilds(false) })
    return () => { alive = false }
  }, [inst.mcVersion, nextLoader])

  useEffect(() => {
    listJava().then(setJavas).catch(() => {})
  }, [])

  const [addingJava, setAddingJava] = useState(false)
  const javaOpts = useMemo(() => {
    const opts = [
      { value: '', label: t('iset.javaAuto') },
      ...javas.map(j => ({
        value: j.path,
        label: `Java ${j.major} (${j.full_version})${javaCompatLabel(j.major, inst.mcVersion)}`,
      })),
    ]
    if (inst.javaPath && !javas.some(j => j.path === inst.javaPath)) {
      opts.push({ value: inst.javaPath, label: `${t('set.javaCustomTag')} · ${inst.javaPath}` })
    }
    return opts
  }, [javas, inst.mcVersion, inst.javaPath, app.locale])

  const doPickInstanceJava = () => {
    if (addingJava) return
    setAddingJava(true)
    pickAndAddJava()
      .then(res => {
        setJavas(res.runtimes)
        app.updateInstance(id, { javaPath: res.added.path })
        app.toast(t('set.javaAddedToast', { ver: `${res.added.major} (${res.added.full_version})` }), 'success')
      })
      .catch(e => {
        if (String(e) !== '已取消') app.toast(t('set.javaAddFail', { err: String(e) }), 'danger')
      })
      .finally(() => setAddingJava(false))
  }

  const renameValidation = useMemo(
    () => (nameInput.trim() === inst.name ? null : validateInstanceName(nameInput, app.instances, { excludeId: id, activeDownloads: app.downloads })),
    [nameInput, inst.name, app.instances, id, app.downloads],
  )
  const renameErrorText = nameInput.trim() !== inst.name ? formatInstanceNameError(renameValidation, t) : null
  const cloneValidation = useMemo(
    () => validateInstanceName(cloneName, app.instances, { activeDownloads: app.downloads }),
    [cloneName, app.instances, app.downloads],
  )
  const cloneErrorText = formatInstanceNameError(cloneValidation, t)

  const saveName = () => {
    const trimmed = nameInput.trim()
    if (!trimmed || trimmed === inst.name || renameValidation) return
    app.renameInstance(id, trimmed)
  }
  const checkFiles = () => {
    setChecking(true)
    app.verifyAndRepair(id)
      .then(res => setVerifyRes(res))
      .catch(() => {})
      .finally(() => setChecking(false))
  }
  const doClone = () => {
    const trimmed = cloneName.trim()
    if (!trimmed || cloneValidation) return
    setCloneOpen(false)
    app.cloneInstance(id, trimmed, cloneSaves)
  }
  const applyLoader = () => {
    if (applyingLoader) return
    setApplyingLoader(true)
    app.changeLoader(id, nextLoader, nextLoader === 'Vanilla' ? undefined : nextLoaderVer || undefined, withApi)
      .catch(() => {})
      .finally(() => setApplyingLoader(false))
  }
  const openMigrate = () => {
    listGameFolders()
      .then(list => {
        const others = list.filter(f => !f.active)
        setFolders(others)
        setTargetFolderId(others[0]?.id ?? '')
        setMoveFiles(false)
        setMigrateOpen(true)
      })
      .catch(e => app.toast(String(e), 'danger'))
  }
  const doMigrate = () => {
    if (!targetFolderId || migrating) return
    setMigrating(true)
    migrateInstance(id, targetFolderId, moveFiles)
      .then(async res => {
        setMigrateOpen(false)
        await app.reloadInstances()
        app.toast(moveFiles ? t('iset.migrateMovedToast', { name: res.name }) : t('iset.migrateCopiedToast', { name: res.name }), 'success')
      })
      .catch(e => app.toast(t('iset.migrateFailed', { err: String(e) }), 'danger'))
      .finally(() => setMigrating(false))
  }
  const pickIcon = () => {
    pickInstanceIcon(id)
      .then(async () => {
        invalidateInstanceIcon(id)
        await app.reloadInstances()
        app.toast(t('iset.iconUpdated'), 'success')
      })
      .catch(e => { if (String(e) !== '已取消') app.toast(String(e), 'danger') })
  }
  const resetIcon = () => {
    clearInstanceIcon(id)
      .then(async () => {
        invalidateInstanceIcon(id)
        await app.reloadInstances()
        app.toast(t('iset.iconReset'), 'info')
      })
      .catch(e => app.toast(String(e), 'danger'))
  }
  const makeShortcut = () => {
    createDesktopShortcut(id)
      .then(path => app.toast(t('iset.shortcutToast', { path }), 'success'))
      .catch(e => app.toast(String(e), 'danger'))
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {inst.modpack && (
        <div className="card pad" style={{ maxWidth: 680 }}>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
            <div>
              <div style={{ fontWeight: 700, display: 'flex', alignItems: 'center', gap: 6 }}>
                <Icon name="layers" size={16} />{t('mp.title')}
              </div>
              <div className="muted small" style={{ marginTop: 2 }}>
                {t('mp.source', {
                  source: inst.modpack.source === 'curseforge' ? 'CurseForge' : 'Modrinth',
                  ver: inst.modpack.version_number || inst.modpack.version_id || (inst.modpack.curse_file_id ? String(inst.modpack.curse_file_id) : '-'),
                })}
              </div>
            </div>
            <button className="btn soft sm" disabled={mpChecking || mpUpdating} onClick={checkPackUpdate}>
              <Icon name="refresh" size={13} />{mpChecking ? t('mp.checking') : t('mp.checkBtn')}
            </button>
          </div>
          {mpUpdate && (
            <div style={{ marginTop: 10, paddingTop: 10, borderTop: '1px solid var(--border)', display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
              {mpUpdate.has_update ? (
                <>
                  <span className="small" style={{ fontWeight: 600, color: 'var(--primary)' }}>
                    {t('mp.found', { ver: mpUpdate.latest_version, date: mpUpdate.published_at || '-' })}
                  </span>
                  <span className="spacer" />
                  <button className="btn primary sm" disabled={mpUpdating} onClick={() => app.updateInstanceModpack(id, mpUpdate)}>
                    <Icon name="download" size={13} />{mpUpdating ? t('mp.updating') : t('mp.updateBtn')}
                  </button>
                </>
              ) : (
                <span className="small muted">{t('mp.upToDate')}</span>
              )}
            </div>
          )}
        </div>
      )}
      <div className="card pad settings-form" style={{ maxWidth: 680 }}>
        <div className="field">
          <label>{t('iset.nameAndTag')}</label>
          <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
            <input
              className="input"
              style={{ width: 220, ...(renameErrorText ? { borderColor: 'var(--danger)' } : {}) }}
              aria-invalid={!!renameErrorText}
              value={nameInput}
              onChange={e => setNameInput(e.target.value)}
            />
            <button className="btn soft sm" disabled={!nameInput.trim() || nameInput.trim() === inst.name || !!renameValidation} onClick={saveName}>{t('iset.rename')}</button>
            <button type="button" className="btn ghost sm" onClick={() => app.updateInstance(id, { favorite: !inst.favorite })}>
              <Icon name="star" size={14} />{inst.favorite ? t('iset.favorited') : t('iset.fav')}
            </button>
          </div>
          {renameErrorText && (
            <span className="hint" role="alert" style={{ color: 'var(--danger)' }}>{renameErrorText}</span>
          )}
          <div className="tag-picker" style={{ marginTop: 6 }}>
            {(Object.keys(TAG_COLORS) as TagColor[]).map(tk => (
              <button key={tk} type="button" className={`tag-opt ${inst.tag === tk ? 'active' : ''}`}
                style={{ background: TAG_COLORS[tk].hex }}
                title={tagColorLabel(tk)}
                aria-label={t('tag.label', { label: tagColorLabel(tk) })}
                onClick={() => app.updateInstance(id, { tag: tk })} />
            ))}
            {inst.tag && (
              <button type="button" className="tag-opt clear" onClick={() => app.updateInstance(id, { tag: undefined })}>{t('iset.clearTag')}</button>
            )}
          </div>
        </div>

        <div className="field">
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
            <label>{t('iset.scopeLabel')}</label>
            <div className="segmented">
              <button type="button" className={inst.usesGlobal ? 'active' : ''} onClick={() => app.updateInstance(id, { usesGlobal: true })}>
                {t('iset.useGlobal')}
              </button>
              <button type="button" className={!inst.usesGlobal ? 'active' : ''} onClick={() => app.updateInstance(id, { usesGlobal: false })}>
                {t('iset.useSpecific')}
              </button>
            </div>
          </div>
          <span className="hint">{inst.usesGlobal ? t('iset.useGlobalHint') : t('iset.useSpecificHint')}</span>
        </div>

        {inst.usesGlobal ? (() => {
          const eff = app.resolveInstanceDisplay(inst)
          return (
            <div className="global-banner">
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
                <div style={{ fontWeight: 700, display: 'flex', alignItems: 'center', gap: 6 }}>
                  <Icon name="globe" size={16} />{t('iset.globalBannerTitle')}
                </div>
                <div style={{ display: 'flex', gap: 8 }}>
                  <button type="button" className="btn primary sm" onClick={app.openGlobalLaunchSettings}>{t('iset.editGlobal')}</button>
                  <button type="button" className="btn soft sm" onClick={() => app.updateInstance(id, { usesGlobal: false })}>{t('iset.enableSpecific')}</button>
                </div>
              </div>
              <div className="chips">
                <span className="chip primary">{isolationLabel(eff.effectiveIsolation)}</span>
                <span className="chip outline">{eff.javaLabel}</span>
                <span className="chip outline num">
                  {t('iset.globalMemChip', {
                    auto: eff.autoMemory ? `${t('mem.smartRec')} ` : '',
                    gib: (eff.memoryMB / 1024).toFixed(2),
                    mib: eff.memoryMB,
                  })}
                </span>
                <span className="chip outline">GC: {eff.gc.toUpperCase()}</span>
                <span className="chip outline num">
                  {t('iset.globalWinChip', {
                    val: app.settings.fullscreen ? t('iset.fullscreen') : `${app.settings.windowWidth}×${app.settings.windowHeight}`,
                  })}
                </span>
              </div>
            </div>
          )
        })() : (
          <>
            <div className="field">
              <label>{t('iset.isolationLabel')}</label>
              <Select ariaLabel={t('iset.isolationLabel')} width={280} value={inst.isolation} onChange={v => app.updateInstance(id, { isolation: v as IsolationMode })} options={[
                { value: 'full', label: t('iset.isoFull') },
                { value: 'off', label: t('iset.isoOff') },
                { value: 'saves', label: t('iset.isoSaves') },
                { value: 'custom', label: t('iset.isoCustom') },
              ]} />
              <span className="hint">
                {inst.isolation === 'off' && t('iset.isoOffHint')}
                {inst.isolation === 'saves' && t('iset.isoSavesHint')}
                {inst.isolation === 'custom' && t('iset.isoCustomHint')}
                {inst.isolation === 'full' && t('iset.isoFullHint')}
              </span>
              {inst.isolation === 'custom' && (
                <div style={{ display: 'flex', gap: 8, marginTop: 8 }}>
                  <input
                    className="input mono"
                    style={{ flex: 1 }}
                    placeholder={t('set.customGameDirPlaceholder')}
                    value={customDir}
                    onChange={e => setCustomDir(e.target.value)}
                  />
                  <button
                    type="button"
                    className="btn soft sm"
                    onClick={() => {
                      pickGameFolder()
                        .then(p => { setCustomDir(p); app.updateInstance(id, { customGameDir: p }); app.toast(t('set.customGameDirSaved'), 'success') })
                        .catch(e => { if (String(e) !== '已取消') app.toast(String(e), 'danger') })
                    }}
                  >
                    <Icon name="folder" size={13} />{t('set.customGameDirPick')}
                  </button>
                  <button
                    type="button"
                    className="btn ghost sm"
                    onClick={() => { app.updateInstance(id, { customGameDir: customDir.trim() }); app.toast(t('set.customGameDirSaved'), 'success') }}
                  >
                    {t('common.save')}
                  </button>
                </div>
              )}
            </div>
            <div className="field">
              <label>{t('iset.memTitle')}</label>
              <MemoryAllocator
                auto={!!inst.autoMemory}
                memoryMB={inst.memoryMB}
                sysMemory={app.sysMemory}
                onRefreshSys={app.refreshSysMemory}
                loader={inst.loader}
                modsCount={inst.modsCount}
                onChange={patch => app.updateInstance(id, {
                  ...(patch.auto !== undefined ? { autoMemory: patch.auto } : {}),
                  ...(patch.memoryMB !== undefined ? { memoryMB: patch.memoryMB } : {}),
                })}
              />
            </div>

            <div className="field">
              <label>{t('iset.javaAndGc')}</label>
              <div style={{ display: 'flex', gap: 10, flexWrap: 'wrap', alignItems: 'center' }}>
                <Select ariaLabel={t('iset.javaAndGc')} width={300} value={inst.javaPath ?? ''} onChange={v => app.updateInstance(id, { javaPath: v })} options={javaOpts} />
                <button type="button" className="btn soft sm" disabled={addingJava} onClick={doPickInstanceJava}>
                  <Icon name="folder" size={13} />{t('set.addJavaShort')}
                </button>
                <Select ariaLabel="GC" width={170} value={inst.gc ?? 'g1'} onChange={v => app.updateInstance(id, { gc: v })} options={[
                  { value: 'g1', label: t('set.gcG1') },
                  { value: 'zgc', label: t('set.gcZgc') },
                  { value: 'shenandoah', label: t('set.gcShenandoah') },
                  { value: 'default', label: t('set.gcDefault') },
                ]} />
              </div>
              <span className="hint">{t('iset.javaRecHint', { ver: recommendedJavaMajor(inst.mcVersion).rec })}</span>
            </div>

            <div className="field">
              <label>{t('iset.jvmArgs')}</label>
              <div style={{ display: 'flex', gap: 8 }}>
                <input className="input mono" style={{ flex: 1 }} placeholder="-XX:+UseStringDeduplication -Dfml.ignoreInvalidMinecraftCertificates=true"
                  value={jvmArgs} onChange={e => setJvmArgs(e.target.value)} />
                <button className="btn ghost sm" onClick={() => { app.updateInstance(id, { jvmArgs: jvmArgs.trim() }); app.toast(t('iset.jvmSaved'), 'success') }}>{t('common.save')}</button>
              </div>
            </div>

            <div className="field">
              <label>{t('iset.winAndServer')}</label>
              <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                <input className="input num" style={{ width: 92 }} type="number" placeholder={t('iset.winW')} value={winW} onChange={e => setWinW(e.target.value)} />
                <span className="muted">×</span>
                <input className="input num" style={{ width: 92 }} type="number" placeholder={t('iset.winH')} value={winH} onChange={e => setWinH(e.target.value)} />
                <button className="btn ghost sm" onClick={() => {
                  app.updateInstance(id, { windowWidth: winW ? Number(winW) : 0, windowHeight: winH ? Number(winH) : 0 })
                  app.toast(t('iset.resSaved'), 'success')
                }}>{t('iset.applyRes')}</button>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontSize: '0.88rem', marginLeft: 8 }}>
                  <Toggle checked={!!inst.fullscreen} onChange={v => app.updateInstance(id, { fullscreen: v })} label={t('iset.fullscreenLaunch')} />
                  <span>{t('iset.fullscreenLaunch')}</span>
                </label>
              </div>
              <div style={{ display: 'flex', gap: 8, marginTop: 6 }}>
                <input className="input" style={{ flex: 1 }} placeholder={t('iset.serverPlaceholder')}
                  value={autoServer} onChange={e => setAutoServer(e.target.value)} />
                <button className="btn ghost sm" onClick={() => { app.updateInstance(id, { autoServer: autoServer.trim() }); app.toast(t('iset.serverSaved'), 'success') }}>{t('common.save')}</button>
              </div>
            </div>
          </>
        )}
      </div>

      <div className="card pad settings-form" style={{ maxWidth: 680 }}>
        <div className="field">
          <label>{t('iset.loaderMgr')}</label>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
            <Select ariaLabel={t('iset.loaderMgr')} width={160} value={nextLoader} onChange={v => setNextLoader(v as LoaderType)} options={[
              { value: 'Vanilla', label: t('common.vanillaNoLoader') },
              { value: 'Fabric', label: 'Fabric' },
              { value: 'Quilt', label: 'Quilt' },
              { value: 'Forge', label: 'Forge' },
              { value: 'NeoForge', label: 'NeoForge' },
            ]} />
            {nextLoader !== 'Vanilla' && (
              <Select ariaLabel="Loader Version" width={230} value={nextLoaderVer} onChange={setNextLoaderVer}
                options={loadingBuilds
                  ? [{ value: '', label: t('iset.loaderVerLoading') }]
                  : loaderBuilds.length === 0
                    ? [{ value: '', label: t('iset.loaderVerNone', { loader: nextLoader }) }]
                    : loaderBuilds.slice(0, 80).map(b => ({
                      value: b.version,
                      label: `${b.version}${b.stable ? t('iset.loaderRec') : ''}`,
                    }))} />
            )}
            <button className="btn primary sm" disabled={applyingLoader || loadingBuilds || (nextLoader !== 'Vanilla' && !nextLoaderVer)} onClick={applyLoader}>
              <Icon name="layers" size={14} />{applyingLoader ? t('iset.loaderBusy') : nextLoader === 'Vanilla' ? t('iset.loaderRestoreVanilla') : t('iset.loaderApply')}
            </button>
          </div>
          {(nextLoader === 'Fabric' || nextLoader === 'Quilt') && (
            <label style={{ display: 'inline-flex', alignItems: 'center', gap: 8, marginTop: 6, fontSize: '0.84rem', cursor: 'pointer' }}>
              <input type="checkbox" checked={withApi} onChange={e => setWithApi(e.target.checked)} style={{ accentColor: 'var(--primary)' }} />
              <span>{t('iset.withApi', { api: nextLoader === 'Quilt' ? 'QSL' : 'Fabric API' })}</span>
            </label>
          )}
          <span className="hint">{t('iset.loaderCurHint', { ver: inst.mcVersion, loader: `${inst.loader}${inst.loaderVersion ? ` ${inst.loaderVersion}` : ''}` })}</span>
        </div>
      </div>

      <div className="card pad settings-form" style={{ maxWidth: 680 }}>
        <div className="field">
          <label>{t('iset.toolsTitle')}</label>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <button className="btn soft sm" disabled={checking} onClick={checkFiles}>
              <Icon name="shield" size={14} />{checking ? t('iset.verifying') : t('iset.verify')}
            </button>
            {verifyRes && !verifyRes.ok && (
              <button className="btn primary sm" onClick={() => app.runRepair(id)}>
                <Icon name="download" size={14} />{t('iset.repairBtn', { count: verifyRes.missing })}
              </button>
            )}
            <button className="btn ghost sm" onClick={pickIcon}>
              <Icon name="image" size={14} />{t('iset.pickIcon')}
            </button>
            {inst.hasCustomIcon && (
              <button className="btn ghost sm" onClick={resetIcon}>{t('iset.resetIcon')}</button>
            )}
            <button className="btn ghost sm" onClick={() => { setCloneName(t('iset.cloneDefault', { name: inst.name })); setCloneOpen(true) }}>
              <Icon name="copy" size={14} />{t('iset.clone')}
            </button>
            <button className="btn ghost sm" onClick={openMigrate}>
              <Icon name="folder" size={14} />{t('iset.migrate')}
            </button>
            <button className="btn ghost sm" onClick={makeShortcut}>
              <Icon name="external" size={14} />{t('iset.shortcut')}
            </button>
            <button className="btn ghost sm" onClick={() => app.exportScript(id)}>
              <Icon name="terminal" size={14} />{t('iset.exportScript')}
            </button>
            <button className="btn ghost sm" onClick={() => app.openModal({ type: 'export-pack', inst })}>
              <Icon name="package" size={14} />{t('iset.exportPack')}
            </button>
            <DeleteVersionButton inst={inst} block />
          </div>
          {verifyRes && (
            <div className="hint" style={{ marginTop: 6 }}>
              {verifyRes.ok
                ? t('iset.verifyOk', { total: verifyRes.total })
                : t('iset.verifyFail', {
                    missing: verifyRes.missing,
                    total: verifyRes.total,
                    details: `${verifyRes.details.slice(0, 5).join(', ')}${verifyRes.details.length > 5 ? '…' : ''}`,
                  })}
            </div>
          )}
        </div>
      </div>

      {cloneOpen && (
        <Modal title={t('iset.cloneTitle', { name: inst.name })} onClose={() => setCloneOpen(false)}
          footer={<>
            <button className="btn ghost" onClick={() => setCloneOpen(false)}>{t('common.cancel')}</button>
            <button className="btn primary" disabled={!!cloneValidation} onClick={doClone}>{t('iset.cloneSubmit')}</button>
          </>}>
          <div className="field">
            <label>{t('iset.cloneNewName')}</label>
            <input
              className="input"
              style={cloneErrorText ? { borderColor: 'var(--danger)' } : undefined}
              aria-invalid={!!cloneErrorText}
              value={cloneName}
              onChange={e => setCloneName(e.target.value)}
              autoFocus
            />
            {cloneErrorText && (
              <span className="hint" role="alert" style={{ color: 'var(--danger)' }}>{cloneErrorText}</span>
            )}
          </div>
          <label style={{ display: 'flex', alignItems: 'center', gap: 8, marginTop: 12, cursor: 'pointer' }}>
            <input type="checkbox" checked={cloneSaves} onChange={e => setCloneSaves(e.target.checked)} />
            <span>{t('iset.cloneWithSaves')}</span>
          </label>
        </Modal>
      )}

      {migrateOpen && (
        <Modal title={t('iset.migrateTitle', { name: inst.name })} onClose={() => setMigrateOpen(false)}
          footer={<>
            <button className="btn ghost" onClick={() => setMigrateOpen(false)}>{t('common.cancel')}</button>
            <button className="btn primary" disabled={!targetFolderId || migrating} onClick={doMigrate}>
              {migrating ? t('iset.migrateBusy') : moveFiles ? t('iset.migrateMoveBtn') : t('iset.migrateCopyBtn')}
            </button>
          </>}>
          {folders.length === 0 ? (
            <p className="muted small">{t('iset.migrateNoTarget')}</p>
          ) : (
            <>
              <div className="field">
                <label>{t('iset.migrateTarget')}</label>
                <Select ariaLabel={t('iset.migrateTarget')} width="100%" value={targetFolderId} onChange={setTargetFolderId}
                  options={folders.map(f => ({ value: f.id, label: `${f.name}（${f.path}）` }))} />
              </div>
              <label style={{ display: 'flex', alignItems: 'center', gap: 8, marginTop: 12, cursor: 'pointer' }}>
                <input type="checkbox" checked={moveFiles} onChange={e => setMoveFiles(e.target.checked)} />
                <span>{t('iset.migrateMove')}</span>
              </label>
            </>
          )}
        </Modal>
      )}
    </div>
  )
}
