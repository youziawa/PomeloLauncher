/* 首页：启动台布局 */
import React, { useEffect, useRef, useState } from 'react'
import { useApp } from '../store'
import { Icon, InstanceIcon, Skin3D, LoaderChip, Empty, TagDot, useAccountSkin } from '../ui'
import { TIPS, formatPlayTime, isolationLabel } from '../types'
import { openInstanceDir, refreshMsAccount } from '../desktop'

export default function Home() {
  const app = useApp()
  const inst = app.instances.find(i => i.id === app.currentId) ?? app.instances[0]
  const acc = app.accounts.find(a => a.id === app.currentAccId) ?? app.accounts[0]
  const accountSkin = useAccountSkin(acc)
  const [tipIdx, setTipIdx] = useState(0)
  useEffect(() => {
    const t = setInterval(() => setTipIdx(i => (i + 1) % TIPS.length), 9000)
    return () => clearInterval(t)
  }, [])

  const [instDir, setInstDir] = useState<1 | -1>(1)
  const [instTick, setInstTick] = useState(0)
  const instWheelRef = useRef<HTMLDivElement>(null)
  const cycleInstance = (dir: number) => {
    if (app.instances.length < 2 || !inst) return
    const idx = app.instances.findIndex(i => i.id === inst.id)
    const next = app.instances[(idx + dir + app.instances.length) % app.instances.length]
    setInstDir(dir > 0 ? 1 : -1)
    setInstTick(n => n + 1)
    app.setCurrentId(next.id)
  }
  useEffect(() => {
    const el = instWheelRef.current
    if (!el) return
    let lockedUntil = 0
    const onWheel = (e: WheelEvent) => {
      if (app.instances.length < 2) return
      if (Math.abs(e.deltaY) < 4 || Math.abs(e.deltaY) < Math.abs(e.deltaX)) return
      e.preventDefault()
      const now = Date.now()
      if (now < lockedUntil) return
      lockedUntil = now + 260
      cycleInstance(e.deltaY > 0 ? 1 : -1)
    }
    el.addEventListener('wheel', onWheel, { passive: false })
    return () => el.removeEventListener('wheel', onWheel)
  })
  const cycleAccount = (dir: number) => {
    if (app.accounts.length < 2) return
    const idx = app.accounts.findIndex(a => a.id === acc?.id)
    const next = app.accounts[(idx + dir + app.accounts.length) % app.accounts.length]
    app.setCurrentAccId(next.id)
  }

  const activeDls = app.downloads.filter(d => d.status === 'downloading')
  const running = app.dLaunch.instanceId === inst?.id && !!inst
  const runStart = app.dLaunch.startedAt
  const runSeconds = running && runStart > 0 ? Math.max(0, Math.floor((Date.now() - runStart) / 1000)) : 0
  const mmss = `${String(Math.floor(runSeconds / 60)).padStart(2, '0')}:${String(runSeconds % 60).padStart(2, '0')}`
  const lastLog = running ? `游戏进程运行中（PID ${app.dLaunch.pid ?? '—'}）· 详细日志见实例「日志」页` : ''
  const recent = app.instances.filter(i => i.id !== inst?.id).slice(0, 3)

  if (!inst) {
    return (
      <div className="card">
        <Empty
          icon="grid"
          title="还没有实例"
          hint="新建实例后可以安装并启动。"
          action={<button className="btn primary sm" onClick={() => app.openModal({ type: 'new-instance' })}><Icon name="plus" size={14} />新建实例</button>}
        />
      </div>
    )
  }

  return (
    <div className="home">
      <div className="hero-grid">
        {/* 主启动面板 */}
        <section className="card hero-instance">
          <div className="hero-inst-top" ref={instWheelRef} title="滚动滚轮可快速切换实例">
            <div key={`${inst.id}-${instTick}`} className={`hero-inst-swap${instTick ? (instDir > 0 ? ' swap-next' : ' swap-prev') : ''}`}>
              <InstanceIcon kind={inst.icon} version={inst.mcVersion} size="lg" instanceId={inst.id} hasCustomIcon={inst.hasCustomIcon} />
              <div className="meta">
                <div className="name" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                  <TagDot tag={inst.tag} />
                  <span>{inst.name}</span>
                  {inst.favorite && <span title="已收藏" style={{ color: 'var(--warning)', fontSize: '0.95rem' }}>★</span>}
                </div>
                <div className="chips">
                  <span className="chip outline num">{inst.mcVersion}</span>
                  <LoaderChip loader={inst.loader} version={inst.loaderVersion} />
                  {inst.modsCount > 0 && <span className="chip num">{inst.modsCount} 个模组</span>}
                  {inst.installed === false && <span className="chip accent">待安装</span>}
                </div>
                {(inst.lastPlayed || formatPlayTime(inst.playTimeSecs)) && (
                  <div className="facts">
                    {inst.lastPlayed && <span>上次游玩：{inst.lastPlayed}</span>}
                    {formatPlayTime(inst.playTimeSecs) && <span className="num">累计 {formatPlayTime(inst.playTimeSecs)}</span>}
                  </div>
                )}
                {(() => {
                  const eff = app.resolveInstanceDisplay(inst)
                  return (
                    <div className="hero-inst-config">
                      <span className="chip outline">{eff.javaLabel}</span>
                      <span className="chip outline num">内存 {eff.autoMemory ? '自动 ' : ''}{(eff.memoryMB / 1024).toFixed(1)} GiB</span>
                      <span className="chip outline">{eff.usesGlobal ? '全局设置' : isolationLabel(inst.isolation)}</span>
                    </div>
                  )
                })()}
              </div>
            </div>
            <div className="inst-ops">
              <button className="btn ghost sm" onClick={() => app.go('instances')}><Icon name="grid" size={14} />切换</button>
              <button className="btn quiet sm" onClick={() => { app.openDetail(inst.id); app.go('instances') }}><Icon name="file" size={14} />详情</button>
              <button className="btn quiet sm" onClick={() => {
                openInstanceDir(inst.id).catch(e => app.toast(String(e), 'danger'))
              }}><Icon name="folder" size={14} />目录</button>
            </div>
          </div>

          {/* 启动区：常驻卡片底部，状态就地切换 */}
          <div className="hero-launch">
            {!running && inst.installed === false && (
              <button className="btn primary launch-btn" onClick={() => app.installGame(inst.id)}>
                <Icon name="download" />安装游戏文件
              </button>
            )}
            {!running && inst.installed !== false && (
              <button className="btn primary launch-btn" onClick={() => app.startLaunch()}>
                <Icon name="play" />启动游戏
              </button>
            )}
            {running && (
              <>
                <div className="run-row">
                  <span className="run-pill"><span className="dot" />游戏运行中 <span className="num">{mmss}</span></span>
                  <button className="btn danger-soft launch-btn" onClick={app.stopLaunch}><Icon name="stop" />结束游戏</button>
                </div>
                <div className="log-ticker">{lastLog}</div>
              </>
            )}
            <div className="launch-sub">
              <Icon name="shield" size={14} />
              <span>
                {inst.installed === false
                  ? '游戏文件未安装 · 安装需由你确认发起'
                  : `${acc?.kind === 'microsoft' ? 'Microsoft 正版' : acc?.kind === 'authlib' ? '外置登录' : acc ? '离线账户' : '还没有账户'} · ${inst.java} · 内存 ${inst.memoryMB / 1024} GB`}
              </span>
            </div>
          </div>
        </section>

        {/* 账户档案卡 */}
        <aside className="card hero-account">
          <div className="acc-card-head">
            <span>当前账户</span>
            <div style={{ display: 'flex', gap: 4 }}>
              {acc?.kind === 'microsoft' && (
                <button className="btn quiet sm" title="刷新微软登录令牌" onClick={() => {
                  refreshMsAccount(acc.id)
                    .then(() => { app.refreshAccounts(); app.toast('微软令牌已刷新', 'success') })
                    .catch(e => app.toast(`刷新失败：${String(e)}`, 'danger'))
                }}><Icon name="refresh" size={13} />刷新</button>
              )}
              <button className="btn quiet sm" onClick={() => app.go('accounts')}>管理</button>
            </div>
          </div>
          <div className="acc-skin" onWheel={e => cycleAccount(e.deltaY > 0 ? 1 : -1)} title="滚动滚轮可快速切换账户">
            <Skin3D skin={acc?.skin ?? 'steve'} name={accountSkin ? undefined : (acc?.kind === 'microsoft' ? acc.name : undefined)} texture={accountSkin?.dataUrl} slim={accountSkin?.slim} width={128} height={168} />
          </div>
          <div className="acc-name">{acc?.name ?? '未登录'}</div>
          <div className="acc-kind">
            {acc?.kind === 'microsoft' && <span className="chip info">Microsoft 正版</span>}
            {acc?.kind === 'offline' && <span className="chip outline">离线账户</span>}
            {acc?.kind === 'authlib' && <span className="chip primary">{acc.server} · 外置登录</span>}
          </div>
          <div className="acc-switch">
            <button className="iconbtn" onClick={() => cycleAccount(-1)} aria-label="上一个账户"><Icon name="chevron-left" /></button>
            <button className="btn soft sm" onClick={() => cycleAccount(1)}>切换账户</button>
            <button className="iconbtn" onClick={() => cycleAccount(1)} aria-label="下一个账户"><Icon name="chevron-right" /></button>
          </div>
        </aside>
      </div>

      {/* 其他实例 */}
      <section className="home-section">
        <div className="section-head">
          <h3>其他实例</h3>
          <button className="btn quiet sm" onClick={() => app.go('instances')}>全部实例 <Icon name="chevron-right" size={14} /></button>
        </div>
        <div className="recent-row">
          {recent.length === 0 ? (
            <div className="card" style={{ gridColumn: '1 / -1' }}>
              <Empty icon="grid" title="还没有其他实例" hint="新建实例后会出现在这里" action={<button className="btn soft sm" onClick={() => app.openModal({ type: 'new-instance' })}>新建实例</button>} />
            </div>
          ) : recent.map(i => (
            <button key={i.id} className="recent-card" onClick={() => app.setCurrentId(i.id)}>
              <InstanceIcon kind={i.icon} version={i.mcVersion} size="sm" instanceId={i.id} hasCustomIcon={i.hasCustomIcon} />
              <span className="recent-txt">
                <span className="t">{i.name}</span><br />
                <span className="s num">{i.lastPlayed ? `${i.mcVersion} · ${i.lastPlayed}` : i.mcVersion}</span>
              </span>
              <Icon name="chevron-right" size={15} className="recent-arrow" />
            </button>
          ))}
        </div>
      </section>

      {/* 下载摘要 + 小贴士 */}
      <div className="home-bottom">
        <section className="card dl-mini">
          <div className="mini-head">
            <h4>下载进行中 {activeDls.length > 0 && <span className="num muted small">（{activeDls.length}）</span>}</h4>
            <button className="btn quiet sm" onClick={() => app.go('downloads')}>打开下载页 <Icon name="chevron-right" size={13} /></button>
          </div>
          {activeDls.length === 0 ? (
            <p className="mini-empty">当前没有进行中的下载。安装游戏文件或整合包时，任务会出现在这里。</p>
          ) : activeDls.slice(0, 2).map(d => (
            <div key={d.id} className="dl-mini-row">
              <span className="nm">{d.name}</span>
              <span className="pg"><span className="progress"><i style={{ width: `${d.progress}%` }} /></span></span>
              <span className="pc num">{Math.floor(d.progress)}%</span>
            </div>
          ))}
        </section>
        <section className="card tip-mini">
          <div className="mini-head"><h4><Icon name="zap" size={14} /> 柚子小贴士</h4></div>
          <p className="tip-text">{TIPS[tipIdx]}</p>
          <div className="tip-links">
            <button className="btn ghost sm" onClick={() => app.go('resources')}><Icon name="package" size={13} />资源中心</button>
            <button className="btn quiet sm" onClick={() => app.go('settings')}><Icon name="palette" size={13} />个性化设置</button>
          </div>
        </section>
      </div>
    </div>
  )
}
