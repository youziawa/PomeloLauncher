/* 首页：左侧 3D 多姿态角色启动台 + 右侧弧形轮盘实例选择器 */
import React, { useEffect, useRef, useState } from 'react'
import { useApp } from '../store/AppStore'
import { Icon, Empty, PlayerHead, Skin3D, useAccountSkin } from '../components/Primitives'
import { refreshMsAccount } from '../api/desktop'
import { InstanceWheel } from './home/InstanceWheel'

export default function Home() {
  const app = useApp()
  const t = app.t
  const inst = app.instances.find(i => i.id === app.currentId) ?? app.instances[0]
  const acc = app.accounts.find(a => a.id === app.currentAccId) ?? app.accounts[0]
  const accountSkin = useAccountSkin(acc)

  const [openMenu, setOpenMenu] = useState<'instance' | 'account' | null>(null)
  const instMenuRef = useRef<HTMLDivElement>(null)
  const accMenuRef = useRef<HTMLDivElement>(null)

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

  return (
    <div className="home">
      <div className="home-layout">
        {/* 左侧：头顶账户信息 + 3D 多姿态角色 + 脚底启动按钮 */}
        <section className={`home-char-col${isLaunching || launchErr || running ? ' wide' : ''}`}>
          {/* 头顶紧凑账户胶囊 + 下拉切换列表 */}
          <div
            className="card home-acc-pill"
            ref={accMenuRef}
            onWheel={e => cycleAccount(e.deltaY > 0 ? 1 : -1)}
            title={app.accounts.length > 1 ? t('home.wheelAccHint') : undefined}
          >
            <button
              type="button"
              className="home-acc-pill-main"
              aria-expanded={openMenu === 'account'}
              aria-haspopup="listbox"
              onClick={() => setOpenMenu(m => (m === 'account' ? null : 'account'))}
            >
              <PlayerHead
                skin={acc?.skin ?? 'steve'}
                name={accountSkin ? undefined : (acc?.kind === 'microsoft' ? acc.name : undefined)}
                texture={accountSkin?.dataUrl}
                size={26}
              />
              <span className="home-acc-pill-name">{acc?.name ?? t('home.notLoggedIn')}</span>
              {acc?.kind === 'microsoft' && <span className="chip info">{t('home.accMs')}</span>}
              {acc?.kind === 'offline' && <span className="chip outline">{t('home.accOffline')}</span>}
              {acc?.kind === 'authlib' && <span className="chip primary">{acc.server || t('acc.authlibTab')}</span>}
              <Icon name="chevron-down" size={13} className={`home-picker-caret${openMenu === 'account' ? ' open' : ''}`} />
            </button>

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
                  <Icon name="refresh" size={13} />
                </button>
              )}
              <button
                type="button"
                className="iconbtn"
                title={t('common.manage')}
                aria-label={t('common.manage')}
                onClick={() => app.go('accounts')}
              >
                <Icon name="settings" size={13} />
              </button>
            </div>

            {openMenu === 'account' && (
              <div className="home-popover home-popover-acc home-popover-down" role="listbox" aria-label={t('nav.accounts')}>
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

          {/* 3D 角色皮肤舞台（多姿态平滑切换，点击换姿势） */}
          <div className="home-skin-hero">
            <Skin3D
              mode="poses"
              skin={acc?.skin ?? 'steve'}
              name={accountSkin ? undefined : (acc?.kind === 'microsoft' ? acc.name : undefined)}
              texture={accountSkin?.dataUrl}
              slim={accountSkin ? accountSkin.slim : acc?.skin === 'alex'}
              width={220}
              height={292}
            />
          </div>

          {/* 脚底启动游戏主按钮与状态区 */}
          <div className="home-launch-wrap">
            {!running && !isLaunching && inst.installed === false && (
              <button type="button" className="btn primary launch-btn home-launch-shadow" onClick={() => app.installGame(inst.id)}>
                <Icon name="download" />{t('home.installFiles')}
              </button>
            )}
            {!running && !isLaunching && inst.installed !== false && (
              <button type="button" className="btn primary launch-btn home-launch-shadow" onClick={() => app.startLaunch()}>
                <Icon name="play" />{t('home.launchGame')}
              </button>
            )}
            {isLaunching && lp && (
              <div className="card launch-panel" role="status" aria-live="polite">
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
              <div className="card launch-err-banner" role="alert">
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
              <div className="card home-run-card">
                <div className="run-row">
                  <span className="run-pill"><span className="dot" />{t('home.runningPill')} <span className="num">{mmss}</span></span>
                  <button type="button" className="btn danger-soft launch-btn" onClick={app.stopLaunch}><Icon name="stop" />{t('home.stopGame')}</button>
                </div>
                <div className="log-ticker">{lastLog}</div>
              </div>
            )}
          </div>
        </section>

        {/* 右侧：弧形轮盘式实例选择器 */}
        <section className="home-wheel-col">
          <InstanceWheel
            instances={app.instances}
            current={inst}
            onSelect={id => app.setCurrentId(id)}
            menuOpen={openMenu === 'instance'}
            onToggleMenu={() => setOpenMenu(m => (m === 'instance' ? null : 'instance'))}
            onCloseMenu={() => setOpenMenu(null)}
            menuRef={instMenuRef}
          />
        </section>
      </div>

      {/* 仅在有进行中下载时浮现的紧凑进度条 */}
      {activeDls.length > 0 && (
        <button type="button" className="card home-dl-strip home-dl-float" onClick={() => app.go('downloads')}>
          <Icon name="download" size={14} />
          <span className="home-dl-name">{activeDls[0].name}</span>
          {activeDls.length > 1 && <span className="chip outline num">+{activeDls.length - 1}</span>}
          <span className="progress home-dl-bar"><i style={{ width: `${activeDls[0].progress}%` }} /></span>
          <span className="home-dl-pct num">{Math.floor(activeDls[0].progress)}%</span>
          <Icon name="chevron-right" size={13} className="recent-arrow" />
        </button>
      )}
    </div>
  )
}
