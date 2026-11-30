/* 桌面核心桥接：Tauri 2 存在时走 Rust 命令，浏览器内保持 mock 演示 */

export interface SystemInfo {
  app_version: string
  data_root: string
  platform: string
  desktop_core: boolean
}

export interface JavaInfo {
  path: string
  major: number
  full_version: string
}

export interface DesktopInstance {
  id: string
  name: string
  mc_version: string
  loader: string
  loader_version?: string
  created_at: string
  memory_mb: number
  java_path?: string
  installed: boolean
  last_played?: string
  isolation?: string
}

export interface DesktopAccount {
  name: string
  uuid: string
  kind: string
  access_token: string
  refresh_token?: string
  skin?: string
  yggdrasil?: string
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
  phase: 'resolve' | 'download' | 'done'
  current: number
  total: number
  bytes?: number
  message: string
}

export const isDesktop = () =>
  typeof window !== 'undefined' && ('__TAURI_INTERNALS__' in window || '__TAURI__' in window)

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import('@tauri-apps/api/core')
  return invoke<T>(cmd, args)
}

export const getSystemInfo = () => invoke<SystemInfo>('system_info')
export const listJava = () => invoke<JavaInfo[]>('list_java')
export const listInstances = () => invoke<DesktopInstance[]>('list_instances')
export const listVersions = (limit = 30, kind = 'release') =>
  invoke<DesktopVersion[]>('list_versions', { limit, kind })
export const listLoaderVersions = (gameVersion: string, loader: string) =>
  invoke<LoaderBuild[]>('list_loader_versions', { gameVersion, loader })
export const createInstance = (name: string, version: string, loader: string, loaderVersion?: string, isolation?: string, withApi?: boolean) =>
  invoke<DesktopInstance>('create_instance', { name, version, loader, loaderVersion, isolation, withApi })
export const updateInstance = (id: string, memoryMb?: number, javaPath?: string, isolation?: string) =>
  invoke<DesktopInstance>('update_instance', { id, memoryMb, javaPath, isolation })
export const deleteInstance = (id: string) => invoke<void>('delete_instance', { id })
export const installInstance = (id: string, mirror: boolean) => invoke<void>('install_instance', { id, mirror })
export const installMod = (instanceId: string, slug: string, category: string, versionId?: string) =>
  invoke<string>('install_mod', { instanceId, slug, category, versionId })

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
  summary: string
  downloads: number
  icon_url: string
  category: string
}
export const searchModrinth = (query: string, category: string) =>
  invoke<CurseProjectHit[]>('search_modrinth', { query, category })
export const searchCurseforge = (apiKey: string, query: string, category: string, gameVersion?: string, loader?: string) =>
  invoke<CurseProjectHit[]>('search_curseforge', { apiKey, query, category, gameVersion, loader })
export const listCurseFiles = (apiKey: string, modId: number, gameVersion?: string, loader?: string) =>
  invoke<ModVersionChoice[]>('list_curse_files', { apiKey, modId, gameVersion, loader })
export const installCurseFile = (instanceId: string, modId: number, fileId: number, category: string, apiKey: string) =>
  invoke<string>('install_curse_file', { instanceId, modId, fileId, category, apiKey })
export const importMrpack = () => invoke<string>('import_mrpack')
export const deleteSave = (id: string, folder: string) => invoke<void>('delete_save', { id, folder })
export const backupSave = (id: string, folder: string) => invoke<string>('backup_save', { id, folder })
export const addGameServer = (id: string, name: string, address: string) =>
  invoke<void>('add_game_server', { id, name, address })
export const removeGameServer = (id: string, address: string) =>
  invoke<void>('remove_game_server', { id, address })
export const probeGameServer = (address: string) => invoke<number>('probe_game_server', { address })
export const setNetDirect = (direct: boolean) => invoke<void>('set_net_direct', { direct })
export const listModDeps = (versionId: string) => invoke<{ slug: string; title: string }[]>('list_mod_deps', { versionId })
export const yggdrasilLogin = (api: string, username: string, password: string) =>
  invoke<DesktopAccount>('yggdrasil_login', { api, username, password })
