/* PomeloLauncher — 设计系统组件（Pomelo Garden） */
import React, { useEffect, useRef, useState, useCallback } from 'react'
import { createPortal } from 'react-dom'
import { SkinViewer, WalkingAnimation } from 'skinview3d'
import { createHomePoseAnimation } from '../pages/home/skinPoses'
import { Account, IconKind, LoaderType, recommendMemoryMB, TagColor, TAG_COLORS } from '../types'
import { blockForKind, blockForVersion } from '../utils/mcBlocks'
import { ClassicFace, classicSkinUrl } from './SkinAssets'
import { fetchModrinthIcon, headUrl, skinUrl, preloadImage, isSkinRemoteDisabled, disableSkinRemote } from '../utils/network'
import { useApp } from '../store/AppStore'
import { t } from '../i18n'
import { mojangSkin, readInstanceIcon, SystemMemoryStats, yggdrasilSkin } from '../api/desktop'

/* ---------------- 图标系统：手绘 SVG，统一 1.8 描边 ---------------- */
const P: Record<string, React.ReactNode> = {
  home: <><path d="M3 10.5 12 3l9 7.5" /><path d="M5 9.5V21h5v-6h4v6h5V9.5" /></>,
  grid: <><rect x="3" y="3" width="7.5" height="7.5" rx="1.5" /><rect x="13.5" y="3" width="7.5" height="7.5" rx="1.5" /><rect x="3" y="13.5" width="7.5" height="7.5" rx="1.5" /><rect x="13.5" y="13.5" width="7.5" height="7.5" rx="1.5" /></>,
  package: <><path d="M21 8 12 3 3 8v8l9 5 9-5V8Z" /><path d="m3 8 9 5 9-5" /><path d="M12 13v8" /></>,
  download: <><path d="M12 3v12" /><path d="m7 10 5 5 5-5" /><path d="M4 21h16" /></>,
  upload: <><path d="M12 15V3" /><path d="m7 8 5-5 5 5" /><path d="M4 21h16" /></>,
  user: <><circle cx="12" cy="8" r="4" /><path d="M4 21c1.2-3.6 4.2-5.5 8-5.5s6.8 1.9 8 5.5" /></>,
  settings: <><path d="M4 7h10M18 7h2M4 17h2M10 17h10" /><circle cx="16" cy="7" r="2.4" /><circle cx="8" cy="17" r="2.4" /></>,
  play: <path d="M7 4.5v15l12-7.5L7 4.5Z" />,
  pause: <><path d="M8 5v14M16 5v14" /></>,
  stop: <rect x="6" y="6" width="12" height="12" rx="2" />,
  x: <path d="M6 6l12 12M18 6 6 18" />,
  check: <path d="m4.5 12.5 5 5 10-11" />,
  plus: <path d="M12 5v14M5 12h14" />,
  search: <><circle cx="10.5" cy="10.5" r="6.5" /><path d="m15.5 15.5 5 5" /></>,
  folder: <path d="M3 7a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7Z" />,
  refresh: <><path d="M20 12a8 8 0 1 1-2.3-5.6" /><path d="M20 3v4h-4" /></>,
  star: <path d="m12 3.5 2.6 5.4 5.9.8-4.3 4.1 1 5.8-5.2-2.8-5.2 2.8 1-5.8L3.5 9.7l5.9-.8L12 3.5Z" />,
  'chevron-left': <path d="m14.5 5-7 7 7 7" />,
  'chevron-right': <path d="m9.5 5 7 7-7 7" />,
  'chevron-down': <path d="m5 9.5 7 7 7-7" />,
  'arrow-up': <path d="M12 19V5m-6 6 6-6 6 6" />,
  'arrow-down': <path d="M12 5v14m-6-6 6 6 6-6" />,
  moon: <path d="M20 14.5A8.5 8.5 0 0 1 9.5 4 8.5 8.5 0 1 0 20 14.5Z" />,
  sun: <><circle cx="12" cy="12" r="4.2" /><path d="M12 2.5v2.6M12 18.9v2.6M2.5 12h2.6M18.9 12h2.6M5 5l1.8 1.8M17.2 17.2 19 19M19 5l-1.8 1.8M6.8 17.2 5 19" /></>,
  monitor: <><rect x="3" y="4" width="18" height="13" rx="2" /><path d="M8 21h8M12 17v4" /></>,
  alert: <><path d="M12 3 2.5 20h19L12 3Z" /><path d="M12 9.5v5" /><path d="M12 17.4v.2" /></>,
  copy: <><rect x="9" y="9" width="12" height="12" rx="2" /><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" transform="translate(2 2) scale(0.85)" /></>,
  trash: <><path d="M4 7h16M9 7V4h6v3M6.5 7l1 14h9l1-14" /><path d="M10 11v6M14 11v6" /></>,
  external: <><path d="M14 4h6v6" /><path d="M20 4 11 13" /><path d="M19 14v5a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h5" /></>,
  shield: <><path d="M12 3 4.5 6v6c0 4.5 3 7.6 7.5 9 4.5-1.4 7.5-4.5 7.5-9V6L12 3Z" /><path d="m9 11.8 2.2 2.2 4-4.4" /></>,
  globe: <><circle cx="12" cy="12" r="9" /><path d="M3 12h18M12 3c2.8 2.6 4 5.6 4 9s-1.2 6.4-4 9c-2.8-2.6-4-5.6-4-9s1.2-6.4 4-9Z" /></>,
  palette: <><path d="M12 3a9 9 0 1 0 0 18c1.4 0 2-.9 2-1.8 0-1.5-1.3-1.9-1.3-3 0-1.2 1-2.2 2.3-2.2H17a4.5 4.5 0 0 0 4.5-4.5C21.3 5.6 17.1 3 12 3Z" /><circle cx="7.8" cy="10.5" r="1" /><circle cx="12" cy="7.6" r="1" /><circle cx="16.2" cy="10.5" r="1" /></>,
  zap: <path d="M13 2 4.5 13.5H11L10 22l8.5-11.5H12L13 2Z" />,
  clock: <><circle cx="12" cy="12" r="9" /><path d="M12 6.5V12l3.5 2.5" /></>,
  server: <><rect x="3" y="4" width="18" height="7" rx="2" /><rect x="3" y="13" width="18" height="7" rx="2" /><path d="M7 7.5v.2M7 16.5v.2" /></>,
  image: <><rect x="3" y="4" width="18" height="16" rx="2" /><circle cx="9" cy="10" r="1.8" /><path d="m5 18 5-5 3 3 3.5-3.5L21 17" /></>,
  file: <><path d="M13 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V10l-7-7Z" /><path d="M13 3v7h7" /></>,
  terminal: <><path d="m5 7 5 5-5 5" /><path d="M12 17h7" /></>,
  info: <><circle cx="12" cy="12" r="9" /><path d="M12 11v5.5" /><path d="M12 7.6v.2" /></>,
  activity: <path d="M22 12h-4l-3 8L9 4l-3 8H2" />,
  layers: <><path d="m12 3 9 5-9 5-9-5 9-5Z" /><path d="m3 13 9 5 9-5" /></>,
  cpu: <><rect x="6" y="6" width="12" height="12" rx="2" /><rect x="9.5" y="9.5" width="5" height="5" /><path d="M9 2.5v3.5M15 2.5v3.5M9 18v3.5M15 18v3.5M2.5 9H6M2.5 15H6M18 9h3.5M18 15h3.5" /></>,
  key: <><circle cx="8" cy="14" r="4.5" /><path d="m11.5 10.5 8-8M17 5l2.5 2.5M14.5 7.5 17 10" /></>,
  minimize: <path d="M5 12h14" />,
  maximize: <rect x="5" y="5" width="14" height="14" rx="2" />,
  filter: <path d="M3 5h18l-7 8v6l-4 2v-8L3 5Z" />,
  lock: <><rect x="5" y="10.5" width="14" height="10" rx="2" /><path d="M8 10.5V7.5a4 4 0 0 1 8 0v3" /></>,
  'hard-drive': <><path d="M3 13h18" /><path d="M5.5 6h13l2.5 7v5a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-5l2.5-7Z" /><path d="M7 16.5v.2M11 16.5v.2" /></>,
  book: <><path d="M4 4.5A2.5 2.5 0 0 1 6.5 2H20v17H6.5A2.5 2.5 0 0 0 4 21.5v-17Z" /><path d="M4 19a2.5 2.5 0 0 1 2.5-2.5H20" /></>,
  bell: <><path d="M6 9a6 6 0 0 1 12 0c0 5 2 6 2 6H4s2-1 2-6" /><path d="M10 19a2.2 2.2 0 0 0 4 0" /></>,
  wifi: <><path d="M2.5 9a14 14 0 0 1 19 0" /><path d="M6 12.5a9 9 0 0 1 12 0" /><path d="M9.5 16a4.5 4.5 0 0 1 5 0" /><path d="M12 19.2v.2" /></>,
  eye: <><path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12Z" /><circle cx="12" cy="12" r="3" /></>,
  edit: <><path d="M12 20h9" /><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z" /></>,
  gamepad: <><path d="M6.8 6h10.4a3.8 3.8 0 0 1 3.7 3.1l1 5.6a3.3 3.3 0 0 1-5.8 2.6l-1.5-1.9a1.8 1.8 0 0 0-1.4-.7h-2.4a1.8 1.8 0 0 0-1.4.7l-1.5 1.9a3.3 3.3 0 0 1-5.8-2.6l1-5.6A3.8 3.8 0 0 1 6.8 6Z" /><path d="M8 9.4v3.2M6.4 11h3.2" /><circle cx="15.2" cy="10.2" r="0.95" fill="currentColor" stroke="none" /><circle cx="17.4" cy="11.8" r="0.95" fill="currentColor" stroke="none" /></>,
  heart: <path d="M12 20.5s-7.5-4.7-9.5-9.2C1.1 8 3 4.5 6.6 4.5c2.1 0 3.9 1.1 5.4 3 1.5-1.9 3.3-3 5.4-3C21 4.5 22.9 8 21.5 11.3c-2 4.5-9.5 9.2-9.5 9.2Z" />,
  code: <><path d="m8 7-5 5 5 5" /><path d="m16 7 5 5-5 5" /><path d="m14 4-4 16" /></>,
  sparkles: <><path d="m12 3 1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3Z" /><path d="M19 3v3M20.5 4.5h-3M5 17v3M6.5 18.5h-3" /></>,
}

