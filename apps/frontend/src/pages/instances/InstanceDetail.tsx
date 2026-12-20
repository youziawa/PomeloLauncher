/* 实例详情页壳：头部信息、目录菜单与 8 个真文件系统 Tab */
import React, { useEffect, useRef, useState } from 'react'
import { useApp } from '../../store/AppStore'
import type { InstanceDetailTab } from '../../store/UiContext'
import { Icon, InstanceIcon, LoaderChip, Empty, DropdownMenu, TagDot } from '../../components/Primitives'
import { shouldShowMcVersionBadge } from '../../utils/mcVersion'
import { openInstanceSubdir } from '../../api/desktop'
import { formatPlayTime, isolationLabel } from '../../types'
import { ModsTab } from './detail/ModsTab'
import { ResourcePacksTab, ShadersTab } from './detail/PacksTab'
import { SavesTab } from './detail/SavesTab'
import { ServersTab } from './detail/ServersTab'
import { ScreenshotsTab } from './detail/ScreenshotsTab'
import { LogsTab } from './detail/LogsTab'
import { SettingsTab } from './detail/SettingsTab'

export function InstanceDetail({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const inst = app.instances.find(i => i.id === id)
  const [tab, setTab] = useState<InstanceDetailTab>(() => app.detailTabRequest ?? 'mods')
  const prevIdRef = useRef(id)

  useEffect(() => {
    if (app.detailTabRequest) {
      setTab(app.detailTabRequest)
      app.clearDetailTabRequest()
      prevIdRef.current = id
      return
    }
    if (prevIdRef.current !== id) {
      setTab('mods')
      prevIdRef.current = id
    }
  }, [id, app.detailTabRequest, app.clearDetailTabRequest])

  if (!inst) return <Empty title={t('detail.notFound')} action={<button className="btn soft" onClick={() => app.openDetail(null)}>{t('detail.backList')}</button>} />

  const openSub = (sub: string) => {
    openInstanceSubdir(id, sub).catch(e => app.toast(String(e), 'danger'))
  }

  const TABS: { id: InstanceDetailTab; label: string }[] = [
    { id: 'mods', label: t('tab.mods') },
    { id: 'resourcepacks', label: t('tab.resourcepacks') },
    { id: 'shaders', label: t('tab.shaders') },
    { id: 'saves', label: t('tab.saves') },
    { id: 'servers', label: t('tab.servers') },
    { id: 'screenshots', label: t('tab.screenshots') },
    { id: 'logs', label: t('tab.logs') },
    { id: 'settings', label: t('tab.settings') },
  ]

  const eff = app.resolveInstanceDisplay(inst)

  return (
    <div>
      <div className="detail-head">
        <button className="iconbtn" onClick={() => app.openDetail(null)} aria-label={t('detail.backAria')}><Icon name="chevron-left" /></button>
        <InstanceIcon kind={inst.icon} version={inst.mcVersion} size="sm" instanceId={inst.id} hasCustomIcon={inst.hasCustomIcon} />
        <div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <TagDot tag={inst.tag} />
            <div className="name">{inst.name}</div>
            {inst.favorite && <span style={{ color: 'var(--warning)' }}>★</span>}
          </div>
          <div className="chips">
            {shouldShowMcVersionBadge(inst.name, inst.mcVersion) && (
              <span className="chip outline num">{inst.mcVersion}</span>
            )}
            <LoaderChip loader={inst.loader} version={inst.loaderVersion} />
            <span className={`chip ${eff.usesGlobal ? 'primary' : 'outline'}`}>
              {eff.usesGlobal
                ? `${t('home.globalBadge')} · ${isolationLabel(eff.effectiveIsolation)}`
                : isolationLabel(eff.effectiveIsolation)}
            </span>
            <span className="chip">{eff.javaLabel}</span>
            <span className="chip outline num">{t('mem.chipFixed', { val: (eff.memoryMB / 1024).toFixed(1) })}</span>
            {formatPlayTime(inst.playTimeSecs) && <span className="chip outline num">{formatPlayTime(inst.playTimeSecs)}</span>}
          </div>
        </div>
        <span className="spacer" />
        <DropdownMenu
          label={t('detail.openDir')}
          icon="folder"
          ariaLabel={t('detail.openDir')}
          minWidth={184}
          onSelect={openSub}
          items={[
            { key: 'root', label: t('detail.dirRoot'), icon: 'folder' },
            { key: 'mods', label: t('detail.dirMods'), icon: 'package' },
            { key: 'saves', label: t('detail.dirSaves'), icon: 'globe' },
            { key: 'resourcepacks', label: t('detail.dirRes'), icon: 'image' },
            { key: 'shaderpacks', label: t('detail.dirShader'), icon: 'sun' },
            { key: 'config', label: t('detail.dirConfig'), icon: 'settings' },
            { key: 'logs', label: t('detail.dirLogs'), icon: 'terminal' },
            { key: 'screenshots', label: t('detail.dirShots'), icon: 'eye' },
          ]}
        />
        {inst.installed === false && (
          <button className="btn primary" onClick={() => app.installGame(id)}><Icon name="download" />{t('home.installFiles')}</button>
        )}
        <button
          className="btn primary"
          disabled={inst.installed === false || !!app.launchProgress?.active}
          onClick={() => app.startLaunch(id)}
        >
          {app.launchProgress?.active && app.launchProgress.instanceId === id
            ? <><span className="spinner" style={{ width: 14, height: 14, borderTopColor: '#fff', borderColor: 'rgba(255,255,255,0.35)' }} />{t('launch.startingBtn')}</>
            : <><Icon name="play" />{t('common.launch')}</>}
        </button>
      </div>
      <div className="tabs" role="tablist">
        {TABS.map(tb => (
          <button key={tb.id} role="tab" aria-selected={tab === tb.id} className={`tab ${tab === tb.id ? 'active' : ''}`} onClick={() => setTab(tb.id)}>
            {tb.label}
          </button>
        ))}
      </div>
      <div style={{ paddingTop: 14 }}>
        {tab === 'mods' && <ModsTab id={id} inst={inst} onGoSettings={() => setTab('settings')} />}
        {tab === 'resourcepacks' && <ResourcePacksTab id={id} />}
        {tab === 'shaders' && <ShadersTab id={id} />}
        {tab === 'saves' && <SavesTab id={id} />}
        {tab === 'servers' && <ServersTab id={id} />}
        {tab === 'screenshots' && <ScreenshotsTab id={id} />}
        {tab === 'logs' && <LogsTab id={id} />}
        {tab === 'settings' && <SettingsTab id={id} />}
      </div>
    </div>
  )
}
