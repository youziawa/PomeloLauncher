/* 页面隐藏与游戏运行状态 Hook：用于后台及游戏运行期间自动暂停高耗渲染与轮换 */
import { useEffect, useState } from 'react'

export const GAME_RUNNING_EVENT = 'pomelo:game-running'

let currentGameRunning = false
let gameRunningListenerRegistered = false

function ensureGameRunningListener() {
  if (gameRunningListenerRegistered || typeof window === 'undefined') return
  gameRunningListenerRegistered = true
  window.addEventListener(GAME_RUNNING_EVENT, (ev: Event) => {
    const detail = (ev as CustomEvent<{ running?: boolean }>).detail
    currentGameRunning = Boolean(detail?.running)
  })
}

ensureGameRunningListener()

export function setGameRunningState(running: boolean): void {
  currentGameRunning = running
}

export function useDocumentHidden(): boolean {
  const [hidden, setHidden] = useState(() =>
    typeof document !== 'undefined' ? document.hidden : false,
  )

  useEffect(() => {
    if (typeof document === 'undefined') return
    const onVisibilityChange = () => {
      setHidden(document.hidden)
    }
    setHidden(document.hidden)
    document.addEventListener('visibilitychange', onVisibilityChange)
    return () => {
      document.removeEventListener('visibilitychange', onVisibilityChange)
    }
  }, [])

  return hidden
}

export function useGameRunning(): boolean {
  ensureGameRunningListener()
  const [running, setRunning] = useState(() => currentGameRunning)

  useEffect(() => {
    if (typeof window === 'undefined') return
    setRunning(currentGameRunning)
    const onGameRunning = (ev: Event) => {
      const detail = (ev as CustomEvent<{ running?: boolean }>).detail
      const next = Boolean(detail?.running)
      currentGameRunning = next
      setRunning(next)
    }
    window.addEventListener(GAME_RUNNING_EVENT, onGameRunning)
    return () => {
      window.removeEventListener(GAME_RUNNING_EVENT, onGameRunning)
    }
  }, [])

  return running
}
