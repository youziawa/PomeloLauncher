/* PomeloLauncher — 全局桌面状态管理（Tauri 2 IPC + config.json 持久化） */
import React, { createContext, useContext, useEffect, useRef, useState, useCallback } from 'react'
import {
  Instance, Account, ResourceItem, DownloadTask, IconKind,
  uid, LoaderType, TagColor, recommendMemoryMB,
} from './types'
import {
  listInstances as listDesktopInstances, listAccounts as listDesktopAccounts,
  addOfflineAccount, removeAccount as removeDesktopAccount, installInstance as installDesktopInstance,
  installMod as installDesktopMod, installCurseFile, importMrpack, setNetConfig,
  loadConfig, saveConfig, getSystemMemory, AppConfig, SystemMemoryStats,
  readLog as readDesktopLog, exportHelpPack, diagnoseCrash,
  launchInstance as launchDesktopInstance, stopGame as stopDesktopGame,
  onInstallProgress, onGameExit, onGameLog, onQuickLaunch,
  updateInstance as updateDesktopInstance,
  renameInstance as renameDesktopInstance,
  cloneInstance as cloneDesktopInstance,
  verifyInstance as verifyDesktopInstance,
  repairInstance as repairDesktopInstance,
  exportLaunchScript, exportMrpack, setModEnabled,
  createInstance as createDesktopInstance,
  changeInstanceLoader,
  DesktopInstance, DesktopAccount, VerifyReport,
} from './desktop'

export type Page = 'home' | 'instances' | 'resources' | 'downloads' | 'accounts' | 'settings'

export interface Settings {
  theme: 'light' | 'dark' | 'system'
  accent: string
  wallpaper: boolean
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
  isolation: 'off' | 'saves' | 'full'
  defaultGc: string
  javaPath: string
  jvmArgs: string
  windowWidth: number
  windowHeight: number
  fullscreen: boolean
  autoServer: string
}

const defaultSettings: Settings = {
  theme: 'light', accent: 'green', wallpaper: false, motion: true, fontScale: 100,
  visibility: 'hide', memory: 4096, autoMemory: true, preflight: true,
  source: 'bmclapi', customMirror: '', concurrency: 8, proxy: 'system', proxyUrl: '',
  telemetry: false, redact: true, curseforgeKey: '', isolation: 'full', defaultGc: 'g1',
  javaPath: '', jvmArgs: '', windowWidth: 854, windowHeight: 480, fullscreen: false, autoServer: '',
}

export function fromAppConfig(c: AppConfig): Settings {
  return {
    theme: c.theme === 'dark' || c.theme === 'system' ? c.theme : 'light',
    accent: c.accent || 'green',
    wallpaper: !!c.wallpaper,
    motion: c.motion !== false,
    fontScale: c.font_scale || 100,
    visibility: c.visibility || 'hide',
    memory: c.memory || 4096,
    autoMemory: c.auto_memory !== false,
    preflight: c.preflight !== false,
    source: c.source || 'bmclapi',
    customMirror: c.custom_mirror || '',
    concurrency: c.concurrency || 8,
    proxy: c.proxy || 'system',
    proxyUrl: c.proxy_url || '',
    telemetry: !!c.telemetry,
    redact: c.redact !== false,
    curseforgeKey: c.curseforge_key || '',
    isolation: c.isolation === 'off' || c.isolation === 'saves' ? c.isolation : 'full',
    defaultGc: c.default_gc || 'g1',
    javaPath: c.java_path || '',
    jvmArgs: c.jvm_args || '',
    windowWidth: c.window_width || 854,
    windowHeight: c.window_height || 480,
    fullscreen: !!c.fullscreen,
    autoServer: c.auto_server || '',
  }
}

