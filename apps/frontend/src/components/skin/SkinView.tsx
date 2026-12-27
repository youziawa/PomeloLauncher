/* 3D 皮肤渲染（skinview3d）与 2D 玩家头像组件，仅订阅 SettingsContext 避免高频重渲染 */
import React, { useEffect, useRef, useState } from 'react'
import { SkinViewer, WalkingAnimation } from 'skinview3d'
import { createHomePoseAnimation } from '../../pages/home/skinPoses'
import { ClassicFace, classicSkinUrl } from '../SkinAssets'
import { headUrl, skinUrl, preloadImage, isSkinRemoteDisabled, disableSkinRemote } from '../../utils/network'
import { useSettings } from '../../store/AppStore'
import { useDocumentHidden, useGameRunning } from '../../utils/useDocumentHidden'
import { t } from '../../i18n'
import type { Account } from '../../types'
import { useAccountSkin } from './skinCache'

export function Skin3D({
  skin = 'steve',
  name,
  texture,
  slim,
  loading = false,
  launching = false,
  paused = false,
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
  paused?: boolean
  width?: number
  height?: number
  mode?: 'walk' | 'poses'
}) {
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const viewerRef = useRef<SkinViewer | null>(null)
  const poseCtrlRef = useRef<ReturnType<typeof createHomePoseAnimation> | null>(null)
  const launchingRef = useRef(launching)
  launchingRef.current = launching
  const docHidden = useDocumentHidden()
  const gameRunning = useGameRunning()
  const isPaused = paused || docHidden || gameRunning
  const isPausedRef = useRef(isPaused)
  isPausedRef.current = isPaused
  const [skinReady, setSkinReady] = useState(false)
  const { settings } = useSettings()
  const motionOff = !settings.motion

  // WebGL SkinViewer 实例按画布尺寸与动效模式常驻，避免贴图/账号就绪时销毁重建闪烁
  useEffect(() => {
    const canvas = canvasRef.current
    if (!canvas) return
    const viewer = new SkinViewer({ canvas, width, height, renderPaused: isPausedRef.current })
    viewer.zoom = mode === 'poses' ? 0.86 : 0.9
    viewer.autoRotate = mode === 'walk' && !motionOff
    viewer.renderPaused = isPausedRef.current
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
    const viewer = viewerRef.current
    if (!viewer) return
    viewer.renderPaused = isPaused
  }, [isPaused])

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
        .then(() => {
          if (cancelled) return
          if (viewer.renderPaused) {
            viewer.render()
          }
          setSkinReady(true)
        })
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

/** 自动读取并缓存微软正版 / 外置登录（Yggdrasil）真实皮肤的 2D 头像组件 */
export function AccountHead({ account, size = 52 }: { account: Account; size?: number }) {
  const skin = useAccountSkin(account)
  return (
    <PlayerHead
      skin={account.skin ?? 'steve'}
      name={skin ? undefined : (account.kind === 'microsoft' ? account.name : undefined)}
      texture={skin?.dataUrl}
      size={size}
    />
  )
}
