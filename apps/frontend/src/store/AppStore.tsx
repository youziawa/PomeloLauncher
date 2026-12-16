/* PomeloLauncher — 全局桌面状态管理（Tauri 2 IPC + config.json 持久化） */
import React, { createContext, useContext, useEffect, useRef, useState, useCallback } from 'react'
import {
  Instance, Account, ResourceItem, DownloadTask, IconKind,
  uid, LoaderType, TagColor, IsolationMode, recommendMemoryMB,
} from '../types'
import {
  listInstances as listDesktopInstances, listAccounts as listDesktopAccounts,
  addOfflineAccount, removeAccount as removeDesktopAccount, installInstance as installDesktopInstance,
  installMod as installDesktopMod, installCurseFile, installCurseDep, importMrpack,
  installOnlineModpack as installDesktopOnlineModpack, setNetConfig,
  loadConfig, saveConfig, getSystemMemory, getSystemInfo, AppConfig, SystemMemoryStats,
  readLog as readDesktopLog, exportHelpPack, diagnoseCrash,
  launchInstance as launchDesktopInstance, stopGame as stopDesktopGame, cancelLaunch as cancelDesktopLaunch,
  onInstallProgress, onLaunchProgress, onGameExit, onGameLog, onQuickLaunch,
  updateInstance as updateDesktopInstance,
  renameInstance as renameDesktopInstance,
  cloneInstance as cloneDesktopInstance,
  verifyInstance as verifyDesktopInstance,
  repairInstance as repairDesktopInstance,
  exportLaunchScript, exportMrpack, setModEnabled,
  createInstance as createDesktopInstance,
  changeInstanceLoader,
  pickWallpaper as pickDesktopWallpaper,
  pickWallpaperFolder as pickDesktopWallpaperFolder,
  readWallpaper as readDesktopWallpaper,
  clearWallpaper as clearDesktopWallpaper,
  pauseDownloadTask, resumeDownloadTask, cancelDownloadTask,
  installZuluJava as installDesktopZuluJava, ZuluPackageInfo,
  checkAppUpdate, downloadAndApplyUpdate, AppUpdateInfo,
  getCrashRulesStatus, updateCrashRules,
  updateModpack as updateDesktopModpack, ModpackUpdateInfo,
  preflightCheckInstance, PreflightReport,
  DesktopInstance, DesktopAccount, VerifyReport,
} from '../api/desktop'
import { I18nKey, LocaleSetting, ResolvedLocale, resolveLocale, setActiveLocale, t as translate } from '../i18n'

export type Page = 'home' | 'instances' | 'resources' | 'downloads' | 'accounts' | 'settings' | 'about'

export type WallpaperMode = 'off' | 'builtin' | 'custom' | 'folder'

export interface Settings {
  theme: 'light' | 'dark' | 'system'
  accent: string
  language: LocaleSetting
  wallpaper: boolean
  wallpaperMode: WallpaperMode
  wallpaperOpacity: number
  wallpaperBlur: number
  wallpaperFolder: string
  motion: boolean
  fontScale: number
  visibility: string
  memory: number
  autoMemory: boolean
  preflight: boolean
  source: string
  customMirror: string
  concurrency: number
  proxy: string
  proxyUrl: string
  telemetry: boolean
  redact: boolean
  curseforgeKey: string
  isolation: IsolationMode
  customGameDir: string
  defaultGc: string
  javaPath: string
  jvmArgs: string
  windowWidth: number
  windowHeight: number
  fullscreen: boolean
  autoServer: string
  updateChannel: 'stable' | 'beta'
  autoCheckUpdate: boolean
  autoUpdateCrashRules: boolean
  onboardingCompleted: boolean
}

const defaultSettings: Settings = {
  theme: 'light', accent: 'green', language: 'zh-Hans',
  wallpaper: false, wallpaperMode: 'off', wallpaperOpacity: 18, wallpaperBlur: 0, wallpaperFolder: '',
  motion: true, fontScale: 100,
  visibility: 'hide', memory: 4096, autoMemory: true, preflight: true,
  source: 'bmclapi', customMirror: '', concurrency: 32, proxy: 'system', proxyUrl: '',
  telemetry: false, redact: true, curseforgeKey: '', isolation: 'full', customGameDir: '', defaultGc: 'g1',
  javaPath: '', jvmArgs: '', windowWidth: 854, windowHeight: 480, fullscreen: false, autoServer: '',
  updateChannel: 'stable', autoCheckUpdate: true, autoUpdateCrashRules: true, onboardingCompleted: true,
}

export function fromAppConfig(c: AppConfig): Settings {
  const mode: WallpaperMode =
    c.wallpaper_mode === 'builtin' || c.wallpaper_mode === 'custom' || c.wallpaper_mode === 'folder' || c.wallpaper_mode === 'off'
      ? c.wallpaper_mode
      : (c.wallpaper ? 'builtin' : 'off')
  const lang: LocaleSetting =
    c.language === 'system' || c.language === 'zh-Hans' || c.language === 'zh-Hant' || c.language === 'en'
      ? c.language
      : 'zh-Hans'
  return {
    theme: c.theme === 'dark' || c.theme === 'system' ? c.theme : 'light',
    accent: c.accent || 'green',
    language: lang,
    wallpaper: mode !== 'off',
    wallpaperMode: mode,
    wallpaperOpacity: c.wallpaper_opacity || 18,
    wallpaperBlur: c.wallpaper_blur ?? 0,
    wallpaperFolder: c.wallpaper_folder || '',
    motion: c.motion !== false,
    fontScale: c.font_scale || 100,
    visibility: c.visibility || 'hide',
    memory: c.memory || 4096,
    autoMemory: c.auto_memory !== false,
    preflight: c.preflight !== false,
    source: c.source || 'bmclapi',
    customMirror: c.custom_mirror || '',
    concurrency: c.concurrency || 32,
    proxy: c.proxy || 'system',
    proxyUrl: c.proxy_url || '',
    telemetry: !!c.telemetry,
    redact: c.redact !== false,
    curseforgeKey: c.curseforge_key || '',
    isolation: c.isolation === 'off' || c.isolation === 'saves' || c.isolation === 'custom' ? c.isolation : 'full',
    customGameDir: c.custom_game_dir || '',
    defaultGc: c.default_gc || 'g1',
    javaPath: c.java_path || '',
    jvmArgs: c.jvm_args || '',
    windowWidth: c.window_width || 854,
    windowHeight: c.window_height || 480,
    fullscreen: !!c.fullscreen,
    autoServer: c.auto_server || '',
    updateChannel: c.update_channel === 'beta' ? 'beta' : 'stable',
    autoCheckUpdate: c.auto_check_update !== false,
    autoUpdateCrashRules: c.auto_update_crash_rules !== false,
    onboardingCompleted: !!c.onboarding_completed,
  }
}

function toAppConfig(s: Settings): AppConfig {
  return {
    theme: s.theme,
    accent: s.accent,
    language: s.language,
    wallpaper: s.wallpaperMode !== 'off',
    wallpaper_mode: s.wallpaperMode,
    wallpaper_opacity: s.wallpaperOpacity,
    wallpaper_blur: s.wallpaperBlur,
    wallpaper_folder: s.wallpaperFolder,
    motion: s.motion,
    font_scale: s.fontScale,
    visibility: s.visibility,
    memory: s.memory,
    auto_memory: s.autoMemory,
    preflight: s.preflight,
    isolation: s.isolation,
    custom_game_dir: s.customGameDir,
    default_gc: s.defaultGc,
    java_path: s.javaPath,
    jvm_args: s.jvmArgs,
    window_width: s.windowWidth,
    window_height: s.windowHeight,
    fullscreen: s.fullscreen,
    auto_server: s.autoServer,
    source: s.source,
    custom_mirror: s.customMirror,
    concurrency: s.concurrency,
    proxy: s.proxy,
    proxy_url: s.proxyUrl,
    telemetry: s.telemetry,
    redact: s.redact,
    curseforge_key: s.curseforgeKey,
    update_channel: s.updateChannel,
    auto_check_update: s.autoCheckUpdate,
    auto_update_crash_rules: s.autoUpdateCrashRules,
    onboarding_completed: s.onboardingCompleted,
  }
}

