/* 首页：右下角紧凑双栏启动台 */
import React, { useEffect, useRef, useState } from 'react'
import { useApp } from '../store/AppStore'
import { Icon, InstanceIcon, LoaderChip, Empty, TagDot, PlayerHead, useAccountSkin } from '../components/Primitives'
import { openInstanceDir, refreshMsAccount } from '../api/desktop'
import { shouldShowMcVersionBadge } from '../utils/mcVersion'

export default function Home() {
  const app = useApp()
  const t = app.t
  const inst = app.instances.find(i => i.id === app.currentId) ?? app.instances[0]
  const acc = app.accounts.find(a => a.id === app.currentAccId) ?? app.accounts[0]
  const accountSkin = useAccountSkin(acc)

  const [instDir, setInstDir] = useState<1 | -1>(1)
  const [instTick, setInstTick] = useState(0)
  const [openMenu, setOpenMenu] = useState<'instance' | 'account' | null>(null)
  const instWheelRef = useRef<HTMLElement>(null)
  const instMenuRef = useRef<HTMLDivElement>(null)
  const accMenuRef = useRef<HTMLDivElement>(null)

  const selectInstance = (id: string, dir: 1 | -1 = 1) => {
    if (id !== inst?.id) {
      setInstDir(dir)
      setInstTick(n => n + 1)
      app.setCurrentId(id)
    }
    setOpenMenu(null)
  }

  const cycleInstance = (dir: number) => {
    if (app.instances.length < 2 || !inst) return
    const idx = app.instances.findIndex(i => i.id === inst.id)
    const next = app.instances[(idx + dir + app.instances.length) % app.instances.length]
    selectInstance(next.id, dir > 0 ? 1 : -1)
  }
  const cycleInstanceRef = useRef(cycleInstance)
  cycleInstanceRef.current = cycleInstance
  const instancesCountRef = useRef(app.instances.length)
  instancesCountRef.current = app.instances.length
  const openMenuRef = useRef(openMenu)
  openMenuRef.current = openMenu

  useEffect(() => {
    const el = instWheelRef.current
    if (!el) return
    let lockedUntil = 0
    const onWheel = (e: WheelEvent) => {
      if (openMenuRef.current !== null || instancesCountRef.current < 2) return
      if (Math.abs(e.deltaY) < 4 || Math.abs(e.deltaY) < Math.abs(e.deltaX)) return
      e.preventDefault()
      const now = Date.now()
      if (now < lockedUntil) return
      lockedUntil = now + 260
      cycleInstanceRef.current(e.deltaY > 0 ? 1 : -1)
    }
    el.addEventListener('wheel', onWheel, { passive: false })
    return () => el.removeEventListener('wheel', onWheel)
  }, [!!inst])

  useEffect(() => {
    if (!openMenu) return
    const onMouseDown = (e: MouseEvent) => {
      const target = e.target as Node
      if (instMenuRef.current?.contains(target) || accMenuRef.current?.contains(target)) return
      setOpenMenu(null)
    }
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpenMenu(null)
    }
    document.addEventListener('mousedown', onMouseDown)
    document.addEventListener('keydown', onKeyDown)
    return () => {
      document.removeEventListener('mousedown', onMouseDown)
      document.removeEventListener('keydown', onKeyDown)
    }
  }, [openMenu])

  const cycleAccount = (dir: number) => {
    if (openMenu !== null || app.accounts.length < 2) return
    const idx = app.accounts.findIndex(a => a.id === acc?.id)
    const next = app.accounts[(idx + dir + app.accounts.length) % app.accounts.length]
    app.setCurrentAccId(next.id)
  }

  const activeDls = app.downloads.filter(d => d.status === 'downloading')
  const lp = app.launchProgress?.instanceId === inst?.id ? app.launchProgress : null
  const isLaunching = !!lp?.active
  const launchErr = lp && !lp.active ? lp.error : undefined
  const running = !isLaunching && app.dLaunch.instanceId === inst?.id && !!inst
  const runStart = app.dLaunch.startedAt
  const runSeconds = running && runStart > 0 ? Math.max(0, Math.floor((Date.now() - runStart) / 1000)) : 0
  const mmss = `${String(Math.floor(runSeconds / 60)).padStart(2, '0')}:${String(runSeconds % 60).padStart(2, '0')}`
  const instLogs = inst ? (app.liveLogs[inst.id] ?? []) : []
  const latestLine = [...instLogs].reverse().find(l => l.trim() && !l.startsWith('[Pomelo]'))
  const lastLog = running ? (latestLine || t('home.runningLog', { pid: app.dLaunch.pid ?? '—' })) : ''

  if (!inst) {
    return (
      <div className="home home-empty-wrap">
        <div className="card">
          <Empty
            icon="grid"
            title={t('home.emptyTitle')}
            hint={t('home.emptyHint')}
            action={<button className="btn primary sm" onClick={() => app.openModal({ type: 'new-instance' })}><Icon name="plus" size={14} />{t('home.newInstance')}</button>}
          />
        </div>
      </div>
    )
  }

  const showVersionChip =
    shouldShowMcVersionBadge(inst.name, inst.mcVersion) &&
    inst.name.trim().toLowerCase() !== inst.mcVersion.trim().toLowerCase()

  return (
    <div className="home">
      <div className="home-dock">
        {/* 仅在有进行中下载时浮现的紧凑进度条 */}
        {activeDls.length > 0 && (
          <button type="button" className="card home-dl-strip" onClick={() => app.go('downloads')}>
            <Icon name="download" size={15} />
            <span className="home-dl-name">{activeDls[0].name}</span>
            {activeDls.length > 1 && <span className="chip outline num">+{activeDls.length - 1}</span>}
            <span className="progress home-dl-bar"><i style={{ width: `${activeDls[0].progress}%` }} /></span>
            <span className="home-dl-pct num">{Math.floor(activeDls[0].progress)}%</span>
            <Icon name="chevron-right" size={14} className="recent-arrow" />
          </button>
        )}

        <div className="home-stage">
          {/* 左侧：当前实例主启动卡 */}
          <section
            className="card home-hero"
            ref={instWheelRef}
            title={app.instances.length > 1 ? t('home.wheelInstHint') : undefined}
          >
            <div className="home-hero-head">
              <div key={`${inst.id}-${instTick}`} className={`hero-inst-swap${instTick ? (instDir > 0 ? ' swap-next' : ' swap-prev') : ''}`}>
                <InstanceIcon kind={inst.icon} version={inst.mcVersion} size="md" instanceId={inst.id} hasCustomIcon={inst.hasCustomIcon} />
                <div className="meta">
                  <div className="home-inst-name">
                    <TagDot tag={inst.tag} />
                    <span className="home-inst-title">{inst.name}</span>
                    {inst.favorite && <span title={t('home.favTitle')} className="home-fav-star">★</span>}
                  </div>
                  <div className="home-meta-row">
                    {showVersionChip && <span className="chip outline num">{inst.mcVersion}</span>}
                    <LoaderChip loader={inst.loader} version={inst.loaderVersion} />
                    {inst.modsCount > 0 && <span className="chip outline num">{t('home.modsCount', { count: inst.modsCount })}</span>}
                    {inst.installed === false && <span className="chip accent">{t('home.pendingInstall')}</span>}
                  </div>
                </div>
              </div>

              <div className="home-inst-ops">
                <button type="button" className="btn quiet sm" onClick={() => app.openDetail(inst.id, 'settings')}>
                  <Icon name="settings" size={14} />{t('common.details')}
                </button>
                <button
                  type="button"
                  className="btn quiet sm"
                  onClick={() => openInstanceDir(inst.id).catch(e => app.toast(String(e), 'danger'))}
                >
                  <Icon name="folder" size={14} />{t('common.dir')}
                </button>
              </div>
            </div>

            <div className="home-hero-foot">
              <div className="home-hero-status">
                <span className="home-last-played">
                  {inst.lastPlayed ? t('home.lastPlayed', { date: inst.lastPlayed }) : t('inst.neverPlayed')}
                </span>

                {/* 完整实例选择弹出列表 */}
                <div className="home-picker" ref={instMenuRef}>
                  <button
                    type="button"
                    className={`btn ghost sm home-picker-trigger${openMenu === 'instance' ? ' active' : ''}`}
                    aria-expanded={openMenu === 'instance'}
                    aria-haspopup="listbox"
                    onClick={() => setOpenMenu(m => (m === 'instance' ? null : 'instance'))}
                  >
                    <Icon name="grid" size={13} />
                    <span>{t('common.switch')}</span>
                    <span className="home-picker-count num">{app.instances.length}</span>
                    <Icon name="chevron-down" size={13} className={`home-picker-caret${openMenu === 'instance' ? ' open' : ''}`} />
                  </button>

                  {openMenu === 'instance' && (
                    <div className="home-popover home-popover-inst" role="listbox" aria-label={t('nav.instances')}>
                      <div className="home-popover-list">
                        {app.instances.map(item => {
                          const active = item.id === inst.id
                          const itemVer =
                            shouldShowMcVersionBadge(item.name, item.mcVersion) &&
                            item.name.trim().toLowerCase() !== item.mcVersion.trim().toLowerCase()
                          return (
                            <button
                              key={item.id}
                              type="button"
                              role="option"
                              aria-selected={active}
                              className={`home-popover-item${active ? ' active' : ''}`}
                              onClick={() => selectInstance(item.id)}
                            >
                              <InstanceIcon kind={item.icon} version={item.mcVersion} size="xs" instanceId={item.id} hasCustomIcon={item.hasCustomIcon} />
                              <div className="home-popover-meta">
                                <div className="home-popover-title">
                                  <TagDot tag={item.tag} />
                                  <span>{item.name}</span>
                                  {item.favorite && <span className="home-fav-star">★</span>}
                                </div>
                                <div className="home-popover-sub">
                                  {itemVer && <span className="num">{item.mcVersion}</span>}
                                  <span>{item.loader === 'Vanilla' ? t('common.vanilla') : `${item.loader}${item.loaderVersion ? ` ${item.loaderVersion}` : ''}`}</span>
                                </div>
                              </div>
                              {active && <Icon name="check" size={14} className="home-popover-check" />}
                            </button>
                          )
                        })}
                      </div>
                      <div className="home-popover-foot">
                        <button
                          type="button"
                          className="btn quiet sm"
                          onClick={() => { setOpenMenu(null); app.openModal({ type: 'new-instance' }) }}
                        >
                          <Icon name="plus" size={13} />{t('home.newInstance')}
                        </button>
                        <button
                          type="button"
                          className="btn quiet sm"
                          onClick={() => { setOpenMenu(null); app.go('instances') }}
                        >
                          {t('home.allInstances')} <Icon name="chevron-right" size={13} />
                        </button>
                      </div>
                    </div>
                  )}
                </div>
              </div>

              <div className="hero-launch">
                {!running && !isLaunching && inst.installed === false && (
                  <button type="button" className="btn primary launch-btn" onClick={() => app.installGame(inst.id)}>
                    <Icon name="download" />{t('home.installFiles')}
                  </button>
                )}
                {!running && !isLaunching && inst.installed !== false && (
                  <button type="button" className="btn primary launch-btn" onClick={() => app.startLaunch()}>
                    <Icon name="play" />{t('home.launchGame')}
                  </button>
                )}
                {isLaunching && lp && (
                  <div className="launch-panel" role="status" aria-live="polite">
                    <div className="launch-panel-head">
                      <span className="spinner" />
                      <span className="launch-panel-title">{t('launch.launchingTitle', { name: inst.name })}</span>
                      <span className="chip primary num">{lp.step}/{lp.total}</span>
                      <span className="launch-pct num">{lp.percent}%</span>
                      <button type="button" className="btn ghost sm" onClick={app.cancelCurrentLaunch}>{t('common.cancel')}</button>
                    </div>
                    <div className={`progress launch-progress-bar${lp.percent >= 100 ? ' done' : ''}`}>
                      <i style={{ width: `${Math.max(4, Math.min(100, lp.percent))}%` }} />
                    </div>
                    <div className="launch-steps">
                      {[
                        [1, t('launch.s1')],
                        [2, t('launch.s2')],
                        [3, t('launch.s3')],
                        [4, t('launch.s4')],
                        [5, t('launch.s5')],
                        [6, t('launch.s6')],
                      ].map(([idx, label]) => {
                        const n = idx as number
                        const state = lp.percent >= 100 || lp.step > n ? 'done' : lp.step === n ? 'active' : 'pending'
                        return (
                          <span key={n} className={`launch-step ${state}`}>
                            <span className="launch-step-dot" />
                            <span>{label}</span>
                          </span>
                        )
                      })}
                    </div>
                    <div className="launch-detail mono">{latestLine || lp.message}</div>
                  </div>
                )}
                {!running && !isLaunching && launchErr && (
                  <div className="launch-err-banner" role="alert">
                    <Icon name="alert" size={16} />
                    <div className="launch-err-body">
                      <b>{t('launch.failedTitle')}</b>
                      <p>{launchErr}</p>
                    </div>
                    <div className="launch-err-ops">
                      <button type="button" className="btn soft sm" onClick={() => app.repairAndRelaunch(inst.id)}>{t('launch.repairRetry')}</button>
                      <button type="button" className="iconbtn" aria-label={t('common.close')} onClick={app.dismissLaunchError}><Icon name="x" size={14} /></button>
                    </div>
                  </div>
                )}
                {running && (
                  <>
                    <div className="run-row">
                      <span className="run-pill"><span className="dot" />{t('home.runningPill')} <span className="num">{mmss}</span></span>
                      <button type="button" className="btn danger-soft launch-btn" onClick={app.stopLaunch}><Icon name="stop" />{t('home.stopGame')}</button>
                    </div>
                    <div className="log-ticker">{lastLog}</div>
                  </>
                )}
              </div>
            </div>
          </section>

          {/* 右侧：等高紧凑账户卡 */}
          <aside
            className="card home-account-card"
            onWheel={e => cycleAccount(e.deltaY > 0 ? 1 : -1)}
            title={app.accounts.length > 1 ? t('home.wheelAccHint') : undefined}
          >
            <div className="home-acc-top">
              <span className="home-acc-label">{t('home.currentAcc')}</span>
              <div className="home-acc-ops">
                {acc?.kind === 'microsoft' && (
                  <button
                    type="button"
                    className="iconbtn"
                    title={t('home.refreshMs')}
                    aria-label={t('home.refreshMs')}
                    onClick={() => {
                      refreshMsAccount(acc.id)
                        .then(() => { app.refreshAccounts(); app.toast(t('home.msRefreshed'), 'success') })
                        .catch(e => app.toast(t('home.refreshFailed', { err: String(e) }), 'danger'))
                    }}
                  >
                    <Icon name="refresh" size={14} />
                  </button>
                )}
                <button type="button" className="btn quiet sm" onClick={() => app.go('accounts')}>
                  {t('common.manage')}
                </button>
              </div>
            </div>

            <button type="button" className="home-acc-body" onClick={() => app.go('accounts')}>
              <div className="home-acc-avatar">
                <PlayerHead
                  skin={acc?.skin ?? 'steve'}
                  name={accountSkin ? undefined : (acc?.kind === 'microsoft' ? acc.name : undefined)}
                  texture={accountSkin?.dataUrl}
                  size={52}
                />
              </div>
              <div className="home-acc-name">{acc?.name ?? t('home.notLoggedIn')}</div>
              <div className="home-acc-badge">
                {acc?.kind === 'microsoft' && <span className="chip info">{t('home.accMs')}</span>}
                {acc?.kind === 'offline' && <span className="chip outline">{t('home.accOffline')}</span>}
                {acc?.kind === 'authlib' && <span className="chip primary">{t('home.accAuthlib', { server: acc.server ?? '' })}</span>}
              </div>
            </button>

            {/* 完整账户选择弹出列表 */}
            <div className="home-picker home-acc-picker" ref={accMenuRef}>
              <button
                type="button"
                className={`btn ghost sm home-acc-switch-btn${openMenu === 'account' ? ' active' : ''}`}
                aria-expanded={openMenu === 'account'}
                aria-haspopup="listbox"
                onClick={() => setOpenMenu(m => (m === 'account' ? null : 'account'))}
              >
                <span>{t('home.switchAcc')}</span>
                <span className="home-picker-count num">{app.accounts.length}</span>
                <Icon name="chevron-down" size={13} className={`home-picker-caret${openMenu === 'account' ? ' open' : ''}`} />
              </button>

              {openMenu === 'account' && (
                <div className="home-popover home-popover-acc" role="listbox" aria-label={t('nav.accounts')}>
                  <div className="home-popover-list">
                    {app.accounts.map(item => {
                      const active = item.id === acc?.id
                      return (
                        <button
                          key={item.id}
                          type="button"
                          role="option"
                          aria-selected={active}
                          className={`home-popover-item${active ? ' active' : ''}`}
                          onClick={() => {
                            app.setCurrentAccId(item.id)
                            setOpenMenu(null)
                          }}
                        >
                          <PlayerHead
                            skin={item.skin ?? 'steve'}
                            name={item.kind === 'microsoft' ? item.name : undefined}
                            size={28}
                          />
                          <div className="home-popover-meta">
                            <div className="home-popover-title">
                              <span>{item.name}</span>
                            </div>
                            <div className="home-popover-sub">
                              <span>
                                {item.kind === 'microsoft'
                                  ? t('home.accMs')
                                  : item.kind === 'offline'
                                    ? t('home.accOffline')
                                    : (item.server || t('acc.authlibTab'))}
                              </span>
                            </div>
                          </div>
                          {active && <Icon name="check" size={14} className="home-popover-check" />}
                        </button>
                      )
                    })}
                  </div>
                  <div className="home-popover-foot">
                    <button
                      type="button"
                      className="btn quiet sm"
                      onClick={() => { setOpenMenu(null); app.go('accounts') }}
                    >
                      {t('common.manage')} <Icon name="chevron-right" size={13} />
                    </button>
                  </div>
                </div>
              )}
            </div>
          </aside>
        </div>
      </div>
    </div>
  )
}
