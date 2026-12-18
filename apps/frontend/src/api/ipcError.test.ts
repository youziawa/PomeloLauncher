import { describe, expect, it } from 'vitest'
import {
  IpcError,
  formatIpcError,
  isCancelledError,
  isGameRunningError,
  isIpcError,
  normalizeIpcError,
} from './ipcError'

describe('ipcError', () => {
  it('normalizes structured Tauri error payloads and preserves clean toString()', () => {
    const err = normalizeIpcError({ code: 'CANCELLED', message: '已取消登录' })
    expect(isIpcError(err)).toBe(true)
    expect(err.code).toBe('CANCELLED')
    expect(err.message).toBe('已取消登录')
    expect(String(err)).toBe('已取消登录')
    expect(isCancelledError(err)).toBe(true)
    expect(isGameRunningError(err)).toBe(false)
  })

  it('recognizes GAME_RUNNING structured payload directly and after normalization', () => {
    const raw = { code: 'GAME_RUNNING', message: '游戏正在运行' }
    expect(isGameRunningError(raw)).toBe(true)
    const err = normalizeIpcError(raw)
    expect(isGameRunningError(err)).toBe(true)
    expect(formatIpcError(raw)).toBe('游戏正在运行')
  })

  it('wraps legacy string errors as INTERNAL without matching localized text', () => {
    const err = normalizeIpcError('普通错误消息')
    expect(err).toBeInstanceOf(IpcError)
    expect(err.code).toBe('INTERNAL')
    expect(String(err)).toBe('普通错误消息')
    expect(isCancelledError(err)).toBe(false)
    expect(isCancelledError('已取消')).toBe(false)
  })
})