export interface Toast { id: string; text: string; kind: 'success' | 'info' | 'warning' | 'danger' }
export type ModalState =
  | null
  | { type: 'add-account'; yggdrasil?: string }
  | { type: 'install'; res: ResourceItem }
  | { type: 'new-instance' }
  | { type: 'crash' }
  | { type: 'export-pack'; inst: Instance }
  | { type: 'preflight'; inst: Instance; report: PreflightReport; serverOverride?: string }

export interface LaunchProgressState {
  active: boolean
  instanceId: string
  instanceName: string
  step: number
  total: number
  percent: number
  phase: string
  message: string
  error?: string
}

export interface CrashReport {
  instanceId: string
  code: number
  log: string
  ruleId: string
  severity: string
  title: string
  cause: string
  suggestion: string
  culpritMod?: string
}

interface Ctx {
  page: Page; go: (p: Page) => void
  detailId: string | null; openDetail: (id: string | null) => void
  instances: Instance[]
  loadingInstances: boolean
  currentId: string; setCurrentId: (id: string) => void
  accounts: Account[]; currentAccId: string; setCurrentAccId: (id: string) => void
  addAccount: (a: Account) => void; removeAccount: (id: string) => void
  downloads: DownloadTask[]
  clearDone: () => void
  pauseDownload: (id: string) => void
  resumeDownload: (id: string) => void
  cancelDownload: (id: string) => void
  retryDownload: (id: string) => void
  removeDownload: (id: string) => void
  locale: ResolvedLocale
  t: (key: I18nKey, vars?: Record<string, string | number>) => string
  wallpaperUrl: string | null
  pickCustomWallpaper: () => Promise<void>
  pickRandomWallpaperFolder: () => Promise<void>
  rerollWallpaper: () => Promise<void>
  clearCustomWallpaper: () => Promise<void>
  startLaunch: (id?: string, serverOverride?: string, skipPreflight?: boolean) => void
  stopLaunch: () => void
  cancelCurrentLaunch: () => void
  dismissLaunchError: () => void
  repairAndRelaunch: (id: string) => void
  launchProgress: LaunchProgressState | null
  exportHelp: (targetId?: string) => void
  disableCulpritAndRelaunch: () => void
  crashReport: CrashReport | null
  refreshAccounts: () => void
  reloadInstances: () => Promise<void>
  dropInstance: (id: string) => void
  settings: Settings; setSettings: (patch: Partial<Settings>) => void; replaceSettings: (s: Settings) => void
  sysMemory: SystemMemoryStats | null; refreshSysMemory: () => void
  resolveInstanceDisplay: (inst: Instance) => {
    usesGlobal: boolean
    effectiveIsolation: IsolationMode
    effectiveCustomDir: string
    autoMemory: boolean
    memoryMB: number
    javaLabel: string
    gc: string
  }
  settingsCatRequest: string | null; clearSettingsCatRequest: () => void
  openGlobalLaunchSettings: () => void
  openNetworkSettings: () => void
  appVersion: string
  appUpdate: AppUpdateInfo | null
  showOnboarding: boolean
  openOnboarding: () => void
  completeOnboarding: () => void
  checkingUpdate: boolean
  applyingUpdate: boolean
  checkForUpdate: (silent?: boolean, channelOverride?: 'stable' | 'beta') => Promise<AppUpdateInfo | null>
  applyAppUpdate: (info: AppUpdateInfo) => Promise<void>
  updateInstanceModpack: (id: string, info: ModpackUpdateInfo) => void
  pendingResCat: string | null; consumePendingResCat: () => string | null
  openJavaDownload: () => void
  installZulu: (pkg: ZuluPackageInfo, onDone?: () => void) => void
  toasts: Toast[]; toast: (text: string, kind?: Toast['kind']) => void
  modal: ModalState; openModal: (m: ModalState) => void; closeModal: () => void
  installResource: (res: ResourceItem, withDeps: boolean, targetId?: string, versionId?: string) => void
  installOnlineModpack: (res: ResourceItem, instanceName: string, versionId?: string) => void
  createInstance: (name: string, ver: string, loader: LoaderType, loaderVersion?: string, withApi?: boolean) => void
  importPack: () => void
  installGame: (id: string) => void
  changeLoader: (id: string, loader: LoaderType, loaderVersion?: string, withApi?: boolean) => Promise<void>
  updateInstance: (id: string, patch: Partial<Instance>) => void
  renameInstance: (id: string, name: string) => Promise<void>
  cloneInstance: (id: string, name: string, includeSaves?: boolean) => Promise<void>
  verifyAndRepair: (id: string) => Promise<VerifyReport>
  runRepair: (id: string) => Promise<void>
  exportScript: (id: string) => Promise<void>
  exportPack: (id: string, opts: { includeMods: boolean; includeConfig: boolean; includeResourcepacks: boolean; includeShaderpacks: boolean }) => Promise<void>
  liveLogs: Record<string, string[]>
  dLaunch: { instanceId: string | null; pid: number | null; startedAt: number }
}

const AppCtx = createContext<Ctx>(null as unknown as Ctx)
export const useApp = () => useContext(AppCtx)

const SETTINGS_KEY = 'pomelo-settings'

function loadLocalFallback(): Settings {
  try {
    const raw = localStorage.getItem(SETTINGS_KEY) ?? localStorage.getItem('pomelo-demo-settings')
    if (raw) return { ...defaultSettings, ...JSON.parse(raw) }
  } catch { /* 忽略 */ }
  return defaultSettings
}

function mapDesktopInstance(d: DesktopInstance): Instance {
  const loaderMap: Record<string, LoaderType> = {
    vanilla: 'Vanilla', fabric: 'Fabric', forge: 'Forge', neoforge: 'NeoForge', quilt: 'Quilt',
  }
  const icon: IconKind =
    d.loader === 'forge' || d.loader === 'neoforge' ? 'gear'
      : d.loader === 'fabric' || d.loader === 'quilt' ? 'grass'
        : 'island'
  const validTags: TagColor[] = ['green', 'blue', 'yellow', 'pink', 'purple', 'teal']
  const tag = validTags.includes(d.tag as TagColor) ? (d.tag as TagColor) : undefined
  return {
    id: d.id,
    name: d.name,
    mcVersion: d.mc_version,
    loader: loaderMap[d.loader] ?? 'Vanilla',
    loaderVersion: d.loader_version,
    icon,
    lastPlayed: d.last_played ?? '',
    playTimeSecs: d.play_time_secs ?? 0,
    modsCount: d.mods_count ?? 0,
    hasCustomIcon: !!d.has_custom_icon,
    memoryMB: d.memory_mb,
    autoMemory: d.auto_memory,
    java: d.java_path ? `自定义 (${d.java_path.split(/[\\/]/).pop()})` : 'Java（自动匹配）',
    javaPath: d.java_path,
    usesGlobal: d.uses_global !== false,
    isolation: d.isolation === 'off' || d.isolation === 'saves' || d.isolation === 'custom' ? d.isolation : 'full',
    customGameDir: d.custom_game_dir,
    installed: d.installed,
    favorite: !!d.favorite,
    tag,
    gc: d.gc || 'g1',
    jvmArgs: d.jvm_args,
    windowWidth: d.window_width,
    windowHeight: d.window_height,
    fullscreen: !!d.fullscreen,
    autoServer: d.auto_server,
    lastAccountId: d.last_account_id,
    modpack: d.modpack,
  }
}

