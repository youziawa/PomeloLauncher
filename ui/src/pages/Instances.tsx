/* 实例页：多游戏目录 + 筛选排序列表 + 真实目录详情（模组/资源包/光影/存档/服务器/截图/日志/设置） */
import React, { useEffect, useMemo, useRef, useState } from 'react'
import { useApp } from '../store'
import { Icon, InstanceIcon, LoaderChip, Toggle, Empty, Select, Modal, TagDot, PingChip, MemoryAllocator, invalidateInstanceIcon } from '../ui'
import {
  readLog, listInstanceContent, setModEnabled, deleteMod, deleteSave, backupSave,
  addGameServer, removeGameServer, probeGameServer, openInstanceSubdir, deleteInstance,
  listGameFolders, pickGameFolder, addGameFolder, removeGameFolder, selectGameFolder,
  renameGameFolder, openGameFolder, rescanGameFolder, listLoaderVersions, migrateInstance,
  pickInstanceIcon, clearInstanceIcon, createDesktopShortcut,
  detectOfficialFolder, listJava, pickAndInstallMods, checkModUpdates, updateInstanceMod,
  setResourcepacks, setActiveShader, readScreenshot, deleteScreenshot,
  InstanceContent, DesktopModFile, DesktopResourcePack, GameFolderInfo, JavaInfo, LoaderBuild, ModUpdateInfo, VerifyReport,
} from '../desktop'
import { Instance, LoaderType, TagColor, TAG_COLORS, formatPlayTime, isolationLabel } from '../types'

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
  if (major < min || (max !== undefined && major > max)) return ' · 可能不兼容'
  if (major === rec) return ' · 推荐'
  return ' · 兼容'
}

/* ---------------- 删除实例确认弹窗 ---------------- */
function DeleteVersionButton({ inst, block }: { inst: { id: string; name: string; mcVersion: string }; block?: boolean }) {
  const app = useApp()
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
      .then(() => app.toast(`已删除 ${inst.name}`, 'success'))
      .catch(e => {
        app.reloadInstances()
        app.toast(String(e), 'danger')
      })
  }
  return (
    <>
      {block
        ? <button type="button" className="btn danger" onClick={ask}><Icon name="trash" size={14} />删除版本</button>
        : <button type="button" className="iconbtn danger" aria-label={`删除版本 ${inst.name}`} onClick={ask}><Icon name="trash" size={14} /></button>}
      {open && (
        <Modal title="删除版本" onClose={() => setOpen(false)}
          footer={<>
            <button type="button" className="btn ghost" onClick={() => setOpen(false)}>取消</button>
            <button type="button" className="btn danger" onClick={confirm}>删除</button>
          </>}>
          <p style={{ marginTop: 0 }}>确定删除「{inst.name}」（{inst.mcVersion}）？</p>
          <p className="muted small">若还有其他实例共用同一底座版本，基础 JAR/JSON 会自动保留；仅独立或无其他引用的版本文件会被清理。</p>
        </Modal>
      )}
    </>
  )
}

function folderBase(path: string) {
  const parts = path.split(/[\\/]/).filter(Boolean)
  return parts[parts.length - 1] || '游戏文件夹'
}

