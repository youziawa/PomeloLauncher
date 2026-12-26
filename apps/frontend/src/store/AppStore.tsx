/* PomeloLauncher — 全局桌面状态组合层
 *
 * 按业务域拆分为 6 个独立 Context Provider，按读写频率分层嵌套：
 * UiProvider -> SettingsProvider -> InstancesProvider -> AccountsProvider -> DownloadsProvider -> LaunchProvider
 *
 * 新代码推荐直接消费细粒度 Hook（useUi / useSettings / useInstances / useAccounts / useDownloads / useLaunch），
 * 以避免下载进度或游戏日志流触发无关页面重渲染；保留 useApp() 作为向后兼容门面。
 */
import React from 'react'
import { UiProvider, useUi } from './UiContext'
import { SettingsProvider, useSettings } from './SettingsContext'
import { InstancesProvider, useInstances } from './InstancesContext'
import { AccountsProvider, useAccounts } from './AccountsContext'
import { DownloadsProvider, useDownloads } from './DownloadsContext'
import { LaunchProvider, useLaunch } from './LaunchContext'

export type { Page, WallpaperMode, Settings, ResolvedInstanceDisplay } from './mappers'
export {
  SETTINGS_KEY,
  defaultSettings,
  fromAppConfig,
  toAppConfig,
  mapDesktopInstance,
  mapDesktopAccount,
  resolveInstanceDisplayWith,
} from './mappers'
export type { Toast, ModalState } from './UiContext'
export type { LaunchProgressState, CrashReport } from './LaunchContext'
export { useUi, useSettings, useInstances, useAccounts, useDownloads, useLaunch }

export function AppProvider({ children }: { children: React.ReactNode }) {
  return (
    <UiProvider>
      <SettingsProvider>
        <InstancesProvider>
          <AccountsProvider>
            <DownloadsProvider>
              <LaunchProvider>{children}</LaunchProvider>
            </DownloadsProvider>
          </AccountsProvider>
        </InstancesProvider>
      </SettingsProvider>
    </UiProvider>
  )
}

export function useApp() {
  const ui = useUi()
  const settings = useSettings()
  const instances = useInstances()
  const accounts = useAccounts()
  const downloads = useDownloads()
  const launch = useLaunch()

  return {
    page: ui.page,
    go: ui.go,
    detailId: ui.detailId,
    detailTabRequest: ui.detailTabRequest,
    clearDetailTabRequest: ui.clearDetailTabRequest,
    openDetail: ui.openDetail,
    toasts: ui.toasts,
    toast: ui.toast,
    modal: ui.modal,
    openModal: ui.openModal,
    closeModal: ui.closeModal,
    showOnboarding: ui.showOnboarding,
    openOnboarding: ui.openOnboarding,
    settingsCatRequest: ui.settingsCatRequest,
    clearSettingsCatRequest: ui.clearSettingsCatRequest,
    openGlobalLaunchSettings: ui.openGlobalLaunchSettings,
    openNetworkSettings: ui.openNetworkSettings,
    pendingResCat: ui.pendingResCat,
    consumePendingResCat: ui.consumePendingResCat,
    openJavaDownload: ui.openJavaDownload,

    settings: settings.settings,
    setSettings: settings.setSettings,
    replaceSettings: settings.replaceSettings,
    completeOnboarding: settings.completeOnboarding,
    locale: settings.locale,
    t: settings.t,
    wallpaperUrl: settings.wallpaperUrl,
    wallpaperList: settings.wallpaperList,
    wallpaperName: settings.wallpaperName,
    monetSwatches: settings.monetSwatches,
    monetActive: settings.monetActive,
    pickCustomWallpaper: settings.pickCustomWallpaper,
    openBackgroundDir: settings.openBackgroundDir,
    nextWallpaper: settings.nextWallpaper,
    refreshWallpapers: settings.refreshWallpapers,
    sysMemory: settings.sysMemory,
    refreshSysMemory: settings.refreshSysMemory,
    resolveInstanceDisplay: settings.resolveInstanceDisplay,
    appVersion: settings.appVersion,
    appUpdate: settings.appUpdate,
    checkingUpdate: settings.checkingUpdate,
    checkForUpdate: settings.checkForUpdate,

    instances: instances.instances,
    loadingInstances: instances.loadingInstances,
    currentId: instances.currentId,
    setCurrentId: instances.setCurrentId,
    reloadInstances: instances.reloadInstances,
    dropInstance: instances.dropInstance,
    updateInstance: instances.updateInstance,
    renameInstance: instances.renameInstance,
    cloneInstance: instances.cloneInstance,
    verifyAndRepair: instances.verifyAndRepair,
    exportPack: instances.exportPack,

    accounts: accounts.accounts,
    hasVerifiedMsa: accounts.hasVerifiedMsa,
    currentAccId: accounts.currentAccId,
    setCurrentAccId: accounts.setCurrentAccId,
    addAccount: accounts.addAccount,
    removeAccount: accounts.removeAccount,
    refreshAccounts: accounts.refreshAccounts,
    exportScript: accounts.exportScript,

    downloads: downloads.downloads,
    clearDone: downloads.clearDone,
    pauseDownload: downloads.pauseDownload,
    resumeDownload: downloads.resumeDownload,
    cancelDownload: downloads.cancelDownload,
    retryDownload: downloads.retryDownload,
    removeDownload: downloads.removeDownload,
    applyingUpdate: downloads.applyingUpdate,
    applyAppUpdate: downloads.applyAppUpdate,
    installResource: downloads.installResource,
    installOnlineModpack: downloads.installOnlineModpack,
    createInstance: downloads.createInstance,
    importPack: downloads.importPack,
    importDroppedPack: downloads.importDroppedPack,
    importDroppedPackPath: downloads.importDroppedPackPath,
    installGame: downloads.installGame,
    changeLoader: downloads.changeLoader,
    runRepair: downloads.runRepair,
    updateInstanceModpack: downloads.updateInstanceModpack,
    installZulu: downloads.installZulu,

    startLaunch: launch.startLaunch,
    stopLaunch: launch.stopLaunch,
    cancelCurrentLaunch: launch.cancelCurrentLaunch,
    dismissLaunchError: launch.dismissLaunchError,
    repairAndRelaunch: launch.repairAndRelaunch,
    launchProgress: launch.launchProgress,
    exportHelp: launch.exportHelp,
    disableCulpritAndRelaunch: launch.disableCulpritAndRelaunch,
    crashReport: launch.crashReport,
    liveLogs: launch.liveLogs,
    dLaunch: launch.dLaunch,
  }
}
