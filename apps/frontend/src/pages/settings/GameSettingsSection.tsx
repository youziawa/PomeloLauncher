/* 设置页「全局游戏设置」分栏 */
import { useEffect, useState } from 'react'
import { useApp } from '../../store/AppStore'
import { Icon, Toggle, Select, MemoryAllocator } from '../../components/Primitives'
import { IsolationMode } from '../../types'
import { pickGameFolder, isCancelledError, JavaInfo } from '../../api/desktop'
import { Row, Group, matchQ } from './shared'

interface GameSettingsSectionProps {
  q: string
  javas: JavaInfo[]
  addingJava: boolean
  scanningJava: boolean
  onPickAndAddJava: () => void
  onRescanJava: () => void
}

const BACKUP_COUNT_PRESETS = [1, 3, 5, 10, 20]

export function GameSettingsSection({
  q,
  javas,
  addingJava,
  scanningJava,
  onPickAndAddJava,
  onRescanJava,
}: GameSettingsSectionProps) {
  const app = useApp()
  const s = app.settings
  const t = app.t

  const [gJvmArgs, setGJvmArgs] = useState(s.jvmArgs)
  const [gWinW, setGWinW] = useState(String(s.windowWidth || 854))
  const [gWinH, setGWinH] = useState(String(s.windowHeight || 480))
  const [gAutoServer, setGAutoServer] = useState(s.autoServer)
  const [gCustomDir, setGCustomDir] = useState(s.customGameDir)

  useEffect(() => {
    setGJvmArgs(s.jvmArgs)
    setGWinW(String(s.windowWidth || 854))
    setGWinH(String(s.windowHeight || 480))
    setGAutoServer(s.autoServer)
    setGCustomDir(s.customGameDir)
  }, [s.jvmArgs, s.windowWidth, s.windowHeight, s.autoServer, s.customGameDir])

  const commitGlobalJvm = (showToast = false) => {
    const trimmed = gJvmArgs.trim()
    if (trimmed !== s.jvmArgs) app.setSettings({ jvmArgs: trimmed })
    if (showToast) app.toast(t('set.globalJvmSaved'), 'success')
  }

  const commitGlobalServer = (showToast = false) => {
    const trimmed = gAutoServer.trim()
    if (trimmed !== s.autoServer) app.setSettings({ autoServer: trimmed })
    if (showToast) app.toast(t('set.globalServerSaved'), 'success')
  }

  const commitGlobalCustomDir = (showToast = false) => {
    const trimmed = gCustomDir.trim()
    if (trimmed !== s.customGameDir) app.setSettings({ customGameDir: trimmed })
    if (showToast) app.toast(t('set.customGameDirSaved'), 'success')
  }

  const pickGlobalCustomDir = () => {
    pickGameFolder()
      .then(path => {
        setGCustomDir(path)
        app.setSettings({ customGameDir: path })
        app.toast(t('set.customGameDirSaved'), 'success')
      })
      .catch(e => { if (!isCancelledError(e)) app.toast(String(e), 'danger') })
  }

  const globalInstCount = app.instances.filter(i => i.usesGlobal !== false).length
  const backupCounts = BACKUP_COUNT_PRESETS.includes(s.backupMaxCount)
    ? BACKUP_COUNT_PRESETS
    : [...BACKUP_COUNT_PRESETS, s.backupMaxCount].sort((a, b) => a - b)

  return (
    <>
      <div className="global-banner" style={{ marginBottom: 18 }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10, flexWrap: 'wrap' }}>
          <div style={{ fontWeight: 700, display: 'flex', alignItems: 'center', gap: 6 }}>
            <Icon name="gamepad" size={16} />{t('set.gameScopeTitle')}
          </div>
          <span className="chip primary num">{t('set.gameUnisolatedCount', { count: globalInstCount })}</span>
        </div>
        <p className="muted small" style={{ marginTop: 4 }}>{t('set.gameScopeDesc')}</p>
      </div>

      <Group title={t('set.grpGameIsolation')}>
        <Row
          q={q}
          t={t('set.globalIso')}
          hint={
            s.isolation === 'off'
              ? t('iset.isoOffHint')
              : s.isolation === 'saves'
                ? t('iset.isoSavesHint')
                : s.isolation === 'custom'
                  ? t('iset.isoCustomHint')
                  : t('iset.isoFullHint')
          }
          ctl={
            <Select
              ariaLabel={t('set.globalIso')}
              width={260}
              value={s.isolation}
              onChange={v => app.setSettings({ isolation: v as IsolationMode })}
              options={[
                { value: 'full', label: t('iset.isoFull') },
                { value: 'off', label: t('iset.isoOff') },
                { value: 'saves', label: t('iset.isoSaves') },
                { value: 'custom', label: t('iset.isoCustom') },
              ]}
            />
          }
        />
        {s.isolation === 'custom' && (
          <Row
            q={q}
            t={t('set.customGameDir')}
            hint={t('set.customGameDirHint')}
            ctl={
              <div style={{ display: 'flex', gap: 6, width: 360 }}>
                <input
                  className="input mono"
                  style={{ flex: 1 }}
                  placeholder={t('set.customGameDirPlaceholder')}
                  value={gCustomDir}
                  onChange={e => setGCustomDir(e.target.value)}
                  onBlur={() => commitGlobalCustomDir(false)}
                  onKeyDown={e => { if (e.key === 'Enter') commitGlobalCustomDir(true) }}
                />
                <button type="button" className="btn soft sm" onClick={pickGlobalCustomDir}>
                  <Icon name="folder" size={13} />{t('set.customGameDirPick')}
                </button>
                <button type="button" className="btn ghost sm" onClick={() => commitGlobalCustomDir(true)}>
                  {t('common.save')}
                </button>
              </div>
            }
          />
        )}
      </Group>

      <Group title={t('set.grpGameRuntime')}>
        {matchQ(q, t('set.globalMem'), 'memory auto') && (
          <div className="set-row set-row-stack">
            <div className="txt" style={{ marginBottom: 8 }}>
              <div className="t">{t('set.globalMem')}</div>
              <div className="hint">{t('set.globalMemHint')}</div>
            </div>
            <MemoryAllocator
              auto={s.autoMemory}
              memoryMB={s.memory}
              sysMemory={app.sysMemory}
              onRefreshSys={app.refreshSysMemory}
              onChange={patch => app.setSettings({
                ...(patch.auto !== undefined ? { autoMemory: patch.auto } : {}),
                ...(patch.memoryMB !== undefined ? { memory: patch.memoryMB } : {}),
              })}
            />
          </div>
        )}
        <Row q={q} t={t('set.globalJava')} hint={t('set.globalJavaHint')} ctl={
          <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
            <Select ariaLabel={t('set.globalJava')} width={240} value={s.javaPath} onChange={v => app.setSettings({ javaPath: v })} options={[
              { value: '', label: t('set.globalJavaAuto') },
              ...javas.map(j => ({ value: j.path, label: `Java ${j.major} (${j.full_version})` })),
              ...(s.javaPath && !javas.some(j => j.path === s.javaPath)
                ? [{ value: s.javaPath, label: `${t('set.javaCustomTag')} · ${s.javaPath}` }]
                : []),
            ]} />
            <button type="button" className="btn soft sm" disabled={addingJava} onClick={onPickAndAddJava} title={t('set.addJava')}>
              <Icon name="folder" size={13} />{t('set.addJavaShort')}
            </button>
            <button type="button" className="iconbtn" title={t('set.rescanJava')} disabled={scanningJava} onClick={onRescanJava}>
              <Icon name="refresh" size={14} />
            </button>
          </div>
        } />
        <Row q={q} t={t('set.globalGc')} hint={t('set.globalGcHint')} ctl={
          <Select ariaLabel={t('set.globalGc')} width={200} value={s.defaultGc} onChange={v => app.setSettings({ defaultGc: v })} options={[
            { value: 'g1', label: t('set.gcG1') },
            { value: 'zgc', label: t('set.gcZgc') },
            { value: 'shenandoah', label: t('set.gcShenandoah') },
            { value: 'default', label: t('set.gcDefault') },
          ]} />
        } />
        <Row q={q} t={t('set.globalJvm')} hint={t('set.globalJvmHint')} ctl={
          <div style={{ display: 'flex', gap: 6, width: 320 }}>
            <input className="input mono" style={{ flex: 1 }} placeholder="-XX:+UseStringDeduplication"
              value={gJvmArgs}
              onChange={e => setGJvmArgs(e.target.value)}
              onBlur={() => commitGlobalJvm(false)}
              onKeyDown={e => { if (e.key === 'Enter') commitGlobalJvm(true) }} />
            <button className="btn ghost sm" onClick={() => commitGlobalJvm(true)}>{t('common.save')}</button>
          </div>
        } />
      </Group>

      <Group title={t('set.grpGameWindow')}>
        <Row q={q} t={t('set.globalWin')} hint={t('set.globalWinHint')} ctl={
          <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap', justifyContent: 'flex-end' }}>
            {([[854, 480], [1280, 720], [1600, 900], [1920, 1080]] as const).map(([w, h]) => (
              <button key={`${w}x${h}`} type="button"
                className={`chip ${s.windowWidth === w && s.windowHeight === h ? 'primary' : 'outline'} num`}
                onClick={() => { setGWinW(String(w)); setGWinH(String(h)); app.setSettings({ windowWidth: w, windowHeight: h }) }}>
                {w}×{h}
              </button>
            ))}
            <input className="input num" style={{ width: 72 }} type="number" value={gWinW} onChange={e => setGWinW(e.target.value)} />
            <span className="muted">×</span>
            <input className="input num" style={{ width: 72 }} type="number" value={gWinH} onChange={e => setGWinH(e.target.value)} />
            <button className="btn ghost sm" onClick={() => { app.setSettings({ windowWidth: Number(gWinW) || 854, windowHeight: Number(gWinH) || 480 }); app.toast(t('set.globalWinSaved'), 'success') }}>{t('common.apply')}</button>
            <Toggle checked={s.fullscreen} onChange={v => app.setSettings({ fullscreen: v })} label={t('iset.fullscreen')} />
            <span className="small">{t('iset.fullscreen')}</span>
          </div>
        } />
        <Row q={q} t={t('set.globalServer')} hint={t('set.globalServerHint')} ctl={
          <div style={{ display: 'flex', gap: 6, width: 320 }}>
            <input className="input" style={{ flex: 1 }} placeholder="mc.example.com:25565"
              value={gAutoServer}
              onChange={e => setGAutoServer(e.target.value)}
              onBlur={() => commitGlobalServer(false)}
              onKeyDown={e => { if (e.key === 'Enter') commitGlobalServer(true) }} />
            <button className="btn ghost sm" onClick={() => commitGlobalServer(true)}>{t('common.save')}</button>
          </div>
        } />
      </Group>

      <Group title={t('set.grpGameBackup')}>
        <Row
          q={q}
          t={t('set.autoBackupSaves')}
          hint={t('set.autoBackupSavesHint')}
          ctl={
            <Toggle
              checked={s.autoBackupSaves}
              onChange={v => app.setSettings({ autoBackupSaves: v })}
              label={t('set.autoBackupSaves')}
            />
          }
        />
        <Row
          q={q}
          t={t('set.backupMaxCount')}
          hint={t('set.backupMaxCountHint')}
          ctl={
            <Select
              ariaLabel={t('set.backupMaxCount')}
              width={160}
              value={String(s.backupMaxCount)}
              onChange={v => app.setSettings({ backupMaxCount: Number(v) })}
              options={backupCounts.map(count => ({
                value: String(count),
                label: t('set.backupCountUnit', { count }),
              }))}
            />
          }
        />
      </Group>
    </>
  )
}
