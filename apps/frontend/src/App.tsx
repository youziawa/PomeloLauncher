/* PomeloLauncher — 桌面应用外壳：自定义标题栏 / 边栏 / 路由 / 弹层 */
import React, { useEffect, useRef, useState } from 'react'
import { AppProvider, useApp, Page } from './store/AppStore'
import { Empty, Icon, Logo, Modal, Toasts } from './components/Primitives'
import Home from './pages/HomePage'
import Instances from './pages/InstancesPage'
import Resources from './pages/ResourcesPage'
import Downloads from './pages/DownloadsPage'
import Accounts, { AddAccountModal } from './pages/AccountsPage'
import Settings from './pages/SettingsPage'
import About from './pages/AboutPage'
import { CrashModal, NewInstanceModal, InstallModal, ExportPackModal, PreflightModal } from './components/Modals'
import { UpdateModal } from './components/UpdateModal'
import { OnboardingWizard } from './components/OnboardingWizard'
import {
  previewYggdrasilDrop, rememberYggdrasilServer, windowClose, windowMinimize,
  windowStartDragging, windowToggleMaximize, YggPreview,
  installDroppedContent, installDroppedContentPath, onDroppedFilePaths,
} from './api/desktop'

const NAV: { key: Page; labelKey: 'nav.home' | 'nav.instances' | 'nav.resources' | 'nav.downloads' | 'nav.accounts' | 'nav.settings' | 'nav.about'; icon: string }[] = [
  { key: 'home', labelKey: 'nav.home', icon: 'home' },
  { key: 'instances', labelKey: 'nav.instances', icon: 'grid' },
  { key: 'resources', labelKey: 'nav.resources', icon: 'package' },
  { key: 'downloads', labelKey: 'nav.downloads', icon: 'download' },
  { key: 'accounts', labelKey: 'nav.accounts', icon: 'user' },
  { key: 'settings', labelKey: 'nav.settings', icon: 'settings' },
  { key: 'about', labelKey: 'nav.about', icon: 'info' },
]

class PageErrorBoundary extends React.Component<
  { resetKey: string; retryLabel: string; failTitle: string; children: React.ReactNode },
  { error: Error | null }
> {
  state: { error: Error | null } = { error: null }

  static getDerivedStateFromError(error: Error) {
    return { error }
  }

  componentDidUpdate(prevProps: { resetKey: string }) {
    if (prevProps.resetKey !== this.props.resetKey && this.state.error) {
      this.setState({ error: null })
    }
  }

  render() {
    if (this.state.error) {
      return (
        <div className="card">
          <Empty
            icon="alert"
            title={this.props.failTitle}
            hint={this.state.error.message || String(this.state.error)}
            action={
              <button className="btn soft sm" onClick={() => this.setState({ error: null })}>
                <Icon name="refresh" size={13} />{this.props.retryLabel}
              </button>
            }
          />
        </div>
      )
    }
    return this.props.children
  }
}

