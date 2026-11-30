/* PomeloLauncher 前端领域类型与界面常量 */

export type LoaderType = 'Vanilla' | 'Fabric' | 'Forge' | 'NeoForge' | 'Quilt'
export type IsolationMode = 'off' | 'saves' | 'full'

export function isolationLabel(mode: IsolationMode) {
  if (mode === 'off') return '不隔离'
  if (mode === 'saves') return '隔离存档'
  return '完全隔离'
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
  java: string
  javaPath?: string
  isolation: IsolationMode
  installed?: boolean
  favorite: boolean
  tag?: TagColor
  gc?: string
  jvmArgs?: string
  windowWidth?: number
  windowHeight?: number
  fullscreen?: boolean
  autoServer?: string
}

export function formatPlayTime(secs: number): string {
  if (!secs || secs < 60) return secs > 0 ? `${secs} 秒` : ''
  const mins = Math.floor(secs / 60)
  if (mins < 60) return `${mins} 分钟`
  const h = Math.floor(mins / 60)
  const m = mins % 60
  return m > 0 ? `${h} 小时 ${m} 分` : `${h} 小时`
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

export interface ResourceItem {
  id: string
  name: string
  zhName: string
  category: ResCategory
  desc: string
  downloads: string
  versions: string[]
  loader?: string
  deps?: { id: string; name: string }[]
  tone: string
  slug?: string
  source?: 'modrinth' | 'curseforge'
  curseId?: number
  iconUrl?: string
}

export type DlStatus = 'downloading' | 'done' | 'error'

export interface DownloadTask {
  id: string
  name: string
  kind: 'game' | 'java' | 'mod' | 'pack' | 'asset'
  sizeMB: number
  progress: number
  speedMBs: number
  status: DlStatus
  source: 'BMCLAPI' | 'Mojang' | 'Modrinth' | 'CurseForge'
  error?: string
  instanceName?: string
  receivedMB?: number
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

export const TIPS = [
  '柚子小贴士：版本下载永远由你确认发起，启动器不会在后台自动下载游戏版本。',
  '柚子小贴士：崩溃弹窗里的「导出求助包」已自动脱敏并附带 AI 诊断摘要。',
  '柚子小贴士：在首页滚动鼠标滚轮，可以快速切换实例与账户。',
  '柚子小贴士：新版实例直接按标准版本目录存放，可与 HMCL / SJMCL 游戏文件夹无缝互通。',
]

let seq = 100
export const uid = (p: string) => `${p}${++seq}`
