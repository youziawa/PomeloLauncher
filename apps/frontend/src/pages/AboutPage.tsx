/* 关于：独立一级页面（参考 HMCL 结构，含品牌作者、鸣谢、版权与开源依赖） */
import React, { useEffect, useState } from 'react'
import { useDownloads, useSettings, useUi } from '../store/AppStore'
import { Icon, Logo, Select, Toggle } from '../components/Primitives'
import { MarkdownView } from '../components/MarkdownView'
import { getSystemInfo, openExternalUrl, SystemInfo } from '../api/desktop'
import bangbangAvatar from '../assets/credits/bangbang93.png'
import lucasAvatar from '../assets/credits/lucasandrew.webp'
import mcmodLogo from '../assets/credits/mcmod.png'
import contributorsLogo from '../assets/credits/contributors.png'
import qutcraftLogo from '../assets/credits/qutcraft.png'

interface CreditItem {
  titleKey: 'about.creditBangTitle' | 'about.creditLucasTitle' | 'about.creditMcmodTitle' | 'about.creditContribTitle' | 'about.creditQlutTitle'
  descKey: 'about.creditBangDesc' | 'about.creditLucasDesc' | 'about.creditMcmodDesc' | 'about.creditContribDesc' | 'about.creditQlutDesc'
  badgeKey: 'about.creditBangBadge' | 'about.creditLucasBadge' | 'about.creditMcmodBadge' | 'about.creditContribBadge' | 'about.creditQlutBadge'
  icon: string
  avatar?: string
  contain?: boolean
  url?: string
}

const CREDITS: CreditItem[] = [
  {
    titleKey: 'about.creditBangTitle',
    descKey: 'about.creditBangDesc',
    badgeKey: 'about.creditBangBadge',
    icon: 'zap',
    avatar: bangbangAvatar,
    url: 'https://bmclapidoc.bangbang93.com/',
  },
  {
    titleKey: 'about.creditLucasTitle',
    descKey: 'about.creditLucasDesc',
    badgeKey: 'about.creditLucasBadge',
    icon: 'zap',
    avatar: lucasAvatar,
    url: 'https://blog.lris625.top/',
  },
  {
    titleKey: 'about.creditMcmodTitle',
    descKey: 'about.creditMcmodDesc',
    badgeKey: 'about.creditMcmodBadge',
    icon: 'book',
    avatar: mcmodLogo,
    contain: true,
    url: 'https://www.mcmod.cn/',
  },
  {
    titleKey: 'about.creditContribTitle',
    descKey: 'about.creditContribDesc',
    badgeKey: 'about.creditContribBadge',
    icon: 'heart',
    avatar: contributorsLogo,
    url: 'https://github.com/youziawa/PomeloLauncher/graphs/contributors',
  },
  {
    titleKey: 'about.creditQlutTitle',
    descKey: 'about.creditQlutDesc',
    badgeKey: 'about.creditQlutBadge',
    icon: 'palette',
    avatar: qutcraftLogo,
    url: 'https://blog.qutcraft.cn',
  },
]

const OPEN_SOURCE_DEPS = [
  { name: 'Tauri 2', license: 'Apache-2.0 / MIT', descKey: 'about.depTauri' as const },
  { name: 'Rust · Tokio · Reqwest · Serde', license: 'MIT / Apache-2.0', descKey: 'about.depRust' as const },
  { name: 'React 18 · TypeScript · Vite', license: 'MIT / Apache-2.0', descKey: 'about.depFrontend' as const },
  { name: 'skinview3d', license: 'MIT', descKey: 'about.depSkinview' as const },
]

