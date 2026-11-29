/* 设置：左侧分类，右侧只显示当前一类。搜索会跳到有匹配项的分类。 */
import React, { useEffect, useState } from 'react'
import { useApp } from '../store'
import { Icon, Toggle, Logo, Select } from '../ui'
import { ACCENTS } from '../mock'
import { isDesktop, getSystemInfo, listJava, openDataDir, SystemInfo, JavaInfo } from '../desktop'

const matchQ = (q: string, t: string, hint = '') => q === '' || (t + hint).toLowerCase().includes(q.toLowerCase())

type CatId = 'look' | 'launch' | 'env' | 'download' | 'privacy' | 'about'

const CATS: { id: CatId; label: string; icon: string; blurb: string; index: string }[] = [
  { id: 'look', label: '外观', icon: 'palette', blurb: '主题、颜色和界面怎么显示。', index: '主题模式 主题色 壁纸 界面动效 字号缩放 浅色 深色 系统' },
  { id: 'launch', label: '启动', icon: 'play', blurb: '启动器窗口，以及新实例的默认参数。', index: '启动器可见性 托盘 内存 启动前检查 preflight 版本隔离 存档' },
  { id: 'env', label: '环境', icon: 'cpu', blurb: '本机 Java 和启动器的数据放在哪。', index: 'java 运行时 数据目录 扫描 桌面 演示' },
  { id: 'download', label: '下载', icon: 'download', blurb: '游戏文件从哪下，模组源和网络怎么走。', index: '下载源 bmclapi mojang 并发 curseforge api key 代理' },
  { id: 'privacy', label: '隐私', icon: 'shield', blurb: '统计和崩溃报告里会不会带上本机信息。', index: '使用情况统计 崩溃报告 脱敏' },
  { id: 'about', label: '关于', icon: 'info', blurb: '版本、文档和欢迎向导。', index: '关于 版本 更新 github 文档 企划书 向导 pomelo' },
]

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
  const [desktop, setDesktop] = useState<SystemInfo | null>(null)
  const [javas, setJavas] = useState<JavaInfo[]>([])
  const [coreErr, setCoreErr] = useState<string | null>(null)
  const desktopMode = isDesktop()

  const refreshCore = () => {
    if (!desktopMode) return
    getSystemInfo().then(setDesktop).catch(e => setCoreErr(String(e)))
    listJava().then(setJavas).catch(e => setCoreErr(String(e)))
  }
  useEffect(() => {
    refreshCore()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const visible = CATS.filter(c => matchQ(q, `${c.label} ${c.blurb} ${c.index}`))
  const visibleIds = visible.map(c => c.id).join(',')
  useEffect(() => {
    const ids = visibleIds.split(',').filter(Boolean) as CatId[]
    if (q && !ids.includes(cat) && ids[0]) setCat(ids[0])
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
              aria-current={c.id === cat ? 'true' : undefined} onClick={() => setCat(c.id)}>
              <Icon name={c.icon} size={16} />
              <span>{c.label}</span>
            </button>
          ))}
        </nav>

        <div className="set-pane">
          {visible.length === 0 ? (
            <p className="set-empty">没有找到「{q}」。换个词，或清空搜索。</p>
          ) : (
          <>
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
              <Group title="窗口">
                <Row q={q} t="启动器可见性" hint="退出最省内存。要接住崩溃，启动器需要留着" ctl={
                  <Select ariaLabel="启动器可见性" width={190} value={s.visibility} onChange={v => app.setSettings({ visibility: v })} options={[
                    { value: 'hide', label: '启动后隐藏到托盘' },
                    { value: 'exit', label: '启动后退出启动器' },
                    { value: 'keep', label: '保持可见' },
                    { value: 'reopen', label: '游戏结束后重开' },
                  ]} />
                } />
              </Group>
              <Group title="新实例默认值">
                <Row q={q} t="默认内存分配" hint="只影响之后新建的实例，已有实例在自己的设置里改" ctl={
                  <span className="set-slider">
                    <input type="range" min={1024} max={16384} step={512} value={s.memory} onChange={e => app.setSettings({ memory: Number(e.target.value) })} />
                    <span className="num small">{s.memory / 1024} GB</span>
                  </span>
                } />
                <Row q={q} t="启动前检查" hint="先看 Java、内存、前置模组和账户，有问题就拦住" ctl={<Toggle checked={s.preflight} onChange={v => app.setSettings({ preflight: v })} label="启动前检查" />} />
                <Row q={q} t="新实例的版本隔离" hint="版本、库和资源始终只保留一份。这项决定新实例的模组、存档放在哪" ctl={
                  <Select ariaLabel="新实例的版本隔离" width={210} value={s.isolation} onChange={v => app.setSettings({ isolation: v as 'off' | 'saves' | 'full' })} options={[
                    { value: 'full', label: '完全隔离' },
                    { value: 'saves', label: '只隔离存档' },
                    { value: 'off', label: '不隔离' },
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
                        <div className="hint">启动时按游戏版本自动选。这里是扫描到的运行时。</div>
                      </div>
                      {desktopMode && <button className="btn quiet sm" onClick={refreshCore}><Icon name="refresh" size={13} />重新扫描</button>}
                    </div>
                    {desktopMode ? (
                      javas.length === 0
                        ? <p className="set-empty">还没有检测到 Java。</p>
                        : <ul className="java-list">
                          {javas.map(j => (
                            <li key={j.path}>
                              <span className="num">Java {j.major}</span>
                              <span className="mono" title={j.path}>{j.full_version}</span>
                              <span className="path" title={j.path}>{j.path}</span>
                            </li>
                          ))}
                        </ul>
                    ) : <p className="set-empty">浏览器里不扫描本机 Java。桌面版会在这里列出。</p>}
                  </div>
                )}
                {coreErr && matchQ(q, '核心连接异常', coreErr) && (
                  <div className="set-row">
                    <div className="txt"><div className="t">环境读取失败</div><div className="hint">{coreErr}</div></div>
                  </div>
                )}
              </Group>
              <Group title="数据">
                <Row q={q} t="数据目录" hint="实例、版本、日志和账户都在这里。程序旁放 portable.flag 会改成随身目录" ctl={
                  desktop ? (
                    <span className="set-path">
                      <span className="mono" title={desktop.data_root}>{desktop.data_root}</span>
                      <button className="btn ghost sm" onClick={() => openDataDir().then(() => app.toast('已打开数据目录', 'success')).catch(() => app.toast('打开失败', 'danger'))}><Icon name="folder" size={13} />打开</button>
                    </span>
                  ) : (
                    <span className="set-path">
                      <span className="mono">浏览器本地</span>
                      <button className="btn ghost sm" onClick={() => app.toast('演示模式没有本机数据目录', 'info')}><Icon name="folder" size={13} />打开</button>
                    </span>
                  )
                } />
                <Row q={q} t="运行模式" hint={desktop ? '设置和实例由本机核心保存' : '当前是浏览器演示，设置只存在这个浏览器里'} ctl={
                  desktop ? <span className="chip success">桌面版</span> : <span className="chip outline">演示</span>
                } />
              </Group>
            </>
          )}

          {cat === 'download' && (
            <>
              <Group title="游戏文件">
                <Row q={q} t="下载源" hint="BMCLAPI 失败时会改下 Mojang 官方" ctl={
                  <Select ariaLabel="下载源" width={210} value={s.source} onChange={v => app.setSettings({ source: v })} options={[
                    { value: 'bmclapi', label: 'BMCLAPI 优先（推荐）' },
                    { value: 'official', label: '仅 Mojang 官方' },
                    { value: 'custom', label: '自定义镜像…' },
                  ]} />
                } />
                <Row q={q} t="并发任务数" hint="同时下载的文件数，1 到 64" ctl={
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
                <Row q={q} t="网络代理" hint="登录或下载连不上时，可以改成跟随系统或直连" ctl={
                  <Select ariaLabel="网络代理" width={200} value={s.proxy} onChange={v => app.setSettings({ proxy: v })} options={[
                    { value: 'system', label: '跟随系统代理' },
                    { value: 'direct', label: '直连' },
                    { value: 'manual', label: '手动 HTTP / SOCKS5…' },
                  ]} />
                } />
              </Group>
            </>
          )}

          {cat === 'privacy' && (
            <Group title="报告">
              <Row q={q} t="使用情况统计" hint="默认关闭，现在不会向外发送" ctl={<Toggle checked={s.telemetry} onChange={v => { app.setSettings({ telemetry: v }); app.toast(v ? '已开启统计（不会发送）' : '已关闭统计', 'info') }} label="使用情况统计" />} />
              <Row q={q} t="崩溃报告自动脱敏" hint="导出求助包时打码用户名、本机路径、令牌和服务器地址" ctl={<Toggle checked={s.redact} onChange={v => app.setSettings({ redact: v })} label="崩溃报告自动脱敏" />} />
            </Group>
          )}

          {cat === 'about' && matchQ(q, '关于 版本 更新 许可 向导', 'PomeloLauncher Apache GitHub 文档 企划书') && (
            <div className="card about-box">
              <div className="logo-big"><Logo size={56} /></div>
              <div style={{ flex: 1, minWidth: 0 }}>
                <div style={{ fontWeight: 700, fontSize: '1.1rem' }}>PomeloLauncher <span className="muted small num">{desktop?.app_version ?? 'v0.1.0'}</span></div>
                <div className="muted small">柚子启动器 · Apache-2.0</div>
                <div className="links">
                  <button className="btn quiet sm" onClick={() => app.toast('仓库：github.com/youziawa/PomeloLauncher')}><Icon name="external" size={13} />GitHub</button>
                  <button className="btn quiet sm" onClick={() => app.toast('文档在仓库 docs 目录')}><Icon name="book" size={13} />文档</button>
                  <button className="btn quiet sm" onClick={() => app.toast('企划书：docs/项目企划书.md')}><Icon name="file" size={13} />企划书</button>
                </div>
              </div>
              <div className="about-actions">
                <button className="btn soft sm" onClick={() => app.toast('当前已是这个构建', 'success')}><Icon name="refresh" size={13} />检查更新</button>
                <button className="btn ghost sm" onClick={app.openWizard}><Icon name="zap" size={13} />重看欢迎向导</button>
              </div>
            </div>
          )}
          </>
          )}
        </div>
      </div>
    </div>
  )
}
