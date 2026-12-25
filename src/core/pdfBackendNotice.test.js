import { describe, expect, it } from 'vitest'
import { formatBackendNoticeMessage } from './pdfBackendNotice.js'
import { transferTargets } from './fileTransfers.js'

describe('pdfBackendNotice & fileTransfers', () => {
  it('优先展示后端 message/detail，无预设文本时能格式化结构化 warnings 与 fallbackReason', () => {
    expect(formatBackendNoticeMessage('直接消息')).toBe('直接消息')
    expect(formatBackendNoticeMessage({ message: '已回退至 Qpdf' })).toBe('已回退至 Qpdf')
    expect(
      formatBackendNoticeMessage({
        warnings: [
          { type: 'SignatureValidityInvalidated', detail: { path: '/case/signed.pdf' } },
          {
            type: 'IncompleteFormAppearances',
            detail: { path: '/case/form.pdf', message: '表单缺少外观流，请核对输出' },
          },
        ],
      }),
    ).toContain('表单缺少外观流，请核对输出')
    expect(formatBackendNoticeMessage({ fallback_reason: 'UnsupportedEncryption' })).toContain('UnsupportedEncryption')
    expect(formatBackendNoticeMessage(null)).toBe('')
  })

  it('跨工具文件流转支持 TIFF / GIF / SVG / HEIC / HEIF 图片', () => {
    for (const file of ['/a.tiff', '/b.gif', '/c.svg', '/d.heic', '/e.heif']) {
      const ids = transferTargets([file]).map((t) => t.id)
      expect(ids).toContain('pdf-merge')
      expect(ids).toContain('long-slice')
      expect(ids).toContain('image-layout')
    }
  })
})
