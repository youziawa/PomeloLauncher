/* 下载管理器：真实下载任务进度与状态 */
import React from 'react'
import { useDownloads, useSettings, useUi } from '../store/AppStore'
import { Icon, Empty } from '../components/Primitives'
import { DownloadTask } from '../types'

const KIND_ICON: Record<DownloadTask['kind'], string> = { game: 'gamepad', java: 'cpu', mod: 'package', pack: 'layers', asset: 'file' }

export default function Downloads() {
  const { go } = useUi()
  const { t } = useSettings()
  const dlCtx = useDownloads()
  const app = { ...dlCtx, go, t }
  const dls = app.downloads
  const active = dls.filter(d => d.status === 'downloading')
  const paused = dls.filter(d => d.status === 'paused')
  const done = dls.filter(d => d.status === 'done')
  const finished = dls.filter(d => d.status === 'done' || d.status === 'cancelled')
  const totalSpeed = active.reduce((s, d) => s + d.speedMBs, 0)

  return (
    <div>
      <div className="page-head">
        <h1>{app.t('dl.title')}</h1>
      </div>
      <div className="card dl-summary">
        <div className="stat"><b className="num">{active.length}</b><span>{app.t('dl.active')}</span></div>
        <div className="stat"><b className="num">{paused.length}</b><span>{app.t('dl.paused')}</span></div>
        <div className="stat"><b className="num">{totalSpeed.toFixed(1)} MB/s</b><span>{app.t('dl.totalSpeed')}</span></div>
        <div className="stat"><b className="num">{done.length}</b><span>{app.t('dl.done')}</span></div>
        <span className="grow" style={{ flex: 1 }} />
        <button className="btn quiet sm" onClick={app.clearDone} disabled={finished.length === 0}>
          <Icon name="trash" size={14} />{app.t('dl.clearDone')}
        </button>
      </div>
      <div className="card list-card">
        {dls.length === 0 ? (
          <Empty
            icon="download"
            title={app.t('dl.emptyTitle')}
            hint={app.t('dl.emptyHint')}
            action={<button className="btn soft sm" onClick={() => app.go('resources')}>{app.t('dl.goRes')}</button>}
          />
        ) : dls.map(d => (
          <div key={d.id} className="dl-row">
            <div className={`dl-kind ${d.status === 'done' ? 'done' : d.status === 'paused' ? 'paused' : d.status === 'cancelled' ? 'cancelled' : d.status === 'error' ? 'error' : ''}`}>
              <Icon name={d.status === 'done' ? 'check' : d.status === 'paused' ? 'pause' : d.status === 'cancelled' ? 'x' : d.status === 'error' ? 'alert' : KIND_ICON[d.kind]} />
            </div>
            <div className="info">
              <div className="name">
                <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', maxWidth: 420 }}>{d.name}</span>
                <span className={`chip ${d.source === 'BMCLAPI' ? 'primary' : 'outline'}`}>{d.source}</span>
                {d.instanceName && <span className="chip"><Icon name="grid" size={11} />{d.instanceName}</span>}
                {d.status === 'paused' && <span className="chip accent">{app.t('dl.chipPaused')}</span>}
                {d.status === 'cancelled' && <span className="chip outline">{app.t('dl.chipCancelled')}</span>}
                {d.status === 'error' && <span className="chip danger">{app.t('dl.chipError')}</span>}
              </div>
              {d.status === 'error' || d.status === 'cancelled' ? (
                <div className="sub" style={{ color: d.status === 'error' ? 'var(--danger)' : 'var(--muted)', fontSize: '0.8rem', marginTop: 3 }}>
                  {d.error || app.t('dl.statusCancelled')}
                </div>
              ) : (
                <>
                  <div className={`progress${d.status === 'paused' ? ' paused' : ''}`} style={{ marginTop: 6 }}>
                    <i style={{ width: `${d.progress}%` }} />
                  </div>
                  <div className="nums">
                    <span>
                      {d.status === 'done'
                        ? app.t('dl.statusDone')
                        : d.status === 'paused'
                          ? app.t('dl.statusPaused')
                          : `${d.speedMBs.toFixed(1)} MB/s`}
                    </span>
                    <span>
                      {d.receivedMB != null
                        ? app.t('dl.receivedPct', { mb: d.receivedMB.toFixed(1), pct: Math.floor(d.progress) })
                        : `${Math.floor(d.progress)}%`}
                    </span>
                  </div>
                </>
              )}
            </div>
            <div className="ops">
              {d.status === 'downloading' && d.canControl && (
                <>
                  <button type="button" className="btn ghost sm" onClick={() => app.pauseDownload(d.id)}>
                    <Icon name="pause" size={13} />{app.t('dl.pause')}
                  </button>
                  <button type="button" className="iconbtn danger" title={app.t('dl.cancel')} aria-label={app.t('dl.cancel')} onClick={() => app.cancelDownload(d.id)}>
                    <Icon name="x" size={14} />
                  </button>
                </>
              )}
              {d.status === 'paused' && d.canControl && (
                <>
                  <button type="button" className="btn primary sm" onClick={() => app.resumeDownload(d.id)}>
                    <Icon name="play" size={13} />{app.t('dl.resume')}
                  </button>
                  <button type="button" className="iconbtn danger" title={app.t('dl.cancel')} aria-label={app.t('dl.cancel')} onClick={() => app.cancelDownload(d.id)}>
                    <Icon name="x" size={14} />
                  </button>
                </>
              )}
              {(d.status === 'error' || d.status === 'cancelled') && (
                <>
                  {d.canRetry && (
                    <button type="button" className="btn soft sm" onClick={() => app.retryDownload(d.id)}>
                      <Icon name="refresh" size={13} />{app.t('dl.retry')}
                    </button>
                  )}
                  <button type="button" className="iconbtn" title={app.t('dl.remove')} aria-label={app.t('dl.remove')} onClick={() => app.removeDownload(d.id)}>
                    <Icon name="trash" size={14} />
                  </button>
                </>
              )}
              {d.status === 'done' && (
                <button type="button" className="iconbtn" title={app.t('dl.remove')} aria-label={app.t('dl.remove')} onClick={() => app.removeDownload(d.id)}>
                  <Icon name="x" size={14} />
                </button>
              )}
            </div>
          </div>
        ))}
      </div>
    </div>
  )
}
