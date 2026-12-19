/* 账户列表、当前账户联动与启动脚本导出 */
import React, { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react'
import type { Account } from '../types'
import {
  listAccounts as listDesktopAccounts,
  addOfflineAccount,
  removeAccount as removeDesktopAccount,
  updateInstance as updateDesktopInstance,
  exportLaunchScript,
  isCancelledError,
  isMsaRequiredError,
} from '../api/desktop'
import { t as translate } from '../i18n'
import { mapDesktopAccount } from './mappers'
import { useUi } from './UiContext'
import { useInstances } from './InstancesContext'

export interface AccountsContextValue {
  accounts: Account[]
  hasVerifiedMsa: boolean
  currentAccId: string
  setCurrentAccId: (id: string) => void
  setCurrentAccIdState: React.Dispatch<React.SetStateAction<string>>
  addAccount: (a: Account) => void
  removeAccount: (id: string) => void
  refreshAccounts: () => void
  exportScript: (id: string) => Promise<void>
}

const AccountsCtx = createContext<AccountsContextValue>(null as unknown as AccountsContextValue)

export function AccountsProvider({ children }: { children: React.ReactNode }) {
  const { toast, openModal } = useUi()
  const { instances, setInstances, currentId } = useInstances()
  const [accounts, setAccounts] = useState<Account[]>([])
  const [currentAccId, setCurrentAccIdState] = useState('')
  const hasVerifiedMsa = useMemo(() => accounts.some(a => a.kind === 'microsoft'), [accounts])

  useEffect(() => {
    let alive = true
    listDesktopAccounts()
      .then(accs => {
        if (!alive) return
        const mapped = accs.map(mapDesktopAccount)
        setAccounts(mapped)
        if (mapped.length > 0) setCurrentAccIdState(prev => prev || mapped[0].id)
      })
      .catch(e => console.warn('list_accounts failed', e))
    return () => { alive = false }
  }, [])

  useEffect(() => {
    if (!currentId || accounts.length === 0) return
    const inst = instances.find(i => i.id === currentId)
    if (inst?.lastAccountId && accounts.some(a => a.id === inst.lastAccountId)) {
      setCurrentAccIdState(prev => (prev === inst.lastAccountId ? prev : inst.lastAccountId!))
    } else {
      setCurrentAccIdState(prev => (accounts.some(a => a.id === prev) ? prev : accounts[0].id))
    }
  }, [currentId, instances, accounts])

  const setCurrentAccId = useCallback((id: string) => {
    setCurrentAccIdState(id)
    if (!currentId || !id) return
    setInstances(list => list.map(i => (i.id === currentId ? { ...i, lastAccountId: id } : i)))
    void updateDesktopInstance(currentId, { lastAccountId: id }).catch(() => {})
  }, [currentId, setInstances])

  const refreshAccounts = useCallback(() => {
    listDesktopAccounts()
      .then(list => {
        const mapped = list.map(mapDesktopAccount)
        setAccounts(mapped)
        setCurrentAccIdState(prev => (mapped.some(a => a.id === prev) ? prev : mapped[0]?.id ?? ''))
      })
      .catch(e => console.warn('refresh accounts failed', e))
  }, [])

  const addAccount = useCallback((a: Account) => {
    addOfflineAccount(a.name, a.skin === 'alex' ? 'alex' : 'steve')
      .then(list => {
        const mapped = list.map(mapDesktopAccount)
        setAccounts(mapped)
        const found = mapped.find(x => x.name === a.name)
        if (found) setCurrentAccId(found.id)
        toast(translate('toast.accAdded', { name: a.name }), 'success')
      })
      .catch(e => toast(translate('toast.addFailed', { err: String(e) }), 'danger'))
  }, [setCurrentAccId, toast])

  const removeAccount = useCallback((id: string) => {
    removeDesktopAccount(id)
      .then(list => {
        const mapped = list.map(mapDesktopAccount)
        setAccounts(mapped)
        if (!mapped.some(x => x.id === currentAccId)) setCurrentAccIdState(mapped[0]?.id ?? '')
        toast(translate('toast.accRemoved'), 'info')
      })
      .catch(e => toast(translate('toast.deleteFailed', { err: String(e) }), 'danger'))
  }, [currentAccId, toast])

  const exportScript = useCallback(async (id: string) => {
    if (!hasVerifiedMsa) {
      toast(translate('eula.msaRequiredToast'), 'warning')
      openModal({ type: 'add-account' })
      return
    }
    try {
      const acc = accounts.find(a => a.id === currentAccId)?.id ?? ''
      const out = await exportLaunchScript(id, acc)
      toast(translate('toast.scriptExported', { path: out }), 'success')
    } catch (e) {
      if (isMsaRequiredError(e)) {
        toast(translate('eula.msaRequiredToast'), 'warning')
        openModal({ type: 'add-account' })
      } else if (!isCancelledError(e)) {
        toast(String(e), 'danger')
      }
    }
  }, [accounts, currentAccId, hasVerifiedMsa, openModal, toast])

  const value = useMemo<AccountsContextValue>(() => ({
    accounts, hasVerifiedMsa, currentAccId, setCurrentAccId, setCurrentAccIdState,
    addAccount, removeAccount, refreshAccounts, exportScript,
  }), [accounts, hasVerifiedMsa, currentAccId, setCurrentAccId, addAccount, removeAccount, refreshAccounts, exportScript])

  return <AccountsCtx.Provider value={value}>{children}</AccountsCtx.Provider>
}

export const useAccounts = () => useContext(AccountsCtx)