function toAppConfig(s: Settings): AppConfig {
  return {
    theme: s.theme,
    accent: s.accent,
    wallpaper: s.wallpaper,
    motion: s.motion,
    font_scale: s.fontScale,
    visibility: s.visibility,
    memory: s.memory,
    auto_memory: s.autoMemory,
    preflight: s.preflight,
    isolation: s.isolation,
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
  startLaunch: (id?: string, serverOverride?: string) => void
  stopLaunch: () => void
  exportHelp: () => void
  disableCulpritAndRelaunch: () => void
  crashReport: CrashReport | null
  refreshAccounts: () => void
  reloadInstances: () => Promise<void>
  dropInstance: (id: string) => void
  settings: Settings; setSettings: (patch: Partial<Settings>) => void; replaceSettings: (s: Settings) => void
  sysMemory: SystemMemoryStats | null; refreshSysMemory: () => void
  resolveInstanceDisplay: (inst: Instance) => { usesGlobal: boolean; autoMemory: boolean; memoryMB: number; javaLabel: string; gc: string }
  settingsCatRequest: string | null; clearSettingsCatRequest: () => void
  openGlobalLaunchSettings: () => void
  toasts: Toast[]; toast: (text: string, kind?: Toast['kind']) => void
  modal: ModalState; openModal: (m: ModalState) => void; closeModal: () => void
  installedIds: string[]
  installResource: (res: ResourceItem, withDeps: boolean, targetId?: string, versionId?: string) => void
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
    isolation: d.isolation === 'off' || d.isolation === 'saves' ? d.isolation : 'full',
    installed: d.installed,
    favorite: !!d.favorite,
    tag,
    gc: d.gc || 'g1',
    jvmArgs: d.jvm_args,
    windowWidth: d.window_width,
    windowHeight: d.window_height,
    fullscreen: !!d.fullscreen,
    autoServer: d.auto_server,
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
  const [loadingInstances, setLoadingInstances] = useState(true)
  const [currentId, setCurrentId] = useState('')
  const [accounts, setAccounts] = useState<Account[]>([])
  const [currentAccId, setCurrentAccId] = useState('')
  const [settings, setSettingsState] = useState<Settings>(loadLocalFallback)
  const [configLoaded, setConfigLoaded] = useState(false)
  const [toasts, setToasts] = useState<Toast[]>([])
  const [modal, setModal] = useState<ModalState>(null)
  const [installedIds, setInstalledIds] = useState<string[]>([])
  const [downloads, setDownloads] = useState<DownloadTask[]>([])
  const [liveLogs, setLiveLogs] = useState<Record<string, string[]>>({})
  const [dLaunch, setDLaunch] = useState<{ instanceId: string | null; pid: number | null; startedAt: number }>({
    instanceId: null, pid: null, startedAt: 0,
  })
  const [crashReport, setCrashReport] = useState<CrashReport | null>(null)
  const [sysMemory, setSysMemory] = useState<SystemMemoryStats | null>(null)
  const [settingsCatRequest, setSettingsCatRequest] = useState<string | null>(null)
  const [, setClockTick] = useState(0)
  const dLaunchRef = useRef(dLaunch)
  dLaunchRef.current = dLaunch

  /* 游戏运行态秒表刷新 */
  useEffect(() => {
    if (!dLaunch.instanceId) return
    const t = setInterval(() => setClockTick(n => n + 1), 1000)
    return () => clearInterval(t)
  }, [dLaunch.instanceId])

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
    }
    apply()
    mq.addEventListener('change', apply)
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings))
    if (configLoaded) {
      const timer = window.setTimeout(() => {
        void saveConfig(toAppConfig(settings)).catch(() => {})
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
        setSettingsState(fromAppConfig(cfg))
        setConfigLoaded(true)
      })
      .catch(() => { if (alive) setConfigLoaded(true) })
    getSystemMemory().then(m => { if (alive) setSysMemory(m) }).catch(() => {})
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
        if (mapped.length > 0) setCurrentAccId(mapped[0].id)
      })
      .catch(e => console.warn('list_accounts failed', e))
    return () => { alive = false }
  }, [])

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

  /* 游戏退出事件：更新时间统计 + 非零退出码走 Rust TOML 崩溃规则诊断 */
  useEffect(() => {
    let un: (() => void) | undefined
    onGameExit(ev => {
      const instId = ev?.instance_id || dLaunchRef.current.instanceId || ''
      setDLaunch({ instanceId: null, pid: null, startedAt: 0 })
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
              title: diag?.title ?? '游戏崩溃',
              cause: diag?.cause ?? `进程以退出码 ${n} 异常结束。`,
              suggestion: diag?.suggestion ?? '导出脱敏求助包（.zip）发到社区或交给 AI 分析。',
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
              title: '游戏崩溃',
              cause: `进程退出码 ${n}`,
              suggestion: '导出求助包发到社区分析。',
            })
            setModal({ type: 'crash' })
          })
      } else {
        toast('游戏已退出', 'info')
      }
    }).then(u => { un = u }).catch(() => {})
    return () => { un?.() }
  }, [toast])

  const setSettings = useCallback((patch: Partial<Settings>) => setSettingsState(s => ({ ...s, ...patch })), [])
  const replaceSettings = useCallback((next: Settings) => setSettingsState(next), [])

  const startLaunch = useCallback((id?: string, serverOverride?: string) => {
    const inst = instances.find(i => i.id === (id ?? currentId))
    if (!inst) { toast('未选择实例', 'warning'); return }
    if (!inst.installed) { toast('请先安装游戏文件', 'warning'); return }
    const acc = accounts.find(a => a.id === currentAccId)
    if (!acc) {
      toast('请先添加账户（账户页）', 'warning')
      return
    }
    setCurrentId(inst.id)
    setPage('home')
    setDetailId(null)
    setLiveLogs(prev => ({ ...prev, [inst.id]: [] }))
    launchDesktopInstance(inst.id, acc.id, inst.memoryMB, settings.preflight, serverOverride, settings.visibility)
      .then(pid => {
        setDLaunch({ instanceId: inst.id, pid, startedAt: Date.now() })
        toast(serverOverride ? `已启动并准备加入 ${serverOverride}` : '游戏已启动，正在加载资源…', 'success')
      })
      .catch(e => toast(`启动失败：${e}`, 'danger'))
  }, [currentId, instances, accounts, currentAccId, toast, settings.preflight, settings.visibility])
  startLaunchRef.current = startLaunch

  const stopLaunch = useCallback(() => {
    stopDesktopGame()
      .then(() => {
        setDLaunch({ instanceId: null, pid: null, startedAt: 0 })
        toast('已结束游戏', 'info')
      })
      .catch(e => toast(`结束失败：${e}`, 'danger'))
  }, [toast])

  const disableCulpritAndRelaunch = useCallback(() => {
    if (!crashReport?.culpritMod) return
    const modName = crashReport.culpritMod
    const instId = crashReport.instanceId
    setModEnabled(instId, modName, false)
      .then(() => {
        setModal(null)
        toast(`已禁用疑似肇事模组 ${modName}，正在重启…`, 'success')
        startLaunch(instId)
      })
      .catch(e => toast(`禁用模组失败：${e}`, 'danger'))
  }, [crashReport, startLaunch, toast])

  const exportHelp = useCallback(() => {
    const id = crashReport?.instanceId ?? dLaunchRef.current.instanceId ?? currentId
    exportHelpPack(id)
      .then(path => toast(`求助包已导出（已脱敏 .zip）：${path}`, 'success'))
      .catch(e => toast(`导出失败：${e}`, 'danger'))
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
        setCurrentAccId(prev => (mapped.some(a => a.id === prev) ? prev : mapped[0]?.id ?? ''))
      })
      .catch(e => console.warn('refresh accounts failed', e))
  }, [])

  const installResource = useCallback((res: ResourceItem, withDeps: boolean, targetId?: string, versionId?: string) => {
    const target = instances.find(i => i.id === (targetId ?? currentId))
    setModal(null)
    if (!target) { toast('未选择目标实例', 'warning'); return }
    if (res.category === 'modpack' || (res.source === 'curseforge' && res.category === 'world')) {
      toast(res.category === 'modpack' ? '整合包请使用实例页「导入整合包」' : '世界文件暂不支持直接装入实例', 'warning')
      return
    }
    const taskId = `real-mod-${res.id}-${target.id}`
    const fromCurse = res.source === 'curseforge'
    setDownloads(ts => [
      { id: taskId, name: `${res.zhName}（${res.name}）→ ${target.name}`, kind: res.category === 'mod' ? 'mod' : 'pack', sizeMB: 0, progress: 5, speedMBs: 0, status: 'downloading', source: fromCurse ? 'CurseForge' : 'Modrinth', instanceName: target.name },
      ...ts.filter(t => t.id !== taskId),
    ])
    const job = (async () => {
      if (withDeps && res.deps) {
        for (const dep of res.deps) {
          await installDesktopMod(target.id, dep.id, 'mod')
        }
      }
      if (fromCurse) return installCurseFile(target.id, res.curseId ?? 0, Number(versionId), res.category, settings.curseforgeKey)
      if (res.slug) return installDesktopMod(target.id, res.slug, res.category, versionId)
      throw new Error('该资源没有可下载的来源')
    })()
    job
      .then(fname => {
        setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, status: 'done', name: `${fname} → ${target.name}` } : t))
        setInstalledIds(ids => [...ids, res.id])
        toast(`已安装到 ${target.name}：${fname}`, 'success')
      })
      .catch(e => {
        setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', error: String(e) } : t))
        toast(`安装失败：${e}`, 'danger')
      })
  }, [instances, currentId, settings.curseforgeKey, toast])

  const createInstance = useCallback((name: string, ver: string, loader: LoaderType, loaderVersion?: string, withApi?: boolean) => {
    const backendLoader = loader.toLowerCase()
    const isModded = loader !== 'Vanilla'
    const verNote = loaderVersion ? ` ${loaderVersion}` : ''
    const taskId = `real-create-${Date.now()}`

    setModal(null)
    if (isModded) {
      setPage('downloads')
      toast(`开始创建「${name}」，正在后台安装 ${loader}${verNote} 与游戏文件…`, 'info')
      setDownloads(ts => [
        {
          id: taskId,
          name: `${name}（准备 ${loader}${verNote}…）`,
          kind: 'game',
          sizeMB: 0,
          progress: 2,
          speedMBs: 0,
          status: 'downloading',
          source: settings.source === 'official' ? 'Mojang' : 'BMCLAPI',
          instanceName: name,
        },
        ...ts.filter(t => t.id !== taskId),
      ])
    } else {
      toast(`正在创建实例「${name}」…`, 'info')
    }

    ;(async () => {
      let off: (() => void) | undefined
      try {
        if (isModded) {
          const sample = { t: performance.now(), bytes: 0, speed: 0 }
          off = await onInstallProgress(p => {
            const now = performance.now()
            const dt = (now - sample.t) / 1000
            const got = p.bytes ?? 0
            if (dt >= 0.4 && got >= sample.bytes) {
              sample.speed = (got - sample.bytes) / dt / (1024 * 1024)
              sample.t = now
              sample.bytes = got
            }
            setDownloads(ts => ts.map(t => t.id === taskId ? {
              ...t,
              progress: p.total ? Math.min(99, (p.current / p.total) * 100) : 2,
              speedMBs: sample.speed,
              receivedMB: got / (1024 * 1024),
              name: `${name}（${p.message}）`,
            } : t))
          })
        }

        const created = await createDesktopInstance(name, ver, backendLoader, loaderVersion, settings.isolation, withApi)
        const list = await listDesktopInstances()
        const mapped = list.map(mapDesktopInstance)
        setInstances(mapped)
        setCurrentId(created.id)
        if (isModded) {
          setDownloads(ts => ts.map(t => t.id === taskId ? {
            ...t,
            progress: 100,
            status: 'done',
            speedMBs: 0,
            name: `${name}（${loader}${verNote}）`,
          } : t))
        } else {
          setPage('instances')
        }
        const apiNote = withApi && (loader === 'Fabric' || loader === 'Quilt') ? (loader === 'Quilt' ? '，并附带 QSL' : '，并附带 Fabric API') : ''
        toast(
          loader === 'Vanilla'
            ? `实例「${name}」已创建 · 游戏文件需在实例页确认安装`
            : `实例「${name}」已创建，${loader}${verNote} 与游戏文件安装完成${apiNote}`,
          'success',
        )
      } catch (e) {
        if (isModded) {
          setDownloads(ts => ts.map(t => t.id === taskId ? {
            ...t,
            status: 'error',
            speedMBs: 0,
            error: String(e),
            name: `${name}（${loader}${verNote}）`,
          } : t))
        }
        toast(`创建失败：${e}`, 'danger')
      } finally {
        off?.()
      }
    })()
  }, [settings.isolation, settings.source, toast])

  const importPack = useCallback(() => {
    toast('选择 .mrpack、CurseForge 或 MultiMC 整合包。导入会先装游戏，再补齐包里的文件。', 'info')
    importMrpack()
      .then(async name => {
        const list = await listDesktopInstances()
        setInstances(list.map(mapDesktopInstance))
        toast(`已导入：${name}`, 'success')
      })
      .catch(e => { if (String(e) !== '已取消') toast(String(e), 'danger') })
  }, [toast])

  const installGame = useCallback((id: string) => {
    const inst = instances.find(i => i.id === id)
    if (!inst || inst.installed) return
    const taskId = `real-${id}`
    const run = async () => {
      setDownloads(ts => [
        { id: taskId, name: `${inst.mcVersion} 游戏文件（准备中…）`, kind: 'game', sizeMB: 0, progress: 1, speedMBs: 0, status: 'downloading', source: settings.source === 'official' ? 'Mojang' : 'BMCLAPI', instanceName: inst.name },
        ...ts.filter(t => t.id !== taskId),
      ])
      let off: (() => void) | undefined
      try {
        const sample = { t: performance.now(), bytes: 0, speed: 0 }
        off = await onInstallProgress(p => {
          const now = performance.now()
          const dt = (now - sample.t) / 1000
          const got = p.bytes ?? 0
          if (dt >= 0.4 && got >= sample.bytes) {
            sample.speed = (got - sample.bytes) / dt / (1024 * 1024)
            sample.t = now
            sample.bytes = got
          }
          setDownloads(ts => ts.map(t => t.id === taskId ? {
            ...t,
            progress: p.total ? Math.min(99, (p.current / p.total) * 100) : 2,
            speedMBs: sample.speed,
            receivedMB: got / (1024 * 1024),
            name: `${inst.mcVersion} 游戏文件（${p.message}）`,
          } : t))
        })
        await installDesktopInstance(id, settings.source !== 'official')
        setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, status: 'done', speedMBs: 0, name: `${inst.mcVersion} 游戏文件` } : t))
        setInstances(list => list.map(i => i.id === id ? { ...i, installed: true } : i))
        toast('游戏文件安装完成', 'success')
      } catch (e) {
        setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e), name: `${inst.mcVersion} 游戏文件` } : t))
        toast(`安装失败：${e}`, 'danger')
      } finally {
        off?.()
      }
    }
    void run()
  }, [instances, toast, settings.source])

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
          toast(`账户「${a.name}」已添加并设为当前`, 'success')
        })
        .catch(e => toast(`添加失败：${e}`, 'danger'))
    },
    removeAccount: id => {
      removeDesktopAccount(id)
        .then(list => {
          const mapped = list.map(mapDesktopAccount)
          setAccounts(mapped)
          if (!mapped.some(x => x.id === currentAccId)) setCurrentAccId(mapped[0]?.id ?? '')
          toast('账户已删除', 'info')
        })
        .catch(e => toast(`删除失败：${e}`, 'danger'))
    },
    downloads,
    clearDone: () => setDownloads(ds => ds.filter(d => d.status !== 'done')),
    startLaunch, stopLaunch, exportHelp, disableCulpritAndRelaunch,
    settings, setSettings, replaceSettings,
    sysMemory,
    refreshSysMemory: () => { void getSystemMemory().then(setSysMemory).catch(() => {}) },
    resolveInstanceDisplay: (inst: Instance) => {
      const total = sysMemory?.total_mb ?? 16384
      const avail = sysMemory?.available_mb ?? 8192
      const usesGlobal = inst.isolation === 'off'
      if (usesGlobal) {
        const auto = settings.autoMemory
        const memoryMB = auto ? recommendMemoryMB(avail, total, inst.loader, inst.modsCount) : settings.memory
        const javaLabel = settings.javaPath ? `全局 (${settings.javaPath.split(/[\\/]/).pop()})` : 'Java（自动匹配）'
        return { usesGlobal: true, autoMemory: auto, memoryMB, javaLabel, gc: settings.defaultGc || 'g1' }
      }
      const auto = !!inst.autoMemory
      const memoryMB = auto ? recommendMemoryMB(avail, total, inst.loader, inst.modsCount) : inst.memoryMB
      return { usesGlobal: false, autoMemory: auto, memoryMB, javaLabel: inst.java, gc: inst.gc || 'g1' }
    },
    settingsCatRequest,
    clearSettingsCatRequest: () => setSettingsCatRequest(null),
    openGlobalLaunchSettings: () => { setSettingsCatRequest('launch'); setPage('settings'); setDetailId(null) },
    toasts, toast,
    modal, openModal: setModal, closeModal: () => setModal(null),
    installedIds, installResource, createInstance, importPack, installGame,
    changeLoader: async (id, loader, loaderVersion, withApi) => {
      const inst = instances.find(i => i.id === id)
      const name = inst?.name ?? id
      const backendLoader = loader.toLowerCase()
      const isModded = loader !== 'Vanilla'
      const verNote = loaderVersion ? ` ${loaderVersion}` : ''
      const taskId = `real-loader-${id}-${Date.now()}`
      if (isModded) {
        setDownloads(ts => [
          {
            id: taskId,
            name: `${name}（切换 ${loader}${verNote}…）`,
            kind: 'game',
            sizeMB: 0,
            progress: 2,
            speedMBs: 0,
            status: 'downloading',
            source: settings.source === 'official' ? 'Mojang' : 'BMCLAPI',
            instanceName: name,
          },
          ...ts.filter(t => t.id !== taskId),
        ])
      }
      let off: (() => void) | undefined
      try {
        if (isModded) {
          const sample = { t: performance.now(), bytes: 0, speed: 0 }
          off = await onInstallProgress(p => {
            const now = performance.now()
            const dt = (now - sample.t) / 1000
            const got = p.bytes ?? 0
            if (dt >= 0.4 && got >= sample.bytes) {
              sample.speed = (got - sample.bytes) / dt / (1024 * 1024)
              sample.t = now
              sample.bytes = got
            }
            setDownloads(ts => ts.map(t => t.id === taskId ? {
              ...t,
              progress: p.total ? Math.min(99, (p.current / p.total) * 100) : 4,
              speedMBs: sample.speed,
              receivedMB: got / (1024 * 1024),
              name: `${name}（${p.message}）`,
            } : t))
          })
        }
        const updated = await changeInstanceLoader(id, backendLoader, loaderVersion, withApi)
        const mapped = mapDesktopInstance(updated)
        setInstances(list => list.map(i => i.id === id ? mapped : i))
        if (isModded) {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, status: 'done', speedMBs: 0, name: `${name}（${loader}${verNote}）` } : t))
        }
        toast(loader === 'Vanilla' ? `已切换为原版（${inst?.mcVersion ?? ''}）` : `已为「${name}」安装 ${loader}${verNote}`, 'success')
      } catch (e) {
        if (isModded) {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
        }
        toast(`切换加载器失败：${e}`, 'danger')
        throw e
      } finally {
        off?.()
      }
    },
    dLaunch, crashReport, refreshAccounts, reloadInstances, dropInstance, liveLogs,
    updateInstance: (id, patch) => {
      updateDesktopInstance(id, {
        memoryMb: patch.memoryMB,
        autoMemory: patch.autoMemory,
        javaPath: patch.javaPath,
        isolation: patch.isolation,
        favorite: patch.favorite,
        tag: patch.tag,
        gc: patch.gc,
        jvmArgs: patch.jvmArgs,
        windowWidth: patch.windowWidth,
        windowHeight: patch.windowHeight,
        fullscreen: patch.fullscreen,
        autoServer: patch.autoServer,
      })
        .then(d => {
          const mapped = mapDesktopInstance(d)
          setInstances(list => list.map(i => i.id === id ? mapped : i))
        })
        .catch(e => toast(`保存失败：${e}`, 'danger'))
    },
    renameInstance: async (id, name) => {
      const d = await renameDesktopInstance(id, name)
      const mapped = mapDesktopInstance(d)
      setInstances(list => list.map(i => i.id === id ? mapped : i))
      toast(`已重命名为「${mapped.name}」`, 'success')
    },
    cloneInstance: async (id, name, includeSaves = false) => {
      await cloneDesktopInstance(id, name, includeSaves)
      await reloadInstances()
      toast(`已复制生成实例「${name}」`, 'success')
    },
    verifyAndRepair: async id => verifyDesktopInstance(id),
    runRepair: async id => {
      toast('正在校验并修复缺失游戏文件…', 'info')
      await repairDesktopInstance(id)
      await reloadInstances()
      toast('完整性修复完成', 'success')
    },
    exportScript: async id => {
      const acc = accounts.find(a => a.id === currentAccId)?.id ?? ''
      const out = await exportLaunchScript(id, acc)
      toast(`启动脚本已导出（AccessToken 已脱敏）：${out}`, 'success')
    },
    exportPack: async (id, opts) => {
      const out = await exportMrpack(id, opts)
      toast(`整合包已导出：${out}`, 'success')
    },
  }

  return <AppCtx.Provider value={value}>{children}</AppCtx.Provider>
}