export function Icon({ name, size, className }: { name: string; size?: number; className?: string }) {
  return (
    <svg viewBox="0 0 24 24" width={size ?? 18} height={size ?? 18} fill="none" stroke="currentColor"
      strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" className={className} aria-hidden="true">
      {P[name] ?? P.info}
    </svg>
  )
}

/* ---------------- 品牌 Logo：柚子 ---------------- */
export function Logo({ size = 22 }: { size?: number }) {
  return (
    <svg viewBox="0 0 32 32" width={size} height={size} aria-hidden="true">
      <circle cx="16" cy="18" r="12" fill="var(--primary)" />
      <circle cx="16" cy="18" r="8.5" fill="#F2E8C9" />
      <path d="M16 9.5v17M7.5 18h17M10 12l12 12M22 12L10 24" stroke="#E8C87A" strokeWidth="1.6" />
      <circle cx="16" cy="18" r="1.6" fill="#E8C87A" />
      <path d="M16 6c1-3 4-4 6-4-.5 3-3 4.5-6 4z" fill="var(--primary-press)" />
    </svg>
  )
}

/* ---------------- 开关 ---------------- */
export function Toggle({ checked, onChange, disabled, label }: { checked: boolean; onChange: (v: boolean) => void; disabled?: boolean; label?: string }) {
  return (
    <button type="button" role="switch" aria-checked={checked} aria-label={label} disabled={disabled}
      className="switch" onClick={() => onChange(!checked)} />
  )
}

