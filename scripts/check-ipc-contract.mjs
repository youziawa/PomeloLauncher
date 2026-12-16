#!/usr/bin/env node
/**
 * PomeloLauncher IPC 契约静态校验脚本
 *
 * 校验内容：
 * 1. apps/desktop/src/** 中所有 #[tauri::command] 函数均已在 tauri::generate_handler![...] 注册，无孤儿命令。
 * 2. apps/frontend/src/api/desktop.ts 中所有 invoke('cmd', ...) 的命令名均存在于 Rust 注册表。
 * 3. 前端传入的参数对象键与 Rust 命令参数（snake_case -> camelCase，排除 State/AppHandle/Window）匹配：
 *    - 不允许传入 Rust 侧不存在的未知参数；
 *    - 不允许遗漏 Rust 侧非 Option 的必填参数（遇到对象展开 ...spread 时校验显式键并允许展开补齐）。
 * 4. desktop.ts 中所有 listen('event') 事件名均在 Rust 桌面端存在对应的 .emit("event")。
 */

import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const __dirname = path.dirname(fileURLToPath(import.meta.url))
const REPO_ROOT = path.resolve(__dirname, '..')
const DESKTOP_SRC = path.join(REPO_ROOT, 'apps', 'desktop', 'src')
const DESKTOP_MAIN = path.join(DESKTOP_SRC, 'main.rs')
const FRONTEND_API = path.join(REPO_ROOT, 'apps', 'frontend', 'src', 'api', 'desktop.ts')

function walkRsFiles(dir) {
  const out = []
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name)
    if (entry.isDirectory()) out.push(...walkRsFiles(full))
    else if (entry.isFile() && entry.name.endsWith('.rs')) out.push(full)
  }
  return out
}

function snakeToCamel(name) {
  return name.replace(/_([a-zA-Z0-9])/g, (_, ch) => ch.toUpperCase())
}

function splitTopLevel(text, sep = ',') {
  const parts = []
  let depthAngle = 0
  let depthParen = 0
  let depthBrace = 0
  let depthBracket = 0
  let cur = ''
  for (let i = 0; i < text.length; i++) {
    const ch = text[i]
    if (ch === '<') depthAngle++
    else if (ch === '>') depthAngle = Math.max(0, depthAngle - 1)
    else if (ch === '(') depthParen++
    else if (ch === ')') depthParen = Math.max(0, depthParen - 1)
    else if (ch === '{') depthBrace++
    else if (ch === '}') depthBrace = Math.max(0, depthBrace - 1)
    else if (ch === '[') depthBracket++
    else if (ch === ']') depthBracket = Math.max(0, depthBracket - 1)

    if (
      ch === sep &&
      depthAngle === 0 &&
      depthParen === 0 &&
      depthBrace === 0 &&
      depthBracket === 0
    ) {
      if (cur.trim()) parts.push(cur.trim())
      cur = ''
    } else {
      cur += ch
    }
  }
  if (cur.trim()) parts.push(cur.trim())
  return parts
}

function stripRustComments(src) {
  return src
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/\/\/[^\n]*/g, '')
}

function stripTsComments(src) {
  return src
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/\/\/[^\n]*/g, '')
}

function isTauriInjectedType(rawType) {
  const t = rawType.replace(/\s+/g, '')
  return (
    /(^|::)State</.test(t) ||
    /(^|::)AppHandle\b/.test(t) ||
    /(^|::)Window\b/.test(t) ||
    /(^|::)WebviewWindow\b/.test(t)
  )
}

function isRustOptionalType(rawType) {
  const t = rawType.trim()
  return /^Option\s*</.test(t) || /^std::option::Option\s*</.test(t)
}

/**
 * 解析所有 #[tauri::command] 函数签名
 * 返回 Map<cmdName, { file, required: Set<camel>, all: Set<camel>, renameAll?: string }>
 */
