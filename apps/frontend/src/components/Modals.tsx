/* 弹层：真实崩溃诊断 / 新建实例 / 依赖安装确认 / 整合包导出 */
import React, { useEffect, useMemo, useRef, useState } from 'react'
import { useApp } from '../store/AppStore'
import { Icon, Modal, Select } from './Primitives'
import { Instance, LoaderType, ResourceDep, ResourceItem } from '../types'
import { listLoaderVersions, listVersions, listModVersions, listCurseFiles, listModDeps, setModEnabled, LoaderBuild, DesktopVersion, ModVersionChoice, PreflightReport } from '../api/desktop'
import { blockForVersion } from '../utils/mcBlocks'
import { formatInstanceNameError, validateInstanceName } from '../utils/instanceName'

/* ---------------- 崩溃诊断弹窗 ---------------- */
export function CrashModal() {
  const app = useApp()
  const t = app.t
  const [showDetail, setShowDetail] = useState(false)
  const real = app.crashReport
  if (!real) return null

  const sevClass = real.severity === 'fatal' ? 'fatal' : real.severity === 'major' ? 'warn' : 'info'
  const sevLabel = real.severity === 'fatal' ? t('crash.sevFatal') : real.severity === 'major' ? t('crash.sevMajor') : t('crash.sevMinor')

  const copySummary = () => {
    const tail = real.log.split(/\r?\n/).slice(-30).join('\n')
    const md = [
      `## Minecraft Crash Diagnosis (${real.ruleId})`,
      `- **Issue**: ${real.title} [${sevLabel}]`,
      `- **Exit Code**: ${real.code}`,
      real.culpritMod ? `- **Suspected Mod**: \`${real.culpritMod}\`` : '',
      `- **Cause**: ${real.cause}`,
      `- **Suggestion**: ${real.suggestion}`,
      '',
      '```log',
      tail,
      '```',
    ].filter(Boolean).join('\n')
    navigator.clipboard.writeText(md).then(
      () => app.toast(t('crash.copiedMd'), 'success'),
      () => app.toast(t('crash.copyFail'), 'warning'),
    )
  }

  return (
    <Modal title={t('crash.title')} onClose={app.closeModal} className="crash-modal"
      footer={<>
        <button className="btn quiet" onClick={() => setShowDetail(v => !v)}>{showDetail ? t('crash.hideDetail') : t('crash.showDetail')}</button>
        <button className="btn ghost" onClick={app.closeModal}>{t('common.close')}</button>
      </>}>
      <div className="crash-head">
        <div className="ic"><Icon name="alert" /></div>
        <div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <h3 style={{ margin: 0 }}>{real.title}</h3>
            <span className={`diag-badge ${sevClass}`}>{sevLabel}</span>
            <span className="chip outline mono" style={{ fontSize: '0.72rem' }}>{real.ruleId}</span>
          </div>
          <p className="muted small" style={{ marginTop: 4 }}>{t('crash.exitCode', { code: real.code })}</p>
        </div>
      </div>
      <div className="crash-cause">
        <b>{t('crash.causeLabel')}</b>{real.cause}
        {real.culpritMod && (
          <div style={{ marginTop: 6 }}>
            <b>{t('crash.culpritLabel')}</b><span className="mono">{real.culpritMod}</span>
          </div>
        )}
      </div>
      <p className="small"><Icon name="zap" size={14} /> <b>{t('crash.suggestionLabel')}</b>{real.suggestion}</p>
      <div className="crash-actions">
        {real.culpritMod && (
          <button className="btn primary block" onClick={app.disableCulpritAndRelaunch}>
            <Icon name="play" />{t('crash.disableAndLaunch', { mod: real.culpritMod })}
          </button>
        )}
        <button className="btn soft block" onClick={() => app.exportHelp()}><Icon name="download" />{t('crash.exportHelp')}</button>
        <button className="btn ghost block" onClick={copySummary}><Icon name="copy" />{t('crash.copyMd')}</button>
      </div>
      {showDetail && <pre className="crash-detail">{real.log}</pre>}
    </Modal>
  )
}

/* ---------------- 新建实例（版本目录 + 加载器版本） ---------------- */
function kindMatches(kind: string, tab: string) {
  if (tab === 'all') return true
  if (tab === 'old') return kind === 'old_alpha' || kind === 'old_beta'
  return kind === tab
}