function Shell() {
  const app = useApp()
  const appRef = useRef(app)
  appRef.current = app
  const [dragKind, setDragKind] = useState<null | 'ygg' | 'file'>(null)
  const [yggAsk, setYggAsk] = useState<YggPreview | null>(null)
  const activeDl = app.downloads.filter(d => d.status === 'downloading').length

  useEffect(() => {
    const isFileDrag = (e: DragEvent) => {
      const types = Array.from(e.dataTransfer?.types ?? [])
      return types.includes('Files')
    }
    const isTextDrag = (e: DragEvent) => {
      const types = Array.from(e.dataTransfer?.types ?? [])
      return types.some(t => t === 'text/plain' || t === 'text' || t === 'text/uri-list')
    }
    const over = (e: DragEvent) => {
      const hasFile = isFileDrag(e)
      const hasText = isTextDrag(e)
      if (!hasFile && !hasText) return
      e.preventDefault()
      if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy'
      setDragKind(hasFile ? 'file' : 'ygg')
    }
    const leave = (e: DragEvent) => {
      if (e.relatedTarget == null) setDragKind(null)
    }
    const drop = (e: DragEvent) => {
      const hasFile = isFileDrag(e) || Boolean(e.dataTransfer?.files?.length)
      const hasText = isTextDrag(e)
      if (!hasFile && !hasText) return
      e.preventDefault()
      setDragKind(null)
      const transfer = e.dataTransfer
      const dropTarget = (e.target as HTMLElement | null)?.closest?.('[data-drop-category]') as HTMLElement | null
      const dropCategory = dropTarget?.dataset?.dropCategory as 'mods' | 'resourcepacks' | 'shaderpacks' | undefined
      const dropInstance = dropTarget?.dataset?.dropInstance || appRef.current.currentId
      const files = Array.from(transfer?.files ?? [])
      const syncText = transfer?.getData('text/plain') || transfer?.getData('text') || transfer?.getData('text/uri-list') || ''

      // Windows WebView2 原生零拷贝路径桥接：必须在 drop 同步帧内传递 File 对象，避免 arrayBuffer() 触发 NotReadableError
      const webviewBridge = (window as unknown as {
        chrome?: { webview?: { postMessageWithAdditionalObjects?: (msg: unknown, objs: unknown[]) => void } }
      }).chrome?.webview
      if (
        !syncText.includes('authlib-injector:yggdrasil-server:') &&
        files.length > 0 &&
        files.some(f => /\.(jar|zip|mrpack)$/i.test(f.name)) &&
        typeof webviewBridge?.postMessageWithAdditionalObjects === 'function'
      ) {
        webviewBridge.postMessageWithAdditionalObjects(
          JSON.stringify({
            type: 'pomelo:drop-files',
            dropCategory: dropCategory ?? null,
            dropInstance: dropInstance ?? null,
          }),
          files,
        )
        return
      }

      // 兜底（非 Windows 平台或小文本文件）：在 drop 同步帧立即启动读取，避免异步等待后 File 句柄失效
      const preloadedBuffers = new Map<File, Promise<ArrayBuffer>>()
      for (const f of files) {
        if (/\.(jar|zip|mrpack)$/i.test(f.name)) {
          preloadedBuffers.set(f, f.arrayBuffer())
        }
      }

      const handle = async () => {
        let text = syncText
        const first = files[0]
        if (!text.includes('authlib-injector:yggdrasil-server:') && first && first.size < 256 * 1024 && !/\.(jar|zip|mrpack)$/i.test(first.name)) {
          text = await first.text()
        }
        if (text.includes('authlib-injector:yggdrasil-server:')) {
          try {
            setYggAsk(await previewYggdrasilDrop(text))
          } catch (err) {
            appRef.current.toast(String(err), 'warning')
          }
          return
        }

        if (files.length === 0) return

        const t = appRef.current.t
        let installedCount = 0
        for (const f of files) {
          const lower = f.name.toLowerCase()
          const isPackZip = lower.endsWith('.mrpack') || (lower.endsWith('.zip') && dropCategory !== 'resourcepacks' && dropCategory !== 'shaderpacks')
          if (isPackZip) {
            appRef.current.importDroppedPack(f, preloadedBuffers.get(f))
            continue
          }

          if (lower.endsWith('.jar') || (lower.endsWith('.zip') && (dropCategory === 'resourcepacks' || dropCategory === 'shaderpacks'))) {
            if (!dropInstance) {
              appRef.current.toast(t('shell.dropNeedInstance'), 'warning')
              continue
            }
            const cat: 'mods' | 'resourcepacks' | 'shaderpacks' = lower.endsWith('.jar')
              ? 'mods'
              : (dropCategory === 'shaderpacks' ? 'shaderpacks' : 'resourcepacks')
            try {
              const buf = await (preloadedBuffers.get(f) ?? f.arrayBuffer())
              const bytes = Array.from(new Uint8Array(buf))
              await installDroppedContent(dropInstance, cat, f.name, bytes)
              installedCount++
            } catch (err) {
              appRef.current.toast(t('shell.dropFailed', { name: f.name, err: String(err) }), 'danger')
            }
          } else {
            appRef.current.toast(t('shell.dropUnsupported', { name: f.name }), 'warning')
          }
        }
        if (installedCount > 0 && dropInstance) {
          appRef.current.toast(t('shell.dropInstalledCount', { count: installedCount }), 'success')
          window.dispatchEvent(new CustomEvent('pomelo:instance-content-changed', { detail: { id: dropInstance } }))
          await appRef.current.reloadInstances()
        }
      }
      void handle()
    }
    let offDropPaths: (() => void) | undefined
    void onDroppedFilePaths(async ({ paths, dropCategory, dropInstance }) => {
      const t = appRef.current.t
      if (!paths.length) {
        appRef.current.toast(t('shell.dropFailed', { name: '', err: '无法获取本地文件路径，请从文件资源管理器拖入或点击导入按钮' }), 'warning')
        return
      }
      const targetInstance = dropInstance || appRef.current.currentId
      let installedCount = 0
      for (const filePath of paths) {
        const fileName = filePath.split(/[\\/]/).pop() || filePath
        const lower = fileName.toLowerCase()
        const isPackZip = lower.endsWith('.mrpack') || (lower.endsWith('.zip') && dropCategory !== 'resourcepacks' && dropCategory !== 'shaderpacks')
        if (isPackZip) {
          appRef.current.importDroppedPackPath(filePath)
          continue
        }
        if (lower.endsWith('.jar') || (lower.endsWith('.zip') && (dropCategory === 'resourcepacks' || dropCategory === 'shaderpacks'))) {
          if (!targetInstance) {
            appRef.current.toast(t('shell.dropNeedInstance'), 'warning')
            continue
          }
          const cat: 'mods' | 'resourcepacks' | 'shaderpacks' = lower.endsWith('.jar')
            ? 'mods'
            : (dropCategory === 'shaderpacks' ? 'shaderpacks' : 'resourcepacks')
          try {
            await installDroppedContentPath(targetInstance, cat, filePath)
            installedCount++
          } catch (err) {
            appRef.current.toast(t('shell.dropFailed', { name: fileName, err: String(err) }), 'danger')
          }
        } else {
          appRef.current.toast(t('shell.dropUnsupported', { name: fileName }), 'warning')
        }
      }
      if (installedCount > 0 && targetInstance) {
        appRef.current.toast(t('shell.dropInstalledCount', { count: installedCount }), 'success')
        window.dispatchEvent(new CustomEvent('pomelo:instance-content-changed', { detail: { id: targetInstance } }))
        await appRef.current.reloadInstances()
      }
    }).then(fn => { offDropPaths = fn })
    window.addEventListener('dragover', over, true)
    window.addEventListener('dragleave', leave, true)
    window.addEventListener('drop', drop, true)
    return () => {
      offDropPaths?.()
      window.removeEventListener('dragover', over, true)
      window.removeEventListener('dragleave', leave, true)
      window.removeEventListener('drop', drop, true)
    }
  }, [])

  /* 屏蔽 WebView2/浏览器默认快捷键与非输入区右键菜单，保持原生桌面应用体验 */
  useEffect(() => {
    const blockedCtrlKeys = new Set([
      'f', 'g', 'p', 's', 'r', 'u', 'o', 'h', 'j', 'd', 'w', 't', 'n', 'k', 'l', 'e',
      '+', '-', '=', '0',
    ])
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'F3' || e.key === 'F5' || e.key === 'F7' || e.key === 'F12') {
        e.preventDefault()
        return
      }
      if (e.altKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
        e.preventDefault()
        return
      }
      if (e.ctrlKey || e.metaKey) {
        const k = e.key.toLowerCase()
        if (e.shiftKey && (k === 'i' || k === 'j' || k === 'c' || k === 'r')) {
          e.preventDefault()
          return
        }
        if (blockedCtrlKeys.has(k)) {
          e.preventDefault()
        }
      }
    }
    const onContextMenu = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null
      const editable = target?.closest('input, textarea, [contenteditable="true"]')
      const hasSelection = (window.getSelection()?.toString() ?? '').length > 0
      if (!editable && !hasSelection) {
        e.preventDefault()
      }
    }
    window.addEventListener('keydown', onKeyDown, true)
    window.addEventListener('contextmenu', onContextMenu, true)
    return () => {
      window.removeEventListener('keydown', onKeyDown, true)
      window.removeEventListener('contextmenu', onContextMenu, true)
    }
  }, [])

  const pages: Record<Page, React.ReactNode> = {
    home: <Home />, instances: <Instances />, resources: <Resources />,
    downloads: <Downloads />, accounts: <Accounts />, settings: <Settings />, about: <About />,
  }

  const wpSrc = app.settings.wallpaperMode === 'custom' ? app.wallpaperUrl : null
  const wpOpacity = (app.settings.wallpaperOpacity ?? 65) / 100
  const wpBlur = app.settings.wallpaperBlur ?? 0

  /* 双层壁纸交叉淡入淡出状态（多图轮换时无闪黑平滑切换） */
  const [wpLayers, setWpLayers] = useState<[string | null, string | null]>([null, null])
  const [wpSlot, setWpSlot] = useState<0 | 1>(0)
  const lastWpRef = useRef<string | null>(null)
  useEffect(() => {
    if (wpSrc === lastWpRef.current) return
    lastWpRef.current = wpSrc
    if (!wpSrc) {
      setWpLayers([null, null])
      return
    }
    setWpSlot(prev => {
      const next: 0 | 1 = prev === 0 ? 1 : 0
      setWpLayers(layers => (next === 0 ? [wpSrc, layers[1]] : [layers[0], wpSrc]))
      return next
    })
  }, [wpSrc])

  return (
    <div className="desktop desktop-mode">
      <div className="window">
        {/* 全窗底层壁纸（双层交叉淡入淡出，配合 Monet 毛玻璃卡片与导航栏） */}
        {(wpLayers[0] || wpLayers[1]) && (
          <div className="wallpaper-backdrop" aria-hidden="true">
            {([0, 1] as const).map(idx => {
              const src = wpLayers[idx]
              if (!src) return null
              const active = wpSlot === idx && !!wpSrc
              return (
                <div
                  key={idx}
                  className="wallpaper-layer"
                  style={{
                    backgroundImage: `url("${src}")`,
                    opacity: active ? wpOpacity : 0,
                    filter: wpBlur > 0 ? `blur(${wpBlur}px)` : undefined,
                    transform: wpBlur > 0 ? 'scale(1.06)' : undefined,
                  }}
                />
              )
            })}
          </div>
        )}

        {/* 自定义标题栏 */}
        <div className="titlebar" data-tauri-drag-region
          onMouseDown={e => {
            if (e.button !== 0) return
            const t = e.target as HTMLElement
            if (t.closest('.winbtns') || t.closest('button') || t.closest('a') || t.closest('input')) return
            void windowStartDragging()
          }}
          onDoubleClick={() => { void windowToggleMaximize() }}>
          <span className="logo" data-tauri-drag-region><Logo />PomeloLauncher</span>
          <span className="spacer" data-tauri-drag-region />
          <div className="winbtns">
            <button className="winbtn" aria-label={app.t('win.minimize')} onClick={() => void windowMinimize()}><Icon name="minimize" size={14} /></button>
            <button className="winbtn" aria-label={app.t('win.maximize')} onClick={() => void windowToggleMaximize()}><Icon name="maximize" size={14} /></button>
            <button className="winbtn close" aria-label={app.t('win.close')} onClick={() => void windowClose()}><Icon name="x" size={14} /></button>
          </div>
        </div>

        <div className="body-row">
          {/* 边栏 */}
          <nav className="sidebar" aria-label={app.t('nav.aria')}>
            {NAV.map(n => (
              <button key={n.key} className={`nav-item ${app.page === n.key ? 'active' : ''}`} onClick={() => app.go(n.key)}
                aria-current={app.page === n.key ? 'page' : undefined} style={{ position: 'relative' }}>
                <Icon name={n.icon} />
                <span>{app.t(n.labelKey)}</span>
                {n.key === 'downloads' && activeDl > 0 && (
                  <span style={{ position: 'absolute', top: 6, right: 10, width: 8, height: 8, borderRadius: '50%', background: 'var(--accent)' }} title={app.t('nav.activeDownloads', { count: activeDl })} />
                )}
                {n.key === 'about' && app.appUpdate?.has_update && (
                  <span style={{ position: 'absolute', top: 6, right: 10, width: 8, height: 8, borderRadius: '50%', background: 'var(--primary)' }} title={app.t('upd.navBadge')} />
                )}
              </button>
            ))}
            <span className="spacer" />
            <button className="iconbtn" aria-label={app.t('shell.toggleTheme')}
              onClick={() => app.setSettings({ theme: document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark' })}>
              <Icon name={document.documentElement.dataset.theme === 'dark' ? 'sun' : 'moon'} />
            </button>
            <span className="ver num">v{app.appVersion}</span>
          </nav>

          {/* 内容区 */}
          <div className="content">
            <div className={`page-scroll${app.page === 'home' ? ' is-home' : ''}`}>
              <div className="page-enter" key={app.page + (app.detailId ?? '')}>
                <PageErrorBoundary
                  resetKey={app.page + (app.detailId ?? '')}
                  failTitle={app.t('common.pageError')}
                  retryLabel={app.t('dl.retry')}
                >
                  {pages[app.page]}
                </PageErrorBoundary>
              </div>
            </div>
          </div>
        </div>
      </div>

      {/* 弹层 */}
      {app.showOnboarding && <OnboardingWizard />}
      {app.modal?.type === 'add-account' && <AddAccountModal />}
      {app.modal?.type === 'new-instance' && <NewInstanceModal />}
      {app.modal?.type === 'install' && <InstallModal res={app.modal.res} />}
      {app.modal?.type === 'crash' && <CrashModal />}
      {app.modal?.type === 'export-pack' && <ExportPackModal inst={app.modal.inst} />}
      {app.modal?.type === 'preflight' && (
        <PreflightModal inst={app.modal.inst} report={app.modal.report} serverOverride={app.modal.serverOverride} />
      )}
      {app.modal?.type === 'app-update' && <UpdateModal info={app.modal.info} />}
      {dragKind && (
        <div className="ygg-drop-overlay" aria-hidden>
          <div className="ygg-drop-box">
            {dragKind === 'file' ? app.t('shell.fileDropHint') : app.t('shell.yggDropHint')}
          </div>
        </div>
      )}
      {yggAsk && (
        <Modal title={app.t('shell.yggTitle')} onClose={() => setYggAsk(null)}
          footer={<>
            <button className="btn ghost" onClick={() => setYggAsk(null)}>{app.t('common.cancel')}</button>
            <button className="btn primary" onClick={() => {
              const s = yggAsk
              setYggAsk(null)
              rememberYggdrasilServer(s.name, s.url)
                .catch(() => {})
                .finally(() => app.openModal({ type: 'add-account', yggdrasil: s.url }))
            }}>{app.t('shell.yggConfirm')}</button>
          </>}>
          <p className="small muted" style={{ marginBottom: 8 }}>{app.t('shell.yggDesc')}</p>
          <div className="field" style={{ marginBottom: 8 }}>
            <label>{app.t('shell.yggName')}</label>
            <div>{yggAsk.name}</div>
          </div>
          <div className="field">
            <label>{app.t('shell.yggRoot')}</label>
            <div className="mono small" style={{ wordBreak: 'break-all' }}>{yggAsk.url}</div>
            {yggAsk.insecure && (
              <span className="hint" style={{ color: 'var(--danger)' }}>{app.t('shell.yggInsecure')}</span>
            )}
            {!app.hasVerifiedMsa && (
              <span className="hint" style={{ color: 'var(--warning)' }}>{app.t('eula.yggDropNotice')}</span>
            )}
          </div>
        </Modal>
      )}
      <Toasts items={app.toasts} />
    </div>
  )
}

export default function App() {
  return (
    <AppProvider>
      <Shell />
    </AppProvider>
  )
}
