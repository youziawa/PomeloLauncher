/* 首页：居中双栏聚焦启动台 */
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
  const instWheelRef = useRef<HTMLElement>(null)
  const cycleInstance = (dir: number) => {
    if (app.instances.length < 2 || !inst) return
    const idx = app.instances.findIndex(i => i.id === inst.id)
    const next = app.instances[(idx + dir + app.instances.length) % app.instances.length]
    setInstDir(dir > 0 ? 1 : -1)
    setInstTick(n => n + 1)
    app.setCurrentId(next.id)
  }
  const cycleInstanceRef = useRef(cycleInstance)
  cycleInstanceRef.current = cycleInstance
  const instancesCountRef = useRef(app.instances.length)
  instancesCountRef.current = app.instances.length
  useEffect(() => {
    const el = instWheelRef.current
    if (!el) return
    let lockedUntil = 0
    const onWheel = (e: WheelEvent) => {
      if (instancesCountRef.current < 2) return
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

  const cycleAccount = (dir: number) => {
    if (app.accounts.length < 2) return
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
  const recent = app.instances.filter(i => i.id !== inst?.id).slice(0, 3)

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
              {app.instances.length > 1 && (
                <div className="home-inst-pager">
                  <button type="button" className="iconbtn" onClick={() => cycleInstance(-1)} aria-label={t('home.prevInst')}>
                    <Icon name="chevron-left" size={14} />
                  </button>
                  <button type="button" className="iconbtn" onClick={() => cycleInstance(1)} aria-label={t('home.nextInst')}>
                    <Icon name="chevron-right" size={14} />
                  </button>
                </div>
              )}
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
                size={56}
              />
            </div>
            <div className="home-acc-name">{acc?.name ?? t('home.notLoggedIn')}</div>
            <div className="home-acc-badge">
              {acc?.kind === 'microsoft' && <span className="chip info">{t('home.accMs')}</span>}
              {acc?.kind === 'offline' && <span className="chip outline">{t('home.accOffline')}</span>}
              {acc?.kind === 'authlib' && <span className="chip primary">{t('home.accAuthlib', { server: acc.server ?? '' })}</span>}
            </div>
          </button>

          {app.accounts.length > 1 && (
            <div className="home-acc-switch">
              <button type="button" className="iconbtn" onClick={() => cycleAccount(-1)} aria-label={t('home.prevAcc')}>
                <Icon name="chevron-left" size={14} />
              </button>
              <button type="button" className="btn ghost sm home-acc-switch-btn" onClick={() => cycleAccount(1)}>
                {t('home.switchAcc')}
              </button>
              <button type="button" className="iconbtn" onClick={() => cycleAccount(1)} aria-label={t('home.nextAcc')}>
                <Icon name="chevron-right" size={14} />
              </button>
            </div>
          )}
        </aside>
      </div>

      {/* 底部：其他实例快速切换或极简快捷入口 */}
      {recent.length > 0 ? (
        <nav className="home-switch-strip" aria-label={t('home.otherInstances')}>
          <span className="home-strip-label">{t('home.otherInstances')}</span>
          <div className="home-strip-pills">
            {recent.map(i => (
              <button
                key={i.id}
                type="button"
                className="home-inst-pill"
                onClick={() => {
                  setInstDir(1)
                  setInstTick(n => n + 1)
                  app.setCurrentId(i.id)
                }}
              >
                <InstanceIcon kind={i.icon} version={i.mcVersion} size="xs" instanceId={i.id} hasCustomIcon={i.hasCustomIcon} />
                <span className="home-inst-pill-name">{i.name}</span>
              </button>
            ))}
          </div>
          <button type="button" className="btn quiet sm home-strip-all" onClick={() => app.go('instances')}>
            {t('home.allInstances')} <Icon name="chevron-right" size={13} />
          </button>
        </nav>
      ) : (
        <div className="home-quick-row">
          <button type="button" className="btn quiet sm" onClick={() => app.openModal({ type: 'new-instance' })}>
            <Icon name="plus" size={14} />{t('home.newInstance')}
          </button>
          <button type="button" className="btn quiet sm" onClick={() => app.go('instances')}>
            {t('home.allInstances')} <Icon name="chevron-right" size={13} />
          </button>
        </div>
      )}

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
    </div>
  )
}
