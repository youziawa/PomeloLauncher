/* 左侧多游戏目录切换栏 */
import React, { useEffect, useState } from 'react'
import { useApp } from '../../store/AppStore'
import { Icon } from '../../components/Primitives'
import {
  listGameFolders, pickGameFolder, addGameFolder, removeGameFolder, selectGameFolder,
  renameGameFolder, openGameFolder, rescanGameFolder, detectOfficialFolder, isCancelledError, GameFolderInfo,
} from '../../api/desktop'
import { t as translate } from '../../i18n'

function folderBase(path: string) {
  const parts = path.split(/[\\/]/).filter(Boolean)
  return parts[parts.length - 1] || translate('folder.defaultName')
}

export function GameFolderRail({ onSwitched }: { onSwitched?: () => void }) {
  const app = useApp()
  const t = app.t
  const [folders, setFolders] = useState<GameFolderInfo[]>([])
  const [draft, setDraft] = useState<string | null>(null)
  const [name, setName] = useState('')
  const [editingId, setEditingId] = useState<string | null>(null)
  const [editName, setEditName] = useState('')
  const [switching, setSwitching] = useState<string | null>(null)
  const [rescanning, setRescanning] = useState(false)
  const load = () => { listGameFolders().then(setFolders).catch(e => app.toast(String(e), 'danger')) }
  useEffect(() => { load() }, [])
  useEffect(() => {
    if (app.loadingInstances) return
    setFolders(prev => prev.map(f => f.active ? { ...f, instance_count: app.instances.length } : f))
  }, [app.instances.length, app.loadingInstances])
  const useFolder = (id: string) => {
    if (folders.some(f => f.id === id && f.active) || switching) return
    setSwitching(id)
    setFolders(list => list.map(f => ({ ...f, active: f.id === id })))
    selectGameFolder(id)
      .then(list => { setFolders(list); onSwitched?.(); return app.reloadInstances() })
      .catch(e => { app.toast(String(e), 'danger'); return load() })
      .finally(() => setSwitching(null))
  }
  const linkOfficial = () => {
    detectOfficialFolder()
      .then(path => {
        if (!path) { app.toast(t('folder.officialNotFound'), 'info'); return }
        return addGameFolder(path, t('folder.officialName'))
          .then(async list => {
            setFolders(list)
            onSwitched?.()
            await app.reloadInstances()
            app.toast(t('folder.officialLinked', { path }), 'success')
          })
      })
      .catch(e => app.toast(String(e), 'danger'))
  }
  const rescan = () => {
    setRescanning(true)
    rescanGameFolder()
      .then(async added => {
        await app.reloadInstances()
        load()
        app.toast(added > 0 ? t('folder.rescanFound', { count: added }) : t('folder.rescanNone'), added > 0 ? 'success' : 'info')
      })
      .catch(e => app.toast(String(e), 'danger'))
      .finally(() => setRescanning(false))
  }
  const submitRename = (id: string) => {
    const trimmed = editName.trim()
    setEditingId(null)
    if (!trimmed) return
    renameGameFolder(id, trimmed)
      .then(setFolders)
      .catch(e => app.toast(String(e), 'danger'))
  }
  return (
    <aside className="game-folders" aria-label={t('folder.aria')}>
      {folders.map(f => (
        <div key={f.id} className={`gf-item${f.active ? ' active' : ''}`}>
          {editingId === f.id ? (
            <form style={{ display: 'flex', gap: 4, flex: 1, padding: '4px 6px' }} onSubmit={e => { e.preventDefault(); submitRename(f.id) }}>
              <input className="input" style={{ height: 28, fontSize: '0.8rem' }} value={editName} autoFocus
                onChange={e => setEditName(e.target.value)} onBlur={() => submitRename(f.id)} />
            </form>
          ) : (
            <>
              <button type="button" className="gf-main" onClick={() => useFolder(f.id)} aria-current={f.active ? 'true' : undefined}>
                <Icon name="folder" size={16} />
                <span className="gf-text">
                  <span className="gf-name" style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis' }}>{f.name}</span>
                    <span className="chip outline num" style={{ fontSize: '0.68rem', padding: '0 5px', height: 17 }}>{f.instance_count}</span>
                  </span>
                  <span className="gf-path" title={f.path}>{f.path}</span>
                </span>
              </button>
              <button type="button" className="iconbtn" title={t('folder.openTip')} aria-label={`${t('common.open')} ${f.name}`}
                onClick={e => { e.stopPropagation(); openGameFolder(f.id).catch(err => app.toast(String(err), 'danger')) }}>
                <Icon name="external" size={12} />
              </button>
              <button type="button" className="iconbtn" title={t('folder.renameTip')} aria-label={`${t('iset.rename')} ${f.name}`}
                onClick={e => { e.stopPropagation(); setEditingId(f.id); setEditName(f.name) }}>
                <Icon name="edit" size={12} />
              </button>
              {!f.builtin && (
                <button type="button" className="iconbtn" title={t('folder.removeTip')} aria-label={`${t('dl.remove')} ${f.name}`}
                  onClick={e => { e.stopPropagation(); removeGameFolder(f.id).then(async list => { setFolders(list); await app.reloadInstances() }).catch(err => app.toast(String(err), 'danger')) }}>
                  <Icon name="x" size={13} />
                </button>
              )}
            </>
          )}
        </div>
      ))}
      {draft && (
        <form className="gf-draft" onSubmit={e => {
          e.preventDefault()
          addGameFolder(draft, name.trim() || folderBase(draft))
            .then(async list => { setFolders(list); setDraft(null); onSwitched?.(); await app.reloadInstances(); app.toast(t('folder.added'), 'success') })
            .catch(err => app.toast(String(err), 'danger'))
        }}>
          <input className="input" value={name} onChange={e => setName(e.target.value)} aria-label={t('folder.nameAria')} autoFocus />
          <span className="gf-path" title={draft}>{draft}</span>
          <div className="gf-draft-ops">
            <button type="button" className="btn ghost sm" onClick={() => setDraft(null)}>{t('common.cancel')}</button>
            <button type="submit" className="btn primary sm">{t('common.add')}</button>
          </div>
        </form>
      )}
      <button type="button" className="gf-add" onClick={() => {
        pickGameFolder()
          .then(path => { setDraft(path); setName(folderBase(path)) })
          .catch(e => { if (!isCancelledError(e)) app.toast(String(e), 'danger') })
      }}>
        <Icon name="plus" size={14} />{t('folder.addBtn')}
      </button>
      <button type="button" className="gf-add" onClick={linkOfficial} title={t('folder.linkOfficialTip')}>
        <Icon name="globe" size={14} />{t('folder.linkOfficial')}
      </button>
      <button type="button" className="gf-add" onClick={rescan} disabled={rescanning} title={t('folder.rescanTip')}>
        <Icon name="refresh" size={14} />{rescanning ? t('folder.rescanning') : t('folder.rescanBtn')}
      </button>
    </aside>
  )
}
