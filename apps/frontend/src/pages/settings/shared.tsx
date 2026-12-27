/* 设置页共享基础组件与搜索过滤 */
import React from 'react'

export const matchQ = (q: string, t: string, hint = '') =>
  q === '' || (t + hint).toLowerCase().includes(q.toLowerCase())

export function Row({ t, hint, ctl, q }: { t: string; hint?: string; ctl: React.ReactNode; q: string }) {
  if (!matchQ(q, t, hint)) return null
  return (
    <div className="set-row">
      <div className="txt"><div className="t">{t}</div>{hint && <div className="hint">{hint}</div>}</div>
      <div className="ctl">{ctl}</div>
    </div>
  )
}

export function Group({ title, children }: { title: string; children: React.ReactNode }) {
  const arr = React.Children.toArray(children).filter(Boolean)
  if (arr.length === 0) return null
  return (
    <section className="set-group">
      <h3>{title}</h3>
      <div className="set-list">{arr}</div>
    </section>
  )
}
