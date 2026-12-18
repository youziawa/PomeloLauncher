/* Tab 5: 服务器管理 */
import React, { useState } from 'react'
import { useApp } from '../../../store/AppStore'
import { Icon, Empty, PingChip } from '../../../components/Primitives'
import { addGameServer, removeGameServer, probeGameServer } from '../../../api/desktop'
import { useContent } from '../shared'

export function ServersTab({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const { data, err, reload } = useContent(id)
  const [name, setName] = useState('')
  const [address, setAddress] = useState('')
  const [pings, setPings] = useState<Record<string, number | 'probing' | 'err'>>({})
  const servers = data?.servers ?? []
  const add = () => {
    addGameServer(id, name.trim() || address.trim(), address.trim())
      .then(() => { setName(''); setAddress(''); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }
  const probe = (ip: string) => {
    setPings(p => ({ ...p, [ip]: 'probing' }))
    probeGameServer(ip)
      .then(ms => setPings(p => ({ ...p, [ip]: ms })))
      .catch(() => setPings(p => ({ ...p, [ip]: 'err' })))
  }
  return (
    <div>
      <div className="toolbar">
        <span className="muted small num">{t('srv.countHint', { count: servers.length })}</span>
        <span className="grow" />
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />{t('common.refresh')}</button>
      </div>
      <div className="card pad" style={{ marginBottom: 12, display: 'flex', gap: 8, flexWrap: 'wrap' }}>
        <input className="input" style={{ width: 160 }} placeholder={t('srv.namePlaceholder')} value={name} onChange={e => setName(e.target.value)} />
        <input className="input" style={{ width: 220 }} placeholder={t('srv.addrPlaceholder')} value={address} onChange={e => setAddress(e.target.value)} />
        <button className="btn soft sm" disabled={!address.trim()} onClick={add}><Icon name="plus" size={13} />{t('common.add')}</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {servers.length === 0 ? <Empty icon="globe" title={t('srv.empty')} hint={t('srv.emptyHint')} /> : servers.map(s => {
            const p = pings[s.ip]
            return (
              <div key={s.ip + s.name} className="row">
                <div className="grow">
                  <div className="mod-name">
                    <span className="title">{s.name}</span>
                    {typeof p === 'number' && <PingChip ping={p} />}
                    {p === 'probing' && <span className="chip outline">{t('srv.probing')}</span>}
                    {p === 'err' && <span className="chip danger">{t('srv.err')}</span>}
                  </div>
                  <div className="mod-meta"><span className="mono">{s.ip}</span></div>
                </div>
                <button className="btn soft sm" onClick={() => app.startLaunch(id, s.ip)} title={t('srv.directTip')}>
                  <Icon name="play" size={13} />{t('srv.directLaunch')}
                </button>
                <button className="btn ghost sm" onClick={() => probe(s.ip)}>{t('srv.ping')}</button>
                <button className="iconbtn danger" onClick={() => removeGameServer(id, s.ip).then(reload).catch(e => app.toast(String(e), 'danger'))} aria-label={`${t('common.delete')} ${s.name}`}><Icon name="trash" /></button>
              </div>
            )
          })}
        </div>
      )}
    </div>
  )
}
