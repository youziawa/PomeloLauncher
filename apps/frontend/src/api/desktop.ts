/* PomeloLauncher 桌面端 Tauri 2 IPC 桥接 */
import { normalizeIpcError } from './ipcError'
export {
  IpcError,
  formatIpcError,
  isCancelledError,
  isGameRunningError,
  isIpcError,
  isMsaRequiredError,
  normalizeIpcError,
} from './ipcError'
export type { IpcErrorCode, IpcErrorPayload } from './ipcError'

export interface SystemInfo {
  app_version: string
  data_root: string
  platform: string
  desktop_core: boolean
}

export interface CustomNewsFeed {
  id: string
  name: string
  url: string
}

export interface AppConfig {
  theme: 'light' | 'dark' | 'system'
  accent: string
  language: 'system' | 'zh-Hans' | 'zh-Hant' | 'en'
  wallpaper: boolean
  wallpaper_mode: 'off' | 'custom'
  wallpaper_opacity: number
  wallpaper_blur: number
  wallpaper_interval: number
  wallpaper_folder: string
  motion: boolean
  font_scale: number
  visibility: string
  memory: number
  auto_memory: boolean
  preflight: boolean
  isolation: 'off' | 'saves' | 'full' | 'custom'
  custom_game_dir: string
  default_gc: string
  java_path: string
  jvm_args: string
  window_width: number
  window_height: number
  fullscreen: boolean
  auto_server: string
  auto_backup_saves?: boolean
  backup_max_count?: number
  source: string
  custom_mirror: string
  concurrency: number
  proxy: string
  proxy_url: string
  telemetry: boolean
  redact: boolean
  curseforge_key: string
  update_channel?: 'stable' | 'beta'
  update_mirror?: 'auto' | 'gitea' | 'github'
  auto_check_update?: boolean
  auto_update_crash_rules?: boolean
  onboarding_completed?: boolean
  news_disabled_sources?: string[]
  news_custom_feeds?: CustomNewsFeed[]
}

export interface SystemMemoryStats {
  total_mb: number
  available_mb: number
  used_mb: number
}

export interface CacheStats {
  part_bytes: number
  part_files: number
  help_bytes: number
  help_files: number
  assets_bytes: number
  libraries_bytes: number
}

export interface JavaInfo {
  path: string
  major: number
  full_version: string
  custom?: boolean
}

export interface AddJavaResult {
  added: JavaInfo
  runtimes: JavaInfo[]
}

export interface DesktopInstance {
  id: string
  name: string
  mc_version: string
  loader: string
  loader_version?: string
  created_at: string
  memory_mb: number
  auto_memory?: boolean
  java_path?: string
  installed: boolean
  last_played?: string
  uses_global?: boolean
  isolation?: string
  custom_game_dir?: string
  favorite?: boolean
  tag?: string
  play_time_secs?: number
  gc?: string
  jvm_args?: string
  window_width?: number
  window_height?: number
  fullscreen?: boolean
  auto_server?: string
  last_account_id?: string
  modpack?: import('../types').ModpackMeta
  mods_count?: number
  has_custom_icon?: boolean
}

export interface DesktopAccount {
  name: string
  uuid: string
  kind: string
  access_token: string
  refresh_token?: string
  skin?: string
  yggdrasil?: string
  client_token?: string
}

export interface DesktopVersion {
  id: string
  kind: string
  release_time?: string
  latest?: boolean
}

export interface LoaderBuild {
  version: string
  stable: boolean
}

export interface InstallProgress {
  task_id?: string
  phase: 'resolve' | 'download' | 'done'
  current: number
  total: number
  bytes?: number
  message: string
}

export interface Diagnosis {
  rule_id: string
  severity: 'fatal' | 'major' | 'minor' | string
  title: string
  cause: string
  suggestion: string
  culprit_mod?: string
}

export interface GameExitEvent {
  code: number
  instance_id: string
  duration_secs: number
  diagnosis?: Diagnosis
}

export interface GameLogEvent {
  id: string
  line: string
}

export interface VerifyReport {
  ok: boolean
  missing: number
  total: number
  details: string[]
}

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import('@tauri-apps/api/core')
  try {
    return await invoke<T>(cmd, args)
  } catch (err) {
    throw normalizeIpcError(err)
  }
}

