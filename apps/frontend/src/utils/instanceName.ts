/* 实例名称合法性与重名校验（与 Rust 端 pomelo_core::instance::ensure_name_available 保持一致） */
import type { DownloadTask, Instance } from '../types'

const WINDOWS_RESERVED_NAMES = new Set([
  'CON', 'PRN', 'AUX', 'NUL',
  'COM1', 'COM2', 'COM3', 'COM4', 'COM5', 'COM6', 'COM7', 'COM8', 'COM9',
  'LPT1', 'LPT2', 'LPT3', 'LPT4', 'LPT5', 'LPT6', 'LPT7', 'LPT8', 'LPT9',
])

const INVALID_CHARS_RE = /[\\/:*?"<>|\u0000-\u001f]/

export function sanitizeInstanceId(name: string): string {
  let slug = name
    .trim()
    .replace(/[\\/:*?"<>|\u0000]/g, '-')
    .replace(/\s/g, '-')
  while (slug.includes('..')) {
    slug = slug.replace(/\.\./g, '-')
  }
  const trimmed = slug.replace(/^[.\- ]+|[.\- ]+$/g, '')
  return trimmed ? trimmed.slice(0, 60) : 'instance'
}

export type InstanceNameErrorCode = 'empty' | 'tooLong' | 'invalidChars' | 'reserved' | 'duplicate'

export interface InstanceNameValidation {
  code: InstanceNameErrorCode
  name: string
}

export function validateInstanceName(
  rawName: string,
  instances: Instance[],
  opts?: { excludeId?: string; activeDownloads?: DownloadTask[] },
): InstanceNameValidation | null {
  const trimmed = rawName.trim()
  if (!trimmed) {
    return { code: 'empty', name: '' }
  }
  if (Array.from(trimmed).length > 60) {
    return { code: 'tooLong', name: trimmed }
  }
  if (
    trimmed === '.'
    || trimmed === '..'
    || trimmed.includes('..')
    || trimmed.endsWith('.')
    || INVALID_CHARS_RE.test(trimmed)
  ) {
    return { code: 'invalidChars', name: trimmed }
  }
  const stem = trimmed.split('.')[0].toUpperCase()
  if (WINDOWS_RESERVED_NAMES.has(stem)) {
    return { code: 'reserved', name: trimmed }
  }

  const lowerName = trimmed.toLowerCase()
  const lowerId = sanitizeInstanceId(trimmed).toLowerCase()
  const excludeLower = opts?.excludeId?.toLowerCase()

  for (const inst of instances) {
    if (excludeLower && inst.id.toLowerCase() === excludeLower) continue
    if (
      inst.name.trim().toLowerCase() === lowerName
      || inst.id.toLowerCase() === lowerId
      || sanitizeInstanceId(inst.name).toLowerCase() === lowerId
    ) {
      return { code: 'duplicate', name: trimmed }
    }
  }

  if (opts?.activeDownloads) {
    for (const dl of opts.activeDownloads) {
      if ((dl.kind === 'game' || dl.kind === 'pack') && (dl.status === 'downloading' || dl.status === 'paused')) {
        const dlName = dl.instanceName?.trim()
        if (!dlName) continue
        if (
          dlName.toLowerCase() === lowerName
          || sanitizeInstanceId(dlName).toLowerCase() === lowerId
        ) {
          return { code: 'duplicate', name: trimmed }
        }
      }
    }
  }

  return null
}

type InstNameKey =
  | 'instName.empty'
  | 'instName.tooLong'
  | 'instName.invalidChars'
  | 'instName.reserved'
  | 'instName.duplicate'

export function formatInstanceNameError(
  err: InstanceNameValidation | null,
  t: (key: InstNameKey, vars?: Record<string, string | number>) => string,
): string | null {
  if (!err) return null
  switch (err.code) {
    case 'empty': return t('instName.empty')
    case 'tooLong': return t('instName.tooLong')
    case 'invalidChars': return t('instName.invalidChars')
    case 'reserved': return t('instName.reserved', { name: err.name })
    case 'duplicate': return t('instName.duplicate', { name: err.name })
  }
}