/* ---------------- 弹层 ---------------- */
const modalStack: symbol[] = []

export function Modal({ title, onClose, children, footer, wide, className }: {
  title: React.ReactNode; onClose: () => void; children: React.ReactNode; footer?: React.ReactNode; wide?: boolean; className?: string
}) {
  const onCloseRef = useRef(onClose)
  onCloseRef.current = onClose
  useEffect(() => {
    const token = Symbol('modal')
    modalStack.push(token)
    const h = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && modalStack[modalStack.length - 1] === token) {
        onCloseRef.current()
      }
    }
    window.addEventListener('keydown', h)
    return () => {
      window.removeEventListener('keydown', h)
      const idx = modalStack.lastIndexOf(token)
      if (idx >= 0) modalStack.splice(idx, 1)
    }
  }, [])
  return createPortal(
    <div className="scrim" onClick={e => e.stopPropagation()} onMouseDown={e => { if (e.target === e.currentTarget) onClose() }}>
      <div className={`modal${wide ? ' wide' : ''}${className ? ' ' + className : ''}`} role="dialog" aria-modal="true" onClick={e => e.stopPropagation()}>
        <div className="modal-head">
          <h3>{title}</h3>
          <button type="button" className="iconbtn" onClick={onClose} aria-label={t('win.close')}><Icon name="x" /></button>
        </div>
        <div className="modal-body">{children}</div>
        {footer && <div className="modal-foot">{footer}</div>}
      </div>
    </div>,
    document.body
  )
}

/* ---------------- Toast ---------------- */
export function Toasts({ items }: { items: { id: string; text: string; kind: string }[] }) {
  const iconOf: Record<string, string> = { success: 'check', info: 'info', warning: 'alert', danger: 'alert' }
  return (
    <div className="toasts" aria-live="polite">
      {items.map(t => (
        <div key={t.id} className={`toast ${t.kind}`}>
          <Icon name={iconOf[t.kind] ?? 'info'} />
          <span>{t.text}</span>
        </div>
      ))}
    </div>
  )
}

/* ---------------- 空状态 ---------------- */
export function Empty({ icon = 'package', title, hint, action }: { icon?: string; title: string; hint?: string; action?: React.ReactNode }) {
  return (
    <div className="empty">
      <Icon name={icon} />
      <div className="t">{title}</div>
      {hint && <div className="small">{hint}</div>}
      {action}
    </div>
  )
}

const iconCache = new Map<string, string>()

export function invalidateInstanceIcon(id: string) {
  iconCache.delete(id)
}

/* ---------------- 实例图标：自定义图标优先，否则官方方块材质 ---------------- */
export function InstanceIcon({ kind, version, versionKind, size = 'md', instanceId, hasCustomIcon }: {
  kind: IconKind
  version?: string
  versionKind?: string
  size?: 'lg' | 'md' | 'sm' | 'xs'
  instanceId?: string
  hasCustomIcon?: boolean
}) {
  const cls = size === 'md' ? 'inst-icon' : `inst-icon ${size}`
  const fallback = version ? blockForVersion(version, versionKind) : blockForKind(kind)
  const [customSrc, setCustomSrc] = useState<string | null>(
    hasCustomIcon && instanceId ? (iconCache.get(instanceId) ?? null) : null,
  )
  useEffect(() => {
    if (!hasCustomIcon || !instanceId) {
      setCustomSrc(null)
      return
    }
    const hit = iconCache.get(instanceId)
    if (hit) {
      setCustomSrc(hit)
      return
    }
    let alive = true
    readInstanceIcon(instanceId)
      .then(url => {
        if (!alive || !url) return
        iconCache.set(instanceId, url)
        setCustomSrc(url)
      })
      .catch(() => {})
    return () => { alive = false }
  }, [hasCustomIcon, instanceId])
  return <div className={cls}><img className="mc-block" src={customSrc || fallback} alt="" draggable={false} style={customSrc ? { borderRadius: 8, objectFit: 'cover' } : undefined} /></div>
}

