import { describe, it, expect } from 'vitest'
import { sanitizeInstanceId, validateInstanceName } from './instanceName'
import { chineseNameWarning } from './accountName'
import { headUrl, skinUrl } from './network'
import type { Instance, DownloadTask } from '../types'

function makeInst(id: string, name: string): Instance {
  return {
    id,
    name,
    mcVersion: '1.21.4',
    loader: 'Vanilla',
    icon: 'island',
    lastPlayed: '',
    playTimeSecs: 0,
    modsCount: 0,
    memoryMB: 4096,
    java: 'Java（自动匹配）',
    usesGlobal: true,
    isolation: 'full',
    installed: true,
    favorite: false,
    gc: 'g1',
  }
}

describe('instanceName utilities', () => {
  it('sanitizes unsafe characters and collapses parent segments', () => {
    expect(sanitizeInstanceId('  My Pack: 1.21  ')).toBe('My-Pack--1.21')
    expect(sanitizeInstanceId('a..b...c')).toBe('a-b-.c')
    expect(sanitizeInstanceId('   ...   ')).toBe('instance')
  })

  it('validates empty, tooLong, invalidChars, reserved, and duplicate names', () => {
    const existing = [makeInst('1.21.4-fabric', '1.21.4 Fabric')]
    expect(validateInstanceName('   ', existing)?.code).toBe('empty')
    expect(validateInstanceName('a'.repeat(61), existing)?.code).toBe('tooLong')
    expect(validateInstanceName('bad/name', existing)?.code).toBe('invalidChars')
    expect(validateInstanceName('CON', existing)?.code).toBe('reserved')
    expect(validateInstanceName('con.txt', existing)?.code).toBe('reserved')
    expect(validateInstanceName('1.21.4 fabric', existing)?.code).toBe('duplicate')
    expect(validateInstanceName('1.21.4-fabric', existing)?.code).toBe('duplicate')
    expect(validateInstanceName('1.21.4 Fabric', existing, { excludeId: '1.21.4-fabric' })).toBeNull()
    expect(validateInstanceName('1.21.4 NeoForge', existing)).toBeNull()
  })

  it('rejects names colliding with active game/pack downloads', () => {
    const active: DownloadTask[] = [
      {
        id: 'dl-1',
        name: 'Preparing',
        kind: 'game',
        sizeMB: 0,
        progress: 10,
        speedMBs: 1,
        status: 'downloading',
        source: 'BMCLAPI',
        instanceName: 'Survival 1.21',
      },
    ]
    expect(validateInstanceName('survival-1.21', [], { activeDownloads: active })?.code).toBe('duplicate')
  })
})

describe('accountName & network utilities', () => {
  it('warns on CJK characters in offline player name', () => {
    expect(chineseNameWarning('Steve_123')).toBeNull()
    expect(chineseNameWarning('柚子玩家')).toBeTruthy()
  })

  it('builds encoded avatar and skin URLs', () => {
    expect(headUrl('Youzi awa', 64)).toBe('https://mc-heads.net/avatar/Youzi%20awa/64')
    expect(skinUrl('Youzi_awa')).toBe('https://mc-heads.net/skin/Youzi_awa')
  })
})
