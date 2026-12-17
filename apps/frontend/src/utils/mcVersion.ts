/**
 * 判断字符串是否符合纯 Minecraft 版本号格式（如 1.21.1、26.4、24w14a、1.21.4-rc1），
 * 排除带自定义名称或加载器后缀的目录名（如 1.21-QUTC、1.21.1-Fabric 0.19.3）。
 */
export function isKnownMcVersion(ver: string): boolean {
  const s = ver.trim()
  if (!s) return false
  return /^(1\.\d+(?:\.\d+)?(?:-(?:pre|rc)\d+)?|(?:2[6-9]|[3-9]\d)\.\d+(?:\.\d+)?(?:-(?:pre|rc|snapshot-?)\d+)?|\d{2}w\d{2}[a-z]|[ab]1\.\d+(?:\.\d+)?(?:_\d+)?)$/i.test(s)
}

/**
 * 若实例的 mcVersion 与实例名完全相同且并非标准 MC 版本号（说明极少数魔改/残缺实例未能反推出版本），
 * 则隐藏该重复标签；若实例名本身就是版本号（如 1.21.1）或已识别出真实版本号，则正常显示。
 */
export function shouldShowMcVersionBadge(name: string, mcVersion: string): boolean {
  const v = mcVersion.trim()
  if (!v) return false
  if (v === name.trim()) return isKnownMcVersion(v)
  return true
}
