/* 纯数据映射与默认值（无 React / Tauri 副作用，便于单元测试） */
import type {
  Instance, Account, IconKind, LoaderType, TagColor, IsolationMode,
} from '../types'
import { recommendMemoryMB } from '../types'
import type {
  AppConfig, CustomNewsFeed, SystemMemoryStats, DesktopInstance, DesktopAccount,
} from '../api/desktop'
import type { LocaleSetting } from '../i18n'
import { t as translate } from '../i18n'

export type Page = 'home' | 'instances' | 'resources' | 'downloads' | 'accounts' | 'settings' | 'about'

export type WallpaperMode = 'off' | 'custom'

export interface Settings {
  theme: 'light' | 'dark' | 'system'
  accent: string
  language: LocaleSetting
  wallpaper: boolean
  wallpaperMode: WallpaperMode
  wallpaperOpacity: number
  wallpaperBlur: number
  wallpaperInterval: number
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
  autoBackupSaves: boolean
  backupMaxCount: number
  updateChannel: 'stable' | 'beta'
  updateMirror: 'auto' | 'gitea' | 'github'
  autoCheckUpdate: boolean
  autoUpdateCrashRules: boolean
  onboardingCompleted: boolean
  newsDisabledSources: string[]
  newsCustomFeeds: CustomNewsFeed[]
}

export const SETTINGS_KEY = 'pomelo-settings'

export const defaultSettings: Settings = {
  theme: 'light', accent: 'green', language: 'zh-Hans',
  wallpaper: false, wallpaperMode: 'off', wallpaperOpacity: 65, wallpaperBlur: 0, wallpaperInterval: 60, wallpaperFolder: '',
  motion: true, fontScale: 100,
  visibility: 'hide', memory: 4096, autoMemory: true, preflight: true,
  source: 'bmclapi', customMirror: '', concurrency: 32, proxy: 'system', proxyUrl: '',
  telemetry: false, redact: true, curseforgeKey: '', isolation: 'full', customGameDir: '', defaultGc: 'g1',
  javaPath: '', jvmArgs: '', windowWidth: 854, windowHeight: 480, fullscreen: false, autoServer: '',
  autoBackupSaves: false, backupMaxCount: 5,
  updateChannel: 'stable', updateMirror: 'auto', autoCheckUpdate: true, autoUpdateCrashRules: true, onboardingCompleted: true,
  newsDisabledSources: [], newsCustomFeeds: [],
}

export function loadLocalFallback(): Settings {
  try {
    const raw = localStorage.getItem(SETTINGS_KEY) ?? localStorage.getItem('pomelo-demo-settings')
    if (raw) return { ...defaultSettings, ...JSON.parse(raw) }
  } catch { /* 忽略 */ }
  return defaultSettings
}

function clampBackupMaxCount(v: unknown): number {
  if (v === undefined || v === null || v === '') return 5
  const n = typeof v === 'number' ? v : Number(v)
  if (!Number.isFinite(n)) return 5
  return Math.min(20, Math.max(1, Math.round(n)))
}

export function fromAppConfig(c: AppConfig): Settings {
  const mode: WallpaperMode = c.wallpaper_mode === 'custom' ? 'custom' : 'off'
  const lang: LocaleSetting =
    c.language === 'system' || c.language === 'zh-Hans' || c.language === 'zh-Hant' || c.language === 'en'
      ? c.language
      : 'zh-Hans'
  return {
    theme: c.theme === 'dark' || c.theme === 'system' ? c.theme : 'light',
    accent: c.accent || 'green',
    language: lang,
    wallpaper: mode === 'custom',
    wallpaperMode: mode,
    wallpaperOpacity: c.wallpaper_opacity || 65,
    wallpaperBlur: c.wallpaper_blur ?? 0,
    wallpaperInterval: c.wallpaper_interval ?? 60,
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
    autoBackupSaves: !!c.auto_backup_saves,
    backupMaxCount: clampBackupMaxCount(c.backup_max_count),
    updateChannel: c.update_channel === 'beta' ? 'beta' : 'stable',
    updateMirror: c.update_mirror === 'gitea' || c.update_mirror === 'github' ? c.update_mirror : 'auto',
    autoCheckUpdate: c.auto_check_update !== false,
    autoUpdateCrashRules: c.auto_update_crash_rules !== false,
    onboardingCompleted: !!c.onboarding_completed,
    newsDisabledSources: Array.isArray(c.news_disabled_sources) ? c.news_disabled_sources : [],
    newsCustomFeeds: Array.isArray(c.news_custom_feeds) ? c.news_custom_feeds : [],
  }
}

export function toAppConfig(s: Settings): AppConfig {
  return {
    theme: s.theme,
    accent: s.accent,
    language: s.language,
    wallpaper: s.wallpaperMode === 'custom',
    wallpaper_mode: s.wallpaperMode,
    wallpaper_opacity: s.wallpaperOpacity,
    wallpaper_blur: s.wallpaperBlur,
    wallpaper_interval: s.wallpaperInterval,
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
    auto_backup_saves: s.autoBackupSaves,
    backup_max_count: clampBackupMaxCount(s.backupMaxCount),
    source: s.source,
    custom_mirror: s.customMirror,
    concurrency: s.concurrency,
    proxy: s.proxy,
    proxy_url: s.proxyUrl,
    telemetry: s.telemetry,
    redact: s.redact,
    curseforge_key: s.curseforgeKey,
    update_channel: s.updateChannel,
    update_mirror: s.updateMirror,
    auto_check_update: s.autoCheckUpdate,
    auto_update_crash_rules: s.autoUpdateCrashRules,
    onboarding_completed: s.onboardingCompleted,
    news_disabled_sources: s.newsDisabledSources,
    news_custom_feeds: s.newsCustomFeeds,
  }
}

export function mapDesktopInstance(d: DesktopInstance): Instance {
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

export function safeHost(url: string): string {
  try { return new URL(url).host } catch { return url }
}

export function mapDesktopAccount(a: DesktopAccount): Account {
  return {
    id: a.uuid,
    name: a.name,
    kind: a.kind === 'microsoft' ? 'microsoft' : a.kind === 'authlib' ? 'authlib' : 'offline',
    server: a.yggdrasil ? safeHost(a.yggdrasil) : undefined,
    yggdrasil: a.yggdrasil,
    skin: a.skin === 'alex' ? 'alex' : 'steve',
  }
}

export interface ResolvedInstanceDisplay {
  usesGlobal: boolean
  effectiveIsolation: IsolationMode
  effectiveCustomDir: string
  autoMemory: boolean
  memoryMB: number
  javaLabel: string
  gc: string
}

export function resolveInstanceDisplayWith(
  inst: Instance,
  settings: Settings,
  sysMemory: SystemMemoryStats | null,
): ResolvedInstanceDisplay {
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
}
