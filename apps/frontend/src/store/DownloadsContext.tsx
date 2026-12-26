/* 下载队列、进度事件订阅、游戏/资源/整合包/Zulu/更新任务编排 */
import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react'
import type { DownloadTask, LoaderType, ResourceItem } from '../types'
import {
  listInstances as listDesktopInstances,
  installInstance as installDesktopInstance,
  installMod as installDesktopMod,
  installCurseFile, installCurseDep, importMrpack, importDroppedModpack, importModpackPath,
  installOnlineModpack as installDesktopOnlineModpack,
  createInstance as createDesktopInstance,
  changeInstanceLoader,
  repairInstance as repairDesktopInstance,
  setModEnabled,
  onInstallProgress,
  pauseDownloadTask, resumeDownloadTask, cancelDownloadTask,
  installZuluJava as installDesktopZuluJava, ZuluPackageInfo,
  downloadAndApplyUpdate, AppUpdateInfo,
  updateModpack as updateDesktopModpack, ModpackUpdateInfo,
  isCancelledError,
} from '../api/desktop'
import { t as translate } from '../i18n'
import { mapDesktopInstance } from './mappers'
import { useUi } from './UiContext'
import { useSettings } from './SettingsContext'
import { useInstances } from './InstancesContext'

export interface DownloadsContextValue {
  downloads: DownloadTask[]
  clearDone: () => void
  pauseDownload: (id: string) => void
  resumeDownload: (id: string) => void
  cancelDownload: (id: string) => void
  retryDownload: (id: string) => void
  removeDownload: (id: string) => void
  applyingUpdate: boolean
  applyAppUpdate: (info: AppUpdateInfo) => Promise<void>
  installResource: (res: ResourceItem, withDeps: boolean, targetId?: string, versionId?: string) => void
  installOnlineModpack: (res: ResourceItem, instanceName: string, versionId?: string) => void
  createInstance: (name: string, ver: string, loader: LoaderType, loaderVersion?: string, withApi?: boolean) => void
  importPack: () => void
  importDroppedPack: (file: File, preloadedBuffer?: Promise<ArrayBuffer>) => void
  importDroppedPackPath: (filePath: string) => void
  installGame: (id: string) => void
  changeLoader: (id: string, loader: LoaderType, loaderVersion?: string, withApi?: boolean) => Promise<void>
  runRepair: (id: string) => Promise<void>
  updateInstanceModpack: (id: string, info: ModpackUpdateInfo) => void
  installZulu: (pkg: ZuluPackageInfo, onDone?: () => void) => void
}

const DownloadsCtx = createContext<DownloadsContextValue>(null as unknown as DownloadsContextValue)

