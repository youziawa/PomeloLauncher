/* 设置：左侧分类，右侧只显示当前一类。搜索会跳到有匹配项的分类。 */
import React, { useEffect, useState } from 'react'
import { useApp, fromAppConfig } from '../store'
import { Icon, Toggle, Logo, Select, MemoryAllocator } from '../ui'
import { ACCENTS } from '../types'
import {
  getSystemInfo, listJava, rescanJava, openDataDir, openExternalUrl,
  getCacheStats, clearCache, exportConfig, importConfig,
  SystemInfo, JavaInfo, CacheStats,
} from '../desktop'

const matchQ = (q: string, t: string, hint = '') => q === '' || (t + hint).toLowerCase().includes(q.toLowerCase())

type CatId = 'look' | 'launch' | 'env' | 'download' | 'privacy' | 'about'

const CATS: { id: CatId; label: string; icon: string; blurb: string; index: string }[] = [
  { id: 'look', label: '外观', icon: 'palette', blurb: '主题、颜色和界面怎么显示。', index: '主题模式 主题色 壁纸 界面动效 字号缩放 浅色 深色 系统' },
  { id: 'launch', label: '启动', icon: 'play', blurb: '全局游戏设置（未开启版本隔离时生效）与启动器行为。', index: '启动器可见性 托盘 内存 自动分配 全局游戏设置 jvm 参数 分辨率 直连服务器 启动前检查 preflight 版本隔离 存档 GC 回收器' },
  { id: 'env', label: '环境', icon: 'cpu', blurb: '本机 Java、存储缓存和配置文件备份。', index: 'java 运行时 数据目录 扫描 缓存 清理 导出 导入 配置' },
  { id: 'download', label: '下载', icon: 'download', blurb: '游戏文件从哪下，模组源和代理网络怎么走。', index: '下载源 bmclapi mojang 自定义镜像 并发 curseforge api key 代理 socks5 http' },
  { id: 'privacy', label: '隐私', icon: 'shield', blurb: '统计、脱敏与启动器联网域名清单。', index: '使用情况统计 崩溃报告 脱敏 联网域名 透明' },
  { id: 'about', label: '关于', icon: 'info', blurb: '版本与开源信息。', index: '关于 版本 更新 github 文档 企划书 pomelo' },
]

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
  const [coreErr, setCoreErr] = useState<string | null>(null)
  const [scanningJava, setScanningJava] = useState(false)
  const [gJvmArgs, setGJvmArgs] = useState(s.jvmArgs)
  const [gWinW, setGWinW] = useState(String(s.windowWidth || 854))
  const [gWinH, setGWinH] = useState(String(s.windowHeight || 480))
  const [gAutoServer, setGAutoServer] = useState(s.autoServer)

  useEffect(() => {
    setGJvmArgs(s.jvmArgs)
    setGWinW(String(s.windowWidth || 854))
    setGWinH(String(s.windowHeight || 480))
    setGAutoServer(s.autoServer)
  }, [s.jvmArgs, s.windowWidth, s.windowHeight, s.autoServer])

  useEffect(() => {
    if (app.settingsCatRequest) {
      setCat(app.settingsCatRequest as CatId)
      app.clearSettingsCatRequest()
    }
  }, [app.settingsCatRequest])

  const refreshCore = () => {
    getSystemInfo().then(setSysInfo).catch(e => setCoreErr(String(e)))
    listJava().then(setJavas).catch(e => setCoreErr(String(e)))
    getCacheStats().then(setCache).catch(() => {})
  }
  useEffect(() => {
    refreshCore()
  }, [])

  const doRescanJava = () => {
    setScanningJava(true)
    rescanJava()
      .then(list => {
        setJavas(list)
        app.toast(`已扫描到 ${list.length} 个 Java 运行时`, 'success')
      })
      .catch(e => app.toast(`Java 扫描失败：${String(e)}`, 'danger'))
      .finally(() => setScanningJava(false))
  }

  const doClearCache = () => {
    clearCache()
      .then(bytes => {
        app.toast(`已清理 ${formatBytes(bytes)} 临时下载与导出缓存`, 'success')
        return getCacheStats().then(setCache)
      })
      .catch(e => app.toast(`清理失败：${String(e)}`, 'danger'))
  }

  const doExportConfig = () => {
    exportConfig()
      .then(path => app.toast(`配置已导出到 ${path}`, 'success'))
      .catch(e => { if (String(e) !== '已取消') app.toast(`导出失败：${String(e)}`, 'danger') })
  }

  const doImportConfig = () => {
    importConfig()
      .then(cfg => {
        app.replaceSettings(fromAppConfig(cfg))
        app.toast('配置已导入并生效', 'success')
      })
      .catch(e => { if (String(e) !== '已取消') app.toast(`导入失败：${String(e)}`, 'danger') })
  }

  const visible = CATS.filter(c => matchQ(q, `${c.label} ${c.blurb} ${c.index}`))
  const visibleIds = visible.map(c => c.id).join(',')
  useEffect(() => {
    const ids = visibleIds.split(',').filter(Boolean) as CatId[]
    if (q && !ids.includes(cat) && ids[0]) chooseCat(ids[0])
  }, [q, cat, visibleIds])

  const current = CATS.find(c => c.id === cat) ?? CATS[0]
  const showJava = matchQ(q, 'Java 运行时', '按游戏版本自动选择 重新扫描')

  return (
    <div className="set-page">
      <div className="page-head">
        <h1>设置</h1>
        <span className="spacer" />
        <span className="search-wrap">
          <Icon name="search" />
          <input className="input" style={{ width: 240 }} placeholder="搜索设置…" value={q} onChange={e => setQ(e.target.value)} />
        </span>
      </div>

      <div className="set-shell">
        <nav className="set-nav" aria-label="设置分类">
          {visible.length === 0 ? (
            <p className="set-nav-empty">没有匹配的分类</p>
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
            <p className="set-empty">没有找到「{q}」。换个词，或清空搜索。</p>
          ) : (
            <div key={`${cat}-${paneTick}`} className={`set-pane-body ${paneTick ? (paneDir > 0 ? 'swap-next' : 'swap-prev') : ''}`}>
              <header className="set-pane-head">
                <h2>{current.label}</h2>
                <p>{current.blurb}</p>
              </header>

              {cat === 'look' && (
                <>
                  <Group title="主题">
                    <Row q={q} t="主题模式" hint="深色模式使用炭绿底色，壁纸会自动压暗" ctl={
                      <div className="segmented">
                        <button className={s.theme === 'light' ? 'active' : ''} onClick={() => app.setSettings({ theme: 'light' })}><Icon name="sun" />浅色</button>
                        <button className={s.theme === 'dark' ? 'active' : ''} onClick={() => app.setSettings({ theme: 'dark' })}><Icon name="moon" />深色</button>
                        <button className={s.theme === 'system' ? 'active' : ''} onClick={() => app.setSettings({ theme: 'system' })}><Icon name="monitor" />系统</button>
                      </div>
                    } />
                    <Row q={q} t="主题色" hint="只改主色。成功、警告和错误的颜色保持不变" ctl={
                      <div className="swatches">
                        {ACCENTS.map(a => (
                          <button key={a.key} className={`swatch ${s.accent === a.key ? 'active' : ''}`} style={{ background: a.l }}
                            title={a.label} aria-label={`主题色：${a.label}`} onClick={() => app.setSettings({ accent: a.key })} />
                        ))}
                      </div>
                    } />
                  </Group>
                  <Group title="显示">
                    <Row q={q} t="壁纸" hint="在内容区底层铺一层像素柚园" ctl={<Toggle checked={s.wallpaper} onChange={v => app.setSettings({ wallpaper: v })} label="壁纸" />} />
                    <Row q={q} t="界面动效" hint="关闭后过渡和动画会立刻停掉" ctl={<Toggle checked={s.motion} onChange={v => app.setSettings({ motion: v })} label="界面动效" />} />
                    <Row q={q} t="字号缩放" hint="85% – 115%" ctl={
                      <span className="set-slider">
                        <input type="range" min={85} max={115} step={5} value={s.fontScale} onChange={e => app.setSettings({ fontScale: Number(e.target.value) })} />
                        <span className="num small">{s.fontScale}%</span>
                      </span>
                    } />
                  </Group>
                </>
              )}

              {cat === 'launch' && (
                <>
                  <Group title="全局游戏设置（未开启版本隔离的实例直接沿用此配置）">
                    {matchQ(q, 'Java 内存分配 自动分配 物理内存', 'memory auto') && (
                      <div className="set-row set-row-stack">
                        <div className="txt" style={{ marginBottom: 8 }}>
                          <div className="t">全局 Java 内存分配</div>
                          <div className="hint">开启自动分配后将按本机可用内存与实例规模动态推荐；也可手动指定固定 MiB。</div>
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
                    <Row q={q} t="全局 Java 运行时" hint="留空自动匹配适合游戏版本的 Java" ctl={
                      <Select ariaLabel="全局 Java 运行时" width={260} value={s.javaPath} onChange={v => app.setSettings({ javaPath: v })} options={[
                        { value: '', label: '自动匹配（推荐）' },
                        ...javas.map(j => ({ value: j.path, label: `Java ${j.major} (${j.full_version})` })),
                      ]} />
                    } />
                    <Row q={q} t="全局 GC 垃圾回收器" hint="未开启版本隔离的实例与新建实例默认使用" ctl={
                      <Select ariaLabel="全局 GC" width={200} value={s.defaultGc} onChange={v => app.setSettings({ defaultGc: v })} options={[
                        { value: 'g1', label: 'G1GC（均衡推荐）' },
                        { value: 'zgc', label: 'ZGC（低延迟）' },
                        { value: 'shenandoah', label: 'ShenandoahGC' },
                        { value: 'default', label: 'JVM 默认' },
                      ]} />
                    } />
                    <Row q={q} t="全局自定义 JVM 参数" hint="附加给所有未隔离实例的 JVM 参数" ctl={
                      <div style={{ display: 'flex', gap: 6, width: 320 }}>
                        <input className="input mono" style={{ flex: 1 }} placeholder="-XX:+UseStringDeduplication"
                          value={gJvmArgs} onChange={e => setGJvmArgs(e.target.value)} />
                        <button className="btn ghost sm" onClick={() => { app.setSettings({ jvmArgs: gJvmArgs.trim() }); app.toast('已保存全局 JVM 参数', 'success') }}>保存</button>
                      </div>
                    } />
                    <Row q={q} t="全局游戏窗口分辨率" hint="窗口宽 × 高，及全屏启动开关" ctl={
                      <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
                        <input className="input num" style={{ width: 76 }} type="number" value={gWinW} onChange={e => setGWinW(e.target.value)} />
                        <span className="muted">×</span>
                        <input className="input num" style={{ width: 76 }} type="number" value={gWinH} onChange={e => setGWinH(e.target.value)} />
                        <button className="btn ghost sm" onClick={() => { app.setSettings({ windowWidth: Number(gWinW) || 854, windowHeight: Number(gWinH) || 480 }); app.toast('已保存全局分辨率', 'success') }}>应用</button>
                        <Toggle checked={s.fullscreen} onChange={v => app.setSettings({ fullscreen: v })} label="全局全屏启动" />
                        <span className="small">全屏</span>
                      </div>
                    } />
                    <Row q={q} t="全局自动直连服务器" hint="留空不直连；如 mc.example.com:25565" ctl={
                      <div style={{ display: 'flex', gap: 6, width: 320 }}>
                        <input className="input" style={{ flex: 1 }} placeholder="mc.example.com:25565"
                          value={gAutoServer} onChange={e => setGAutoServer(e.target.value)} />
                        <button className="btn ghost sm" onClick={() => { app.setSettings({ autoServer: gAutoServer.trim() }); app.toast('已保存全局直连服务器', 'success') }}>保存</button>
                      </div>
                    } />
                  </Group>
                  <Group title="启动器行为与新建默认">
                    <Row q={q} t="启动器可见性" hint="退出最省内存。要接住崩溃诊断，启动器需要留着" ctl={
                      <Select ariaLabel="启动器可见性" width={190} value={s.visibility} onChange={v => app.setSettings({ visibility: v })} options={[
                        { value: 'hide', label: '启动后隐藏到托盘' },
                        { value: 'exit', label: '启动后退出启动器' },
                        { value: 'keep', label: '保持可见' },
                        { value: 'reopen', label: '游戏结束后重开' },
                      ]} />
                    } />
                    <Row q={q} t="启动前检查" hint="先看 Java、内存、前置模组和账户，有问题就拦住" ctl={<Toggle checked={s.preflight} onChange={v => app.setSettings({ preflight: v })} label="启动前检查" />} />
                    <Row q={q} t="新实例的版本隔离" hint="版本、库和资源始终只保留一份。设为「不隔离」时新实例将自动使用上方全局游戏设置" ctl={
                      <Select ariaLabel="新实例的版本隔离" width={210} value={s.isolation} onChange={v => app.setSettings({ isolation: v as 'off' | 'saves' | 'full' })} options={[
                        { value: 'full', label: '完全隔离（独立设置）' },
                        { value: 'saves', label: '只隔离存档（独立设置）' },
                        { value: 'off', label: '不隔离（使用全局设置）' },
                      ]} />
                    } />
                  </Group>
                </>
              )}

              {cat === 'env' && (
                <>
                  <Group title="Java">
                    {showJava && (
                      <div className="set-row set-row-stack">
                        <div className="set-row-top">
                          <div className="txt">
                            <div className="t">本机 Java</div>
                            <div className="hint">启动时按游戏版本自动选，也可在单个实例设置中指定。</div>
                          </div>
                          <button className="btn quiet sm" disabled={scanningJava} onClick={doRescanJava}>
                            <Icon name="refresh" size={13} />{scanningJava ? '扫描中…' : '重新扫描'}
                          </button>
                        </div>
                        {javas.length === 0 ? (
                          <p className="set-empty">还没有检测到 Java。</p>
                        ) : (
                          <ul className="java-list">
                            {javas.map(j => (
                              <li key={j.path}>
                                <span className="num">Java {j.major}</span>
                                <span className="mono" title={j.path}>{j.full_version}</span>
                                <span className="path" title={j.path}>{j.path}</span>
                              </li>
                            ))}
                          </ul>
                        )}
                      </div>
                    )}
                    {coreErr && matchQ(q, '核心连接异常', coreErr) && (
                      <div className="set-row">
                        <div className="txt"><div className="t">环境读取失败</div><div className="hint">{coreErr}</div></div>
                      </div>
                    )}
                  </Group>
                  <Group title="数据、缓存与配置备份">
                    <Row q={q} t="数据目录" hint="游戏、实例和账户都放在启动器程序旁边。" ctl={
                      <span className="set-path">
                        <span className="mono" title={sysInfo?.data_root ?? ''}>{sysInfo?.data_root ?? '读取中…'}</span>
                        <button className="btn ghost sm" onClick={() => openDataDir().then(() => app.toast('已打开数据目录', 'success')).catch(() => app.toast('打开失败', 'danger'))}><Icon name="folder" size={13} />打开</button>
                      </span>
                    } />
                    <Row q={q} t="临时缓存与资源占用"
                      hint={cache
                        ? `临时切片 ${formatBytes(cache.part_bytes)} (${cache.part_files} 文件) · 求助包 ${formatBytes(cache.help_bytes)} · 库/资源 ${formatBytes(cache.libraries_bytes + cache.assets_bytes)}`
                        : '统计中…'}
                      ctl={
                        <button className="btn soft sm" onClick={doClearCache}>
                          <Icon name="trash" size={13} />清理临时缓存
                        </button>
                      } />
                    <Row q={q} t="配置导出与导入" hint="导出时会自动剥离 CurseForge API Key 等敏感凭据" ctl={
                      <div style={{ display: 'flex', gap: 8 }}>
                        <button className="btn ghost sm" onClick={doExportConfig}><Icon name="download" size={13} />导出配置</button>
                        <button className="btn soft sm" onClick={doImportConfig}><Icon name="upload" size={13} />导入配置</button>
                      </div>
                    } />
                  </Group>
                </>
              )}

              {cat === 'download' && (
                <>
                  <Group title="游戏文件">
                    <Row q={q} t="下载源" hint="BMCLAPI 失败时会回退 Mojang 官方" ctl={
                      <Select ariaLabel="下载源" width={210} value={s.source} onChange={v => app.setSettings({ source: v })} options={[
                        { value: 'bmclapi', label: 'BMCLAPI 优先（推荐）' },
                        { value: 'official', label: '仅 Mojang 官方' },
                        { value: 'custom', label: '自定义镜像…' },
                      ]} />
                    } />
                    {s.source === 'custom' && (
                      <Row q={q} t="自定义镜像基址" hint="支持镜像根 URL，例如 https://bmclapi2.bangbang93.com" ctl={
                        <input className="input" style={{ width: 260 }} placeholder="https://example.com"
                          value={s.customMirror} onChange={e => app.setSettings({ customMirror: e.target.value })} />
                      } />
                    )}
                    <Row q={q} t="并发任务数" hint="同时下载的文件数，1 到 64；大文件（>=4MB）会自动启用分片加速" ctl={
                      <span className="set-slider">
                        <input type="range" min={1} max={64} value={s.concurrency} onChange={e => app.setSettings({ concurrency: Number(e.target.value) })} />
                        <span className="num small">{s.concurrency}</span>
                      </span>
                    } />
                  </Group>
                  <Group title="模组">
                    <Row q={q} t="CurseForge API key" hint="留空使用启动器内置的 key。填了就只用这一把" ctl={
                      <input className="input" type="password" autoComplete="off" spellCheck={false} style={{ width: 220 }}
                        placeholder="留空使用内置 key" value={s.curseforgeKey} onChange={e => app.setSettings({ curseforgeKey: e.target.value })} />
                    } />
                  </Group>
                  <Group title="网络">
                    <Row q={q} t="网络代理" hint="登录或下载连不上时，可切换系统代理、直连或手动 HTTP/SOCKS5 代理" ctl={
                      <Select ariaLabel="网络代理" width={200} value={s.proxy} onChange={v => app.setSettings({ proxy: v })} options={[
                        { value: 'system', label: '跟随系统代理' },
                        { value: 'direct', label: '直连' },
                        { value: 'manual', label: '手动指定代理…' },
                      ]} />
                    } />
                    {s.proxy === 'manual' && (
                      <Row q={q} t="代理服务器地址" hint="支持 http://、https:// 或 socks5:// 协议" ctl={
                        <input className="input mono" style={{ width: 260 }} placeholder="http://127.0.0.1:7890"
                          value={s.proxyUrl} onChange={e => app.setSettings({ proxyUrl: e.target.value })} />
                      } />
                    )}
                  </Group>
                </>
              )}

              {cat === 'privacy' && (
                <>
                  <Group title="报告">
                    <Row q={q} t="使用情况统计" hint="默认关闭，不会向外发送任何统计数据" ctl={<Toggle checked={s.telemetry} onChange={v => { app.setSettings({ telemetry: v }); app.toast(v ? '已开启统计（仅本地标记，不会上传）' : '已关闭统计', 'info') }} label="使用情况统计" />} />
                    <Row q={q} t="崩溃报告自动脱敏" hint="导出求助包时打码用户名、本机路径、令牌、API Key 和服务器地址" ctl={<Toggle checked={s.redact} onChange={v => app.setSettings({ redact: v })} label="崩溃报告自动脱敏" />} />
                  </Group>
                  {matchQ(q, '联网域名清单 透明', 'mojang bmclapi modrinth curseforge microsoft') && (
                    <section className="set-group">
                      <h3>联网域名清单（仅在主动操作时连接）</h3>
                      <div className="card pad">
                        <table className="domain-table">
                          <thead>
                            <tr><th>域名</th><th>用途</th></tr>
                          </thead>
                          <tbody>
                            <tr><td className="mono">piston-meta.mojang.com</td><td>官方版本清单与客户端资源索引</td></tr>
                            <tr><td className="mono">bmclapi2.bangbang93.com</td><td>国内镜像加速（可在下载设置切换或关闭）</td></tr>
                            <tr><td className="mono">api.modrinth.com</td><td>Modrinth 模组搜索与版本更新检查</td></tr>
                            <tr><td className="mono">api.curseforge.com</td><td>CurseForge 资源搜索与文件获取</td></tr>
                            <tr><td className="mono">login.microsoftonline.com</td><td>Microsoft OAuth2 设备码登录与刷新</td></tr>
                            <tr><td className="mono">api.minecraftservices.com</td><td>正版档案验证与皮肤下载</td></tr>
                          </tbody>
                        </table>
                      </div>
                    </section>
                  )}
                </>
              )}

              {cat === 'about' && matchQ(q, '关于 版本 更新 许可', 'PomeloLauncher Apache GitHub 文档 企划书') && (
                <div className="card about-box">
                  <div className="logo-big"><Logo size={56} /></div>
                  <div style={{ flex: 1, minWidth: 0 }}>
                    <div style={{ fontWeight: 700, fontSize: '1.1rem' }}>PomeloLauncher <span className="muted small num">{sysInfo?.app_version ? `v${sysInfo.app_version}` : 'v0.1.0'}</span></div>
                    <div className="muted small">柚子启动器 · Apache-2.0 洁净室实现</div>
                    <div className="links">
                      <button className="btn quiet sm" onClick={() => openExternalUrl('https://github.com/youziawa/PomeloLauncher').catch(e => app.toast(String(e), 'danger'))}><Icon name="external" size={13} />GitHub 仓库</button>
                      <button className="btn quiet sm" onClick={() => app.toast('文档位于仓库 docs/ 目录', 'info')}><Icon name="book" size={13} />文档</button>
                      <button className="btn quiet sm" onClick={() => app.toast('企划书：docs/项目企划书.md', 'info')}><Icon name="file" size={13} />企划书</button>
                    </div>
                  </div>
                </div>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  )
}
