/* 全局设置、主题/壁纸、多语言、系统内存与版本检查 */
import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react'
import type { Instance } from '../types'
import {
  loadConfig, saveConfig, setNetConfig, getSystemMemory, getSystemInfo,
  listWallpapers as listDesktopWallpapers,
  readWallpaperFile as readDesktopWallpaperFile,
  pickWallpaper as pickDesktopWallpaper,
  openBackgroundDir as openDesktopBackgroundDir,
  checkAppUpdate, getCrashRulesStatus, updateCrashRules, isCancelledError,
  SystemMemoryStats, AppUpdateInfo,
} from '../api/desktop'
import { extractMonetSeedFromUrl, buildMonetTokens, applyMonetToRoot } from '../utils/monet'
import { GAME_RUNNING_EVENT } from '../utils/useDocumentHidden'
import { I18nKey, ResolvedLocale, resolveLocale, setActiveLocale, t as translate } from '../i18n'
import {
  Settings, SETTINGS_KEY, loadLocalFallback, fromAppConfig, toAppConfig,
  resolveInstanceDisplayWith, ResolvedInstanceDisplay,
} from './mappers'
import { useUi } from './UiContext'

export interface SettingsContextValue {
  settings: Settings
  setSettings: (patch: Partial<Settings>) => void
  replaceSettings: (next: Settings) => void
  completeOnboarding: () => void
  locale: ResolvedLocale
  t: (key: I18nKey, vars?: Record<string, string | number>) => string
  wallpaperUrl: string | null
  wallpaperList: string[]
  wallpaperName: string | null
  monetSwatches: string[]
  monetActive: boolean
  pickCustomWallpaper: () => Promise<void>
  openBackgroundDir: () => Promise<void>
  nextWallpaper: () => Promise<void>
  refreshWallpapers: () => Promise<void>
  sysMemory: SystemMemoryStats | null
  refreshSysMemory: () => void
  resolveInstanceDisplay: (inst: Instance) => ResolvedInstanceDisplay
  appVersion: string
  appUpdate: AppUpdateInfo | null
  checkingUpdate: boolean
  checkForUpdate: (silent?: boolean, channelOverride?: 'stable' | 'beta') => Promise<AppUpdateInfo | null>
  /** 全局隔离策略保存后的递增版本号，供 InstancesProvider 订阅刷新 */
  globalIsoVersion: number
}

const SettingsCtx = createContext<SettingsContextValue>(null as unknown as SettingsContextValue)