export function NewInstanceModal() {
  const app = useApp()
  const t = app.t

  const KIND_TABS: { id: string; label: string }[] = [
    { id: 'release', label: t('newInst.kindRelease') },
    { id: 'snapshot', label: t('newInst.kindSnapshot') },
    { id: 'old', label: t('newInst.kindOld') },
    { id: 'all', label: t('newInst.kindAll') },
  ]

  const LOADERS: { id: LoaderType; hint: string }[] = [
    { id: 'Vanilla', hint: t('newInst.hintVanilla') },
    { id: 'Fabric', hint: t('newInst.hintMeta') },
    { id: 'Quilt', hint: t('newInst.hintMeta') },
    { id: 'Forge', hint: t('newInst.hintForge') },
    { id: 'NeoForge', hint: t('newInst.hintNeo') },
  ]

  const [versions, setVersions] = useState<DesktopVersion[]>([])
  const [verState, setVerState] = useState<'loading' | 'ready' | 'error'>('loading')
  const [tab, setTab] = useState('release')
  const [query, setQuery] = useState('')
  const [ver, setVer] = useState('')
  const [name, setName] = useState('')
  const nameDirty = useRef(false)
  const [loader, setLoader] = useState<LoaderType>('Vanilla')
  const [builds, setBuilds] = useState<LoaderBuild[]>([])
  const [buildState, setBuildState] = useState<'idle' | 'loading' | 'ready' | 'error'>('idle')
  const [loaderVer, setLoaderVer] = useState('')
  const [withApi, setWithApi] = useState(true)
  const [submitting, setSubmitting] = useState(false)

  useEffect(() => {
    let on = true
    listVersions(0, 'all')
      .then(list => {
        if (!on || list.length === 0) return
        setVersions(list)
        const pick = list.find(v => v.latest && v.kind === 'release') ?? list.find(v => v.kind === 'release') ?? list[0]
        if (pick) {
          setVer(pick.id)
          setName(n => nameDirty.current ? n : pick.id)
        }
        setVerState('ready')
      })
      .catch(() => { if (on) setVerState('error') })
    return () => { on = false }
  }, [])

  useEffect(() => {
    if (loader === 'Vanilla' || !ver) {
      setBuilds([])
      setLoaderVer('')
      setBuildState('idle')
      return
    }
    let on = true
    setBuildState('loading')
    listLoaderVersions(ver, loader.toLowerCase())
      .then(list => {
        if (!on) return
        setBuilds(list)
        const pick = list.find(b => b.stable) ?? list[0]
        setLoaderVer(pick?.version ?? '')
        setBuildState('ready')
      })
      .catch(() => { if (on) { setBuilds([]); setLoaderVer(''); setBuildState('error') } })
    return () => { on = false }
  }, [loader, ver])

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase()
    return versions.filter(v => kindMatches(v.kind, tab) && (!q || v.id.toLowerCase().includes(q)))
  }, [versions, tab, query])

  const pickVersion = (id: string) => {
    setVer(id)
    if (!nameDirty.current) setName(id)
  }

  const loaderMeta = LOADERS.find(l => l.id === loader)!
  const needsBuild = loader !== 'Vanilla'
  const nameValidation = useMemo(
    () => validateInstanceName(name, app.instances, { activeDownloads: app.downloads }),
    [name, app.instances, app.downloads],
  )
  const nameErrorText = name.length > 0 || nameDirty.current ? formatInstanceNameError(nameValidation, t) : null
  const canCreate = !submitting && !nameValidation && !!ver && (!needsBuild || !!loaderVer) && buildState !== 'loading' && buildState !== 'error'
  const actionLabel = submitting ? t('newInst.submitting') : t('newInst.createInstall')

  return (
    <Modal title={t('newInst.title')} onClose={app.closeModal} className="new-inst"
      footer={<>
        <span className="muted small dl-foot-note">
          {ver ? `${ver}${loader === 'Vanilla' ? ` · ${t('common.vanilla')}` : ` · ${loader} ${loaderVer}`}` : t('newInst.pickVer')}
        </span>
        <span className="spacer" />
        <button className="btn ghost" onClick={app.closeModal}>{t('common.cancel')}</button>
        <button className="btn primary" disabled={!canCreate}
          onClick={() => {
            if (submitting) return
            setSubmitting(true)
            app.createInstance(name.trim(), ver, loader, needsBuild ? loaderVer : undefined, (loader === 'Fabric' || loader === 'Quilt') && withApi)
          }}>
          {actionLabel}
        </button>
      </>}>
      <div className="dl-layout">
        <div className="dl-col">
          <input className="input" value={query} onChange={e => setQuery(e.target.value)} placeholder={t('newInst.searchVer')} aria-label={t('newInst.searchVer')} />
          <div className="dl-tabs" role="tablist">
            {KIND_TABS.map(tb => (
              <button key={tb.id} type="button" role="tab" aria-selected={tab === tb.id}
                className={`chip ${tab === tb.id ? 'primary' : 'outline'}`} onClick={() => setTab(tb.id)}>{tb.label}</button>
            ))}
          </div>
          <div className="dl-list" role="listbox">
            {verState === 'loading' && <p className="dl-empty">{t('newInst.loadingVer')}</p>}
            {verState === 'error' && <p className="dl-empty">{t('newInst.errVer')}</p>}
            {verState === 'ready' && shown.length === 0 && <p className="dl-empty">{t('newInst.noMatchVer')}</p>}
            {verState === 'ready' && shown.map(v => (
              <button key={v.id} type="button" role="option" aria-selected={v.id === ver}
                className={`dl-item${v.id === ver ? ' active' : ''}`} onClick={() => pickVersion(v.id)}>
                <img className="ver-ico" src={blockForVersion(v.id, v.kind)} alt="" draggable={false} />
                <span className="num">{v.id}</span>
                {v.latest && <span className="chip accent">{t('newInst.latest')}</span>}
                {v.kind !== 'release' && <span className="chip outline">{v.kind === 'snapshot' ? t('newInst.kindSnapshot') : v.kind === 'old_beta' ? 'Beta' : v.kind === 'old_alpha' ? 'Alpha' : v.kind}</span>}
              </button>
            ))}
          </div>
          <span className="hint">{verState === 'ready' ? t('newInst.verCount', { count: shown.length }) : ' '}</span>
        </div>

        <div className="dl-col">
          <div className="field">
            <label htmlFor="inst-name">{t('newInst.nameLabel')}</label>
            <input id="inst-name" className="input" value={name} autoFocus
              style={nameErrorText ? { borderColor: 'var(--danger)' } : undefined}
              aria-invalid={!!nameErrorText}
              onChange={e => { nameDirty.current = true; setName(e.target.value) }} placeholder={t('newInst.namePlaceholder')} />
            {nameErrorText && (
              <span className="hint" role="alert" style={{ color: 'var(--danger)' }}>{nameErrorText}</span>
            )}
          </div>
          <div className="dl-tabs" role="tablist">
            {LOADERS.map(l => (
              <button key={l.id} type="button" role="tab" aria-selected={loader === l.id}
                className={`chip ${loader === l.id ? 'primary' : 'outline'}`} onClick={() => setLoader(l.id)}>
                {l.id === 'Vanilla' ? t('common.vanilla') : l.id}
              </button>
            ))}
          </div>
          <p className="hint" style={{ margin: 0 }}>{loaderMeta.hint}</p>
          {loader === 'Vanilla' ? (
            <div className="dl-list">
              <p className="dl-empty">{t('newInst.vanillaEmpty')}</p>
            </div>
          ) : (
            <div className="dl-list" role="listbox">
              {buildState === 'loading' && <p className="dl-empty">{t('newInst.loadingLoader', { loader })}</p>}
              {buildState === 'error' && <p className="dl-empty">{t('newInst.errLoader', { loader })}</p>}
              {buildState === 'ready' && builds.length === 0 && <p className="dl-empty">{t('newInst.noLoader', { loader })}</p>}
              {buildState !== 'loading' && builds.map(b => (
                <button key={b.version} type="button" role="option" aria-selected={b.version === loaderVer}
                  className={`dl-item${b.version === loaderVer ? ' active' : ''}`} onClick={() => setLoaderVer(b.version)}>
                  <span className="num">{b.version}</span>
                  {b.stable && <span className="chip success">{t('newInst.stable')}</span>}
                </button>
              ))}
            </div>
          )}
          {(loader === 'Forge' || loader === 'NeoForge') && (
            <span className="hint">{t('newInst.forgeNote')}</span>
          )}
          {(loader === 'Fabric' || loader === 'Quilt') && (
            <>
              <span className="hint">{t('newInst.fabricNote')}</span>
              <label className="hint" style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: 'pointer' }}>
                <input type="checkbox" checked={withApi} onChange={e => setWithApi(e.target.checked)} style={{ accentColor: 'var(--primary)', width: 15, height: 15 }} />
                {t('newInst.withApi', { api: loader === 'Quilt' ? 'QSL' : 'Fabric API' })}
              </label>
            </>
          )}
        </div>
      </div>
    </Modal>
  )
}

