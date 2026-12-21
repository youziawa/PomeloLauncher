/* PomeloLauncher 前端领域类型与界面常量 */
import { t } from '../i18n'

export type LoaderType = 'Vanilla' | 'Fabric' | 'Forge' | 'NeoForge' | 'Quilt'
export type IsolationMode = 'off' | 'saves' | 'full' | 'custom'

export function isolationLabel(mode: IsolationMode) {
  if (mode === 'off') return t('isolation.off')
  if (mode === 'saves') return t('isolation.saves')
  if (mode === 'custom') return t('isolation.custom')
  return t('isolation.full')
}

export type IconKind = 'grass' | 'gear' | 'camera' | 'clock' | 'bug' | 'island'
export type TagColor = 'green' | 'blue' | 'yellow' | 'pink' | 'purple' | 'teal'

export const TAG_COLORS: Record<TagColor, { label: string; hex: string }> = {
  green: { label: '柚叶绿', hex: '#7BA23F' },
  blue: { label: '海盐蓝', hex: '#4A90D9' },
  yellow: { label: '柚瓤黄', hex: '#D9A03F' },
  pink: { label: '樱花粉', hex: '#D96C8E' },
  purple: { label: '薰衣紫', hex: '#8B6FC9' },
  teal: { label: '青碧', hex: '#3FA69B' },
}

export interface ModpackMeta {
  source: 'modrinth' | 'curseforge' | string
  project_id?: string
  slug?: string
  curse_mod_id?: number
  version_id?: string
  version_number?: string
  curse_file_id?: number
  pack_name: string
  managed_files?: string[]
}

export interface Instance {
  id: string
  name: string
  mcVersion: string
  loader: LoaderType
  loaderVersion?: string
  icon: IconKind
  lastPlayed: string
  playTimeSecs: number
  modsCount: number
  hasCustomIcon?: boolean
  memoryMB: number
  autoMemory?: boolean
  java: string
  javaPath?: string
  usesGlobal: boolean
  isolation: IsolationMode
  customGameDir?: string
  installed?: boolean
  favorite: boolean
  tag?: TagColor
  gc?: string
  jvmArgs?: string
  windowWidth?: number
  windowHeight?: number
  fullscreen?: boolean
  autoServer?: string
  lastAccountId?: string
  modpack?: ModpackMeta
}

export function recommendMemoryMB(availableMB: number, totalMB: number, loader: LoaderType, modsCount: number): number {
  const reserve = Math.min(4096, Math.max(1536, Math.floor(totalMB / 4)))
  const safeCap = Math.max(1024, totalMB - reserve)
  const availCap = Math.max(1024, availableMB - 1024)
  const target = loader === 'Vanilla' && modsCount === 0
    ? Math.min(4096, Math.max(2048, Math.floor(totalMB / 4)))
    : modsCount <= 35
      ? Math.min(6144, Math.max(3072, Math.floor((totalMB * 3) / 8)))
      : modsCount <= 100
        ? Math.min(8192, Math.max(4096, Math.floor(totalMB / 2)))
        : Math.min(12288, Math.max(6144, Math.floor((totalMB * 5) / 8)))
  const clamped = Math.min(16384, Math.max(1024, Math.min(target, safeCap, Math.max(2048, availCap))))
  return Math.floor((clamped + 128) / 256) * 256
}

export function tagColorLabel(tag: TagColor): string {
  return t(`tag.${tag}`)
}

export function formatPlayTime(secs: number): string {
  if (!secs || secs < 60) return secs > 0 ? t('time.secs', { n: secs }) : ''
  const mins = Math.floor(secs / 60)
  if (mins < 60) return t('time.mins', { n: mins })
  const h = Math.floor(mins / 60)
  const m = mins % 60
  return m > 0 ? t('time.hoursMins', { h, m }) : t('time.hours', { h })
}

export interface Account {
  id: string
  name: string
  kind: 'microsoft' | 'offline' | 'authlib'
  server?: string
  yggdrasil?: string
  skin: 'steve' | 'alex'
}

export interface Mod {
  id: string
  name: string
  zhName: string
  version: string
  enabled: boolean
  sizeMB: number
  update?: string
  culprit?: boolean
  slug?: string
}

export type ResCategory = 'mod' | 'resourcepack' | 'shader' | 'modpack' | 'world'

export interface ResourceDep {
  id: string
  name: string
  curseId?: number
  installed?: boolean
  installedFile?: string
  disabledFile?: string
}

export interface ResourceItem {
  id: string
  name: string
  zhName: string
  category: ResCategory
  desc: string
  downloads: string
  versions: string[]
  loader?: string
  loaders?: string[]
  deps?: ResourceDep[]
  tone: string
  slug?: string
  source?: 'modrinth' | 'curseforge'
  curseId?: number
  iconUrl?: string
}

export type DlStatus = 'downloading' | 'paused' | 'cancelled' | 'done' | 'error'

export interface DownloadTask {
  id: string
  name: string
  kind: 'game' | 'java' | 'mod' | 'pack' | 'asset'
  sizeMB: number
  progress: number
  speedMBs: number
  status: DlStatus
  source: 'BMCLAPI' | 'Mojang' | 'Modrinth' | 'CurseForge' | 'Azul Zulu' | 'GitHub' | 'Local'
  error?: string
  instanceName?: string
  receivedMB?: number
  canControl?: boolean
  canRetry?: boolean
}

export function accentLabel(key: string): string {
  if (key === 'green' || key === 'blue' || key === 'orange' || key === 'pink' || key === 'purple' || key === 'teal' || key === 'graphite' || key === 'yellow') {
    return t(`accent.${key}`)
  }
  return key
}

export const ACCENTS = [
  { key: 'green', label: '柚叶绿', l: '#7BA23F' },
  { key: 'blue', label: '海盐蓝', l: '#4A90D9' },
  { key: 'orange', label: '柑橘橙', l: '#E8853D' },
  { key: 'pink', label: '樱花粉', l: '#D96C8E' },
  { key: 'purple', label: '薰衣紫', l: '#8B6FC9' },
  { key: 'teal', label: '青碧', l: '#3FA69B' },
  { key: 'graphite', label: '石墨', l: '#6B7280' },
  { key: 'yellow', label: '柚瓤黄', l: '#D9A03F' },
]

export function getTips(): string[] {
  return [t('tip.1'), t('tip.2'), t('tip.3'), t('tip.4')]
}

export const TIPS = [
  '柚子小贴士：版本下载永远由你确认发起，启动器不会在后台自动下载游戏版本。',
  '柚子小贴士：崩溃弹窗里的「导出求助包」已自动脱敏并附带 AI 诊断摘要。',
  '柚子小贴士：在首页滚动鼠标滚轮，可以快速切换实例与账户。',
  '柚子小贴士：实例直接按标准 .minecraft/versions 目录结构存放，可与其他主流启动器无缝互通。',
]

let seq = 100
export const uid = (p: string) => `${p}${++seq}`
