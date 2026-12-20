/* 主页右侧：弧形轮盘式实例选择器（支持滚轮、点击与最短路径快速转至目标） */
import React, { useEffect, useRef, useState } from 'react'
import { useApp } from '../../store/AppStore'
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
}: InstanceWheelProps) {
  const app = useApp()
  const t = app.t
  const count = instances.length
  const currentIdx = Math.max(0, instances.findIndex(i => i.id === current.id))

  const [displayPos, setDisplayPos] = useState(currentIdx)
  const targetPosRef = useRef(currentIdx)
  const displayPosRef = useRef(currentIdx)
  const rafRef = useRef<number | null>(null)
  const wheelBoxRef = useRef<HTMLDivElement>(null)
  const menuOpenRef = useRef(menuOpen)
  menuOpenRef.current = menuOpen
  const countRef = useRef(count)
  countRef.current = count
  const instancesRef = useRef(instances)
  instancesRef.current = instances
  const onSelectRef = useRef(onSelect)
  onSelectRef.current = onSelect

  const startAnimate = () => {
    if (rafRef.current !== null) return
    let last = performance.now()
    const tick = (now: number) => {
      const dt = Math.min(0.05, Math.max(0.001, (now - last) / 1000))
      last = now
      const diff = targetPosRef.current - displayPosRef.current
      if (Math.abs(diff) < 0.002) {
        displayPosRef.current = targetPosRef.current
        setDisplayPos(targetPosRef.current)
        rafRef.current = null
        return
      }
      // 远距离（手动列表跳选）更快加速转动，近距离柔和阻尼停稳
      const speed = Math.abs(diff) > 1.5 ? 16 : 12
      displayPosRef.current += diff * Math.min(1, dt * speed)
      setDisplayPos(displayPosRef.current)
      rafRef.current = requestAnimationFrame(tick)
    }
    rafRef.current = requestAnimationFrame(tick)
  }

  // 当外部 currentIdx 变化（例如从列表选中或首次加载）时，沿最短环形路径平滑转到目标
  useEffect(() => {
    if (count === 0) return
    const curTargetMod = mod(Math.round(targetPosRef.current), count)
    if (curTargetMod !== currentIdx) {
      const delta = count > 2
        ? shortestWrappedDelta(curTargetMod, currentIdx, count)
        : currentIdx - curTargetMod
      targetPosRef.current = Math.round(targetPosRef.current) + delta
      startAnimate()
    }
  }, [currentIdx, count])

  useEffect(() => {
    return () => {
      if (rafRef.current !== null) cancelAnimationFrame(rafRef.current)
    }
  }, [])

  const spinBy = (delta: number) => {
    const n = countRef.current
    if (n < 2) return
    const nextPos = Math.round(targetPosRef.current) + delta
    if (n <= 2) {
      const clamped = Math.max(0, Math.min(n - 1, nextPos))
      if (clamped === Math.round(targetPosRef.current)) return
      targetPosRef.current = clamped
      startAnimate()
      onSelectRef.current(instancesRef.current[clamped].id)
      return
    }
    targetPosRef.current = nextPos
    startAnimate()
    const targetIdx = mod(nextPos, n)
    onSelectRef.current(instancesRef.current[targetIdx].id)
  }
  const spinByRef = useRef(spinBy)
  spinByRef.current = spinBy

  useEffect(() => {
    const el = wheelBoxRef.current
    if (!el) return
    let lockedUntil = 0
    const onWheel = (e: WheelEvent) => {
      if (menuOpenRef.current || countRef.current < 2) return
      if (Math.abs(e.deltaY) < 4 || Math.abs(e.deltaY) < Math.abs(e.deltaX)) return
      e.preventDefault()
      const now = Date.now()
      if (now < lockedUntil) return
      lockedUntil = now + 150
      spinByRef.current(e.deltaY > 0 ? 1 : -1)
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
      targetPosRef.current = Math.round(targetPosRef.current) + delta
      startAnimate()
    }
    onSelect(targetId)
  }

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
    <div className="wheel-panel" ref={wheelBoxRef} title={count > 1 ? t('home.wheelInstHint') : undefined}>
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
                  onClick={() => { onCloseMenu(); app.openModal({ type: 'new-instance' }) }}
                >
                  <Icon name="plus" size={13} />{t('home.newInstance')}
                </button>
                <button
                  type="button"
                  className="btn quiet sm"
                  onClick={() => { onCloseMenu(); app.go('instances') }}
                >
                  {t('home.allInstances')} <Icon name="chevron-right" size={13} />
                </button>
              </div>
            </div>
          )}
        </div>
      </div>

      {/* 弧形导轨 + 轮盘卡片舞台 */}
      <div className="wheel-stage">
        <svg className="wheel-arc" viewBox="0 0 64 360" fill="none" aria-hidden="true">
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
            const isActive = abs < 0.35
            const ty = offset * 108
            const tx = abs * abs * 22
            const scale = Math.max(0.76, 1 - abs * 0.13)
            const opacity = Math.max(0, 1 - abs * 0.48)
            const blur = isActive ? 0 : Math.min(2.6, abs * 1.35)
            const showVer =
              shouldShowMcVersionBadge(item.name, item.mcVersion) &&
              item.name.trim().toLowerCase() !== item.mcVersion.trim().toLowerCase()

            return (
              <div
                key={slot}
                className={`card wheel-card${isActive ? ' active' : ' inactive'}`}
                style={{
                  transform: `translate3d(${tx.toFixed(1)}px, calc(-50% + ${ty.toFixed(1)}px), 0) scale(${scale.toFixed(3)})`,
                  opacity: Number(opacity.toFixed(3)),
                  filter: blur > 0.05 ? `blur(${blur.toFixed(2)}px)` : 'none',
                  zIndex: Math.round(20 - abs * 5),
                }}
                onClick={() => {
                  if (!isActive) spinBy(slot - Math.round(targetPosRef.current))
                }}
                role="button"
                tabIndex={isActive ? 0 : -1}
              >
                <div className="wheel-card-top">
                  <InstanceIcon kind={item.icon} version={item.mcVersion} size={isActive ? 'md' : 'sm'} instanceId={item.id} hasCustomIcon={item.hasCustomIcon} />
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

                {isActive && (
                  <div className="wheel-card-foot">
                    <span className="home-last-played">
                      {item.lastPlayed ? t('home.lastPlayed', { date: item.lastPlayed }) : t('inst.neverPlayed')}
                    </span>
                    <div className="home-inst-ops">
                      <button
                        type="button"
                        className="btn quiet sm"
                        onClick={e => { e.stopPropagation(); app.openDetail(item.id, 'settings') }}
                      >
                        <Icon name="settings" size={14} />{t('common.details')}
                      </button>
                      <button
                        type="button"
                        className="btn quiet sm"
                        onClick={e => {
                          e.stopPropagation()
                          openInstanceDir(item.id).catch(err => app.toast(String(err), 'danger'))
                        }}
                      >
                        <Icon name="folder" size={14} />{t('common.dir')}
                      </button>
                    </div>
                  </div>
                )}
              </div>
            )
          })}
        </div>
      </div>
    </div>
  )
}
