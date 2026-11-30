/* 下载管理器：真实下载任务进度与状态 */
import React from 'react'
import { useApp } from '../store'
import { Icon, Empty } from '../ui'
import { DownloadTask } from '../types'

const KIND_ICON: Record<DownloadTask['kind'], string> = { game: 'gamepad', java: 'cpu', mod: 'package', pack: 'layers', asset: 'file' }

export default function Downloads() {
  const app = useApp()
  const dls = app.downloads
  const active = dls.filter(d => d.status === 'downloading')
  const done = dls.filter(d => d.status === 'done')
  const totalSpeed = active.reduce((s, d) => s + d.speedMBs, 0)

  return (
    <div>
      <div className="page-head">
        <h1>下载</h1>
        <span className="muted small">多源调度 · 断点续传 · SHA1 全量校验</span>
      </div>
      <div className="card dl-summary">
        <div className="stat"><b className="num">{active.length}</b><span>进行中</span></div>
        <div className="stat"><b className="num">{totalSpeed.toFixed(1)} MB/s</b><span>总速度</span></div>
        <div className="stat"><b className="num">{done.length}</b><span>已完成</span></div>
        <span className="grow" style={{ flex: 1 }} />
        <button className="btn quiet sm" onClick={app.clearDone} disabled={done.length === 0}><Icon name="trash" size={14} />清除已完成</button>
      </div>
      <div className="card list-card">
        {dls.length === 0 ? (
          <Empty icon="download" title="下载队列是空的" hint="安装实例、模组或整合包时，任务会出现在这里" action={<button className="btn soft sm" onClick={() => app.go('resources')}>去资源中心</button>} />
        ) : dls.map(d => (
          <div key={d.id} className="dl-row">
            <div className={`dl-kind ${d.status === 'done' ? 'done' : d.status === 'error' ? 'error' : ''}`}>
              <Icon name={d.status === 'done' ? 'check' : d.status === 'error' ? 'alert' : KIND_ICON[d.kind]} />
            </div>
            <div className="info">
              <div className="name">
                <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', maxWidth: 420 }}>{d.name}</span>
                <span className={`chip ${d.source === 'BMCLAPI' ? 'primary' : 'outline'}`}>{d.source}</span>
                {d.instanceName && <span className="chip"><Icon name="grid" size={11} />{d.instanceName}</span>}
                {d.status === 'error' && <span className="chip danger">失败</span>}
              </div>
              {d.status === 'error' ? (
                <div className="sub" style={{ color: 'var(--danger)', fontSize: '0.8rem', marginTop: 3 }}>{d.error}</div>
              ) : (
                <>
                  <div className="progress" style={{ marginTop: 6 }}><i style={{ width: `${d.progress}%` }} /></div>
                  <div className="nums">
                    <span>{d.status === 'done' ? '已完成 · 校验通过' : `${d.speedMBs.toFixed(1)} MB/s`}</span>
                    <span>{d.receivedMB != null ? `${d.receivedMB.toFixed(1)} MB 已下载 · ${Math.floor(d.progress)}%` : `${Math.floor(d.progress)}%`}</span>
                  </div>
                </>
              )}
            </div>
          </div>
        ))}
      </div>
    </div>
  )
}