export function DownloadsProvider({ children }: { children: React.ReactNode }) {
  const { toast, setPage, closeModal } = useUi()
  const { settings } = useSettings()
  const { instances, setInstances, currentId, setCurrentId, reloadInstances } = useInstances()

  const [downloads, setDownloads] = useState<DownloadTask[]>([])
  const [applyingUpdate, setApplyingUpdate] = useState(false)
  const taskStatusRef = useRef<Record<string, DownloadTask['status']>>({})
  const retryMapRef = useRef<Map<string, () => void>>(new Map())

  useEffect(() => {
    const map: Record<string, DownloadTask['status']> = {}
    for (const d of downloads) map[d.id] = d.status
    taskStatusRef.current = map
  }, [downloads])

  const attachTaskProgress = useCallback((taskId: string, formatName: (msg: string) => string) => {
    const sample = { t: performance.now(), bytes: 0, speed: 0 }
    return onInstallProgress(p => {
      if (p.task_id && p.task_id !== taskId) return
      const curStatus = taskStatusRef.current[taskId]
      if (curStatus === 'paused' || curStatus === 'cancelled') return
      const now = performance.now()
      const dt = (now - sample.t) / 1000
      const got = p.bytes ?? 0
      if (p.phase === 'resolve') {
        sample.speed = 0
        sample.t = now
        sample.bytes = got
      } else if (got < sample.bytes) {
        sample.bytes = got
        sample.t = now
        sample.speed = 0
      } else if (dt >= 0.4) {
        sample.speed = (got - sample.bytes) / dt / (1024 * 1024)
        sample.t = now
        sample.bytes = got
      }
      setDownloads(ts => ts.map(item => item.id === taskId && item.status === 'downloading' ? {
        ...item,
        progress: p.total ? Math.min(99, (p.current / p.total) * 100) : item.progress,
        speedMBs: sample.speed,
        receivedMB: got / (1024 * 1024),
        name: formatName(p.message),
      } : item))
    })
  }, [])

  const isCancelErr = useCallback((e: unknown, taskId: string) =>
    taskStatusRef.current[taskId] === 'cancelled' || isCancelledError(e), [])

  const clearDone = useCallback(() => {
    setDownloads(ds => ds.filter(d => d.status !== 'done' && d.status !== 'cancelled'))
  }, [])

  const pauseDownload = useCallback((id: string) => {
    taskStatusRef.current[id] = 'paused'
    setDownloads(ts => ts.map(t => t.id === id && t.status === 'downloading' ? { ...t, status: 'paused', speedMBs: 0 } : t))
    void pauseDownloadTask(id)
    toast(translate('dl.pausedToast'), 'info')
  }, [toast])

  const resumeDownload = useCallback((id: string) => {
    taskStatusRef.current[id] = 'downloading'
    setDownloads(ts => ts.map(t => t.id === id && t.status === 'paused' ? { ...t, status: 'downloading' } : t))
    void resumeDownloadTask(id)
    toast(translate('dl.resumedToast'), 'info')
  }, [toast])

  const cancelDownload = useCallback((id: string) => {
    taskStatusRef.current[id] = 'cancelled'
    setDownloads(ts => ts.map(t => t.id === id ? { ...t, status: 'cancelled', speedMBs: 0, error: translate('dl.cancelledMsg') } : t))
    void cancelDownloadTask(id)
    toast(translate('dl.cancellingToast'), 'info')
  }, [toast])

  const retryDownload = useCallback((id: string) => {
    const fn = retryMapRef.current.get(id)
    if (fn) fn()
  }, [])

  const removeDownload = useCallback((id: string) => {
    retryMapRef.current.delete(id)
    setDownloads(ts => ts.filter(t => t.id !== id))
  }, [])

  const installResource = useCallback((res: ResourceItem, withDeps: boolean, targetId?: string, versionId?: string) => {
    const target = instances.find(i => i.id === (targetId ?? currentId))
    closeModal()
    if (!target) { toast(translate('toast.noTargetInst'), 'warning'); return }
    if (res.category === 'modpack' || (res.source === 'curseforge' && res.category === 'world')) {
      toast(res.category === 'modpack' ? translate('toast.packUseImport') : translate('toast.worldUnsupported'), 'warning')
      return
    }
    const taskId = `real-mod-${res.id}-${target.id}-${Date.now()}`
    const fromCurse = res.source === 'curseforge'
    const startJob = () => {
      taskStatusRef.current[taskId] = 'downloading'
      setDownloads(ts => [
        {
          id: taskId,
          name: `${res.zhName}（${res.name}）→ ${target.name}`,
          kind: res.category === 'mod' ? 'mod' : 'pack',
          sizeMB: 0, progress: 5, speedMBs: 0, status: 'downloading',
          source: fromCurse ? 'CurseForge' : 'Modrinth',
          instanceName: target.name,
          canControl: true, canRetry: true,
        },
        ...ts.filter(t => t.id !== taskId),
      ])
      ;(async () => {
        let off: (() => void) | undefined
        try {
          off = await attachTaskProgress(taskId, msg => `${msg} → ${target.name}`)
          if (withDeps && res.deps) {
            for (const dep of res.deps) {
              if (dep.installed) continue
              if (dep.disabledFile) {
                await setModEnabled(target.id, dep.disabledFile, true)
                continue
              }
              if (dep.curseId) {
                await installCurseDep(target.id, dep.curseId, dep.id, dep.name, settings.curseforgeKey, taskId)
              } else {
                await installDesktopMod(target.id, dep.id, 'mod', undefined, taskId, true)
              }
            }
          }
          const fname = fromCurse
            ? await installCurseFile(target.id, res.curseId ?? 0, Number(versionId), res.category, settings.curseforgeKey, taskId)
            : res.slug
              ? await installDesktopMod(target.id, res.slug, res.category, versionId, taskId)
              : await Promise.reject(new Error('No download source'))
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, speedMBs: 0, status: 'done', name: `${fname} → ${target.name}` } : t))
          toast(translate('toast.modInstalled', { inst: target.name, file: fname }), 'success')
        } catch (e) {
          if (isCancelErr(e, taskId)) {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
          } else {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
            toast(translate('toast.installFailed', { err: String(e) }), 'danger')
          }
        } finally {
          off?.()
        }
      })()
    }
    retryMapRef.current.set(taskId, startJob)
    startJob()
  }, [instances, currentId, settings.curseforgeKey, closeModal, toast, attachTaskProgress, isCancelErr])

  const installOnlineModpack = useCallback((res: ResourceItem, instanceName: string, versionId?: string) => {
    const cleanName = instanceName.trim() || (res.zhName || res.name)
    const fromCurse = res.source === 'curseforge'
    const taskId = `real-pack-online-${res.id}-${Date.now()}`
    closeModal()
    setPage('downloads')
    toast(translate('toast.installingOnlinePack', { name: cleanName }), 'info')

    const runPack = () => {
      taskStatusRef.current[taskId] = 'downloading'
      setDownloads(ts => [
        {
          id: taskId,
          name: `${cleanName}（${res.name}）`,
          kind: 'pack',
          sizeMB: 0, progress: 2, speedMBs: 0, status: 'downloading',
          source: fromCurse ? 'CurseForge' : 'Modrinth',
          instanceName: cleanName,
          canControl: true, canRetry: true,
        },
        ...ts.filter(t => t.id !== taskId),
      ])
      ;(async () => {
        let off: (() => void) | undefined
        try {
          off = await attachTaskProgress(taskId, msg => `${cleanName}（${msg}）`)
          const result = await installDesktopOnlineModpack({
            source: fromCurse ? 'curseforge' : 'modrinth',
            instanceName: cleanName,
            slug: res.slug,
            versionId: fromCurse ? undefined : versionId,
            curseModId: res.curseId,
            curseFileId: fromCurse && versionId ? Number(versionId) : undefined,
            iconUrl: res.iconUrl,
            apiKey: settings.curseforgeKey,
            taskId,
          })
          const list = await listDesktopInstances()
          const mapped = list.map(mapDesktopInstance)
          setInstances(mapped)
          if (result.instance_id) setCurrentId(result.instance_id)
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, speedMBs: 0, status: 'done', name: result.summary } : t))
          toast(translate('toast.installedOnlinePack', { res: result.summary }), 'success')
        } catch (e) {
          if (isCancelErr(e, taskId)) {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
            toast(translate('toast.importCancelled'), 'info')
          } else {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
            toast(translate('toast.installFailed', { err: String(e) }), 'danger')
          }
        } finally {
          off?.()
        }
      })()
    }
    retryMapRef.current.set(taskId, runPack)
    runPack()
  }, [settings.curseforgeKey, closeModal, setPage, setInstances, setCurrentId, toast, attachTaskProgress, isCancelErr])

  const createInstance = useCallback((name: string, ver: string, loader: LoaderType, loaderVersion?: string, withApi?: boolean) => {
    const backendLoader = loader.toLowerCase()
    const verNote = loaderVersion ? ` ${loaderVersion}` : ''
    const displayLabel = loader === 'Vanilla' ? `${name}（${ver}）` : `${name}（${loader}${verNote}）`
    const taskId = `real-create-${Date.now()}`

    closeModal()
    const runCreate = () => {
      taskStatusRef.current[taskId] = 'downloading'
      setPage('downloads')
      toast(
        loader === 'Vanilla'
          ? translate('toast.creatingVanilla', { name })
          : translate('toast.creatingModded', { name, loader, ver: verNote }),
        'info',
      )
      setDownloads(ts => [
        {
          id: taskId,
          name: translate('store.preparingCreate', { name, loader, ver: verNote }),
          kind: 'game',
          sizeMB: 0, progress: 2, speedMBs: 0, status: 'downloading',
          source: settings.source === 'official' ? 'Mojang' : 'BMCLAPI',
          instanceName: name,
          canControl: true, canRetry: true,
        },
        ...ts.filter(t => t.id !== taskId),
      ])

      ;(async () => {
        let off: (() => void) | undefined
        try {
          off = await attachTaskProgress(taskId, msg => `${name}（${msg}）`)
          const created = await createDesktopInstance(name, ver, backendLoader, loaderVersion, settings.isolation, withApi, taskId)
          const list = await listDesktopInstances()
          const mapped = list.map(mapDesktopInstance)
          setInstances(mapped)
          setCurrentId(created.id)
          setDownloads(ts => ts.map(t => t.id === taskId ? {
            ...t, progress: 100, status: 'done', speedMBs: 0, name: displayLabel,
          } : t))
          const apiNote = withApi && (loader === 'Fabric' || loader === 'Quilt') ? (loader === 'Quilt' ? ' + QSL' : ' + Fabric API') : ''
          toast(
            loader === 'Vanilla'
              ? translate('toast.createdVanilla', { name })
              : translate('toast.createdModded', { name, loader, ver: verNote, api: apiNote }),
            'success',
          )
        } catch (e) {
          if (isCancelErr(e, taskId)) {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0, name: displayLabel } : t))
            toast(translate('toast.createCancelled', { name }), 'info')
          } else {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e), name: displayLabel } : t))
            toast(translate('toast.createFailed', { err: String(e) }), 'danger')
          }
        } finally {
          off?.()
        }
      })()
    }
    retryMapRef.current.set(taskId, runCreate)
    runCreate()
  }, [settings.isolation, settings.source, closeModal, setPage, setInstances, setCurrentId, toast, attachTaskProgress, isCancelErr])

  const importPack = useCallback(() => {
    toast(translate('toast.importPickHint'), 'info')
    const taskId = `real-pack-${Date.now()}`
    let off: (() => void) | undefined
    let switchedToDownloads = false
    ;(async () => {
      try {
        off = await attachTaskProgress(taskId, msg => {
          if (!switchedToDownloads) {
            switchedToDownloads = true
            setPage('downloads')
          }
          return msg
        })
        taskStatusRef.current[taskId] = 'downloading'
        setDownloads(ts => [
          {
            id: taskId,
            name: translate('store.importingPack'),
            kind: 'pack',
            sizeMB: 0, progress: 2, speedMBs: 0, status: 'downloading',
            source: 'Local',
            canControl: true, canRetry: false,
          },
          ...ts,
        ])
        const res = await importMrpack(taskId)
        const list = await listDesktopInstances()
        setInstances(list.map(mapDesktopInstance))
        setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, speedMBs: 0, status: 'done', name: res } : t))
        toast(translate('toast.importedPack', { res }), 'success')
      } catch (e) {
        if (isCancelErr(e, taskId)) {
          setDownloads(ts => ts.filter(t => t.id !== taskId || taskStatusRef.current[taskId] === 'cancelled'))
          if (taskStatusRef.current[taskId] === 'cancelled') {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
            toast(translate('toast.importCancelled'), 'info')
          }
        } else {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
          toast(String(e), 'danger')
        }
      } finally {
        off?.()
      }
    })()
  }, [setInstances, setPage, toast, attachTaskProgress, isCancelErr])

  const importDroppedPackPath = useCallback((filePath: string) => {
    const fileName = filePath.split(/[\\/]/).pop() || filePath
    const baseName = fileName.replace(/\.(mrpack|zip)$/i, '') || fileName
    const isMrpack = fileName.toLowerCase().endsWith('.mrpack')
    const taskId = `real-pack-drop-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`
    setPage('downloads')
    toast(translate('shell.dropImportingPack', { name: fileName }), 'info')
    taskStatusRef.current[taskId] = 'downloading'
    setDownloads(ts => [
      {
        id: taskId,
        name: translate('store.importingDroppedPack', { name: baseName }),
        kind: 'pack',
        sizeMB: 0,
        progress: 2,
        speedMBs: 0,
        status: 'downloading',
        source: isMrpack ? 'Modrinth' : 'Local',
        instanceName: baseName,
        canControl: true,
        canRetry: false,
      },
      ...ts.filter(t => t.id !== taskId),
    ])
    ;(async () => {
      let off: (() => void) | undefined
      try {
        off = await attachTaskProgress(taskId, msg => `${baseName}（${msg}）`)
        const summary = await importModpackPath(filePath, taskId)
        const list = await listDesktopInstances()
        setInstances(list.map(mapDesktopInstance))
        setDownloads(ts => ts.map(t => t.id === taskId ? {
          ...t, progress: 100, speedMBs: 0, status: 'done', name: summary || baseName,
        } : t))
        toast(summary || translate('shell.dropPackSuccess', { name: fileName }), 'success')
      } catch (e) {
        if (isCancelErr(e, taskId)) {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
          toast(translate('toast.importCancelled'), 'info')
        } else {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
          toast(translate('shell.dropFailed', { name: fileName, err: String(e) }), 'danger')
        }
      } finally {
        off?.()
      }
    })()
  }, [setInstances, setPage, toast, attachTaskProgress, isCancelErr])

  const importDroppedPack = useCallback((file: File, preloadedBuffer?: Promise<ArrayBuffer>) => {
    const bufferPromise = preloadedBuffer ?? file.arrayBuffer()
    const baseName = file.name.replace(/\.(mrpack|zip)$/i, '') || file.name
    const isMrpack = file.name.toLowerCase().endsWith('.mrpack')
    const taskId = `real-pack-drop-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`
    setPage('downloads')
    toast(translate('shell.dropImportingPack', { name: file.name }), 'info')
    taskStatusRef.current[taskId] = 'downloading'
    setDownloads(ts => [
      {
        id: taskId,
        name: translate('store.importingDroppedPack', { name: baseName }),
        kind: 'pack',
        sizeMB: Number((file.size / (1024 * 1024)).toFixed(1)),
        progress: 2,
        speedMBs: 0,
        status: 'downloading',
        source: isMrpack ? 'Modrinth' : 'Local',
        instanceName: baseName,
        canControl: true,
        canRetry: false,
      },
      ...ts.filter(t => t.id !== taskId),
    ])
    ;(async () => {
      let off: (() => void) | undefined
      try {
        const [buf, unlisten] = await Promise.all([
          bufferPromise,
          attachTaskProgress(taskId, msg => `${baseName}（${msg}）`),
        ])
        off = unlisten
        const bytes = Array.from(new Uint8Array(buf))
        const summary = await importDroppedModpack(file.name, bytes, taskId)
        const list = await listDesktopInstances()
        setInstances(list.map(mapDesktopInstance))
        setDownloads(ts => ts.map(t => t.id === taskId ? {
          ...t, progress: 100, speedMBs: 0, status: 'done', name: summary || baseName,
        } : t))
        toast(summary || translate('shell.dropPackSuccess', { name: file.name }), 'success')
      } catch (e) {
        if (isCancelErr(e, taskId)) {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
          toast(translate('toast.importCancelled'), 'info')
        } else {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
          toast(translate('shell.dropFailed', { name: file.name, err: String(e) }), 'danger')
        }
      } finally {
        off?.()
      }
    })()
  }, [setInstances, setPage, toast, attachTaskProgress, isCancelErr])

  const installGame = useCallback((id: string) => {
    const inst = instances.find(i => i.id === id)
    if (!inst || inst.installed) return
    const taskId = `real-${id}`
    const run = () => {
      taskStatusRef.current[taskId] = 'downloading'
      setDownloads(ts => [
        {
          id: taskId,
          name: translate('store.preparingGame', { ver: inst.mcVersion }),
          kind: 'game',
          sizeMB: 0, progress: 1, speedMBs: 0, status: 'downloading',
          source: settings.source === 'official' ? 'Mojang' : 'BMCLAPI',
          instanceName: inst.name,
          canControl: true, canRetry: true,
        },
        ...ts.filter(t => t.id !== taskId),
      ])
      ;(async () => {
        let off: (() => void) | undefined
        try {
          off = await attachTaskProgress(taskId, msg => `${inst.mcVersion}（${msg}）`)
          await installDesktopInstance(id, settings.source !== 'official', taskId)
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, status: 'done', speedMBs: 0, name: inst.mcVersion } : t))
          setInstances(list => list.map(i => i.id === id ? { ...i, installed: true } : i))
          toast(translate('toast.gameInstalled'), 'success')
        } catch (e) {
          if (isCancelErr(e, taskId)) {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0, name: inst.mcVersion } : t))
            toast(translate('toast.installCancelled'), 'info')
          } else {
            setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e), name: inst.mcVersion } : t))
            toast(translate('toast.installFailed', { err: String(e) }), 'danger')
          }
        } finally {
          off?.()
        }
      })()
    }
    retryMapRef.current.set(taskId, run)
    run()
  }, [instances, settings.source, setInstances, toast, attachTaskProgress, isCancelErr])

  const changeLoader = useCallback(async (id: string, loader: LoaderType, loaderVersion?: string, withApi?: boolean) => {
    const inst = instances.find(i => i.id === id)
    const name = inst?.name ?? id
    const backendLoader = loader.toLowerCase()
    const isModded = loader !== 'Vanilla'
    const verNote = loaderVersion ? ` ${loaderVersion}` : ''
    const taskId = `real-loader-${id}-${Date.now()}`
    if (isModded) {
      taskStatusRef.current[taskId] = 'downloading'
      setDownloads(ts => [
        {
          id: taskId,
          name: translate('store.preparingLoader', { name, loader, ver: verNote }),
          kind: 'game',
          sizeMB: 0, progress: 2, speedMBs: 0, status: 'downloading',
          source: settings.source === 'official' ? 'Mojang' : 'BMCLAPI',
          instanceName: name,
          canControl: true, canRetry: false,
        },
        ...ts.filter(t => t.id !== taskId),
      ])
    }
    let off: (() => void) | undefined
    try {
      if (isModded) {
        off = await attachTaskProgress(taskId, msg => `${name}（${msg}）`)
      }
      const updated = await changeInstanceLoader(id, backendLoader, loaderVersion, withApi, isModded ? taskId : undefined)
      const mapped = mapDesktopInstance(updated)
      setInstances(list => list.map(i => i.id === id ? mapped : i))
      if (isModded) {
        setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, status: 'done', speedMBs: 0, name: `${name}（${loader}${verNote}）` } : t))
      }
      toast(loader === 'Vanilla' ? translate('toast.loaderSwitchedVanilla', { ver: inst?.mcVersion ?? '' }) : translate('toast.loaderInstalled', { name, loader, ver: verNote }), 'success')
    } catch (e) {
      if (isModded) {
        if (isCancelErr(e, taskId)) {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
          toast(translate('toast.loaderCancelled'), 'info')
        } else {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
          toast(translate('toast.loaderFailed', { err: String(e) }), 'danger')
        }
      } else {
        toast(translate('toast.loaderFailed', { err: String(e) }), 'danger')
      }
      throw e
    } finally {
      off?.()
    }
  }, [instances, settings.source, setInstances, toast, attachTaskProgress, isCancelErr])

  const runRepair = useCallback(async (id: string) => {
    const inst = instances.find(i => i.id === id)
    const name = inst?.name ?? id
    const taskId = `real-repair-${id}-${Date.now()}`
    taskStatusRef.current[taskId] = 'downloading'
    toast(translate('toast.repairing'), 'info')
    setDownloads(ts => [
      {
        id: taskId,
        name: translate('store.preparingRepair', { name }),
        kind: 'asset',
        sizeMB: 0, progress: 2, speedMBs: 0, status: 'downloading',
        source: settings.source === 'official' ? 'Mojang' : 'BMCLAPI',
        instanceName: name,
        canControl: true, canRetry: false,
      },
      ...ts,
    ])
    let off: (() => void) | undefined
    try {
      off = await attachTaskProgress(taskId, msg => `${name}（${msg}）`)
      await repairDesktopInstance(id, taskId)
      setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, status: 'done', speedMBs: 0, name: `${name} · ${translate('toast.repaired')}` } : t))
      await reloadInstances()
      toast(translate('toast.repaired'), 'success')
    } catch (e) {
      if (isCancelErr(e, taskId)) {
        setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
        toast(translate('toast.repairCancelled'), 'info')
      } else {
        setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
        toast(translate('toast.repairFailed', { err: String(e) }), 'danger')
      }
    } finally {
      off?.()
    }
  }, [instances, settings.source, reloadInstances, toast, attachTaskProgress, isCancelErr])

  const applyAppUpdate = useCallback(async (info: AppUpdateInfo) => {
    if (applyingUpdate) return
    if (!info.download_url) {
      toast(translate('upd.noAsset'), 'warning')
      return
    }
    setApplyingUpdate(true)
    const taskId = `app-update-${Date.now()}`
    taskStatusRef.current[taskId] = 'downloading'
    setPage('downloads')
    setDownloads(ts => [
      {
        id: taskId,
        name: `PomeloLauncher v${info.latest_version}`,
        kind: 'asset',
        sizeMB: info.asset_size ? info.asset_size / (1024 * 1024) : 0,
        progress: 2,
        speedMBs: 0,
        status: 'downloading',
        source: 'GitHub',
        canControl: true,
        canRetry: false,
      },
      ...ts,
    ])
    let off: (() => void) | undefined
    try {
      off = await attachTaskProgress(taskId, msg => `PomeloLauncher v${info.latest_version}（${msg}）`)
      await downloadAndApplyUpdate(info.download_url, info.sha256, taskId)
    } catch (e) {
      if (isCancelErr(e, taskId)) {
        setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
      } else {
        setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
        toast(translate('upd.applyFailed', { err: String(e) }), 'danger')
      }
    } finally {
      off?.()
      setApplyingUpdate(false)
    }
  }, [applyingUpdate, setPage, toast, attachTaskProgress, isCancelErr])

  const updateInstanceModpack = useCallback((id: string, info: ModpackUpdateInfo) => {
    if (downloads.some(d => d.id.startsWith(`mp-update-${id}-`) && (d.status === 'downloading' || d.status === 'paused'))) {
      setPage('downloads')
      return
    }
    const inst = instances.find(i => i.id === id)
    const name = inst?.name ?? id
    const taskId = `mp-update-${id}-${Date.now()}`
    taskStatusRef.current[taskId] = 'downloading'
    setPage('downloads')
    toast(translate('mp.updateToast', { name, ver: info.latest_version }), 'info')
    setDownloads(ts => [
      {
        id: taskId,
        name: `${name} → ${info.latest_version}`,
        kind: 'pack',
        sizeMB: 0,
        progress: 2,
        speedMBs: 0,
        status: 'downloading',
        source: info.source === 'curseforge' ? 'CurseForge' : 'Modrinth',
        instanceName: name,
        canControl: true,
        canRetry: false,
      },
      ...ts,
    ])
    ;(async () => {
      let off: (() => void) | undefined
      try {
        off = await attachTaskProgress(taskId, msg => `${name}（${msg}）`)
        const res = await updateDesktopModpack(id, info.latest_version_id, info.latest_curse_file_id, taskId)
        await reloadInstances()
        setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, progress: 100, status: 'done', speedMBs: 0, name: res.summary } : t))
        toast(translate('mp.updateDone', { res: res.summary }), 'success')
      } catch (e) {
        if (isCancelErr(e, taskId)) {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0 } : t))
          toast(translate('toast.importCancelled'), 'info')
        } else {
          setDownloads(ts => ts.map(t => t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e) } : t))
          toast(translate('mp.updateFail', { err: String(e) }), 'danger')
        }
      } finally {
        off?.()
      }
    })()
  }, [downloads, instances, setPage, reloadInstances, toast, attachTaskProgress, isCancelErr])

  const installZulu = useCallback((pkg: ZuluPackageInfo, onDone?: () => void) => {
    const taskId = `zulu-${pkg.major}-${pkg.package_type}`
    const label = `Azul Zulu ${pkg.major} (${pkg.package_type.toUpperCase()})`
    const run = () => {
      taskStatusRef.current[taskId] = 'downloading'
      setDownloads(ts => [
        {
          id: taskId,
          name: label,
          kind: 'java',
          sizeMB: pkg.size ? pkg.size / (1024 * 1024) : 0,
          progress: 2,
          speedMBs: 0,
          status: 'downloading',
          source: 'Azul Zulu',
          canControl: true,
          canRetry: true,
        },
        ...ts.filter(t => t.id !== taskId),
      ])
      ;(async () => {
        let off: (() => void) | undefined
        try {
          off = await attachTaskProgress(taskId, msg => msg)
          await installDesktopZuluJava({
            major: pkg.major,
            packageType: pkg.package_type,
            packageUuid: pkg.package_uuid,
            downloadUrl: pkg.download_url,
            fileName: pkg.name,
            taskId,
          })
          setDownloads(ts => ts.map(t => (t.id === taskId ? { ...t, progress: 100, status: 'done', speedMBs: 0, name: label } : t)))
          toast(translate('zulu.installedToast', { major: pkg.major, pkg: pkg.package_type.toUpperCase() }), 'success')
          onDone?.()
        } catch (e) {
          if (isCancelErr(e, taskId)) {
            setDownloads(ts => ts.map(t => (t.id === taskId ? { ...t, status: 'cancelled', speedMBs: 0, name: label } : t)))
            toast(translate('zulu.cancelledToast', { major: pkg.major }), 'info')
          } else {
            setDownloads(ts => ts.map(t => (t.id === taskId ? { ...t, status: 'error', speedMBs: 0, error: String(e), name: label } : t)))
            toast(translate('zulu.installFail', { err: String(e) }), 'danger')
          }
        } finally {
          off?.()
        }
      })()
    }
    retryMapRef.current.set(taskId, run)
    run()
  }, [toast, attachTaskProgress, isCancelErr])

  const value = useMemo<DownloadsContextValue>(() => ({
    downloads, clearDone, pauseDownload, resumeDownload, cancelDownload, retryDownload, removeDownload,
    applyingUpdate, applyAppUpdate,
    installResource, installOnlineModpack, createInstance, importPack, importDroppedPack, importDroppedPackPath, installGame,
    changeLoader, runRepair, updateInstanceModpack, installZulu,
  }), [
    downloads, clearDone, pauseDownload, resumeDownload, cancelDownload, retryDownload, removeDownload,
    applyingUpdate, applyAppUpdate,
    installResource, installOnlineModpack, createInstance, importPack, importDroppedPack, importDroppedPackPath, installGame,
    changeLoader, runRepair, updateInstanceModpack, installZulu,
  ])

  return <DownloadsCtx.Provider value={value}>{children}</DownloadsCtx.Provider>
}

export const useDownloads = () => useContext(DownloadsCtx)
