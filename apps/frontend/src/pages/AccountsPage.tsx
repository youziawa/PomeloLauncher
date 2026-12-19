/* 账户页 + 添加账户向导（微软浏览器登录 / 离线 / authlib-injector 皮肤站） */
import React, { useEffect, useState } from 'react'
import { useAccounts, useSettings, useUi } from '../store/AppStore'
import { Icon, Modal, PlayerHead, Skin3D, invalidateAccountSkin, useAccountSkin } from '../components/Primitives'
import {
  listYggdrasilServers, msBrowserLogin, saveAccount, yggdrasilLogin, YggServer,
  getMsProfileAssets, uploadMsSkin, resetMsSkin, setMsCape, MsProfileAssets,
  diagnoseMsaNetwork, MsaNetworkDiagnosis, openExternalUrl, isCancelledError,
} from '../api/desktop'
import { Account, uid } from '../types'
import { ClassicFace, type ClassicSkin } from '../components/SkinAssets'
import { chineseNameWarning } from '../utils/accountName'

function AccountFace({ account }: { account: Account }) {
  const worn = useAccountSkin(account)
  return <PlayerHead name={account.kind === 'microsoft' ? account.name : undefined} skin={account.skin} texture={worn?.dataUrl} />
}

export default function Accounts() {
  const ui = useUi()
  const { t } = useSettings()
  const accCtx = useAccounts()
  const app = { ...ui, ...accCtx, t }
  const [skinAcc, setSkinAcc] = useState<Account | null>(null)
  const [confirmRemoveLastMs, setConfirmRemoveLastMs] = useState<Account | null>(null)
  const msCount = app.accounts.filter(a => a.kind === 'microsoft').length
  const handleRemove = (a: Account) => {
    if (a.kind === 'microsoft' && msCount <= 1) {
      setConfirmRemoveLastMs(a)
      return
    }
    app.removeAccount(a.id)
  }
  return (
    <div>
      <div className="page-head">
        <h1>{t('acc.title')}</h1>
        <span className="spacer" />
        <button className="btn primary" onClick={() => app.openModal({ type: 'add-account' })}><Icon name="plus" />{t('acc.addBtn')}</button>
      </div>
      {!app.hasVerifiedMsa && (
        <div className="card pad" style={{ marginBottom: 14, borderColor: 'var(--warning)', background: 'var(--warning-soft)', display: 'flex', alignItems: 'center', gap: 12, flexWrap: 'wrap' }}>
          <Icon name="shield" size={18} />
          <div className="grow" style={{ minWidth: 220 }}>
            <div style={{ fontWeight: 700, fontSize: '0.92rem' }}>{t('eula.bannerTitle')}</div>
            <div className="muted small" style={{ marginTop: 2 }}>{t('eula.bannerDesc')}</div>
          </div>
          <button type="button" className="btn primary sm" onClick={() => app.openModal({ type: 'add-account' })}>
            <Icon name="shield" size={13} />{t('eula.goVerifyBtn')}
          </button>
        </div>
      )}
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
                {a.kind === 'microsoft' && (
                  <button className="btn ghost sm" onClick={() => setSkinAcc(a)}>
                    <Icon name="user" size={13} />{t('acc.skinManage')}
                  </button>
                )}
                <button className="iconbtn danger" onClick={() => handleRemove(a)} aria-label={t('acc.deleteAria')}><Icon name="trash" /></button>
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
        <button
          type="button"
          className="btn quiet sm"
          style={{ display: 'inline', padding: '0 4px', height: 'auto', textDecoration: 'underline', verticalAlign: 'baseline' }}
          onClick={() => void openExternalUrl('https://www.minecraft.net/store/minecraft-java-bedrock-edition-pc').catch(e => app.toast(String(e), 'danger'))}
        >
          {t('acc.buyMc')}
        </button>
      </p>
      {skinAcc && <SkinCapeModal account={skinAcc} onClose={() => setSkinAcc(null)} />}
      {confirmRemoveLastMs && (
        <Modal
          title={t('eula.removeLastTitle')}
          onClose={() => setConfirmRemoveLastMs(null)}
          footer={<>
            <button type="button" className="btn ghost" onClick={() => setConfirmRemoveLastMs(null)}>{t('common.cancel')}</button>
            <button type="button" className="btn danger" onClick={() => {
              const target = confirmRemoveLastMs
              setConfirmRemoveLastMs(null)
              app.removeAccount(target.id)
            }}>{t('eula.removeLastConfirm')}</button>
          </>}
        >
          <p className="small" style={{ marginTop: 0 }}>{t('eula.removeLastDesc', { name: confirmRemoveLastMs.name })}</p>
        </Modal>
      )}
    </div>
  )
}

