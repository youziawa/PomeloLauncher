/* 首页：启动台布局 */
import React, { useEffect, useRef, useState } from 'react'
import { useApp } from '../store/AppStore'
import { Icon, InstanceIcon, Skin3D, LoaderChip, Empty, TagDot, useAccountSkin } from '../components/Primitives'
import { formatPlayTime, getTips, isolationLabel } from '../types'
import { openInstanceDir, refreshMsAccount } from '../api/desktop'
import { shouldShowMcVersionBadge } from '../utils/mcVersion'

export default function Home() {
  const app = useApp()
  const t = app.t
  const tips = getTips()
  const inst = app.instances.find(i => i.id === app.currentId) ?? app.instances[0]
  const acc = app.accounts.find(a => a.id === app.currentAccId) ?? app.accounts[0]
  const accountSkin = useAccountSkin(acc)
  const [tipIdx, setTipIdx] = useState(0)
  useEffect(() => {
    const timer = setInterval(() => setTipIdx(i => (i + 1) % tips.length), 9000)
    return () => clearInterval(timer)
  }, [tips.length])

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
      <div className="card">
        <Empty
          icon="grid"
          title={t('home.emptyTitle')}
          hint={t('home.emptyHint')}
          action={<button className="btn primary sm" onClick={() => app.openModal({ type: 'new-instance' })}><Icon name="plus" size={14} />{t('home.newInstance')}</button>}
        />
      </div>
    )
  }

  const eff = app.resolveInstanceDisplay(inst)
  const accKindText = acc?.kind === 'microsoft'
    ? t('home.accMs')
    : acc?.kind === 'authlib'
      ? t('home.accAuthlib', { server: acc.server ?? '' })
      : acc
        ? t('home.accOffline')
        : t('home.noAccount')

  return (
    <div className="home">
      <div className="hero-grid">
        <section className="card hero-instance" ref={instWheelRef} title={t('home.wheelInstHint')}>
          <div className="hero-inst-top">
            <div key={`${inst.id}-${instTick}`} className={`hero-inst-swap${instTick ? (instDir > 0 ? ' swap-next' : ' swap-prev') : ''}`}>
              <InstanceIcon kind={inst.icon} version={inst.mcVersion} size="lg" instanceId={inst.id} hasCustomIcon={inst.hasCustomIcon} />
              <div className="meta">
                <div className="name" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                  <TagDot tag={inst.tag} />
                  <span>{inst.name}</span>
                  {inst.favorite && <span title={t('home.favTitle')} style={{ color: 'var(--warning)', fontSize: '0.95rem' }}>★</span>}
                </div>
                <div className="chips">
                  {shouldShowMcVersionBadge(inst.name, inst.mcVersion) && (
                    <span className="chip outline num">{inst.mcVersion}</span>
                  )}
                  <LoaderChip loader={inst.loader} version={inst.loaderVersion} />
                  {inst.modsCount > 0 && <span className="chip num">{t('home.modsCount', { count: inst.modsCount })}</span>}
                  {inst.installed === false && <span className="chip accent">{t('home.pendingInstall')}</span>}
                </div>
                {(inst.lastPlayed || formatPlayTime(inst.playTimeSecs)) && (
                  <div className="facts">
                    {inst.lastPlayed && <span>{t('home.lastPlayed', { date: inst.lastPlayed })}</span>}
                    {formatPlayTime(inst.playTimeSecs) && <span className="num">{t('home.totalPlayed', { time: formatPlayTime(inst.playTimeSecs) })}</span>}
                  </div>
                )}
                <div className="hero-inst-config">
                  <span className="chip outline">{eff.javaLabel}</span>
                  <span className="chip outline num">
                    {eff.autoMemory
                      ? t('mem.chipAuto', { val: (eff.memoryMB / 1024).toFixed(1) })
                      : t('mem.chipFixed', { val: (eff.memoryMB / 1024).toFixed(1) })}
                  </span>
                  <span className="chip outline">
                    {eff.usesGlobal
                      ? `${t('home.globalBadge')} · ${isolationLabel(eff.effectiveIsolation)}`
                      : isolationLabel(eff.effectiveIsolation)}
                  </span>
                </div>
              </div>
            </div>
            <div className="inst-ops">
              <button className="btn ghost sm" onClick={() => app.go('instances')}><Icon name="grid" size={14} />{t('common.switch')}</button>
              <button className="btn quiet sm" onClick={() => { app.openDetail(inst.id); app.go('instances') }}><Icon name="file" size={14} />{t('common.details')}</button>
              <button className="btn quiet sm" onClick={() => {
                openInstanceDir(inst.id).catch(e => app.toast(String(e), 'danger'))
              }}><Icon name="folder" size={14} />{t('common.dir')}</button>
            </div>
          </div>

          <div className="hero-launch">
            {!running && !isLaunching && inst.installed === false && (
              <button className="btn primary launch-btn" onClick={() => app.installGame(inst.id)}>
                <Icon name="download" />{t('home.installFiles')}
              </button>
            )}
            {!running && !isLaunching && inst.installed !== false && (
              <button className="btn primary launch-btn" onClick={() => app.startLaunch()}>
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
                  <button className="btn danger-soft launch-btn" onClick={app.stopLaunch}><Icon name="stop" />{t('home.stopGame')}</button>
                </div>
                <div className="log-ticker">{lastLog}</div>
              </>
            )}
            <div className="launch-sub">
              <Icon name="shield" size={14} />
              <span>
                {inst.installed === false
                  ? t('home.notInstalledSub')
                  : t('home.launchSub', { acc: accKindText, java: eff.javaLabel, gb: (eff.memoryMB / 1024).toFixed(1) })}
              </span>
            </div>
          </div>
        </section>

        <aside className="card hero-account">
          <div className="acc-card-head">
            <span>{t('home.currentAcc')}</span>
            <div style={{ display: 'flex', gap: 4 }}>
              {acc?.kind === 'microsoft' && (
                <button className="btn quiet sm" title={t('home.refreshMs')} onClick={() => {
                  refreshMsAccount(acc.id)
                    .then(() => { app.refreshAccounts(); app.toast(t('home.msRefreshed'), 'success') })
                    .catch(e => app.toast(t('home.refreshFailed', { err: String(e) }), 'danger'))
                }}><Icon name="refresh" size={13} />{t('home.refreshBtn')}</button>
              )}
              <button className="btn quiet sm" onClick={() => app.go('accounts')}>{t('common.manage')}</button>
            </div>
          </div>
          <div className="acc-skin" onWheel={e => cycleAccount(e.deltaY > 0 ? 1 : -1)} title={t('home.wheelAccHint')}>
            <Skin3D skin={acc?.skin ?? 'steve'} name={accountSkin ? undefined : (acc?.kind === 'microsoft' ? acc.name : undefined)} texture={accountSkin?.dataUrl} slim={accountSkin?.slim} width={128} height={168} />
          </div>
          <div className="acc-name">{acc?.name ?? t('home.notLoggedIn')}</div>
          <div className="acc-kind">
            {acc?.kind === 'microsoft' && <span className="chip info">{t('home.accMs')}</span>}
            {acc?.kind === 'offline' && <span className="chip outline">{t('home.accOffline')}</span>}
            {acc?.kind === 'authlib' && <span className="chip primary">{t('home.accAuthlib', { server: acc.server ?? '' })}</span>}
          </div>
          <div className="acc-switch">
            <button className="iconbtn" onClick={() => cycleAccount(-1)} aria-label={t('home.prevAcc')}><Icon name="chevron-left" /></button>
            <button className="btn soft sm" onClick={() => cycleAccount(1)}>{t('home.switchAcc')}</button>
            <button className="iconbtn" onClick={() => cycleAccount(1)} aria-label={t('home.nextAcc')}><Icon name="chevron-right" /></button>
          </div>
        </aside>
      </div>

      <section className="home-section">
        <div className="section-head">
          <h3>{t('home.otherInstances')}</h3>
          <button className="btn quiet sm" onClick={() => app.go('instances')}>{t('home.allInstances')} <Icon name="chevron-right" size={14} /></button>
        </div>
        <div className="recent-row">
          {recent.length === 0 ? (
            <div className="card" style={{ gridColumn: '1 / -1' }}>
              <Empty icon="grid" title={t('home.noOtherTitle')} hint={t('home.noOtherHint')} action={<button className="btn soft sm" onClick={() => app.openModal({ type: 'new-instance' })}>{t('home.newInstance')}</button>} />
            </div>
          ) : recent.map(i => (
            <button key={i.id} className="recent-card" onClick={() => app.setCurrentId(i.id)}>
              <InstanceIcon kind={i.icon} version={i.mcVersion} size="sm" instanceId={i.id} hasCustomIcon={i.hasCustomIcon} />
              <span className="recent-txt">
                <span className="t">{i.name}</span>
                {(() => {
                  const showVer = shouldShowMcVersionBadge(i.name, i.mcVersion)
                  const sub = showVer
                    ? (i.lastPlayed ? `${i.mcVersion} · ${i.lastPlayed}` : i.mcVersion)
                    : (i.lastPlayed ?? (i.loader !== 'Vanilla' ? (i.loaderVersion ? `${i.loader} ${i.loaderVersion}` : i.loader) : ''))
                  return sub ? <><br /><span className="s num">{sub}</span></> : null
                })()}
              </span>
              <Icon name="chevron-right" size={15} className="recent-arrow" />
            </button>
          ))}
        </div>
      </section>

      <div className="home-bottom">
        <section className="card dl-mini">
          <div className="mini-head">
            <h4>{t('home.dlActiveTitle')} {activeDls.length > 0 && <span className="num muted small">({activeDls.length})</span>}</h4>
            <button className="btn quiet sm" onClick={() => app.go('downloads')}>{t('home.openDownloads')} <Icon name="chevron-right" size={13} /></button>
          </div>
          {activeDls.length === 0 ? (
            <p className="mini-empty">{t('home.dlEmpty')}</p>
          ) : activeDls.slice(0, 2).map(d => (
            <div key={d.id} className="dl-mini-row">
              <span className="nm">{d.name}</span>
              <span className="pg"><span className="progress"><i style={{ width: `${d.progress}%` }} /></span></span>
              <span className="pc num">{Math.floor(d.progress)}%</span>
            </div>
          ))}
        </section>
        <section className="card tip-mini">
          <div className="mini-head"><h4><Icon name="zap" size={14} /> {t('home.tipsTitle')}</h4></div>
          <p className="tip-text">{tips[tipIdx % tips.length]}</p>
          <div className="tip-links">
            <button className="btn ghost sm" onClick={() => app.go('resources')}><Icon name="package" size={13} />{t('home.resCenter')}</button>
            <button className="btn quiet sm" onClick={() => app.go('settings')}><Icon name="palette" size={13} />{t('home.personalize')}</button>
          </div>
        </section>
      </div>
    </div>
  )
}
