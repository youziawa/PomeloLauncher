/* 结构化 IPC 错误类型与归一化工具，消除前端对中文报错文案的字符串匹配 */

export type IpcErrorCode =
  | 'CANCELLED'
  | 'GAME_RUNNING'
  | 'MSA_REQUIRED'
  | 'INVALID_INPUT'
  | 'NOT_FOUND'
  | 'NETWORK'
  | 'IO'
  | 'INTERNAL'

export interface IpcErrorPayload {
  code: IpcErrorCode
  message: string
}

const KNOWN_CODES: ReadonlySet<string> = new Set<IpcErrorCode>([
  'CANCELLED',
  'GAME_RUNNING',
  'MSA_REQUIRED',
  'INVALID_INPUT',
  'NOT_FOUND',
  'NETWORK',
  'IO',
  'INTERNAL',
])

export class IpcError extends Error {
  readonly code: IpcErrorCode

  constructor(code: IpcErrorCode, message: string) {
    super(message)
    this.name = 'IpcError'
    this.code = code
  }

  override toString(): string {
    return this.message
  }
}

export function isIpcError(err: unknown): err is IpcError {
  return err instanceof IpcError
}

function isPayloadObject(err: unknown): err is { code: string; message: string } {
  if (typeof err !== 'object' || err === null) return false
  const rec = err as Record<string, unknown>
  return typeof rec.code === 'string' && typeof rec.message === 'string'
}

/** 将 Tauri invoke 抛出的结构化对象 `{ code, message }` 或遗留字符串统一归一化为 `IpcError` */
export function normalizeIpcError(err: unknown): IpcError {
  if (err instanceof IpcError) return err
  if (isPayloadObject(err)) {
    const code: IpcErrorCode = KNOWN_CODES.has(err.code)
      ? (err.code as IpcErrorCode)
      : 'INTERNAL'
    return new IpcError(code, err.message)
  }
  if (err instanceof Error) {
    return new IpcError('INTERNAL', err.message || String(err))
  }
  return new IpcError('INTERNAL', String(err))
}

export function isCancelledError(err: unknown): boolean {
  if (err instanceof IpcError) return err.code === 'CANCELLED'
  if (isPayloadObject(err)) return err.code === 'CANCELLED'
  return false
}

export function isGameRunningError(err: unknown): boolean {
  if (err instanceof IpcError) return err.code === 'GAME_RUNNING'
  if (isPayloadObject(err)) return err.code === 'GAME_RUNNING'
  return false
}

export function isMsaRequiredError(err: unknown): boolean {
  if (err instanceof IpcError) return err.code === 'MSA_REQUIRED'
  if (isPayloadObject(err)) return err.code === 'MSA_REQUIRED'
  return false
}

export function formatIpcError(err: unknown): string {
  return normalizeIpcError(err).message
}
