import { describe, it, expect, afterEach } from 'vitest'
import { argbFromRgb } from '@material/material-color-utilities'
import { buildMonetTokens, applyMonetToRoot } from './monet'

describe('utils/monet', () => {
  afterEach(() => {
    applyMonetToRoot(null)
  })

  it('builds valid light and dark HCT palettes for warm and cool seeds', () => {
    const warmSeed = argbFromRgb(220, 120, 64)
    const coolSeed = argbFromRgb(64, 140, 224)

    for (const seed of [warmSeed, coolSeed]) {
      for (const mode of ['light', 'dark'] as const) {
        const res = buildMonetTokens(seed, mode)
        expect(res.seedHex).toMatch(/^#[0-9a-f]{6}$/i)
        expect(res.swatches).toHaveLength(5)
        for (const sw of res.swatches) {
          expect(sw).toMatch(/^#[0-9a-f]{6}$/i)
        }
        expect(res.vars['--primary']).toMatch(/^#[0-9a-f]{6}$/i)
        expect(res.vars['--monet-card']).toMatch(/^#[0-9a-f]{6}$/i)
        expect(res.vars['--text']).not.toBe(res.vars['--surface'])
      }
    }
  })

  it('applies and cleanly clears CSS custom properties on documentElement', () => {
    const tokens = buildMonetTokens(argbFromRgb(90, 170, 140), 'dark')
    applyMonetToRoot(tokens)
    expect(document.documentElement.dataset.monet).toBe('on')
    expect(document.documentElement.style.getPropertyValue('--primary')).toBe(tokens.vars['--primary'])
    expect(document.documentElement.style.getPropertyValue('--monet-card')).toBe(tokens.vars['--monet-card'])

    applyMonetToRoot(null)
    expect(document.documentElement.dataset.monet).toBeUndefined()
    expect(document.documentElement.style.getPropertyValue('--primary')).toBe('')
    expect(document.documentElement.style.getPropertyValue('--monet-card')).toBe('')
  })
})