export const getSystemInfo = () => invoke<SystemInfo>('system_info')
export const loadConfig = () => invoke<AppConfig>('load_config')
export const saveConfig = (config: AppConfig) => invoke<AppConfig>('save_config', { config })
export const exportConfig = () => invoke<string>('export_config')
export const importConfig = () => invoke<AppConfig>('import_config')
export const getCacheStats = () => invoke<CacheStats>('get_cache_stats')
export const getSystemMemory = () => invoke<SystemMemoryStats>('get_system_memory')
export const clearCache = () => invoke<number>('clear_cache')
export const listWallpapers = () => invoke<string[]>('list_wallpapers')
export const readWallpaperFile = (name: string) => invoke<string | null>('read_wallpaper_file', { name })
export const pickWallpaper = () => invoke<string[]>('pick_wallpaper')
export const openBackgroundDir = () => invoke<void>('open_background_dir')
export const pauseDownloadTask = (taskId: string) => invoke<boolean>('pause_download_task', { taskId })
export const resumeDownloadTask = (taskId: string) => invoke<boolean>('resume_download_task', { taskId })
export const cancelDownloadTask = (taskId: string) => invoke<boolean>('cancel_download_task', { taskId })

export interface ZuluPackageInfo {
  package_uuid: string
  major: number
  java_version: string
  zulu_version: string
  package_type: 'jdk' | 'jre'
  name: string
  download_url: string
  os: string
  arch: string
  sha256?: string
  size?: number
  installed_managed: boolean
  managed_path?: string
  system_installed: boolean
  system_version?: string
}

export const listJava = () => invoke<JavaInfo[]>('list_java')
export const rescanJava = () => invoke<JavaInfo[]>('rescan_java_cmd')
export const pickAndAddJava = () => invoke<AddJavaResult>('pick_and_add_java')
export const addJavaPath = (path: string) => invoke<AddJavaResult>('add_java_path', { path })
export const removeCustomJava = (path: string) => invoke<JavaInfo[]>('remove_custom_java_cmd', { path })
export const listZuluPackages = (packageType: 'jdk' | 'jre' = 'jdk') =>
  invoke<ZuluPackageInfo[]>('list_zulu_packages', { packageType })
export const installZuluJava = (opts: {
  major: number
  packageType: string
  packageUuid: string
  downloadUrl: string
  fileName: string
  taskId?: string
}) => invoke<string>('install_zulu_java', {
  major: opts.major,
  packageType: opts.packageType,
  packageUuid: opts.packageUuid,
  downloadUrl: opts.downloadUrl,
  fileName: opts.fileName,
  taskId: opts.taskId,
})
export const uninstallZuluJava = (major: number, packageType: string) =>
  invoke<void>('uninstall_zulu_java', { major, packageType })
export const openZuluDir = (major: number, packageType: string) =>
  invoke<void>('open_zulu_dir', { major, packageType })
export const listInstances = () => invoke<DesktopInstance[]>('list_instances')

export interface GameFolderInfo {
  id: string
  name: string
  path: string
  active: boolean
  builtin: boolean
  instance_count: number
}
export const listGameFolders = () => invoke<GameFolderInfo[]>('list_game_folders')
export const detectOfficialFolder = () => invoke<string | null>('detect_official_folder')
export const pickGameFolder = () => invoke<string>('pick_game_folder')
export const addGameFolder = (path: string, name: string) => invoke<GameFolderInfo[]>('add_game_folder', { path, name })
export const removeGameFolder = (id: string) => invoke<GameFolderInfo[]>('remove_game_folder', { id })
export const selectGameFolder = (id: string) => invoke<GameFolderInfo[]>('select_game_folder', { id })
export const renameGameFolder = (id: string, name: string) => invoke<GameFolderInfo[]>('rename_game_folder', { id, name })
export const openGameFolder = (id: string) => invoke<void>('open_game_folder', { id })
export const rescanGameFolder = () => invoke<number>('rescan_game_folder')

export const listVersions = (limit = 30, kind = 'release') =>
  invoke<DesktopVersion[]>('list_versions', { limit, kind })
