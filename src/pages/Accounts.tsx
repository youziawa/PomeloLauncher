/* 账户页 + 添加账户向导（微软浏览器登录 / 离线 / authlib-injector 皮肤站） */
import React, { useState } from 'react'
import { useApp } from '../store'
import { Icon, SkinHead, Modal, PlayerHead } from '../ui'
import { msBrowserLogin, saveAccount } from '../desktop'
import { uid } from '../mock'
import { ClassicFace, type ClassicSkin } from '../officialSkins'
import { chineseNameWarning } from '../accountName'

export default function Accounts() {
  const app = useApp()
  return (
    <div>
      <div className="page-head">
        <h1>账户</h1>
        <span className="muted small">账户保存在本机数据目录</span>
        <span className="spacer" />
        <button className="btn primary" onClick={() => app.openModal({ type: 'add-account' })}><Icon name="plus" />添加账户</button>
      </div>
      <div className="acc-grid">
        {app.accounts.map(a => (
          <div key={a.id} className="card acc-tile">
            <PlayerHead name={a.kind === 'microsoft' ? a.name : undefined} skin={a.skin} />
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

/* 桌面版添加账户：Microsoft 浏览器登录 / 离线 */
function DesktopAddAccount() {
  const app = useApp()
  const [tab, setTab] = useState<'ms' | 'offline'>('ms')
  const [phase, setPhase] = useState<'idle' | 'waiting' | 'error'>('idle')
  const [msg, setMsg] = useState('')
  const [nick, setNick] = useState('')
  const [classic, setClassic] = useState<ClassicSkin>('steve')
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
    </Modal>
  )
}

export function AddAccountModal() {
  return <DesktopAddAccount />
}
