/* 关于：独立一级页面（参考 HMCL 结构，含品牌作者、鸣谢、版权与开源依赖） */
import React, { useEffect, useState } from 'react'
import { useApp } from '../store'
import { Icon, Logo } from '../ui'
import { getSystemInfo, openExternalUrl, SystemInfo } from '../desktop'

interface CreditItem {
  titleKey: 'about.creditBangTitle' | 'about.creditMcmodTitle' | 'about.creditContribTitle' | 'about.creditQlutTitle'
  descKey: 'about.creditBangDesc' | 'about.creditMcmodDesc' | 'about.creditContribDesc' | 'about.creditQlutDesc'
  badgeKey: 'about.creditBangBadge' | 'about.creditMcmodBadge' | 'about.creditContribBadge' | 'about.creditQlutBadge'
  icon: string
  url?: string
}

const CREDITS: CreditItem[] = [
  {
    titleKey: 'about.creditBangTitle',
    descKey: 'about.creditBangDesc',
    badgeKey: 'about.creditBangBadge',
    icon: 'zap',
    url: 'https://bmclapidoc.bangbang93.com/',
  },
  {
    titleKey: 'about.creditMcmodTitle',
    descKey: 'about.creditMcmodDesc',
    badgeKey: 'about.creditMcmodBadge',
    icon: 'book',
    url: 'https://www.mcmod.cn/',
  },
  {
    titleKey: 'about.creditContribTitle',
    descKey: 'about.creditContribDesc',
    badgeKey: 'about.creditContribBadge',
    icon: 'heart',
    url: 'https://github.com/youziawa/PomeloLauncher/graphs/contributors',
  },
  {
    titleKey: 'about.creditQlutTitle',
    descKey: 'about.creditQlutDesc',
    badgeKey: 'about.creditQlutBadge',
    icon: 'palette',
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
  const app = useApp()
  const t = app.t
  const [sysInfo, setSysInfo] = useState<SystemInfo | null>(null)
  const [showDeps, setShowDeps] = useState(false)

  useEffect(() => {
    getSystemInfo().then(setSysInfo).catch(() => {})
  }, [])

  const openUrl = (url: string) => {
    openExternalUrl(url).catch(e => app.toast(String(e), 'danger'))
  }

  const versionText = sysInfo?.app_version ? `v${sysInfo.app_version}` : 'v0.1.0'

  return (
    <div className="page about-page">
      <div className="page-head">
        <div>
          <h1>{t('about.title')}</h1>
          <p className="muted">{t('about.subtitle')}</p>
        </div>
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
              <span className="pill accent">GPL-3.0-only</span>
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
                <div className="about-credit-icon">
                  <Icon name={item.icon} size={18} />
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
