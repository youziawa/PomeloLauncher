import { describe, it, expect } from 'vitest'
import { zhHans } from './zh-Hans'
import { zhHant } from './zh-Hant'
import { en } from './en'
import { resolveLocale, setActiveLocale, t } from './index'

function extractPlaceholders(text: string): string[] {
  return Array.from(new Set(text.match(/\{[a-zA-Z0-9_]+\}/g) ?? [])).sort()
}

describe('i18n trilingual dictionaries', () => {
  const baseKeys = Object.keys(zhHans).sort()

  it('keeps identical key sets across zh-Hans, zh-Hant, and en', () => {
    expect(Object.keys(zhHant).sort()).toEqual(baseKeys)
    expect(Object.keys(en).sort()).toEqual(baseKeys)
  })

  it('keeps interpolation placeholders consistent across locales', () => {
    for (const key of baseKeys as Array<keyof typeof zhHans>) {
      const expected = extractPlaceholders(zhHans[key])
      expect(extractPlaceholders(zhHant[key]), `zh-Hant mismatch on ${key}`).toEqual(expected)
      expect(extractPlaceholders(en[key]), `en mismatch on ${key}`).toEqual(expected)
    }
  })

  it('does not leak third-party launcher names into user-facing UI strings', () => {
    const forbidden = /\b(HMCL|SJMCL|PCL2?|BakaXL|MultiMC)\b/i
    for (const [localeName, dict] of [
      ['zh-Hans', zhHans],
      ['zh-Hant', zhHant],
      ['en', en],
    ] as const) {
      for (const [key, val] of Object.entries(dict)) {
        // 允许导入向导中说明兼容的整合包格式（MultiMC 格式），其余文案禁止出现竞品名
        if (key.includes('import') || key.includes('pack') || key.includes('Pack')) continue
        expect(forbidden.test(val), `unexpected launcher name in ${localeName}.${key}: ${val}`).toBe(false)
      }
    }
  })

  it('resolves locales and interpolates variables', () => {
    expect(resolveLocale('en')).toBe('en')
    expect(resolveLocale('zh-Hant')).toBe('zh-Hant')
    setActiveLocale('en')
    expect(t('toast.accAdded', { name: 'Steve' })).toContain('Steve')
    setActiveLocale('zh-Hans')
  })
})
