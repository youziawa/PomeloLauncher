/* 导航、弹窗、Toast 提示与页面跳转请求 */
import React, { createContext, useCallback, useContext, useMemo, useState } from 'react'
import { Instance, ResourceItem, uid } from '../types'
import type { AppUpdateInfo, PreflightReport } from '../api/desktop'
import type { Page } from './mappers'

export interface Toast {
  id: string
  text: string
  kind: 'success' | 'info' | 'warning' | 'danger'
}

export type ModalState =
  | null
  | { type: 'add-account'; yggdrasil?: string }
  | { type: 'install'; res: ResourceItem }
  | { type: 'new-instance' }
  | { type: 'crash' }
  | { type: 'export-pack'; inst: Instance }
  | { type: 'preflight'; inst: Instance; report: PreflightReport; serverOverride?: string }
  | { type: 'app-update'; info: AppUpdateInfo }

export type InstanceDetailTab =
  | 'mods'
  | 'resourcepacks'
  | 'shaders'
  | 'saves'
  | 'servers'
  | 'screenshots'
  | 'logs'
  | 'settings'

export interface UiContextValue {
  page: Page
  setPage: React.Dispatch<React.SetStateAction<Page>>
  go: (p: Page) => void
  detailId: string | null
  setDetailId: React.Dispatch<React.SetStateAction<string | null>>
  detailTabRequest: InstanceDetailTab | null
  clearDetailTabRequest: () => void
  openDetail: (id: string | null, initialTab?: InstanceDetailTab) => void
  toasts: Toast[]
  toast: (text: string, kind?: Toast['kind']) => void
  modal: ModalState
  openModal: (m: ModalState) => void
  closeModal: () => void
  showOnboarding: boolean
  setShowOnboarding: React.Dispatch<React.SetStateAction<boolean>>
  openOnboarding: () => void
  settingsCatRequest: string | null
  clearSettingsCatRequest: () => void
  openGlobalLaunchSettings: () => void
  openNetworkSettings: () => void
  pendingResCat: string | null
  consumePendingResCat: () => string | null
  openJavaDownload: () => void
}

const UiCtx = createContext<UiContextValue>(null as unknown as UiContextValue)

export function UiProvider({ children }: { children: React.ReactNode }) {
  const [page, setPage] = useState<Page>('home')
  const [detailId, setDetailId] = useState<string | null>(null)
  const [detailTabRequest, setDetailTabRequest] = useState<InstanceDetailTab | null>(null)
  const [toasts, setToasts] = useState<Toast[]>([])
  const [modal, setModal] = useState<ModalState>(null)
  const [showOnboarding, setShowOnboarding] = useState(false)
  const [settingsCatRequest, setSettingsCatRequest] = useState<string | null>(null)
  const [pendingResCat, setPendingResCat] = useState<string | null>(null)

  const toast = useCallback((text: string, kind: Toast['kind'] = 'info') => {
    const id = uid('t')
    setToasts(ts => [...ts.slice(-3), { id, text, kind }])
    setTimeout(() => setToasts(ts => ts.filter(t => t.id !== id)), 4200)
  }, [])

  const go = useCallback((p: Page) => {
    setPage(p)
    setDetailId(null)
    setDetailTabRequest(null)
  }, [])

  const clearDetailTabRequest = useCallback(() => setDetailTabRequest(null), [])

  const openDetail = useCallback((id: string | null, initialTab?: InstanceDetailTab) => {
    setDetailId(id)
    setDetailTabRequest(id ? (initialTab ?? null) : null)
    if (id) setPage('instances')
  }, [])

  const openModal = useCallback((m: ModalState) => setModal(m), [])
  const closeModal = useCallback(() => setModal(null), [])
  const openOnboarding = useCallback(() => setShowOnboarding(true), [])
  const clearSettingsCatRequest = useCallback(() => setSettingsCatRequest(null), [])

  const openGlobalLaunchSettings = useCallback(() => {
    setSettingsCatRequest('game')
    setPage('settings')
    setDetailId(null)
  }, [])

  const openNetworkSettings = useCallback(() => {
    setSettingsCatRequest('download')
    setPage('settings')
    setDetailId(null)
  }, [])

  const consumePendingResCat = useCallback(() => {
    const v = pendingResCat
    if (v) setPendingResCat(null)
    return v
  }, [pendingResCat])

  const openJavaDownload = useCallback(() => {
    setPendingResCat('java')
    setPage('resources')
    setDetailId(null)
  }, [])

  const value = useMemo<UiContextValue>(() => ({
    page, setPage, go,
    detailId, setDetailId, detailTabRequest, clearDetailTabRequest, openDetail,
    toasts, toast,
    modal, openModal, closeModal,
    showOnboarding, setShowOnboarding, openOnboarding,
    settingsCatRequest, clearSettingsCatRequest,
    openGlobalLaunchSettings, openNetworkSettings,
    pendingResCat, consumePendingResCat, openJavaDownload,
  }), [
    page, go, detailId, detailTabRequest, clearDetailTabRequest, openDetail,
    toasts, toast, modal, openModal, closeModal,
    showOnboarding, openOnboarding, settingsCatRequest, clearSettingsCatRequest,
    openGlobalLaunchSettings, openNetworkSettings, pendingResCat, consumePendingResCat, openJavaDownload,
  ])

  return <UiCtx.Provider value={value}>{children}</UiCtx.Provider>
}

export const useUi = () => useContext(UiCtx)