export function SettingsProvider({ children }: { children: React.ReactNode }) {
  const { toast, setShowOnboarding, openModal } = useUi()
  const [settings, setSettingsState] = useState<Settings>(loadLocalFallback)
  const [configLoaded, setConfigLoaded] = useState(false)
  const [resolvedTheme, setResolvedTheme] = useState<'light' | 'dark'>('light')
  const [wallpaperList, setWallpaperList] = useState<string[]>([])
  const [wallpaperIndex, setWallpaperIndex] = useState(0)
  const [wallpaperUrl, setWallpaperUrl] = useState<string | null>(null)
  const [monetSeed, setMonetSeed] = useState<number | null>(null)
  const [monetSwatches, setMonetSwatches] = useState<string[]>([])
  const [sysMemory, setSysMemory] = useState<SystemMemoryStats | null>(null)
  const [appVersion, setAppVersion] = useState('0.5.0')
  const [appUpdate, setAppUpdate] = useState<AppUpdateInfo | null>(null)
  const [checkingUpdate, setCheckingUpdate] = useState(false)
  const [globalIsoVersion, setGlobalIsoVersion] = useState(0)

  const locale = resolveLocale(settings.language)
  setActiveLocale(locale)
  const t = useCallback((key: I18nKey, vars?: Record<string, string | number>) => translate(key, vars), [locale])

  const prevGlobalIsoRef = useRef<string>('')
  useEffect(() => {
    const root = document.documentElement
    const mq = window.matchMedia('(prefers-color-scheme: dark)')
    const apply = () => {
      const theme: 'light' | 'dark' = settings.theme === 'system' ? (mq.matches ? 'dark' : 'light') : settings.theme
      setResolvedTheme(theme)
      root.dataset.theme = theme
      root.dataset.accent = settings.accent
      root.dataset.motion = settings.motion ? 'on' : 'off'
      root.style.fontSize = `${14 * settings.fontScale / 100}px`
      root.lang = resolveLocale(settings.language)
    }
    apply()
    mq.addEventListener('change', apply)
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings))
    if (configLoaded) {
      const isoSig = `${settings.isolation}|${settings.customGameDir}`
      const isoChanged = prevGlobalIsoRef.current !== '' && prevGlobalIsoRef.current !== isoSig
      prevGlobalIsoRef.current = isoSig
      const timer = window.setTimeout(() => {
        void saveConfig(toAppConfig(settings))
          .then(() => {
            if (isoChanged) setGlobalIsoVersion(v => v + 1)
          })
          .catch(() => {})
      }, 250)
      return () => { mq.removeEventListener('change', apply); window.clearTimeout(timer) }
    }
    return () => mq.removeEventListener('change', apply)
  }, [settings, configLoaded])

  /* 启动时加载 config.json、内存与版本信息 */
  useEffect(() => {
    let alive = true
    loadConfig()
      .then(cfg => {
        if (!alive) return
        const mapped = fromAppConfig(cfg)
        setSettingsState(mapped)
        setConfigLoaded(true)
        if (!mapped.onboardingCompleted) {
          setShowOnboarding(true)
        }
        if (mapped.autoCheckUpdate) {
          checkAppUpdate(mapped.updateChannel)
            .then(info => {
              if (!alive || !info.has_update) return
              setAppUpdate(info)
              if (mapped.onboardingCompleted) {
                openModal({ type: 'app-update', info })
              }
            })
            .catch(() => {})
        }
        if (mapped.autoUpdateCrashRules) {
          getCrashRulesStatus()
            .then(st => {
              const nowSec = Math.floor(Date.now() / 1000)
              const lastSec = st.updated_at ? Number(st.updated_at) : 0
              if (!lastSec || nowSec - lastSec > 86400) {
                return updateCrashRules().catch(() => undefined)
              }
            })
            .catch(() => {})
        }
      })
      .catch(() => { if (alive) setConfigLoaded(true) })
    getSystemMemory().then(m => { if (alive) setSysMemory(m) }).catch(() => {})
    getSystemInfo().then(info => { if (alive && info.app_version) setAppVersion(info.app_version) }).catch(() => {})
    return () => { alive = false }
  }, [setShowOnboarding, openModal])

  const wpReqSeqRef = useRef(0)
  const wpListRef = useRef<string[]>([])
  wpListRef.current = wallpaperList
  const wpIndexRef = useRef(0)
  wpIndexRef.current = wallpaperIndex

  const loadWallpaperByIndex = useCallback(async (list: string[], idx: number) => {
    const seq = ++wpReqSeqRef.current
    if (list.length === 0) {
      setWallpaperUrl(null)
      setMonetSeed(null)
      return
    }
    const safeIdx = ((idx % list.length) + list.length) % list.length
    const name = list[safeIdx]
    try {
      const url = await readDesktopWallpaperFile(name)
      if (seq !== wpReqSeqRef.current) return
      if (!url) {
        setWallpaperUrl(null)
        setMonetSeed(null)
        return
      }
      // 预先提取 Monet 种子色再同步更新壁纸与配色，让交叉淡入与主题色渐变同步衔接
      let seed: number | null = null
      try {
        seed = await extractMonetSeedFromUrl(url, name)
      } catch {
        seed = null
      }
      if (seq !== wpReqSeqRef.current) return
      setWallpaperIndex(safeIdx)
      setWallpaperUrl(url)
      setMonetSeed(seed)
    } catch {
      if (seq === wpReqSeqRef.current) {
        setWallpaperUrl(null)
        setMonetSeed(null)
      }
    }
  }, [])

  const refreshWallpapers = useCallback(async () => {
    try {
      const raw = await listDesktopWallpapers()
      const list = Array.isArray(raw) ? raw : []
      setWallpaperList(list)
      if (settings.wallpaperMode !== 'custom' || list.length === 0) {
        setWallpaperUrl(null)
        setMonetSeed(null)
        return
      }
      const nextIdx = wpIndexRef.current < list.length ? wpIndexRef.current : 0
      await loadWallpaperByIndex(list, nextIdx)
    } catch {
      setWallpaperList([])
    }
  }, [settings.wallpaperMode, loadWallpaperByIndex])

  /* 启动或切换背景模式时扫描 PMCL/background/ */
  useEffect(() => {
    if (!configLoaded) return
    if (settings.wallpaperMode !== 'custom') {
      ++wpReqSeqRef.current
      setWallpaperUrl(null)
      setMonetSeed(null)
      void listDesktopWallpapers().then(raw => setWallpaperList(Array.isArray(raw) ? raw : [])).catch(() => {})
      return
    }
    let alive = true
    listDesktopWallpapers()
      .then(raw => {
        if (!alive) return
        const list = Array.isArray(raw) ? raw : []
        setWallpaperList(list)
        if (list.length === 0) {
          setWallpaperUrl(null)
          setMonetSeed(null)
          return
        }
        // 多图时首次进入随机选一张作为起始壁纸
        const startIdx = list.length > 1 ? Math.floor(Math.random() * list.length) : 0
        void loadWallpaperByIndex(list, startIdx)
      })
      .catch(() => {
        if (alive) {
          setWallpaperList([])
          setWallpaperUrl(null)
          setMonetSeed(null)
        }
      })
    return () => { alive = false }
  }, [configLoaded, settings.wallpaperMode, loadWallpaperByIndex])

  const gameRunningRef = useRef(false)
  useEffect(() => {
    const onGameRunning = (ev: Event) => {
      const detail = (ev as CustomEvent<{ running?: boolean }>).detail
      gameRunningRef.current = Boolean(detail?.running)
    }
    window.addEventListener(GAME_RUNNING_EVENT, onGameRunning)
    return () => window.removeEventListener(GAME_RUNNING_EVENT, onGameRunning)
  }, [])

  /* 多图自动轮换定时器（页面隐藏或游戏运行期间自动跳过） */
  useEffect(() => {
    if (!configLoaded || settings.wallpaperMode !== 'custom') return
    if (wallpaperList.length < 2 || settings.wallpaperInterval <= 0) return
    const timer = window.setInterval(() => {
      if (document.hidden || gameRunningRef.current) return
      const list = wpListRef.current
      if (list.length < 2) return
      void loadWallpaperByIndex(list, wpIndexRef.current + 1)
    }, settings.wallpaperInterval * 1000)
    return () => window.clearInterval(timer)
  }, [configLoaded, settings.wallpaperMode, settings.wallpaperInterval, wallpaperList.length, loadWallpaperByIndex])

  /* Monet 主题色同步应用到根元素（浅/深色切换时实时重算映射） */
  useEffect(() => {
    if (settings.wallpaperMode === 'custom' && wallpaperUrl && monetSeed !== null) {
      const tokens = buildMonetTokens(monetSeed, resolvedTheme)
      applyMonetToRoot(tokens)
      setMonetSwatches(tokens.swatches)
    } else {
      applyMonetToRoot(null)
      setMonetSwatches([])
    }
  }, [settings.wallpaperMode, wallpaperUrl, monetSeed, resolvedTheme])

  useEffect(() => {
    void setNetConfig(
      settings.proxy,
      settings.proxyUrl,
      settings.source === 'custom' ? settings.customMirror : undefined,
    ).catch(() => {})
  }, [settings.proxy, settings.proxyUrl, settings.source, settings.customMirror])

  const setSettings = useCallback((patch: Partial<Settings>) => setSettingsState(s => {
    const next = { ...s, ...patch }
    if (patch.wallpaperMode !== undefined) {
      next.wallpaper = patch.wallpaperMode === 'custom'
    } else if (patch.wallpaper !== undefined) {
      next.wallpaperMode = patch.wallpaper ? 'custom' : 'off'
    }
    return next
  }), [])

  const replaceSettings = useCallback((next: Settings) => setSettingsState(next), [])

  const completeOnboarding = useCallback(() => {
    setShowOnboarding(false)
    setSettingsState(prev => {
      const next = { ...prev, onboardingCompleted: true }
      void saveConfig(toAppConfig(next)).catch(() => {})
      return next
    })
  }, [setShowOnboarding])

  const pickCustomWallpaper = useCallback(async () => {
    try {
      const raw = await pickDesktopWallpaper()
      const list = Array.isArray(raw) ? raw : []
      setWallpaperList(list)
      setSettings({ wallpaperMode: 'custom', wallpaper: true })
      if (list.length > 0) {
        await loadWallpaperByIndex(list, list.length - 1)
      }
      toast(translate('set.wpSavedToast'), 'success')
    } catch (e) {
      if (!isCancelledError(e)) toast(String(e), 'danger')
    }
  }, [setSettings, loadWallpaperByIndex, toast])

  const openBackgroundDir = useCallback(async () => {
    try {
      await openDesktopBackgroundDir()
    } catch (e) {
      toast(String(e), 'danger')
    }
  }, [toast])

  const nextWallpaper = useCallback(async () => {
    try {
      const raw = await listDesktopWallpapers()
      const list = Array.isArray(raw) ? raw : []
      setWallpaperList(list)
      if (list.length === 0) {
        setWallpaperUrl(null)
        setMonetSeed(null)
        return
      }
      const nextIdx = list.length > 1 ? (wpIndexRef.current + 1) % list.length : 0
      await loadWallpaperByIndex(list, nextIdx)
    } catch { /* ignore */ }
  }, [loadWallpaperByIndex])

  const refreshSysMemory = useCallback(() => {
    void getSystemMemory().then(setSysMemory).catch(() => {})
  }, [])

  const resolveInstanceDisplay = useCallback(
    (inst: Instance) => resolveInstanceDisplayWith(inst, settings, sysMemory),
    [settings, sysMemory],
  )

  const checkForUpdate = useCallback(async (silent = false, channelOverride?: 'stable' | 'beta') => {
    setCheckingUpdate(true)
    try {
      const info = await checkAppUpdate(channelOverride ?? settings.updateChannel)
      setAppUpdate(info)
      if (info.has_update) {
        openModal({ type: 'app-update', info })
      } else if (!silent) {
        toast(translate('upd.upToDate', { ver: info.current_version }), 'success')
      }
      return info
    } catch (e) {
      if (!silent) toast(translate('upd.failed', { err: String(e) }), 'danger')
      return null
    } finally {
      setCheckingUpdate(false)
    }
  }, [settings.updateChannel, toast, openModal])

  const wallpaperName = wallpaperList[wallpaperIndex] ?? null
  const monetActive = settings.wallpaperMode === 'custom' && !!wallpaperUrl && monetSeed !== null

  const value = useMemo<SettingsContextValue>(() => ({
    settings, setSettings, replaceSettings, completeOnboarding,
    locale, t,
    wallpaperUrl, wallpaperList, wallpaperName, monetSwatches, monetActive,
    pickCustomWallpaper, openBackgroundDir, nextWallpaper, refreshWallpapers,
    sysMemory, refreshSysMemory, resolveInstanceDisplay,
    appVersion, appUpdate, checkingUpdate, checkForUpdate,
    globalIsoVersion,
  }), [
    settings, setSettings, replaceSettings, completeOnboarding,
    locale, t,
    wallpaperUrl, wallpaperList, wallpaperName, monetSwatches, monetActive,
    pickCustomWallpaper, openBackgroundDir, nextWallpaper, refreshWallpapers,
    sysMemory, refreshSysMemory, resolveInstanceDisplay,
    appVersion, appUpdate, checkingUpdate, checkForUpdate,
    globalIsoVersion,
  ])

  return <SettingsCtx.Provider value={value}>{children}</SettingsCtx.Provider>
}

export const useSettings = () => useContext(SettingsCtx)