function parseRustCommands(rsFiles) {
  const commands = new Map()
  const duplicates = []

  for (const file of rsFiles) {
    const src = stripRustComments(fs.readFileSync(file, 'utf8'))
    const attrRe = /#\[tauri::command(?:\(([^)]*)\))?\]/g
    let match
    while ((match = attrRe.exec(src)) !== null) {
      const attrArgs = match[1] || ''
      const renameMatch = attrArgs.match(/rename_all\s*=\s*"([^"]+)"/)
      const renameAll = renameMatch ? renameMatch[1] : 'camelCase'

      const afterAttr = src.slice(match.index + match[0].length)
      const fnMatch = afterAttr.match(
        /^\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([a-zA-Z0-9_]+)\s*(?:<[^>]*>)?\s*\(/
      )
      if (!fnMatch) continue

      const cmdName = fnMatch[1]
      const openParenIdx = match.index + match[0].length + fnMatch[0].length - 1
      let depth = 0
      let closeParenIdx = -1
      for (let i = openParenIdx; i < src.length; i++) {
        if (src[i] === '(') depth++
        else if (src[i] === ')') {
          depth--
          if (depth === 0) {
            closeParenIdx = i
            break
          }
        }
      }
      if (closeParenIdx === -1) continue

      const rawParams = src.slice(openParenIdx + 1, closeParenIdx)
      const required = new Set()
      const all = new Set()

      for (const param of splitTopLevel(rawParams, ',')) {
        const colonIdx = param.indexOf(':')
        if (colonIdx === -1) continue
        let paramName = param.slice(0, colonIdx).trim()
        paramName = paramName.replace(/^mut\s+/, '').replace(/^_/, '')
        const paramType = param.slice(colonIdx + 1).trim()
        if (!paramName || isTauriInjectedType(paramType)) continue

        const wireName = renameAll === 'snake_case' ? paramName : snakeToCamel(paramName)
        all.add(wireName)
        if (!isRustOptionalType(paramType)) {
          required.add(wireName)
        }
      }

      if (commands.has(cmdName)) {
        duplicates.push(`${cmdName} (${path.relative(REPO_ROOT, file)})`)
      }
      commands.set(cmdName, {
        file: path.relative(REPO_ROOT, file),
        required,
        all,
      })
    }
  }

  return { commands, duplicates }
}

/**
 * 解析 main.rs 中 tauri::generate_handler![...] 注册列表
 */
function parseRegisteredHandlers(mainPath) {
  const src = stripRustComments(fs.readFileSync(mainPath, 'utf8'))
  const m = src.match(/tauri::generate_handler!\s*\[([\s\S]*?)\]/)
  if (!m) {
    throw new Error(`未在 ${path.relative(REPO_ROOT, mainPath)} 中找到 tauri::generate_handler![...]`)
  }
  const handlers = new Set()
  for (const raw of m[1].split(',')) {
    const item = raw.trim()
    if (!item) continue
    // 支持 commands::java::list_java 或直接 list_java
    const shortName = item.split('::').pop().trim()
    if (shortName) handlers.add(shortName)
  }
  return handlers
}

/**
 * 解析所有 Rust 文件中的 .emit("event-name", ...)
 */
function parseRustEmits(rsFiles) {
  const emits = new Set()
  for (const file of rsFiles) {
    const src = stripRustComments(fs.readFileSync(file, 'utf8'))
    const re = /\.emit(?:_to)?\s*\(\s*"([^"]+)"/g
    let m
    while ((m = re.exec(src)) !== null) {
      emits.add(m[1])
    }
  }
  return emits
}

/**
 * 解析 desktop.ts 中的所有 invoke<...>('cmd', { ... }) 和 listen<...>('event', ...)
 */
