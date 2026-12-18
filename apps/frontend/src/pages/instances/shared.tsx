/* 实例页公共辅助：Java 兼容性推荐、删除实例弹窗、实时内容订阅 Hook */
import React, { useEffect, useState } from 'react'
import { useApp } from '../../store/AppStore'
import { Icon, InstanceIcon, LoaderChip, Modal } from '../../components/Primitives'
import { deleteInstance, listInstanceContent, InstanceContent } from '../../api/desktop'
import { Instance } from '../../types'
import { t as translate } from '../../i18n'

export function recommendedJavaMajor(mcVersion: string): { min: number; max?: number; rec: number } {
  const m = mcVersion.match(/^1\.(\d+)(?:\.(\d+))?/)
  if (!m) return { min: 21, rec: 21 }
  const minor = parseInt(m[1], 10)
  const patch = parseInt(m[2] ?? '0', 10)
  if (minor > 20 || (minor === 20 && patch >= 5)) return { min: 21, rec: 21 }
  if (minor >= 18) return { min: 17, rec: 17 }
  if (minor === 17) return { min: 16, rec: 17 }
  return { min: 8, max: 11, rec: 8 }
}

export function javaCompatLabel(major: number, mcVersion: string): string {
  const { min, max, rec } = recommendedJavaMajor(mcVersion)
  if (major < min || (max !== undefined && major > max)) return translate('iset.javaCompatBad')
  if (major === rec) return translate('iset.javaCompatRec')
  return translate('iset.javaCompatOk')
}

export function DeleteVersionButton({ inst, block }: { inst: Instance; block?: boolean }) {
  const app = useApp()
  const t = app.t
  const [open, setOpen] = useState(false)
  const ask = (e: React.MouseEvent) => {
    e.stopPropagation()
    setOpen(true)
  }
  const confirm = () => {
    setOpen(false)
    app.dropInstance(inst.id)
    deleteInstance(inst.id)
      .then(() => app.reloadInstances())
      .then(() => app.toast(t('inst.deleted', { name: inst.name }), 'success'))
      .catch(e => {
        app.reloadInstances()
        app.toast(String(e), 'danger')
      })
  }
  const eff = app.resolveInstanceDisplay(inst)
  const isoMode = eff.effectiveIsolation
  const hintText = isoMode === 'off'
    ? t('inst.deleteHintOff')
    : isoMode === 'saves'
      ? t('inst.deleteHintSaves')
      : isoMode === 'custom'
        ? t('inst.deleteHintCustom')
        : t('inst.deleteHintFull')
  return (
    <>
      {block
        ? <button type="button" className="btn danger sm" onClick={ask}><Icon name="trash" size={14} />{t('inst.deleteVersion')}</button>
        : <button type="button" className="iconbtn danger" aria-label={`${t('inst.deleteVersion')} ${inst.name}`} onClick={ask}><Icon name="trash" size={14} /></button>}
      {open && (
        <Modal
          className="confirm-dialog"
          title={
            <span className="confirm-title">
              <span className="confirm-badge danger"><Icon name="trash" size={15} /></span>
              <span>{t('inst.deleteTitle')}</span>
            </span>
          }
          onClose={() => setOpen(false)}
          footer={<>
            <button type="button" className="btn ghost" onClick={() => setOpen(false)}>{t('common.cancel')}</button>
            <button type="button" className="btn danger" onClick={confirm}><Icon name="trash" size={14} />{t('inst.deleteVersion')}</button>
          </>}
        >
          <p className="confirm-lead">{t('inst.deleteConfirm', { name: inst.name })}</p>
          <div className="confirm-target">
            <InstanceIcon kind={inst.icon} version={inst.mcVersion} size="sm" instanceId={inst.id} hasCustomIcon={inst.hasCustomIcon} />
            <div className="confirm-target-meta">
              <div className="confirm-target-name">{inst.name}</div>
              <div className="confirm-target-chips">
                {inst.name !== inst.mcVersion && <span className="chip num">{inst.mcVersion}</span>}
                <LoaderChip loader={inst.loader} version={inst.loaderVersion} />
                {inst.modsCount > 0 && <span className="chip num">{t('inst.modsShort', { count: inst.modsCount })}</span>}
              </div>
            </div>
          </div>
          <div className="confirm-warn">
            <Icon name="alert" size={15} />
            <span>{hintText}</span>
          </div>
        </Modal>
      )}
    </>
  )
}

export function useContent(id: string) {
  const [data, setData] = useState<InstanceContent | null>(null)
  const [err, setErr] = useState('')
  const reload = () => {
    listInstanceContent(id).then(d => { setData(d); setErr('') }).catch(e => setErr(String(e)))
  }
  useEffect(() => { reload() }, [id])
  useEffect(() => {
    const onChanged = (e: Event) => {
      const detail = (e as CustomEvent<{ id?: string }>).detail
      if (!detail?.id || detail.id === id) reload()
    }
    window.addEventListener('pomelo:instance-content-changed', onChanged)
    return () => window.removeEventListener('pomelo:instance-content-changed', onChanged)
  }, [id])
  return { data, err, reload }
}
