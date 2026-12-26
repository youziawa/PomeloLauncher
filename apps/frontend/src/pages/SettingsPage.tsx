/* 设置：左侧分类，右侧只显示当前一类。搜索会跳到有匹配项的分类。 */
import React, { useEffect, useState } from 'react'
import { useApp, fromAppConfig, WallpaperMode } from '../store/AppStore'
import { Icon, Toggle, Select, MemoryAllocator } from '../components/Primitives'
import { ACCENTS, accentLabel, IsolationMode } from '../types'
import { LocaleSetting } from '../i18n'
import {
  getSystemInfo, listJava, rescanJava, pickAndAddJava, addJavaPath, removeCustomJava, openDataDir,
  getCacheStats, clearCache, exportConfig, importConfig, pickGameFolder, isCancelledError,
  getCrashRulesStatus, updateCrashRules,
  SystemInfo, JavaInfo, CacheStats, CrashRulesStatus,
} from '../api/desktop'

const matchQ = (q: string, t: string, hint = '') => q === '' || (t + hint).toLowerCase().includes(q.toLowerCase())

type CatId = 'look' | 'game' | 'launch' | 'env' | 'download' | 'privacy'

function formatBytes(b: number) {
  if (b >= 1024 * 1024 * 1024) return `${(b / 1024 / 1024 / 1024).toFixed(2)} GB`
  if (b >= 1024 * 1024) return `${(b / 1024 / 1024).toFixed(1)} MB`
  if (b >= 1024) return `${(b / 1024).toFixed(0)} KB`
  return `${b} B`
}

function Row({ t, hint, ctl, q }: { t: string; hint?: string; ctl: React.ReactNode; q: string }) {
  if (!matchQ(q, t, hint)) return null
  return (
    <div className="set-row">
      <div className="txt"><div className="t">{t}</div>{hint && <div className="hint">{hint}</div>}</div>
      <div className="ctl">{ctl}</div>
    </div>
  )
}

function Group({ title, children }: { title: string; children: React.ReactNode }) {
  const arr = React.Children.toArray(children).filter(Boolean)
  if (arr.length === 0) return null
  return (
    <section className="set-group">
      <h3>{title}</h3>
      <div className="set-list">{arr}</div>
    </section>
  )
}

