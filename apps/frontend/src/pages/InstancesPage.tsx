/* 实例页入口：在实例列表与详情页间切换 */
import React from 'react'
import { useApp } from '../store/AppStore'
import { InstanceDetail } from './instances/InstanceDetail'
import { InstanceList } from './instances/InstanceList'

export default function Instances() {
  const app = useApp()
  if (app.detailId) return <InstanceDetail id={app.detailId} />
  return <InstanceList />
}