export const listLoaderVersions = (gameVersion: string, loader: string) =>
  invoke<LoaderBuild[]>('list_loader_versions', { gameVersion, loader })
export const createInstance = (name: string, version: string, loader: string, loaderVersion?: string, isolation?: string, withApi?: boolean, taskId?: string) =>
  invoke<DesktopInstance>('create_instance', { name, version, loader, loaderVersion, isolation, withApi, taskId })
export const changeInstanceLoader = (id: string, loader: string, loaderVersion?: string, withApi?: boolean, taskId?: string) =>
  invoke<DesktopInstance>('change_instance_loader', { id, loader, loaderVersion, withApi, taskId })
export const migrateInstance = (id: string, targetFolderId: string, moveFiles: boolean) =>
  invoke<DesktopInstance>('migrate_instance', { id, targetFolderId, moveFiles })
export const pickInstanceIcon = (id: string) => invoke<string>('pick_instance_icon', { id })
export const clearInstanceIcon = (id: string) => invoke<void>('clear_instance_icon', { id })
export const readInstanceIcon = (id: string) => invoke<string | null>('read_instance_icon', { id })
export const createDesktopShortcut = (id: string) => invoke<string>('create_desktop_shortcut', { id })
export const updateInstance = (
  id: string,
  patch: {
    usesGlobal?: boolean
    memoryMb?: number
    autoMemory?: boolean
    javaPath?: string
    isolation?: string
    customGameDir?: string
    favorite?: boolean
    tag?: string
    gc?: string
    jvmArgs?: string
    windowWidth?: number
    windowHeight?: number
    fullscreen?: boolean
    autoServer?: string
    lastAccountId?: string
  },
) => invoke<DesktopInstance>('update_instance', { id, ...patch })
export const renameInstance = (id: string, name: string) => invoke<DesktopInstance>('rename_instance', { id, name })
export const cloneInstance = (id: string, name: string, includeSaves = false) =>
  invoke<DesktopInstance>('clone_instance', { id, name, includeSaves })
export const verifyInstance = (id: string) => invoke<VerifyReport>('verify_instance', { id })
export const repairInstance = (id: string, taskId?: string) => invoke<void>('repair_instance', { id, taskId })
export const exportLaunchScript = (id: string, accountUuid: string) =>
  invoke<string>('export_launch_script', { id, accountUuid })
export const exportMrpack = (
  id: string,
  opts: { includeMods: boolean; includeConfig: boolean; includeResourcepacks: boolean; includeShaderpacks: boolean },
) => invoke<string>('export_mrpack', { id, ...opts })
export const deleteInstance = (id: string) => invoke<void>('delete_instance', { id })
export const installInstance = (id: string, mirror: boolean, taskId?: string) => invoke<void>('install_instance', { id, mirror, taskId })
export const installMod = (
  instanceId: string,
  slug: string,
  category: string,
  versionId?: string,
  taskId?: string,
  skipIfInstalled?: boolean,
) => invoke<string>('install_mod', { instanceId, slug, category, versionId, taskId, skipIfInstalled })

export interface ModVersionChoice {
  id: string
  version_number: string
  version_type: string
  date: string
  game_versions: string[]
  loaders: string[]
  filename: string
}
export const listModVersions = (slug: string, gameVersion?: string, loader?: string) =>
  invoke<ModVersionChoice[]>('list_mod_versions', { slug, gameVersion, loader })

export interface CurseProjectHit {
  id: number
  slug: string
  name: string
  zh_name?: string
  summary: string
  downloads: number
  icon_url: string
  category: string
  game_versions?: string[]
  loaders?: string[]
}
export interface ResourceSearchOptions {
  gameVersion?: string
  loader?: string
  tag?: string
  sort?: string
}
export const searchModrinth = (query: string, category: string, opts?: ResourceSearchOptions) =>
  invoke<CurseProjectHit[]>('search_modrinth', {
    query,
    category,
    gameVersion: opts?.gameVersion || undefined,
    loader: opts?.loader || undefined,
    tag: opts?.tag || undefined,
    sort: opts?.sort || undefined,
  })
