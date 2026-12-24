import React from 'react'
import { describe, expect, it } from 'vitest'
import { renderToStaticMarkup } from 'react-dom/server'
import { MarkdownView } from './MarkdownView'

describe('MarkdownView', () => {
  it('renders headings, blockquotes, nested lists, inline bold/code/links cleanly', () => {
    const md = [
      '## [0.3.2] - 2026-12-21',
      '',
      '> 整合包下载全流程稳定性补丁版',
      '',
      '### Fixed',
      '- **修复 CurseForge 403**：自动调用 `lookup_hashes` 补齐。',
      '  - 子项说明与 [发布页](https://github.com/youziawa/PomeloLauncher)',
      '',
      '<script>alert(1)</script>',
    ].join('\n')

    const html = renderToStaticMarkup(<MarkdownView content={md} />)
    expect(html).toContain('<h4 class="md-h2">[0.3.2] - 2026-12-21</h4>')
    expect(html).toContain('<blockquote>整合包下载全流程稳定性补丁版</blockquote>')
    expect(html).toContain('<h5 class="md-h3">Fixed</h5>')
    expect(html).toContain('<strong>修复 CurseForge 403</strong>')
    expect(html).toContain('<code>lookup_hashes</code>')
    expect(html).toContain('href="https://github.com/youziawa/PomeloLauncher"')
    expect(html).toContain('&lt;script&gt;alert(1)&lt;/script&gt;')
    expect(html).not.toContain('<script>')
  })

  it('renders https images safely and ignores non-https image schemes', () => {
    const md = [
      '![Spring Drop](https://launchercontent.mojang.com/images/spring.jpg)',
      '',
      '![Bad](javascript:alert(1))',
    ].join('\n')
    const html = renderToStaticMarkup(<MarkdownView content={md} />)
    expect(html).toContain('<figure class="md-figure"><img src="https://launchercontent.mojang.com/images/spring.jpg" alt="Spring Drop" loading="lazy"/><figcaption>Spring Drop</figcaption></figure>')
    expect(html).not.toContain('src="javascript:')
  })
})
