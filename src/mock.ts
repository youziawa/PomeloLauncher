/* 启动器前端类型与少量文案。实例、账户和资源都从桌面核心读取，这里不再放演示数据。 */

export type LoaderType = 'Vanilla' | 'Fabric' | 'Forge' | 'NeoForge' | 'Quilt'
export type IsolationMode = 'off' | 'saves' | 'full'
export function isolationLabel(mode: IsolationMode) {
  if (mode === 'off') return '不隔离'
  if (mode === 'saves') return '隔离存档'
  return '完全隔离'
}
export type IconKind = 'grass' | 'gear' | 'camera' | 'clock' | 'bug' | 'island'
export type TagColor = 'green' | 'blue' | 'yellow' | 'pink' | 'purple' | 'teal'

export interface Instance {
  id: string
  name: string
  mcVersion: string
  loader: LoaderType
  loaderVersion?: string
  icon: IconKind
  tag: TagColor
  favorite: boolean
  lastPlayed: string
  playTime: string
  modsCount: number
  memoryMB: number
  java: string
  crashDemo?: boolean
  isolation: IsolationMode
  autoServer?: string
  installed?: boolean
}

export interface Account {
  id: string
  name: string
  kind: 'microsoft' | 'offline' | 'authlib'
  server?: string
  skin: 'steve' | 'alex' | 'pomelo'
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

export interface PackItem { id: string; name: string; zhName: string; enabled: boolean; note?: string }

export interface Server { id: string; name: string; address: string; ping: number; online: number; max: number }
export interface Save { id: string; name: string; mode: string; version: string; lastPlayed: string; sizeMB: number }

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

export type DlStatus = 'downloading' | 'paused' | 'done' | 'error'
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

export interface LogLine { t: string; level: 'INFO' | 'WARN' | 'ERROR'; text: string }

export const TAG_COLORS: Record<TagColor, string> = {
  green: '#7BA23F', blue: '#4A90D9', yellow: '#D9A03F', pink: '#D96C8E', purple: '#8B6FC9', teal: '#3FA69B',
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

export const initialInstances: Instance[] = []

export const initialAccounts: Account[] = []

export const initialMods: Record<string, Mod[]> = {}

export const initialPacks: Record<string, { resourcepacks: PackItem[]; shaders: PackItem[] }> = {}

export const initialServers: Record<string, Server[]> = {}

export const initialSaves: Record<string, Save[]> = {}

export const resourceCatalog: ResourceItem[] = []

export const initialDownloads: DownloadTask[] = []

export const PREFLIGHT_CHECKS = [
  'Java 21 已就绪（自动匹配）',
  '内存分配 4 GB · 系统余量充足',
  '前置模组完整（Fabric API ✓）',
  '游戏文件完整性校验通过',
  '账户令牌有效',
]

export const LAUNCH_MILESTONES: { at: number; line: string }[] = [
  { at: 4, line: '解析版本 JSON：1.21.4（inheritsFrom: fabric-loader-0.16.9）' },
  { at: 14, line: '校验资产完整性… 214 个文件全部通过' },
  { at: 28, line: '构建类路径：87 个库，解压 natives 至临时目录' },
  { at: 42, line: '注入 JVM 参数：-Xmx4G -XX:+UseG1GC -XX:+UnlockExperimentalVMOptions' },
  { at: 56, line: '挂载 LWJGL Unsafe Agent（性能修复，适用版本已核对）' },
  { at: 70, line: '组装游戏参数：--username Steve_柚子 --accessToken ***（已脱敏）' },
  { at: 86, line: '启动游戏进程（PID 12345），工作目录：instances/i1/.minecraft' },
]

export const AMBIENT_LOGS = [
  '[Render thread/INFO]: OpenGL 4.6.0 NVIDIA 566.14',
  '[Render thread/INFO]: 已加载 47 个模组（Fabric Loader 0.16.9）',
  '[Render thread/INFO]: Sodium 0.6.5 渲染后端已启用',
  '[Render thread/INFO]: 声音引擎初始化完成（OpenAL Soft）',
  '[Worker-Main/INFO]: 已加载 128 个资源包条目',
  '[Render thread/INFO]: 进入世界：新的世界',
  '[Server thread/INFO]: 正在准备生成区域… 62%',
  '[Render thread/INFO]: 光影管线：Complementary Reimagined 已编译',
]

export const CRASH_LINES: LogLine[] = [
  { t: '01:02:41', level: 'ERROR', text: '[Render thread/FATAL]: Mixin apply for mod exampleconflict failed' },
  { t: '01:02:41', level: 'ERROR', text: 'org.spongepowered.asm.mixin.transformer.throwables.MixinApplyError:' },
  { t: '01:02:41', level: 'ERROR', text: '  @Inject target net.minecraft.client.renderer.LevelRenderer was already redirected by anothermod' },
  { t: '01:02:41', level: 'ERROR', text: '  at exampleconflict/mixin/RendererMixin.java:42' },
  { t: '01:02:42', level: 'ERROR', text: 'Caused by: org.spongepowered.asm.mixin.injection.throwables.InjectionError' },
  { t: '01:02:42', level: 'ERROR', text: '游戏进程已退出，退出码：1' },
]

export const CRASH_INFO = {
  title: '游戏崩溃了',
  cause: 'Mod「ExampleConflict（示例冲突 Mod）」与「AnotherMod（另一个 Mod）」同时修改了渲染器，发生 Mixin 注入冲突。',
  suggestion: '禁用 ExampleConflict 后重试；或将两个 Mod 更新到互相兼容的版本。',
  culpritId: 'm40',
  detail: CRASH_LINES.map(l => `[${l.t}] [${l.level}] ${l.text}`).join('\n') + '\n\n—— 求助包将自动脱敏：用户名 / 本机路径 / 令牌 / 服务器 IP ——',
}

export const TIPS = [
  '柚子小贴士：版本下载永远由你确认发起，启动器不会在后台自动下载游戏版本。',
  '柚子小贴士：崩溃弹窗里的「导出求助包」已自动脱敏，可放心发到社区。',
  '柚子小贴士：在首页滚动鼠标滚轮，可以快速切换实例与账户。',
  '柚子小贴士：下载失败会自动回退到官方源重试，无需手动干预。',
]

let seq = 100
export const uid = (p: string) => `${p}${++seq}`
export const nowTime = () => new Date().toTimeString().slice(0, 8)
