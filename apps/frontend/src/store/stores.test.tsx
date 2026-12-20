import React from 'react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { render, act, waitFor } from '@testing-library/react'
import { AppProvider, useApp, useUi, useDownloads, useLaunch } from './AppStore'
import { defaultSettings, toAppConfig } from './mappers'

const listeners = new Map<string, (ev: { payload: unknown }) => void>()
const invokeMock = vi.fn()

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (eventName: string, cb: (ev: { payload: unknown }) => void) => {
    listeners.set(eventName, cb)
    return () => { listeners.delete(eventName) }
  }),
}))

describe('AppProvider domain stores integration', () => {
  beforeEach(() => {
    listeners.clear()
    invokeMock.mockReset()
    ;(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: (...args: unknown[]) => invokeMock(...args),
    }
    // jsdom matchMedia polyfill
    Object.defineProperty(window, 'matchMedia', {
      writable: true,
      value: vi.fn().mockImplementation(() => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      })),
    })

    invokeMock.mockImplementation(async (cmd: string) => {
      switch (cmd) {
        case 'load_config':
          return toAppConfig({ ...defaultSettings, autoCheckUpdate: false, autoUpdateCrashRules: false })
        case 'get_system_memory':
          return { total_mb: 16384, available_mb: 8192 }
        case 'get_system_info':
          return { os: 'windows', arch: 'x86_64', data_dir: 'D:\\PMCL', app_version: '0.2.0' }
        case 'list_instances':
          return [
            {
              id: '1.21.4',
              name: '1.21.4',
              mc_version: '1.21.4',
              loader: 'vanilla',
              memory_mb: 4096,
              auto_memory: true,
              uses_global: true,
              isolation: 'full',
              installed: true,
            },
          ]
        case 'list_accounts':
          return [{ uuid: 'acc-1', name: 'Steve', kind: 'microsoft', skin: 'steve' }]
        case 'launch_instance':
          return 4242
        case 'set_net_config':
        case 'save_config':
        case 'cancel_launch':
          return null
        default:
          return null
      }
    })
  })

  it('hydrates initial instances, accounts, and supports fine-grained hooks', async () => {
    let snapshot: ReturnType<typeof useApp> | null = null
    let uiSnap: ReturnType<typeof useUi> | null = null
    let dlSnap: ReturnType<typeof useDownloads> | null = null
    let launchSnap: ReturnType<typeof useLaunch> | null = null

    function Probe() {
      snapshot = useApp()
      uiSnap = useUi()
      dlSnap = useDownloads()
      launchSnap = useLaunch()
      return null
    }

    render(
      <AppProvider>
        <Probe />
      </AppProvider>,
    )

    await waitFor(() => {
      expect(snapshot?.instances.length).toBe(1)
      expect(snapshot?.accounts.length).toBe(1)
    })

    expect(snapshot!.currentId).toBe('1.21.4')
    expect(snapshot!.currentAccId).toBe('acc-1')
    expect(dlSnap!.downloads).toEqual([])

    act(() => {
      uiSnap!.go('settings')
    })
    expect(uiSnap!.page).toBe('settings')

    act(() => {
      uiSnap!.openDetail('1.21.4', 'settings')
    })
    expect(uiSnap!.page).toBe('instances')
    expect(uiSnap!.detailId).toBe('1.21.4')
    expect(uiSnap!.detailTabRequest).toBe('settings')

    act(() => {
      uiSnap!.clearDetailTabRequest()
    })
    expect(uiSnap!.detailTabRequest).toBeNull()

    // 模拟实时游戏日志事件进入 LaunchContext
    act(() => {
      listeners.get('game-log')?.({ payload: { id: '1.21.4', line: '[main/INFO] Started' } })
    })
    expect(launchSnap!.liveLogs['1.21.4']).toEqual(['[main/INFO] Started'])

    // 模拟游戏启动后已切入运行态，迟到的 launch-progress 不应重新盖回「启动中」
    vi.useFakeTimers()
    try {
      act(() => {
        launchSnap!.startLaunch('1.21.4', undefined, true)
      })
      await act(async () => {
        await Promise.resolve()
        await Promise.resolve()
      })
      expect(launchSnap!.dLaunch.instanceId).toBe('1.21.4')
      act(() => {
        vi.advanceTimersByTime(1500)
      })
      expect(launchSnap!.launchProgress).toBeNull()

      act(() => {
        listeners.get('launch-progress')?.({
          payload: {
            instance_id: '1.21.4',
            step: 6,
            total: 6,
            percent: 100,
            phase: 'ready',
            message: 'JVM 已响应，正在打开游戏窗口…',
          },
        })
      })
      expect(launchSnap!.launchProgress).toBeNull()
    } finally {
      vi.useRealTimers()
    }
  })
})