/* ---------------- 依赖安装确认（含实例选择） ---------------- */
export function InstallModal({ res }: { res: ResourceItem }) {
  const app = useApp()
  const t = app.t
  const isPack = res.category === 'modpack'
  const supportsFitFilter = res.category === 'mod'
  const displayTitle = app.locale === 'en' ? res.name : res.zhName
  const [withDeps, setWithDeps] = useState(true)
  const [target, setTarget] = useState(app.currentId)
  const [packName, setPackName] = useState(displayTitle || res.name)
  const [onlyFit, setOnlyFit] = useState(supportsFitFilter)
  const [channel, setChannel] = useState<'all' | 'release' | 'beta' | 'alpha'>('all')
  const [versions, setVersions] = useState<ModVersionChoice[]>([])
  const [picked, setPicked] = useState('')
  const [loading, setLoading] = useState(false)
  const [err, setErr] = useState('')
  const [liveDeps, setLiveDeps] = useState<ResourceDep[]>([])
  const curse = res.source === 'curseforge'
  const blocked = curse && res.category === 'world'
  const targetInst = app.instances.find(i => i.id === target)

  useEffect(() => {
    if (blocked) return
    let on = true
    setLoading(true)
    setErr('')
    const useFit = supportsFitFilter && onlyFit
    const game = useFit ? targetInst?.mcVersion : undefined
    const loader = useFit && targetInst && targetInst.loader !== 'Vanilla' ? targetInst.loader.toLowerCase() : undefined
    const done = (list: ModVersionChoice[]) => {
      if (!on) return
      setVersions(list)
      setPicked(list[0]?.id ?? '')
      setLoading(false)
    }
    const fail = (e: unknown) => { if (on) { setErr(String(e)); setVersions([]); setLoading(false) } }
    if (curse) {
      if (!res.curseId) {
        setErr('Missing CurseForge project ID')
        setVersions([])
        setLoading(false)
        return
      }
      listCurseFiles(app.settings.curseforgeKey.trim(), res.curseId, game, loader).then(done).catch(fail)
    } else if (res.slug) {
      listModVersions(res.slug, game, loader).then(done).catch(fail)
    } else {
      setLoading(false)
    }
    return () => { on = false }
  }, [res.slug, res.curseId, curse, supportsFitFilter, blocked, onlyFit, targetInst?.mcVersion, targetInst?.loader, app.settings.curseforgeKey])

  useEffect(() => {
    if (!picked || res.category !== 'mod' || blocked) {
      setLiveDeps([])
      return
    }
    let on = true
    listModDeps(picked, {
      instanceId: target || undefined,
      source: curse ? 'curseforge' : 'modrinth',
      curseModId: res.curseId,
      apiKey: app.settings.curseforgeKey.trim(),
    })
      .then(list => {
        if (!on) return
        setLiveDeps(list.map(d => ({
          id: d.slug,
          name: d.title,
          curseId: d.curse_id,
          installed: d.installed,
          installedFile: d.installed_file,
          disabledFile: d.disabled_file,
        })))
      })
      .catch(() => { if (on) setLiveDeps([]) })
    return () => { on = false }
  }, [curse, picked, target, res.category, blocked, res.curseId, app.settings.curseforgeKey])

  const shown = versions.filter(v => channel === 'all' || v.version_type === channel)
  useEffect(() => {
    if (shown.length && !shown.some(v => v.id === picked)) setPicked(shown[0].id)
  }, [channel, versions, picked, shown])
  const selected = versions.find(v => v.id === picked)
  const typeLabel = (tp: string) => tp === 'beta' ? 'Beta' : tp === 'alpha' ? 'Alpha' : t('instModal.typeRelease')
  const missingDeps = liveDeps.filter(d => !d.installed)
  const allDepsInstalled = liveDeps.length > 0 && missingDeps.length === 0
  const packNameValidation = useMemo(
    () => (isPack ? validateInstanceName(packName, app.instances, { activeDownloads: app.downloads }) : null),
    [isPack, packName, app.instances, app.downloads],
  )
  const packNameErrorText = formatInstanceNameError(packNameValidation, t)

  return (
    <Modal title={t('instModal.title', { name: displayTitle })} onClose={app.closeModal} className="mod-install"
      footer={<>
        <span className="muted small dl-foot-note">{selected ? `${selected.version_number} · ${selected.filename}` : t('instModal.pickPrompt')}</span>
        <span className="spacer" />
        <button className="btn ghost" onClick={app.closeModal}>{t('common.cancel')}</button>
        <button className="btn primary" disabled={blocked || ((curse || !!res.slug) && !picked) || (isPack && !!packNameValidation)}
          onClick={() => {
            if (isPack) {
              if (packNameValidation) return
              app.installOnlineModpack(res, packName.trim() || displayTitle, picked || undefined)
            } else {
              app.installResource(liveDeps.length ? { ...res, deps: liveDeps } : res, withDeps && missingDeps.length > 0, target, picked || undefined)
            }
          }}>
          <Icon name={isPack ? 'layers' : 'download'} />{isPack ? t('instModal.installPackBtn') : t('instModal.installSelected')}
        </button>
      </>}>
      <p className="small muted" style={{ marginBottom: 12 }}>{res.name} · {isPack ? t('instModal.subPackDirect') : t('instModal.subFile')}</p>
      {isPack ? (
        <div className="field" style={{ marginBottom: 12 }}>
          <label htmlFor="pack-inst-name">{t('instModal.packNameLabel')}</label>
          <input
            id="pack-inst-name"
            className="input"
            style={packNameErrorText ? { borderColor: 'var(--danger)' } : undefined}
            aria-invalid={!!packNameErrorText}
            value={packName}
            onChange={e => setPackName(e.target.value)}
            placeholder={t('instModal.packNamePlaceholder')}
          />
          {packNameErrorText && (
            <span className="hint" role="alert" style={{ color: 'var(--danger)' }}>{packNameErrorText}</span>
          )}
        </div>
      ) : (
        <div className="field" style={{ marginBottom: 12 }}>
          <label>{t('instModal.targetInst')}</label>
          <Select ariaLabel={t('instModal.targetInst')} width="100%" value={target} onChange={setTarget}
            options={app.instances.map(i => ({ value: i.id, label: `${i.name}（${i.mcVersion}${i.loader !== 'Vanilla' ? ' · ' + i.loader : ''}）` }))} />
          {targetInst?.installed === false && (
            <span className="hint" style={{ color: 'var(--warning)' }}>{t('instModal.uninstalledWarn')}</span>
          )}
        </div>
      )}
      {blocked && <p className="hint">{t('instModal.blocked')}</p>}
      {(curse || res.slug) && !blocked && (
        <>
          <div className="dl-tabs" style={{ marginBottom: 8 }}>
            {supportsFitFilter && (
              <>
                <button type="button" className={`chip ${onlyFit ? 'primary' : 'outline'}`} onClick={() => setOnlyFit(true)}>{t('instModal.onlyFit')}</button>
                <button type="button" className={`chip ${!onlyFit ? 'primary' : 'outline'}`} onClick={() => setOnlyFit(false)}>{t('instModal.allVers')}</button>
              </>
            )}
            {(['release', 'beta', 'alpha', 'all'] as const).map(c => (
              <button key={c} type="button" className={`chip ${channel === c ? 'primary' : 'outline'}`} onClick={() => setChannel(c)}>
                {c === 'all' ? t('instModal.allChannels') : typeLabel(c)}
              </button>
            ))}
          </div>
          <div className="dl-list mod-ver-list" role="listbox">
            {loading && <p className="dl-empty">{t('instModal.loadingList', { source: curse ? 'CurseForge' : 'Modrinth' })}</p>}
            {err && <p className="dl-empty">{err}</p>}
            {!loading && !err && shown.length === 0 && <p className="dl-empty">{t('instModal.emptyList')}</p>}
            {shown.map(v => (
              <button key={v.id} type="button" role="option" aria-selected={v.id === picked}
                className={`dl-item${v.id === picked ? ' active' : ''}`} onClick={() => setPicked(v.id)}>
                <span className="num" style={{ minWidth: 88 }}>{v.version_number}</span>
                <span className={`chip ${v.version_type === 'release' ? 'success' : 'outline'}`}>{typeLabel(v.version_type)}</span>
                <span className="muted small num">{v.date}</span>
                <span className="muted small grow" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {v.game_versions.slice(0, 3).join(' / ')}{v.game_versions.length > 3 ? '…' : ''}
                  {v.loaders.length ? ` · ${v.loaders.join('/')}` : ''}
                </span>
              </button>
            ))}
          </div>
          {selected && <p className="hint" style={{ marginTop: 8 }}>{selected.filename}</p>}
        </>
      )}
      {liveDeps.length > 0 && (
        <div className="card pad" style={{ background: allDepsInstalled ? 'var(--success-soft)' : 'var(--warning-soft)', borderColor: 'transparent', marginTop: 12 }}>
          <div style={{ fontWeight: 600, marginBottom: 8 }}>
            <Icon name={allDepsInstalled ? 'check' : 'alert'} size={14} /> {t('instModal.depsTitle')}
          </div>
          {liveDeps.map(d => (
            <label key={`${d.id}-${d.curseId ?? ''}`} style={{ display: 'flex', alignItems: 'center', gap: 9, padding: '4px 0', cursor: d.installed ? 'default' : 'pointer' }}>
              <input
                type="checkbox"
                checked={d.installed ? true : withDeps}
                disabled={d.installed}
                onChange={e => setWithDeps(e.target.checked)}
                style={{ accentColor: 'var(--primary)', width: 15, height: 15 }}
              />
              <span>{d.name}</span>
              {d.installed && (
                <span className="chip success" style={{ marginLeft: 'auto' }}>
                  <Icon name="check" size={11} />{t('instModal.depInstalled', { file: d.installedFile ?? d.id })}
                </span>
              )}
              {!d.installed && d.disabledFile && (
                <span className="chip accent" style={{ marginLeft: 'auto' }}>
                  {t('instModal.depDisabledWillEnable', { file: d.disabledFile })}
                </span>
              )}
            </label>
          ))}
          <p className="muted small" style={{ marginTop: 8 }}>
            {allDepsInstalled ? t('instModal.allDepsInstalled') : t('instModal.depsHint')}
          </p>
        </div>
      )}
    </Modal>
  )
}

