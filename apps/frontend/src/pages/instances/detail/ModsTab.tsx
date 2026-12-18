/* Tab 1: 模组管理 */
import React, { useState } from 'react'
import { useApp } from '../../../store/AppStore'
import { Icon, Toggle, Empty, Modal } from '../../../components/Primitives'
import {
  setModEnabled, deleteMod, pickAndInstallMods, checkModUpdates, updateInstanceMod, isCancelledError,
  DesktopModFile, ModUpdateInfo,
} from '../../../api/desktop'
import { Instance } from '../../../types'
import { useContent } from '../shared'

export function ModsTab({ id, inst, onGoSettings }: { id: string; inst: Instance; onGoSettings: () => void }) {
  const app = useApp()
  const t = app.t
  const { data, err, reload } = useContent(id)
  const [q, setQ] = useState('')
  const [updates, setUpdates] = useState<Record<string, ModUpdateInfo>>({})
  const [checking, setChecking] = useState(false)
  const [updatingName, setUpdatingName] = useState<string | null>(null)
  const [updatingAll, setUpdatingAll] = useState(false)
  const [confirmMod, setConfirmMod] = useState<DesktopModFile | null>(null)

  const allMods = data?.mods ?? []
  const lq = q.trim().toLowerCase()
  const mods = allMods.filter(m =>
    lq === ''
    || m.name.toLowerCase().includes(lq)
    || (m.display_name?.toLowerCase().includes(lq) ?? false)
    || (m.mod_id?.toLowerCase().includes(lq) ?? false),
  )
  const enabled = allMods.filter(m => m.enabled).length

  const toggle = (m: DesktopModFile) => {
    setModEnabled(id, m.name, !m.enabled).then(reload).catch(e => app.toast(String(e), 'danger'))
  }
  const setAll = (enable: boolean) => {
    const todo = allMods.filter(m => m.enabled !== enable)
    if (todo.length === 0) return
    Promise.all(todo.map(m => setModEnabled(id, m.name, enable)))
      .then(() => { app.toast(enable ? t('mods.enabledToast', { count: todo.length }) : t('mods.disabledToast', { count: todo.length }), 'success'); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }
  const importLocal = () => {
    pickAndInstallMods(id)
      .then(n => { if (n > 0) { app.toast(t('mods.importedToast', { count: n }), 'success'); reload() } })
      .catch(e => { if (!isCancelledError(e)) app.toast(String(e), 'danger') })
  }
  const checkUpdates = () => {
    setChecking(true)
    checkModUpdates(id)
      .then(list => {
        const map: Record<string, ModUpdateInfo> = {}
        for (const u of list) map[u.name] = u
        setUpdates(map)
        app.toast(list.length > 0 ? t('mods.updatesFound', { count: list.length }) : t('mods.upToDate'), list.length > 0 ? 'info' : 'success')
      })
      .catch(e => app.toast(t('mods.checkFailed', { err: String(e) }), 'danger'))
      .finally(() => setChecking(false))
  }
  const applyUpdate = (m: DesktopModFile, u: ModUpdateInfo) => {
    setUpdatingName(m.name)
    updateInstanceMod(id, m.name, u.latest_version_id, {
      source: u.source,
      curseModId: u.curse_mod_id,
      curseFileId: u.curse_file_id,
    })
      .then(fn => {
        app.toast(t('mods.updatedToast', { name: fn }), 'success')
        setUpdates(prev => { const n = { ...prev }; delete n[m.name]; return n })
        reload()
      })
      .catch(e => app.toast(t('mods.updateFailed', { err: String(e) }), 'danger'))
      .finally(() => setUpdatingName(null))
  }
  const updateList = Object.values(updates)
  const applyAllUpdates = async () => {
    if (updatingAll || updateList.length === 0) return
    setUpdatingAll(true)
    let ok = 0
    let fail = 0
    for (const u of updateList) {
      setUpdatingName(u.name)
      try {
        await updateInstanceMod(id, u.name, u.latest_version_id, {
          source: u.source,
          curseModId: u.curse_mod_id,
          curseFileId: u.curse_file_id,
        })
        ok++
        setUpdates(prev => { const n = { ...prev }; delete n[u.name]; return n })
      } catch {
        fail++
      }
    }
    setUpdatingName(null)
    setUpdatingAll(false)
    reload()
    if (fail === 0) {
      app.toast(t('mods.updatedAllToast', { count: ok }), 'success')
    } else {
      app.toast(t('mods.updatedPartialToast', { ok, fail }), 'warning')
    }
  }
  const confirmDelete = () => {
    if (!confirmMod) return
    const target = confirmMod
    setConfirmMod(null)
    deleteMod(id, target.name)
      .then(() => { app.toast(t('mods.deletedToast', { name: target.name }), 'success'); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }

  return (
    <div data-drop-category="mods" data-drop-instance={id}>
      <div className="toolbar">
        <span className="muted small num">{t('mods.enabledCount', { enabled, total: allMods.length })}</span>
        <span className="search-wrap">
          <Icon name="search" />
          <input className="input" style={{ width: 190 }} placeholder={t('mods.searchPlaceholder')} value={q} onChange={e => setQ(e.target.value)} />
        </span>
        <span className="grow" />
        <button className="btn ghost sm" onClick={() => setAll(true)} disabled={allMods.length === 0}>{t('mods.enableAll')}</button>
        <button className="btn ghost sm" onClick={() => setAll(false)} disabled={allMods.length === 0}>{t('mods.disableAll')}</button>
        <button className="btn soft sm" onClick={importLocal}><Icon name="plus" size={13} />{t('mods.importJar')}</button>
        {updateList.length > 0 && (
          <button className="btn primary sm" onClick={applyAllUpdates} disabled={updatingAll || updatingName !== null}>
            <Icon name="download" size={13} />{updatingAll ? t('mods.updating') : t('mods.updateAllBtn', { count: updateList.length })}
          </button>
        )}
        <button className="btn ghost sm" onClick={checkUpdates} disabled={checking || updatingAll || allMods.length === 0}>
          <Icon name="refresh" size={13} />{checking ? t('mods.checking') : t('mods.checkUpdates')}
        </button>
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />{t('common.refresh')}</button>
      </div>
      {inst.loader === 'Vanilla' && allMods.length > 0 && (
        <div className="card pad" style={{ background: 'var(--warning-soft)', borderColor: 'transparent', marginBottom: 12, display: 'flex', alignItems: 'center', gap: 12 }}>
          <Icon name="alert" size={18} />
          <div className="grow small">
            <b>{t('mods.vanillaWarnTitle')}</b> — {t('mods.vanillaWarnBody')}
          </div>
          <button className="btn primary sm" onClick={onGoSettings}>{t('mods.goInstallLoader')}</button>
        </div>
      )}
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {mods.length === 0 ? (
            <Empty icon="package" title={q ? t('mods.noMatch') : t('mods.empty')} hint={t('mods.emptyHint')} />
          ) : mods.map(m => {
            const u = updates[m.name]
            const instLoader = inst.loader.toLowerCase()
            const modLoaders = m.loaders ?? []
            const mismatch = inst.loader !== 'Vanilla' && modLoaders.length > 0 && !modLoaders.includes(instLoader)
            return (
              <div key={m.name} className={`row ${m.enabled ? '' : 'mod-off'}`}>
                <Toggle checked={m.enabled} onChange={() => toggle(m)} label={m.name} />
                <div className="grow" style={{ minWidth: 0 }}>
                  <div className="mod-name">
                    <span className="title">{m.display_name || m.name.replace(/\.jar$/, '')}</span>
                    {m.version && <span className="chip outline num">{m.version}</span>}
                    {modLoaders.map(l => (
                      <span key={l} className="chip">{l}</span>
                    ))}
                    {mismatch && <span className="chip accent">{t('mods.mismatch')}</span>}
                    {u && (
                      <span className="chip accent">
                        {u.source === 'curseforge' ? 'CF · ' : 'MR · '}
                        {t('mods.updatable', { ver: u.latest_version_number })}
                      </span>
                    )}
                  </div>
                  <div className="mod-meta">
                    <span className="num">{(m.bytes / 1024 / 1024).toFixed(2)} MB</span>
                    {m.mod_id && <span className="mono">{m.mod_id}</span>}
                    <span className="muted" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {m.description || m.name}
                    </span>
                  </div>
                </div>
                {u && (
                  <button className="btn soft sm" disabled={updatingAll || updatingName === m.name} onClick={() => applyUpdate(m, u)}>
                    <Icon name="download" size={13} />{updatingName === m.name ? t('mods.updating') : t('mods.updateBtn')}
                  </button>
                )}
                <button className="iconbtn danger" onClick={() => setConfirmMod(m)} aria-label={`${t('common.delete')} ${m.name}`}><Icon name="trash" /></button>
              </div>
            )
          })}
        </div>
      )}
      {confirmMod && (
        <Modal title={t('mods.deleteTitle')} onClose={() => setConfirmMod(null)}
          footer={<>
            <button type="button" className="btn ghost" onClick={() => setConfirmMod(null)}>{t('common.cancel')}</button>
            <button type="button" className="btn danger" onClick={confirmDelete}>{t('common.delete')}</button>
          </>}>
          <p style={{ marginTop: 0 }}>{t('mods.deleteConfirm', { name: confirmMod.display_name || confirmMod.name })}</p>
          <p className="muted small mono">{confirmMod.name}</p>
        </Modal>
      )}
    </div>
  )
}
