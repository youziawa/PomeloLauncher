import { describe, expect, it } from 'vitest'
import { isKnownMcVersion, shouldShowMcVersionBadge } from './mcVersion'

describe('mcVersion helpers', () => {
  it('recognizes standard, year-based, snapshot, and legacy MC versions', () => {
    for (const v of ['1.21', '1.21.1', '1.12.2', '1.21.4-rc1', '1.21.4-pre2', '26.1', '26.4-snapshot-1', '24w14a', 'b1.7.3']) {
      expect(isKnownMcVersion(v)).toBe(true)
    }
    for (const v of ['', '1.21-QUTC', '1.21.1-Fabric 0.19.3', 'XPlus PerioTable Modpack (Fabric)', 'MyPack']) {
      expect(isKnownMcVersion(v)).toBe(false)
    }
  })

  it('shows real MC versions and hides duplicate undetectable custom names', () => {
    expect(shouldShowMcVersionBadge('XPlus PerioTable Modpack (Fabric)', '1.21.1')).toBe(true)
    expect(shouldShowMcVersionBadge('1.21.1', '1.21.1')).toBe(true)
    expect(shouldShowMcVersionBadge('26.4', '26.4')).toBe(true)
    expect(shouldShowMcVersionBadge('XPlus PerioTable Modpack (Fabric)', 'XPlus PerioTable Modpack (Fabric)')).toBe(false)
    expect(shouldShowMcVersionBadge('1.21-QUTC', '1.21-QUTC')).toBe(false)
    expect(shouldShowMcVersionBadge('MyPack', '')).toBe(false)
  })
})
