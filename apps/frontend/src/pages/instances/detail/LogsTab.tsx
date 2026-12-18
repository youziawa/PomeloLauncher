/* Tab 7: 实时与历史日志查看 */
import React, { useEffect, useMemo, useRef, useState } from 'react'
import { useApp } from '../../../store/AppStore'
import { Icon } from '../../../components/Primitives'
import { readLog } from '../../../api/desktop'

export function LogsTab({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const [diskText, setDiskText] = useState('')
  const [err, setErr] = useState('')
  const [q, setQ] = useState('')
  const [level, setLevel] = useState<'ALL' | 'ERROR' | 'WARN' | 'INFO'>('ALL')
  const [autoScroll, setAutoScroll] = useState(true)
  const boxRef = useRef<HTMLDivElement>(null)

  const load = () => {
    readLog(id, 500)
      .then(tx => { setDiskText(tx); setErr('') })
      .catch(e => setErr(String(e)))
  }
  useEffect(() => { load() }, [id])

  const live = app.liveLogs[id] ?? []
  const combinedLines = useMemo(() => {
    const base = diskText ? diskText.split(/\r?\n/) : []
    return live.length > 0 ? [...base, ...live] : base
  }, [diskText, live])

  const shown = useMemo(() => {
    const lq = q.trim().toLowerCase()
    return combinedLines.filter(line => {
      if (lq && !line.toLowerCase().includes(lq)) return false
      if (level === 'ERROR') return line.includes('/ERROR]') || line.includes('/FATAL]') || line.includes('Exception')
      if (level === 'WARN') return line.includes('/WARN]')
      if (level === 'INFO') return line.includes('/INFO]')
      return true
    })
  }, [combinedLines, q, level])

  useEffect(() => {
    if (autoScroll && boxRef.current) {
      boxRef.current.scrollTop = boxRef.current.scrollHeight
    }
  }, [shown.length, autoScroll])

  const lineClass = (line: string) => {
    if (line.includes('/FATAL]')) return 'logline FATAL'
    if (line.includes('/ERROR]') || line.includes('Exception')) return 'logline ERROR'
    if (line.includes('/WARN]')) return 'logline WARN'
    if (line.includes('/INFO]')) return 'logline INFO'
    return 'logline'
  }

  return (
    <div>
      <div className="toolbar">
        <span className="search-wrap">
          <Icon name="search" />
          <input className="input" style={{ width: 180 }} placeholder={t('log.searchPlaceholder')} value={q} onChange={e => setQ(e.target.value)} />
        </span>
        <div className="filter-chips">
          {(['ALL', 'ERROR', 'WARN', 'INFO'] as const).map(lv => (
            <button key={lv} type="button" className={`filter-chip ${level === lv ? 'active' : ''}`} onClick={() => setLevel(lv)}>
              {lv === 'ALL' ? t('common.all') : lv}
            </button>
          ))}
        </div>
        <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontSize: '0.82rem', color: 'var(--muted)' }}>
          <input type="checkbox" checked={autoScroll} onChange={e => setAutoScroll(e.target.checked)} />
          {t('log.autoScroll')}
        </label>
        <span className="grow" />
        <button className="btn ghost sm" onClick={load}><Icon name="refresh" size={13} />{t('common.refresh')}</button>
        <button className="btn ghost sm" onClick={() => { navigator.clipboard?.writeText(shown.join('\n')); app.toast(t('log.copied'), 'success') }}><Icon name="copy" size={13} />{t('log.copy')}</button>
        <button className="btn soft sm" onClick={() => app.exportHelp(id)}><Icon name="download" size={13} />{t('log.exportHelp')}</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="logview" ref={boxRef}>
          {shown.length === 0
            ? <span className="muted">{t('log.empty')}</span>
            : shown.map((line, i) => <div key={i} className={lineClass(line)}>{line}</div>)}
        </div>
      )}
    </div>
  )
}
