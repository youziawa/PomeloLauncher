/* Google Monet（Material Color Utilities）动态取色引擎 */
import {
  QuantizerCelebi,
  Score,
  argbFromRgb,
  hexFromArgb,
  themeFromSourceColor,
} from '@material/material-color-utilities'

export interface MonetTokens {
  seedHex: string
  vars: Record<string, string>
  swatches: string[]
}

const MONET_VAR_KEYS = [
  '--bg',
  '--desktop',
  '--surface',
  '--surface-2',
  '--surface-3',
  '--monet-card',
  '--monet-bar',
  '--text',
  '--muted',
  '--border',
  '--border-strong',
  '--primary',
  '--primary-press',
  '--on-primary',
  '--primary-soft',
  '--primary-soft-2',
  '--accent',
  '--accent-soft',
  '--log-bg',
] as const

const MAX_SEED_CACHE = 48
const seedCache = new Map<string, number>()

/** 为未显式传 cacheKey 的图片 URL 生成低碰撞指纹（规避相同 base64 头部碰撞）。 */
export function buildSeedCacheKey(imageUrl: string, cacheKey?: string): string {
  if (cacheKey) return `k:${cacheKey}`
  const len = imageUrl.length
  if (len <= 160) return `u:${imageUrl}`
  let h = 2166136261
  const step = Math.max(1, Math.floor(len / 96))
  for (let i = 0; i < len; i += step) {
    h ^= imageUrl.charCodeAt(i)
    h = Math.imul(h, 16777619)
  }
  return `h:${len}:${(h >>> 0).toString(36)}:${imageUrl.slice(-24)}`
}

function setSeedCache(key: string, seed: number) {
  if (seedCache.has(key)) seedCache.delete(key)
  seedCache.set(key, seed)
  while (seedCache.size > MAX_SEED_CACHE) {
    const oldest = seedCache.keys().next().value
    if (oldest !== undefined) seedCache.delete(oldest)
  }
}

/** 从图片 URL（data URL 或本地 URL）提取 Google Monet 最佳种子色（ARGB）。 */
export async function extractMonetSeedFromUrl(imageUrl: string, cacheKey?: string): Promise<number> {
  const key = buildSeedCacheKey(imageUrl, cacheKey)
  const cached = seedCache.get(key)
  if (cached !== undefined) {
    // 命中 LRU 刷新顺序
    seedCache.delete(key)
    seedCache.set(key, cached)
    return cached
  }

  const img = await new Promise<HTMLImageElement>((resolve, reject) => {
    const el = new Image()
    el.decoding = 'async'
    el.onload = () => resolve(el)
    el.onerror = () => reject(new Error('wallpaper image decode failed'))
    el.src = imageUrl
  })

  const size = 128
  const canvas = document.createElement('canvas')
  canvas.width = size
  canvas.height = size
  const ctx = canvas.getContext('2d', { willReadFrequently: true })
  if (!ctx) {
    const fallback = 0xff7ba23f
    setSeedCache(key, fallback)
    return fallback
  }

  ctx.drawImage(img, 0, 0, size, size)
  const { data } = ctx.getImageData(0, 0, size, size)
  const pixels: number[] = []
  for (let i = 0; i < data.length; i += 4) {
    const a = data[i + 3]
    if (a < 200) continue
    pixels.push(argbFromRgb(data[i], data[i + 1], data[i + 2]))
  }

  const quantized = QuantizerCelebi.quantize(pixels, 128)
  const ranked = Score.score(quantized)
  const seed = ranked[0] ?? 0xff7ba23f
  setSeedCache(key, seed)
  return seed
}

/** 使用 Google HCT 色彩空间生成浅色 / 深色语义化 CSS 令牌与预览色板。 */
export function buildMonetTokens(sourceArgb: number, mode: 'light' | 'dark'): MonetTokens {
  const theme = themeFromSourceColor(sourceArgb)
  const scheme = mode === 'dark' ? theme.schemes.dark : theme.schemes.light
  const p = theme.palettes

  const vars: Record<string, string> = {
    '--bg': hexFromArgb(p.neutral.tone(mode === 'dark' ? 10 : 98)),
    '--desktop': hexFromArgb(p.neutral.tone(mode === 'dark' ? 6 : 94)),
    '--surface': hexFromArgb(p.neutralVariant.tone(mode === 'dark' ? 16 : 97)),
    '--surface-2': hexFromArgb(p.neutralVariant.tone(mode === 'dark' ? 13 : 93)),
    '--surface-3': hexFromArgb(p.neutralVariant.tone(mode === 'dark' ? 21 : 89)),
    '--monet-card': hexFromArgb(p.neutralVariant.tone(mode === 'dark' ? 17 : 96)),
    '--monet-bar': hexFromArgb(p.neutralVariant.tone(mode === 'dark' ? 12 : 95)),
    '--text': hexFromArgb(scheme.onSurface),
    '--muted': hexFromArgb(scheme.onSurfaceVariant),
    '--border': hexFromArgb(scheme.outlineVariant),
    '--border-strong': hexFromArgb(scheme.outline),
    '--primary': hexFromArgb(scheme.primary),
    '--primary-press': hexFromArgb(p.primary.tone(mode === 'dark' ? 88 : 34)),
    '--on-primary': hexFromArgb(scheme.onPrimary),
    '--primary-soft': hexFromArgb(p.primary.tone(mode === 'dark' ? 24 : 92)),
    '--primary-soft-2': hexFromArgb(p.primary.tone(mode === 'dark' ? 30 : 86)),
    '--accent': hexFromArgb(scheme.tertiary),
    '--accent-soft': hexFromArgb(scheme.tertiaryContainer),
    '--log-bg': hexFromArgb(p.neutral.tone(mode === 'dark' ? 11 : 97)),
  }

  const swatches = [
    hexFromArgb(sourceArgb),
    hexFromArgb(p.primary.tone(mode === 'dark' ? 78 : 45)),
    hexFromArgb(p.secondary.tone(mode === 'dark' ? 76 : 50)),
    hexFromArgb(p.tertiary.tone(mode === 'dark' ? 76 : 50)),
    hexFromArgb(p.neutralVariant.tone(mode === 'dark' ? 24 : 90)),
  ]

  return {
    seedHex: hexFromArgb(sourceArgb),
    vars,
    swatches,
  }
}

/** 将 Monet 令牌挂载到根元素；传 null 时彻底清除并恢复静态主题。 */
export function applyMonetToRoot(tokens: MonetTokens | null): void {
  const root = document.documentElement
  if (!tokens) {
    delete root.dataset.monet
    for (const key of MONET_VAR_KEYS) {
      root.style.removeProperty(key)
    }
    return
  }
  root.dataset.monet = 'on'
  for (const key of MONET_VAR_KEYS) {
    const val = tokens.vars[key]
    if (val) root.style.setProperty(key, val)
  }
}