/* ---------------- 3D 皮肤：skinview3d 真实渲染（官方皮肤优先，离线兜底） ---------------- */
export function Skin3D({
  skin = 'steve',
  name,
  texture,
  slim,
  loading = false,
  launching = false,
  width = 92,
  height = 132,
  mode = 'walk',
}: {
  skin?: 'steve' | 'alex'
  name?: string
  texture?: string
  slim?: boolean
  loading?: boolean
  launching?: boolean
  width?: number
  height?: number
  mode?: 'walk' | 'poses'
}) {
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const viewerRef = useRef<SkinViewer | null>(null)
  const poseCtrlRef = useRef<ReturnType<typeof createHomePoseAnimation> | null>(null)
  const launchingRef = useRef(launching)
  launchingRef.current = launching
  const [skinReady, setSkinReady] = useState(false)
  const { settings } = useApp()
  const motionOff = !settings.motion

  // WebGL SkinViewer 实例按画布尺寸与动效模式常驻，避免贴图/账号就绪时销毁重建闪烁
  useEffect(() => {
    const canvas = canvasRef.current
    if (!canvas) return
    const viewer = new SkinViewer({ canvas, width, height })
    viewer.zoom = mode === 'poses' ? 0.86 : 0.9
    viewer.autoRotate = mode === 'walk' && !motionOff
    if (motionOff) {
      viewer.animation = null
      poseCtrlRef.current = null
    } else if (mode === 'poses') {
      const ctrl = createHomePoseAnimation()
      ctrl.setLaunching(launchingRef.current)
      viewer.animation = ctrl.animation
      poseCtrlRef.current = ctrl
    } else {
      viewer.animation = new WalkingAnimation()
      poseCtrlRef.current = null
    }
    viewerRef.current = viewer
    return () => {
      poseCtrlRef.current = null
      viewerRef.current = null
      viewer.dispose()
    }
  }, [motionOff, width, height, mode])

  useEffect(() => {
    poseCtrlRef.current?.setLaunching(launching)
  }, [launching])

  // 独立更新皮肤贴图与模型：远端/磁盘缓存皮肤加载中时等待真实 model，不先渲染粗臂占位
  useEffect(() => {
    const viewer = viewerRef.current
    if (!viewer) return
    if (loading && !texture) {
      setSkinReady(false)
      return
    }
    let cancelled = false
    const apply = (url: string, model: 'default' | 'slim' | 'auto-detect') => {
      viewer
        .loadSkin(url, { model })
        .then(() => { if (!cancelled) setSkinReady(true) })
        .catch(() => { if (!cancelled) setSkinReady(true) })
    }
    if (texture) {
      apply(texture, slim === undefined ? 'auto-detect' : (slim ? 'slim' : 'default'))
      return () => { cancelled = true }
    }
    const classic = classicSkinUrl(skin === 'alex' ? 'alex' : 'steve')
    const classicModel = (slim ?? skin === 'alex') ? 'slim' : 'default'
    if (name && !isSkinRemoteDisabled()) {
      preloadImage(skinUrl(name)).then(u => {
        if (cancelled) return
        if (!u) {
          disableSkinRemote()
          apply(classic, classicModel)
        } else {
          apply(u, slim === undefined ? 'auto-detect' : (slim ? 'slim' : 'default'))
        }
      })
    } else {
      apply(classic, classicModel)
    }
    return () => { cancelled = true }
  }, [skin, name, texture, slim, loading, motionOff, width, height, mode])

  return (
    <div
      className={`skin-stage${mode === 'poses' ? ' interactive' : ''}`}
      style={{ width, height }}
      onClick={() => poseCtrlRef.current?.nextPose()}
    >
      <canvas
        ref={canvasRef}
        style={{
          width,
          height,
          opacity: skinReady ? 1 : 0,
          transition: motionOff ? 'none' : 'opacity 220ms ease',
        }}
        aria-label={t('ui.skin3dAria')}
      />
    </div>
  )
}

const SKIN_CACHE_KEY = 'pomelo-skin-cache-v1'
const SKIN_CACHE_MAX = 24
const yggSkinCache = new Map<string, { dataUrl: string; slim: boolean }>()
const refreshedInSession = new Set<string>()
const skinListeners = new Set<() => void>()

function hydrateSkinCache() {
  try {
    const raw = localStorage.getItem(SKIN_CACHE_KEY)
    if (!raw) return
    const parsed = JSON.parse(raw) as Record<string, { dataUrl?: unknown; slim?: unknown }>
    if (!parsed || typeof parsed !== 'object') return
    for (const [k, v] of Object.entries(parsed)) {
      if (v && typeof v.dataUrl === 'string' && v.dataUrl.startsWith('data:image/')) {
        yggSkinCache.set(k, { dataUrl: v.dataUrl, slim: Boolean(v.slim) })
      }
    }
  } catch { /* ignore */ }
}

