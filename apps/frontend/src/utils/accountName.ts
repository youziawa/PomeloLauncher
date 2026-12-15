import { t } from '../i18n'

/** 游戏名里出现中文时给出说明。Minecraft 离线名通常不能用中文。 */
export function chineseNameWarning(name: string): string | null {
  if (/[\u3400-\u9fff]/.test(name)) {
    return t('acc.chineseWarn')
  }
  return null
}
