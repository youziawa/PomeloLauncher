/* 主页右侧：弧形轮盘式实例选择器（支持滚轮、点击与最短路径快速转至目标） */
import React, { useEffect, useRef, useState } from 'react'
import { useSettings, useUi } from '../../store/AppStore'
import { Icon, InstanceIcon, LoaderChip, TagDot } from '../../components/Primitives'
import { openInstanceDir } from '../../api/desktop'
import { shouldShowMcVersionBadge } from '../../utils/mcVersion'
import type { Instance } from '../../types'

interface InstanceWheelProps {
  instances: Instance[]
  current: Instance
  onSelect: (id: string) => void
  menuOpen: boolean
  onToggleMenu: () => void
  onCloseMenu: () => void
  menuRef: React.RefObject<HTMLDivElement>
  launching?: boolean
  launchStatusText?: string
}

function mod(n: number, m: number) {
  return ((n % m) + m) % m
}

function shortestWrappedDelta(fromIdx: number, toIdx: number, count: number) {
  let diff = mod(toIdx - fromIdx, count)
  if (diff > count / 2) diff -= count
  return diff
}

export function InstanceWheel({
  instances,
  current,
  onSelect,
  menuOpen,
  onToggleMenu,
  onCloseMenu,
  menuRef,
  launching = false,
  launchStatusText,
}: InstanceWheelProps) {
  const { settings, t } = useSettings()
  const { openDetail, openModal, go, toast } = useUi()
  const count = instances.length
  const currentIdx = Math.max(0, instances.findIndex(i => i.id === current.id))

  const [hovered, setHovered] = useState(false)
  const [spinReveal, setSpinReveal] = useState(false)
  const [frame, setFrame] = useState(() => ({ pos: currentIdx, expand: 0 }))

  const targetPosRef = useRef(currentIdx)
  const displayPosRef = useRef(currentIdx)
  const velPosRef = useRef(0)
  const targetExpandRef = useRef(0)
  const expandRef = useRef(0)
  const velExpandRef = useRef(0)
  const rafRef = useRef<number | null>(null)
  const leaveTimerRef = useRef<number | null>(null)
  const revealTimerRef = useRef<number | null>(null)
  const wheelBoxRef = useRef<HTMLDivElement>(null)

  const menuOpenRef = useRef(menuOpen)
  menuOpenRef.current = menuOpen
  const countRef = useRef(count)
  countRef.current = count
  const instancesRef = useRef(instances)
  instancesRef.current = instances
  const onSelectRef = useRef(onSelect)
  onSelectRef.current = onSelect
  const motionRef = useRef(settings.motion)
  motionRef.current = settings.motion
  const launchingRef = useRef(launching)
  launchingRef.current = launching

  const shouldExpand = !launching && count > 1 && (hovered || menuOpen || spinReveal)

  const startAnimate = () => {
    if (!motionRef.current) {
      displayPosRef.current = targetPosRef.current
      velPosRef.current = 0
      expandRef.current = targetExpandRef.current
      velExpandRef.current = 0
      setFrame({ pos: displayPosRef.current, expand: expandRef.current })
      return
    }
    if (rafRef.current !== null) return
    let last = performance.now()
    const tick = (now: number) => {
      const dt = Math.min(0.033, Math.max(0.001, (now - last) / 1000))
      last = now

      // 临界阻尼弹簧：平滑起步加速 + 丝滑收尾无生硬停顿
      const posDiff = displayPosRef.current - targetPosRef.current
      const kPos = Math.abs(posDiff) > 1.6 ? 225 : 175
      const cPos = 2 * Math.sqrt(kPos)
      const accPos = -kPos * posDiff - cPos * velPosRef.current
      velPosRef.current += accPos * dt
      displayPosRef.current += velPosRef.current * dt

      const expDiff = expandRef.current - targetExpandRef.current
      const kExp = targetExpandRef.current > expandRef.current ? 155 : 125
      const cExp = 2 * Math.sqrt(kExp)
      const accExp = -kExp * expDiff - cExp * velExpandRef.current
      velExpandRef.current += accExp * dt
      expandRef.current = Math.max(0, Math.min(1, expandRef.current + velExpandRef.current * dt))

      const posSettled = Math.abs(displayPosRef.current - targetPosRef.current) < 0.0012 && Math.abs(velPosRef.current) < 0.006
      const expSettled = Math.abs(expandRef.current - targetExpandRef.current) < 0.0012 && Math.abs(velExpandRef.current) < 0.006

      if (posSettled) {
        displayPosRef.current = targetPosRef.current
        velPosRef.current = 0
      }
      if (expSettled) {
        expandRef.current = targetExpandRef.current
        velExpandRef.current = 0
      }

      setFrame({ pos: displayPosRef.current, expand: expandRef.current })

      if (posSettled && expSettled) {
        rafRef.current = null
        return
      }
      rafRef.current = requestAnimationFrame(tick)
    }
    rafRef.current = requestAnimationFrame(tick)
  }
  const startAnimateRef = useRef(startAnimate)
  startAnimateRef.current = startAnimate

  // 悬停/菜单/手动跳选状态变化时驱动轮盘平滑展开或收起
  useEffect(() => {
    const next = shouldExpand ? 1 : 0
    if (targetExpandRef.current !== next) {
      targetExpandRef.current = next
      startAnimateRef.current()
    }
  }, [shouldExpand])

  // 当外部 currentIdx 变化（例如从列表选中或首次加载）时，沿最短环形路径平滑转到目标
  useEffect(() => {
    if (count === 0) return
    const curTargetMod = mod(Math.round(targetPosRef.current), count)
    if (curTargetMod !== currentIdx) {
      const delta = count > 2
        ? shortestWrappedDelta(curTargetMod, currentIdx, count)
        : currentIdx - curTargetMod
      targetPosRef.current = Math.round(targetPosRef.current) + delta
      startAnimateRef.current()
    }
  }, [currentIdx, count])

  useEffect(() => {
    return () => {
      if (rafRef.current !== null) cancelAnimationFrame(rafRef.current)
      if (leaveTimerRef.current !== null) window.clearTimeout(leaveTimerRef.current)
      if (revealTimerRef.current !== null) window.clearTimeout(revealTimerRef.current)
    }
  }, [])

  const pulseReveal = (ms = 900) => {
    if (countRef.current < 2) return
    setSpinReveal(true)
    if (revealTimerRef.current !== null) window.clearTimeout(revealTimerRef.current)
    revealTimerRef.current = window.setTimeout(() => {
      revealTimerRef.current = null
      setSpinReveal(false)
    }, ms)
  }

  const spinBy = (delta: number) => {
    const n = countRef.current
    if (n < 2) return
    const nextPos = Math.round(targetPosRef.current) + delta
    if (n <= 2) {
      const clamped = Math.max(0, Math.min(n - 1, nextPos))
      if (clamped === Math.round(targetPosRef.current)) return
      targetPosRef.current = clamped
      startAnimateRef.current()
      onSelectRef.current(instancesRef.current[clamped].id)
      return
    }
    targetPosRef.current = nextPos
    startAnimateRef.current()
    const targetIdx = mod(nextPos, n)
    onSelectRef.current(instancesRef.current[targetIdx].id)
  }
  const spinByRef = useRef(spinBy)
  spinByRef.current = spinBy

  useEffect(() => {
    const el = wheelBoxRef.current
    if (!el) return
    let accum = 0
    let lastEvent = 0
    let lastStep = 0
    const onWheel = (e: WheelEvent) => {
      if (launchingRef.current || menuOpenRef.current || countRef.current < 2) return
      if (Math.abs(e.deltaY) < 2 || Math.abs(e.deltaY) < Math.abs(e.deltaX)) return
      e.preventDefault()

      // 滚轮滚动时立即确保轮盘展开
      if (targetExpandRef.current !== 1) {
        targetExpandRef.current = 1
        startAnimateRef.current()
      }

      const now = performance.now()
      if (now - lastEvent > 180) accum = 0
      lastEvent = now

      // 区分普通鼠标滚轮（离散刻度，快速连滚不吞事件）与触控板（累计阈值）
      const isDiscrete = e.deltaMode !== 0 || Math.abs(e.deltaY) >= 48
      if (isDiscrete) {
        if (now - lastStep < 52) return
        lastStep = now
        accum = 0
        spinByRef.current(e.deltaY > 0 ? 1 : -1)
      } else {
        accum += e.deltaY
        if (Math.abs(accum) >= 44) {
          const dir = accum > 0 ? 1 : -1
          accum = 0
          lastStep = now
          spinByRef.current(dir)
        }
      }
    }
    el.addEventListener('wheel', onWheel, { passive: false })
    return () => el.removeEventListener('wheel', onWheel)
  }, [])

  const jumpToInstance = (targetId: string) => {
    const idx = instances.findIndex(i => i.id === targetId)
    if (idx < 0) return
    onCloseMenu()
    if (count < 2) return
    const curMod = mod(Math.round(targetPosRef.current), count)
    const delta = count > 2
      ? shortestWrappedDelta(curMod, idx, count)
      : idx - curMod
    if (delta !== 0) {
      pulseReveal(950)
      targetPosRef.current = Math.round(targetPosRef.current) + delta
      startAnimateRef.current()
    }
    onSelect(targetId)
  }

  const handleMouseEnter = () => {
    if (leaveTimerRef.current !== null) {
      window.clearTimeout(leaveTimerRef.current)
      leaveTimerRef.current = null
    }
    if (count > 1) setHovered(true)
  }

  const handleMouseLeave = () => {
    if (leaveTimerRef.current !== null) window.clearTimeout(leaveTimerRef.current)
    leaveTimerRef.current = window.setTimeout(() => {
      leaveTimerRef.current = null
      setHovered(false)
    }, 150)
  }

  const { pos: displayPos, expand } = frame

  // 计算当前可见槽位（最多前后 2 张；实例数少时不重复渲染）
  const centerSlot = Math.round(displayPos)
  const slots: number[] = []
  if (count <= 2) {
    for (let i = 0; i < count; i++) slots.push(i)
  } else {
    const span = count >= 5 ? 2 : 1
    for (let d = -span; d <= span; d++) slots.push(centerSlot + d)
  }

  return (
    <div
      className={`wheel-panel${shouldExpand ? ' expanded' : ''}${launching ? ' launching' : ''}`}
      ref={wheelBoxRef}
      onMouseEnter={handleMouseEnter}
      onMouseLeave={handleMouseLeave}
      title={!launching && count > 1 ? t('home.wheelInstHint') : undefined}
    >
      {/* 顶部右侧：手动完整列表选择 + 计数 */}
      <div className="wheel-toolbar">
        <div className="home-picker" ref={menuRef}>
          <button
            type="button"
            className={`btn ghost sm home-picker-trigger${menuOpen ? ' active' : ''}`}
            aria-expanded={menuOpen}
            aria-haspopup="listbox"
            onClick={onToggleMenu}
          >
            <Icon name="grid" size={13} />
            <span>{t('common.switch')}</span>
            <span className="home-picker-count num">{count}</span>
            <Icon name="chevron-down" size={13} className={`home-picker-caret${menuOpen ? ' open' : ''}`} />
          </button>

          {menuOpen && (
            <div className="home-popover home-popover-inst home-popover-down" role="listbox" aria-label={t('nav.instances')}>
              <div className="home-popover-list">
                {instances.map(item => {
                  const active = item.id === current.id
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
                      onClick={() => jumpToInstance(item.id)}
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
                  onClick={() => { onCloseMenu(); openModal({ type: 'new-instance' }) }}
                >
                  <Icon name="plus" size={13} />{t('home.newInstance')}
                </button>
                <button
                  type="button"
                  className="btn quiet sm"
                  onClick={() => { onCloseMenu(); go('instances') }}
                >
                  {t('home.allInstances')} <Icon name="chevron-right" size={13} />
                </button>
              </div>
            </div>
          )}
        </div>
      </div>

      {/* 弧形导轨 + 轮盘卡片舞台 */}
      <div className={`wheel-stage${launching ? ' launching' : ''}`}>
        <svg
          className="wheel-arc"
          viewBox="0 0 64 360"
          fill="none"
          aria-hidden="true"
          style={{
            opacity: Number(expand.toFixed(3)),
            transform: `translate3d(${((1 - expand) * -18).toFixed(1)}px, 0, 0) scaleY(${(0.76 + 0.24 * expand).toFixed(3)})`,
          }}
        >
          <path d="M56 16 Q6 180 56 344" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" opacity="0.28" />
          <circle cx="31" cy="180" r="4.5" fill="var(--primary)" />
          <circle cx="31" cy="180" r="9" stroke="var(--primary)" strokeWidth="1.5" opacity="0.32" />
        </svg>

        <div className="wheel-track">
          {slots.map(slot => {
            const idx = mod(slot, count)
            const item = instances[idx]
            const offset = slot - displayPos
            const abs = Math.abs(offset)
            const focus = Math.max(0, Math.min(1, 1 - abs / 0.72))
            const isCenter = abs < 0.42
            const ty = offset * (38 + 88 * expand)
            const tx = (1 - expand) * -22 + abs * abs * 24 * expand
            const baseScale = Math.max(0.76, 1 - abs * 0.14)
            const scale = baseScale * (focus + (1 - focus) * (0.9 + 0.1 * expand))
            const wheelOpacity = Math.max(0, 1 - abs * 0.43)
            const opacity = focus >= 0.99 ? 1 : Math.min(1, focus + (1 - focus) * wheelOpacity * expand)
            const baseBlur = Math.max(0, (abs - 0.12) * 1.45)
            const blur = Math.min(3.6, baseBlur + (1 - expand) * (1 - focus) * 2.4)
            const hidden = opacity < 0.03
            const showVer =
              shouldShowMcVersionBadge(item.name, item.mcVersion) &&
              item.name.trim().toLowerCase() !== item.mcVersion.trim().toLowerCase()

            return (
              <div
                key={slot}
                className={`card wheel-card${isCenter ? ' active' : ' inactive'}${isCenter && launching ? ' launching-focus' : ''}`}
                style={{
                  transform: `translate3d(${tx.toFixed(1)}px, calc(-50% + ${ty.toFixed(1)}px), 0) scale(${scale.toFixed(3)})`,
                  opacity: Number(opacity.toFixed(3)),
                  filter: blur > 0.06 ? `blur(${blur.toFixed(2)}px)` : 'none',
                  zIndex: Math.round(20 - abs * 5),
                  visibility: hidden ? 'hidden' : 'visible',
                  pointerEvents: hidden ? 'none' : 'auto',
                }}
                onClick={() => {
                  if (!isCenter && !launching) spinBy(slot - Math.round(targetPosRef.current))
                }}
                role="button"
                tabIndex={isCenter ? 0 : -1}
              >
                <div className="wheel-card-top">
                  <InstanceIcon kind={item.icon} version={item.mcVersion} size="md" instanceId={item.id} hasCustomIcon={item.hasCustomIcon} />
                  <div className="meta">
                    <div className="home-inst-name">
                      <TagDot tag={item.tag} />
                      <span className="home-inst-title" title={item.name}>{item.name}</span>
                      {item.favorite && <span title={t('home.favTitle')} className="home-fav-star">★</span>}
                    </div>
                    <div className="home-meta-row">
                      {showVer && <span className="chip outline num">{item.mcVersion}</span>}
                      <LoaderChip loader={item.loader} version={item.loaderVersion} />
                      {item.modsCount > 0 && <span className="chip outline num">{t('home.modsCount', { count: item.modsCount })}</span>}
                      {item.installed === false && <span className="chip accent">{t('home.pendingInstall')}</span>}
                    </div>
                  </div>
                </div>

                <div
                  className="wheel-card-foot"
                  style={{
                    opacity: Number(focus.toFixed(3)),
                    transform: `translate3d(0, ${((1 - focus) * 4).toFixed(1)}px, 0)`,
                    pointerEvents: focus > 0.65 ? 'auto' : 'none',
                  }}
                >
                  {isCenter && launching ? (
                    <span className="wheel-launch-badge">
                      <span className="wheel-launch-dot" />
                      <span className="wheel-launch-text">{launchStatusText}</span>
                    </span>
                  ) : (
                    <>
                      <span className="home-last-played">
                        {item.lastPlayed ? t('home.lastPlayed', { date: item.lastPlayed }) : t('inst.neverPlayed')}
                      </span>
                      <div className="home-inst-ops">
                        <button
                          type="button"
                          className="btn quiet sm"
                          onClick={e => { e.stopPropagation(); openDetail(item.id, 'settings') }}
                        >
                          <Icon name="settings" size={14} />{t('common.details')}
                        </button>
                        <button
                          type="button"
                          className="btn quiet sm"
                          onClick={e => {
                            e.stopPropagation()
                            openInstanceDir(item.id).catch(err => toast(String(err), 'danger'))
                          }}
                        >
                          <Icon name="folder" size={14} />{t('common.dir')}
                        </button>
                      </div>
                    </>
                  )}
                </div>
              </div>
            )
          })}
        </div>
      </div>
    </div>
  )
}
