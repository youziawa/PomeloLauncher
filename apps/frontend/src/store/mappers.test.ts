import { describe, it, expect } from 'vitest'
import {
  defaultSettings,
  fromAppConfig,
  toAppConfig,
  mapDesktopInstance,
  mapDesktopAccount,
  resolveInstanceDisplayWith,
} from './mappers'
import type { DesktopAccount, DesktopInstance } from '../api/desktop'

describe('store/mappers', () => {
  it('round-trips Settings <-> AppConfig faithfully', () => {
    const custom = {
      ...defaultSettings,
      theme: 'dark' as const,
      language: 'en' as const,
      wallpaper: true,
      wallpaperMode: 'custom' as const,
      wallpaperOpacity: 65,
      wallpaperBlur: 6,
      wallpaperInterval: 30,
      wallpaperFolder: '',
      memory: 6144,
      autoMemory: false,
      isolation: 'saves' as const,
      updateChannel: 'beta' as const,
      onboardingCompleted: true,
    }
    const cfg = toAppConfig(custom)
    const back = fromAppConfig(cfg)
    expect(back).toEqual(custom)
  })

  it('falls back safely on legacy or unknown AppConfig values', () => {
    const cfg = {
      ...toAppConfig(defaultSettings),
      wallpaper_mode: 'builtin',
      wallpaper: true,
      theme: 'weird',
      isolation: 'weird',
    } as unknown as ReturnType<typeof toAppConfig>
    const mapped = fromAppConfig(cfg)
    expect(mapped.wallpaperMode).toBe('off')
    expect(mapped.wallpaper).toBe(false)
    expect(mapped.theme).toBe('light')
    expect(mapped.isolation).toBe('full')
  })

  it('syncs and clamps autoBackupSaves / backupMaxCount across round-trips', () => {
    const legacy = { ...toAppConfig(defaultSettings) }
    delete legacy.auto_backup_saves
    delete legacy.backup_max_count
    const fromLegacy = fromAppConfig(legacy)
    expect(fromLegacy.autoBackupSaves).toBe(false)
    expect(fromLegacy.backupMaxCount).toBe(5)

    const enabled = { ...defaultSettings, autoBackupSaves: true, backupMaxCount: 10 }
    const cfg = toAppConfig(enabled)
    expect(cfg.auto_backup_saves).toBe(true)
    expect(cfg.backup_max_count).toBe(10)
    expect(fromAppConfig(cfg).autoBackupSaves).toBe(true)
    expect(fromAppConfig(cfg).backupMaxCount).toBe(10)

    expect(fromAppConfig({ ...cfg, backup_max_count: 0 }).backupMaxCount).toBe(1)
    expect(fromAppConfig({ ...cfg, backup_max_count: -3 }).backupMaxCount).toBe(1)
    expect(fromAppConfig({ ...cfg, backup_max_count: 99 }).backupMaxCount).toBe(20)
    expect(toAppConfig({ ...enabled, backupMaxCount: 0 }).backup_max_count).toBe(1)
    expect(toAppConfig({ ...enabled, backupMaxCount: 99 }).backup_max_count).toBe(20)
  })

  it('maps DesktopInstance and DesktopAccount into UI models', () => {
    const rawInst: DesktopInstance = {
      id: '1.21.4-fabric',
      name: '1.21.4 Fabric',
      mc_version: '1.21.4',
      loader: 'fabric',
      loader_version: '0.16.10',
      memory_mb: 4096,
      auto_memory: true,
      java_path: 'C:\\Java\\jdk-21\\bin\\javaw.exe',
      uses_global: false,
      isolation: 'custom',
      custom_game_dir: 'E:\\MC\\Custom',
      created_at: '2026-12-16 12:00',
      installed: true,
      favorite: true,
      tag: 'green',
      gc: 'zgc',
      mods_count: 12,
    }
    const inst = mapDesktopInstance(rawInst)
    expect(inst.loader).toBe('Fabric')
    expect(inst.icon).toBe('grass')
    expect(inst.java).toContain('javaw.exe')
    expect(inst.tag).toBe('green')

    const rawAcc: DesktopAccount = {
      uuid: 'u-1',
      name: 'Youzi',
      kind: 'authlib',
      access_token: 'tok',
      yggdrasil: 'https://littleskin.cn/api/yggdrasil',
      skin: 'alex',
    }
    const acc = mapDesktopAccount(rawAcc)
    expect(acc).toEqual({
      id: 'u-1',
      name: 'Youzi',
      kind: 'authlib',
      server: 'littleskin.cn',
      yggdrasil: 'https://littleskin.cn/api/yggdrasil',
      skin: 'alex',
    })
  })

  it('resolves instance display according to usesGlobal flag', () => {
    const inst = mapDesktopInstance({
      id: 'v1',
      name: 'V1',
      mc_version: '1.21.4',
      loader: 'vanilla',
      memory_mb: 2048,
      auto_memory: false,
      uses_global: true,
      isolation: 'off',
      created_at: '2026-12-16 12:00',
      installed: true,
      gc: 'shenandoah',
    })
    const globalSettings = {
      ...defaultSettings,
      autoMemory: false,
      memory: 6144,
      isolation: 'full' as const,
      defaultGc: 'g1',
    }
    const mem = { total_mb: 16384, available_mb: 8192, used_mb: 8192 }
    const usingGlobal = resolveInstanceDisplayWith(inst, globalSettings, mem)
    expect(usingGlobal.usesGlobal).toBe(true)
    expect(usingGlobal.memoryMB).toBe(6144)
    expect(usingGlobal.effectiveIsolation).toBe('full')

    const override = resolveInstanceDisplayWith({ ...inst, usesGlobal: false }, globalSettings, mem)
    expect(override.usesGlobal).toBe(false)
    expect(override.memoryMB).toBe(2048)
    expect(override.effectiveIsolation).toBe('off')
    expect(override.gc).toBe('shenandoah')
  })
})
