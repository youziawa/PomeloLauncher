/* Tab 2 & 3: 资源包与光影管理 */
import React from 'react'
import { useApp } from '../../../store/AppStore'
import { Icon, Toggle, Empty } from '../../../components/Primitives'
import { setResourcepacks, setActiveShader, DesktopResourcePack } from '../../../api/desktop'
import { useContent } from '../shared'

export function ResourcePacksTab({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const { data, err, reload } = useContent(id)
  const packs = data?.resourcepacks ?? []

  const applyEnabledList = (nextEnabled: string[]) => {
    setResourcepacks(id, nextEnabled)
      .then(() => reload())
      .catch(e => app.toast(String(e), 'danger'))
  }
  const toggle = (p: DesktopResourcePack) => {
    const enabled = packs.filter(x => x.enabled).map(x => x.name)
    const next = p.enabled ? enabled.filter(n => n !== p.name) : [...enabled, p.name]
    applyEnabledList(next)
  }
  const move = (idx: number, dir: -1 | 1) => {
    const enabled = packs.filter(x => x.enabled).map(x => x.name)
    const name = packs[idx].name
    const pos = enabled.indexOf(name)
    if (pos < 0) return
    const target = pos + dir
    if (target < 0 || target >= enabled.length) return
    const next = [...enabled]
    const [item] = next.splice(pos, 1)
    next.splice(target, 0, item)
    applyEnabledList(next)
  }

  return (
    <div data-drop-category="resourcepacks" data-drop-instance={id}>
      <div className="toolbar">
        <span className="muted small num">{t('rp.countHint', { enabled: packs.filter(p => p.enabled).length, total: packs.length })}</span>
        <span className="grow" />
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />{t('common.refresh')}</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {packs.length === 0 ? <Empty icon="image" title={t('rp.empty')} hint={t('rp.emptyHint')} /> : packs.map((p, idx) => (
            <div key={p.name} className={`row ${p.enabled ? '' : 'mod-off'}`}>
              <Toggle checked={p.enabled} onChange={() => toggle(p)} label={p.name} />
              <div className="grow">
                <div className="mod-name"><span className="title">{p.name}</span>{p.enabled && <span className="chip success">{t('rp.loaded')}</span>}</div>
              </div>
              {p.enabled && (
                <>
                  <button className="iconbtn" onClick={() => move(idx, -1)} title={t('rp.moveUp')}><Icon name="arrow-up" size={14} /></button>
                  <button className="iconbtn" onClick={() => move(idx, 1)} title={t('rp.moveDown')}><Icon name="arrow-down" size={14} /></button>
                </>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  )
}

export function ShadersTab({ id }: { id: string }) {
  const app = useApp()
  const t = app.t
  const { data, err, reload } = useContent(id)
  const shaders = data?.shaders ?? []
  const choose = (name?: string) => {
    setActiveShader(id, name)
      .then(() => { app.toast(name ? t('shader.enabledToast', { name }) : t('shader.disabledToast'), 'success'); reload() })
      .catch(e => app.toast(String(e), 'danger'))
  }
  return (
    <div data-drop-category="shaderpacks" data-drop-instance={id}>
      <div className="toolbar">
        <span className="muted small num">{t('shader.countHint', { count: shaders.length })}</span>
        <span className="grow" />
        {shaders.some(s => s.enabled) && (
          <button className="btn ghost sm" onClick={() => choose(undefined)}>{t('shader.turnOff')}</button>
        )}
        <button className="btn ghost sm" onClick={reload}><Icon name="refresh" size={13} />{t('common.refresh')}</button>
      </div>
      {err ? <div className="card pad muted small">{err}</div> : (
        <div className="card list-card">
          {shaders.length === 0 ? <Empty icon="sun" title={t('shader.empty')} hint={t('shader.emptyHint')} /> : shaders.map(sh => (
            <div key={sh.name} className="row">
              <div className="grow">
                <div className="mod-name">
                  <span className="title">{sh.name}</span>
                  {sh.enabled && <span className="chip success">{t('shader.active')}</span>}
                </div>
              </div>
              <button className={`btn sm ${sh.enabled ? 'ghost' : 'soft'}`} onClick={() => choose(sh.enabled ? undefined : sh.name)}>
                {sh.enabled ? t('shader.disable') : t('shader.use')}
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  )
}