/* ---------------- 左侧游戏文件夹栏 ---------------- */
function GameFolderRail({ onSwitched }: { onSwitched?: () => void }) {
  const app = useApp()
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
        if (!path) { app.toast('未在本机检测到新的官方 .minecraft 目录', 'info'); return }
        return addGameFolder(path, '官方 .minecraft')
          .then(async list => {
            setFolders(list)
            onSwitched?.()
            await app.reloadInstances()
            app.toast(`已挂接官方目录：${path}`, 'success')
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
        app.toast(added > 0 ? `新扫描并认领 ${added} 个版本/实例` : '目录已是最新，未发现未认领版本', added > 0 ? 'success' : 'info')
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
    <aside className="game-folders" aria-label="游戏文件夹">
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
              <button type="button" className="iconbtn" title="在资源管理器中打开" aria-label={`打开 ${f.name}`}
                onClick={e => { e.stopPropagation(); openGameFolder(f.id).catch(err => app.toast(String(err), 'danger')) }}>
                <Icon name="external" size={12} />
              </button>
              <button type="button" className="iconbtn" title="重命名文件夹" aria-label={`重命名 ${f.name}`}
                onClick={e => { e.stopPropagation(); setEditingId(f.id); setEditName(f.name) }}>
                <Icon name="edit" size={12} />
              </button>
              {!f.builtin && (
                <button type="button" className="iconbtn" title="从列表移除（不删文件）" aria-label={`移除 ${f.name}`}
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
            .then(async list => { setFolders(list); setDraft(null); onSwitched?.(); await app.reloadInstances(); app.toast('已添加游戏文件夹', 'success') })
            .catch(err => app.toast(String(err), 'danger'))
        }}>
          <input className="input" value={name} onChange={e => setName(e.target.value)} aria-label="文件夹名称" autoFocus />
          <span className="gf-path" title={draft}>{draft}</span>
          <div className="gf-draft-ops">
            <button type="button" className="btn ghost sm" onClick={() => setDraft(null)}>取消</button>
            <button type="submit" className="btn primary sm">添加</button>
          </div>
        </form>
      )}
      <button type="button" className="gf-add" onClick={() => {
        pickGameFolder()
          .then(path => { setDraft(path); setName(folderBase(path)) })
          .catch(e => { if (String(e) !== '已取消') app.toast(String(e), 'danger') })
      }}>
        <Icon name="plus" size={14} />添加游戏文件夹
      </button>
      <button type="button" className="gf-add" onClick={linkOfficial} title="自动探测 %APPDATA%/.minecraft 或 ~/.minecraft">
        <Icon name="globe" size={14} />挂接官方 .minecraft
      </button>
      <button type="button" className="gf-add" onClick={rescan} disabled={rescanning} title="重新扫描当前目录 versions/ 下新增或 HMCL/SJMCL 版本">
        <Icon name="refresh" size={14} />{rescanning ? '扫描中…' : '扫描目录版本'}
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
        <h1>实例</h1>
        <span className="muted small num">{app.instances.length} 个实例 · 标准版本目录布局</span>
        <span className="spacer" />
        <button className="btn ghost" onClick={() => app.importPack()}><Icon name="layers" />导入整合包</button>
        <button className="btn primary" onClick={() => app.openModal({ type: 'new-instance' })}><Icon name="plus" />新建实例</button>
      </div>
      <div className="inst-shell">
        <GameFolderRail onSwitched={() => setListGen(n => n + 1)} />
        <div className="inst-main">
          <div key={listGen} className={listGen ? 'swap-next' : ''}>
            <div className="toolbar">
              <span className="search-wrap">
                <Icon name="search" />
                <input className="input" style={{ width: 200 }} placeholder="搜索实例或版本…" value={q} onChange={e => setQ(e.target.value)} />
              </span>
              <div className="filter-chips">
                <button type="button" className={`filter-chip ${filter === 'all' ? 'active' : ''}`} onClick={() => setFilter('all')}>全部</button>
                <button type="button" className={`filter-chip ${filter === 'fav' ? 'active' : ''}`} onClick={() => setFilter('fav')}>★ 收藏</button>
                {(Object.keys(TAG_COLORS) as TagColor[]).map(tk => (
                  <button key={tk} type="button" className={`filter-chip ${filter === tk ? 'active' : ''}`}
                    style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}
                    onClick={() => setFilter(filter === tk ? 'all' : tk)}>
                    <span style={{ width: 8, height: 8, borderRadius: '50%', background: TAG_COLORS[tk].hex }} />
                    {TAG_COLORS[tk].label}
                  </button>
                ))}
              </div>
              <span className="grow" />
              <Select ariaLabel="加载器筛选" width={118} value={loaderFilter} onChange={v => setLoaderFilter(v as LoaderFilter)} options={[
                { value: 'all', label: '全部加载器' },
                { value: 'Vanilla', label: '原版' },
                { value: 'Fabric', label: 'Fabric' },
                { value: 'Forge', label: 'Forge' },
                { value: 'NeoForge', label: 'NeoForge' },
                { value: 'Quilt', label: 'Quilt' },
              ]} />
              <Select ariaLabel="排序方式" width={132} value={sort} onChange={v => setSort(v as SortKey)} options={[
                { value: 'default', label: '收藏优先' },
                { value: 'recent', label: '最近游玩' },
                { value: 'playtime', label: '游玩时长' },
                { value: 'name', label: '名称排序' },
              ]} />
            </div>
            {app.loadingInstances && app.instances.length === 0 ? (
              <div className="card">
                <Empty icon="folder" title="正在快速读取版本目录…" hint="正在并发解析版本清单与隔离状态，请稍候" />
              </div>
            ) : list.length === 0 ? (
              <div className="card">
                <Empty
                  icon="grid"
                  title={q || filter !== 'all' ? '没有匹配的实例' : '还没有实例'}
                  hint={q || filter !== 'all' ? '换个筛选条件或关键词试试' : '点击右上角「新建实例」或「导入整合包」开始'}
                  action={q || filter !== 'all'
                    ? <button className="btn soft sm" onClick={() => { setQ(''); setFilter('all') }}>清空筛选</button>
                    : <button className="btn primary sm" onClick={() => app.openModal({ type: 'new-instance' })}><Icon name="plus" size={13} />新建实例</button>}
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
                        <div className="muted small num">{i.mcVersion}</div>
                      </div>
                      <button type="button" className={`fav-star ${i.favorite ? 'on' : ''}`}
                        title={i.favorite ? '取消收藏' : '收藏实例'}
                        aria-label={i.favorite ? '取消收藏' : '收藏实例'}
                        onClick={e => { e.stopPropagation(); app.updateInstance(i.id, { favorite: !i.favorite }) }}>
                        <Icon name="star" size={16} />
                      </button>
                    </div>
                    <div className="chips">
                      <LoaderChip loader={i.loader} version={i.loaderVersion} />
                      {i.modsCount > 0 && <span className="chip num">{i.modsCount} 模组</span>}
                      {i.installed === false && <span className="chip accent">待安装</span>}
                    </div>
                    <div className="facts">
                      <span>{i.lastPlayed ? `上次 ${i.lastPlayed}` : '尚未游玩'}</span>
                      {formatPlayTime(i.playTimeSecs) && <span className="num">{formatPlayTime(i.playTimeSecs)}</span>}
                    </div>
                    <div className="actions">
                      {i.installed === false ? (
                        <button className="btn soft sm" onClick={e => { e.stopPropagation(); app.installGame(i.id) }}><Icon name="download" size={13} />安装</button>
                      ) : (
                        <button className="btn soft sm" onClick={e => { e.stopPropagation(); app.startLaunch(i.id) }}><Icon name="play" size={13} />启动</button>
                      )}
                      <button className="btn ghost sm" onClick={e => { e.stopPropagation(); app.openDetail(i.id) }}>详情</button>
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
const TABS = ['模组', '资源包', '光影', '存档', '服务器', '截图', '日志', '设置'] as const
type Tab = typeof TABS[number]

function Detail({ id }: { id: string }) {
  const app = useApp()
  const inst = app.instances.find(i => i.id === id)
  const [tab, setTab] = useState<Tab>('模组')
  const [dirMenuOpen, setDirMenuOpen] = useState(false)
  const dirMenuRef = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!dirMenuOpen) return
    const h = (e: MouseEvent) => {
      if (dirMenuRef.current && !dirMenuRef.current.contains(e.target as Node)) setDirMenuOpen(false)
    }
    window.addEventListener('mousedown', h)
    return () => window.removeEventListener('mousedown', h)
  }, [dirMenuOpen])
  if (!inst) return <Empty title="实例不存在" action={<button className="btn soft" onClick={() => app.openDetail(null)}>返回列表</button>} />

  const openSub = (sub: string) => {
    setDirMenuOpen(false)
    openInstanceSubdir(id, sub).catch(e => app.toast(String(e), 'danger'))
  }

  return (
    <div>
      <div className="detail-head">
        <button className="iconbtn" onClick={() => app.openDetail(null)} aria-label="返回实例列表"><Icon name="chevron-left" /></button>
        <InstanceIcon kind={inst.icon} version={inst.mcVersion} size="sm" instanceId={inst.id} hasCustomIcon={inst.hasCustomIcon} />
        <div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <TagDot tag={inst.tag} />
            <div className="name">{inst.name}</div>
            {inst.favorite && <span style={{ color: 'var(--warning)' }}>★</span>}
          </div>
          <div className="chips">
            <span className="chip outline num">{inst.mcVersion}</span>
            <LoaderChip loader={inst.loader} version={inst.loaderVersion} />
            {(() => {
              const eff = app.resolveInstanceDisplay(inst)
              return (
                <>
                  <span className={`chip ${eff.usesGlobal ? 'primary' : 'outline'}`}>
                    {eff.usesGlobal ? '不隔离 · 全局设置' : isolationLabel(inst.isolation)}
                  </span>
                  <span className="chip">{eff.javaLabel}</span>
                  <span className="chip outline num">内存 {(eff.memoryMB / 1024).toFixed(1)} GiB</span>
                </>
              )
            })()}
            {formatPlayTime(inst.playTimeSecs) && <span className="chip outline num">{formatPlayTime(inst.playTimeSecs)}</span>}
          </div>
        </div>
        <span className="spacer" />
        <div ref={dirMenuRef} style={{ position: 'relative' }}>
          <button className="btn ghost" onClick={() => setDirMenuOpen(v => !v)}>
            <Icon name="folder" />打开目录 <Icon name="chevron-down" size={14} />
          </button>
          {dirMenuOpen && (
            <div className="select-menu" style={{ right: 0, left: 'auto', minWidth: 168, top: 'calc(100% + 4px)' }}>
              {[
                ['root', '游戏根目录'],
                ['mods', '模组 (mods)'],
                ['saves', '世界存档 (saves)'],
                ['resourcepacks', '资源包 (resourcepacks)'],
                ['shaderpacks', '光影包 (shaderpacks)'],
                ['config', '配置 (config)'],
                ['logs', '日志 (logs)'],
                ['screenshots', '截图 (screenshots)'],
              ].map(([key, label]) => (
                <button key={key} type="button" className="select-opt" onClick={() => openSub(key)}>{label}</button>
              ))}
            </div>
          )}
        </div>
        {inst.installed === false && (
          <button className="btn primary" onClick={() => app.installGame(id)}><Icon name="download" />安装游戏文件</button>
        )}
        <button className="btn primary" disabled={inst.installed === false} onClick={() => app.startLaunch(id)}><Icon name="play" />启动</button>
      </div>
      <div className="tabs" role="tablist">
        {TABS.map(t => (
          <button key={t} role="tab" aria-selected={tab === t} className={`tab ${tab === t ? 'active' : ''}`} onClick={() => setTab(t)}>
            {t}
          </button>
        ))}
      </div>
      <div style={{ paddingTop: 14 }}>
        {tab === '模组' && <RealMods id={id} inst={inst} onGoSettings={() => setTab('设置')} />}
        {tab === '资源包' && <RealResourcePacks id={id} />}
        {tab === '光影' && <RealShaders id={id} />}
        {tab === '存档' && <RealSaves id={id} />}
        {tab === '服务器' && <RealServers id={id} />}
        {tab === '截图' && <RealScreenshots id={id} />}
        {tab === '日志' && <RealLogs id={id} />}
        {tab === '设置' && <InstSettings id={id} />}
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
  return { data, err, reload }
}

