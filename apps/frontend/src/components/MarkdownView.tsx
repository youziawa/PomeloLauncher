/* 轻量安全的 Markdown 渲染器（纯 React 元素，无 dangerouslySetInnerHTML，用于更新日志展示） */
import React from 'react'
import { openExternalUrl } from '../api/desktop'

const SAFE_URL_RE = /^https?:\/\//i

function openLink(url: string) {
  if (!SAFE_URL_RE.test(url)) return
  void openExternalUrl(url).catch(() => {})
}

/** 解析行内语法：`code`、**bold**、*italic*、[label](https://...) 与裸 https:// 链接 */
export function renderInlineMarkdown(text: string): React.ReactNode[] {
  const tokenRe = /(`[^`\n]+`|\*\*[^*\n]+?\*\*|\*[^*\n]+?\*|\[[^\]\n]+\]\(https?:\/\/[^\s)]+\)|https?:\/\/[^\s<>()]+[^\s<>().,;!?])/g
  const nodes: React.ReactNode[] = []
  let last = 0
  let key = 0
  let m: RegExpExecArray | null
  while ((m = tokenRe.exec(text)) !== null) {
    if (m.index > last) {
      nodes.push(text.slice(last, m.index))
    }
    const tok = m[0]
    if (tok.startsWith('`') && tok.endsWith('`')) {
      nodes.push(<code key={key++}>{tok.slice(1, -1)}</code>)
    } else if (tok.startsWith('**') && tok.endsWith('**')) {
      nodes.push(<strong key={key++}>{renderInlineMarkdown(tok.slice(2, -2))}</strong>)
    } else if (tok.startsWith('*') && tok.endsWith('*')) {
      nodes.push(<em key={key++}>{tok.slice(1, -1)}</em>)
    } else if (tok.startsWith('[')) {
      const split = tok.indexOf('](')
      const label = tok.slice(1, split)
      const href = tok.slice(split + 2, -1)
      nodes.push(
        <a
          key={key++}
          href={href}
          onClick={e => { e.preventDefault(); openLink(href) }}
        >
          {label}
        </a>,
      )
    } else {
      nodes.push(
        <a
          key={key++}
          href={tok}
          onClick={e => { e.preventDefault(); openLink(tok) }}
        >
          {tok}
        </a>,
      )
    }
    last = m.index + tok.length
  }
  if (last < text.length) {
    nodes.push(text.slice(last))
  }
  return nodes
}

export function MarkdownView({ content, className }: { content: string; className?: string }) {
  const lines = content.replace(/\r\n?/g, '\n').split('\n')
  const blocks: React.ReactNode[] = []
  let i = 0
  let k = 0

  while (i < lines.length) {
    const raw = lines[i]
    const trimmed = raw.trim()

    if (!trimmed) {
      i++
      continue
    }

    // 围栏代码块
    if (trimmed.startsWith('```')) {
      const codeLines: string[] = []
      i++
      while (i < lines.length && !lines[i].trim().startsWith('```')) {
        codeLines.push(lines[i])
        i++
      }
      if (i < lines.length) i++
      blocks.push(
        <pre key={k++} className="md-code">
          <code>{codeLines.join('\n')}</code>
        </pre>,
      )
      continue
    }

    // 分隔线
    if (/^(-{3,}|\*{3,}|_{3,})$/.test(trimmed)) {
      blocks.push(<hr key={k++} />)
      i++
      continue
    }

    // 独立图片行：![alt](https://...)
    const imgBlock = /^!\[([^\]\n]*)\]\((https:\/\/[^\s)]+)\)$/.exec(trimmed)
    if (imgBlock) {
      blocks.push(
        <figure key={k++} className="md-figure">
          <img src={imgBlock[2]} alt={imgBlock[1]} loading="lazy" />
          {imgBlock[1] && <figcaption>{imgBlock[1]}</figcaption>}
        </figure>,
      )
      i++
      continue
    }

    // 标题（# ~ ####）
    const heading = /^(#{1,4})\s+(.+)$/.exec(trimmed)
    if (heading) {
      const level = heading[1].length
      const inner = renderInlineMarkdown(heading[2].trim())
      if (level === 1) blocks.push(<h3 key={k++} className="md-h1">{inner}</h3>)
      else if (level === 2) blocks.push(<h4 key={k++} className="md-h2">{inner}</h4>)
      else if (level === 3) blocks.push(<h5 key={k++} className="md-h3">{inner}</h5>)
      else blocks.push(<h6 key={k++} className="md-h4">{inner}</h6>)
      i++
      continue
    }

    // 引用块
    if (trimmed.startsWith('>')) {
      const quoteLines: string[] = []
      while (i < lines.length && lines[i].trim().startsWith('>')) {
        quoteLines.push(lines[i].trim().replace(/^>\s?/, ''))
        i++
      }
      blocks.push(
        <blockquote key={k++}>
          {renderInlineMarkdown(quoteLines.join(' '))}
        </blockquote>,
      )
      continue
    }

    // 无序列表（支持缩进二级子项）
    if (/^\s*[-*+]\s+/.test(raw)) {
      const items: { text: string; sub: string[] }[] = []
      while (i < lines.length && /^\s*[-*+]\s+/.test(lines[i])) {
        const line = lines[i]
        const indent = line.search(/\S/)
        const body = line.replace(/^\s*[-*+]\s+/, '')
        if (indent >= 2 && items.length > 0) {
          items[items.length - 1].sub.push(body)
        } else {
          items.push({ text: body, sub: [] })
        }
        i++
      }
      blocks.push(
        <ul key={k++}>
          {items.map((it, idx) => (
            <li key={idx}>
              {renderInlineMarkdown(it.text)}
              {it.sub.length > 0 && (
                <ul>
                  {it.sub.map((s, si) => <li key={si}>{renderInlineMarkdown(s)}</li>)}
                </ul>
              )}
            </li>
          ))}
        </ul>,
      )
      continue
    }

    // 有序列表
    if (/^\s*\d+\.\s+/.test(raw)) {
      const items: string[] = []
      while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*\d+\.\s+/, ''))
        i++
      }
      blocks.push(
        <ol key={k++}>
          {items.map((it, idx) => <li key={idx}>{renderInlineMarkdown(it)}</li>)}
        </ol>,
      )
      continue
    }

    // 普通段落
    const para: string[] = []
    while (
      i < lines.length
      && lines[i].trim()
      && !/^(#{1,4}\s|```|>|[-*+]\s|\d+\.\s|!\[[^\]]*\]\(https:\/\/|(-{3,}|\*{3,}|_{3,})$)/.test(lines[i].trim())
    ) {
      para.push(lines[i].trim())
      i++
    }
    blocks.push(<p key={k++}>{renderInlineMarkdown(para.join(' '))}</p>)
  }

  return <div className={className ? `md-view ${className}` : 'md-view'}>{blocks}</div>
}