/* ---------------- 导出整合包 (.mrpack) 弹窗 ---------------- */
export function ExportPackModal({ inst }: { inst: Instance }) {
  const app = useApp()
  const t = app.t
  const [includeMods, setIncludeMods] = useState(true)
  const [includeConfig, setIncludeConfig] = useState(true)
  const [includeResourcepacks, setIncludeResourcepacks] = useState(true)
  const [includeShaderpacks, setIncludeShaderpacks] = useState(false)
  const [busy, setBusy] = useState(false)

  const submit = () => {
    setBusy(true)
    app.exportPack(inst.id, { includeMods, includeConfig, includeResourcepacks, includeShaderpacks })
      .catch(() => {})
      .finally(() => { setBusy(false); app.closeModal() })
  }

  return (
    <Modal title={t('exportPack.title', { name: inst.name })} onClose={app.closeModal}
      footer={<>
        <button className="btn ghost" onClick={app.closeModal}>{t('common.cancel')}</button>
        <button className="btn primary" disabled={busy} onClick={submit}>
          <Icon name="package" size={15} />{busy ? t('exportPack.busy') : t('exportPack.submit')}
        </button>
      </>}>
      <p className="small muted">{t('exportPack.desc')}</p>
      <div className="field" style={{ marginTop: 12 }}>
        <label>{t('exportPack.includes')}</label>
        <div className="export-checks">
          <label className="export-check">
            <input type="checkbox" checked={includeMods} onChange={e => setIncludeMods(e.target.checked)} />
            <span>{t('exportPack.mods')}</span>
          </label>
          <label className="export-check">
            <input type="checkbox" checked={includeConfig} onChange={e => setIncludeConfig(e.target.checked)} />
            <span>{t('exportPack.config')}</span>
          </label>
          <label className="export-check">
            <input type="checkbox" checked={includeResourcepacks} onChange={e => setIncludeResourcepacks(e.target.checked)} />
            <span>{t('exportPack.rp')}</span>
          </label>
          <label className="export-check">
            <input type="checkbox" checked={includeShaderpacks} onChange={e => setIncludeShaderpacks(e.target.checked)} />
            <span>{t('exportPack.shader')}</span>
          </label>
        </div>
      </div>
    </Modal>
  )
}