/* Tab 1: 模组（启停 / 元信息解析 / 兼容检查 / 批量启停 / 本地导入 / Modrinth SHA-1 检查更新） */
function RealMods({ id, inst, onGoSettings }: { id: string; inst: Instance; onGoSettings: () => void }) {
  const app = useApp()
  const { data, err, reload } = useContent(id)
  const [q, setQ] = useState('')
  const [updates, setUpdates] = useState<Record<string, ModUpdateInfo>>({})
  const [checking, setChecking] = useState(false)
  const [updatingName, setUpdatingName] = useState<string | null>(null)

  const allMods = data?.mods ?? []
  const mods = allMods.filter(m => q === '' || m.name.toLowerCase().includes(q.toLowerCase()))
  const enabled = allMods.filter(m => m.enabled).length

  const toggle = (m: DesktopModFile) => {
    setModEnabled(id, m.name, !m.enabled).then(reload).catch(e => app.toast(String(e), 'danger'))
  }
  const setAll = (enable: boolean) => {
    const todo = allMods.filter(m => m.enabled !== enable)
    if (todo.length === 0) return
    Promise.all(todo.map(m => setModEnabled(id, m.name, enable)))
      .then(() => { app.toast(enable ? `已启用 ${todo.length} 个模组` : `已禁用 ${todo.length} 个模组`, 'success'); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }
  const importLocal = () => {
    pickAndInstallMods(id)
      .then(n => { if (n > 0) { app.toast(`已导入 ${n} 个本地模组`, 'success'); reload() } })
      .catch(e => { if (String(e) !== '已取消') app.toast(String(e), 'danger') })
  }
  const checkUpdates = () => {
    setChecking(true)
    checkModUpdates(id)
      .then(list => {
        const map: Record<string, ModUpdateInfo> = {}
        for (const u of list) map[u.name] = u
        setUpdates(map)
        app.toast(list.length > 0 ? `发现 ${list.length} 个模组有新版本` : '当前模组均为最新', list.length > 0 ? 'info' : 'success')
      })
      .catch(e => app.toast(`检查更新失败：${String(e)}`, 'danger'))
      .finally(() => setChecking(false))
  }
  const applyUpdate = (m: DesktopModFile, u: ModUpdateInfo) => {
    setUpdatingName(m.name)
    updateInstanceMod(id, m.name, u.latest_version_id)
      .then(fn => {
        app.toast(`已更新为 ${fn}`, 'success')
        setUpdates(prev => { const n = { ...prev }; delete n[m.name]; return n })
        reload()
      })
      .catch(e => app.toast(`更新失败：${String(e)}`, 'danger'))
      .finally(() => setUpdatingName(null))
  }
  const remove = (m: DesktopModFile) => {
    if (!window.confirm(`删除模组「${m.name}」？文件会从 mods 文件夹去掉。`)) return
    deleteMod(id, m.name).then(() => { app.toast(`已删除 ${m.name}`, 'success'); reload() }).catch(e => app.toast(String(e), 'danger'))
  }

  return (
    <div>
      <div className="toolbar">
        <span className="muted small num">{enabled} / {allMods.length} 已启用</span>
        <span className="search-wrap">
          <Icon name="search" />
          <input className="input" style={{ width: 190 }} placeholder="搜索模组…" value={q} onChange={e => setQ(e.target.value)} />
        </span>
        <span className="grow" />
        <button className="btn ghost sm" onClick={() => setAll(true)} disabled={allMods.length === 0}>全部启用</button>
        <button className="btn ghost sm" onClick={() => setAll(false)} disabled={allMods.length === 0}>全部禁用</button>
        <button className="btn soft sm" onClick={importLocal}><Icon name="plus" size={13} />导入 .jar</button>
        <button className="btn ghost sm" onClick={checkUpdates} disabled={checking || allMods.length === 0}>
          <Icon name="refresh" size={13} />{checking ? '检查中…' : '检查更新'}
        </button>
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />刷新</button>
      </div>
      {inst.loader === 'Vanilla' && allMods.length > 0 && (
        <div className="card pad" style={{ background: 'var(--warning-soft)', borderColor: 'transparent', marginBottom: 12, display: 'flex', alignItems: 'center', gap: 12 }}>
          <Icon name="alert" size={18} />
          <div className="grow small">
            <b>当前实例为原版（Vanilla）</b>，放入 <span className="mono">mods/</span> 的模组不会被游戏加载。请在「设置」中为该实例安装 Fabric / Forge / NeoForge / Quilt 加载器。
          </div>
          <button className="btn primary sm" onClick={onGoSettings}>去安装加载器</button>
        </div>
      )}
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {mods.length === 0 ? (
            <Empty icon="package" title={q ? '没有匹配的模组' : '这个实例还没有模组'} hint="点击右上角「导入 .jar」，或到资源中心下载安装" />
          ) : mods.map(m => {
            const u = updates[m.name]
            const instLoader = inst.loader.toLowerCase()
            const modLoaders = m.loaders ?? []
            const mismatch = inst.loader !== 'Vanilla' && modLoaders.length > 0 && !modLoaders.includes(instLoader)
            return (
              <div key={m.name} className={`row ${m.enabled ? '' : 'mod-off'}`}>
                <Toggle checked={m.enabled} onChange={() => toggle(m)} label={`启用 ${m.name}`} />
                <div className="grow" style={{ minWidth: 0 }}>
                  <div className="mod-name">
                    <span className="title">{m.display_name || m.name.replace(/\.jar$/, '')}</span>
                    {m.version && <span className="chip outline num">{m.version}</span>}
                    {modLoaders.map(l => (
                      <span key={l} className="chip">{l}</span>
                    ))}
                    {mismatch && <span className="chip accent">加载器不匹配</span>}
                    {u && <span className="chip accent">可更新至 {u.latest_version_number}</span>}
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
                  <button className="btn soft sm" disabled={updatingName === m.name} onClick={() => applyUpdate(m, u)}>
                    <Icon name="download" size={13} />{updatingName === m.name ? '更新中…' : '更新'}
                  </button>
                )}
                <button className="iconbtn danger" onClick={() => remove(m)} aria-label={`删除 ${m.name}`}><Icon name="trash" /></button>
              </div>
            )
          })}
        </div>
      )}
    </div>
  )
}