export const searchCurseforge = (apiKey: string, query: string, category: string, opts?: ResourceSearchOptions) =>
  invoke<CurseProjectHit[]>('search_curseforge', {
    apiKey,
    query,
    category,
    gameVersion: opts?.gameVersion || undefined,
    loader: opts?.loader || undefined,
    tag: opts?.tag || undefined,
    sort: opts?.sort || undefined,
  })
export const listCurseFiles = (apiKey: string, modId: number, gameVersion?: string, loader?: string) =>
  invoke<ModVersionChoice[]>('list_curse_files', { apiKey, modId, gameVersion, loader })
export const installCurseFile = (instanceId: string, modId: number, fileId: number, category: string, apiKey: string, taskId?: string) =>
  invoke<string>('install_curse_file', { instanceId, modId, fileId, category, apiKey, taskId })
export const installCurseDep = (
  instanceId: string,
  modId: number,
  slug: string,
  title: string | undefined,
  apiKey: string,
  taskId?: string,
) => invoke<string>('install_curse_dep', { instanceId, modId, slug, title, apiKey, taskId })
export const importMrpack = (taskId?: string) => invoke<string>('import_mrpack', { taskId })
export interface InstalledPackResult {
  instance_id: string
  summary: string
}
export const installOnlineModpack = (opts: {
  source: 'modrinth' | 'curseforge'
  instanceName?: string
  slug?: string
  versionId?: string
  curseModId?: number
  curseFileId?: number
  iconUrl?: string
  apiKey: string
  taskId?: string
}) => invoke<InstalledPackResult>('install_online_modpack', {
  source: opts.source,
  instanceName: opts.instanceName,
  slug: opts.slug,
  versionId: opts.versionId,
  curseModId: opts.curseModId,
  curseFileId: opts.curseFileId,
  iconUrl: opts.iconUrl,
  apiKey: opts.apiKey,
  taskId: opts.taskId,
})
export const deleteSave = (id: string, folder: string) => invoke<void>('delete_save', { id, folder })
export const backupSave = (id: string, folder: string) => invoke<string>('backup_save', { id, folder })
export const addGameServer = (id: string, name: string, address: string) =>
  invoke<void>('add_game_server', { id, name, address })
export const removeGameServer = (id: string, address: string) =>
  invoke<void>('remove_game_server', { id, address })
export const probeGameServer = (address: string) => invoke<number>('probe_game_server', { address })
export const setNetDirect = (direct: boolean) => invoke<void>('set_net_direct', { direct })
export const setNetConfig = (proxyMode: string, proxyUrl: string, customMirror?: string) =>
  invoke<void>('set_net_config', { proxyMode, proxyUrl, customMirror })
export interface ModDepInfo {
  slug: string
  title: string
  project_id: string
  curse_id?: number
  installed: boolean
  installed_file?: string
  disabled_file?: string
}
export const listModDeps = (
  versionId: string,
  opts?: { instanceId?: string; source?: 'modrinth' | 'curseforge'; curseModId?: number; apiKey?: string },
) => invoke<ModDepInfo[]>('list_mod_deps', {
  versionId,
  instanceId: opts?.instanceId,
  source: opts?.source,
  curseModId: opts?.curseModId,
  apiKey: opts?.apiKey,
})
export const yggdrasilLogin = (api: string, username: string, password: string) =>
  invoke<DesktopAccount>('yggdrasil_login', { api, username, password })
export const yggdrasilSkin = (api: string, uuid: string) =>
  invoke<{ model: string; data_url: string }>('yggdrasil_skin', { api, uuid })
export const mojangSkin = (uuid: string) =>
  invoke<{ model: string; data_url: string }>('mojang_skin', { uuid })
export interface YggServer { name: string; url: string }
export interface YggPreview { name: string; url: string; insecure: boolean }
export const previewYggdrasilDrop = (text: string) => invoke<YggPreview>('preview_yggdrasil_drop', { text })
export const listYggdrasilServers = () => invoke<YggServer[]>('list_yggdrasil_servers')
export const rememberYggdrasilServer = (name: string, url: string) =>
  invoke<YggServer[]>('remember_yggdrasil_server', { name, url })