function parseFrontendApi(tsPath) {
  const raw = fs.readFileSync(tsPath, 'utf8')
  const src = stripTsComments(raw)
  const invokes = []

  const invokeRe = /\binvoke\s*(?:<[^()]*?>)?\s*\(\s*['"]([a-zA-Z0-9_]+)['"]/g
  let m
  while ((m = invokeRe.exec(src)) !== null) {
    const cmdName = m[1]
    // 跳过 helper 函数定义本身
    const prefix = src.slice(Math.max(0, m.index - 20), m.index)
    if (/\bfunction\s+$/.test(prefix)) continue

    // 扫描本次 invoke(...) 的剩余参数
    const afterCmdIdx = m.index + m[0].length
    let i = afterCmdIdx
    while (i < src.length && /\s/.test(src[i])) i++

    let keys = []
    let hasSpread = false
    let dynamicPayload = false

    if (src[i] === ',') {
      i++
      while (i < src.length && /\s/.test(src[i])) i++
      if (src[i] === '{') {
        let depth = 0
        const start = i + 1
        let end = -1
        for (let j = i; j < src.length; j++) {
          if (src[j] === '{') depth++
          else if (src[j] === '}') {
            depth--
            if (depth === 0) {
              end = j
              break
            }
          }
        }
        if (end !== -1) {
          const body = src.slice(start, end)
          for (const prop of splitTopLevel(body, ',')) {
            if (prop.startsWith('...')) {
              hasSpread = true
              continue
            }
            const colonIdx = prop.indexOf(':')
            const rawKey = (colonIdx === -1 ? prop : prop.slice(0, colonIdx)).trim()
            const key = rawKey.replace(/^['"]|['"]$/g, '')
            if (/^[a-zA-Z0-9_]+$/.test(key)) {
              keys.push(key)
            }
          }
        }
      } else if (src[i] !== ')') {
        dynamicPayload = true
      }
    }

    const line = raw.slice(0, m.index).split('\n').length
    invokes.push({ cmdName, keys, hasSpread, dynamicPayload, line })
  }

  const listens = []
  const listenRe = /\blisten\s*(?:<[^>]*>)?\s*\(\s*['"]([a-zA-Z0-9_-]+)['"]/g
  while ((m = listenRe.exec(src)) !== null) {
    listens.push(m[1])
  }

  return { invokes, listens }
}

function main() {
  const rsFiles = walkRsFiles(DESKTOP_SRC)
  const { commands, duplicates } = parseRustCommands(rsFiles)
  const handlers = parseRegisteredHandlers(DESKTOP_MAIN)
  const emits = parseRustEmits(rsFiles)
  const { invokes, listens } = parseFrontendApi(FRONTEND_API)

  const errors = []

  for (const dup of duplicates) {
    errors.push(`[Rust 重复命令] ${dup}`)
  }

  // 1. #[tauri::command] 与 generate_handler! 双向一致
  for (const [cmd, info] of commands) {
    if (!handlers.has(cmd)) {
      errors.push(`[未注册命令] Rust 定义了 #[tauri::command] ${cmd} (${info.file})，但未加入 tauri::generate_handler!`)
    }
  }
  for (const h of handlers) {
    if (!commands.has(h)) {
      errors.push(`[无效注册] tauri::generate_handler! 注册了 ${h}，但未找到对应的 #[tauri::command] 函数`)
    }
  }

  // 2. desktop.ts invoke 调用与 Rust 命令签名校验
  const calledCmds = new Set()
  for (const call of invokes) {
    calledCmds.add(call.cmdName)
    if (!handlers.has(call.cmdName)) {
      errors.push(`[前端调用未知命令] desktop.ts:${call.line} invoke('${call.cmdName}') 在 Rust 注册表中不存在`)
      continue
    }
    const spec = commands.get(call.cmdName)
    if (!spec || call.dynamicPayload) continue

    for (const k of call.keys) {
      if (!spec.all.has(k)) {
        errors.push(
          `[未知参数] desktop.ts:${call.line} invoke('${call.cmdName}') 传入了 Rust 未定义参数 '${k}'（Rust 参数: [${[...spec.all].join(', ')}]）`
        )
      }
    }

    if (!call.hasSpread) {
      for (const req of spec.required) {
        if (!call.keys.includes(req)) {
          errors.push(
            `[缺少必填参数] desktop.ts:${call.line} invoke('${call.cmdName}') 缺少 Rust 必填参数 '${req}'`
          )
        }
      }
    }
  }

  // 3. 事件名校验
  for (const ev of listens) {
    if (!emits.has(ev)) {
      errors.push(`[未知事件] desktop.ts listen('${ev}') 在 apps/desktop/src 中未找到对应的 .emit("${ev}")`)
    }
  }

  // 4. 架构边界守卫：禁止 commands/*.rs 之间横向直接 import
  const commandsDir = path.join(DESKTOP_SRC, 'commands')
  if (fs.existsSync(commandsDir)) {
    for (const file of walkRsFiles(commandsDir)) {
      const content = stripRustComments(fs.readFileSync(file, 'utf8'))
      if (/use\s+crate::commands::/.test(content)) {
        errors.push(
          `[命令层横向耦合] ${path.relative(REPO_ROOT, file)} 不允许直接 import 其他 command 模块，请将共享逻辑提取到 services/ 或 state.rs`
        )
      }
    }
  }

  const unusedInFrontend = [...handlers].filter(h => !calledCmds.has(h))

  if (errors.length > 0) {
    console.error(`❌ IPC 契约校验失败，发现 ${errors.length} 个问题：\n`)
    for (const e of errors) console.error(`  - ${e}`)
    process.exit(1)
  }

  console.log(
    `✅ IPC 契约校验通过：${commands.size} 个 Rust 命令 / ${handlers.size} 个已注册 handler / ${invokes.length} 处前端 invoke / ${listens.length} 个事件订阅全部匹配。`
  )
  if (unusedInFrontend.length > 0) {
    console.log(`ℹ️  以下 ${unusedInFrontend.length} 个已注册命令当前未在 desktop.ts 直接调用：${unusedInFrontend.join(', ')}`)
  }
}

main()
