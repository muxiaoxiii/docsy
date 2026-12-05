import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import {
  DEFAULT_DOCX_STYLE,
  DOCX_STYLE_PRESETS,
  MARKDOWN_OUTPUT_FORMATS,
  docxStyleHintText,
  markdownOutputError,
  markdownMediaHint,
  migrateMarkdownPreferences,
} from './conversionCapabilities.js'

describe('Markdown 导出能力与原生实现一致', () => {
  it('界面只提供原生解析器实际接受的输出格式', () => {
    const source = readFileSync(new URL('../../../../src-tauri/src/markdown/mod.rs', import.meta.url), 'utf8')
    const parser = source.split('impl OfficeOutputFormat {')[1].split('fn extension')[0]
    const accepted = [...parser.matchAll(/"([a-z0-9]+)"\s*=>\s*Ok\(Self::/g)].map((match) => match[1])
    expect(accepted.length).toBeGreaterThan(0)
    expect(MARKDOWN_OUTPUT_FORMATS.map((option) => option.value).sort()).toEqual(accepted.sort())
    for (const format of accepted) expect(markdownOutputError(format)).toBe('')
    expect(markdownOutputError('pdf')).toContain('不支持导出 PDF')
    expect(markdownOutputError('odt')).toContain('不支持的 Markdown 输出格式')
  })

  it('Word 版式预设与后端 DocxStylePreset::parse 一致，默认仿宋法律文书，其余使用宋体', () => {
    const source = readFileSync(new URL('../../../../src-tauri/src/markdown/md_to_docx.rs', import.meta.url), 'utf8')
    const parser = source.split('impl DocxStylePreset {')[1].split('fn body_size')[0]
    const accepted = [...parser.matchAll(/"([a-z0-9]+)"\s*=>\s*Ok\(Self::/g)].map((match) => match[1])
    expect(DEFAULT_DOCX_STYLE).toBe('legal')
    expect(accepted).toHaveLength(6)
    expect(DOCX_STYLE_PRESETS.map((p) => p.value)).toEqual(accepted)
    expect(DOCX_STYLE_PRESETS.find((p) => p.value === 'legal')?.fontTag).toBe('仿宋')
    for (const preset of DOCX_STYLE_PRESETS.filter((p) => p.value !== 'legal')) {
      expect(preset.fontTag).toBe('宋体')
    }
    expect(docxStyleHintText('editorial')).toContain('松绿')
    expect(docxStyleHintText('unknown')).toContain('仿宋')
  })

  it('首次从旧版默认 professional 迁移为 legal，之后保留用户的显式选择', () => {
    expect(migrateMarkdownPreferences(null)).toBeNull()
    expect(migrateMarkdownPreferences({ docxStyle: 'professional' })).toEqual({
      docxStyle: 'legal',
      docxStyleV2: true,
    })
    expect(migrateMarkdownPreferences({ docxStyle: 'compact' })).toEqual({
      docxStyle: 'compact',
      docxStyleV2: true,
    })
    expect(migrateMarkdownPreferences({ docxStyle: 'professional', docxStyleV2: true })).toEqual({
      docxStyle: 'professional',
      docxStyleV2: true,
    })
    expect(migrateMarkdownPreferences({ docxStyle: 'nonexistent', docxStyleV2: true })).toEqual({
      docxStyle: 'legal',
      docxStyleV2: true,
    })
  })

  it('按输出格式说明公式的可编辑性与图片回退', () => {
    expect(markdownMediaHint('docx')).toContain('不支持的公式回退为图片')
    expect(markdownMediaHint('xlsx')).toContain('不会转换为 Excel 计算公式')
    expect(markdownMediaHint('pptx')).toContain('不会转换为可编辑')
    expect(markdownMediaHint('html')).toContain('图片')
  })
})
