/* 官方资源链路：项目 LOGO / 纹理辅助 */

const iconCache = new Map<string, Promise<string | null>>()

export function fetchModrinthIcon(slug: string): Promise<string | null> {
  if (!iconCache.has(slug)) {
    iconCache.set(slug, (async () => {
      try {
        const ctl = new AbortController()
        const timer = setTimeout(() => ctl.abort(), 5000)
        const res = await fetch(`https://api.modrinth.com/v2/project/${encodeURIComponent(slug)}`, { signal: ctl.signal })
        clearTimeout(timer)
        if (!res.ok) return null
        const data = await res.json()
        return typeof data.icon_url === 'string' && data.icon_url ? data.icon_url : null
      } catch {
        return null
      }
    })())
  }
  return iconCache.get(slug)!
}

export const headUrl = (name: string, size = 64) =>
  `https://mc-heads.net/avatar/${encodeURIComponent(name)}/${size}`

export const skinUrl = (name: string) =>
  `https://mc-heads.net/skin/${encodeURIComponent(name)}`

let skinRemoteDisabled = false
export const isSkinRemoteDisabled = () => skinRemoteDisabled
export const disableSkinRemote = () => { skinRemoteDisabled = true }

export function preloadImage(url: string, timeoutMs = 4000): Promise<string | null> {
  return new Promise(resolve => {
    const img = new Image()
    img.crossOrigin = 'anonymous'
    const timer = setTimeout(() => { img.src = ''; resolve(null) }, timeoutMs)
    img.onload = () => { clearTimeout(timer); resolve(url) }
    img.onerror = () => { clearTimeout(timer); resolve(null) }
    img.src = url
  })
}