export default function Settings() {
  const app = useApp()
  const s = app.settings
  const t = app.t

  const CATS: { id: CatId; label: string; icon: string; blurb: string; index: string }[] = [
    { id: 'look', label: t('set.catLook'), icon: 'palette', blurb: t('set.catLookBlurb'), index: 'language 主题模式 主题色 壁纸 模糊 透明度 界面动效 字号缩放 浅色 深色 系统 wallpaper blur opacity theme accent' },
    { id: 'game', label: t('set.catGame'), icon: 'gamepad', blurb: t('set.catGameBlurb'), index: '全局游戏设置 版本隔离 游戏目录 自定义目录 内存 自动分配 java 运行时 jvm 参数 分辨率 全屏 直连服务器 gc global game isolation directory memory resolution server' },
    { id: 'launch', label: t('set.catLaunch'), icon: 'play', blurb: t('set.catLaunchBlurb'), index: '启动器可见性 托盘 启动前检查 preflight visibility' },
    { id: 'env', label: t('set.catEnv'), icon: 'cpu', blurb: t('set.catEnvBlurb'), index: 'java zulu jdk jre 运行时 数据目录 扫描 缓存 清理 导出 导入 配置 cache backup' },
    { id: 'download', label: t('set.catDownload'), icon: 'download', blurb: t('set.catDownloadBlurb'), index: '下载源 bmclapi mojang 自定义镜像 并发 curseforge api key 代理 socks5 http proxy mirror' },
    { id: 'privacy', label: t('set.catPrivacy'), icon: 'shield', blurb: t('set.catPrivacyBlurb'), index: '使用情况统计 崩溃报告 崩溃规则 规则库 更新 脱敏 联网域名 透明 privacy telemetry redact crash rules' },
  ]

  const [q, setQ] = useState('')
  const [cat, setCat] = useState<CatId>('look')
  const [paneDir, setPaneDir] = useState<1 | -1>(1)
  const [paneTick, setPaneTick] = useState(0)
  const chooseCat = (id: CatId) => {
    if (id === cat) return
    const from = CATS.findIndex(c => c.id === cat)
    const to = CATS.findIndex(c => c.id === id)
    setPaneDir(to >= from ? 1 : -1)
    setPaneTick(n => n + 1)
    setCat(id)
  }
  const [sysInfo, setSysInfo] = useState<SystemInfo | null>(null)
  const [javas, setJavas] = useState<JavaInfo[]>([])
  const [cache, setCache] = useState<CacheStats | null>(null)
  const [crashRules, setCrashRules] = useState<CrashRulesStatus | null>(null)
  const [updatingRules, setUpdatingRules] = useState(false)
  const [coreErr, setCoreErr] = useState<string | null>(null)
  const [scanningJava, setScanningJava] = useState(false)
  const [addingJava, setAddingJava] = useState(false)
  const [manualJavaPath, setManualJavaPath] = useState('')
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

  useEffect(() => {
    if (app.settingsCatRequest) {
      const valid: CatId[] = ['look', 'game', 'launch', 'env', 'download', 'privacy']
      if (valid.includes(app.settingsCatRequest as CatId)) {
        setCat(app.settingsCatRequest as CatId)
      }
      app.clearSettingsCatRequest()
    }
  }, [app.settingsCatRequest])

  const refreshCore = () => {
    getSystemInfo().then(setSysInfo).catch(e => setCoreErr(String(e)))
    listJava().then(setJavas).catch(e => setCoreErr(String(e)))
    getCacheStats().then(setCache).catch(() => {})
    getCrashRulesStatus().then(setCrashRules).catch(() => {})
  }
  useEffect(() => {
    refreshCore()
  }, [])

  const doRescanJava = () => {
    setScanningJava(true)
    rescanJava()
      .then(list => {
        setJavas(list)
        app.toast(t('set.javaScannedToast', { count: list.length }), 'success')
      })
      .catch(e => app.toast(t('set.javaScanFail', { err: String(e) }), 'danger'))
      .finally(() => setScanningJava(false))
  }

  const doPickAndAddJava = (selectForGlobal = false) => {
    if (addingJava) return
    setAddingJava(true)
    pickAndAddJava()
      .then(res => {
        setJavas(res.runtimes)
        if (selectForGlobal) app.setSettings({ javaPath: res.added.path })
        app.toast(t('set.javaAddedToast', { ver: `${res.added.major} (${res.added.full_version})` }), 'success')
      })
      .catch(e => {
        if (!isCancelledError(e)) app.toast(t('set.javaAddFail', { err: String(e) }), 'danger')
      })
      .finally(() => setAddingJava(false))
  }

  const doAddManualJavaPath = () => {
    const trimmed = manualJavaPath.trim()
    if (!trimmed || addingJava) return
    setAddingJava(true)
    addJavaPath(trimmed)
      .then(res => {
        setJavas(res.runtimes)
        setManualJavaPath('')
        app.toast(t('set.javaAddedToast', { ver: `${res.added.major} (${res.added.full_version})` }), 'success')
      })
      .catch(e => app.toast(t('set.javaAddFail', { err: String(e) }), 'danger'))
      .finally(() => setAddingJava(false))
  }

  const doRemoveCustomJava = (path: string) => {
    removeCustomJava(path)
      .then(list => {
        setJavas(list)
        if (s.javaPath === path) app.setSettings({ javaPath: '' })
        app.toast(t('set.javaRemovedToast'), 'info')
      })
      .catch(e => app.toast(String(e), 'danger'))
  }

  const doClearCache = () => {
    clearCache()
      .then(bytes => {
        app.toast(t('set.cacheCleared', { size: formatBytes(bytes) }), 'success')
        return getCacheStats().then(setCache)
      })
      .catch(e => app.toast(t('set.clearFail', { err: String(e) }), 'danger'))
  }

  const doExportConfig = () => {
    exportConfig()
      .then(path => app.toast(t('set.cfgExported', { path }), 'success'))
      .catch(e => { if (!isCancelledError(e)) app.toast(t('set.cfgExportFail', { err: String(e) }), 'danger') })
  }

  const doImportConfig = () => {
    importConfig()
      .then(cfg => {
        app.replaceSettings(fromAppConfig(cfg))
        app.toast(t('set.cfgImported'), 'success')
      })
      .catch(e => { if (!isCancelledError(e)) app.toast(t('set.cfgImportFail', { err: String(e) }), 'danger') })
  }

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

  const visible = CATS.filter(c => matchQ(q, `${c.label} ${c.blurb} ${c.index}`))
  const visibleIds = visible.map(c => c.id).join(',')
  useEffect(() => {
    const ids = visibleIds.split(',').filter(Boolean) as CatId[]
    if (q && !ids.includes(cat) && ids[0]) chooseCat(ids[0])
  }, [q, cat, visibleIds])

  const current = CATS.find(c => c.id === cat) ?? CATS[0]
  const showJava = matchQ(q, t('set.javaTitle'), 'java runtime rescan')
  const globalInstCount = app.instances.filter(i => i.usesGlobal !== false).length

  return (
    <div className="set-page">
      <div className="page-head">
        <h1>{t('set.title')}</h1>
        <span className="spacer" />
        <span className="search-wrap">
          <Icon name="search" />
          <input className="input" style={{ width: 240 }} placeholder={t('set.searchPlaceholder')} value={q} onChange={e => setQ(e.target.value)} />
        </span>
      </div>

      <div className="set-shell">
        <nav className="set-nav" aria-label={t('set.navAria')}>
          {visible.length === 0 ? (
            <p className="set-nav-empty">{t('set.navEmpty')}</p>
          ) : visible.map(c => (
            <button key={c.id} type="button" className={c.id === cat ? 'active' : ''}
              aria-current={c.id === cat ? 'true' : undefined} onClick={() => chooseCat(c.id)}>
              <Icon name={c.icon} size={16} />
              <span>{c.label}</span>
            </button>
          ))}
        </nav>

        <div className="set-pane">
          {visible.length === 0 ? (
            <p className="set-empty">{t('set.searchEmpty', { q })}</p>
          ) : (
            <div key={`${cat}-${paneTick}`} className={`set-pane-body ${paneTick ? (paneDir > 0 ? 'swap-next' : 'swap-prev') : ''}`}>
              <header className="set-pane-head">
                <h2>{current.label}</h2>
              </header>

              {cat === 'look' && (
                <>
                  <Group title={t('set.grpLangTheme')}>
                    <Row q={q} t={t('set.lang')} hint={t('set.langHint')} ctl={
                      <Select ariaLabel={t('set.lang')} width={180} value={s.language}
                        onChange={v => app.setSettings({ language: v as LocaleSetting })}
                        options={[
                          { value: 'system', label: t('set.langSystem') },
                          { value: 'zh-Hans', label: '简体中文' },
                          { value: 'zh-Hant', label: '繁體中文' },
                          { value: 'en', label: 'English' },
                        ]} />
                    } />
                    <Row q={q} t={t('set.themeMode')} hint={t('set.themeHint')} ctl={
                      <div className="segmented">
                        <button className={s.theme === 'light' ? 'active' : ''} onClick={() => app.setSettings({ theme: 'light' })}><Icon name="sun" />{t('set.themeLight')}</button>
                        <button className={s.theme === 'dark' ? 'active' : ''} onClick={() => app.setSettings({ theme: 'dark' })}><Icon name="moon" />{t('set.themeDark')}</button>
                        <button className={s.theme === 'system' ? 'active' : ''} onClick={() => app.setSettings({ theme: 'system' })}><Icon name="monitor" />{t('set.themeSystem')}</button>
                      </div>
                    } />
                    <Row q={q} t={t('set.accent')} hint={app.monetActive ? t('set.monetAccentHint') : t('set.accentHint')} ctl={
                      app.monetActive ? (
                        <div className="monet-badge-row">
                          <span className="chip primary">Monet</span>
                          <div className="monet-swatches" aria-label="Monet palette">
                            {app.monetSwatches.map((hex, i) => (
                              <span key={`${hex}-${i}`} className="monet-dot" style={{ background: hex }} title={hex} />
                            ))}
                          </div>
                        </div>
                      ) : (
                        <div className="swatches">
                          {ACCENTS.map(a => {
                            const label = accentLabel(a.key)
                            return (
                              <button key={a.key} className={`swatch ${s.accent === a.key ? 'active' : ''}`} style={{ background: a.l }}
                                title={label} aria-label={`${t('set.accent')}: ${label}`} onClick={() => app.setSettings({ accent: a.key })} />
                            )
                          })}
                        </div>
                      )
                    } />
                  </Group>

                  <Group title={t('set.grpWallpaper')}>
                    <Row q={q} t={t('set.wpMode')} hint={t('set.wpModeHint')} ctl={
                      <div className="segmented">
                        {([
                          ['off', t('set.wpOff')],
                          ['custom', t('set.wpCustom')],
                        ] as [WallpaperMode, string][]).map(([mode, label]) => (
                          <button key={mode} type="button" className={s.wallpaperMode === mode ? 'active' : ''}
                            onClick={() => app.setSettings({ wallpaperMode: mode, wallpaper: mode === 'custom' })}>
                            {label}
                          </button>
                        ))}
                      </div>
                    } />

                    {s.wallpaperMode === 'custom' && (
                      <>
                        <Row
                          q={q}
                          t={t('set.wpCustomAction')}
                          hint={
                            app.wallpaperList.length > 0
                              ? t('set.wpDirCount', { count: app.wallpaperList.length })
                              : t('set.wpDirEmpty')
                          }
                          ctl={
                            <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap', justifyContent: 'flex-end' }}>
                              {app.wallpaperUrl && (
                                <div className="wp-preview" style={{ backgroundImage: `url("${app.wallpaperUrl}")` }} title={app.wallpaperName ?? undefined} />
                              )}
                              <button type="button" className="btn soft sm" onClick={() => void app.pickCustomWallpaper()}>
                                <Icon name="image" size={13} />{t('set.wpPickImg')}
                              </button>
                              <button type="button" className="btn ghost sm" onClick={() => void app.openBackgroundDir()}>
                                <Icon name="folder" size={13} />{t('set.wpOpenDir')}
                              </button>
                              {app.wallpaperList.length > 1 && (
                                <button type="button" className="btn ghost sm" onClick={() => void app.nextWallpaper()}>
                                  <Icon name="refresh" size={13} />{t('set.wpNext')}
                                </button>
                              )}
                              <button type="button" className="iconbtn" title={t('common.refresh')} aria-label={t('common.refresh')} onClick={() => void app.refreshWallpapers()}>
                                <Icon name="refresh" size={13} />
                              </button>
                            </div>
                          }
                        />
                        <Row q={q} t={t('set.wpInterval')} hint={t('set.wpIntervalHint')} ctl={
                          <Select
                            ariaLabel={t('set.wpInterval')}
                            width={180}
                            value={String(s.wallpaperInterval)}
                            onChange={v => app.setSettings({ wallpaperInterval: Number(v) })}
                            options={[
                              { value: '15', label: t('set.wpInt15s') },
                              { value: '30', label: t('set.wpInt30s') },
                              { value: '60', label: t('set.wpInt60s') },
                              { value: '180', label: t('set.wpInt3m') },
                              { value: '300', label: t('set.wpInt5m') },
                              { value: '0', label: t('set.wpIntStartup') },
                            ]}
                          />
                        } />
                        <Row q={q} t={t('set.wpOpacity')} hint={t('set.wpOpacityHint')} ctl={
                          <span className="set-slider">
                            <input type="range" min={10} max={100} step={5} value={s.wallpaperOpacity}
                              onChange={e => app.setSettings({ wallpaperOpacity: Number(e.target.value) })} />
                            <span className="num small">{s.wallpaperOpacity}%</span>
                          </span>
                        } />
                        <Row q={q} t={t('set.wpBlur')} hint={t('set.wpBlurHint')} ctl={
                          <span className="set-slider">
                            <input type="range" min={0} max={24} step={2} value={s.wallpaperBlur}
                              onChange={e => app.setSettings({ wallpaperBlur: Number(e.target.value) })} />
                            <span className="num small">{s.wallpaperBlur}px</span>
                          </span>
                        } />
                      </>
                    )}
                  </Group>

                  <Group title={t('set.grpDisplay')}>
                    <Row q={q} t={t('set.motion')} hint={t('set.motionHint')} ctl={
                      <Toggle checked={s.motion} onChange={v => app.setSettings({ motion: v })} label={t('set.motion')} />
                    } />
                    <Row q={q} t={t('set.fontScale')} hint="85% – 115%" ctl={
                      <span className="set-slider">
                        <input type="range" min={85} max={115} step={5} value={s.fontScale} onChange={e => app.setSettings({ fontScale: Number(e.target.value) })} />
                        <span className="num small">{s.fontScale}%</span>
                      </span>
                    } />
                    <Row q={q} t={t('set.reopenWizard')} hint={t('set.reopenWizardHint')} ctl={
                      <button type="button" className="btn soft sm" onClick={() => app.openOnboarding()}>
                        <Icon name="sparkles" size={13} />{t('set.reopenWizardBtn')}
                      </button>
                    } />
                  </Group>
                </>
              )}

              {cat === 'game' && (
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
                        <button type="button" className="btn soft sm" disabled={addingJava} onClick={() => doPickAndAddJava(true)} title={t('set.addJava')}>
                          <Icon name="folder" size={13} />{t('set.addJavaShort')}
                        </button>
                        <button type="button" className="iconbtn" title={t('set.rescanJava')} disabled={scanningJava} onClick={doRescanJava}>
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
                </>
              )}

              {cat === 'launch' && (
                <Group title={t('set.grpLaunchBehavior')}>
                  <Row q={q} t={t('set.visibility')} hint={t('set.visibilityHint')} ctl={
                    <Select ariaLabel={t('set.visibility')} width={200} value={s.visibility} onChange={v => app.setSettings({ visibility: v })} options={[
                      { value: 'hide', label: t('set.visHide') },
                      { value: 'exit', label: t('set.visExit') },
                      { value: 'keep', label: t('set.visKeep') },
                      { value: 'reopen', label: t('set.visReopen') },
                    ]} />
                  } />
                  <Row q={q} t={t('set.preflight')} hint={t('set.preflightHint')} ctl={<Toggle checked={s.preflight} onChange={v => app.setSettings({ preflight: v })} label={t('set.preflight')} />} />
                  <Row q={q} t={t('set.globalIso')} hint={t('set.globalIsoHint')} ctl={
                    <button type="button" className="btn soft sm" onClick={() => chooseCat('game')}>
                      <Icon name="gamepad" size={13} />{t('set.goGlobalGame')}
                    </button>
                  } />
                </Group>
              )}

              {cat === 'env' && (
                <>
                  <Group title="Java">
                    {showJava && (
                      <div className="set-row set-row-stack">
                        <div className="set-row-top">
                          <div className="txt">
                            <div className="t">{t('set.javaTitle')}</div>
                            <div className="hint">{t('set.javaHint')}</div>
                          </div>
                          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                            <button className="btn soft sm" onClick={app.openJavaDownload}>
                              <Icon name="download" size={13} />{t('set.downloadZulu')}
                            </button>
                            <button className="btn soft sm" disabled={addingJava} onClick={() => doPickAndAddJava(false)}>
                              <Icon name="plus" size={13} />{t('set.addJava')}
                            </button>
                            <button className="btn quiet sm" disabled={scanningJava} onClick={doRescanJava}>
                              <Icon name="refresh" size={13} />{scanningJava ? t('folder.rescanning') : t('set.rescanJava')}
                            </button>
                          </div>
                        </div>
                        <div style={{ display: 'flex', gap: 8, marginTop: 10 }}>
                          <input
                            className="input mono"
                            style={{ flex: 1 }}
                            placeholder={t('set.javaPathPlaceholder')}
                            value={manualJavaPath}
                            onChange={e => setManualJavaPath(e.target.value)}
                            onKeyDown={e => { if (e.key === 'Enter') doAddManualJavaPath() }}
                          />
                          <button type="button" className="btn soft sm" disabled={addingJava || !manualJavaPath.trim()} onClick={doAddManualJavaPath}>
                            {t('set.addJavaBtn')}
                          </button>
                        </div>
                        {javas.length === 0 ? (
                          <p className="set-empty">{t('set.javaEmpty')}</p>
                        ) : (
                          <ul className="java-list">
                            {javas.map(j => (
                              <li key={j.path}>
                                <span className="num">Java {j.major}</span>
                                <span className="mono" title={j.path}>{j.full_version}</span>
                                {j.custom && <span className="chip outline">{t('set.javaCustomTag')}</span>}
                                <span className="path" title={j.path}>{j.path}</span>
                                {j.custom && (
                                  <button type="button" className="iconbtn danger" aria-label={t('common.delete')} title={t('common.delete')} onClick={() => doRemoveCustomJava(j.path)}>
                                    <Icon name="trash" size={13} />
                                  </button>
                                )}
                              </li>
                            ))}
                          </ul>
                        )}
                      </div>
                    )}
                    {coreErr && matchQ(q, t('set.envReadFail'), coreErr) && (
                      <div className="set-row">
                        <div className="txt"><div className="t">{t('set.envReadFail')}</div><div className="hint">{coreErr}</div></div>
                      </div>
                    )}
                  </Group>
                  <Group title={t('set.grpDataCache')}>
                    <Row q={q} t={t('set.dataDir')} hint={t('set.dataDirHint')} ctl={
                      <span className="set-path">
                        <span className="mono" title={sysInfo?.data_root ?? ''}>{sysInfo?.data_root ?? t('common.loading')}</span>
                        <button className="btn ghost sm" onClick={() => openDataDir().then(() => app.toast(t('set.dataDirOpened'), 'success')).catch(() => app.toast(t('set.openFail'), 'danger'))}><Icon name="folder" size={13} />{t('common.open')}</button>
                      </span>
                    } />
                    <Row q={q} t={t('set.cacheLabel')}
                      hint={cache
                        ? t('set.cacheHint', {
                            partSize: formatBytes(cache.part_bytes),
                            partFiles: cache.part_files,
                            helpSize: formatBytes(cache.help_bytes),
                            sharedSize: formatBytes(cache.libraries_bytes + cache.assets_bytes),
                          })
                        : t('set.calculating')}
                      ctl={
                        <button className="btn soft sm" onClick={doClearCache}>
                          <Icon name="trash" size={13} />{t('set.clearCache')}
                        </button>
                      } />
                    <Row q={q} t={t('set.cfgBackup')} hint={t('set.cfgBackupHint')} ctl={
                      <div style={{ display: 'flex', gap: 8 }}>
                        <button className="btn ghost sm" onClick={doExportConfig}><Icon name="download" size={13} />{t('set.cfgExport')}</button>
                        <button className="btn soft sm" onClick={doImportConfig}><Icon name="upload" size={13} />{t('set.cfgImport')}</button>
                      </div>
                    } />
                  </Group>
                </>
              )}

              {cat === 'download' && (
                <>
                  <Group title={t('set.grpGameFiles')}>
                    <Row q={q} t={t('set.dlSource')} hint={t('set.dlSourceHint')} ctl={
                      <Select ariaLabel={t('set.dlSource')} width={220} value={s.source} onChange={v => app.setSettings({ source: v })} options={[
                        { value: 'bmclapi', label: t('set.dlSrcBmcl') },
                        { value: 'official', label: t('set.dlSrcOfficial') },
                        { value: 'custom', label: t('set.dlSrcCustom') },
                      ]} />
                    } />
                    {s.source === 'custom' && (
                      <Row q={q} t={t('set.customMirror')} hint={t('set.customMirrorHint')} ctl={
                        <input className="input" style={{ width: 260 }} placeholder="https://example.com"
                          value={s.customMirror} onChange={e => app.setSettings({ customMirror: e.target.value })} />
                      } />
                    )}
                    <Row q={q} t={t('set.updateMirror')} hint={t('set.updateMirrorHint')} ctl={
                      <Select ariaLabel={t('set.updateMirror')} width={240} value={s.updateMirror} onChange={v => app.setSettings({ updateMirror: (v === 'gitea' || v === 'github' ? v : 'auto') })} options={[
                        { value: 'auto', label: t('set.updateMirrorAuto') },
                        { value: 'gitea', label: t('set.updateMirrorGitea') },
                        { value: 'github', label: t('set.updateMirrorGithub') },
                      ]} />
                    } />
                    <Row q={q} t={t('set.concurrency')} hint={t('set.concurrencyHint')} ctl={
                      <span className="set-slider">
                        <input type="range" min={1} max={64} value={s.concurrency} onChange={e => app.setSettings({ concurrency: Number(e.target.value) })} />
                        <span className="num small">{s.concurrency}</span>
                      </span>
                    } />
                  </Group>
                  <Group title={t('set.grpModSource')}>
                    <Row q={q} t={t('set.cfKey')} hint={t('set.cfKeyHint')} ctl={
                      <input className="input" type="password" autoComplete="off" spellCheck={false} style={{ width: 220 }}
                        placeholder={t('set.cfKeyPlaceholder')} value={s.curseforgeKey} onChange={e => app.setSettings({ curseforgeKey: e.target.value })} />
                    } />
                  </Group>
                  <Group title={t('set.grpNetwork')}>
                    <Row q={q} t={t('set.proxy')} hint={t('set.proxyHint')} ctl={
                      <Select ariaLabel={t('set.proxy')} width={200} value={s.proxy} onChange={v => app.setSettings({ proxy: v })} options={[
                        { value: 'system', label: t('set.proxySystem') },
                        { value: 'direct', label: t('set.proxyDirect') },
                        { value: 'manual', label: t('set.proxyManual') },
                      ]} />
                    } />
                    {s.proxy === 'manual' && (
                      <Row q={q} t={t('set.proxyUrl')} hint={t('set.proxyUrlHint')} ctl={
                        <input className="input mono" style={{ width: 260 }} placeholder="http://127.0.0.1:7890"
                          value={s.proxyUrl} onChange={e => app.setSettings({ proxyUrl: e.target.value })} />
                      } />
                    )}
                  </Group>
                </>
              )}

              {cat === 'privacy' && (
                <>
                  <Group title={t('set.grpReports')}>
                    <Row q={q} t={t('set.telemetry')} hint={t('set.telemetryHint')} ctl={
                      <Toggle checked={s.telemetry} onChange={v => { app.setSettings({ telemetry: v }); app.toast(v ? t('set.telemetryOn') : t('set.telemetryOff'), 'info') }} label={t('set.telemetry')} />
                    } />
                    <Row q={q} t={t('set.redact')} hint={t('set.redactHint')} ctl={
                      <Toggle checked={s.redact} onChange={v => app.setSettings({ redact: v })} label={t('set.redact')} />
                    } />
                    <Row q={q} t={t('set.crashRulesAuto')} hint={t('set.crashRulesAutoHint')} ctl={
                      <Toggle checked={s.autoUpdateCrashRules} onChange={v => app.setSettings({ autoUpdateCrashRules: v })} label={t('set.crashRulesAuto')} />
                    } />
                    <Row q={q} t={t('set.crashRulesTitle')} hint={
                      crashRules
                        ? t('set.crashRulesStatus', {
                            count: crashRules.count,
                            source: crashRules.source === 'remote' ? t('set.crashRulesRemote') : t('set.crashRulesBuiltin'),
                          })
                        : t('set.crashRulesLoading')
                    } ctl={
                      <button type="button" className="btn soft sm" disabled={updatingRules} onClick={() => {
                        setUpdatingRules(true)
                        updateCrashRules()
                          .then(st => {
                            setCrashRules(st)
                            app.toast(t('set.crashRulesUpdated', { count: st.count }), 'success')
                          })
                          .catch(e => app.toast(t('set.crashRulesUpdateFailed', { err: String(e) }), 'danger'))
                          .finally(() => setUpdatingRules(false))
                      }}>
                        <Icon name="refresh" size={13} />{updatingRules ? t('set.crashRulesUpdating') : t('set.crashRulesUpdateBtn')}
                      </button>
                    } />
                  </Group>
                  {matchQ(q, t('set.domainsTitle'), 'mojang bmclapi modrinth curseforge microsoft') && (
                    <section className="set-group">
                      <h3>{t('set.domainsTitle')}</h3>
                      <div className="card pad">
                        <table className="domain-table">
                          <thead>
                            <tr><th>{t('set.domainCol')}</th><th>{t('set.purposeCol')}</th></tr>
                          </thead>
                          <tbody>
                            <tr><td className="mono">piston-meta.mojang.com</td><td>{t('set.domMojang')}</td></tr>
                            <tr><td className="mono">bmclapi2.bangbang93.com</td><td>{t('set.domBmcl')}</td></tr>
                            <tr><td className="mono">api.modrinth.com</td><td>{t('set.domModrinth')}</td></tr>
                            <tr><td className="mono">api.curseforge.com</td><td>{t('set.domCf')}</td></tr>
                            <tr><td className="mono">login.microsoftonline.com</td><td>{t('set.domMs')}</td></tr>
                            <tr><td className="mono">api.minecraftservices.com</td><td>{t('set.domMc')}</td></tr>
                          </tbody>
                        </table>
                      </div>
                    </section>
                  )}
                </>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  )
}
