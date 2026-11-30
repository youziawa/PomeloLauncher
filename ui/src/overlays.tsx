/* 弹层：真实崩溃诊断 / 新建实例 / 依赖安装确认 / 整合包导出 */
import React, { useEffect, useMemo, useRef, useState } from 'react'
import { useApp } from './store'
import { Icon, Modal, Select } from './ui'
import { Instance, LoaderType, ResourceItem } from './types'
import { listLoaderVersions, listVersions, listModVersions, listCurseFiles, listModDeps, LoaderBuild, DesktopVersion, ModVersionChoice } from './desktop'
import { blockForVersion } from './mcBlocks'

/* ---------------- 崩溃诊断弹窗 ---------------- */
export function CrashModal() {
  const app = useApp()
  const [showDetail, setShowDetail] = useState(false)
  const real = app.crashReport
  if (!real) return null

  const sevClass = real.severity === 'fatal' ? 'fatal' : real.severity === 'major' ? 'warn' : 'info'
  const sevLabel = real.severity === 'fatal' ? '严重' : real.severity === 'major' ? '主要' : '提示'

  const copySummary = () => {
    const tail = real.log.split(/\r?\n/).slice(-30).join('\n')
    const md = [
      `## Minecraft 崩溃诊断摘要 (${real.ruleId})`,
      `- **问题**: ${real.title} [${sevLabel}]`,
      `- **退出码**: ${real.code}`,
      real.culpritMod ? `- **疑似罪魁模组**: \`${real.culpritMod}\`` : '',
      `- **大概率原因**: ${real.cause}`,
      `- **建议操作**: ${real.suggestion}`,
      '',
      '```log',
      tail,
      '```',
    ].filter(Boolean).join('\n')
    navigator.clipboard.writeText(md).then(
      () => app.toast('已复制 AI 诊断摘要 (Markdown)', 'success'),
      () => app.toast('复制失败，请手动查看详情', 'warning'),
    )
  }

  return (
    <Modal title="崩溃诊断" onClose={app.closeModal} className="crash-modal"
      footer={<>
        <button className="btn quiet" onClick={() => setShowDetail(v => !v)}>{showDetail ? '收起详情' : '查看崩溃详情'}</button>
        <button className="btn ghost" onClick={app.closeModal}>关闭</button>
      </>}>
      <div className="crash-head">
        <div className="ic"><Icon name="alert" /></div>
        <div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <h3 style={{ margin: 0 }}>{real.title}</h3>
            <span className={`diag-badge ${sevClass}`}>{sevLabel}</span>
            <span className="chip outline mono" style={{ fontSize: '0.72rem' }}>{real.ruleId}</span>
          </div>
          <p className="muted small" style={{ marginTop: 4 }}>进程退出码 {real.code} · 已读取实例 logs/latest.log</p>
        </div>
      </div>
      <div className="crash-cause">
        <b>大概率原因：</b>{real.cause}
        {real.culpritMod && (
          <div style={{ marginTop: 6 }}>
            <b>定位疑似模组：</b><span className="mono">{real.culpritMod}</span>
          </div>
        )}
      </div>
      <p className="small"><Icon name="zap" size={14} /> <b>建议：</b>{real.suggestion}</p>
      <div className="crash-actions">
        {real.culpritMod && (
          <button className="btn primary block" onClick={app.disableCulpritAndRelaunch}>
            <Icon name="play" />禁用 {real.culpritMod} 并重新启动
          </button>
        )}
        <button className="btn soft block" onClick={app.exportHelp}><Icon name="download" />导出求助包（已自动脱敏）</button>
        <button className="btn ghost block" onClick={copySummary}><Icon name="copy" />复制 AI 诊断摘要 (Markdown)</button>
      </div>
      {showDetail && <pre className="crash-detail">{real.log}</pre>}
    </Modal>
  )
}

/* ---------------- 新建实例（版本目录 + 加载器版本） ---------------- */

const KIND_TABS: { id: string; label: string }[] = [
  { id: 'release', label: '正式版' },
  { id: 'snapshot', label: '快照' },
  { id: 'old', label: '远古' },
  { id: 'all', label: '全部' },
]

const LOADERS: { id: LoaderType; hint: string }[] = [
  { id: 'Vanilla', hint: '不安装加载器' },
  { id: 'Fabric', hint: '创建时安装所选版本' },
  { id: 'Quilt', hint: '创建时安装所选版本' },
  { id: 'Forge', hint: '创建时运行 Forge 官方安装器' },
  { id: 'NeoForge', hint: '创建时运行 NeoForge 官方安装器' },
]

