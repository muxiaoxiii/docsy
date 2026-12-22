import { describe, expect, it } from 'vitest'
import { getHomeCards } from './moduleRegistry.js'
import { searchTools, settingsSections } from './toolCatalog.js'

describe('tool finder', () => {
  const cards = getHomeCards()
  it('offers distinct destinations and all settings sections', () => {
    const results = searchTools(cards, '')
    expect(new Set(results.map((item) => JSON.stringify(item.to))).size).toBe(27)
    expect(results.filter((item) => item.to.name === 'settings').map((item) => item.to.query.section)).toEqual(
      settingsSections.map((item) => item.key),
    )
  })
  it.each([
    ['PDF压缩', 'pdf-tools', 'compress'],
    ['去水印', 'pdf-tools', 'watermark'],
    ['证据 页码', 'evidence-pdf', 'merge'],
    ['excel 批量', 'template', 'render'],
    ['PPTX', 'markdown-convert', undefined],
    ['CLI', 'settings', 'extensions'],
  ])('resolves %s', (query, name, section) => {
    const [result] = searchTools(cards, query)
    expect(result.to.name).toBe(name)
    expect(result.to.params?.tab ?? result.to.query?.section).toBe(section)
  })
  it('keeps hidden workspaces out of results but leaves settings accessible', () => {
    const visible = getHomeCards({ menu_visibility: { 'pdf-tools': false } })
    expect(searchTools(visible, '瘦身')).toEqual([])
    expect(searchTools([], '主菜单')[0].to.query.section).toBe('menu')
  })
})
