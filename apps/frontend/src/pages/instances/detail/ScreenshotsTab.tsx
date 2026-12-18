/* Tab 6: 截图浏览与预览 */
import React, { useEffect, useState } from 'react'
import { useApp } from '../../../store/AppStore'
import { Icon, Empty, Modal } from '../../../components/Primitives'
import { readScreenshot, deleteScreenshot } from '../../../api/desktop'
import { useContent } from '../shared'

export function ScreenshotsTab({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const { data, err, reload } = useContent(id)
  const names = data?.screenshots ?? []
  const [thumbs, setThumbs] = useState<Record<string, string>>({})
  const [preview, setPreview] = useState<{ name: string; src: string } | null>(null)
  const [confirmShot, setConfirmShot] = useState<string | null>(null)

  useEffect(() => {
    let active = true
    names.slice(0, 24).forEach(name => {
      if (thumbs[name]) return
      readScreenshot(id, name)
        .then(src => { if (active) setThumbs(prev => ({ ...prev, [name]: src })) })
        .catch(() => {})
    })
    return () => { active = false }
  }, [id, names.join('|')])

  const confirmDelete = () => {
    if (!confirmShot) return
    const name = confirmShot
    setConfirmShot(null)
    deleteScreenshot(id, name)
      .then(() => { app.toast(t('shot.deletedToast', { name }), 'success'); setPreview(null); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }

  return (
    <div>
      <div className="toolbar">
        <span className="muted small num">{t('shot.countHint', { count: names.length })}</span>
        <span className="grow" />
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />{t('common.refresh')}</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : names.length === 0 ? (
        <div className="card"><Empty icon="image" title={t('shot.empty')} hint={t('shot.emptyHint')} /></div>
      ) : (
        <div className="screenshot-grid">
          {names.map(name => (
            <div key={name} className="shot-card">
              <button
                type="button"
                className="shot"
                style={{ border: 0 }}
                onClick={() => {
                  if (thumbs[name]) {
                    setPreview({ name, src: thumbs[name] })
                  } else {
                    readScreenshot(id, name)
                      .then(src => {
                        setThumbs(prev => ({ ...prev, [name]: src }))
                        setPreview({ name, src })
                      })
                      .catch(e => app.toast(String(e), 'danger'))
                  }
                }}
              >
                {thumbs[name]
                  ? <img className="shot-thumb" src={thumbs[name]} alt={name} />
                  : <div className="shot-thumb" style={{ display: 'grid', placeItems: 'center', color: 'var(--muted)', fontSize: '0.78rem' }}>{t('common.loading')}</div>}
              </button>
              <div className="cap-row">
                <span title={name}>{name}</span>
                <button className="iconbtn danger" onClick={() => setConfirmShot(name)} aria-label={`${t('common.delete')} ${name}`}><Icon name="trash" size={13} /></button>
              </div>
            </div>
          ))}
        </div>
      )}
      {preview && (
        <Modal title={preview.name} wide onClose={() => setPreview(null)}
          footer={<>
            <button className="btn danger" onClick={() => setConfirmShot(preview.name)}><Icon name="trash" size={14} />{t('shot.deleteBtn')}</button>
            <button className="btn ghost" onClick={() => setPreview(null)}>{t('common.close')}</button>
          </>}>
          <img className="lightbox-img" src={preview.src} alt={preview.name} />
        </Modal>
      )}
      {confirmShot && (
        <Modal title={t('shot.deleteTitle')} onClose={() => setConfirmShot(null)}
          footer={<>
            <button type="button" className="btn ghost" onClick={() => setConfirmShot(null)}>{t('common.cancel')}</button>
            <button type="button" className="btn danger" onClick={confirmDelete}>{t('common.delete')}</button>
          </>}>
          <p style={{ marginTop: 0 }}>{t('shot.deleteConfirm', { name: confirmShot })}</p>
        </Modal>
      )}
    </div>
  )
}