export default function About() {
  const ui = useUi()
  const settingsCtx = useSettings()
  const downloadsCtx = useDownloads()
  const app = { ...ui, ...settingsCtx, applyingUpdate: downloadsCtx.applyingUpdate, applyAppUpdate: downloadsCtx.applyAppUpdate }
  const t = settingsCtx.t
  const [sysInfo, setSysInfo] = useState<SystemInfo | null>(null)
  const [showDeps, setShowDeps] = useState(false)

  useEffect(() => {
    getSystemInfo().then(setSysInfo).catch(() => {})
  }, [])

  const openUrl = (url: string) => {
    openExternalUrl(url).catch(e => app.toast(String(e), 'danger'))
  }

  const versionText = sysInfo?.app_version ? `v${sysInfo.app_version}` : 'v0.5.0'

  return (
    <div className="page about-page">
      <div className="page-head">
        <h1>{t('about.title')}</h1>
      </div>

      {/* 顶部品牌、作者与快捷链接 */}
      <section className="card about-hero">
        <div className="about-hero-top">
          <div className="about-logo-wrap">
            <Logo size={60} />
          </div>
          <div className="about-hero-meta">
            <div className="about-title-row">
              <h2>PomeloLauncher</h2>
              <span className="pill num">{versionText}</span>
              <span className="pill accent">MIT</span>
            </div>
            <p className="muted">{t('about.tagline')}</p>
            <div className="about-author-row">
              <span className="about-author-chip">
                <Icon name="user" size={14} />
                <span>{t('about.authorLabel')}: <b>youziawa</b></span>
              </span>
              {sysInfo?.platform && (
                <span className="muted small num">
                  {sysInfo.platform}
                </span>
              )}
            </div>
          </div>
        </div>

        <div className="about-quick-links">
          <button className="btn primary sm" onClick={() => openUrl('https://www.youziawa.top')}>
            <Icon name="globe" size={14} />{t('about.btnHomepage')}
          </button>
          <button className="btn soft sm" onClick={() => openUrl('https://github.com/youziawa/PomeloLauncher')}>
            <Icon name="code" size={14} />{t('about.btnRepo')}
          </button>
          <button className="btn quiet sm" onClick={() => openUrl('https://github.com/youziawa/PomeloLauncher/issues')}>
            <Icon name="alert" size={14} />{t('about.btnIssue')}
          </button>
        </div>
      </section>

      {/* 软件更新 */}
      <section className="card about-section">
        <div className="about-section-head">
          <h3><Icon name="refresh" size={16} />{t('upd.title')}</h3>
          <span className="muted small num">{versionText}</span>
        </div>
        <div style={{ display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: 12, marginBottom: 12 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <span className="small muted">{t('upd.channel')}</span>
            <Select
              ariaLabel={t('upd.channel')}
              width={175}
              value={app.settings.updateChannel}
              onChange={v => {
                const next = v === 'beta' ? 'beta' : 'stable'
                app.setSettings({ updateChannel: next })
                void app.checkForUpdate(true, next)
              }}
              options={[
                { value: 'stable', label: t('upd.channelStable') },
                { value: 'beta', label: t('upd.channelBeta') },
              ]}
            />
          </div>
          <label style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: 'pointer' }}>
            <Toggle
              checked={app.settings.autoCheckUpdate}
              onChange={v => app.setSettings({ autoCheckUpdate: v })}
              label={t('upd.autoCheck')}
            />
            <span className="small">{t('upd.autoCheck')}</span>
          </label>
          <span className="spacer" />
          <button
            className="btn soft sm"
            disabled={app.checkingUpdate}
            onClick={() => void app.checkForUpdate(false)}
          >
            <Icon name="refresh" size={14} />{app.checkingUpdate ? t('upd.checking') : t('upd.checkBtn')}
          </button>
        </div>
        {app.appUpdate && (
          app.appUpdate.has_update ? (
            <div style={{ padding: 12, borderRadius: 12, border: '1px solid var(--primary)', background: 'var(--surface-soft)' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap', marginBottom: 6 }}>
                <b>{t('upd.foundTitle', { ver: app.appUpdate.latest_version })}</b>
                {app.appUpdate.prerelease && <span className="chip accent">{t('upd.prerelease')}</span>}
                {app.appUpdate.published_at && (
                  <span className="muted small num">{app.appUpdate.published_at.slice(0, 10)}</span>
                )}
              </div>
              {app.appUpdate.notes && (
                <div className="about-update-notes">
                  <MarkdownView content={app.appUpdate.notes} />
                </div>
              )}
              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                {app.appUpdate.download_url ? (
                  <button
                    className="btn primary sm"
                    disabled={app.applyingUpdate}
                    onClick={() => app.appUpdate && void app.applyAppUpdate(app.appUpdate)}
                  >
                    <Icon name="download" size={14} />{app.applyingUpdate ? t('upd.updating') : t('upd.downloadInstall')}
                  </button>
                ) : (
                  <span className="small muted">{t('upd.noAsset')}</span>
                )}
                <button
                  className="btn soft sm"
                  onClick={() => app.appUpdate && app.openModal({ type: 'app-update', info: app.appUpdate })}
                >
                  {t('upd.viewDetails')}
                </button>
                <button className="btn ghost sm" onClick={() => app.appUpdate && openUrl(app.appUpdate.html_url)}>
                  <Icon name="external" size={14} />{t('upd.openRelease')}
                </button>
              </div>
            </div>
          ) : (
            <p className="small muted" style={{ margin: 0 }}>
              {t('upd.upToDate', { ver: app.appUpdate.current_version })}
            </p>
          )
        )}
      </section>

      {/* 鸣谢 */}
      <section className="card about-section">
        <div className="about-section-head">
          <h3><Icon name="heart" size={16} />{t('about.creditsTitle')}</h3>
          <span className="muted small">{t('about.creditsSub')}</span>
        </div>
        <div className="about-credits">
          {CREDITS.map(item => {
            const inner = (
              <>
                <div className={`about-credit-icon${item.contain ? ' contain' : ''}`}>
                  {item.avatar ? (
                    <img src={item.avatar} alt={t(item.titleKey)} draggable={false} />
                  ) : (
                    <Icon name={item.icon} size={18} />
                  )}
                </div>
                <div className="about-credit-body">
                  <div className="about-credit-top">
                    <span className="about-credit-name">{t(item.titleKey)}</span>
                    <span className="pill">{t(item.badgeKey)}</span>
                  </div>
                  <p className="muted small">{t(item.descKey)}</p>
                </div>
                {item.url && <Icon name="external" size={14} className="about-credit-ext" />}
              </>
            )
            return item.url ? (
              <button
                key={item.titleKey}
                type="button"
                className="about-credit-card clickable"
                onClick={() => openUrl(item.url!)}
              >
                {inner}
              </button>
            ) : (
              <div key={item.titleKey} className="about-credit-card">
                {inner}
              </div>
            )
          })}
        </div>
      </section>

      {/* 开源协议、版权声明与依赖 */}
      <section className="card about-section">
        <div className="about-section-head">
          <h3><Icon name="shield" size={16} />{t('about.legalTitle')}</h3>
          <button
            type="button"
            className="btn quiet sm"
            onClick={() => openUrl('https://github.com/youziawa/PomeloLauncher/blob/main/LICENSE')}
          >
            <Icon name="external" size={13} />{t('about.viewLicense')}
          </button>
        </div>

        <div className="about-legal-list">
          <div className="about-legal-item">
            <h4>{t('about.licenseHeading')}</h4>
            <p className="muted small">{t('about.licenseBody')}</p>
          </div>
          <div className="about-legal-item">
            <h4>{t('about.copyrightHeading')}</h4>
            <p className="muted small">{t('about.copyrightMc')}</p>
            <p className="muted small">{t('about.copyrightRes')}</p>
          </div>
        </div>

        <div className="about-deps-wrap">
          <button
            type="button"
            className="btn quiet sm about-deps-toggle"
            onClick={() => setShowDeps(v => !v)}
            aria-expanded={showDeps}
          >
            <Icon name={showDeps ? 'chevron-down' : 'chevron-right'} size={14} />
            {t('about.depsToggle')}
            <span className="muted small num">({OPEN_SOURCE_DEPS.length})</span>
          </button>

          {showDeps && (
            <div className="about-deps-list">
              {OPEN_SOURCE_DEPS.map(dep => (
                <div key={dep.name} className="about-dep-row">
                  <div>
                    <div className="about-dep-name">{dep.name}</div>
                    <div className="muted small">{t(dep.descKey)}</div>
                  </div>
                  <span className="pill num">{dep.license}</span>
                </div>
              ))}
            </div>
          )}
        </div>
      </section>
    </div>
  )
}
