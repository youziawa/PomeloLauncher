import { zhHans, type I18nKey } from './zh-Hans'
import { zhHant } from './zh-Hant'
import { en } from './en'

export type { I18nKey }
export type LocaleSetting = 'system' | 'zh-Hans' | 'zh-Hant' | 'en'
export type ResolvedLocale = 'zh-Hans' | 'zh-Hant' | 'en'

const DICTS: Record<ResolvedLocale, Record<I18nKey, string>> = {
  'zh-Hans': zhHans,
  'zh-Hant': zhHant,
  en,
}

let activeLocale: ResolvedLocale = 'zh-Hans'

export function resolveLocale(setting: string | undefined): ResolvedLocale {
  if (setting === 'zh-Hans' || setting === 'zh-Hant' || setting === 'en') return setting
  const nav = (typeof navigator !== 'undefined' ? navigator.language : 'zh-CN').toLowerCase()
  if (nav.startsWith('zh')) {
    if (nav.includes('tw') || nav.includes('hk') || nav.includes('mo') || nav.includes('hant')) {
      return 'zh-Hant'
    }
    return 'zh-Hans'
  }
  return 'en'
}

export function setActiveLocale(loc: ResolvedLocale) {
  activeLocale = loc
  if (typeof document !== 'undefined') {
    document.documentElement.lang = loc
  }
}

export function getActiveLocale(): ResolvedLocale {
  return activeLocale
}

export function t(key: I18nKey, vars?: Record<string, string | number>): string {
  const dict = DICTS[activeLocale] ?? zhHans
  let text = dict[key] ?? zhHans[key] ?? key
  if (vars) {
    for (const [k, v] of Object.entries(vars)) {
      text = text.split(`{${k}}`).join(String(v))
    }
  }
  return text
}
