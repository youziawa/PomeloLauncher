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
  return (
    <div>
      <div className="page-head">
        <h1>账户</h1>
        <span className="muted small">微软令牌在 Windows 凭据管理器里，外置登录不保存密码</span>
        <span className="spacer" />
        <button className="btn primary" onClick={() => app.openModal({ type: 'add-account' })}><Icon name="plus" />添加账户</button>
      </div>
      <div className="acc-grid">
        {app.accounts.map(a => (
          <div key={a.id} className="card acc-tile">
            <AccountFace account={a} />
            <div className="who">
              <div className="name">
                {a.name}
                {app.currentAccId === a.id && <span className="chip primary">当前</span>}
              </div>
              <div style={{ margin: '5px 0' }}>
                {a.kind === 'microsoft' && <span className="chip info">Microsoft 正版</span>}
                {a.kind === 'offline' && <span className="chip outline">离线账户</span>}
                {a.kind === 'authlib' && <span className="chip primary">{a.server} · 外置登录</span>}
              </div>
              <div className="ops">
                <button className="btn soft sm" disabled={app.currentAccId === a.id} onClick={() => { app.setCurrentAccId(a.id); app.toast(`已切换到「${a.name}」`, 'success') }}>设为当前</button>
                <button className="iconbtn danger" onClick={() => app.removeAccount(a.id)} aria-label="删除账户"><Icon name="trash" /></button>
              </div>
            </div>
          </div>
        ))}
        <button className="card acc-tile" style={{ cursor: 'pointer', borderStyle: 'dashed', justifyContent: 'center', color: 'var(--muted)', minHeight: 110 }}
          onClick={() => app.openModal({ type: 'add-account' })}>
          <span style={{ display: 'flex', alignItems: 'center', gap: 8 }}><Icon name="plus" />添加账户</span>
        </button>
      </div>
      <p className="muted small" style={{ marginTop: 16 }}>
        离线账户可本地游玩，但无法进入启用正版验证的服务器。
        <a href="https://www.minecraft.net/zh-hans/store/minecraft-java-bedrock-edition-pc" target="_blank" rel="noreferrer"> 购买正版 Minecraft</a>
      </p>
    </div>
  )
}

export function AddAccountModal() {
  const app = useApp()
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
      app.toast(`Microsoft 账户「${r.name}」登录成功`, 'success')
      app.closeModal()
    } catch (e) {
      setPhase('error')
      setMsg(String(e))
    }
  }

  return (
    <Modal title="添加账户" onClose={app.closeModal}>
      <div className="tabs" style={{ marginBottom: 14 }}>
        <button className={`tab ${tab === 'ms' ? 'active' : ''}`} onClick={() => setTab('ms')}>Microsoft 正版</button>
        <button className={`tab ${tab === 'offline' ? 'active' : ''}`} onClick={() => setTab('offline')}>离线账户</button>
        <button className={`tab ${tab === 'authlib' ? 'active' : ''}`} onClick={() => setTab('authlib')}>外置登录</button>
      </div>
      {tab === 'ms' && (
        <div>
          <p className="muted small" style={{ marginBottom: 12 }}>
            会弹出 Microsoft 登录窗口。用你的正版账号登录即可，不用填写客户端 ID，也不用抄设备码。
          </p>
          <button className="btn primary block" disabled={phase === 'waiting'} onClick={start}>
            {phase === 'waiting' ? <><span className="spinner" />等待登录窗口…</> : <><Icon name="shield" />登录 Microsoft 账户</>}
          </button>
          {phase === 'waiting' && <p className="small muted" style={{ marginTop: 10 }}>在弹出的窗口里完成登录。关掉那个窗口即取消。</p>}
          {phase === 'error' && <p className="small" style={{ color: 'var(--danger)', marginTop: 8 }}>{msg}</p>}
        </div>
      )}
      {tab === 'offline' && (
        <div>
          <div className="field" style={{ marginBottom: 12 }}>
            <label>游戏昵称</label>
            <input className="input" value={nick} onChange={e => setNick(e.target.value)} maxLength={16} placeholder="例如 Steve" />
            <span className="hint">离线模式无法进入启用正版验证的服务器。皮肤使用 Steve 或 Alex 的官方默认皮肤。</span>
            {nickWarning && <span className="hint" style={{ color: 'var(--danger)' }}>{nickWarning}</span>}
          </div>
          <div className="skin-pick" role="radiogroup" aria-label="默认皮肤">
            {(['steve', 'alex'] as const).map(s => (
              <button key={s} type="button" role="radio" aria-checked={classic === s}
                className={`skin-opt${classic === s ? ' on' : ''}`} onClick={() => setClassic(s)}>
                <ClassicFace skin={s} size={40} />
                <span>{s === 'steve' ? 'Steve' : 'Alex'}</span>
              </button>
            ))}
          </div>
          <button className="btn primary block" disabled={nick.trim().length < 3 || !!nickWarning}
            onClick={() => { app.addAccount({ id: uid('a'), name: nick.trim(), kind: 'offline', skin: classic }); app.closeModal() }}>
            创建离线账户
          </button>
        </div>
      )}
      {tab === 'authlib' && (
        <div>
          <div className="field" style={{ marginBottom: 10 }}>
            <label>皮肤站 API 根</label>
            {known.length > 0 && (
              <div className="dl-tabs" style={{ marginBottom: 8 }}>
                {known.map(s => (
                  <button key={s.url} type="button" className={`chip ${api.replace(/\/$/, '') === s.url.replace(/\/$/, '') ? 'primary' : 'outline'}`}
                    onClick={() => setApi(s.url)}>{s.name}</button>
                ))}
              </div>
            )}
            <input className="input" value={api} onChange={e => setApi(e.target.value)} placeholder="https://littleskin.cn/api/yggdrasil" />
            <span className="hint">可以从皮肤站仪表盘把「拖到启动器」拖进窗口，也可以直接填 Yggdrasil 根地址。密码只用于这一次登录，不会写进实例。</span>
            {api.trim().startsWith('http://') && <span className="hint" style={{ color: 'var(--danger)' }}>明文 HTTP 会把密码直接发到网络上。</span>}
          </div>
          <div className="field" style={{ marginBottom: 10 }}>
            <label>邮箱或用户名</label>
            <input className="input" value={email} onChange={e => setEmail(e.target.value)} autoComplete="username" />
          </div>
          <div className="field" style={{ marginBottom: 12 }}>
            <label>密码</label>
            <input className="input" type="password" value={password} onChange={e => setPassword(e.target.value)} autoComplete="current-password" />
          </div>
          <button className="btn primary block" disabled={phase === 'waiting' || !api.trim() || !email.trim() || !password}
            onClick={async () => {
              setMsg('')
              setPhase('waiting')
              try {
                const r = await yggdrasilLogin(api.trim(), email.trim(), password)
                setPassword('')
                await saveAccount(r)
                app.refreshAccounts()
                app.setCurrentAccId(r.uuid)
                app.toast(`外置登录「${r.name}」成功`, 'success')
                app.closeModal()
              } catch (e) {
                setPassword('')
                setPhase('error')
                setMsg(String(e))
              }
            }}>
            {phase === 'waiting' ? <><span className="spinner" />正在登录皮肤站…</> : '登录皮肤站'}
          </button>
          {phase === 'error' && <p className="small" style={{ color: 'var(--danger)', marginTop: 8 }}>{msg}</p>}
        </div>
      )}
    </Modal>
  )
}
