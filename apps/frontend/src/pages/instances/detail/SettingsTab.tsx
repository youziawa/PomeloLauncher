/* Tab 8: 实例设置与整合包更新 */
import React, { useEffect, useMemo, useRef, useState } from 'react'
import { useApp } from '../../../store/AppStore'
import { Icon, Toggle, Select, MemoryAllocator } from '../../../components/Primitives'
import { formatInstanceNameError, validateInstanceName } from '../../../utils/instanceName'
import {
  pickGameFolder, listJava, pickAndAddJava, checkModpackUpdate, isCancelledError,
  ModpackUpdateInfo, JavaInfo,
} from '../../../api/desktop'
import { TagColor, IsolationMode, TAG_COLORS, tagColorLabel, isolationLabel } from '../../../types'
import { recommendedJavaMajor, javaCompatLabel } from '../shared'
import { SettingsLifecycleSection } from './SettingsLifecycleSection'

export function SettingsTab({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const inst = app.instances.find(i => i.id === id)!
  const [nameInput, setNameInput] = useState(inst.name)
  const [jvmArgs, setJvmArgs] = useState(inst.jvmArgs ?? '')
  const [winW, setWinW] = useState(inst.windowWidth ? String(inst.windowWidth) : '')
  const [winH, setWinH] = useState(inst.windowHeight ? String(inst.windowHeight) : '')
  const [autoServer, setAutoServer] = useState(inst.autoServer ?? '')
  const [customDir, setCustomDir] = useState(inst.customGameDir ?? '')
  const [javas, setJavas] = useState<JavaInfo[]>([])
  const [addingJava, setAddingJava] = useState(false)
  const [mpChecking, setMpChecking] = useState(false)
  const [mpUpdate, setMpUpdate] = useState<ModpackUpdateInfo | null>(null)
  const mpReqIdRef = useRef(id)
  mpReqIdRef.current = id
  const mpUpdating = app.downloads.some(
    d => d.id.startsWith(`mp-update-${id}-`) && (d.status === 'downloading' || d.status === 'paused'),
  )

  useEffect(() => {
    setMpUpdate(null)
  }, [inst.id, inst.modpack?.version_id, inst.modpack?.curse_file_id])

  const checkPackUpdate = () => {
    const reqId = id
    setMpChecking(true)
    checkModpackUpdate(reqId)
      .then(res => {
        if (mpReqIdRef.current !== reqId) return
        setMpUpdate(res)
        if (!res.has_update) app.toast(t('mp.upToDate'), 'success')
      })
      .catch(e => {
        if (mpReqIdRef.current === reqId) app.toast(String(e), 'danger')
      })
      .finally(() => {
        if (mpReqIdRef.current === reqId) setMpChecking(false)
      })
  }

  useEffect(() => {
    setNameInput(inst.name)
    setJvmArgs(inst.jvmArgs ?? '')
    setWinW(inst.windowWidth ? String(inst.windowWidth) : '')
    setWinH(inst.windowHeight ? String(inst.windowHeight) : '')
    setAutoServer(inst.autoServer ?? '')
    setCustomDir(inst.customGameDir ?? '')
  }, [inst.id, inst.loader, inst.loaderVersion])

  useEffect(() => {
    listJava().then(setJavas).catch(() => {})
  }, [])

  const javaOpts = useMemo(() => {
    const opts = [
      { value: '', label: t('iset.javaAuto') },
      ...javas.map(j => ({
        value: j.path,
        label: `Java ${j.major} (${j.full_version})${javaCompatLabel(j.major, inst.mcVersion)}`,
      })),
    ]
    if (inst.javaPath && !javas.some(j => j.path === inst.javaPath)) {
      opts.push({ value: inst.javaPath, label: `${t('set.javaCustomTag')} · ${inst.javaPath}` })
    }
    return opts
  }, [javas, inst.mcVersion, inst.javaPath, app.locale])

  const doPickInstanceJava = () => {
    if (addingJava) return
    setAddingJava(true)
    pickAndAddJava()
      .then(res => {
        setJavas(res.runtimes)
        app.updateInstance(id, { javaPath: res.added.path })
        app.toast(t('set.javaAddedToast', { ver: `${res.added.major} (${res.added.full_version})` }), 'success')
      })
      .catch(e => {
        if (!isCancelledError(e)) app.toast(t('set.javaAddFail', { err: String(e) }), 'danger')
      })
      .finally(() => setAddingJava(false))
  }

  const renameValidation = useMemo(
    () => (nameInput.trim() === inst.name ? null : validateInstanceName(nameInput, app.instances, { excludeId: id, activeDownloads: app.downloads })),
    [nameInput, inst.name, app.instances, id, app.downloads],
  )
  const renameErrorText = nameInput.trim() !== inst.name ? formatInstanceNameError(renameValidation, t) : null

  const saveName = () => {
    const trimmed = nameInput.trim()
    if (!trimmed || trimmed === inst.name || renameValidation) return
    app.renameInstance(id, trimmed)
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {inst.modpack && (
        <div className="card pad" style={{ maxWidth: 680 }}>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
            <div>
              <div style={{ fontWeight: 700, display: 'flex', alignItems: 'center', gap: 6 }}>
                <Icon name="layers" size={16} />{t('mp.title')}
              </div>
              <div className="muted small" style={{ marginTop: 2 }}>
                {t('mp.source', {
                  source: inst.modpack.source === 'curseforge' ? 'CurseForge' : 'Modrinth',
                  ver: inst.modpack.version_number || inst.modpack.version_id || (inst.modpack.curse_file_id ? String(inst.modpack.curse_file_id) : '-'),
                })}
              </div>
            </div>
            <button className="btn soft sm" disabled={mpChecking || mpUpdating} onClick={checkPackUpdate}>
              <Icon name="refresh" size={13} />{mpChecking ? t('mp.checking') : t('mp.checkBtn')}
            </button>
          </div>
          {mpUpdate && (
            <div style={{ marginTop: 10, paddingTop: 10, borderTop: '1px solid var(--border)', display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
              {mpUpdate.has_update ? (
                <>
                  <span className="small" style={{ fontWeight: 600, color: 'var(--primary)' }}>
                    {t('mp.found', { ver: mpUpdate.latest_version, date: mpUpdate.published_at || '-' })}
                  </span>
                  <span className="spacer" />
                  <button className="btn primary sm" disabled={mpUpdating} onClick={() => app.updateInstanceModpack(id, mpUpdate)}>
                    <Icon name="download" size={13} />{mpUpdating ? t('mp.updating') : t('mp.updateBtn')}
                  </button>
                </>
              ) : (
                <span className="small muted">{t('mp.upToDate')}</span>
              )}
            </div>
          )}
        </div>
      )}
      <div className="card pad settings-form" style={{ maxWidth: 680 }}>
        <div className="field">
          <label>{t('iset.nameAndTag')}</label>
          <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
            <input
              className="input"
              style={{ width: 220, ...(renameErrorText ? { borderColor: 'var(--danger)' } : {}) }}
              aria-invalid={!!renameErrorText}
              value={nameInput}
              onChange={e => setNameInput(e.target.value)}
            />
            <button className="btn soft sm" disabled={!nameInput.trim() || nameInput.trim() === inst.name || !!renameValidation} onClick={saveName}>{t('iset.rename')}</button>
            <button type="button" className="btn ghost sm" onClick={() => app.updateInstance(id, { favorite: !inst.favorite })}>
              <Icon name="star" size={14} />{inst.favorite ? t('iset.favorited') : t('iset.fav')}
            </button>
          </div>
          {renameErrorText && (
            <span className="hint" role="alert" style={{ color: 'var(--danger)' }}>{renameErrorText}</span>
          )}
          <div className="tag-picker" style={{ marginTop: 6 }}>
            {(Object.keys(TAG_COLORS) as TagColor[]).map(tk => (
              <button key={tk} type="button" className={`tag-opt ${inst.tag === tk ? 'active' : ''}`}
                style={{ background: TAG_COLORS[tk].hex }}
                title={tagColorLabel(tk)}
                aria-label={t('tag.label', { label: tagColorLabel(tk) })}
                onClick={() => app.updateInstance(id, { tag: tk })} />
            ))}
            {inst.tag && (
              <button type="button" className="tag-opt clear" onClick={() => app.updateInstance(id, { tag: undefined })}>{t('iset.clearTag')}</button>
            )}
          </div>
        </div>

        <div className="field">
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
            <label>{t('iset.scopeLabel')}</label>
            <div className="segmented">
              <button type="button" className={inst.usesGlobal ? 'active' : ''} onClick={() => app.updateInstance(id, { usesGlobal: true })}>
                {t('iset.useGlobal')}
              </button>
              <button type="button" className={!inst.usesGlobal ? 'active' : ''} onClick={() => app.updateInstance(id, { usesGlobal: false })}>
                {t('iset.useSpecific')}
              </button>
            </div>
          </div>
          <span className="hint">{inst.usesGlobal ? t('iset.useGlobalHint') : t('iset.useSpecificHint')}</span>
        </div>

        {inst.usesGlobal ? (() => {
          const eff = app.resolveInstanceDisplay(inst)
          return (
            <div className="global-banner">
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
                <div style={{ fontWeight: 700, display: 'flex', alignItems: 'center', gap: 6 }}>
                  <Icon name="globe" size={16} />{t('iset.globalBannerTitle')}
                </div>
                <div style={{ display: 'flex', gap: 8 }}>
                  <button type="button" className="btn primary sm" onClick={app.openGlobalLaunchSettings}>{t('iset.editGlobal')}</button>
                  <button type="button" className="btn soft sm" onClick={() => app.updateInstance(id, { usesGlobal: false })}>{t('iset.enableSpecific')}</button>
                </div>
              </div>
              <div className="chips">
                <span className="chip primary">{isolationLabel(eff.effectiveIsolation)}</span>
                <span className="chip outline">{eff.javaLabel}</span>
                <span className="chip outline num">
                  {t('iset.globalMemChip', {
                    auto: eff.autoMemory ? `${t('mem.smartRec')} ` : '',
                    gib: (eff.memoryMB / 1024).toFixed(2),
                    mib: eff.memoryMB,
                  })}
                </span>
                <span className="chip outline">GC: {eff.gc.toUpperCase()}</span>
                <span className="chip outline num">
                  {t('iset.globalWinChip', {
                    val: app.settings.fullscreen ? t('iset.fullscreen') : `${app.settings.windowWidth}×${app.settings.windowHeight}`,
                  })}
                </span>
              </div>
            </div>
          )
        })() : (
          <>
            <div className="field">
              <label>{t('iset.isolationLabel')}</label>
              <Select ariaLabel={t('iset.isolationLabel')} width={280} value={inst.isolation} onChange={v => app.updateInstance(id, { isolation: v as IsolationMode })} options={[
                { value: 'full', label: t('iset.isoFull') },
                { value: 'off', label: t('iset.isoOff') },
                { value: 'saves', label: t('iset.isoSaves') },
                { value: 'custom', label: t('iset.isoCustom') },
              ]} />
              <span className="hint">
                {inst.isolation === 'off' && t('iset.isoOffHint')}
                {inst.isolation === 'saves' && t('iset.isoSavesHint')}
                {inst.isolation === 'custom' && t('iset.isoCustomHint')}
                {inst.isolation === 'full' && t('iset.isoFullHint')}
              </span>
              {inst.isolation === 'custom' && (
                <div style={{ display: 'flex', gap: 8, marginTop: 8 }}>
                  <input
                    className="input mono"
                    style={{ flex: 1 }}
                    placeholder={t('set.customGameDirPlaceholder')}
                    value={customDir}
                    onChange={e => setCustomDir(e.target.value)}
                  />
                  <button
                    type="button"
                    className="btn soft sm"
                    onClick={() => {
                      pickGameFolder()
                        .then(p => { setCustomDir(p); app.updateInstance(id, { customGameDir: p }); app.toast(t('set.customGameDirSaved'), 'success') })
                        .catch(e => { if (!isCancelledError(e)) app.toast(String(e), 'danger') })
                    }}
                  >
                    <Icon name="folder" size={13} />{t('set.customGameDirPick')}
                  </button>
                  <button
                    type="button"
                    className="btn ghost sm"
                    onClick={() => { app.updateInstance(id, { customGameDir: customDir.trim() }); app.toast(t('set.customGameDirSaved'), 'success') }}
                  >
                    {t('common.save')}
                  </button>
                </div>
              )}
            </div>
            <div className="field">
              <label>{t('iset.memTitle')}</label>
              <MemoryAllocator
                auto={!!inst.autoMemory}
                memoryMB={inst.memoryMB}
                sysMemory={app.sysMemory}
                onRefreshSys={app.refreshSysMemory}
                loader={inst.loader}
                modsCount={inst.modsCount}
                onChange={patch => app.updateInstance(id, {
                  ...(patch.auto !== undefined ? { autoMemory: patch.auto } : {}),
                  ...(patch.memoryMB !== undefined ? { memoryMB: patch.memoryMB } : {}),
                })}
              />
            </div>

            <div className="field">
              <label>{t('iset.javaAndGc')}</label>
              <div style={{ display: 'flex', gap: 10, flexWrap: 'wrap', alignItems: 'center' }}>
                <Select ariaLabel={t('iset.javaAndGc')} width={300} value={inst.javaPath ?? ''} onChange={v => app.updateInstance(id, { javaPath: v })} options={javaOpts} />
                <button type="button" className="btn soft sm" disabled={addingJava} onClick={doPickInstanceJava}>
                  <Icon name="folder" size={13} />{t('set.addJavaShort')}
                </button>
                <Select ariaLabel="GC" width={170} value={inst.gc ?? 'g1'} onChange={v => app.updateInstance(id, { gc: v })} options={[
                  { value: 'g1', label: t('set.gcG1') },
                  { value: 'zgc', label: t('set.gcZgc') },
                  { value: 'shenandoah', label: t('set.gcShenandoah') },
                  { value: 'default', label: t('set.gcDefault') },
                ]} />
              </div>
              <span className="hint">{t('iset.javaRecHint', { ver: recommendedJavaMajor(inst.mcVersion).rec })}</span>
            </div>

            <div className="field">
              <label>{t('iset.jvmArgs')}</label>
              <div style={{ display: 'flex', gap: 8 }}>
                <input className="input mono" style={{ flex: 1 }} placeholder="-XX:+UseStringDeduplication -Dfml.ignoreInvalidMinecraftCertificates=true"
                  value={jvmArgs} onChange={e => setJvmArgs(e.target.value)} />
                <button className="btn ghost sm" onClick={() => { app.updateInstance(id, { jvmArgs: jvmArgs.trim() }); app.toast(t('iset.jvmSaved'), 'success') }}>{t('common.save')}</button>
              </div>
            </div>

            <div className="field">
              <label>{t('iset.winAndServer')}</label>
              <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                <input className="input num" style={{ width: 92 }} type="number" placeholder={t('iset.winW')} value={winW} onChange={e => setWinW(e.target.value)} />
                <span className="muted">×</span>
                <input className="input num" style={{ width: 92 }} type="number" placeholder={t('iset.winH')} value={winH} onChange={e => setWinH(e.target.value)} />
                <button className="btn ghost sm" onClick={() => {
                  app.updateInstance(id, { windowWidth: winW ? Number(winW) : 0, windowHeight: winH ? Number(winH) : 0 })
                  app.toast(t('iset.resSaved'), 'success')
                }}>{t('iset.applyRes')}</button>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontSize: '0.88rem', marginLeft: 8 }}>
                  <Toggle checked={!!inst.fullscreen} onChange={v => app.updateInstance(id, { fullscreen: v })} label={t('iset.fullscreenLaunch')} />
                  <span>{t('iset.fullscreenLaunch')}</span>
                </label>
              </div>
              <div style={{ display: 'flex', gap: 8, marginTop: 6 }}>
                <input className="input" style={{ flex: 1 }} placeholder={t('iset.serverPlaceholder')}
                  value={autoServer} onChange={e => setAutoServer(e.target.value)} />
                <button className="btn ghost sm" onClick={() => { app.updateInstance(id, { autoServer: autoServer.trim() }); app.toast(t('iset.serverSaved'), 'success') }}>{t('common.save')}</button>
              </div>
            </div>
          </>
        )}
      </div>

      <SettingsLifecycleSection inst={inst} />
    </div>
  )
}