function persistSkinCache() {
  try {
    const entries = Array.from(yggSkinCache.entries()).slice(-SKIN_CACHE_MAX)
    const obj: Record<string, { dataUrl: string; slim: boolean }> = {}
    for (const [k, v] of entries) obj[k] = v
    localStorage.setItem(SKIN_CACHE_KEY, JSON.stringify(obj))
  } catch { /* ignore quota errors */ }
}

hydrateSkinCache()

export function invalidateAccountSkin(uuid?: string, replacement?: { dataUrl: string; slim: boolean }) {
  if (uuid) {
    const msKey = `ms|${uuid}`
    if (replacement) {
      yggSkinCache.set(msKey, replacement)
      refreshedInSession.add(msKey)
    } else {
      yggSkinCache.delete(msKey)
      refreshedInSession.delete(msKey)
    }
    for (const k of Array.from(yggSkinCache.keys())) {
      if (k.endsWith(`|${uuid}`) && k !== msKey) {
        yggSkinCache.delete(k)
        refreshedInSession.delete(k)
      }
    }
  } else {
    yggSkinCache.clear()
    refreshedInSession.clear()
  }
  persistSkinCache()
  skinListeners.forEach(fn => fn())
}

export function useAccountSkinState(account?: Account) {
  const api = account?.kind === 'authlib' ? account.yggdrasil : undefined
  const uuid = account && (account.kind === 'authlib' || account.kind === 'microsoft') ? account.id : undefined
  const key = account?.kind === 'microsoft' && uuid
    ? `ms|${uuid}`
    : api && uuid ? `ygg|${api}|${uuid}` : ''
  const [rev, setRev] = useState(0)
  const cachedNow = key ? yggSkinCache.get(key) ?? null : null
  const [state, setState] = useState<{ key: string; skin: { dataUrl: string; slim: boolean } | null; loading: boolean }>(() => ({
    key,
    skin: cachedNow,
    loading: Boolean(key && !cachedNow),
  }))
  useEffect(() => {
    const bump = () => setRev(v => v + 1)
    skinListeners.add(bump)
    return () => { skinListeners.delete(bump) }
  }, [])
  useEffect(() => {
    if (!key || !uuid) {
      setState({ key: '', skin: null, loading: false })
      return
    }
    const cached = yggSkinCache.get(key)
    if (cached) {
      setState({ key, skin: cached, loading: false })
      // 已有持久化缓存时立即展示，本次会话内仅后台静默刷新一次以同步换肤变更
      if (refreshedInSession.has(key)) return
    } else {
      setState({ key, skin: null, loading: true })
    }
    let on = true
    const job = account?.kind === 'microsoft'
      ? mojangSkin(uuid)
      : api ? yggdrasilSkin(api, uuid) : Promise.reject(new Error('没有皮肤来源'))
    job
      .then(s => {
        const next = { dataUrl: s.data_url, slim: s.model === 'slim' }
        refreshedInSession.add(key)
        const unchanged = cached && cached.dataUrl === next.dataUrl && cached.slim === next.slim
        yggSkinCache.set(key, next)
        persistSkinCache()
        if (on && !unchanged) setState({ key, skin: next, loading: false })
      })
      .catch(() => {
        if (on && !cached) setState({ key, skin: null, loading: false })
      })
    return () => { on = false }
  }, [account?.kind, api, key, uuid, rev])

  // 当 key 刚切换而 effect 尚未触发时，直接按缓存判定是否处于加载中，杜绝首帧错用旧皮肤或粗臂兜底
  if (state.key !== key) {
    return { skin: cachedNow, loading: Boolean(key && !cachedNow) }
  }
  return { skin: state.skin, loading: state.loading }
}

export function useAccountSkin(account?: Account) {
  return useAccountSkinState(account).skin
}

function SkinFace({ src, size }: { src: string; size: number }) {
  const ref = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    const canvas = ref.current
    if (!canvas) return
    const img = new Image()
    img.onload = () => {
      const pen = canvas.getContext('2d')
      if (!pen) return
      pen.imageSmoothingEnabled = false
      pen.clearRect(0, 0, size, size)
      pen.drawImage(img, 8, 8, 8, 8, 0, 0, size, size)
      pen.drawImage(img, 40, 8, 8, 8, 0, 0, size, size)
    }
    img.src = src
  }, [src, size])
  return <canvas ref={ref} className="acc-head" width={size} height={size} style={{ width: size, height: size }} aria-label={t('ui.skinHeadAria')} />
}

/* ---------------- 玩家头像：优先真实头像（Mojang/Yggdrasil 纹理渲染），失败回退默认模板 ---------------- */
export function PlayerHead({ name, skin, texture, size = 52 }: { name?: string; skin: 'steve' | 'alex'; texture?: string; size?: number }) {
  const [failed, setFailed] = useState(false)
  useEffect(() => setFailed(false), [name, texture])
  if (texture) return <SkinFace src={texture} size={size} />
  const src = name ? headUrl(name, 64) : null
  if (!src || failed) {
    return <ClassicFace skin={skin} size={size} />
  }
  return <img className="acc-head" style={{ width: size, height: size }} src={src} alt={name || t('ui.skinHeadAria')} onError={() => setFailed(true)} />
}