function safeHost(url: string) {
  try { return new URL(url).host } catch { return url }
}

function mapDesktopAccount(a: DesktopAccount): Account {
  return {
    id: a.uuid,
    name: a.name,
    kind: a.kind === 'microsoft' ? 'microsoft' : a.kind === 'authlib' ? 'authlib' : 'offline',
    server: a.yggdrasil ? safeHost(a.yggdrasil) : undefined,
    yggdrasil: a.yggdrasil,
    skin: a.skin === 'alex' ? 'alex' : 'steve',
  }
}

export function AppProvider({ children }: { children: React.ReactNode }) {
  const [page, setPage] = useState<Page>('home')
  const [detailId, setDetailId] = useState<string | null>(null)
  const [instances, setInstances] = useState<Instance[]>([])
  const instancesRef = useRef<Instance[]>(instances)
  instancesRef.current = instances
  const [loadingInstances, setLoadingInstances] = useState(true)
  const [currentId, setCurrentId] = useState('')
  const [accounts, setAccounts] = useState<Account[]>([])
  const [currentAccId, setCurrentAccIdState] = useState('')
  const [settings, setSettingsState] = useState<Settings>(loadLocalFallback)
  const [configLoaded, setConfigLoaded] = useState(false)
  const [toasts, setToasts] = useState<Toast[]>([])
  const [modal, setModal] = useState<ModalState>(null)
  const [downloads, setDownloads] = useState<DownloadTask[]>([])
  const [liveLogs, setLiveLogs] = useState<Record<string, string[]>>({})
  const [dLaunch, setDLaunch] = useState<{ instanceId: string | null; pid: number | null; startedAt: number }>({
    instanceId: null, pid: null, startedAt: 0,
  })
  const [launchProgress, setLaunchProgress] = useState<LaunchProgressState | null>(null)
  const launchDoneTimerRef = useRef<number | null>(null)
  const launchProgressRef = useRef<LaunchProgressState | null>(null)
  launchProgressRef.current = launchProgress
  const [crashReport, setCrashReport] = useState<CrashReport | null>(null)
  const [sysMemory, setSysMemory] = useState<SystemMemoryStats | null>(null)
  const [settingsCatRequest, setSettingsCatRequest] = useState<string | null>(null)
  const [pendingResCat, setPendingResCat] = useState<string | null>(null)
  const [appVersion, setAppVersion] = useState('0.2.0')
  const [appUpdate, setAppUpdate] = useState<AppUpdateInfo | null>(null)
  const [showOnboarding, setShowOnboarding] = useState(false)
  const [checkingUpdate, setCheckingUpdate] = useState(false)
  const [applyingUpdate, setApplyingUpdate] = useState(false)
  const preflightingRef = useRef(false)
  const [, setClockTick] = useState(0)
  const dLaunchRef = useRef(dLaunch)
  dLaunchRef.current = dLaunch
  const taskStatusRef = useRef<Record<string, DownloadTask['status']>>({})
  const retryMapRef = useRef<Map<string, () => void>>(new Map())
  const [wallpaperUrl, setWallpaperUrl] = useState<string | null>(null)

  const locale = resolveLocale(settings.language)
  setActiveLocale(locale)
  const t = useCallback((key: I18nKey, vars?: Record<string, string | number>) => translate(key, vars), [locale])

  useEffect(() => {
    const map: Record<string, DownloadTask['status']> = {}
    for (const d of downloads) map[d.id] = d.status
    taskStatusRef.current = map
  }, [downloads])

  /* 游戏运行态秒表刷新 */
  useEffect(() => {
    if (!dLaunch.instanceId) return
    const t = setInterval(() => setClockTick(n => n + 1), 1000)
    return () => clearInterval(t)
  }, [dLaunch.instanceId])

  const prevGlobalIsoRef = useRef<string>('')
  /* 设置应用到文档 + 持久化到 config.json */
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
            if (isoChanged) {
              void listDesktopInstances().then(list => setInstances(list.map(mapDesktopInstance))).catch(() => {})
            }
          })
          .catch(() => {})
      }, 250)
      return () => { mq.removeEventListener('change', apply); window.clearTimeout(timer) }
    }
    return () => mq.removeEventListener('change', apply)
  }, [settings, configLoaded])

  const toast = useCallback((text: string, kind: Toast['kind'] = 'info') => {
    const id = uid('t')
    setToasts(ts => [...ts.slice(-3), { id, text, kind }])
    setTimeout(() => setToasts(ts => ts.filter(t => t.id !== id)), 4200)
  }, [])

  /* 启动时加载 config.json、真实实例与账户 */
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
    setLoadingInstances(true)
    listDesktopInstances()
      .then(list => {
        if (!alive) return
        const mapped = list.map(mapDesktopInstance)
        setInstances(mapped)
        if (mapped.length > 0) {
          setCurrentId(prev => (mapped.some(i => i.id === prev) ? prev : mapped[0].id))
        }
      })
      .catch(e => console.warn('list_instances failed', e))
      .finally(() => { if (alive) setLoadingInstances(false) })
    listDesktopAccounts()
      .then(accs => {
        if (!alive) return
        const mapped = accs.map(mapDesktopAccount)
        setAccounts(mapped)
        if (mapped.length > 0) setCurrentAccIdState(prev => prev || mapped[0].id)
      })
      .catch(e => console.warn('list_accounts failed', e))
    return () => { alive = false }
  }, [])

  useEffect(() => {
    if (!currentId || accounts.length === 0) return
    const inst = instances.find(i => i.id === currentId)
    if (inst?.lastAccountId && accounts.some(a => a.id === inst.lastAccountId)) {
      setCurrentAccIdState(prev => (prev === inst.lastAccountId ? prev : inst.lastAccountId!))
    } else {
      setCurrentAccIdState(prev => (accounts.some(a => a.id === prev) ? prev : accounts[0].id))
    }
  }, [currentId, instances, accounts])

  const setCurrentAccId = useCallback((id: string) => {
    setCurrentAccIdState(id)
    if (!currentId || !id) return
    setInstances(list => list.map(i => (i.id === currentId ? { ...i, lastAccountId: id } : i)))
    void updateDesktopInstance(currentId, { lastAccountId: id }).catch(() => {})
  }, [currentId])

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

  /* 实时日志流事件 */
  useEffect(() => {
    let un: (() => void) | undefined
    onGameLog(({ id, line }) => {
      setLiveLogs(prev => {
        const cur = prev[id] ?? []
        const next = cur.length >= 600 ? [...cur.slice(-500), line] : [...cur, line]
        return { ...prev, [id]: next }
      })
    }).then(u => { un = u }).catch(() => {})
    return () => { un?.() }
  }, [])

  /* 桌面快捷方式 --launch <id> 直达启动 */
  const startLaunchRef = useRef<(id?: string) => void>(() => {})
  useEffect(() => {
    let un: (() => void) | undefined
    onQuickLaunch(id => {
      if (id) {
        setCurrentId(id)
        startLaunchRef.current(id)
      }
    }).then(u => { un = u }).catch(() => {})
    return () => { un?.() }
  }, [])

  /* 启动多阶段进度事件 */
  useEffect(() => {
    let un: (() => void) | undefined
    let disposed = false
    onLaunchProgress(p => {
      if (disposed) return
      setLaunchProgress(prev => {
        if (prev && prev.instanceId !== p.instance_id && prev.active) return prev
        const instName = prev?.instanceId === p.instance_id
          ? prev.instanceName
          : (instancesRef.current.find(i => i.id === p.instance_id)?.name ?? p.instance_id)
        return {
          active: true,
          instanceId: p.instance_id,
          instanceName: instName,
          step: p.step,
          total: p.total,
          percent: Math.max(prev?.active ? prev.percent : 0, p.percent),
          phase: p.phase,
          message: p.message,
        }
      })
    }).then(u => {
      if (disposed) u()
      else un = u
    }).catch(() => {})
    return () => {
      disposed = true
      un?.()
    }
  }, [])

  /* 游戏退出事件：更新时间统计 + 非零退出码走 Rust TOML 崩溃规则诊断 */
  useEffect(() => {
    let un: (() => void) | undefined
    onGameExit(ev => {
      const instId = ev?.instance_id || dLaunchRef.current.instanceId || ''
      setDLaunch({ instanceId: null, pid: null, startedAt: 0 })
      if (launchDoneTimerRef.current !== null) {
        window.clearTimeout(launchDoneTimerRef.current)
        launchDoneTimerRef.current = null
      }
      setLaunchProgress(prev => (prev?.active ? null : prev))
      void listDesktopInstances().then(list => setInstances(list.map(mapDesktopInstance))).catch(() => {})
      const n = typeof ev?.code === 'number' ? ev.code : -1
      if (n !== 0 && instId) {
        readDesktopLog(instId, 300)
          .then(async log => {
            const diag = ev.diagnosis ?? await diagnoseCrash(instId).catch(() => null)
            setCrashReport({
              instanceId: instId,
              code: n,
              log,
              ruleId: diag?.rule_id ?? 'unknown',
              severity: diag?.severity ?? 'major',
              title: diag?.title ?? translate('crash.title'),
              cause: diag?.cause ?? translate('crash.exitCode', { code: n }),
              suggestion: diag?.suggestion ?? translate('crash.fallbackSuggestion'),
              culpritMod: diag?.culprit_mod,
            })
            setModal({ type: 'crash' })
          })
          .catch(() => {
            setCrashReport({
              instanceId: instId,
              code: n,
              log: '',
              ruleId: 'unknown',
              severity: 'major',
              title: translate('crash.title'),
              cause: translate('crash.exitCode', { code: n }),
              suggestion: translate('crash.fallbackSuggestion'),
            })
            setModal({ type: 'crash' })
          })
      } else {
        toast(translate('toast.gameExited'), 'info')
      }
    }).then(u => { un = u }).catch(() => {})
    return () => { un?.() }
  }, [toast])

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

  const pickCustomWallpaper = useCallback(async () => {
    try {
      const url = await pickDesktopWallpaper()
      setWallpaperUrl(url)
      setSettings({ wallpaperMode: 'custom', wallpaper: true })
      toast(translate('set.wpSavedToast'), 'success')
    } catch (e) {
      if (String(e) !== '已取消') toast(String(e), 'danger')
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
      if (String(e) !== '已取消') toast(String(e), 'danger')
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

  const attachTaskProgress = useCallback((taskId: string, formatName: (msg: string) => string) => {
    const sample = { t: performance.now(), bytes: 0, speed: 0 }
    return onInstallProgress(p => {
      if (p.task_id && p.task_id !== taskId) return
      const curStatus = taskStatusRef.current[taskId]
      if (curStatus === 'paused' || curStatus === 'cancelled') return
      const now = performance.now()
      const dt = (now - sample.t) / 1000
      const got = p.bytes ?? 0
      if (p.phase === 'resolve') {
        sample.speed = 0
        sample.t = now
        sample.bytes = got
      } else if (got < sample.bytes) {
        sample.bytes = got
        sample.t = now
        sample.speed = 0
      } else if (dt >= 0.4) {
        sample.speed = (got - sample.bytes) / dt / (1024 * 1024)
        sample.t = now
        sample.bytes = got
      }
      setDownloads(ts => ts.map(item => item.id === taskId && item.status === 'downloading' ? {
        ...item,
        progress: p.total ? Math.min(99, (p.current / p.total) * 100) : item.progress,
        speedMBs: sample.speed,
        receivedMB: got / (1024 * 1024),
        name: formatName(p.message),
      } : item))
    })
  }, [])

  const isCancelErr = (e: unknown, taskId: string) =>
    taskStatusRef.current[taskId] === 'cancelled' || String(e).includes('已取消')

  const pauseDownload = useCallback((id: string) => {
    taskStatusRef.current[id] = 'paused'
    setDownloads(ts => ts.map(t => t.id === id && t.status === 'downloading' ? { ...t, status: 'paused', speedMBs: 0 } : t))
    void pauseDownloadTask(id)
    toast(translate('dl.pausedToast'), 'info')
  }, [toast])

  const resumeDownload = useCallback((id: string) => {
    taskStatusRef.current[id] = 'downloading'
    setDownloads(ts => ts.map(t => t.id === id && t.status === 'paused' ? { ...t, status: 'downloading' } : t))
    void resumeDownloadTask(id)
    toast(translate('dl.resumedToast'), 'info')
  }, [toast])

  const cancelDownload = useCallback((id: string) => {
    taskStatusRef.current[id] = 'cancelled'
    setDownloads(ts => ts.map(t => t.id === id ? { ...t, status: 'cancelled', speedMBs: 0, error: translate('dl.cancelledMsg') } : t))
    void cancelDownloadTask(id)
    toast(translate('dl.cancellingToast'), 'info')
  }, [toast])

  const retryDownload = useCallback((id: string) => {
    const fn = retryMapRef.current.get(id)
    if (fn) fn()
  }, [])

  const removeDownload = useCallback((id: string) => {
    retryMapRef.current.delete(id)
    setDownloads(ts => ts.filter(t => t.id !== id))
  }, [])

  const startLaunch = useCallback((id?: string, serverOverride?: string, skipPreflight = false) => {
    if (launchProgressRef.current?.active || preflightingRef.current) {
      setPage('home')
      setDetailId(null)
      return
    }
    const inst = instances.find(i => i.id === (id ?? currentId))
    if (!inst) { toast(translate('toast.noInstSelected'), 'warning'); return }
    if (!inst.installed) {
      setCurrentId(inst.id)
      setPage('home')
      setDetailId(null)
      toast(translate('toast.installFirst'), 'warning')
      return
    }
    const targetAccId = (id && id !== currentId && inst.lastAccountId && accounts.some(a => a.id === inst.lastAccountId))
      ? inst.lastAccountId
      : currentAccId
    const acc = accounts.find(a => a.id === targetAccId) ?? accounts[0]
    if (!acc) {
      toast(translate('toast.addAccountFirst'), 'warning')
      setModal({ type: 'add-account' })
      return
    }

    const proceed = () => {
      if (launchProgressRef.current?.active) return
      if (launchDoneTimerRef.current !== null) {
        window.clearTimeout(launchDoneTimerRef.current)
        launchDoneTimerRef.current = null
      }
      setCurrentId(inst.id)
      setCurrentAccIdState(acc.id)
      setInstances(list => list.map(i => (i.id === inst.id ? { ...i, lastAccountId: acc.id } : i)))
      setPage('home')
      setDetailId(null)
      setLiveLogs(prev => ({ ...prev, [inst.id]: [] }))
      setLaunchProgress({
        active: true,
        instanceId: inst.id,
        instanceName: inst.name,
        step: 1,
        total: 6,
        percent: 8,
        phase: 'preflight',
        message: translate('launch.initMsg'),
      })
      launchDesktopInstance(inst.id, acc.id, inst.memoryMB, settings.preflight, serverOverride, settings.visibility)
        .then(pid => {
          setDLaunch({ instanceId: inst.id, pid, startedAt: Date.now() })
          setLaunchProgress(prev => prev ? {
            ...prev,
            active: true,
            step: 6,
            total: 6,
            percent: 100,
            phase: 'ready',
            message: translate('launch.waitingWindow'),
          } : null)
          launchDoneTimerRef.current = window.setTimeout(() => {
            setLaunchProgress(prev => (prev?.active && prev.instanceId === inst.id ? null : prev))
            launchDoneTimerRef.current = null
          }, 1400)
          toast(serverOverride ? translate('toast.launchedDirect', { server: serverOverride }) : translate('toast.launched'), 'success')
        })
        .catch(e => {
          const msg = String(e)
          if (msg.includes('已取消')) {
            setLaunchProgress(null)
            toast(translate('launch.cancelledToast'), 'info')
            return
          }
          setLaunchProgress(prev => ({
            active: false,
            instanceId: inst.id,
            instanceName: inst.name,
            step: prev?.step ?? 1,
            total: 6,
            percent: prev?.percent ?? 10,
            phase: 'error',
            message: translate('launch.failedTitle'),
            error: msg,
          }))
          toast(translate('toast.launchFailed', { err: msg }), 'danger')
        })
    }

    if (settings.preflight && !skipPreflight) {
      preflightingRef.current = true
      setLaunchProgress({
        active: true,
        instanceId: inst.id,
        instanceName: inst.name,
        step: 1,
        total: 6,
        percent: 5,
        phase: 'preflight',
        message: translate('launch.initMsg'),
      })
      preflightCheckInstance(inst.id)
        .then(report => {
          preflightingRef.current = false
          if (!report.ok && (report.missing_deps.length > 0 || report.warnings.length > 0)) {
            setLaunchProgress(null)
            setModal({ type: 'preflight', inst, report, serverOverride })
          } else {
            setLaunchProgress(null)
            launchProgressRef.current = null
            proceed()
          }
        })
        .catch(() => {
          preflightingRef.current = false
          setLaunchProgress(null)
          launchProgressRef.current = null
          proceed()
        })
      return
    }
    proceed()
  }, [currentId, instances, accounts, currentAccId, toast, settings.preflight, settings.visibility])
  startLaunchRef.current = startLaunch

  const cancelCurrentLaunch = useCallback(() => {
    void cancelDesktopLaunch()
    if (launchDoneTimerRef.current !== null) {
      window.clearTimeout(launchDoneTimerRef.current)
      launchDoneTimerRef.current = null
    }
    setLaunchProgress(null)
    toast(translate('launch.cancelledToast'), 'info')
  }, [toast])

  const dismissLaunchError = useCallback(() => {
    setLaunchProgress(prev => (prev && !prev.active ? null : prev))
  }, [])

  const stopLaunch = useCallback(() => {
    stopDesktopGame()
      .then(() => {
        setDLaunch({ instanceId: null, pid: null, startedAt: 0 })
        toast(translate('toast.gameStopped'), 'info')
      })
      .catch(e => toast(translate('toast.stopFailed', { err: String(e) }), 'danger'))
  }, [toast])

  const disableCulpritAndRelaunch = useCallback(() => {
    if (!crashReport?.culpritMod) return
    const modName = crashReport.culpritMod
    const instId = crashReport.instanceId
    setModEnabled(instId, modName, false)
      .then(() => {
        setModal(null)
        toast(translate('toast.culpritDisabled', { mod: modName }), 'success')
        startLaunch(instId)
      })
      .catch(e => toast(translate('toast.disableModFail', { err: String(e) }), 'danger'))
  }, [crashReport, startLaunch, toast])

  const exportHelp = useCallback((targetId?: string) => {
    const id = targetId || crashReport?.instanceId || dLaunchRef.current.instanceId || currentId
    exportHelpPack(id)
      .then(path => toast(translate('toast.helpExported', { path }), 'success'))
      .catch(e => {
        if (String(e) !== '已取消') toast(String(e), 'danger')
      })
  }, [toast, currentId, crashReport])

  const dropInstance = useCallback((id: string) => {
    setInstances(list => list.filter(i => i.id !== id))
    setCurrentId(prev => (prev === id ? '' : prev))
    setDetailId(prev => (prev === id ? null : prev))
  }, [])

  const reloadInstances = useCallback(() => {
    setLoadingInstances(true)
    return listDesktopInstances()
      .then(list => {
        const mapped = list.map(mapDesktopInstance)
        setInstances(mapped)
        setCurrentId(prev => (mapped.some(i => i.id === prev) ? prev : mapped[0]?.id ?? ''))
        setDetailId(prev => (prev && mapped.some(i => i.id === prev) ? prev : null))
      })
      .catch(e => { console.warn('reload instances failed', e); throw e })
      .finally(() => setLoadingInstances(false))
  }, [])

  const refreshAccounts = useCallback(() => {
    listDesktopAccounts()
      .then(list => {
        const mapped = list.map(mapDesktopAccount)
        setAccounts(mapped)
        setCurrentAccIdState(prev => (mapped.some(a => a.id === prev) ? prev : mapped[0]?.id ?? ''))
      })
      .catch(e => console.warn('refresh accounts failed', e))
  }, [])

  const installResource = useCallback((res: ResourceItem, withDeps: boolean, targetId?: string, versionId?: string) => {
    const target = instances.find(i => i.id === (targetId ?? currentId))
    setModal(null)
    if (!target) { toast(translate('toast.noTargetInst'), 'warning'); return }
    if (res.category === 'modpack' || (res.source === 'curseforge' && res.category === 'world')) {
      toast(res.category === 'modpack' ? translate('toast.packUseImport') : translate('toast.worldUnsupported'), 'warning')
      return
    }
    const taskId = `real-mod-${res.id}-${target.id}-${Date.now()}`
    const fromCurse = res.source === 'curseforge'
    const startJob = () => {
      taskStatusRef.current[taskId] = 'downloading'
      setDownloads(ts => [
        {
          id: taskId,
          name: `${res.zhName}（${res.name}）→ ${target.name}`,
          kind: res.category === 'mod' ? 'mod' : 'pack',
          sizeMB: 0, progress: 5, speedMBs: 0, status: 'downloading',
          source: fromCurse ? 'CurseForge' : 'Modrinth',
          instanceName: target.name,
          canControl: true, canRetry: true,
        },
        ...ts.filter(t => t.id !== taskId),
      ])
      ;(async () => {
        let off: (() => void) | undefined
        try {
          off = await attachTaskProgress(taskId, msg => `${msg} → ${target.name}`)
          if (withDeps && res.deps) {
            for (const dep of res.deps) {
              if (dep.installed) continue
              if (dep.disabledFile) {
                await setModEnabled(target.id, dep.disabledFile, true)
                continue
              }
              if (dep.curseId) {
                await installCurseDep(target.id, dep.curseId, dep.id, dep.name, settings.curseforgeKey, taskId)
              } else {
                await installDesktopMod(target.id, dep.id, 'mod', undefined, taskId, true)
              }
            }
          }
          const fname = fromCurse
            ? await installCurseFile(target.id, res.curseId ?? 0, Number(versionId), res.category, settings.curseforgeKey, taskId)
            : res.slug
              ? await installDesktopMod(target.id, res.slug, res.category, versionId, taskId)
              : await Promise.reject(new Error('No download source'))
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, speedMBs: 0, status: 'done', name: `${fname} → ${target.name}` } : t))
          toast(translate('toast.modInstalled', { inst: target.name, file: fname }), 'success')
        } catch (e) {
          if (isCancelErr(e, taskId)) {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
          } else {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
            toast(translate('toast.installFailed', { err: String(e) }), 'danger')
          }
        } finally {
          off?.()
        }
      })()
    }
    retryMapRef.current.set(taskId, startJob)
    startJob()
  }, [instances, currentId, settings.curseforgeKey, toast, attachTaskProgress])

  const installOnlineModpack = useCallback((res: ResourceItem, instanceName: string, versionId?: string) => {
    const cleanName = instanceName.trim() || (res.zhName || res.name)
    const fromCurse = res.source === 'curseforge'
    const taskId = `real-pack-online-${res.id}-${Date.now()}`
    setModal(null)
    setPage('downloads')
    toast(translate('toast.installingOnlinePack', { name: cleanName }), 'info')

    const runPack = () => {
      taskStatusRef.current[taskId] = 'downloading'
      setDownloads(ts => [
        {
          id: taskId,
          name: `${cleanName}（${res.name}）`,
          kind: 'pack',
          sizeMB: 0, progress: 2, speedMBs: 0, status: 'downloading',
          source: fromCurse ? 'CurseForge' : 'Modrinth',
          instanceName: cleanName,
          canControl: true, canRetry: true,
        },
        ...ts.filter(t => t.id !== taskId),
      ])
      ;(async () => {
        let off: (() => void) | undefined
        try {
          off = await attachTaskProgress(taskId, msg => `${cleanName}（${msg}）`)
          const result = await installDesktopOnlineModpack({
            source: fromCurse ? 'curseforge' : 'modrinth',
            instanceName: cleanName,
            slug: res.slug,
            versionId: fromCurse ? undefined : versionId,
            curseModId: res.curseId,
            curseFileId: fromCurse && versionId ? Number(versionId) : undefined,
            iconUrl: res.iconUrl,
            apiKey: settings.curseforgeKey,
            taskId,
          })
          const list = await listDesktopInstances()
          const mapped = list.map(mapDesktopInstance)
          setInstances(mapped)
          if (result.instance_id) setCurrentId(result.instance_id)
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, speedMBs: 0, status: 'done', name: result.summary } : t))
          toast(translate('toast.installedOnlinePack', { res: result.summary }), 'success')
        } catch (e) {
          if (isCancelErr(e, taskId)) {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
            toast(translate('toast.importCancelled'), 'info')
          } else {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
            toast(translate('toast.installFailed', { err: String(e) }), 'danger')
          }
        } finally {
          off?.()
        }
      })()
    }
    retryMapRef.current.set(taskId, runPack)
    runPack()
  }, [settings.curseforgeKey, toast, attachTaskProgress])

  const createInstance = useCallback((name: string, ver: string, loader: LoaderType, loaderVersion?: string, withApi?: boolean) => {
    const backendLoader = loader.toLowerCase()
    const verNote = loaderVersion ? ` ${loaderVersion}` : ''
    const displayLabel = loader === 'Vanilla' ? `${name}（${ver}）` : `${name}（${loader}${verNote}）`
    const taskId = `real-create-${Date.now()}`

    setModal(null)
    const runCreate = () => {
      taskStatusRef.current[taskId] = 'downloading'
      setPage('downloads')
      toast(
        loader === 'Vanilla'
          ? translate('toast.creatingVanilla', { name })
          : translate('toast.creatingModded', { name, loader, ver: verNote }),
        'info',
      )
      setDownloads(ts => [
        {
          id: taskId,
          name: translate('store.preparingCreate', { name, loader, ver: verNote }),
          kind: 'game',
          sizeMB: 0, progress: 2, speedMBs: 0, status: 'downloading',
          source: settings.source === 'official' ? 'Mojang' : 'BMCLAPI',
          instanceName: name,
          canControl: true, canRetry: true,
        },
        ...ts.filter(t => t.id !== taskId),
      ])

      ;(async () => {
        let off: (() => void) | undefined
        try {
          off = await attachTaskProgress(taskId, msg => `${name}（${msg}）`)
          const created = await createDesktopInstance(name, ver, backendLoader, loaderVersion, settings.isolation, withApi, taskId)
          const list = await listDesktopInstances()
          const mapped = list.map(mapDesktopInstance)
          setInstances(mapped)
          setCurrentId(created.id)
          setDownloads(ts => ts.map(t => t.id === taskId ? {
            ...t, progress: 100, status: 'done', speedMBs: 0, name: displayLabel,
          } : t))
          const apiNote = withApi && (loader === 'Fabric' || loader === 'Quilt') ? (loader === 'Quilt' ? ' + QSL' : ' + Fabric API') : ''
          toast(
            loader === 'Vanilla'
              ? translate('toast.createdVanilla', { name })
              : translate('toast.createdModded', { name, loader, ver: verNote, api: apiNote }),
            'success',
          )
        } catch (e) {
          if (isCancelErr(e, taskId)) {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0, name: displayLabel } : t))
            toast(translate('toast.createCancelled', { name }), 'info')
          } else {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e), name: displayLabel } : t))
            toast(translate('toast.createFailed', { err: String(e) }), 'danger')
          }
        } finally {
          off?.()
        }
      })()
    }
    retryMapRef.current.set(taskId, runCreate)
    runCreate()
  }, [settings.isolation, settings.source, toast, attachTaskProgress])

  const importPack = useCallback(() => {
    toast(translate('toast.importPickHint'), 'info')
    const taskId = `real-pack-${Date.now()}`
    let off: (() => void) | undefined
    ;(async () => {
      try {
        off = await attachTaskProgress(taskId, msg => msg)
        taskStatusRef.current[taskId] = 'downloading'
        setDownloads(ts => [
          {
            id: taskId,
            name: translate('store.importingPack'),
            kind: 'pack',
            sizeMB: 0, progress: 2, speedMBs: 0, status: 'downloading',
            source: 'Modrinth',
            canControl: true, canRetry: false,
          },
          ...ts,
        ])
        const res = await importMrpack(taskId)
        const list = await listDesktopInstances()
        setInstances(list.map(mapDesktopInstance))
        setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, speedMBs: 0, status: 'done', name: res } : t))
        toast(translate('toast.importedPack', { res }), 'success')
      } catch (e) {
        if (String(e) === '已取消' || isCancelErr(e, taskId)) {
          setDownloads(ts => ts.filter(t => t.id !== taskId || taskStatusRef.current[taskId] === 'cancelled'))
          if (taskStatusRef.current[taskId] === 'cancelled') {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
            toast(translate('toast.importCancelled'), 'info')
          }
        } else {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
          toast(String(e), 'danger')
        }
      } finally {
        off?.()
      }
    })()
  }, [toast, attachTaskProgress])

  const installGame = useCallback((id: string) => {
    const inst = instances.find(i => i.id === id)
    if (!inst || inst.installed) return
    const taskId = `real-${id}`
    const run = () => {
      taskStatusRef.current[taskId] = 'downloading'
      setDownloads(ts => [
        {
          id: taskId,
          name: translate('store.preparingGame', { ver: inst.mcVersion }),
          kind: 'game',
          sizeMB: 0, progress: 1, speedMBs: 0, status: 'downloading',
          source: settings.source === 'official' ? 'Mojang' : 'BMCLAPI',
          instanceName: inst.name,
          canControl: true, canRetry: true,
        },
        ...ts.filter(t => t.id !== taskId),
      ])
      ;(async () => {
        let off: (() => void) | undefined
        try {
          off = await attachTaskProgress(taskId, msg => `${inst.mcVersion}（${msg}）`)
          await installDesktopInstance(id, settings.source !== 'official', taskId)
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, status: 'done', speedMBs: 0, name: inst.mcVersion } : t))
          setInstances(list => list.map(i => i.id === id ? { ...i, installed: true } : i))
          toast(translate('toast.gameInstalled'), 'success')
        } catch (e) {
          if (isCancelErr(e, taskId)) {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0, name: inst.mcVersion } : t))
            toast(translate('toast.installCancelled'), 'info')
          } else {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e), name: inst.mcVersion } : t))
            toast(translate('toast.installFailed', { err: String(e) }), 'danger')
          }
        } finally {
          off?.()
        }
      })()
    }
    retryMapRef.current.set(taskId, run)
    run()
  }, [instances, toast, settings.source, attachTaskProgress])

  const value: Ctx = {
    page,
    go: p => { setPage(p); setDetailId(null) },
    detailId, openDetail: setDetailId,
    instances, loadingInstances, currentId, setCurrentId,
    accounts, currentAccId, setCurrentAccId,
    addAccount: a => {
      addOfflineAccount(a.name, a.skin === 'alex' ? 'alex' : 'steve')
        .then(list => {
          const mapped = list.map(mapDesktopAccount)
          setAccounts(mapped)
          const found = mapped.find(x => x.name === a.name)
          if (found) setCurrentAccId(found.id)
          toast(translate('toast.accAdded', { name: a.name }), 'success')
        })
        .catch(e => toast(translate('toast.addFailed', { err: String(e) }), 'danger'))
    },
    removeAccount: id => {
      removeDesktopAccount(id)
        .then(list => {
          const mapped = list.map(mapDesktopAccount)
          setAccounts(mapped)
          if (!mapped.some(x => x.id === currentAccId)) setCurrentAccIdState(mapped[0]?.id ?? '')
          toast(translate('toast.accRemoved'), 'info')
        })
        .catch(e => toast(translate('toast.deleteFailed', { err: String(e) }), 'danger'))
    },
    downloads,
    clearDone: () => setDownloads(ds => ds.filter(d => d.status !== 'done' && d.status !== 'cancelled')),
    pauseDownload, resumeDownload, cancelDownload, retryDownload, removeDownload,
    locale, t,
    wallpaperUrl, pickCustomWallpaper, pickRandomWallpaperFolder, rerollWallpaper, clearCustomWallpaper,
    startLaunch, stopLaunch, cancelCurrentLaunch, dismissLaunchError, launchProgress,
    repairAndRelaunch: (id: string) => {
      setLaunchProgress({
        active: true,
        instanceId: id,
        instanceName: instances.find(i => i.id === id)?.name ?? id,
        step: 4,
        total: 6,
        percent: 60,
        phase: 'files',
        message: translate('toast.repairing'),
      })
      void repairDesktopInstance(id)
        .then(() => reloadInstances())
        .then(() => {
          launchProgressRef.current = null
          setLaunchProgress(null)
          startLaunchRef.current(id)
        })
        .catch(e => {
          setLaunchProgress({
            active: false,
            instanceId: id,
            instanceName: instances.find(i => i.id === id)?.name ?? id,
            step: 4,
            total: 6,
            percent: 60,
            phase: 'error',
            message: translate('launch.failedTitle'),
            error: String(e),
          })
        })
    },
    exportHelp, disableCulpritAndRelaunch,
    settings, setSettings, replaceSettings,
    sysMemory,
    refreshSysMemory: () => { void getSystemMemory().then(setSysMemory).catch(() => {}) },
    resolveInstanceDisplay: (inst: Instance) => {
      const total = sysMemory?.total_mb ?? 16384
      const avail = sysMemory?.available_mb ?? 8192
      const usesGlobal = inst.usesGlobal !== false
      if (usesGlobal) {
        const auto = settings.autoMemory
        const memoryMB = auto ? recommendMemoryMB(avail, total, inst.loader, inst.modsCount) : settings.memory
        const javaLabel = settings.javaPath ? `Java (${settings.javaPath.split(/[\\/]/).pop()})` : translate('set.globalJavaAuto')
        return {
          usesGlobal: true,
          effectiveIsolation: settings.isolation,
          effectiveCustomDir: settings.customGameDir,
          autoMemory: auto,
          memoryMB,
          javaLabel,
          gc: settings.defaultGc || 'g1',
        }
      }
      const auto = !!inst.autoMemory
      const memoryMB = auto ? recommendMemoryMB(avail, total, inst.loader, inst.modsCount) : inst.memoryMB
      const javaLabel = inst.javaPath ? `Java (${inst.javaPath.split(/[\\/]/).pop()})` : translate('set.globalJavaAuto')
      return {
        usesGlobal: false,
        effectiveIsolation: inst.isolation,
        effectiveCustomDir: inst.customGameDir || '',
        autoMemory: auto,
        memoryMB,
        javaLabel,
        gc: inst.gc || 'g1',
      }
    },
    settingsCatRequest,
    clearSettingsCatRequest: () => setSettingsCatRequest(null),
    openGlobalLaunchSettings: () => { setSettingsCatRequest('game'); setPage('settings'); setDetailId(null) },
    openNetworkSettings: () => { setSettingsCatRequest('download'); setPage('settings'); setDetailId(null) },
    appVersion,
    appUpdate,
    checkingUpdate,
    applyingUpdate,
    checkForUpdate: async (silent = false, channelOverride?: 'stable' | 'beta') => {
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
    },
    applyAppUpdate: async (info: AppUpdateInfo) => {
      if (applyingUpdate) return
      if (!info.download_url) {
        toast(translate('upd.noAsset'), 'warning')
        return
      }
      setApplyingUpdate(true)
      const taskId = `app-update-${Date.now()}`
      taskStatusRef.current[taskId] = 'downloading'
      setPage('downloads')
      setDownloads(ts => [
        {
          id: taskId,
          name: `PomeloLauncher v${info.latest_version}`,
          kind: 'asset',
          sizeMB: info.asset_size ? info.asset_size / (1024 * 1024) : 0,
          progress: 2,
          speedMBs: 0,
          status: 'downloading',
          source: 'GitHub',
          canControl: true,
          canRetry: false,
        },
        ...ts,
      ])
      let off: (() => void) | undefined
      try {
        off = await attachTaskProgress(taskId, msg => `PomeloLauncher v${info.latest_version}（${msg}）`)
        await downloadAndApplyUpdate(info.download_url, info.sha256, taskId)
      } catch (e) {
        if (isCancelErr(e, taskId)) {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
        } else {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
          toast(translate('upd.applyFailed', { err: String(e) }), 'danger')
        }
      } finally {
        off?.()
        setApplyingUpdate(false)
      }
    },
    updateInstanceModpack: (id: string, info: ModpackUpdateInfo) => {
      if (downloads.some(d => d.id.startsWith(`mp-update-${id}-`) && (d.status === 'downloading' || d.status === 'paused'))) {
        setPage('downloads')
        return
      }
      const inst = instances.find(i => i.id === id)
      const name = inst?.name ?? id
      const taskId = `mp-update-${id}-${Date.now()}`
      taskStatusRef.current[taskId] = 'downloading'
      setPage('downloads')
      toast(translate('mp.updateToast', { name, ver: info.latest_version }), 'info')
      setDownloads(ts => [
        {
          id: taskId,
          name: `${name} → ${info.latest_version}`,
          kind: 'pack',
          sizeMB: 0,
          progress: 2,
          speedMBs: 0,
          status: 'downloading',
          source: info.source === 'curseforge' ? 'CurseForge' : 'Modrinth',
          instanceName: name,
          canControl: true,
          canRetry: false,
        },
        ...ts,
      ])
      ;(async () => {
        let off: (() => void) | undefined
        try {
          off = await attachTaskProgress(taskId, msg => `${name}（${msg}）`)
          const res = await updateDesktopModpack(id, info.latest_version_id, info.latest_curse_file_id, taskId)
          await reloadInstances()
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, status: 'done', speedMBs: 0, name: res.summary } : t))
          toast(translate('mp.updateDone', { res: res.summary }), 'success')
        } catch (e) {
          if (isCancelErr(e, taskId)) {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
            toast(translate('toast.importCancelled'), 'info')
          } else {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
            toast(translate('mp.updateFail', { err: String(e) }), 'danger')
          }
        } finally {
          off?.()
        }
      })()
    },
    pendingResCat,
    consumePendingResCat: () => {
      const v = pendingResCat
      if (v) setPendingResCat(null)
      return v
    },
    openJavaDownload: () => { setPendingResCat('java'); setPage('resources'); setDetailId(null) },
    installZulu: (pkg, onDone) => {
      const taskId = `zulu-${pkg.major}-${pkg.package_type}`
      const label = `Azul Zulu ${pkg.major} (${pkg.package_type.toUpperCase()})`
      const run = () => {
        taskStatusRef.current[taskId] = 'downloading'
        setDownloads(ts => [
          {
            id: taskId,
            name: label,
            kind: 'java',
            sizeMB: pkg.size ? pkg.size / (1024 * 1024) : 0,
            progress: 2,
            speedMBs: 0,
            status: 'downloading',
            source: 'Azul Zulu',
            canControl: true,
            canRetry: true,
          },
          ...ts.filter(t => t.id !== taskId),
        ])
        ;(async () => {
          let off: (() => void) | undefined
          try {
            off = await attachTaskProgress(taskId, msg => msg)
            await installDesktopZuluJava({
              major: pkg.major,
              packageType: pkg.package_type,
              packageUuid: pkg.package_uuid,
              downloadUrl: pkg.download_url,
              fileName: pkg.name,
              taskId,
            })
            setDownloads(ts => ts.map(t => (t.id === taskId ? { ...t, progress: 100, status: 'done', speedMBs: 0, name: label } : t)))
            toast(translate('zulu.installedToast', { major: pkg.major, pkg: pkg.package_type.toUpperCase() }), 'success')
            onDone?.()
          } catch (e) {
            if (isCancelErr(e, taskId)) {
              setDownloads(ts => ts.map(t => (t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0, name: label } : t)))
              toast(translate('zulu.cancelledToast', { major: pkg.major }), 'info')
            } else {
              setDownloads(ts => ts.map(t => (t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e), name: label } : t)))
              toast(translate('zulu.installFail', { err: String(e) }), 'danger')
            }
          } finally {
            off?.()
          }
        })()
      }
      retryMapRef.current.set(taskId, run)
      run()
    },
    toasts, toast,
    modal, openModal: setModal, closeModal: () => setModal(null),
    installResource, installOnlineModpack, createInstance, importPack, installGame,
    changeLoader: async (id, loader, loaderVersion, withApi) => {
      const inst = instances.find(i => i.id === id)
      const name = inst?.name ?? id
      const backendLoader = loader.toLowerCase()
      const isModded = loader !== 'Vanilla'
      const verNote = loaderVersion ? ` ${loaderVersion}` : ''
      const taskId = `real-loader-${id}-${Date.now()}`
      if (isModded) {
        taskStatusRef.current[taskId] = 'downloading'
        setDownloads(ts => [
          {
            id: taskId,
            name: translate('store.preparingLoader', { name, loader, ver: verNote }),
            kind: 'game',
            sizeMB: 0, progress: 2, speedMBs: 0, status: 'downloading',
            source: settings.source === 'official' ? 'Mojang' : 'BMCLAPI',
            instanceName: name,
            canControl: true, canRetry: false,
          },
          ...ts.filter(t => t.id !== taskId),
        ])
      }
      let off: (() => void) | undefined
      try {
        if (isModded) {
          off = await attachTaskProgress(taskId, msg => `${name}（${msg}）`)
        }
        const updated = await changeInstanceLoader(id, backendLoader, loaderVersion, withApi, isModded ? taskId : undefined)
        const mapped = mapDesktopInstance(updated)
        setInstances(list => list.map(i => i.id === id ? mapped : i))
        if (isModded) {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, status: 'done', speedMBs: 0, name: `${name}（${loader}${verNote}）` } : t))
        }
        toast(loader === 'Vanilla' ? translate('toast.loaderSwitchedVanilla', { ver: inst?.mcVersion ?? '' }) : translate('toast.loaderInstalled', { name, loader, ver: verNote }), 'success')
      } catch (e) {
        if (isModded) {
          if (isCancelErr(e, taskId)) {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
            toast(translate('toast.loaderCancelled'), 'info')
          } else {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
            toast(translate('toast.loaderFailed', { err: String(e) }), 'danger')
          }
        } else {
          toast(translate('toast.loaderFailed', { err: String(e) }), 'danger')
        }
        throw e
      } finally {
        off?.()
      }
    },
    dLaunch, crashReport, refreshAccounts, reloadInstances, dropInstance, liveLogs,
    showOnboarding,
    openOnboarding: () => setShowOnboarding(true),
    completeOnboarding: () => {
      setShowOnboarding(false)
      setSettingsState(prev => {
        const next = { ...prev, onboardingCompleted: true }
        void saveConfig(toAppConfig(next)).catch(() => {})
        return next
      })
    },
    updateInstance: (id, patch) => {
      updateDesktopInstance(id, {
        usesGlobal: patch.usesGlobal,
        memoryMb: patch.memoryMB,
        autoMemory: patch.autoMemory,
        javaPath: patch.javaPath,
        isolation: patch.isolation,
        customGameDir: patch.customGameDir,
        favorite: patch.favorite,
        tag: Object.prototype.hasOwnProperty.call(patch, 'tag') ? (patch.tag ?? '') : undefined,
        gc: patch.gc,
        jvmArgs: patch.jvmArgs,
        windowWidth: patch.windowWidth,
        windowHeight: patch.windowHeight,
        fullscreen: patch.fullscreen,
        autoServer: patch.autoServer,
        lastAccountId: patch.lastAccountId,
      })
        .then(d => {
          const mapped = mapDesktopInstance(d)
          setInstances(list => list.map(i => i.id === id ? mapped : i))
        })
        .catch(e => toast(String(e), 'danger'))
    },
    renameInstance: async (id, name) => {
      try {
        const d = await renameDesktopInstance(id, name)
        const mapped = mapDesktopInstance(d)
        setInstances(list => list.map(i => i.id === id ? mapped : i))
        if (currentId === id) setCurrentId(mapped.id)
        if (detailId === id) setDetailId(mapped.id)
        toast(translate('toast.renamed', { name: mapped.name }), 'success')
      } catch (e) {
        toast(String(e), 'danger')
      }
    },
    cloneInstance: async (id, name, includeSaves = false) => {
      try {
        await cloneDesktopInstance(id, name, includeSaves)
        await reloadInstances()
        toast(translate('toast.cloned', { name }), 'success')
      } catch (e) {
        toast(String(e), 'danger')
      }
    },
    verifyAndRepair: async id => verifyDesktopInstance(id),
    runRepair: async id => {
      const inst = instances.find(i => i.id === id)
      const name = inst?.name ?? id
      const taskId = `real-repair-${id}-${Date.now()}`
      taskStatusRef.current[taskId] = 'downloading'
      toast(translate('toast.repairing'), 'info')
      setDownloads(ts => [
        {
          id: taskId,
          name: translate('store.preparingRepair', { name }),
          kind: 'asset',
          sizeMB: 0, progress: 2, speedMBs: 0, status: 'downloading',
          source: settings.source === 'official' ? 'Mojang' : 'BMCLAPI',
          instanceName: name,
          canControl: true, canRetry: false,
        },
        ...ts,
      ])
      let off: (() => void) | undefined
      try {
        off = await attachTaskProgress(taskId, msg => `${name}（${msg}）`)
        await repairDesktopInstance(id, taskId)
        setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, status: 'done', speedMBs: 0, name: `${name} · ${translate('toast.repaired')}` } : t))
        await reloadInstances()
        toast(translate('toast.repaired'), 'success')
      } catch (e) {
        if (isCancelErr(e, taskId)) {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
          toast(translate('toast.repairCancelled'), 'info')
        } else {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
          toast(translate('toast.repairFailed', { err: String(e) }), 'danger')
        }
      } finally {
        off?.()
      }
    },
    exportScript: async id => {
      try {
        const acc = accounts.find(a => a.id === currentAccId)?.id ?? ''
        const out = await exportLaunchScript(id, acc)
        toast(translate('toast.scriptExported', { path: out }), 'success')
      } catch (e) {
        if (String(e) !== '已取消') toast(String(e), 'danger')
      }
    },
    exportPack: async (id, opts) => {
      try {
        const out = await exportMrpack(id, opts)
        toast(translate('toast.packExported', { path: out }), 'success')
      } catch (e) {
        if (String(e) !== '已取消') toast(String(e), 'danger')
      }
    },
  }

  return <AppCtx.Provider value={value}>{children}</AppCtx.Provider>
}