export const launchInstance = (
  id: string,
  accountUuid: string,
  memory: number,
  preflight = true,
  serverOverride?: string,
  visibility?: string,
) => invoke<number>('launch_instance', { id, accountUuid, memory, preflight, serverOverride, visibility })
export const cancelLaunch = () => invoke<void>('cancel_launch')
export const stopGame = () => invoke<void>('stop_game')
export const gameRunning = () => invoke<number | null>('game_running')
export const readLog = (id: string, maxLines = 400) => invoke<string>('read_log', { id, maxLines })
export const listAccounts = () => invoke<DesktopAccount[]>('list_accounts')
export const addOfflineAccount = (name: string, skin?: 'steve' | 'alex') =>
  invoke<DesktopAccount[]>('add_offline_account', { name, skin })
export const removeAccount = (uuid: string) => invoke<DesktopAccount[]>('remove_account', { uuid })
export const saveAccount = (account: DesktopAccount) => invoke<DesktopAccount[]>('save_account', { account })
export const refreshMsAccount = (uuid: string) => invoke<DesktopAccount[]>('refresh_ms_account', { uuid })
export const refreshYggdrasilAccount = (uuid: string) => invoke<DesktopAccount[]>('refresh_yggdrasil_account', { uuid })
export const diagnoseCrash = (id: string) => invoke<Diagnosis>('diagnose_crash', { id })
export const exportHelpPack = (id: string) => invoke<string>('export_help_pack', { id })

export interface MsSession {
  name: string
  uuid: string
  access_token: string
  refresh_token?: string
}
export const msBrowserLogin = () => invoke<MsSession>('ms_browser_login')
export const openDataDir = () => invoke<void>('open_data_dir')
export const openInstanceDir = (id: string) => invoke<void>('open_instance_dir', { id })
export const openInstanceSubdir = (id: string, subdir: string) => invoke<void>('open_instance_subdir', { id, subdir })

export interface DesktopModFile {
  name: string
  enabled: boolean
  bytes: number
  mod_id?: string
  display_name?: string
  version?: string
  description?: string
  loaders?: string[]
}
export interface DesktopResourcePack {
  name: string
  enabled: boolean
}
export interface DesktopShaderPack {
  name: string
  enabled: boolean
}
export interface DesktopSave {
  folder: string
  name: string
  modified_secs: number
}
export interface InstanceContent {
  mods: DesktopModFile[]
  resourcepacks: DesktopResourcePack[]
  shaders: DesktopShaderPack[]
  saves: DesktopSave[]
  screenshots: string[]
  servers: { name: string; ip: string }[]
}
export interface ModUpdateInfo {
  name: string
  source: 'modrinth' | 'curseforge' | string
  latest_version_id: string
  latest_version_number: string
  filename: string
  curse_mod_id?: number
  curse_file_id?: number
}
export const listInstanceContent = (id: string) => invoke<InstanceContent>('list_instance_content', { id })
export const setModEnabled = (id: string, name: string, enabled: boolean) =>
  invoke<void>('set_mod_enabled', { id, name, enabled })
export const deleteMod = (id: string, name: string) =>
  invoke<void>('delete_mod', { id, name })
export const setResourcepacks = (id: string, enabled: string[]) =>
  invoke<DesktopResourcePack[]>('set_resourcepacks', { id, enabled })
export const setActiveShader = (id: string, name?: string) =>
  invoke<DesktopShaderPack[]>('set_active_shader', { id, name })
export const readScreenshot = (id: string, name: string) =>
  invoke<string>('read_screenshot', { id, name })
export const deleteScreenshot = (id: string, name: string) =>
  invoke<void>('delete_screenshot', { id, name })
export const pickAndInstallMods = (id: string) =>
  invoke<number>('pick_and_install_mods', { id })
export const installDroppedContent = (
  id: string,
  category: 'mods' | 'resourcepacks' | 'shaderpacks',
  fileName: string,
  bytes: number[],
) => invoke<string>('install_dropped_content', { id, category, fileName, bytes })
export const installDroppedContentPath = (
  id: string,
  category: 'mods' | 'resourcepacks' | 'shaderpacks',
  path: string,
) => invoke<string>('install_dropped_content_path', { id, category, path })
export const importDroppedModpack = (fileName: string, bytes: number[], taskId?: string) =>
  invoke<string>('import_dropped_modpack', { fileName, bytes, taskId })
