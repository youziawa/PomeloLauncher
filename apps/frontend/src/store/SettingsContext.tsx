/* 全局设置、主题/壁纸、多语言、系统内存与版本检查 */
import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react'
import type { Instance } from '../types'
import {
  loadConfig, saveConfig, setNetConfig, getSystemMemory, getSystemInfo,
  pickWallpaper as pickDesktopWallpaper,
  pickWallpaperFolder as pickDesktopWallpaperFolder,
  readWallpaper as readDesktopWallpaper,
  clearWallpaper as clearDesktopWallpaper,
  checkAppUpdate, getCrashRulesStatus, updateCrashRules, isCancelledError,
  SystemMemoryStats, AppUpdateInfo,
} from '../api/desktop'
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
  pickCustomWallpaper: () => Promise<void>
  pickRandomWallpaperFolder: () => Promise<void>
  rerollWallpaper: () => Promise<void>
  clearCustomWallpaper: () => Promise<void>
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
  const { toast, setShowOnboarding } = useUi()
  const [settings, setSettingsState] = useState<Settings>(loadLocalFallback)
  const [configLoaded, setConfigLoaded] = useState(false)
  const [wallpaperUrl, setWallpaperUrl] = useState<string | null>(null)
  const [sysMemory, setSysMemory] = useState<SystemMemoryStats | null>(null)
  const [appVersion, setAppVersion] = useState('0.2.1')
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
      const theme = settings.theme === 'system' ? (mq.matches ? 'dark' : 'light') : settings.theme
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
              if (alive && info.has_update) setAppUpdate(info)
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
  }, [setShowOnboarding])

  useEffect(() => {
    if (!configLoaded) return
    if (settings.wallpaperMode === 'custom' || settings.wallpaperMode === 'folder') {
      readDesktopWallpaper().then(setWallpaperUrl).catch(() => setWallpaperUrl(null))
    } else {
      setWallpaperUrl(null)
    }
  }, [configLoaded, settings.wallpaperMode, settings.wallpaperFolder])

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
      next.wallpaper = patch.wallpaperMode !== 'off'
    } else if (patch.wallpaper !== undefined) {
      next.wallpaperMode = patch.wallpaper ? (s.wallpaperMode === 'off' ? 'builtin' : s.wallpaperMode) : 'off'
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
      const url = await pickDesktopWallpaper()
      setWallpaperUrl(url)
      setSettings({ wallpaperMode: 'custom', wallpaper: true })
      toast(translate('set.wpSavedToast'), 'success')
    } catch (e) {
      if (!isCancelledError(e)) toast(String(e), 'danger')
    }
  }, [setSettings, toast])

  const pickRandomWallpaperFolder = useCallback(async () => {
    try {
      const url = await pickDesktopWallpaperFolder()
      const cfg = await loadConfig()
      setSettings({ wallpaperMode: 'folder', wallpaper: true, wallpaperFolder: cfg.wallpaper_folder || '' })
      setWallpaperUrl(url)
      toast(translate('set.wpSavedToast'), 'success')
    } catch (e) {
      if (!isCancelledError(e)) toast(String(e), 'danger')
    }
  }, [setSettings, toast])

  const rerollWallpaper = useCallback(async () => {
    try {
      const url = await readDesktopWallpaper()
      if (url) setWallpaperUrl(url)
    } catch { /* ignore */ }
  }, [])

  const clearCustomWallpaper = useCallback(async () => {
    try {
      await clearDesktopWallpaper()
      setWallpaperUrl(null)
      setSettings({ wallpaperMode: 'off', wallpaper: false })
      toast(translate('set.wpClearedToast'), 'info')
    } catch (e) {
      toast(String(e), 'danger')
    }
  }, [setSettings, toast])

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
      if (!silent) {
        if (info.has_update) {
          toast(translate('upd.foundTitle', { ver: info.latest_version }), 'info')
        } else {
          toast(translate('upd.upToDate', { ver: info.current_version }), 'success')
        }
      }
      return info
    } catch (e) {
      if (!silent) toast(translate('upd.failed', { err: String(e) }), 'danger')
      return null
    } finally {
      setCheckingUpdate(false)
    }
  }, [settings.updateChannel, toast])

  const value = useMemo<SettingsContextValue>(() => ({
    settings, setSettings, replaceSettings, completeOnboarding,
    locale, t,
    wallpaperUrl, pickCustomWallpaper, pickRandomWallpaperFolder, rerollWallpaper, clearCustomWallpaper,
    sysMemory, refreshSysMemory, resolveInstanceDisplay,
    appVersion, appUpdate, checkingUpdate, checkForUpdate,
    globalIsoVersion,
  }), [
    settings, setSettings, replaceSettings, completeOnboarding,
    locale, t,
    wallpaperUrl, pickCustomWallpaper, pickRandomWallpaperFolder, rerollWallpaper, clearCustomWallpaper,
    sysMemory, refreshSysMemory, resolveInstanceDisplay,
    appVersion, appUpdate, checkingUpdate, checkForUpdate,
    globalIsoVersion,
  ])

  return <SettingsCtx.Provider value={value}>{children}</SettingsCtx.Provider>
}

export const useSettings = () => useContext(SettingsCtx)