function SkinCapeModal({ account, onClose }: { account: Account; onClose: () => void }) {
  const ui = useUi()
  const { t } = useSettings()
  const app = { ...ui, t }
  const [assets, setAssets] = useState<MsProfileAssets | null>(null)
  const [variant, setVariant] = useState<'classic' | 'slim'>('classic')
  const [loading, setLoading] = useState(true)
  const [busyAction, setBusyAction] = useState<'upload' | 'reset' | 'cape' | null>(null)
  const [err, setErr] = useState('')
  const busy = busyAction !== null

  const syncSkin = (next: MsProfileAssets) => {
    setAssets(next)
    setVariant(next.skin_variant)
    if (next.skin_data_url) {
      invalidateAccountSkin(account.id, { dataUrl: next.skin_data_url, slim: next.skin_variant === 'slim' })
    } else {
      invalidateAccountSkin(account.id)
    }
  }

  const loadAssets = () => {
    setLoading(true)
    setErr('')
    setAssets(null)
    getMsProfileAssets(account.id)
      .then(res => syncSkin(res))
      .catch(e => setErr(String(e)))
      .finally(() => setLoading(false))
  }

  useEffect(() => {
    let alive = true
    setLoading(true)
    setErr('')
    setAssets(null)
    getMsProfileAssets(account.id)
      .then(res => { if (alive) syncSkin(res) })
      .catch(e => { if (alive) setErr(String(e)) })
      .finally(() => { if (alive) setLoading(false) })
    return () => { alive = false }
  }, [account.id])

  const doUpload = async () => {
    setBusyAction('upload')
    setErr('')
    try {
      const next = await uploadMsSkin(account.id, variant)
      syncSkin(next)
      app.toast(t('acc.skinUpdated'), 'success')
    } catch (e) {
      if (!isCancelledError(e)) setErr(String(e))
    } finally {
      setBusyAction(null)
    }
  }

  const doReset = async () => {
    setBusyAction('reset')
    setErr('')
    try {
      const next = await resetMsSkin(account.id)
      syncSkin(next)
      app.toast(t('acc.skinResetDone'), 'success')
    } catch (e) {
      setErr(String(e))
    } finally {
      setBusyAction(null)
    }
  }

  const doCape = async (capeId?: string) => {
    setBusyAction('cape')
    setErr('')
    try {
      const next = await setMsCape(account.id, capeId)
      syncSkin(next)
      app.toast(t('acc.capeUpdated'), 'success')
    } catch (e) {
      setErr(String(e))
    } finally {
      setBusyAction(null)
    }
  }

  return (
    <Modal title={t('acc.skinModalTitle', { name: account.name })} onClose={onClose}
      footer={<button className="btn ghost" onClick={onClose}>{t('common.close')}</button>}>
      {loading ? (
        <p className="muted small">{t('acc.skinLoading')}</p>
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
          <div style={{ display: 'flex', gap: 16, alignItems: 'center', flexWrap: 'wrap' }}>
            <Skin3D
              skin={variant === 'slim' ? 'alex' : 'steve'}
              name={account.name}
              texture={assets?.skin_data_url}
              slim={variant === 'slim'}
              width={130}
              height={180}
            />
            <div style={{ flex: 1, minWidth: 200, display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div>
                <div className="small muted" style={{ marginBottom: 6 }}>{t('acc.skinVariant')}</div>
                <div className="dl-tabs">
                  <button type="button" className={`chip ${variant === 'classic' ? 'primary' : 'outline'}`} onClick={() => setVariant('classic')}>{t('acc.skinClassic')}</button>
                  <button type="button" className={`chip ${variant === 'slim' ? 'primary' : 'outline'}`} onClick={() => setVariant('slim')}>{t('acc.skinSlim')}</button>
                </div>
              </div>
              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                <button className="btn primary sm" disabled={busy} onClick={doUpload}>
                  <Icon name="upload" size={14} />{busyAction === 'upload' ? t('acc.skinUploading') : t('acc.skinUploadBtn')}
                </button>
                <button className="btn soft sm" disabled={busy} onClick={doReset}>
                  {t('acc.skinResetBtn')}
                </button>
              </div>
              <span className="hint">{t('acc.skinUploadHint')}</span>
            </div>
          </div>

          <div style={{ borderTop: '1px solid var(--border)', paddingTop: 12 }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 8 }}>
              <b style={{ fontSize: '0.9rem' }}>{t('acc.capeTitle')}</b>
              {assets && assets.capes.some(c => c.active) && (
                <button className="btn quiet sm" disabled={busy} onClick={() => void doCape(undefined)}>
                  {t('acc.capeHide')}
                </button>
              )}
            </div>
            {!assets || assets.capes.length === 0 ? (
              <p className="muted small" style={{ margin: 0 }}>{t('acc.capeEmpty')}</p>
            ) : (
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(130px, 1fr))', gap: 8 }}>
                {assets.capes.map(c => (
                  <div
                    key={c.id}
                    style={{
                      padding: 8,
                      borderRadius: 10,
                      border: `1px solid ${c.active ? 'var(--primary)' : 'var(--border)'}`,
                      background: 'var(--surface-soft)',
                      display: 'flex',
                      flexDirection: 'column',
                      alignItems: 'center',
                      gap: 6,
                    }}
                  >
                    {c.data_url && (
                      <img src={c.data_url} alt={c.alias} style={{ width: 64, height: 32, imageRendering: 'pixelated', objectFit: 'contain' }} />
                    )}
                    <span className="small" style={{ fontWeight: 600, textAlign: 'center' }}>{c.alias || c.id.slice(0, 8)}</span>
                    <button
                      className={`btn ${c.active ? 'primary' : 'soft'} sm`}
                      disabled={busy || c.active}
                      onClick={() => void doCape(c.id)}
                    >
                      {c.active ? t('acc.capeActive') : t('acc.capeEquip')}
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
          {err && (
            <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
              <p className="small" style={{ color: 'var(--danger)', margin: 0, flex: 1 }}>{err}</p>
              {!assets && (
                <button className="btn soft sm" onClick={loadAssets}>{t('dl.retry')}</button>
              )}
            </div>
          )}
        </div>
      )}
    </Modal>
  )
}

export function AddAccountModal() {
  const ui = useUi()
  const { t } = useSettings()
  const accCtx = useAccounts()
  const app = { ...ui, ...accCtx, t }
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
  const [diagBusy, setDiagBusy] = useState(false)
  const [diagRes, setDiagRes] = useState<MsaNetworkDiagnosis | null>(null)

  const runDiag = async () => {
    setDiagBusy(true)
    try {
      setDiagRes(await diagnoseMsaNetwork())
    } catch (e) {
      app.toast(String(e), 'danger')
    } finally {
      setDiagBusy(false)
    }
  }

  const switchTab = (next: 'ms' | 'offline' | 'authlib') => {
    setTab(next)
    if (phase !== 'waiting') {
      setPhase('idle')
      setMsg('')
    }
  }

  const msErrorHint = (() => {
    if (!msg) return null
    const lower = msg.toLowerCase()
    if (lower.includes('尚未购买') || lower.includes('404')) return t('acc.diagHintNotOwned')
    if (lower.includes('xbox') || lower.includes('xsts') || lower.includes('未成年') || lower.includes('成人')) return t('acc.diagHintXbox')
    if (lower.includes('timed out') || lower.includes('timeout') || lower.includes('connect') || lower.includes('dns') || lower.includes('network') || lower.includes('proxy') || lower.includes('tls')) {
      return t('acc.diagHintNet')
    }
    return null
  })()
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
        <button className={`tab ${tab === 'ms' ? 'active' : ''}`} onClick={() => switchTab('ms')}>{t('acc.msTab')}</button>
        <button className={`tab ${tab === 'offline' ? 'active' : ''}`} onClick={() => switchTab('offline')}>
          {t('acc.offlineTab')}{!app.hasVerifiedMsa ? t('eula.tabLockedSuffix') : ''}
        </button>
        <button className={`tab ${tab === 'authlib' ? 'active' : ''}`} onClick={() => switchTab('authlib')}>
          {t('acc.authlibTab')}{!app.hasVerifiedMsa ? t('eula.tabLockedSuffix') : ''}
        </button>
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
          {phase === 'error' && (
            <div style={{ marginTop: 10, padding: 10, borderRadius: 10, border: '1px solid var(--danger)', background: 'var(--surface-soft)' }}>
              <p className="small" style={{ color: 'var(--danger)', margin: 0 }}>{msg}</p>
              {msErrorHint && <p className="small muted" style={{ margin: '6px 0 0' }}>{msErrorHint}</p>}
            </div>
          )}
          <div style={{ display: 'flex', gap: 8, marginTop: 12, flexWrap: 'wrap' }}>
            <button type="button" className="btn soft sm" disabled={diagBusy} onClick={runDiag}>
              <Icon name="zap" size={13} />{diagBusy ? t('acc.diagRunning') : t('acc.diagBtn')}
            </button>
            <button type="button" className="btn quiet sm" onClick={() => { app.closeModal(); app.openNetworkSettings() }}>
              <Icon name="globe" size={13} />{t('acc.diagOpenNet')}
            </button>
          </div>
          {diagRes && (
            <div style={{ marginTop: 10, padding: 10, borderRadius: 10, border: '1px solid var(--border)', background: 'var(--surface-soft)' }}>
              <div className="small" style={{ fontWeight: 700, color: diagRes.ok ? 'var(--primary)' : 'var(--warning)' }}>
                {diagRes.summary}
              </div>
              <p className="small muted" style={{ margin: '4px 0 8px' }}>{diagRes.suggestion}</p>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                {diagRes.probes.map(p => (
                  <div key={p.host} className="small" style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                    <span style={{ color: p.ok ? 'var(--primary)' : 'var(--danger)', fontWeight: 700, flex: 'none' }}>{p.ok ? '●' : '✕'}</span>
                    <span className="mono" style={{ flex: 'none' }}>{p.host}</span>
                    <span className="spacer" />
                    <span
                      className="muted num"
                      title={p.error || undefined}
                      style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', maxWidth: 210 }}
                    >
                      {p.ok ? `${p.latency_ms ?? 0} ms` : (p.error || 'FAIL')}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>
      )}
      {tab === 'offline' && (!app.hasVerifiedMsa ? (
        <div className="card pad" style={{ background: 'var(--surface-soft)', display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ fontWeight: 700, display: 'flex', alignItems: 'center', gap: 6 }}>
            <Icon name="shield" size={16} />{t('eula.lockCardTitle')}
          </div>
          <p className="small muted" style={{ margin: 0 }}>{t('eula.lockCardDesc')}</p>
          <button type="button" className="btn primary block" onClick={() => switchTab('ms')}>
            <Icon name="shield" size={14} />{t('eula.switchToMsBtn')}
          </button>
        </div>
      ) : (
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
      ))}
      {tab === 'authlib' && (!app.hasVerifiedMsa ? (
        <div className="card pad" style={{ background: 'var(--surface-soft)', display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ fontWeight: 700, display: 'flex', alignItems: 'center', gap: 6 }}>
            <Icon name="shield" size={16} />{t('eula.lockCardTitle')}
          </div>
          <p className="small muted" style={{ margin: 0 }}>{t('eula.lockCardDesc')}</p>
          <button type="button" className="btn primary block" onClick={() => switchTab('ms')}>
            <Icon name="shield" size={14} />{t('eula.switchToMsBtn')}
          </button>
        </div>
      ) : (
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
      ))}
    </Modal>
  )
}
