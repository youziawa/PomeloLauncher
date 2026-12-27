import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { renderHook, act } from '@testing-library/react'
import {
  GAME_RUNNING_EVENT,
  setGameRunningState,
  useDocumentHidden,
  useGameRunning,
} from './useDocumentHidden'

describe('useDocumentHidden & useGameRunning', () => {
  let originalHiddenDescriptor: PropertyDescriptor | undefined

  beforeEach(() => {
    originalHiddenDescriptor = Object.getOwnPropertyDescriptor(document, 'hidden')
    Object.defineProperty(document, 'hidden', {
      configurable: true,
      get: () => false,
    })
    setGameRunningState(false)
  })

  afterEach(() => {
    if (originalHiddenDescriptor) {
      Object.defineProperty(document, 'hidden', originalHiddenDescriptor)
    } else {
      delete (document as unknown as { hidden?: boolean }).hidden
    }
    setGameRunningState(false)
  })

  it('tracks document.visibilitychange and cleans up listener on unmount', () => {
    let hiddenValue = false
    Object.defineProperty(document, 'hidden', {
      configurable: true,
      get: () => hiddenValue,
    })

    const addSpy = vi.spyOn(document, 'addEventListener')
    const removeSpy = vi.spyOn(document, 'removeEventListener')

    const { result, unmount } = renderHook(() => useDocumentHidden())
    expect(result.current).toBe(false)

    act(() => {
      hiddenValue = true
      document.dispatchEvent(new Event('visibilitychange'))
    })
    expect(result.current).toBe(true)

    act(() => {
      hiddenValue = false
      document.dispatchEvent(new Event('visibilitychange'))
    })
    expect(result.current).toBe(false)

    const registeredCall = addSpy.mock.calls.find(([type]) => type === 'visibilitychange')
    expect(registeredCall).toBeDefined()

    unmount()
    const removedCall = removeSpy.mock.calls.find(
      ([type, fn]) => type === 'visibilitychange' && fn === registeredCall?.[1],
    )
    expect(removedCall).toBeDefined()

    addSpy.mockRestore()
    removeSpy.mockRestore()
  })

  it('tracks game running events and reads current state when mounted mid-game', () => {
    const first = renderHook(() => useGameRunning())
    expect(first.result.current).toBe(false)

    act(() => {
      setGameRunningState(true)
      window.dispatchEvent(new CustomEvent(GAME_RUNNING_EVENT, { detail: { running: true } }))
    })
    expect(first.result.current).toBe(true)

    // 游戏运行期间新挂载的组件应直接拿到初始 true
    const mountedDuringGame = renderHook(() => useGameRunning())
    expect(mountedDuringGame.result.current).toBe(true)

    act(() => {
      setGameRunningState(false)
      window.dispatchEvent(new CustomEvent(GAME_RUNNING_EVENT, { detail: { running: false } }))
    })
    expect(first.result.current).toBe(false)
    expect(mountedDuringGame.result.current).toBe(false)

    first.unmount()
    mountedDuringGame.unmount()
  })

  it('hydrates module state from window event even when mounted later', () => {
    act(() => {
      window.dispatchEvent(new CustomEvent(GAME_RUNNING_EVENT, { detail: { running: true } }))
    })
    const lateMount = renderHook(() => useGameRunning())
    expect(lateMount.result.current).toBe(true)
    lateMount.unmount()
  })
})
