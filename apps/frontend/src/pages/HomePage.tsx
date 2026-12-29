/* 首页：左侧 3D 多姿态角色启动台 + 右侧弧形轮盘实例选择器 */
import React, { useEffect, useRef, useState } from 'react'
import { useAccounts, useDownloads, useInstances, useLaunch, useSettings, useUi } from '../store/AppStore'
import { Icon, Empty, PlayerHead, AccountHead, Skin3D, useAccountSkinState } from '../components/Primitives'
import { refreshMsAccount, refreshYggdrasilAccount } from '../api/desktop'
import { InstanceWheel } from './home/InstanceWheel'
import { NewsPanel } from './home/NewsPanel'

export default function Home() {
  const ui = useUi()
  const { settings, t, wallpaperList, nextWallpaper } = useSettings()
  const { instances, currentId, setCurrentId } = useInstances()
  const { accounts, currentAccId, setCurrentAccId, refreshAccounts } = useAccounts()
  const { downloads, installGame } = useDownloads()
  const { launchProgress, dLaunch, liveLogs, startLaunch, stopLaunch, cancelCurrentLaunch, repairAndRelaunch, dismissLaunchError } = useLaunch()
  const inst = instances.find(i => i.id === currentId) ?? instances[0]
  const acc = accounts.find(a => a.id === currentAccId) ?? accounts[0]
  const { skin: accountSkin, loading: skinLoading } = useAccountSkinState(acc)

  const [openMenu, setOpenMenu] = useState<'instance' | 'account' | null>(null)
  const [showNews, setShowNews] = useState(false)
  const viewportRef = useRef<HTMLDivElement>(null)
  const showNewsRef = useRef(showNews)
  showNewsRef.current = showNews
  const isLaunchingRef = useRef(false)
  const instMenuRef = useRef<HTMLDivElement>(null)
  const accMenuRef = useRef<HTMLDivElement>(null)
  const openMenuRef = useRef(openMenu)
  openMenuRef.current = openMenu

  // 账户切换动画方向与防抖状态
  const [accAnim, setAccAnim] = useState<{ dir: 1 | -1; seq: number }>({ dir: 1, seq: 0 })
  const prevAccIdRef = useRef<string | undefined>(acc?.id)
  const pendingAccDirRef = useRef<1 | -1 | null>(null)
  const accountsRef = useRef(accounts)
  accountsRef.current = accounts
  const accIdRef = useRef(acc?.id)
  accIdRef.current = acc?.id
  const setAccIdRef = useRef(setCurrentAccId)
  setAccIdRef.current = setCurrentAccId

  useEffect(() => {
    if (acc?.id && prevAccIdRef.current && acc.id !== prevAccIdRef.current) {
      const dir = pendingAccDirRef.current ?? 1
      pendingAccDirRef.current = null
      setAccAnim(prev => ({ dir, seq: prev.seq + 1 }))
    }
    prevAccIdRef.current = acc?.id
  }, [acc?.id])

  // 启动区高度平滑过渡（避免点击启动/进入运行态时 3D 角色生硬跳动）
  const launchInnerRef = useRef<HTMLDivElement>(null)
  const [launchHeight, setLaunchHeight] = useState<number | null>(null)
  const [heightAnimReady, setHeightAnimReady] = useState(false)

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

  // 账户胶囊滚轮切换（带防抖与方向记录，避免触控板/高速滚轮连跳）
  useEffect(() => {
    const el = accMenuRef.current
    if (!el) return
    let accum = 0
    let lastEvent = 0
    let lockedUntil = 0
    const onWheel = (e: WheelEvent) => {
      if (openMenuRef.current !== null || accountsRef.current.length < 2) return
      if (Math.abs(e.deltaY) < 2 || Math.abs(e.deltaY) < Math.abs(e.deltaX)) return
      e.preventDefault()

      const now = performance.now()
      if (now - lastEvent > 200) accum = 0
      lastEvent = now

      const isDiscrete = e.deltaMode !== 0 || Math.abs(e.deltaY) >= 48
      let dir: 1 | -1 | 0 = 0
      if (isDiscrete) {
        if (now < lockedUntil) return
        dir = e.deltaY > 0 ? 1 : -1
        lockedUntil = now + 180
        accum = 0
      } else {
        accum += e.deltaY
        if (Math.abs(accum) >= 48) {
          dir = accum > 0 ? 1 : -1
          accum = 0
          lockedUntil = now + 180
        }
      }
      if (dir === 0) return

      const list = accountsRef.current
      const idx = list.findIndex(a => a.id === accIdRef.current)
      const next = list[(idx + dir + list.length) % list.length]
      pendingAccDirRef.current = dir
      setAccIdRef.current(next.id)
    }
    el.addEventListener('wheel', onWheel, { passive: false })
    return () => el.removeEventListener('wheel', onWheel)
  }, [inst?.id])

  useEffect(() => {
    const inner = launchInnerRef.current
    if (!inner || typeof ResizeObserver === 'undefined') return
    const measure = () => {
      const h = Math.ceil(inner.getBoundingClientRect().height)
      if (h > 0) setLaunchHeight(prev => (prev === h ? prev : h))
    }
    measure()
    const raf = requestAnimationFrame(() => setHeightAnimReady(true))
    const ro = new ResizeObserver(measure)
    ro.observe(inner)
    return () => {
      cancelAnimationFrame(raf)
      ro.disconnect()
    }
  }, [inst?.id])

  const activeDls = downloads.filter(d => d.status === 'downloading')
  const lp = launchProgress?.instanceId === inst?.id ? launchProgress : null
  const isLaunching = !!lp?.active
  isLaunchingRef.current = isLaunching

  useEffect(() => {
    if (isLaunching) {
      setOpenMenu(null)
      setShowNews(false)
    }
  }, [isLaunching])

  // 主页空白区域向下滚轮平滑切入新闻页（跳过已被账户胶囊/实例轮盘消费的事件）
  useEffect(() => {
    const el = viewportRef.current
    if (!el) return
    let accum = 0
    let lastAt = 0
    const onWheel = (e: WheelEvent) => {
      if (e.defaultPrevented || showNewsRef.current || openMenuRef.current !== null || isLaunchingRef.current) {
        accum = 0
        return
      }
      if (e.deltaY <= 0 || Math.abs(e.deltaY) < Math.abs(e.deltaX)) {
        accum = 0
        return
      }
      const now = performance.now()
      if (now - lastAt > 240) accum = 0
      lastAt = now
      accum += e.deltaY
      if (accum >= 70) {
        e.preventDefault()
        accum = 0
        setShowNews(true)
      }
    }
    el.addEventListener('wheel', onWheel, { passive: false })
    return () => el.removeEventListener('wheel', onWheel)
  }, [inst?.id])
  const launchErr = lp && !lp.active ? lp.error : undefined
  const running = !isLaunching && dLaunch.instanceId === inst?.id && !!inst
  const launchMode = running
    ? 'running'
    : isLaunching
      ? 'launching'
      : launchErr
        ? 'error'
        : inst?.installed === false
          ? 'install'
          : 'idle'
  const runStart = dLaunch.startedAt
  const runSeconds = running && runStart > 0 ? Math.max(0, Math.floor((Date.now() - runStart) / 1000)) : 0
  const mmss = `${String(Math.floor(runSeconds / 60)).padStart(2, '0')}:${String(runSeconds % 60).padStart(2, '0')}`
  const instLogs = inst ? (liveLogs[inst.id] ?? []) : []
  const latestLine = [...instLogs].reverse().find(l => l.trim() && !l.startsWith('[Pomelo]'))
  const lastLog = running ? (latestLine || t('home.runningLog', { pid: dLaunch.pid ?? '—' })) : ''

  if (!inst) {
    return (
      <div className="home home-empty-wrap">
        <div className="card">
          <Empty
            icon="grid"
            title={t('home.emptyTitle')}
            hint={t('home.emptyHint')}
            action={<button className="btn primary sm" onClick={() => ui.openModal({ type: 'new-instance' })}><Icon name="plus" size={14} />{t('home.newInstance')}</button>}
          />
        </div>
      </div>
    )
  }

  return (
    <div className="home-viewport" ref={viewportRef}>
      <div className={`home-slides${showNews ? ' show-news' : ''}`}>
        <div className="home-slide">
          <div className="home">
            <div className="home-layout">
        {/* 左侧：头顶账户信息 + 3D 多姿态角色 + 脚底启动按钮 */}
        <section className={`home-char-col${isLaunching || launchErr || running ? ' wide' : ''}`}>
          {/* 头顶紧凑账户胶囊 + 下拉切换列表 */}
          <div
            className="card home-acc-pill"
            ref={accMenuRef}
            title={accounts.length > 1 ? t('home.wheelAccHint') : undefined}
          >
            <button
              type="button"
              className="home-acc-pill-main"
              aria-expanded={openMenu === 'account'}
              aria-haspopup="listbox"
              onClick={() => setOpenMenu(m => (m === 'account' ? null : 'account'))}
            >
              <span className="home-acc-slot">
                <span
                  key={`${acc?.id ?? 'none'}-${accAnim.seq}`}
                  className={`home-acc-identity${accAnim.seq > 0 ? (accAnim.dir > 0 ? ' acc-slide-next' : ' acc-slide-prev') : ''}`}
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
                </span>
              </span>
              <Icon name="chevron-down" size={13} className={`home-picker-caret${openMenu === 'account' ? ' open' : ''}`} />
            </button>

            <div className="home-acc-ops">
              {(acc?.kind === 'microsoft' || acc?.kind === 'authlib') && (
                <button
                  type="button"
                  className="iconbtn"
                  title={t('home.refreshMs')}
                  aria-label={t('home.refreshMs')}
                  onClick={() => {
                    const req = acc.kind === 'microsoft' ? refreshMsAccount(acc.id) : refreshYggdrasilAccount(acc.id)
                    req
                      .then(() => { refreshAccounts(); ui.toast(t('home.msRefreshed'), 'success') })
                      .catch(e => ui.toast(t('home.refreshFailed', { err: String(e) }), 'danger'))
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
                onClick={() => ui.go('accounts')}
              >
                <Icon name="settings" size={13} />
              </button>
            </div>

            {openMenu === 'account' && (
              <div className="home-popover home-popover-acc home-popover-down" role="listbox" aria-label={t('nav.accounts')}>
                <div className="home-popover-list">
                  {accounts.map(item => {
                    const active = item.id === acc?.id
                    return (
                      <button
                        key={item.id}
                        type="button"
                        role="option"
                        aria-selected={active}
                        className={`home-popover-item${active ? ' active' : ''}`}
                        onClick={() => {
                          setCurrentAccId(item.id)
                          setOpenMenu(null)
                        }}
                      >
                        <AccountHead account={item} size={28} />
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
                    onClick={() => { setOpenMenu(null); ui.go('accounts') }}
                  >
                    {t('common.manage')} <Icon name="chevron-right" size={13} />
                  </button>
                </div>
              </div>
            )}
          </div>

          {/* 3D 角色皮肤舞台（多姿态平滑切换，点击换姿势；启动时切入欢呼→小跑出发姿态与脚底光环） */}
          <div className={`home-skin-hero${isLaunching || running ? ' compact' : ''}${isLaunching ? ' launching' : ''}`}>
            <span className="home-skin-halo" aria-hidden="true" />
            <div className={accAnim.seq > 0 ? (accAnim.seq % 2 === 1 ? 'home-skin-swap-a' : 'home-skin-swap-b') : undefined}>
              <Skin3D
                mode="poses"
                skin={acc?.skin ?? 'steve'}
                name={accountSkin ? undefined : (acc?.kind === 'microsoft' ? acc.name : undefined)}
                texture={accountSkin?.dataUrl}
                slim={accountSkin ? accountSkin.slim : (acc?.kind === 'offline' ? acc.skin === 'alex' : undefined)}
                loading={skinLoading || !acc}
                launching={isLaunching}
                width={220}
                height={292}
              />
            </div>
          </div>

          {/* 脚底启动游戏主按钮与状态区（高度与宽度双维度平滑过渡） */}
          <div
            className={`home-launch-wrap${heightAnimReady ? ' animated' : ''}`}
            style={launchHeight !== null ? { height: `${launchHeight}px` } : undefined}
          >
            <div ref={launchInnerRef} className="home-launch-inner">
              <div key={launchMode} className="home-launch-stage">
                {!running && !isLaunching && inst.installed === false && (
                  <button type="button" className="btn primary launch-btn home-launch-shadow" onClick={() => installGame(inst.id)}>
                    <Icon name="download" />{t('home.installFiles')}
                  </button>
                )}
                {!running && !isLaunching && inst.installed !== false && (
                  <button type="button" className="btn primary launch-btn home-launch-shadow" onClick={() => startLaunch()}>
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
                      <button type="button" className="btn ghost sm" onClick={cancelCurrentLaunch}>{t('common.cancel')}</button>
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
                      <button type="button" className="btn soft sm" onClick={() => repairAndRelaunch(inst.id)}>{t('launch.repairRetry')}</button>
                      <button type="button" className="iconbtn" aria-label={t('common.close')} onClick={dismissLaunchError}><Icon name="x" size={14} /></button>
                    </div>
                  </div>
                )}
                {running && (
                  <div className="card home-run-card">
                    <div className="run-row">
                      <span className="run-pill"><span className="dot" />{t('home.runningPill')} <span className="num">{mmss}</span></span>
                      <button type="button" className="btn danger-soft launch-btn" onClick={stopLaunch}><Icon name="stop" />{t('home.stopGame')}</button>
                    </div>
                    <div className="log-ticker">{lastLog}</div>
                  </div>
                )}
              </div>
            </div>
          </div>
        </section>

        {/* 右侧：弧形轮盘式实例选择器（启动中自动收起锁定并向角色侧微拢） */}
        <section className="home-wheel-col">
          <InstanceWheel
            instances={instances}
            current={inst}
            onSelect={id => setCurrentId(id)}
            menuOpen={openMenu === 'instance'}
            onToggleMenu={() => setOpenMenu(m => (m === 'instance' ? null : 'instance'))}
            onCloseMenu={() => setOpenMenu(null)}
            menuRef={instMenuRef}
            launching={isLaunching}
            launchStatusText={lp?.message || t('launch.launchingTitle', { name: inst.name })}
          />
        </section>
      </div>

      {/* 仅在有进行中下载时浮现的紧凑进度条 */}
      {activeDls.length > 0 && (
        <button type="button" className="card home-dl-strip home-dl-float" onClick={() => ui.go('downloads')}>
          <Icon name="download" size={14} />
          <span className="home-dl-name">{activeDls[0].name}</span>
          {activeDls.length > 1 && <span className="chip outline num">+{activeDls.length - 1}</span>}
          <span className="progress home-dl-bar"><i style={{ width: `${activeDls[0].progress}%` }} /></span>
          <span className="home-dl-pct num">{Math.floor(activeDls[0].progress)}%</span>
          <Icon name="chevron-right" size={13} className="recent-arrow" />
        </button>
      )}

      {/* 多背景图轮换时，右下角常驻轻量「下一张背景」小图标按钮 */}
      {settings.wallpaperMode === 'custom' && wallpaperList.length > 1 && (
        <button
          type="button"
          className="home-wp-next"
          title={t('set.wpNext')}
          aria-label={t('set.wpNext')}
          onClick={() => void nextWallpaper()}
        >
          <Icon name="refresh" size={14} />
        </button>
      )}

      {/* 主页底部浅色呼吸小箭头：点击或向下滚轮进入新闻中心 */}
      <button
        type="button"
        className={`home-slide-cue down${isLaunching ? ' hidden' : ''}`}
        title={t('news.enterCue')}
        aria-label={t('news.enterCue')}
        onClick={() => setShowNews(true)}
      >
        <span>{t('news.enterCue')}</span>
        <Icon name="chevron-down" size={15} />
      </button>
          </div>
        </div>

        <div className="home-slide">
          <NewsPanel active={showNews} onBackHome={() => setShowNews(false)} />
        </div>
      </div>
    </div>
  )
}