/* Tab 2: 资源包（真实读写 options.txt resourcePacks 顺序与启停） */
function RealResourcePacks({ id }: { id: string }) {
  const app = useApp()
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
    <div>
      <div className="toolbar">
        <span className="muted small num">{packs.filter(p => p.enabled).length} / {packs.length} 已启用（写入 options.txt）</span>
        <span className="grow" />
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />刷新</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {packs.length === 0 ? <Empty icon="image" title="还没有资源包" hint="将 .zip 资源包放入实例的 resourcepacks 目录，或从资源中心安装" /> : packs.map((p, idx) => (
            <div key={p.name} className={`row ${p.enabled ? '' : 'mod-off'}`}>
              <Toggle checked={p.enabled} onChange={() => toggle(p)} label={`启用 ${p.name}`} />
              <div className="grow">
                <div className="mod-name"><span className="title">{p.name}</span>{p.enabled && <span className="chip success">已加载</span>}</div>
              </div>
              {p.enabled && (
                <>
                  <button className="iconbtn" onClick={() => move(idx, -1)} title="调高优先级"><Icon name="arrow-up" size={14} /></button>
                  <button className="iconbtn" onClick={() => move(idx, 1)} title="调低优先级"><Icon name="arrow-down" size={14} /></button>
                </>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  )
}

/* Tab 3: 光影（真实读写 iris.properties / optionsshaders.txt） */
function RealShaders({ id }: { id: string }) {
  const app = useApp()
  const { data, err, reload } = useContent(id)
  const shaders = data?.shaders ?? []
  const choose = (name?: string) => {
    setActiveShader(id, name)
      .then(() => { app.toast(name ? `已启用光影：${name}` : '已关闭光影', 'success'); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }
  return (
    <div>
      <div className="toolbar">
        <span className="muted small num">{shaders.length} 个光影包（写入 iris.properties / optionsshaders.txt）</span>
        <span className="grow" />
        {shaders.some(s => s.enabled) && (
          <button className="btn ghost sm" onClick={() => choose(undefined)}>关闭光影</button>
        )}
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />刷新</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {shaders.length === 0 ? <Empty icon="sun" title="还没有光影包" hint="放入 shaderpacks 目录后可在此单选激活" /> : shaders.map(sh => (
            <div key={sh.name} className="row">
              <div className="grow">
                <div className="mod-name">
                  <span className="title">{sh.name}</span>
                  {sh.enabled && <span className="chip success">当前启用</span>}
                </div>
              </div>
              <button className={`btn sm ${sh.enabled ? 'ghost' : 'soft'}`} onClick={() => choose(sh.enabled ? undefined : sh.name)}>
                {sh.enabled ? '关闭' : '使用此光影'}
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  )
}

/* Tab 4: 存档（修改时间格式化 / 备份 / 删除） */
function RealSaves({ id }: { id: string }) {
  const app = useApp()
  const { data, err, reload } = useContent(id)
  const saves = data?.saves ?? []
  const remove = (folder: string, name: string) => {
    if (!window.confirm(`删除存档「${name}」？世界文件夹会从磁盘去掉。`)) return
    deleteSave(id, folder).then(() => { app.toast(`已删除存档 ${name}`, 'success'); reload() }).catch(e => app.toast(String(e), 'danger'))
  }
  return (
    <div>
      <div className="toolbar">
        <span className="muted small num">{saves.length} 个存档 · 名称来自 level.dat</span>
        <span className="grow" />
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />刷新</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {saves.length === 0 ? <Empty icon="globe" title="还没有存档" hint="进游戏创建世界后会出现在这里" /> : saves.map(s => (
            <div key={s.folder} className="row">
              <div className="grow">
                <div className="mod-name"><span className="title">{s.name}</span></div>
                <div className="mod-meta">
                  <span>{s.folder}</span>
                  {s.modified_secs > 0 && <span> · 修改于 {new Date(s.modified_secs * 1000).toLocaleString()}</span>}
                </div>
              </div>
              <button className="iconbtn" title="备份存档" onClick={() => backupSave(id, s.folder).then(path => app.toast(`已备份到 ${path}`, 'success')).catch(e => app.toast(String(e), 'danger'))} aria-label={`备份存档 ${s.name}`}><Icon name="copy" /></button>
              <button className="iconbtn danger" title="删除存档" onClick={() => remove(s.folder, s.name)} aria-label={`删除存档 ${s.name}`}><Icon name="trash" /></button>
            </div>
          ))}
        </div>
      )}
    </div>
  )
}

/* Tab 5: 服务器（servers.dat / 延迟探测 / 一键直连启动） */
function RealServers({ id }: { id: string }) {
  const app = useApp()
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
        <span className="muted small num">{servers.length} 个服务器 · 写在 servers.dat</span>
        <span className="grow" />
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />刷新</button>
      </div>
      <div className="card pad" style={{ marginBottom: 12, display: 'flex', gap: 8, flexWrap: 'wrap' }}>
        <input className="input" style={{ width: 160 }} placeholder="名称" value={name} onChange={e => setName(e.target.value)} />
        <input className="input" style={{ width: 220 }} placeholder="地址，如 mc.example 或 host:25565" value={address} onChange={e => setAddress(e.target.value)} />
        <button className="btn soft sm" disabled={!address.trim()} onClick={add}><Icon name="plus" size={13} />添加</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {servers.length === 0 ? <Empty icon="globe" title="还没有服务器" hint="添加后会写入这个实例的 servers.dat" /> : servers.map(s => {
            const p = pings[s.ip]
            return (
              <div key={s.ip + s.name} className="row">
                <div className="grow">
                  <div className="mod-name">
                    <span className="title">{s.name}</span>
                    {typeof p === 'number' && <PingChip ping={p} />}
                    {p === 'probing' && <span className="chip outline">测速中…</span>}
                    {p === 'err' && <span className="chip danger">超时/不通</span>}
                  </div>
                  <div className="mod-meta"><span className="mono">{s.ip}</span></div>
                </div>
                <button className="btn soft sm" onClick={() => app.startLaunch(id, s.ip)} title="启动游戏并自动连接此服务器">
                  <Icon name="play" size={13} />直连启动
                </button>
                <button className="btn ghost sm" onClick={() => probe(s.ip)}>测延迟</button>
                <button className="iconbtn danger" onClick={() => removeGameServer(id, s.ip).then(reload).catch(e => app.toast(String(e), 'danger'))} aria-label={`删除 ${s.name}`}><Icon name="trash" /></button>
              </div>
            )
          })}
        </div>
      )}
    </div>
  )
}

/* Tab 6: 截图（真实缩略图 + 灯箱预览 + 删除） */
function RealScreenshots({ id }: { id: string }) {
  const app = useApp()
  const { data, err, reload } = useContent(id)
  const names = data?.screenshots ?? []
  const [thumbs, setThumbs] = useState<Record<string, string>>({})
  const [preview, setPreview] = useState<{ name: string; src: string } | null>(null)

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

  const remove = (name: string) => {
    if (!window.confirm(`删除截图「${name}」？`)) return
    deleteScreenshot(id, name)
      .then(() => { app.toast(`已删除截图 ${name}`, 'success'); setPreview(null); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }

  return (
    <div>
      <div className="toolbar">
        <span className="muted small num">{names.length} 张截图（来自 screenshots/）</span>
        <span className="grow" />
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />刷新</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : names.length === 0 ? (
        <div className="card"><Empty icon="image" title="还没有截图" hint="游戏中按 F2 截图后会显示在这里" /></div>
      ) : (
        <div className="screenshot-grid">
          {names.map(name => (
            <div key={name} className="shot-card">
              <button type="button" className="shot" style={{ border: 0 }} onClick={() => thumbs[name] && setPreview({ name, src: thumbs[name] })}>
                {thumbs[name]
                  ? <img className="shot-thumb" src={thumbs[name]} alt={name} />
                  : <div className="shot-thumb" style={{ display: 'grid', placeItems: 'center', color: 'var(--muted)', fontSize: '0.78rem' }}>加载中…</div>}
              </button>
              <div className="cap-row">
                <span title={name}>{name}</span>
                <button className="iconbtn danger" onClick={() => remove(name)} aria-label={`删除 ${name}`}><Icon name="trash" size={13} /></button>
              </div>
            </div>
          ))}
        </div>
      )}
      {preview && (
        <Modal title={preview.name} wide onClose={() => setPreview(null)}
          footer={<>
            <button className="btn danger" onClick={() => remove(preview.name)}><Icon name="trash" size={14} />删除截图</button>
            <button className="btn ghost" onClick={() => setPreview(null)}>关闭</button>
          </>}>
          <img className="lightbox-img" src={preview.src} alt={preview.name} />
        </Modal>
      )}
    </div>
  )
}

/* Tab 7: 日志（合并实时 game-log 流 + 搜索/级别筛选/自动滚动/导出求助包） */
function RealLogs({ id }: { id: string }) {
  const app = useApp()
  const [diskText, setDiskText] = useState('')
  const [err, setErr] = useState('')
  const [q, setQ] = useState('')
  const [level, setLevel] = useState<'ALL' | 'ERROR' | 'WARN' | 'INFO'>('ALL')
  const [autoScroll, setAutoScroll] = useState(true)
  const boxRef = useRef<HTMLDivElement>(null)

  const load = () => {
    readLog(id, 500)
      .then(t => { setDiskText(t); setErr('') })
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
          <input className="input" style={{ width: 180 }} placeholder="筛选日志关键词…" value={q} onChange={e => setQ(e.target.value)} />
        </span>
        <div className="filter-chips">
          {(['ALL', 'ERROR', 'WARN', 'INFO'] as const).map(lv => (
            <button key={lv} type="button" className={`filter-chip ${level === lv ? 'active' : ''}`} onClick={() => setLevel(lv)}>
              {lv === 'ALL' ? '全部' : lv}
            </button>
          ))}
        </div>
        <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontSize: '0.82rem', color: 'var(--muted)' }}>
          <input type="checkbox" checked={autoScroll} onChange={e => setAutoScroll(e.target.checked)} />
          自动滚底
        </label>
        <span className="grow" />
        <button className="btn ghost sm" onClick={load}><Icon name="refresh" size={13} />刷新</button>
        <button className="btn ghost sm" onClick={() => { navigator.clipboard?.writeText(shown.join('\n')); app.toast('日志已复制到剪贴板', 'success') }}><Icon name="copy" size={13} />复制</button>
        <button className="btn soft sm" onClick={app.exportHelp}><Icon name="download" size={13} />导出求助包</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="logview" ref={boxRef}>
          {shown.length === 0
            ? <span className="muted">暂无匹配日志：启动一次游戏后，这里会实时输出控制台与 logs/latest.log。</span>
            : shown.map((line, i) => <div key={i} className={lineClass(line)}>{line}</div>)}
        </div>
      )}
    </div>
  )
}

/* Tab 8: 实例设置与生命周期动作 */
function InstSettings({ id }: { id: string }) {
  const app = useApp()
  const inst = app.instances.find(i => i.id === id)!
  const [nameInput, setNameInput] = useState(inst.name)
  const [jvmArgs, setJvmArgs] = useState(inst.jvmArgs ?? '')
  const [winW, setWinW] = useState(inst.windowWidth ? String(inst.windowWidth) : '')
  const [winH, setWinH] = useState(inst.windowHeight ? String(inst.windowHeight) : '')
  const [autoServer, setAutoServer] = useState(inst.autoServer ?? '')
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

  useEffect(() => {
    setNameInput(inst.name)
    setJvmArgs(inst.jvmArgs ?? '')
    setWinW(inst.windowWidth ? String(inst.windowWidth) : '')
    setWinH(inst.windowHeight ? String(inst.windowHeight) : '')
    setAutoServer(inst.autoServer ?? '')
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

  const javaOpts = useMemo(() => [
    { value: '', label: '自动匹配（按 MC 版本选最佳 Java）' },
    ...javas.map(j => ({
      value: j.path,
      label: `Java ${j.major} (${j.full_version})${javaCompatLabel(j.major, inst.mcVersion)}`,
    })),
  ], [javas, inst.mcVersion])

  const saveName = () => {
    const t = nameInput.trim()
    if (!t || t === inst.name) return
    app.renameInstance(id, t)
  }
  const checkFiles = () => {
    setChecking(true)
    app.verifyAndRepair(id)
      .then(res => setVerifyRes(res))
      .catch(() => {})
      .finally(() => setChecking(false))
  }
  const doClone = () => {
    const t = cloneName.trim()
    if (!t) return
    setCloneOpen(false)
    app.cloneInstance(id, t, cloneSaves)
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
        app.toast(moveFiles ? `已将「${res.name}」迁移到目标目录` : `已复制「${res.name}」到目标目录`, 'success')
      })
      .catch(e => app.toast(`迁移失败：${e}`, 'danger'))
      .finally(() => setMigrating(false))
  }
  const pickIcon = () => {
    pickInstanceIcon(id)
      .then(async () => {
        invalidateInstanceIcon(id)
        await app.reloadInstances()
        app.toast('已更新实例图标', 'success')
      })
      .catch(e => { if (String(e) !== '已取消') app.toast(String(e), 'danger') })
  }
  const resetIcon = () => {
    clearInstanceIcon(id)
      .then(async () => {
        invalidateInstanceIcon(id)
        await app.reloadInstances()
        app.toast('已恢复默认方块图标', 'info')
      })
      .catch(e => app.toast(String(e), 'danger'))
  }
  const makeShortcut = () => {
    createDesktopShortcut(id)
      .then(path => app.toast(`已创建桌面快捷方式：${path}`, 'success'))
      .catch(e => app.toast(String(e), 'danger'))
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div className="card pad settings-form" style={{ maxWidth: 680 }}>
        <div className="field">
          <label>实例名称与收藏标签</label>
          <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
            <input className="input" style={{ width: 220 }} value={nameInput} onChange={e => setNameInput(e.target.value)} />
            <button className="btn soft sm" disabled={!nameInput.trim() || nameInput.trim() === inst.name} onClick={saveName}>重命名</button>
            <button type="button" className="btn ghost sm" onClick={() => app.updateInstance(id, { favorite: !inst.favorite })}>
              <Icon name="star" size={14} />{inst.favorite ? '已收藏' : '收藏实例'}
            </button>
          </div>
          <div className="tag-picker" style={{ marginTop: 6 }}>
            {(Object.keys(TAG_COLORS) as TagColor[]).map(tk => (
              <button key={tk} type="button" className={`tag-opt ${inst.tag === tk ? 'active' : ''}`}
                style={{ background: TAG_COLORS[tk].hex }}
                title={TAG_COLORS[tk].label}
                aria-label={`标签：${TAG_COLORS[tk].label}`}
                onClick={() => app.updateInstance(id, { tag: tk })} />
            ))}
            {inst.tag && (
              <button type="button" className="tag-opt clear" onClick={() => app.updateInstance(id, { tag: undefined })}>清除标签</button>
            )}
          </div>
        </div>

        <div className="field">
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
            <label>版本隔离与设置作用域</label>
            <span className={`chip ${inst.isolation === 'off' ? 'primary' : 'outline'}`}>
              {inst.isolation === 'off' ? '使用全局游戏设置' : '使用独立实例设置'}
            </span>
          </div>
          <Select ariaLabel="版本隔离" width={260} value={inst.isolation} onChange={v => app.updateInstance(id, { isolation: v as 'off' | 'saves' | 'full' })} options={[
            { value: 'full', label: '完全隔离（使用独立设置）' },
            { value: 'saves', label: '只隔离存档（使用独立设置）' },
            { value: 'off', label: '不隔离（使用全局游戏设置）' },
          ]} />
          <span className="hint">
            {inst.isolation === 'off' && '未开启版本隔离：模组/存档共用公共 .minecraft，启动参数、Java 与内存统一跟随「设置 → 启动」中的全局游戏设置。'}
            {inst.isolation === 'saves' && '只隔离存档与日志；已开启独立版本设置，可为当前实例单独配置 Java、内存、JVM 参数与窗口分辨率。'}
            {inst.isolation === 'full' && '完全隔离：模组、存档、资源包、光影和配置独立存放；已开启独立版本设置。'}
          </span>
        </div>

        {inst.isolation === 'off' ? (() => {
          const eff = app.resolveInstanceDisplay(inst)
          return (
            <div className="global-banner">
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
                <div style={{ fontWeight: 700, display: 'flex', alignItems: 'center', gap: 6 }}>
                  <Icon name="globe" size={16} />当前实例正在沿用「全局游戏设置」
                </div>
                <div style={{ display: 'flex', gap: 8 }}>
                  <button type="button" className="btn primary sm" onClick={app.openGlobalLaunchSettings}>修改全局游戏设置</button>
                  <button type="button" className="btn soft sm" onClick={() => app.updateInstance(id, { isolation: 'full' })}>开启版本隔离（独立设置）</button>
                </div>
              </div>
              <div className="chips">
                <span className="chip outline">{eff.javaLabel}</span>
                <span className="chip outline num">内存：{eff.autoMemory ? '自动推荐 ' : ''}{(eff.memoryMB / 1024).toFixed(2)} GiB ({eff.memoryMB} MiB)</span>
                <span className="chip outline">GC：{eff.gc.toUpperCase()}</span>
                <span className="chip outline num">窗口：{app.settings.fullscreen ? '全屏' : `${app.settings.windowWidth}×${app.settings.windowHeight}`}</span>
              </div>
            </div>
          )
        })() : (
          <>
            <div className="field">
              <label>Java 内存分配（独立设置）</label>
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
              <label>Java 运行时与垃圾回收器 (GC)</label>
              <div style={{ display: 'flex', gap: 10, flexWrap: 'wrap' }}>
                <Select ariaLabel="Java 运行时" width={300} value={inst.javaPath ?? ''} onChange={v => app.updateInstance(id, { javaPath: v })} options={javaOpts} />
                <Select ariaLabel="GC 模式" width={170} value={inst.gc ?? 'g1'} onChange={v => app.updateInstance(id, { gc: v })} options={[
                  { value: 'g1', label: 'G1GC（均衡推荐）' },
                  { value: 'zgc', label: 'ZGC（低延迟）' },
                  { value: 'shenandoah', label: 'ShenandoahGC' },
                  { value: 'default', label: 'JVM 默认' },
                ]} />
              </div>
              <span className="hint">推荐：{recommendedJavaMajor(inst.mcVersion).rec} 及以上兼容版本；未安装时启动器会自动引导或匹配。</span>
            </div>

            <div className="field">
              <label>自定义 JVM 参数</label>
              <div style={{ display: 'flex', gap: 8 }}>
                <input className="input mono" style={{ flex: 1 }} placeholder="例如：-XX:+UseStringDeduplication -Dfml.ignoreInvalidMinecraftCertificates=true"
                  value={jvmArgs} onChange={e => setJvmArgs(e.target.value)} />
                <button className="btn ghost sm" onClick={() => { app.updateInstance(id, { jvmArgs: jvmArgs.trim() }); app.toast('已保存 JVM 参数', 'success') }}>保存</button>
              </div>
            </div>

            <div className="field">
              <label>窗口尺寸与启动直连服务器</label>
              <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                <input className="input num" style={{ width: 92 }} type="number" placeholder="宽 854" value={winW} onChange={e => setWinW(e.target.value)} />
                <span className="muted">×</span>
                <input className="input num" style={{ width: 92 }} type="number" placeholder="高 480" value={winH} onChange={e => setWinH(e.target.value)} />
                <button className="btn ghost sm" onClick={() => {
                  app.updateInstance(id, { windowWidth: winW ? Number(winW) : 0, windowHeight: winH ? Number(winH) : 0 })
                  app.toast('已保存窗口分辨率', 'success')
                }}>应用分辨率</button>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontSize: '0.88rem', marginLeft: 8 }}>
                  <Toggle checked={!!inst.fullscreen} onChange={v => app.updateInstance(id, { fullscreen: v })} label="全屏启动" />
                  <span>全屏启动</span>
                </label>
              </div>
              <div style={{ display: 'flex', gap: 8, marginTop: 6 }}>
                <input className="input" style={{ flex: 1 }} placeholder="启动后自动直连服务器，如 mc.example.com:25565（留空不直连）"
                  value={autoServer} onChange={e => setAutoServer(e.target.value)} />
                <button className="btn ghost sm" onClick={() => { app.updateInstance(id, { autoServer: autoServer.trim() }); app.toast('已保存直连服务器', 'success') }}>保存</button>
              </div>
            </div>
          </>
        )}
      </div>

      <div className="card pad settings-form" style={{ maxWidth: 680 }}>
        <div className="field">
          <label>模组加载器管理（安装 / 切换 / 升级 / 卸载）</label>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
            <Select ariaLabel="选择加载器" width={145} value={nextLoader} onChange={v => setNextLoader(v as LoaderType)} options={[
              { value: 'Vanilla', label: '原版（无加载器）' },
              { value: 'Fabric', label: 'Fabric' },
              { value: 'Quilt', label: 'Quilt' },
              { value: 'Forge', label: 'Forge' },
              { value: 'NeoForge', label: 'NeoForge' },
            ]} />
            {nextLoader !== 'Vanilla' && (
              <Select ariaLabel="加载器版本" width={230} value={nextLoaderVer} onChange={setNextLoaderVer}
                options={loadingBuilds
                  ? [{ value: '', label: '正在获取版本…' }]
                  : loaderBuilds.length === 0
                    ? [{ value: '', label: `无可用 ${nextLoader} 版本` }]
                    : loaderBuilds.slice(0, 80).map(b => ({
                      value: b.version,
                      label: `${b.version}${b.stable ? '（推荐）' : ''}`,
                    }))} />
            )}
            <button className="btn primary sm" disabled={applyingLoader || loadingBuilds || (nextLoader !== 'Vanilla' && !nextLoaderVer)} onClick={applyLoader}>
              <Icon name="layers" size={14} />{applyingLoader ? '正在配置…' : nextLoader === 'Vanilla' ? '还原为原版' : '安装 / 切换加载器'}
            </button>
          </div>
          {(nextLoader === 'Fabric' || nextLoader === 'Quilt') && (
            <label style={{ display: 'inline-flex', alignItems: 'center', gap: 8, marginTop: 6, fontSize: '0.84rem', cursor: 'pointer' }}>
              <input type="checkbox" checked={withApi} onChange={e => setWithApi(e.target.checked)} style={{ accentColor: 'var(--primary)' }} />
              <span>同时下载 {nextLoader === 'Quilt' ? 'QSL' : 'Fabric API'} 前置库</span>
            </label>
          )}
          <span className="hint">当前：{inst.mcVersion} · {inst.loader}{inst.loaderVersion ? ` ${inst.loaderVersion}` : ''}。支持为原版实例直接追加加载器，或切换/升级已有加载器版本。</span>
        </div>
      </div>

      <div className="card pad settings-form" style={{ maxWidth: 680 }}>
        <div className="field">
          <label>完整性检查、自定义图标、迁移与导出</label>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <button className="btn soft sm" disabled={checking} onClick={checkFiles}>
              <Icon name="shield" size={14} />{checking ? '校验中…' : '完整性检查'}
            </button>
            {verifyRes && !verifyRes.ok && (
              <button className="btn primary sm" onClick={() => app.runRepair(id)}>
                <Icon name="download" size={14} />一键补齐 {verifyRes.missing} 个缺失文件
              </button>
            )}
            <button className="btn ghost sm" onClick={pickIcon}>
              <Icon name="image" size={14} />自定义图标
            </button>
            {inst.hasCustomIcon && (
              <button className="btn ghost sm" onClick={resetIcon}>恢复默认图标</button>
            )}
            <button className="btn ghost sm" onClick={() => { setCloneName(`${inst.name} - 副本`); setCloneOpen(true) }}>
              <Icon name="copy" size={14} />复制实例
            </button>
            <button className="btn ghost sm" onClick={openMigrate}>
              <Icon name="folder" size={14} />迁移到其他目录
            </button>
            <button className="btn ghost sm" onClick={makeShortcut}>
              <Icon name="external" size={14} />创建桌面快捷方式
            </button>
            <button className="btn ghost sm" onClick={() => app.exportScript(id)}>
              <Icon name="terminal" size={14} />导出启动脚本
            </button>
            <button className="btn ghost sm" onClick={() => app.openModal({ type: 'export-pack', inst })}>
              <Icon name="package" size={14} />导出整合包 (.mrpack)
            </button>
            <DeleteVersionButton inst={inst} block />
          </div>
          {verifyRes && (
            <div className="hint" style={{ marginTop: 6 }}>
              {verifyRes.ok
                ? `校验通过：共检查 ${verifyRes.total} 个库与索引文件，无缺失损坏。`
                : `发现 ${verifyRes.missing} / ${verifyRes.total} 项缺失或损坏：${verifyRes.details.slice(0, 5).join('、')}${verifyRes.details.length > 5 ? '…' : ''}`}
            </div>
          )}
        </div>
      </div>

      {cloneOpen && (
        <Modal title={`复制实例 · ${inst.name}`} onClose={() => setCloneOpen(false)}
          footer={<>
            <button className="btn ghost" onClick={() => setCloneOpen(false)}>取消</button>
            <button className="btn primary" disabled={!cloneName.trim()} onClick={doClone}>开始复制</button>
          </>}>
          <div className="field">
            <label>新实例名称</label>
            <input className="input" value={cloneName} onChange={e => setCloneName(e.target.value)} autoFocus />
          </div>
          <label style={{ display: 'flex', alignItems: 'center', gap: 8, marginTop: 12, cursor: 'pointer' }}>
            <input type="checkbox" checked={cloneSaves} onChange={e => setCloneSaves(e.target.checked)} />
            <span>同时复制世界存档 (saves/)</span>
          </label>
        </Modal>
      )}

      {migrateOpen && (
        <Modal title={`跨目录迁移 · ${inst.name}`} onClose={() => setMigrateOpen(false)}
          footer={<>
            <button className="btn ghost" onClick={() => setMigrateOpen(false)}>取消</button>
            <button className="btn primary" disabled={!targetFolderId || migrating} onClick={doMigrate}>
              {migrating ? '正在处理…' : moveFiles ? '迁移实例' : '复制到目标目录'}
            </button>
          </>}>
          {folders.length === 0 ? (
            <p className="muted small">当前只有一个游戏文件夹，请先在实例列表左侧添加另一个游戏文件夹后再迁移。</p>
          ) : (
            <>
              <div className="field">
                <label>目标游戏文件夹</label>
                <Select ariaLabel="目标游戏文件夹" width="100%" value={targetFolderId} onChange={setTargetFolderId}
                  options={folders.map(f => ({ value: f.id, label: `${f.name}（${f.path}）` }))} />
              </div>
              <label style={{ display: 'flex', alignItems: 'center', gap: 8, marginTop: 12, cursor: 'pointer' }}>
                <input type="checkbox" checked={moveFiles} onChange={e => setMoveFiles(e.target.checked)} />
                <span>移动后删除源目录中的该实例（不勾选则为安全复制）</span>
              </label>
            </>
          )}
        </Modal>
      )}
    </div>
  )
}