export interface YggServer { name: string; url: string }
export interface YggPreview { name: string; url: string; insecure: boolean }
export const previewYggdrasilDrop = (text: string) => invoke<YggPreview>('preview_yggdrasil_drop', { text })
export const listYggdrasilServers = () => invoke<YggServer[]>('list_yggdrasil_servers')
export const rememberYggdrasilServer = (name: string, url: string) =>
  invoke<YggServer[]>('remember_yggdrasil_server', { name, url })
export const launchInstance = (id: string, accountUuid: string, memory: number, preflight = true) =>
  invoke<number>('launch_instance', { id, accountUuid, memory, preflight })
export const stopGame = () => invoke<void>('stop_game')
export const gameRunning = () => invoke<number | null>('game_running')
export const readLog = (id: string, maxLines = 400) => invoke<string>('read_log', { id, maxLines })
export const listAccounts = () => invoke<DesktopAccount[]>('list_accounts')
export const addOfflineAccount = (name: string, skin?: 'steve' | 'alex') =>
  invoke<DesktopAccount[]>('add_offline_account', { name, skin })
export const removeAccount = (uuid: string) => invoke<DesktopAccount[]>('remove_account', { uuid })
export const saveAccount = (account: DesktopAccount) => invoke<DesktopAccount[]>('save_account', { account })
export const getMsClientId = () => invoke<string>('get_ms_client_id')
export const setMsClientId = (clientId: string) => invoke<void>('set_ms_client_id', { clientId })
export const exportHelpPack = (id: string) => invoke<string>('export_help_pack', { id })

export interface DeviceCode {
  device_code: string
  user_code: string
  verification_uri: string
  expires_in: number
  interval: number
}
export type DevicePoll =
  | { status: 'pending' }
  | { status: 'slow_down' }
  | { status: 'expired' }
  | { status: 'declined' }
  | { status: 'success'; name: string; uuid: string; access_token: string; refresh_token?: string }
  | { status: 'error'; message: string }
export const msDeviceCode = (clientId: string) => invoke<DeviceCode>('ms_device_code', { clientId })
export const msPoll = (clientId: string, deviceCode: string) => invoke<DevicePoll>('ms_poll', { clientId, deviceCode })
export interface MsSession {
  name: string
  uuid: string
  access_token: string
  refresh_token?: string
}
export const msBrowserLogin = () => invoke<MsSession>('ms_browser_login')
export const openDataDir = () => invoke<void>('open_data_dir')
export const openInstanceDir = (id: string) => invoke<void>('open_instance_dir', { id })

export interface DesktopModFile {
  name: string
  enabled: boolean
  bytes: number
}
export interface DesktopSave {
  folder: string
  name: string
  modified_secs: number
}
export interface InstanceContent {
  mods: DesktopModFile[]
  resourcepacks: string[]
  shaders: string[]
  saves: DesktopSave[]
  screenshots: string[]
  servers: { name: string; ip: string }[]
}
export const listInstanceContent = (id: string) => invoke<InstanceContent>('list_instance_content', { id })
export const setModEnabled = (id: string, name: string, enabled: boolean) =>
  invoke<void>('set_mod_enabled', { id, name, enabled })
export const deleteMod = (id: string, name: string) =>
  invoke<void>('delete_mod', { id, name })

/* 事件订阅（安装进度 / 游戏退出） */
export async function onInstallProgress(cb: (p: InstallProgress) => void): Promise<() => void> {
  const { listen } = await import('@tauri-apps/api/event')
  return listen<InstallProgress>('install-progress', e => cb(e.payload))
}
export async function onGameExit(cb: (code: unknown) => void): Promise<() => void> {
  const { listen } = await import('@tauri-apps/api/event')
  return listen('game-exit', e => cb(e.payload))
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
