/* Tab 8 子区块：加载器切换 + 维护工具（校验/图标/克隆/迁移/快捷方式/导出/删除） */
import React, { useEffect, useMemo, useState } from 'react'
import { useApp } from '../../../store/AppStore'
import { Icon, Select, Modal, invalidateInstanceIcon } from '../../../components/Primitives'
import { formatInstanceNameError, validateInstanceName } from '../../../utils/instanceName'
import {
  listGameFolders, listLoaderVersions, migrateInstance, pickInstanceIcon,
  clearInstanceIcon, createDesktopShortcut, isCancelledError, GameFolderInfo, LoaderBuild, VerifyReport,
} from '../../../api/desktop'
import { Instance, LoaderType } from '../../../types'
import { DeleteVersionButton } from '../shared'

export function SettingsLifecycleSection({ inst }: { inst: Instance }) {
  const app = useApp()
  const t = app.t
  const id = inst.id

  const [verifyRes, setVerifyRes] = useState<VerifyReport | null>(null)
  const [checking, setChecking] = useState(false)
  const [cloneName, setCloneName] = useState('')
  const [cloneSaves, setCloneSaves] = useState(false)
  const [cloneOpen, setCloneOpen] = useState(false)
  const [nextLoader, setNextLoader] = useState<LoaderType>(inst.loader)
  const [loaderBuilds, setLoaderBuilds] = useState<LoaderBuild[]>([])
  const [nextLoaderVer, setNextLoaderVer] = useState(inst.loaderVersion ?? '')
  const [loadingBuilds, setLoadingBuilds] = useState(false)
  const [withApi, setWithApi] = useState(false)
  const [applyingLoader, setApplyingLoader] = useState(false)
  const [migrateOpen, setMigrateOpen] = useState(false)
  const [folders, setFolders] = useState<GameFolderInfo[]>([])
  const [targetFolderId, setTargetFolderId] = useState('')
  const [moveFiles, setMoveFiles] = useState(false)
  const [migrating, setMigrating] = useState(false)

  useEffect(() => {
    setNextLoader(inst.loader)
    setNextLoaderVer(inst.loaderVersion ?? '')
  }, [inst.id, inst.loader, inst.loaderVersion])

  useEffect(() => {
    if (nextLoader === 'Vanilla') {
      setLoaderBuilds([])
      setNextLoaderVer('')
      return
    }
    let alive = true
    setLoadingBuilds(true)
    listLoaderVersions(inst.mcVersion, nextLoader.toLowerCase())
      .then(list => {
        if (!alive) return
        setLoaderBuilds(list)
        if (nextLoader === inst.loader && inst.loaderVersion && list.some(b => b.version === inst.loaderVersion)) {
          setNextLoaderVer(inst.loaderVersion)
        } else {
          setNextLoaderVer((list.find(b => b.stable) ?? list[0])?.version ?? '')
        }
      })
      .catch(() => { if (alive) setLoaderBuilds([]) })
      .finally(() => { if (alive) setLoadingBuilds(false) })
    return () => { alive = false }
  }, [inst.mcVersion, nextLoader])

  const cloneValidation = useMemo(
    () => validateInstanceName(cloneName, app.instances, { activeDownloads: app.downloads }),
    [cloneName, app.instances, app.downloads],
  )
  const cloneErrorText = formatInstanceNameError(cloneValidation, t)

  const checkFiles = () => {
    setChecking(true)
    app.verifyAndRepair(id)
      .then(res => setVerifyRes(res))
      .catch(() => {})
      .finally(() => setChecking(false))
  }
  const doClone = () => {
    const trimmed = cloneName.trim()
    if (!trimmed || cloneValidation) return
    setCloneOpen(false)
    app.cloneInstance(id, trimmed, cloneSaves)
  }
  const applyLoader = () => {
    if (applyingLoader) return
    setApplyingLoader(true)
    app.changeLoader(id, nextLoader, nextLoader === 'Vanilla' ? undefined : nextLoaderVer || undefined, withApi)
      .catch(() => {})
      .finally(() => setApplyingLoader(false))
  }
  const openMigrate = () => {
    listGameFolders()
      .then(list => {
        const others = list.filter(f => !f.active)
        setFolders(others)
        setTargetFolderId(others[0]?.id ?? '')
        setMoveFiles(false)
        setMigrateOpen(true)
      })
      .catch(e => app.toast(String(e), 'danger'))
  }
  const doMigrate = () => {
    if (!targetFolderId || migrating) return
    setMigrating(true)
    migrateInstance(id, targetFolderId, moveFiles)
      .then(async res => {
        setMigrateOpen(false)
        await app.reloadInstances()
        app.toast(moveFiles ? t('iset.migrateMovedToast', { name: res.name }) : t('iset.migrateCopiedToast', { name: res.name }), 'success')
      })
      .catch(e => app.toast(t('iset.migrateFailed', { err: String(e) }), 'danger'))
      .finally(() => setMigrating(false))
  }
  const pickIcon = () => {
    pickInstanceIcon(id)
      .then(async () => {
        invalidateInstanceIcon(id)
        await app.reloadInstances()
        app.toast(t('iset.iconUpdated'), 'success')
      })
      .catch(e => { if (!isCancelledError(e)) app.toast(String(e), 'danger') })
  }
  const resetIcon = () => {
    clearInstanceIcon(id)
      .then(async () => {
        invalidateInstanceIcon(id)
        await app.reloadInstances()
        app.toast(t('iset.iconReset'), 'info')
      })
      .catch(e => app.toast(String(e), 'danger'))
  }
  const makeShortcut = () => {
    createDesktopShortcut(id)
      .then(path => app.toast(t('iset.shortcutToast', { path }), 'success'))
      .catch(e => app.toast(String(e), 'danger'))
  }

  return (
    <>
      <div className="card pad settings-form" style={{ maxWidth: 680 }}>
        <div className="field">
          <label>{t('iset.loaderMgr')}</label>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
            <Select ariaLabel={t('iset.loaderMgr')} width={160} value={nextLoader} onChange={v => setNextLoader(v as LoaderType)} options={[
              { value: 'Vanilla', label: t('common.vanillaNoLoader') },
              { value: 'Fabric', label: 'Fabric' },
              { value: 'Quilt', label: 'Quilt' },
              { value: 'Forge', label: 'Forge' },
              { value: 'NeoForge', label: 'NeoForge' },
            ]} />
            {nextLoader !== 'Vanilla' && (
              <Select ariaLabel="Loader Version" width={230} value={nextLoaderVer} onChange={setNextLoaderVer}
                options={loadingBuilds
                  ? [{ value: '', label: t('iset.loaderVerLoading') }]
                  : loaderBuilds.length === 0
                    ? [{ value: '', label: t('iset.loaderVerNone', { loader: nextLoader }) }]
                    : loaderBuilds.slice(0, 80).map(b => ({
                      value: b.version,
                      label: `${b.version}${b.stable ? t('iset.loaderRec') : ''}`,
                    }))} />
            )}
            <button className="btn primary sm" disabled={applyingLoader || loadingBuilds || (nextLoader !== 'Vanilla' && !nextLoaderVer)} onClick={applyLoader}>
              <Icon name="layers" size={14} />{applyingLoader ? t('iset.loaderBusy') : nextLoader === 'Vanilla' ? t('iset.loaderRestoreVanilla') : t('iset.loaderApply')}
            </button>
          </div>
          {(nextLoader === 'Fabric' || nextLoader === 'Quilt') && (
            <label style={{ display: 'inline-flex', alignItems: 'center', gap: 8, marginTop: 6, fontSize: '0.84rem', cursor: 'pointer' }}>
              <input type="checkbox" checked={withApi} onChange={e => setWithApi(e.target.checked)} style={{ accentColor: 'var(--primary)' }} />
              <span>{t('iset.withApi', { api: nextLoader === 'Quilt' ? 'QSL' : 'Fabric API' })}</span>
            </label>
          )}
          <span className="hint">{t('iset.loaderCurHint', { ver: inst.mcVersion, loader: `${inst.loader}${inst.loaderVersion ? ` ${inst.loaderVersion}` : ''}` })}</span>
        </div>
      </div>

      <div className="card pad settings-form" style={{ maxWidth: 680 }}>
        <div className="field">
          <label>{t('iset.toolsTitle')}</label>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <button className="btn soft sm" disabled={checking} onClick={checkFiles}>
              <Icon name="shield" size={14} />{checking ? t('iset.verifying') : t('iset.verify')}
            </button>
            {verifyRes && !verifyRes.ok && (
              <button className="btn primary sm" onClick={() => app.runRepair(id)}>
                <Icon name="download" size={14} />{t('iset.repairBtn', { count: verifyRes.missing })}
              </button>
            )}
            <button className="btn ghost sm" onClick={pickIcon}>
              <Icon name="image" size={14} />{t('iset.pickIcon')}
            </button>
            {inst.hasCustomIcon && (
              <button className="btn ghost sm" onClick={resetIcon}>{t('iset.resetIcon')}</button>
            )}
            <button className="btn ghost sm" onClick={() => { setCloneName(t('iset.cloneDefault', { name: inst.name })); setCloneOpen(true) }}>
              <Icon name="copy" size={14} />{t('iset.clone')}
            </button>
            <button className="btn ghost sm" onClick={openMigrate}>
              <Icon name="folder" size={14} />{t('iset.migrate')}
            </button>
            <button className="btn ghost sm" onClick={makeShortcut}>
              <Icon name="external" size={14} />{t('iset.shortcut')}
            </button>
            <button className="btn ghost sm" onClick={() => app.exportScript(id)}>
              <Icon name="terminal" size={14} />{t('iset.exportScript')}
            </button>
            <button className="btn ghost sm" onClick={() => app.openModal({ type: 'export-pack', inst })}>
              <Icon name="package" size={14} />{t('iset.exportPack')}
            </button>
            <DeleteVersionButton inst={inst} block />
          </div>
          {verifyRes && (
            <div className="hint" style={{ marginTop: 6 }}>
              {verifyRes.ok
                ? t('iset.verifyOk', { total: verifyRes.total })
                : t('iset.verifyFail', {
                    missing: verifyRes.missing,
                    total: verifyRes.total,
                    details: `${verifyRes.details.slice(0, 5).join(', ')}${verifyRes.details.length > 5 ? '…' : ''}`,
                  })}
            </div>
          )}
        </div>
      </div>

      {cloneOpen && (
        <Modal title={t('iset.cloneTitle', { name: inst.name })} onClose={() => setCloneOpen(false)}
          footer={<>
            <button className="btn ghost" onClick={() => setCloneOpen(false)}>{t('common.cancel')}</button>
            <button className="btn primary" disabled={!!cloneValidation} onClick={doClone}>{t('iset.cloneSubmit')}</button>
          </>}>
          <div className="field">
            <label>{t('iset.cloneNewName')}</label>
            <input
              className="input"
              style={cloneErrorText ? { borderColor: 'var(--danger)' } : undefined}
              aria-invalid={!!cloneErrorText}
              value={cloneName}
              onChange={e => setCloneName(e.target.value)}
              autoFocus
            />
            {cloneErrorText && (
              <span className="hint" role="alert" style={{ color: 'var(--danger)' }}>{cloneErrorText}</span>
            )}
          </div>
          <label style={{ display: 'flex', alignItems: 'center', gap: 8, marginTop: 12, cursor: 'pointer' }}>
            <input type="checkbox" checked={cloneSaves} onChange={e => setCloneSaves(e.target.checked)} />
            <span>{t('iset.cloneWithSaves')}</span>
          </label>
        </Modal>
      )}

      {migrateOpen && (
        <Modal title={t('iset.migrateTitle', { name: inst.name })} onClose={() => setMigrateOpen(false)}
          footer={<>
            <button className="btn ghost" onClick={() => setMigrateOpen(false)}>{t('common.cancel')}</button>
            <button className="btn primary" disabled={!targetFolderId || migrating} onClick={doMigrate}>
              {migrating ? t('iset.migrateBusy') : moveFiles ? t('iset.migrateMoveBtn') : t('iset.migrateCopyBtn')}
            </button>
          </>}>
          {folders.length === 0 ? (
            <p className="muted small">{t('iset.migrateNoTarget')}</p>
          ) : (
            <>
              <div className="field">
                <label>{t('iset.migrateTarget')}</label>
                <Select ariaLabel={t('iset.migrateTarget')} width="100%" value={targetFolderId} onChange={setTargetFolderId}
                  options={folders.map(f => ({ value: f.id, label: `${f.name}（${f.path}）` }))} />
              </div>
              <label style={{ display: 'flex', alignItems: 'center', gap: 8, marginTop: 12, cursor: 'pointer' }}>
                <input type="checkbox" checked={moveFiles} onChange={e => setMoveFiles(e.target.checked)} />
                <span>{t('iset.migrateMove')}</span>
              </label>
            </>
          )}
        </Modal>
      )}
    </>
  )
}