export const importModpackPath = (path: string, taskId?: string) =>
  invoke<string>('import_modpack_path', { path, taskId })
export const checkModUpdates = (id: string) =>
  invoke<ModUpdateInfo[]>('check_mod_updates', { id })
export const updateInstanceMod = (
  id: string,
  oldName: string,
  versionId: string,
  opts?: { source?: string; curseModId?: number; curseFileId?: number; taskId?: string },
) =>
  invoke<string>('update_instance_mod', {
    id,
    oldName,
    versionId,
    source: opts?.source,
    curseModId: opts?.curseModId,
    curseFileId: opts?.curseFileId,
    taskId: opts?.taskId,
  })

export interface LaunchProgressEvent {
  instance_id: string
  step: number
  total: number
  percent: number
  phase: string
  message: string
}

/* 事件订阅 */
export async function onInstallProgress(cb: (p: InstallProgress) => void): Promise<() => void> {
  const { listen } = await import('@tauri-apps/api/event')
  return listen<InstallProgress>('install-progress', e => cb(e.payload))
}
export async function onLaunchProgress(cb: (p: LaunchProgressEvent) => void): Promise<() => void> {
  const { listen } = await import('@tauri-apps/api/event')
  return listen<LaunchProgressEvent>('launch-progress', e => cb(e.payload))
}
export async function onGameExit(cb: (e: GameExitEvent) => void): Promise<() => void> {
  const { listen } = await import('@tauri-apps/api/event')
  return listen<GameExitEvent>('game-exit', e => cb(e.payload))
}
export async function onGameLog(cb: (e: GameLogEvent) => void): Promise<() => void> {
  const { listen } = await import('@tauri-apps/api/event')
  return listen<GameLogEvent>('game-log', e => cb(e.payload))
}
export async function onQuickLaunch(cb: (id: string) => void): Promise<() => void> {
  const { listen } = await import('@tauri-apps/api/event')
  return listen<string>('quick-launch', e => cb(e.payload))
}

/* 窗口控制 */
export async function windowMinimize() {
  const { getCurrentWindow } = await import('@tauri-apps/api/window')
  await getCurrentWindow().minimize()
}
export async function windowClose() {
  const { getCurrentWindow } = await import('@tauri-apps/api/window')
  await getCurrentWindow().close()
}
export async function windowToggleMaximize() {
  const { getCurrentWindow } = await import('@tauri-apps/api/window')
  await getCurrentWindow().toggleMaximize()
}
export async function windowStartDragging() {
  const { getCurrentWindow } = await import('@tauri-apps/api/window')
  await getCurrentWindow().startDragging()
}
export const openExternalUrl = (url: string) => invoke<void>('open_external_url', { url })

/* 自动更新 */
export interface AppUpdateInfo {
  current_version: string
  latest_version: string
  has_update: boolean
  prerelease: boolean
  published_at: string
  notes: string
  html_url: string
  asset_name?: string
  download_url?: string
  asset_size?: number
  sha256?: string
}
export const checkAppUpdate = (channel?: 'stable' | 'beta') =>
  invoke<AppUpdateInfo>('check_app_update', { channel })
export const downloadAndApplyUpdate = (downloadUrl: string, expectedSha256?: string, taskId?: string) =>
  invoke<void>('download_and_apply_update', { downloadUrl, expectedSha256, taskId })

/* 崩溃规则库远程更新 */
export interface CrashRulesStatus {
  count: number
  source: 'builtin' | 'remote' | string
  updated_at?: string | null
}
export const getCrashRulesStatus = () => invoke<CrashRulesStatus>('get_crash_rules_status')
export const updateCrashRules = () => invoke<CrashRulesStatus>('update_crash_rules')

/* 整合包差量更新 */
export interface ModpackUpdateInfo {
  has_update: boolean
  source: 'modrinth' | 'curseforge' | string
  pack_name: string
  current_version: string
  latest_version: string
  latest_version_id?: string
  latest_curse_file_id?: number
  published_at: string
  mc_versions: string[]
}
export interface ModpackUpdateResult {
  instance_id: string
  removed_count: number
  updated_count: number
  new_version: string
  summary: string
}
export const checkModpackUpdate = (id: string) =>
  invoke<ModpackUpdateInfo>('check_modpack_update', { id })