/* ---------------- 资源缩略图：优先 Modrinth/CurseForge 官方 LOGO，失败回退类别图标 ---------------- */
const CAT_ICON: Record<string, string> = { mod: 'package', resourcepack: 'image', shader: 'sun', modpack: 'layers', world: 'globe' }
export function ResourceIcon({ slug, iconUrl, tone, category, size = 46 }: { slug?: string; iconUrl?: string; tone: string; category: string; size?: number }) {
  const [url, setUrl] = useState<string | null>(iconUrl ?? null)
  useEffect(() => {
    let on = true
    if (iconUrl) { setUrl(iconUrl); return () => { on = false } }
    setUrl(null)
    if (slug) fetchModrinthIcon(slug).then(u => { if (on) setUrl(u) })
    return () => { on = false }
  }, [slug, iconUrl])
  if (url) {
    return <img className="res-logo" style={{ width: size, height: size }} src={url} alt="" onError={() => setUrl(null)} />
  }
  return (
    <div className="res-icon" style={{ width: size, height: size, background: `${tone}1f`, color: tone }}>
      <Icon name={CAT_ICON[category] ?? 'package'} size={size > 40 ? 24 : 16} />
    </div>
  )
}

/* ---------------- 自定义下拉（Pomelo 风格，portal 渲染避免被裁剪） ---------------- */
export interface SelectOption { value: string; label: string }
export function Select({ value, onChange, options, ariaLabel, width, disabled }: {
  value: string; onChange: (v: string) => void; options: SelectOption[]; ariaLabel?: string; width?: number | string; disabled?: boolean
}) {
  const [open, setOpen] = useState(false)
  const [hi, setHi] = useState(0)
  const [pos, setPos] = useState<{ left: number; top: number; bottom: number; width: number; maxH: number; up: boolean } | null>(null)
  const btnRef = useRef<HTMLButtonElement>(null)
  const listRef = useRef<HTMLUListElement>(null)

  const idx = options.findIndex(o => o.value === value)
  const close = useCallback(() => setOpen(false), [])
  const measure = useCallback(() => {
    const btn = btnRef.current
    if (!btn) return
    const r = btn.getBoundingClientRect()
    const gap = 4
    const spaceBelow = window.innerHeight - r.bottom - gap - 8
    const spaceAbove = r.top - gap - 8
    const up = spaceBelow < 220 && spaceAbove > spaceBelow
    setPos({
      left: r.left,
      top: r.bottom + gap,
      bottom: window.innerHeight - r.top + gap,
      width: r.width,
      maxH: Math.max(120, Math.min(300, up ? spaceAbove : spaceBelow)),
      up,
    })
  }, [])

  useEffect(() => {
    if (!open) return
    const onDoc = (e: MouseEvent) => {
      const t = e.target as Node
      if (btnRef.current?.contains(t) || listRef.current?.contains(t)) return
      close()
    }
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') close() }
    const onMove = () => measure()
    document.addEventListener('mousedown', onDoc)
    document.addEventListener('keydown', onKey)
    window.addEventListener('resize', onMove)
    window.addEventListener('scroll', onMove, true)
    return () => {
      document.removeEventListener('mousedown', onDoc)
      document.removeEventListener('keydown', onKey)
      window.removeEventListener('resize', onMove)
      window.removeEventListener('scroll', onMove, true)
    }
  }, [open, measure, close])

  const toggle = () => {
    if (open) { close(); return }
    measure()
    setHi(Math.max(0, idx))
    setOpen(true)
  }
  const onBtnKey = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      if (!open) { toggle(); return }
      setHi(h => Math.min(options.length - 1, Math.max(0, h + (e.key === 'ArrowDown' ? 1 : -1))))
    } else if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault()
      if (open) { onChange(options[hi].value); close() } else toggle()
    }
  }
  const current = options.find(o => o.value === value)
  const list = open && pos && createPortal(
    <ul ref={listRef} className="psel-list" role="listbox" aria-label={ariaLabel}
      style={{
        position: 'fixed', left: pos.left, width: pos.width, maxHeight: pos.maxH, zIndex: 1200,
        ...(pos.up ? { bottom: pos.bottom } : { top: pos.top }),
      }}>
      {options.map((o, i) => (
        <li key={o.value} role="option" aria-selected={o.value === value}
          className={`${i === hi ? 'hi' : ''} ${o.value === value ? 'sel' : ''}`}
          onMouseEnter={() => setHi(i)}
          onMouseDown={e => e.preventDefault()}
          onClick={() => { onChange(o.value); close() }}>
          <span>{o.label}</span>
          {o.value === value && <Icon name="check" size={13} />}
        </li>
      ))}
    </ul>,
    document.body
  )
  return (
    <div className="psel" style={{ width }}>
      <button ref={btnRef} type="button" className="psel-btn" disabled={disabled} aria-haspopup="listbox" aria-expanded={open}
        aria-label={ariaLabel} onClick={toggle} onKeyDown={onBtnKey}>
        <span className="psel-val">{current?.label ?? value}</span>
        <Icon name="chevron-down" size={14} />
      </button>
      {list}
    </div>
  )
}

export interface DropdownMenuItem {
  key: string
  label: string
  icon?: string
  danger?: boolean
}

