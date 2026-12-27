/* 游戏启动、实时日志流、进程状态与崩溃诊断 */
import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react'
import {
  listInstances as listDesktopInstances,
  launchInstance as launchDesktopInstance,
  stopGame as stopDesktopGame,
  cancelLaunch as cancelDesktopLaunch,
  repairInstance as repairDesktopInstance,
  readLog as readDesktopLog,
  diagnoseCrash,
  exportHelpPack,
  setModEnabled,
  preflightCheckInstance,
  isCancelledError,
  isMsaRequiredError,
  onLaunchProgress, onGameExit, onGameLog, onQuickLaunch,
} from '../api/desktop'
import { t as translate } from '../i18n'
import { GAME_RUNNING_EVENT, setGameRunningState } from '../utils/useDocumentHidden'
import { mapDesktopInstance } from './mappers'
import { useUi } from './UiContext'
import { useSettings } from './SettingsContext'
import { useInstances } from './InstancesContext'
import { useAccounts } from './AccountsContext'

export interface LaunchProgressState {
  active: boolean
  instanceId: string
  instanceName: string
  step: number
  total: number
  percent: number
  phase: string
  message: string
  error?: string
}

export interface CrashReport {
  instanceId: string
  code: number
  log: string
  ruleId: string
  severity: string
  title: string
  cause: string
  suggestion: string
  culpritMod?: string
}

export interface LaunchContextValue {
  startLaunch: (id?: string, serverOverride?: string, skipPreflight?: boolean) => void
  stopLaunch: () => void
  cancelCurrentLaunch: () => void
  dismissLaunchError: () => void
  repairAndRelaunch: (id: string) => void
  launchProgress: LaunchProgressState | null
  exportHelp: (targetId?: string) => void
  disableCulpritAndRelaunch: () => void
  crashReport: CrashReport | null
  liveLogs: Record<string, string[]>
  dLaunch: { instanceId: string | null; pid: number | null; startedAt: number }
}

const LaunchCtx = createContext<LaunchContextValue>(null as unknown as LaunchContextValue)