function kindMatches(kind: string, tab: string) {
  if (tab === 'all') return true
  if (tab === 'old') return kind === 'old_alpha' || kind === 'old_beta'
  return kind === tab
}

export function NewInstanceModal() {
  const app = useApp()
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
  const canCreate = !submitting && name.trim().length > 0 && !!ver && (!needsBuild || !!loaderVer) && buildState !== 'loading' && buildState !== 'error'
  const actionLabel = submitting ? '创建中…' : loader === 'Vanilla' ? '创建实例' : '创建并安装'

  return (
    <Modal title="新建实例" onClose={app.closeModal} className="new-inst"
      footer={<>
        <span className="muted small dl-foot-note">
          {ver ? `${ver}${loader === 'Vanilla' ? ' · 原版' : ` · ${loader} ${loaderVer}`}` : '先选一个游戏版本'}
        </span>
        <span className="spacer" />
        <button className="btn ghost" onClick={app.closeModal}>取消</button>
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
          <input className="input" value={query} onChange={e => setQuery(e.target.value)} placeholder="搜索版本，如 1.20.1" aria-label="搜索游戏版本" />
          <div className="dl-tabs" role="tablist" aria-label="版本类型">
            {KIND_TABS.map(t => (
              <button key={t.id} type="button" role="tab" aria-selected={tab === t.id}
                className={`chip ${tab === t.id ? 'primary' : 'outline'}`} onClick={() => setTab(t.id)}>{t.label}</button>
            ))}
          </div>
          <div className="dl-list" role="listbox" aria-label="游戏版本">
            {verState === 'loading' && <p className="dl-empty">正在获取 Mojang 版本清单…</p>}
            {verState === 'error' && <p className="dl-empty">版本清单获取失败，请检查网络后重开此窗口。</p>}
            {verState === 'ready' && shown.length === 0 && <p className="dl-empty">没有匹配的版本</p>}
            {verState === 'ready' && shown.map(v => (
              <button key={v.id} type="button" role="option" aria-selected={v.id === ver}
                className={`dl-item${v.id === ver ? ' active' : ''}`} onClick={() => pickVersion(v.id)}>
                <img className="ver-ico" src={blockForVersion(v.id, v.kind)} alt="" draggable={false} />
                <span className="num">{v.id}</span>
                {v.latest && <span className="chip accent">最新</span>}
                {v.kind !== 'release' && <span className="chip outline">{v.kind === 'snapshot' ? '快照' : v.kind === 'old_beta' ? 'Beta' : v.kind === 'old_alpha' ? 'Alpha' : v.kind}</span>}
              </button>
            ))}
          </div>
          <span className="hint">{verState === 'ready' ? `${shown.length} 个版本` : ' '}</span>
        </div>

        <div className="dl-col">
          <div className="field">
            <label htmlFor="inst-name">实例名称</label>
            <input id="inst-name" className="input" value={name} autoFocus
              onChange={e => { nameDirty.current = true; setName(e.target.value) }} placeholder="默认使用游戏版本号" />
          </div>
          <div className="dl-tabs" role="tablist" aria-label="模组加载器">
            {LOADERS.map(l => (
              <button key={l.id} type="button" role="tab" aria-selected={loader === l.id}
                className={`chip ${loader === l.id ? 'primary' : 'outline'}`} onClick={() => setLoader(l.id)}>
                {l.id === 'Vanilla' ? '原版' : l.id}
              </button>
            ))}
          </div>
          <p className="hint" style={{ margin: 0 }}>{loaderMeta.hint}</p>
          {loader === 'Vanilla' ? (
            <div className="dl-list">
              <p className="dl-empty">原版不需要加载器。创建后到实例页确认安装游戏文件。</p>
            </div>
          ) : (
            <div className="dl-list" role="listbox" aria-label={`${loader} 版本`}>
              {buildState === 'loading' && <p className="dl-empty">正在获取 {loader} 版本…</p>}
              {buildState === 'error' && <p className="dl-empty">{loader} 版本获取失败。</p>}
              {buildState === 'ready' && builds.length === 0 && <p className="dl-empty">这个游戏版本没有可用的 {loader}。</p>}
              {buildState !== 'loading' && builds.map(b => (
                <button key={b.version} type="button" role="option" aria-selected={b.version === loaderVer}
                  className={`dl-item${b.version === loaderVer ? ' active' : ''}`} onClick={() => setLoaderVer(b.version)}>
                  <span className="num">{b.version}</span>
                  {b.stable && <span className="chip success">稳定</span>}
                </button>
              ))}
            </div>
          )}
          {(loader === 'Forge' || loader === 'NeoForge') && (
            <span className="hint">会下载官方安装器并用本机 Java 执行，时间可能比原版安装更长。</span>
          )}
          {(loader === 'Fabric' || loader === 'Quilt') && (
            <>
              <span className="hint">点「创建并安装」会下载所选加载器和游戏文件，请保持网络可用。</span>
              <label className="hint" style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: 'pointer' }}>
                <input type="checkbox" checked={withApi} onChange={e => setWithApi(e.target.checked)} style={{ accentColor: 'var(--primary)', width: 15, height: 15 }} />
                {loader === 'Quilt' ? '附带 QSL' : '附带 Fabric API'}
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
  const [withDeps, setWithDeps] = useState(true)
  const [target, setTarget] = useState(app.currentId)
  const [onlyFit, setOnlyFit] = useState(true)
  const [channel, setChannel] = useState<'all' | 'release' | 'beta' | 'alpha'>('all')
  const [versions, setVersions] = useState<ModVersionChoice[]>([])
  const [picked, setPicked] = useState('')
  const [loading, setLoading] = useState(false)
  const [err, setErr] = useState('')
  const [liveDeps, setLiveDeps] = useState<{ id: string; name: string }[]>([])
  const isPack = res.category === 'modpack'
  const curse = res.source === 'curseforge'
  const blocked = curse && (isPack || res.category === 'world')
  const targetInst = app.instances.find(i => i.id === target)

  useEffect(() => {
    if (isPack || blocked) return
    let on = true
    setLoading(true)
    setErr('')
    const game = onlyFit ? targetInst?.mcVersion : undefined
    const loader = onlyFit && targetInst && targetInst.loader !== 'Vanilla' ? targetInst.loader.toLowerCase() : undefined
    const done = (list: ModVersionChoice[]) => {
      if (!on) return
      setVersions(list)
      setPicked(list[0]?.id ?? '')
      setLoading(false)
    }
    const fail = (e: unknown) => { if (on) { setErr(String(e)); setVersions([]); setLoading(false) } }
    if (curse) {
      if (!res.curseId) {
        setErr('这个结果没有 CurseForge 项目编号')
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
  }, [res.slug, res.curseId, curse, isPack, blocked, onlyFit, targetInst?.mcVersion, targetInst?.loader, app.settings.curseforgeKey])

  useEffect(() => {
    if (curse || !picked) {
      setLiveDeps([])
      return
    }
    let on = true
    listModDeps(picked)
      .then(list => { if (on) setLiveDeps(list.map(d => ({ id: d.slug, name: d.title }))) })
      .catch(() => { if (on) setLiveDeps([]) })
    return () => { on = false }
  }, [curse, picked])

  const shown = versions.filter(v => channel === 'all' || v.version_type === channel)
  useEffect(() => {
    if (shown.length && !shown.some(v => v.id === picked)) setPicked(shown[0].id)
  }, [channel, versions, picked, shown])
  const selected = versions.find(v => v.id === picked)
  const typeLabel = (t: string) => t === 'beta' ? 'Beta' : t === 'alpha' ? 'Alpha' : '正式'

  return (
    <Modal title={`安装 ${res.zhName}`} onClose={app.closeModal} className="mod-install"
      footer={<>
        <span className="muted small dl-foot-note">{selected ? `${selected.version_number} · ${selected.filename}` : '先选择一个版本'}</span>
        <span className="spacer" />
        <button className="btn ghost" onClick={app.closeModal}>取消</button>
        <button className="btn primary" disabled={blocked || ((curse || !!res.slug) && !isPack && !picked)}
          onClick={() => app.installResource(liveDeps.length ? { ...res, deps: liveDeps } : res, withDeps && liveDeps.length > 0, isPack ? undefined : target, picked || undefined)}>
          <Icon name="download" />安装所选版本
        </button>
      </>}>
      <p className="small muted" style={{ marginBottom: 12 }}>{res.name} · {isPack ? '请使用实例页导入整合包' : '选择实例和要下载的文件版本'}</p>
      {!isPack && (
        <div className="field" style={{ marginBottom: 12 }}>
          <label>安装到实例</label>
          <Select ariaLabel="安装到实例" width="100%" value={target} onChange={setTarget}
            options={app.instances.map(i => ({ value: i.id, label: `${i.name}（${i.mcVersion}${i.loader !== 'Vanilla' ? ' · ' + i.loader : ''}）` }))} />
          {targetInst?.installed === false && (
            <span className="hint" style={{ color: 'var(--warning)' }}>该实例尚未安装游戏文件，模组可以先放进目录，装完游戏后再启动。</span>
          )}
        </div>
      )}
      {blocked && <p className="hint">整合包和世界还不能直接装进实例。模组、资源包和光影可以选文件下载。</p>}
      {(curse || res.slug) && !isPack && !blocked && (
        <>
          <div className="dl-tabs" style={{ marginBottom: 8 }}>
            <button type="button" className={`chip ${onlyFit ? 'primary' : 'outline'}`} onClick={() => setOnlyFit(true)}>仅当前实例</button>
            <button type="button" className={`chip ${!onlyFit ? 'primary' : 'outline'}`} onClick={() => setOnlyFit(false)}>全部版本</button>
            {(['release', 'beta', 'alpha', 'all'] as const).map(c => (
              <button key={c} type="button" className={`chip ${channel === c ? 'primary' : 'outline'}`} onClick={() => setChannel(c)}>
                {c === 'all' ? '全部通道' : typeLabel(c)}
              </button>
            ))}
          </div>
          <div className="dl-list mod-ver-list" role="listbox" aria-label="模组版本">
            {loading && <p className="dl-empty">正在获取{curse ? ' CurseForge ' : ' Modrinth '}版本列表…</p>}
            {err && <p className="dl-empty">{err}</p>}
            {!loading && !err && shown.length === 0 && <p className="dl-empty">没有符合筛选的版本。可以关掉「仅当前实例」再看。</p>}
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
        <div className="card pad" style={{ background: 'var(--warning-soft)', borderColor: 'transparent', marginTop: 12 }}>
          <div style={{ fontWeight: 600, marginBottom: 8 }}><Icon name="alert" size={14} /> 需要以下前置模组：</div>
          {liveDeps.map(d => (
            <label key={d.id} style={{ display: 'flex', alignItems: 'center', gap: 9, padding: '4px 0', cursor: 'pointer' }}>
              <input type="checkbox" checked={withDeps} onChange={e => setWithDeps(e.target.checked)} style={{ accentColor: 'var(--primary)', width: 15, height: 15 }} />
              <span>{d.name}</span>
            </label>
          ))}
          <p className="muted small" style={{ marginTop: 8 }}>缺少前置会导致启动失败，建议一并安装。</p>
        </div>
      )}
    </Modal>
  )
}

/* ---------------- 导出整合包 (.mrpack) 弹窗 ---------------- */
export function ExportPackModal({ inst }: { inst: Instance }) {
  const app = useApp()
  const [includeMods, setIncludeMods] = useState(true)
  const [includeConfig, setIncludeConfig] = useState(true)
  const [includeResourcepacks, setIncludeResourcepacks] = useState(true)
  const [includeShaderpacks, setIncludeShaderpacks] = useState(false)
  const [busy, setBusy] = useState(false)

  const submit = () => {
    setBusy(true)
    app.exportPack(inst.id, { includeMods, includeConfig, includeResourcepacks, includeShaderpacks })
      .finally(() => { setBusy(false); app.closeModal() })
  }

  return (
    <Modal title={`导出整合包 · ${inst.name}`} onClose={app.closeModal}
      footer={<>
        <button className="btn ghost" onClick={app.closeModal}>取消</button>
        <button className="btn primary" disabled={busy} onClick={submit}>
          <Icon name="package" size={15} />{busy ? '正在打包…' : '选择位置并导出 .mrpack'}
        </button>
      </>}>
      <p className="small muted">将按 Modrinth 标准格式导出整合包 manifest 与 overrides 目录，可用于分享或在任意支持 .mrpack 的启动器中导入。</p>
      <div className="field" style={{ marginTop: 12 }}>
        <label>包含内容</label>
        <div className="export-checks">
          <label className="export-check">
            <input type="checkbox" checked={includeMods} onChange={e => setIncludeMods(e.target.checked)} />
            <span>模组 (mods/)</span>
          </label>
          <label className="export-check">
            <input type="checkbox" checked={includeConfig} onChange={e => setIncludeConfig(e.target.checked)} />
            <span>配置文件 (config/)</span>
          </label>
          <label className="export-check">
            <input type="checkbox" checked={includeResourcepacks} onChange={e => setIncludeResourcepacks(e.target.checked)} />
            <span>资源包 (resourcepacks/)</span>
          </label>
          <label className="export-check">
            <input type="checkbox" checked={includeShaderpacks} onChange={e => setIncludeShaderpacks(e.target.checked)} />
            <span>光影包 (shaderpacks/)</span>
          </label>
        </div>
      </div>
    </Modal>
  )
}
