/* PomeloLauncher — 桌面应用外壳：自定义标题栏 / 边栏 / 路由 / 弹层 */
import React, { useEffect, useRef, useState } from 'react'
import { AppProvider, useApp, Page } from './store'
import { Icon, Logo, Modal, Toasts } from './ui'
import Home from './pages/Home'
import Instances from './pages/Instances'
import Resources from './pages/Resources'
import Downloads from './pages/Downloads'
import Accounts, { AddAccountModal } from './pages/Accounts'
import Settings from './pages/Settings'
import { CrashModal, NewInstanceModal, InstallModal, ExportPackModal } from './overlays'
import { previewYggdrasilDrop, rememberYggdrasilServer, windowClose, windowMinimize, windowStartDragging, windowToggleMaximize, YggPreview } from './desktop'

const NAV: { key: Page; labelKey: 'nav.home' | 'nav.instances' | 'nav.resources' | 'nav.downloads' | 'nav.accounts' | 'nav.settings'; icon: string }[] = [
  { key: 'home', labelKey: 'nav.home', icon: 'home' },
  { key: 'instances', labelKey: 'nav.instances', icon: 'grid' },
  { key: 'resources', labelKey: 'nav.resources', icon: 'package' },
  { key: 'downloads', labelKey: 'nav.downloads', icon: 'download' },
  { key: 'accounts', labelKey: 'nav.accounts', icon: 'user' },
  { key: 'settings', labelKey: 'nav.settings', icon: 'settings' },
]

/* 壁纸：像素柚园（几何场景） */
const WALLPAPER = 'data:image/svg+xml,' + encodeURIComponent(
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180" shape-rendering="crispEdges">
    <rect x="250" y="16" width="22" height="22" fill="#F2C14E"/>
    <rect x="0" y="120" width="320" height="60" fill="#8FBF4D"/>
    <rect x="0" y="138" width="140" height="42" fill="#6E9A38"/>
    <rect x="200" y="146" width="120" height="34" fill="#6E9A38"/>
    <rect x="60" y="86" width="10" height="36" fill="#8A6244"/>
    <rect x="40" y="60" width="50" height="30" fill="#5F8F35"/>
    <rect x="48" y="52" width="34" height="12" fill="#6FA23F"/>
    <rect x="52" y="70" width="7" height="7" fill="#F2C14E"/>
    <rect x="72" y="76" width="7" height="7" fill="#F2C14E"/>
    <rect x="240" y="96" width="8" height="26" fill="#8A6244"/>
    <rect x="226" y="76" width="36" height="22" fill="#5F8F35"/>
    <rect x="234" y="84" width="6" height="6" fill="#F2C14E"/>
    <rect x="250" y="88" width="6" height="6" fill="#F2C14E"/>
    <rect x="150" y="150" width="26" height="14" fill="#8A6244"/>
    <rect x="152" y="146" width="22" height="5" fill="#7BA23F"/>
  </svg>`
)

function Shell() {
  const app = useApp()
  const appRef = useRef(app)
  appRef.current = app
  const [dragHot, setDragHot] = useState(false)
  const [yggAsk, setYggAsk] = useState<YggPreview | null>(null)
  const activeDl = app.downloads.filter(d => d.status === 'downloading').length

  useEffect(() => {
    const textDrag = (e: DragEvent) => {
      const types = Array.from(e.dataTransfer?.types ?? [])
      return types.some(t => t === 'text/plain' || t === 'text' || t === 'text/uri-list')
    }
    const over = (e: DragEvent) => {
      if (!textDrag(e)) return
      e.preventDefault()
      if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy'
      setDragHot(true)
    }
    const leave = (e: DragEvent) => {
      if (e.relatedTarget == null) setDragHot(false)
    }
    const drop = (e: DragEvent) => {
      if (!textDrag(e) && !e.dataTransfer?.files?.length) return
      e.preventDefault()
      setDragHot(false)
      const transfer = e.dataTransfer
      const read = async () => {
        let text = transfer?.getData('text/plain') || transfer?.getData('text') || transfer?.getData('text/uri-list') || ''
        const file = transfer?.files?.[0]
        if (!text.includes('authlib-injector:yggdrasil-server:') && file && file.size < 256 * 1024) {
          text = await file.text()
        }
        if (!text.includes('authlib-injector:yggdrasil-server:')) return
        try {
          setYggAsk(await previewYggdrasilDrop(text))
        } catch (err) {
          appRef.current.toast(String(err), 'warning')
        }
      }
      void read()
    }
    window.addEventListener('dragover', over, true)
    window.addEventListener('dragleave', leave, true)
    window.addEventListener('drop', drop, true)
    return () => {
      window.removeEventListener('dragover', over, true)
      window.removeEventListener('dragleave', leave, true)
      window.removeEventListener('drop', drop, true)
    }
  }, [])

  const pages: Record<Page, React.ReactNode> = {
    home: <Home />, instances: <Instances />, resources: <Resources />,
    downloads: <Downloads />, accounts: <Accounts />, settings: <Settings />,
  }

  const wpMode = app.settings.wallpaperMode
  const wpSrc = wpMode === 'builtin' ? WALLPAPER : (wpMode === 'custom' || wpMode === 'folder') ? app.wallpaperUrl : null
  const wpOpacity = (app.settings.wallpaperOpacity ?? 18) / 100
  const wpBlur = app.settings.wallpaperBlur ?? 0

  return (
    <div className="desktop desktop-mode">
      <div className="window">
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
              </button>
            ))}
            <span className="spacer" />
            <button className="iconbtn" aria-label={app.t('shell.toggleTheme')}
              onClick={() => app.setSettings({ theme: document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark' })}>
              <Icon name={document.documentElement.dataset.theme === 'dark' ? 'sun' : 'moon'} />
            </button>
            <span className="ver num">v0.1.0</span>
          </nav>

          {/* 内容区 */}
          <div className="content">
            {wpSrc && (
              <div
                className={`wallpaper${wpMode === 'builtin' ? '' : ' custom-wp'}`}
                style={{
                  backgroundImage: `url("${wpSrc}")`,
                  backgroundPosition: wpMode === 'builtin' ? 'bottom center' : 'center',
                  opacity: wpOpacity,
                  filter: wpBlur > 0 ? `blur(${wpBlur}px)` : undefined,
                  transform: wpBlur > 0 ? 'scale(1.05)' : undefined,
                }}
              />
            )}
            <div className="page-scroll">
              <div className="page-enter" key={app.page + (app.detailId ?? '')}>
                {pages[app.page]}
              </div>
            </div>
          </div>
        </div>
      </div>

      {/* 弹层 */}
      {app.modal?.type === 'add-account' && <AddAccountModal />}
      {app.modal?.type === 'new-instance' && <NewInstanceModal />}
      {app.modal?.type === 'install' && <InstallModal res={app.modal.res} />}
      {app.modal?.type === 'crash' && <CrashModal />}
      {app.modal?.type === 'export-pack' && <ExportPackModal inst={app.modal.inst} />}
      {dragHot && (
        <div className="ygg-drop-overlay" aria-hidden>
          <div className="ygg-drop-box">{app.t('shell.yggDropHint')}</div>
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