export function DropdownMenu({
  label,
  icon,
  items,
  onSelect,
  align = 'right',
  minWidth = 176,
  buttonClassName = 'btn ghost',
  ariaLabel,
}: {
  label: React.ReactNode
  icon?: string
  items: DropdownMenuItem[]
  onSelect: (key: string) => void
  align?: 'left' | 'right'
  minWidth?: number
  buttonClassName?: string
  ariaLabel?: string
}) {
  const [open, setOpen] = useState(false)
  const [hi, setHi] = useState(0)
  const [pos, setPos] = useState<{ left: number; top: number; bottom: number; width: number; maxH: number; up: boolean } | null>(null)
  const btnRef = useRef<HTMLButtonElement>(null)
  const listRef = useRef<HTMLUListElement>(null)

  const close = useCallback(() => setOpen(false), [])
  const measure = useCallback(() => {
    const btn = btnRef.current
    if (!btn) return
    const r = btn.getBoundingClientRect()
    const gap = 6
    const menuW = Math.max(minWidth, r.width)
    const spaceBelow = window.innerHeight - r.bottom - gap - 8
    const spaceAbove = r.top - gap - 8
    const up = spaceBelow < 220 && spaceAbove > spaceBelow
    const rawLeft = align === 'right' ? r.right - menuW : r.left
    const left = Math.max(8, Math.min(rawLeft, window.innerWidth - menuW - 8))
    setPos({
      left,
      top: r.bottom + gap,
      bottom: window.innerHeight - r.top + gap,
      width: menuW,
      maxH: Math.max(140, Math.min(340, up ? spaceAbove : spaceBelow)),
      up,
    })
  }, [align, minWidth])

  useEffect(() => {
    if (!open) return
    const onDoc = (e: MouseEvent) => {
      const target = e.target as Node
      if (btnRef.current?.contains(target) || listRef.current?.contains(target)) return
      close()
    }
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') close() }
    const onMove = () => measure()
    document.addEventListener('mousedown', onDoc)
    document.addEventListener('keydown', onKey)
    window.addEventListener('resize', onMove)
    window.addEventListener('scroll', onMove, true)
    return () => {
      document.removeEventListener('mousedown', onDoc)
      document.removeEventListener('keydown', onKey)
      window.removeEventListener('resize', onMove)
      window.removeEventListener('scroll', onMove, true)
    }
  }, [open, measure, close])

  const toggle = () => {
    if (open) { close(); return }
    measure()
    setHi(0)
    setOpen(true)
  }

  const onBtnKey = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      if (!open) { toggle(); return }
      setHi(h => Math.min(items.length - 1, Math.max(0, h + (e.key === 'ArrowDown' ? 1 : -1))))
    } else if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault()
      if (open && items[hi]) {
        const picked = items[hi].key
        close()
        onSelect(picked)
      } else {
        toggle()
      }
    }
  }

  const menu = open && pos && createPortal(
    <ul
      ref={listRef}
      className="psel-list pmenu-list"
      role="menu"
      aria-label={ariaLabel}
      style={{
        position: 'fixed',
        left: pos.left,
        width: pos.width,
        maxHeight: pos.maxH,
        zIndex: 1200,
        ...(pos.up ? { bottom: pos.bottom } : { top: pos.top }),
      }}
    >
      {items.map((item, i) => (
        <li
          key={item.key}
          role="menuitem"
          className={`${i === hi ? 'hi' : ''}${item.danger ? ' danger' : ''}`}
          onMouseEnter={() => setHi(i)}
          onMouseDown={e => e.preventDefault()}
          onClick={() => { close(); onSelect(item.key) }}
        >
          <span className="pmenu-item-left">
            {item.icon && <Icon name={item.icon} size={14} />}
            <span>{item.label}</span>
          </span>
        </li>
      ))}
    </ul>,
    document.body,
  )

  return (
    <div className="psel">
      <button
        ref={btnRef}
        type="button"
        className={`${buttonClassName} pmenu-trigger`}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={ariaLabel}
        onClick={toggle}
        onKeyDown={onBtnKey}
      >
        {icon && <Icon name={icon} />}
        <span>{label}</span>
        <Icon name="chevron-down" size={14} className="pmenu-chevron" />
      </button>
      {menu}
    </div>
  )
}

export function LoaderChip({ loader, version }: { loader: string; version?: string }) {
  if (loader === 'Vanilla') return <span className="chip outline">{t('common.vanilla')}</span>
  return <span className="chip primary">{loader}{version ? ` ${version}` : ''}</span>
}

export function TagDot({ tag }: { tag?: TagColor }) {
  if (!tag) return null
  const info = TAG_COLORS[tag]
  return <span className="tag-dot" style={{ background: info.hex }} title={t('tag.label', { label: t(`tag.${tag}`) })} />
}

export function PingChip({ ping }: { ping: number }) {
  const cls = ping < 60 ? 'success' : ping < 150 ? 'accent' : 'danger'
  return <span className={`chip ${cls} num`}>{ping} ms</span>
}

