/* Tab 4: 存档管理 */
import React, { useState } from 'react'
import { useApp } from '../../../store/AppStore'
import { Icon, Empty, Modal } from '../../../components/Primitives'
import { deleteSave, backupSave, openInstanceSubdir } from '../../../api/desktop'
import { useContent } from '../shared'

export function SavesTab({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const { data, err, reload } = useContent(id)
  const [confirmSave, setConfirmSave] = useState<{ folder: string; name: string } | null>(null)
  const saves = data?.saves ?? []
  const confirmDelete = () => {
    if (!confirmSave) return
    const target = confirmSave
    setConfirmSave(null)
    deleteSave(id, target.folder)
      .then(() => { app.toast(t('saves.deletedToast', { name: target.name }), 'success'); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }
  return (
    <div>
      <div className="toolbar">
        <span className="muted small num">{t('saves.countHint', { count: saves.length })}</span>
        <span className="grow" />
        <button
          type="button"
          className="btn ghost sm"
          onClick={() => openInstanceSubdir(id, 'backups').catch(e => app.toast(String(e), 'danger'))}
        >
          <Icon name="folder" size={13} />{t('saves.openBackups')}
        </button>
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />{t('common.refresh')}</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {saves.length === 0 ? <Empty icon="globe" title={t('saves.empty')} hint={t('saves.emptyHint')} /> : saves.map(s => (
            <div key={s.folder} className="row">
              <div className="grow">
                <div className="mod-name"><span className="title">{s.name}</span></div>
                <div className="mod-meta">
                  <span>{s.folder}</span>
                  {s.modified_secs > 0 && <span>{t('saves.modifiedAt', { time: new Date(s.modified_secs * 1000).toLocaleString() })}</span>}
                </div>
              </div>
              <button className="iconbtn" title={t('saves.backupTip')} onClick={() => backupSave(id, s.folder).then(path => app.toast(t('saves.backupToast', { path }), 'success')).catch(e => app.toast(String(e), 'danger'))} aria-label={`${t('saves.backupTip')} ${s.name}`}><Icon name="copy" /></button>
              <button className="iconbtn danger" title={t('saves.deleteTip')} onClick={() => setConfirmSave({ folder: s.folder, name: s.name })} aria-label={`${t('saves.deleteTip')} ${s.name}`}><Icon name="trash" /></button>
            </div>
          ))}
        </div>
      )}
      {confirmSave && (
        <Modal title={t('saves.deleteTitle')} onClose={() => setConfirmSave(null)}
          footer={<>
            <button type="button" className="btn ghost" onClick={() => setConfirmSave(null)}>{t('common.cancel')}</button>
            <button type="button" className="btn danger" onClick={confirmDelete}>{t('common.delete')}</button>
          </>}>
          <p style={{ marginTop: 0 }}>{t('saves.deleteConfirm', { name: confirmSave.name })}</p>
        </Modal>
      )}
    </div>
  )
}
