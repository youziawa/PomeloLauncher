/* 账户页 + 添加账户向导（微软浏览器登录 / 离线 / authlib-injector 皮肤站） */
import React, { useEffect, useState } from 'react'
import { useApp } from '../store'
import { Icon, Modal, PlayerHead, useAccountSkin } from '../ui'
import { listYggdrasilServers, msBrowserLogin, saveAccount, yggdrasilLogin, YggServer } from '../desktop'
import { Account, uid } from '../types'
import { ClassicFace, type ClassicSkin } from '../officialSkins'
import { chineseNameWarning } from '../accountName'

function AccountFace({ account }: { account: Account }) {
  const worn = useAccountSkin(account)
  return <PlayerHead name={account.kind === 'microsoft' ? account.name : undefined} skin={account.skin} texture={worn?.dataUrl} />
}

export default function Accounts() {
  const app = useApp()
  const t = app.t
  return (
    <div>
      <div className="page-head">
        <h1>{t('acc.title')}</h1>
        <span className="muted small">{t('acc.subtitle')}</span>
        <span className="spacer" />
        <button className="btn primary" onClick={() => app.openModal({ type: 'add-account' })}><Icon name="plus" />{t('acc.addBtn')}</button>
      </div>
      <div className="acc-grid">
        {app.accounts.map(a => (
          <div key={a.id} className="card acc-tile">
            <AccountFace account={a} />
            <div className="who">
              <div className="name">
                {a.name}
                {app.currentAccId === a.id && <span className="chip primary">{t('acc.currentChip')}</span>}
              </div>
              <div style={{ margin: '5px 0' }}>
                {a.kind === 'microsoft' && <span className="chip info">{t('home.accMs')}</span>}
                {a.kind === 'offline' && <span className="chip outline">{t('home.accOffline')}</span>}
                {a.kind === 'authlib' && <span className="chip primary">{t('home.accAuthlib', { server: a.server ?? '' })}</span>}
              </div>
              <div className="ops">
                <button className="btn soft sm" disabled={app.currentAccId === a.id} onClick={() => { app.setCurrentAccId(a.id); app.toast(t('acc.switchedToast', { name: a.name }), 'success') }}>{t('acc.setCurrent')}</button>
                <button className="iconbtn danger" onClick={() => app.removeAccount(a.id)} aria-label={t('acc.deleteAria')}><Icon name="trash" /></button>
              </div>
            </div>
          </div>
        ))}
        <button className="card acc-tile" style={{ cursor: 'pointer', borderStyle: 'dashed', justifyContent: 'center', color: 'var(--muted)', minHeight: 110 }}
          onClick={() => app.openModal({ type: 'add-account' })}>
          <span style={{ display: 'flex', alignItems: 'center', gap: 8 }}><Icon name="plus" />{t('acc.addBtn')}</span>
        </button>
      </div>
      <p className="muted small" style={{ marginTop: 16 }}>
        {t('acc.offlineNote')}
        <a href="https://www.minecraft.net/zh-hans/store/minecraft-java-bedrock-edition-pc" target="_blank" rel="noreferrer"> {t('acc.buyMc')}</a>
      </p>
    </div>
  )
}