export function LaunchProvider({ children }: { children: React.ReactNode }) {
  const { toast, setPage, setDetailId, openModal, closeModal } = useUi()
  const { settings } = useSettings()
  const { instances, setInstances, instancesRef, currentId, setCurrentId, reloadInstances } = useInstances()
  const { accounts, hasVerifiedMsa, currentAccId, setCurrentAccIdState } = useAccounts()

  const [liveLogs, setLiveLogs] = useState<Record<string, string[]>>({})
  const [dLaunch, setDLaunch] = useState<{ instanceId: string | null; pid: number | null; startedAt: number }>({
    instanceId: null, pid: null, startedAt: 0,
  })
  const dLaunchRef = useRef(dLaunch)
  dLaunchRef.current = dLaunch
  const [launchProgress, setLaunchProgress] = useState<LaunchProgressState | null>(null)
  const launchDoneTimerRef = useRef<number | null>(null)
  const launchProgressRef = useRef<LaunchProgressState | null>(null)
  launchProgressRef.current = launchProgress
  const [crashReport, setCrashReport] = useState<CrashReport | null>(null)
  const preflightingRef = useRef(false)
  const [, setClockTick] = useState(0)

  /* 同步游戏运行态至模块状态与跨 Context 事件，供 Skin3D 与壁纸轮换自动降载 */
  const isGameRunning = !!dLaunch.instanceId
  useEffect(() => {
    setGameRunningState(isGameRunning)
    window.dispatchEvent(
      new CustomEvent<{ running: boolean }>(GAME_RUNNING_EVENT, {
        detail: { running: isGameRunning },
      }),
    )
  }, [isGameRunning])

  /* 游戏运行态秒表刷新 */
  useEffect(() => {
    if (!dLaunch.instanceId) return
    const timer = setInterval(() => setClockTick(n => n + 1), 1000)
    return () => clearInterval(timer)
  }, [dLaunch.instanceId])

  /* 实时日志流事件 */
  useEffect(() => {
    let un: (() => void) | undefined
    onGameLog(({ id, line }) => {
      setLiveLogs(prev => {
        const cur = prev[id] ?? []
        const next = cur.length >= 600 ? [...cur.slice(-500), line] : [...cur, line]
        return { ...prev, [id]: next }
      })
    }).then(u => { un = u }).catch(() => {})
    return () => { un?.() }
  }, [])

  /* 启动多阶段进度事件 */
  useEffect(() => {
    let un: (() => void) | undefined
    let disposed = false
    onLaunchProgress(p => {
      if (disposed) return
      setLaunchProgress(prev => {
        // 游戏已进入运行态且启动面板已收起时，忽略 JVM 延迟输出补发的 launch-progress，避免重新盖回「启动中」
        if (!prev && dLaunchRef.current.instanceId === p.instance_id) return null
        if (prev && prev.instanceId !== p.instance_id && prev.active) return prev
        const instName = prev?.instanceId === p.instance_id
          ? prev.instanceName
          : (instancesRef.current.find(i => i.id === p.instance_id)?.name ?? p.instance_id)
        return {
          active: true,
          instanceId: p.instance_id,
          instanceName: instName,
          step: p.step,
          total: p.total,
          percent: Math.max(prev?.active ? prev.percent : 0, p.percent),
          phase: p.phase,
          message: p.message,
        }
      })
    }).then(u => {
      if (disposed) u()
      else un = u
    }).catch(() => {})
    return () => {
      disposed = true
      un?.()
    }
  }, [instancesRef])

  /* 游戏退出事件：更新时间统计 + 非零退出码走 Rust TOML 崩溃规则诊断 */
  useEffect(() => {
    let un: (() => void) | undefined
    onGameExit(ev => {
      const instId = ev?.instance_id || dLaunchRef.current.instanceId || ''
      setDLaunch({ instanceId: null, pid: null, startedAt: 0 })
      if (launchDoneTimerRef.current !== null) {
        window.clearTimeout(launchDoneTimerRef.current)
        launchDoneTimerRef.current = null
      }
      setLaunchProgress(prev => (prev?.active ? null : prev))
      void listDesktopInstances().then(list => setInstances(list.map(mapDesktopInstance))).catch(() => {})
      const n = typeof ev?.code === 'number' ? ev.code : -1
      if (n !== 0 && instId) {
        readDesktopLog(instId, 300)
          .then(async log => {
            const diag = ev.diagnosis ?? await diagnoseCrash(instId).catch(() => null)
            setCrashReport({
              instanceId: instId,
              code: n,
              log,
              ruleId: diag?.rule_id ?? 'unknown',
              severity: diag?.severity ?? 'major',
              title: diag?.title ?? translate('crash.title'),
              cause: diag?.cause ?? translate('crash.exitCode', { code: n }),
              suggestion: diag?.suggestion ?? translate('crash.fallbackSuggestion'),
              culpritMod: diag?.culprit_mod,
            })
            openModal({ type: 'crash' })
          })
          .catch(() => {
            setCrashReport({
              instanceId: instId,
              code: n,
              log: '',
              ruleId: 'unknown',
              severity: 'major',
              title: translate('crash.title'),
              cause: translate('crash.exitCode', { code: n }),
              suggestion: translate('crash.fallbackSuggestion'),
            })
            openModal({ type: 'crash' })
          })
      } else {
        toast(translate('toast.gameExited'), 'info')
      }
    }).then(u => { un = u }).catch(() => {})
    return () => { un?.() }
  }, [openModal, setInstances, toast])

  const startLaunch = useCallback((id?: string, serverOverride?: string, skipPreflight = false) => {
    if (launchProgressRef.current?.active || preflightingRef.current) {
      setPage('home')
      setDetailId(null)
      return
    }
    const inst = instances.find(i => i.id === (id ?? currentId))
    if (!inst) { toast(translate('toast.noInstSelected'), 'warning'); return }
    if (!inst.installed) {
      setCurrentId(inst.id)
      setPage('home')
      setDetailId(null)
      toast(translate('toast.installFirst'), 'warning')
      return
    }
    if (!hasVerifiedMsa) {
      toast(translate('eula.msaRequiredToast'), 'warning')
      openModal({ type: 'add-account' })
      return
    }
    const targetAccId = (id && id !== currentId && inst.lastAccountId && accounts.some(a => a.id === inst.lastAccountId))
      ? inst.lastAccountId
      : currentAccId
    const acc = accounts.find(a => a.id === targetAccId) ?? accounts[0]
    if (!acc) {
      toast(translate('toast.addAccountFirst'), 'warning')
      openModal({ type: 'add-account' })
      return
    }

    const proceed = () => {
      if (launchProgressRef.current?.active) return
      if (launchDoneTimerRef.current !== null) {
        window.clearTimeout(launchDoneTimerRef.current)
        launchDoneTimerRef.current = null
      }
      setCurrentId(inst.id)
      setCurrentAccIdState(acc.id)
      setInstances(list => list.map(i => (i.id === inst.id ? { ...i, lastAccountId: acc.id } : i)))
      setPage('home')
      setDetailId(null)
      setLiveLogs(prev => ({ ...prev, [inst.id]: [] }))
      setLaunchProgress({
        active: true,
        instanceId: inst.id,
        instanceName: inst.name,
        step: 1,
        total: 6,
        percent: 8,
        phase: 'preflight',
        message: translate('launch.initMsg'),
      })
      launchDesktopInstance(inst.id, acc.id, inst.memoryMB, settings.preflight, serverOverride, settings.visibility)
        .then(pid => {
          const runningState = { instanceId: inst.id, pid, startedAt: Date.now() }
          dLaunchRef.current = runningState
          setDLaunch(runningState)
          setLaunchProgress(prev => prev ? {
            ...prev,
            active: true,
            step: 6,
            total: 6,
            percent: 100,
            phase: 'ready',
            message: translate('launch.waitingWindow'),
          } : null)
          launchDoneTimerRef.current = window.setTimeout(() => {
            setLaunchProgress(prev => (prev?.active && prev.instanceId === inst.id ? null : prev))
            launchDoneTimerRef.current = null
          }, 1400)
          toast(serverOverride ? translate('toast.launchedDirect', { server: serverOverride }) : translate('toast.launched'), 'success')
        })
        .catch(e => {
          const msg = String(e)
          if (isCancelledError(e)) {
            setLaunchProgress(null)
            toast(translate('launch.cancelledToast'), 'info')
            return
          }
          if (isMsaRequiredError(e)) {
            setLaunchProgress(null)
            toast(translate('eula.msaRequiredToast'), 'warning')
            openModal({ type: 'add-account' })
            return
          }
          setLaunchProgress(prev => ({
            active: false,
            instanceId: inst.id,
            instanceName: inst.name,
            step: prev?.step ?? 1,
            total: 6,
            percent: prev?.percent ?? 10,
            phase: 'error',
            message: translate('launch.failedTitle'),
            error: msg,
          }))
          toast(translate('toast.launchFailed', { err: msg }), 'danger')
        })
    }

    if (settings.preflight && !skipPreflight) {
      preflightingRef.current = true
      setLaunchProgress({
        active: true,
        instanceId: inst.id,
        instanceName: inst.name,
        step: 1,
        total: 6,
        percent: 5,
        phase: 'preflight',
        message: translate('launch.initMsg'),
      })
      preflightCheckInstance(inst.id)
        .then(report => {
          preflightingRef.current = false
          if (!report.ok && (report.missing_deps.length > 0 || report.warnings.length > 0)) {
            setLaunchProgress(null)
            openModal({ type: 'preflight', inst, report, serverOverride })
          } else {
            setLaunchProgress(null)
            launchProgressRef.current = null
            proceed()
          }
        })
        .catch(() => {
          preflightingRef.current = false
          setLaunchProgress(null)
          launchProgressRef.current = null
          proceed()
        })
      return
    }
    proceed()
  }, [
    currentId, instances, accounts, currentAccId,
    setPage, setDetailId, setCurrentId, setCurrentAccIdState, setInstances, openModal,
    toast, settings.preflight, settings.visibility,
  ])

  const startLaunchRef = useRef<(id?: string) => void>(startLaunch)
  startLaunchRef.current = startLaunch

  /* 桌面快捷方式 --launch <id> 直达启动 */
  useEffect(() => {
    let un: (() => void) | undefined
    onQuickLaunch(id => {
      if (id) {
        setCurrentId(id)
        startLaunchRef.current(id)
      }
    }).then(u => { un = u }).catch(() => {})
    return () => { un?.() }
  }, [setCurrentId])

  const cancelCurrentLaunch = useCallback(() => {
    void cancelDesktopLaunch()
    if (launchDoneTimerRef.current !== null) {
      window.clearTimeout(launchDoneTimerRef.current)
      launchDoneTimerRef.current = null
    }
    setLaunchProgress(null)
    toast(translate('launch.cancelledToast'), 'info')
  }, [toast])

  const dismissLaunchError = useCallback(() => {
    setLaunchProgress(prev => (prev && !prev.active ? null : prev))
  }, [])

  const stopLaunch = useCallback(() => {
    stopDesktopGame()
      .then(() => {
        setDLaunch({ instanceId: null, pid: null, startedAt: 0 })
      })
      .catch(e => toast(translate('toast.stopFailed', { err: String(e) }), 'danger'))
  }, [toast])

  const repairAndRelaunch = useCallback((id: string) => {
    setLaunchProgress({
      active: true,
      instanceId: id,
      instanceName: instances.find(i => i.id === id)?.name ?? id,
      step: 4,
      total: 6,
      percent: 60,
      phase: 'files',
      message: translate('toast.repairing'),
    })
    void repairDesktopInstance(id)
      .then(() => reloadInstances())
      .then(() => {
        launchProgressRef.current = null
        setLaunchProgress(null)
        startLaunchRef.current(id)
      })
      .catch(e => {
        setLaunchProgress({
          active: false,
          instanceId: id,
          instanceName: instances.find(i => i.id === id)?.name ?? id,
          step: 4,
          total: 6,
          percent: 60,
          phase: 'error',
          message: translate('launch.failedTitle'),
          error: String(e),
        })
      })
  }, [instances, reloadInstances])

  const disableCulpritAndRelaunch = useCallback(() => {
    if (!crashReport?.culpritMod) return
    const modName = crashReport.culpritMod
    const instId = crashReport.instanceId
    setModEnabled(instId, modName, false)
      .then(() => {
        closeModal()
        toast(translate('toast.culpritDisabled', { mod: modName }), 'success')
        startLaunch(instId)
      })
      .catch(e => toast(translate('toast.disableModFail', { err: String(e) }), 'danger'))
  }, [crashReport, closeModal, startLaunch, toast])

  const exportHelp = useCallback((targetId?: string) => {
    const id = targetId || crashReport?.instanceId || dLaunchRef.current.instanceId || currentId
    exportHelpPack(id)
      .then(path => toast(translate('toast.helpExported', { path }), 'success'))
      .catch(e => {
        if (!isCancelledError(e)) toast(String(e), 'danger')
      })
  }, [toast, currentId, crashReport])

  const value = useMemo<LaunchContextValue>(() => ({
    startLaunch, stopLaunch, cancelCurrentLaunch, dismissLaunchError, repairAndRelaunch,
    launchProgress, exportHelp, disableCulpritAndRelaunch, crashReport, liveLogs, dLaunch,
  }), [
    startLaunch, stopLaunch, cancelCurrentLaunch, dismissLaunchError, repairAndRelaunch,
    launchProgress, exportHelp, disableCulpritAndRelaunch, crashReport, liveLogs, dLaunch,
  ])

  return <LaunchCtx.Provider value={value}>{children}</LaunchCtx.Provider>
}

export const useLaunch = () => useContext(LaunchCtx)
