import React, { useEffect, useState } from 'react'
import { useApp } from '../store/AppStore'
import { Icon, Logo } from './Primitives'
import { LocaleSetting } from '../i18n'
import { ACCENTS, accentLabel } from '../types'
import {
  listGameFolders, detectOfficialFolder, addGameFolder, pickGameFolder, isCancelledError,
  GameFolderInfo,
} from '../api/desktop'

export function OnboardingWizard() {
  const app = useApp()
  const t = app.t
  const s = app.settings
  const [step, setStep] = useState<0 | 1 | 2>(0)
  const [folders, setFolders] = useState<GameFolderInfo[]>([])
  const [officialPath, setOfficialPath] = useState<string | null>(null)
  const [busyFolder, setBusyFolder] = useState(false)

  useEffect(() => {
    listGameFolders().then(setFolders).catch(() => {})
    detectOfficialFolder().then(setOfficialPath).catch(() => {})
  }, [])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !app.modal) {
        app.completeOnboarding()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [app.modal])

  const activeFolder = folders.find(f => f.active) ?? folders[0]

  const linkOfficial = async () => {
    if (!officialPath || busyFolder) return
    setBusyFolder(true)
    try {
      const list = await addGameFolder(officialPath, '.minecraft')
      setFolders(list)
      await app.reloadInstances()
      app.toast(t('wiz.officialLinked'), 'success')
    } catch (e) {
      app.toast(String(e), 'danger')
    } finally {
      setBusyFolder(false)
    }
  }

  const pickFolder = async () => {
    if (busyFolder) return
    setBusyFolder(true)
    try {
      const dir = await pickGameFolder()
      const name = dir.split(/[\\/]/).filter(Boolean).pop() || '.minecraft'
      const list = await addGameFolder(dir, name)
      setFolders(list)
      await app.reloadInstances()
      app.toast(t('wiz.folderAdded'), 'success')
    } catch (e) {
      if (!isCancelledError(e)) app.toast(String(e), 'danger')
    } finally {
      setBusyFolder(false)
    }
  }

  return (
    <div className="onboarding-backdrop" role="dialog" aria-modal="true" aria-label={t('wiz.title')}>
      <div className="onboarding-card">
        <div className="onboarding-head">
          <div className="onboarding-brand">
            <Logo />
            <div>
              <h2>{t('wiz.title')}</h2>
              <p className="muted small">{t('wiz.subtitle')}</p>
            </div>
          </div>
          <div className="onboarding-steps" aria-label={t('wiz.stepProgress')}>
            {[0, 1, 2].map(idx => (
              <span key={idx} className={`onboarding-dot ${step === idx ? 'active' : step > idx ? 'done' : ''}`} />
            ))}
          </div>
        </div>

        <div className="onboarding-body">
          {step === 0 && (
            <div className="onboarding-pane">
              <div className="onboarding-section">
                <label className="onboarding-label">{t('set.lang')}</label>
                <div className="segmented">
                  {([
                    ['zh-Hans', '简体中文'],
                    ['zh-Hant', '繁體中文'],
                    ['en', 'English'],
                    ['system', t('set.langSystem')],
                  ] as [LocaleSetting, string][]).map(([code, label]) => (
                    <button key={code} type="button" className={s.language === code ? 'active' : ''}
                      onClick={() => app.setSettings({ language: code })}>
                      {label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="onboarding-section">
                <label className="onboarding-label">{t('set.themeMode')}</label>
                <div className="segmented">
                  {([
                    ['light', t('set.themeLight')],
                    ['dark', t('set.themeDark')],
                    ['system', t('set.themeSystem')],
                  ] as const).map(([mode, label]) => (
                    <button key={mode} type="button" className={s.theme === mode ? 'active' : ''}
                      onClick={() => app.setSettings({ theme: mode })}>
                      {label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="onboarding-section">
                <label className="onboarding-label">{t('set.accent')}</label>
                <div className="swatches">
                  {ACCENTS.map(a => {
                    const name = accentLabel(a.key)
                    return (
                      <button key={a.key} type="button"
                        className={`swatch ${s.accent === a.key ? 'active' : ''}`}
                        style={{ background: a.l }}
                        title={name} aria-label={name}
                        onClick={() => app.setSettings({ accent: a.key })}
                      />
                    )
                  })}
                </div>
              </div>
            </div>
          )}

          {step === 1 && (
            <div className="onboarding-pane">
              <p className="muted small" style={{ marginTop: 0 }}>{t('wiz.accDesc')}</p>
              {app.hasVerifiedMsa ? (
                <div className="card pad" style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
                  <Icon name="check" size={18} />
                  <div className="grow">
                    <div style={{ fontWeight: 600 }}>{t('wiz.accReady', { count: app.accounts.length })}</div>
                    <div className="muted small">{app.accounts.map(a => a.name).join(' · ')}</div>
                  </div>
                  <button type="button" className="btn soft sm" onClick={() => app.openModal({ type: 'add-account' })}>
                    <Icon name="plus" size={13} />{t('wiz.accAddMore')}
                  </button>
                </div>
              ) : (
                <div className="card pad" style={{ display: 'flex', flexDirection: 'column', gap: 10, alignItems: 'flex-start' }}>
                  <div style={{ fontWeight: 600, display: 'flex', alignItems: 'center', gap: 6 }}>
                    <Icon name="shield" size={16} />{t('wiz.accEmptyTitle')}
                  </div>
                  <div className="muted small">{t('wiz.accEmptyHint')}</div>
                  <button type="button" className="btn primary" onClick={() => app.openModal({ type: 'add-account' })}>
                    <Icon name="shield" size={14} />{t('wiz.accLoginBtn')}
                  </button>
                </div>
              )}
            </div>
          )}

          {step === 2 && (
            <div className="onboarding-pane">
              <div className="onboarding-section">
                <label className="onboarding-label">{t('wiz.dirLabel')}</label>
                <div className="card pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                  <div className="small mono" style={{ wordBreak: 'break-all' }}>
                    {activeFolder?.path || '.minecraft'}
                  </div>
                  <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                    {officialPath && (
                      <button type="button" className="btn soft sm" disabled={busyFolder} onClick={() => void linkOfficial()}>
                        <Icon name="globe" size={13} />{t('wiz.linkOfficial')}
                      </button>
                    )}
                    <button type="button" className="btn ghost sm" disabled={busyFolder} onClick={() => void pickFolder()}>
                      <Icon name="folder" size={13} />{t('wiz.pickFolder')}
                    </button>
                  </div>
                </div>
              </div>

              <div className="onboarding-section">
                <label className="onboarding-label">{t('set.dlSource')}</label>
                <div className="segmented">
                  <button type="button" className={s.source === 'bmclapi' ? 'active' : ''}
                    onClick={() => app.setSettings({ source: 'bmclapi' })}>
                    {t('wiz.srcMirror')}
                  </button>
                  <button type="button" className={s.source === 'official' ? 'active' : ''}
                    onClick={() => app.setSettings({ source: 'official' })}>
                    {t('wiz.srcOfficial')}
                  </button>
                </div>
                <div className="muted small" style={{ marginTop: 6 }}>{t('wiz.srcHint')}</div>
              </div>
            </div>
          )}
        </div>

        <div className="onboarding-foot">
          <button type="button" className="btn ghost sm" onClick={() => app.completeOnboarding()}>
            {t('wiz.skip')}
          </button>
          <span className="grow" />
          {step > 0 && (
            <button type="button" className="btn ghost" onClick={() => setStep(prev => (prev - 1) as 0 | 1 | 2)}>
              {t('wiz.prev')}
            </button>
          )}
          {step < 2 ? (
            <button type="button" className="btn primary" onClick={() => setStep(prev => (prev + 1) as 0 | 1 | 2)}>
              {t('wiz.next')}
            </button>
          ) : (
            <button type="button" className="btn primary" onClick={() => app.completeOnboarding()}>
              {t('wiz.finish')}
            </button>
          )}
        </div>
      </div>
    </div>
  )
}