export function AddAccountModal() {
  const app = useApp()
  const t = app.t
  const preset = app.modal?.type === 'add-account' ? app.modal.yggdrasil : undefined
  const [tab, setTab] = useState<'ms' | 'offline' | 'authlib'>(preset ? 'authlib' : 'ms')
  const [phase, setPhase] = useState<'idle' | 'waiting' | 'error'>('idle')
  const [msg, setMsg] = useState('')
  const [nick, setNick] = useState('')
  const [classic, setClassic] = useState<ClassicSkin>('steve')
  const [api, setApi] = useState(preset || 'https://littleskin.cn/api/yggdrasil')
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [known, setKnown] = useState<YggServer[]>([])
  useEffect(() => {
    if (tab !== 'authlib') return
    let on = true
    listYggdrasilServers().then(list => { if (on) setKnown(list) }).catch(() => {})
    return () => { on = false }
  }, [tab])
  const nickWarning = chineseNameWarning(nick)

  const start = async () => {
    setMsg('')
    setPhase('waiting')
    try {
      const r = await msBrowserLogin()
      await saveAccount({ name: r.name, uuid: r.uuid, kind: 'microsoft', access_token: r.access_token, refresh_token: r.refresh_token })
      app.refreshAccounts()
      app.setCurrentAccId(r.uuid)
      app.toast(t('acc.msSuccess', { name: r.name }), 'success')
      app.closeModal()
    } catch (e) {
      setPhase('error')
      setMsg(String(e))
    }
  }

  const submitOffline = (e: React.FormEvent) => {
    e.preventDefault()
    if (nick.trim().length < 3 || !!nickWarning) return
    app.addAccount({ id: uid('a'), name: nick.trim(), kind: 'offline', skin: classic })
    app.closeModal()
  }

  const submitAuthlib = async (e: React.FormEvent) => {
    e.preventDefault()
    if (phase === 'waiting' || !api.trim() || !email.trim() || !password) return
    setMsg('')
    setPhase('waiting')
    try {
      const r = await yggdrasilLogin(api.trim(), email.trim(), password)
      setPassword('')
      await saveAccount(r)
      app.refreshAccounts()
      app.setCurrentAccId(r.uuid)
      app.toast(t('acc.authlibSuccess', { name: r.name }), 'success')
      app.closeModal()
    } catch (err) {
      setPassword('')
      setPhase('error')
      setMsg(String(err))
    }
  }

  return (
    <Modal title={t('acc.addBtn')} onClose={app.closeModal}>
      <div className="tabs" style={{ marginBottom: 14 }}>
        <button className={`tab ${tab === 'ms' ? 'active' : ''}`} onClick={() => setTab('ms')}>{t('acc.msTab')}</button>
        <button className={`tab ${tab === 'offline' ? 'active' : ''}`} onClick={() => setTab('offline')}>{t('acc.offlineTab')}</button>
        <button className={`tab ${tab === 'authlib' ? 'active' : ''}`} onClick={() => setTab('authlib')}>{t('acc.authlibTab')}</button>
      </div>
      {tab === 'ms' && (
        <div>
          <p className="muted small" style={{ marginBottom: 12 }}>
            {t('acc.msDesc')}
          </p>
          <button className="btn primary block" disabled={phase === 'waiting'} onClick={start}>
            {phase === 'waiting' ? <><span className="spinner" />{t('acc.msWaiting')}</> : <><Icon name="shield" />{t('acc.msLoginBtn')}</>}
          </button>
          {phase === 'waiting' && <p className="small muted" style={{ marginTop: 10 }}>{t('acc.msWaitHint')}</p>}
          {phase === 'error' && <p className="small" style={{ color: 'var(--danger)', marginTop: 8 }}>{msg}</p>}
        </div>
      )}
      {tab === 'offline' && (
        <form onSubmit={submitOffline}>
          <div className="field" style={{ marginBottom: 12 }}>
            <label>{t('acc.nickLabel')}</label>
            <input className="input" value={nick} onChange={e => setNick(e.target.value)} maxLength={16} placeholder={t('acc.nickPlaceholder')} />
            <span className="hint">{t('acc.nickHint')}</span>
            {nickWarning && <span className="hint" style={{ color: 'var(--danger)' }}>{nickWarning}</span>}
          </div>
          <div className="skin-pick" role="radiogroup" aria-label={t('acc.skinAria')}>
            {(['steve', 'alex'] as const).map(s => (
              <button key={s} type="button" role="radio" aria-checked={classic === s}
                className={`skin-opt${classic === s ? ' on' : ''}`} onClick={() => setClassic(s)}>
                <ClassicFace skin={s} size={40} />
                <span>{s === 'steve' ? 'Steve' : 'Alex'}</span>
              </button>
            ))}
          </div>
          <button type="submit" className="btn primary block" disabled={nick.trim().length < 3 || !!nickWarning}>
            {t('acc.createOffline')}
          </button>
        </form>
      )}
      {tab === 'authlib' && (
        <form onSubmit={submitAuthlib}>
          <div className="field" style={{ marginBottom: 10 }}>
            <label>{t('acc.yggRoot')}</label>
            {known.length > 0 && (
              <div className="dl-tabs" style={{ marginBottom: 8 }}>
                {known.map(s => (
                  <button key={s.url} type="button" className={`chip ${api.replace(/\/$/, '') === s.url.replace(/\/$/, '') ? 'primary' : 'outline'}`}
                    onClick={() => setApi(s.url)}>{s.name}</button>
                ))}
              </div>
            )}
            <input className="input" value={api} onChange={e => setApi(e.target.value)} placeholder="https://littleskin.cn/api/yggdrasil" />
            <span className="hint">{t('acc.yggHint')}</span>
            {api.trim().startsWith('http://') && <span className="hint" style={{ color: 'var(--danger)' }}>{t('acc.yggHttpWarn')}</span>}
          </div>
          <div className="field" style={{ marginBottom: 10 }}>
            <label>{t('acc.emailLabel')}</label>
            <input className="input" value={email} onChange={e => setEmail(e.target.value)} autoComplete="username" />
          </div>
          <div className="field" style={{ marginBottom: 12 }}>
            <label>{t('acc.passwordLabel')}</label>
            <input className="input" type="password" value={password} onChange={e => setPassword(e.target.value)} autoComplete="current-password" />
          </div>
          <button type="submit" className="btn primary block" disabled={phase === 'waiting' || !api.trim() || !email.trim() || !password}>
            {phase === 'waiting' ? <><span className="spinner" />{t('acc.authlibBusy')}</> : t('acc.authlibBtn')}
          </button>
          {phase === 'error' && <p className="small" style={{ color: 'var(--danger)', marginTop: 8 }}>{msg}</p>}
        </form>
      )}
    </Modal>
  )
}
