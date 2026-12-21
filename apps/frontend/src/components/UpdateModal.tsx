/* 检测到新版本时的更新详情弹窗（支持 Markdown 渲染更新日志） */
import React from 'react'
import { useDownloads, useSettings, useUi } from '../store/AppStore'
import { Icon, Modal } from './Primitives'
import { MarkdownView } from './MarkdownView'
import { openExternalUrl, type AppUpdateInfo } from '../api/desktop'

function formatSizeMB(bytes?: number) {
  if (!bytes || bytes <= 0) return ''
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

export function UpdateModal({ info }: { info: AppUpdateInfo }) {
  const { t } = useSettings()
  const { closeModal } = useUi()
  const { applyingUpdate, applyAppUpdate } = useDownloads()

  const sizeLabel = formatSizeMB(info.asset_size)
  const publishedDate = info.published_at ? info.published_at.slice(0, 10) : ''
  const notes = info.notes?.trim()

  const handleInstall = () => {
    closeModal()
    void applyAppUpdate(info)
  }

  return (
    <Modal
      title={t('upd.modalTitle')}
      onClose={closeModal}
      className="update-modal"
      footer={(
        <>
          <button type="button" className="btn ghost" onClick={closeModal}>
            {t('upd.later')}
          </button>
          <button
            type="button"
            className="btn soft"
            onClick={() => { if (info.html_url) void openExternalUrl(info.html_url).catch(() => {}) }}
          >
            <Icon name="external" size={14} />{t('upd.openRelease')}
          </button>
          {info.download_url && (
            <button
              type="button"
              className="btn primary"
              disabled={applyingUpdate}
              onClick={handleInstall}
            >
              <Icon name="download" size={14} />
              {applyingUpdate ? t('upd.updating') : t('upd.downloadInstall')}
            </button>
          )}
        </>
      )}
    >
      <div className="upd-modal-head">
        <div className="upd-modal-ver">
          <span className="chip outline num">v{info.current_version}</span>
          <Icon name="chevron-right" size={14} className="muted" />
          <span className="chip primary num">v{info.latest_version}</span>
          {info.prerelease && <span className="chip accent">{t('upd.prerelease')}</span>}
        </div>
        <div className="upd-modal-meta muted small num">
          {publishedDate && <span>{publishedDate}</span>}
          {publishedDate && sizeLabel && <span>·</span>}
          {sizeLabel && <span>{sizeLabel}</span>}
        </div>
      </div>

      <div className="upd-modal-section-label">{t('upd.whatsNew')}</div>
      <div className="upd-modal-notes">
        {notes ? (
          <MarkdownView content={notes} />
        ) : (
          <p className="muted small" style={{ margin: 0 }}>{t('upd.noNotes')}</p>
        )}
      </div>

      {!info.download_url && (
        <p className="small muted" style={{ margin: '10px 0 0' }}>{t('upd.noAsset')}</p>
      )}
    </Modal>
  )
}
