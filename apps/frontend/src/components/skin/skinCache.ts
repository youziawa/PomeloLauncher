/* 账号皮肤持久化 SWR 缓存（localStorage + 会话内后台静默刷新） */
import { useEffect, useState } from 'react'
import type { Account } from '../../types'
import { mojangSkin, yggdrasilSkin } from '../../api/desktop'

export interface CachedSkin {
  dataUrl: string
  slim: boolean
}

const SKIN_CACHE_KEY = 'pomelo-skin-cache-v1'
const SKIN_CACHE_MAX = 24
const yggSkinCache = new Map<string, CachedSkin>()
const refreshedInSession = new Set<string>()
const skinListeners = new Set<() => void>()

function hydrateSkinCache() {
  try {
    const raw = localStorage.getItem(SKIN_CACHE_KEY)
    if (!raw) return
    const parsed = JSON.parse(raw) as Record<string, { dataUrl?: unknown; slim?: unknown }>
    if (!parsed || typeof parsed !== 'object') return
    for (const [k, v] of Object.entries(parsed)) {
      if (v && typeof v.dataUrl === 'string' && v.dataUrl.startsWith('data:image/')) {
        yggSkinCache.set(k, { dataUrl: v.dataUrl, slim: Boolean(v.slim) })
      }
    }
  } catch { /* ignore */ }
}

function persistSkinCache() {
  try {
    const entries = Array.from(yggSkinCache.entries()).slice(-SKIN_CACHE_MAX)
    const obj: Record<string, CachedSkin> = {}
    for (const [k, v] of entries) obj[k] = v
    localStorage.setItem(SKIN_CACHE_KEY, JSON.stringify(obj))
  } catch { /* ignore quota errors */ }
}

hydrateSkinCache()

export function invalidateAccountSkin(uuid?: string, replacement?: CachedSkin) {
  if (uuid) {
    const msKey = `ms|${uuid}`
    if (replacement) {
      yggSkinCache.set(msKey, replacement)
      refreshedInSession.add(msKey)
    } else {
      yggSkinCache.delete(msKey)
      refreshedInSession.delete(msKey)
    }
    for (const k of Array.from(yggSkinCache.keys())) {
      if (k.endsWith(`|${uuid}`) && k !== msKey) {
        yggSkinCache.delete(k)
        refreshedInSession.delete(k)
      }
    }
  } else {
    yggSkinCache.clear()
    refreshedInSession.clear()
  }
  persistSkinCache()
  skinListeners.forEach(fn => fn())
}

export function useAccountSkinState(account?: Account) {
  const api = account?.kind === 'authlib' ? account.yggdrasil : undefined
  const uuid = account && (account.kind === 'authlib' || account.kind === 'microsoft') ? account.id : undefined
  const key = account?.kind === 'microsoft' && uuid
    ? `ms|${uuid}`
    : api && uuid ? `ygg|${api}|${uuid}` : ''
  const [rev, setRev] = useState(0)
  const cachedNow = key ? yggSkinCache.get(key) ?? null : null
  const [state, setState] = useState<{ key: string; skin: CachedSkin | null; loading: boolean }>(() => ({
    key,
    skin: cachedNow,
    loading: Boolean(key && !cachedNow),
  }))

  useEffect(() => {
    const bump = () => setRev(v => v + 1)
    skinListeners.add(bump)
    return () => { skinListeners.delete(bump) }
  }, [])

  useEffect(() => {
    if (!key || !uuid) {
      setState({ key: '', skin: null, loading: false })
      return
    }
    const cached = yggSkinCache.get(key)
    if (cached) {
      setState({ key, skin: cached, loading: false })
      if (refreshedInSession.has(key)) return
    } else {
      setState({ key, skin: null, loading: true })
    }
    let on = true
    const job = account?.kind === 'microsoft'
      ? mojangSkin(uuid)
      : api ? yggdrasilSkin(api, uuid) : Promise.reject(new Error('没有皮肤来源'))
    job
      .then(s => {
        const next: CachedSkin = { dataUrl: s.data_url, slim: s.model === 'slim' }
        refreshedInSession.add(key)
        const unchanged = cached && cached.dataUrl === next.dataUrl && cached.slim === next.slim
        yggSkinCache.set(key, next)
        persistSkinCache()
        if (on && !unchanged) setState({ key, skin: next, loading: false })
      })
      .catch(() => {
        if (on && !cached) setState({ key, skin: null, loading: false })
      })
    return () => { on = false }
  }, [account?.kind, api, key, uuid, rev])

  if (state.key !== key) {
    return { skin: cachedNow, loading: Boolean(key && !cachedNow) }
  }
  return { skin: state.skin, loading: state.loading }
}

export function useAccountSkin(account?: Account) {
  return useAccountSkinState(account).skin
}
