/* 实例列表、当前选中实例与实例 CRUD / 校验 / 导出操作 */
import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react'
import type { Instance } from '../types'
import {
  listInstances as listDesktopInstances,
  updateInstance as updateDesktopInstance,
  renameInstance as renameDesktopInstance,
  cloneInstance as cloneDesktopInstance,
  verifyInstance as verifyDesktopInstance,
  exportMrpack,
  isCancelledError,
  VerifyReport,
} from '../api/desktop'
import { t as translate } from '../i18n'
import { mapDesktopInstance } from './mappers'
import { useUi } from './UiContext'
import { useSettings } from './SettingsContext'

export interface InstancesContextValue {
  instances: Instance[]
  setInstances: React.Dispatch<React.SetStateAction<Instance[]>>
  instancesRef: React.MutableRefObject<Instance[]>
  loadingInstances: boolean
  currentId: string
  setCurrentId: React.Dispatch<React.SetStateAction<string>>
  reloadInstances: () => Promise<void>
  dropInstance: (id: string) => void
  updateInstance: (id: string, patch: Partial<Instance>) => void
  renameInstance: (id: string, name: string) => Promise<void>
  cloneInstance: (id: string, name: string, includeSaves?: boolean) => Promise<void>
  verifyAndRepair: (id: string) => Promise<VerifyReport>
  exportPack: (
    id: string,
    opts: { includeMods: boolean; includeConfig: boolean; includeResourcepacks: boolean; includeShaderpacks: boolean },
  ) => Promise<void>
}

const InstancesCtx = createContext<InstancesContextValue>(null as unknown as InstancesContextValue)

export function InstancesProvider({ children }: { children: React.ReactNode }) {
  const { toast, detailId, setDetailId } = useUi()
  const { globalIsoVersion } = useSettings()
  const [instances, setInstances] = useState<Instance[]>([])
  const instancesRef = useRef<Instance[]>(instances)
  instancesRef.current = instances
  const [loadingInstances, setLoadingInstances] = useState(true)
  const [currentId, setCurrentId] = useState('')

  useEffect(() => {
    let alive = true
    setLoadingInstances(true)
    listDesktopInstances()
      .then(list => {
        if (!alive) return
        const mapped = list.map(mapDesktopInstance)
        setInstances(mapped)
        if (mapped.length > 0) {
          setCurrentId(prev => (mapped.some(i => i.id === prev) ? prev : mapped[0].id))
        }
      })
      .catch(e => console.warn('list_instances failed', e))
      .finally(() => { if (alive) setLoadingInstances(false) })
    return () => { alive = false }
  }, [])

  useEffect(() => {
    if (globalIsoVersion === 0) return
    void listDesktopInstances()
      .then(list => setInstances(list.map(mapDesktopInstance)))
      .catch(() => {})
  }, [globalIsoVersion])

  const dropInstance = useCallback((id: string) => {
    setInstances(list => list.filter(i => i.id !== id))
    setCurrentId(prev => (prev === id ? '' : prev))
    setDetailId(prev => (prev === id ? null : prev))
  }, [setDetailId])

  const reloadInstances = useCallback(() => {
    setLoadingInstances(true)
    return listDesktopInstances()
      .then(list => {
        const mapped = list.map(mapDesktopInstance)
        setInstances(mapped)
        setCurrentId(prev => (mapped.some(i => i.id === prev) ? prev : mapped[0]?.id ?? ''))
        setDetailId(prev => (prev && mapped.some(i => i.id === prev) ? prev : null))
      })
      .catch(e => { console.warn('reload instances failed', e); throw e })
      .finally(() => setLoadingInstances(false))
  }, [setDetailId])

  const updateInstance = useCallback((id: string, patch: Partial<Instance>) => {
    updateDesktopInstance(id, {
      usesGlobal: patch.usesGlobal,
      memoryMb: patch.memoryMB,
      autoMemory: patch.autoMemory,
      javaPath: patch.javaPath,
      isolation: patch.isolation,
      customGameDir: patch.customGameDir,
      favorite: patch.favorite,
      tag: Object.prototype.hasOwnProperty.call(patch, 'tag') ? (patch.tag ?? '') : undefined,
      gc: patch.gc,
      jvmArgs: patch.jvmArgs,
      windowWidth: patch.windowWidth,
      windowHeight: patch.windowHeight,
      fullscreen: patch.fullscreen,
      autoServer: patch.autoServer,
      lastAccountId: patch.lastAccountId,
    })
      .then(d => {
        const mapped = mapDesktopInstance(d)
        setInstances(list => list.map(i => i.id === id ? mapped : i))
      })
      .catch(e => toast(String(e), 'danger'))
  }, [toast])

  const renameInstance = useCallback(async (id: string, name: string) => {
    try {
      const d = await renameDesktopInstance(id, name)
      const mapped = mapDesktopInstance(d)
      setInstances(list => list.map(i => i.id === id ? mapped : i))
      if (currentId === id) setCurrentId(mapped.id)
      if (detailId === id) setDetailId(mapped.id)
      toast(translate('toast.renamed', { name: mapped.name }), 'success')
    } catch (e) {
      toast(String(e), 'danger')
    }
  }, [currentId, detailId, setDetailId, toast])

  const cloneInstance = useCallback(async (id: string, name: string, includeSaves = false) => {
    try {
      await cloneDesktopInstance(id, name, includeSaves)
      await reloadInstances()
      toast(translate('toast.cloned', { name }), 'success')
    } catch (e) {
      toast(String(e), 'danger')
    }
  }, [reloadInstances, toast])

  const verifyAndRepair = useCallback((id: string) => verifyDesktopInstance(id), [])

  const exportPack = useCallback(async (
    id: string,
    opts: { includeMods: boolean; includeConfig: boolean; includeResourcepacks: boolean; includeShaderpacks: boolean },
  ) => {
    try {
      const out = await exportMrpack(id, opts)
      toast(translate('toast.packExported', { path: out }), 'success')
    } catch (e) {
      if (!isCancelledError(e)) toast(String(e), 'danger')
    }
  }, [toast])

  const value = useMemo<InstancesContextValue>(() => ({
    instances, setInstances, instancesRef,
    loadingInstances, currentId, setCurrentId,
    reloadInstances, dropInstance, updateInstance, renameInstance, cloneInstance,
    verifyAndRepair, exportPack,
  }), [
    instances, loadingInstances, currentId,
    reloadInstances, dropInstance, updateInstance, renameInstance, cloneInstance,
    verifyAndRepair, exportPack,
  ])

  return <InstancesCtx.Provider value={value}>{children}</InstancesCtx.Provider>
}

export const useInstances = () => useContext(InstancesCtx)