export const updateModpack = (id: string, targetVersionId?: string, targetCurseFileId?: number, taskId?: string) =>
  invoke<ModpackUpdateResult>('update_modpack', { id, targetVersionId, targetCurseFileId, taskId })

/* 正版皮肤上传 / 重置与披风管理 */
export interface MsCapeInfo {
  id: string
  alias: string
  active: boolean
  url: string
  data_url?: string
}
export interface MsProfileAssets {
  uuid: string
  name: string
  skin_variant: 'classic' | 'slim'
  skin_data_url?: string
  capes: MsCapeInfo[]
}
export const getMsProfileAssets = (uuid: string) =>
  invoke<MsProfileAssets>('get_ms_profile_assets', { uuid })
export const uploadMsSkin = (uuid: string, variant: 'classic' | 'slim') =>
  invoke<MsProfileAssets>('upload_ms_skin', { uuid, variant })
export const resetMsSkin = (uuid: string) =>
  invoke<MsProfileAssets>('reset_ms_skin', { uuid })
export const setMsCape = (uuid: string, capeId?: string) =>
  invoke<MsProfileAssets>('set_ms_cape', { uuid, capeId: capeId || null })

/* 微软登录网络自诊断 */
export interface MsaProbeItem {
  name: string
  host: string
  ok: boolean
  latency_ms?: number
  status?: number
  error?: string
}
export interface MsaNetworkDiagnosis {
  ok: boolean
  summary: string
  suggestion: string
  probes: MsaProbeItem[]
}
export const diagnoseMsaNetwork = () =>
  invoke<MsaNetworkDiagnosis>('diagnose_msa_network')

/* 启动前前置模组检测 */
export interface MissingModDep {
  dep_id: string
  required_by: string[]
  disabled_file?: string
}
export interface PreflightReport {
  ok: boolean
  missing_deps: MissingModDep[]
  warnings: string[]
}
export const preflightCheckInstance = (id: string) =>
  invoke<PreflightReport>('preflight_check_instance', { id })

/* 新闻中心（多源聚合与内置浏览窗口） */
export interface NewsSourceInfo {
  id: string
  name: string
  url: string
  builtin: boolean
  enabled: boolean
  full_name?: string
  icon_url?: string
  online?: boolean
}
export interface NewsArticle {
  id: string
  source_id: string
  source_name: string
  category: string
  title: string
  summary: string
  body_markdown: string
  cover_url?: string
  url: string
  published_at: string
  published_ts: number
}
export interface NewsFeedResult {
  articles: NewsArticle[]
  sources: NewsSourceInfo[]
  fetched_at: number
  from_cache: boolean
  errors: string[]
}
export const fetchNews = (forceRefresh = false) =>
  invoke<NewsFeedResult>('fetch_news', { forceRefresh })
export const openNewsWebview = (
  url: string,
  x: number,
  y: number,
  width: number,
  height: number,
  dark?: boolean,
) => invoke<void>('open_news_webview', { url, x, y, width, height, dark })
export const resizeNewsWebview = (x: number, y: number, width: number, height: number) =>
  invoke<void>('resize_news_webview', { x, y, width, height })
export const closeNewsWebview = () =>
  invoke<void>('close_news_webview')

export interface NewsWebviewLoadEvent {
  stage: 'started' | 'finished'
  url: string
}
export async function onNewsWebviewLoad(cb: (e: NewsWebviewLoadEvent) => void): Promise<() => void> {
  const { listen } = await import('@tauri-apps/api/event')
  return listen<NewsWebviewLoadEvent>('news-webview-load', e => cb(e.payload))
}

export interface DroppedFilePathsEvent {
  paths: string[]
  dropCategory?: 'mods' | 'resourcepacks' | 'shaderpacks' | null
  dropInstance?: string | null
}
export async function onDroppedFilePaths(cb: (e: DroppedFilePathsEvent) => void): Promise<() => void> {
  const { listen } = await import('@tauri-apps/api/event')
  return listen<DroppedFilePathsEvent>('dropped-file-paths', e => cb(e.payload))
}