/* ---------------- 启动前前置模组与环境检测弹窗 ---------------- */
export function PreflightModal({
  inst,
  report,
  serverOverride,
}: {
  inst: Instance
  report: PreflightReport
  serverOverride?: string
}) {
  const app = useApp()
  const t = app.t
  const [enabling, setEnabling] = useState(false)
  const mountedRef = useRef(true)
  useEffect(() => {
    mountedRef.current = true
    return () => { mountedRef.current = false }
  }, [])
  const disabledFiles = Array.from(
    new Set(report.missing_deps.map(d => d.disabled_file).filter((f): f is string => !!f)),
  )

  const enableAndLaunch = async () => {
    if (enabling) return
    setEnabling(true)
    try {
      for (const file of disabledFiles) {
        await setModEnabled(inst.id, file, true)
      }
      await app.reloadInstances()
      if (!mountedRef.current) return
      app.closeModal()
      app.startLaunch(inst.id, serverOverride, true)
    } catch (e) {
      if (mountedRef.current) app.toast(String(e), 'danger')
    } finally {
      if (mountedRef.current) setEnabling(false)
    }
  }

  return (
    <Modal
      title={t('preflight.title')}
      onClose={app.closeModal}
      footer={<>
        <button className="btn ghost" disabled={enabling} onClick={() => { app.closeModal(); app.go('resources') }}>
          <Icon name="package" size={14} />{t('preflight.goResources')}
        </button>
        <span className="spacer" />
        <button className="btn soft" disabled={enabling} onClick={() => { app.closeModal(); app.startLaunch(inst.id, serverOverride, true) }}>
          {t('preflight.ignoreLaunch')}
        </button>
        {disabledFiles.length > 0 && (
          <button className="btn primary" disabled={enabling} onClick={enableAndLaunch}>
            <Icon name="play" size={14} />{t('preflight.enableAndLaunch')}
          </button>
        )}
      </>}
    >
      <p className="small muted" style={{ marginBottom: 12 }}>
        {t('preflight.subtitle', { name: inst.name })}
      </p>
      {report.missing_deps.length > 0 && (
        <div style={{ marginBottom: 12 }}>
          <div style={{ fontWeight: 700, fontSize: '0.88rem', marginBottom: 8 }}>
            {t('preflight.missingTitle', { count: report.missing_deps.length })}
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8, maxHeight: 220, overflowY: 'auto' }}>
            {report.missing_deps.map(dep => (
              <div
                key={dep.dep_id}
                style={{
                  padding: '8px 12px',
                  borderRadius: 10,
                  border: '1px solid var(--border)',
                  background: 'var(--surface-soft)',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 4,
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                  <span className="mono" style={{ fontWeight: 700 }}>{dep.dep_id}</span>
                  <span className={`chip ${dep.disabled_file ? 'accent' : 'outline'}`} style={{ fontSize: '0.72rem' }}>
                    {dep.disabled_file ? t('preflight.disabledTag') : t('preflight.missingTag')}
                  </span>
                </div>
                <span className="muted small">
                  {t('preflight.requiredBy', { mods: dep.required_by.join(app.locale === 'en' ? ', ' : '、') })}
                </span>
              </div>
            ))}
          </div>
        </div>
      )}
      {report.warnings.length > 0 && (
        <div>
          <div style={{ fontWeight: 700, fontSize: '0.88rem', marginBottom: 6 }}>
            {t('preflight.warnTitle')}
          </div>
          {report.warnings.map((w, idx) => (
            <p key={idx} className="small" style={{ color: 'var(--warning)', margin: '4px 0' }}>{w}</p>
          ))}
        </div>
      )}
    </Modal>
  )
}