/* ---------------- HMCL + SJMCL 风格 Java 内存分配器 ---------------- */
export function MemoryAllocator({
  auto,
  memoryMB,
  onChange,
  sysMemory,
  onRefreshSys,
  loader = 'Vanilla',
  modsCount = 0,
}: {
  auto: boolean
  memoryMB: number
  onChange: (patch: { auto?: boolean; memoryMB?: number }) => void
  sysMemory: SystemMemoryStats | null
  onRefreshSys?: () => void
  loader?: LoaderType
  modsCount?: number
}) {
  const totalMB = sysMemory?.total_mb ?? 16384
  const availMB = sysMemory?.available_mb ?? 8192
  const usedMB = sysMemory?.used_mb ?? Math.max(0, totalMB - availMB)
  const recMB = recommendMemoryMB(availMB, totalMB, loader, modsCount)
  const effectiveMB = auto ? recMB : Math.max(512, memoryMB)
  const maxSliderMB = Math.max(8192, Math.floor(totalMB / 256) * 256)

  const [draft, setDraft] = useState(String(effectiveMB))
  useEffect(() => {
    setDraft(String(effectiveMB))
  }, [effectiveMB])

  useEffect(() => {
    if (!onRefreshSys) return
    onRefreshSys()
    const timer = window.setInterval(() => {
      if (document.visibilityState === 'visible') onRefreshSys()
    }, 3000)
    return () => window.clearInterval(timer)
  }, [onRefreshSys])

  const commitDraft = () => {
    const parsed = parseInt(draft, 10)
    if (Number.isNaN(parsed)) {
      setDraft(String(effectiveMB))
      return
    }
    const clamped = Math.min(maxSliderMB, Math.max(512, parsed))
    setDraft(String(clamped))
    onChange({ auto: false, memoryMB: clamped })
  }

  const usedPct = Math.min(100, (usedMB / totalMB) * 100)
  const allocPct = Math.min(100 - usedPct, (effectiveMB / totalMB) * 100)
  const freeAfterMB = Math.max(0, availMB - effectiveMB)
  const overAvail = effectiveMB > availMB
  const tightFree = !overAvail && freeAfterMB < 1024
  const barTone = overAvail ? 'danger' : tightFree ? 'warn' : 'ok'
  const presets = [2048, 4096, 6144, 8192, 12288, 16384].filter(v => v <= totalMB)

  return (
    <div className="mem-box">
      <div className="mem-head">
        <label className="mem-auto-toggle">
          <Toggle
            checked={auto}
            onChange={v => onChange(v ? { auto: true } : { auto: false, memoryMB: recMB })}
            label={t('mem.autoToggle')}
          />
          <span>{t('mem.autoToggle')}</span>
          <span className={`chip ${auto ? 'primary' : 'outline'}`}>
            {auto ? t('mem.smartRec') : t('mem.manual')}
          </span>
        </label>
        <div className="mem-readout">
          <span className="mem-gib num">{(effectiveMB / 1024).toFixed(2)} GiB</span>
          <span className="muted small num">({effectiveMB} MiB)</span>
          {onRefreshSys && (
            <button type="button" className="iconbtn" title={t('mem.refreshSys')} aria-label={t('mem.refreshSys')} onClick={onRefreshSys}>
              <Icon name="refresh" size={13} />
            </button>
          )}
        </div>
      </div>

      <div className="mem-controls">
        <input
          type="range"
          className="mem-slider"
          min={1024}
          max={maxSliderMB}
          step={256}
          value={Math.min(maxSliderMB, Math.max(1024, effectiveMB))}
          onChange={e => onChange({ auto: false, memoryMB: Number(e.target.value) })}
          aria-label={t('mem.sliderAria')}
        />
        <div className="mem-input-wrap">
          <input
            type="number"
            className="input num mem-num"
            min={512}
            max={maxSliderMB}
            step={256}
            value={draft}
            onChange={e => setDraft(e.target.value)}
            onBlur={commitDraft}
            onKeyDown={e => { if (e.key === 'Enter') commitDraft() }}
            aria-label={t('mem.inputAria')}
          />
          <span className="muted small">MiB</span>
        </div>
      </div>

      {presets.length > 0 && (
        <div className="mem-presets">
          {presets.map(p => (
            <button
              key={p}
              type="button"
              className={`chip ${!auto && effectiveMB === p ? 'primary' : 'outline'} num`}
              onClick={() => onChange({ auto: false, memoryMB: p })}
            >
              {p / 1024} GiB
            </button>
          ))}
        </div>
      )}

      <div className="mem-bar" role="img" aria-label={t('mem.barAria', { used: (usedMB / 1024).toFixed(1), alloc: (effectiveMB / 1024).toFixed(1), total: (totalMB / 1024).toFixed(1) })}>
        <span className="mem-seg used" style={{ width: `${usedPct}%` }} />
        <span className={`mem-seg alloc ${barTone}`} style={{ width: `${allocPct}%` }} />
      </div>

      <div className="mem-legend num">
        <span><i className="dot used" />{t('mem.used', { val: (usedMB / 1024).toFixed(1) })}</span>
        <span><i className={`dot alloc ${barTone}`} />{t('mem.alloc', { val: (effectiveMB / 1024).toFixed(1) })}</span>
        <span><i className="dot free" />{t('mem.free', { free: (freeAfterMB / 1024).toFixed(1), total: (totalMB / 1024).toFixed(1) })}</span>
      </div>

      {overAvail && (
        <div className="mem-warn">
          <Icon name="alert" size={14} />
          <span>{t('mem.overWarn', { avail: (availMB / 1024).toFixed(1) })}</span>
        </div>
      )}
    </div>
  )
}
