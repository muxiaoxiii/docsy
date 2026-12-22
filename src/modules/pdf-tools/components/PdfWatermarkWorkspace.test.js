import { beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('vue', async (original) => ({
  ...(await original()),
  useSSRContext: () => ({ modules: new Set() }),
}))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }))
vi.mock('element-plus', () => ({
  ElMessage: { error: vi.fn(), warning: vi.fn(), success: vi.fn() },
}))
vi.mock('../../../core/tauriBridge.js', () => ({
  tauriCallSafe: vi.fn(),
  tauriCallQuiet: vi.fn(),
  userFacingError: (error) => String(error),
}))

import { tauriCallQuiet, tauriCallSafe } from '../../../core/tauriBridge.js'
import PdfWatermarkWorkspace from './PdfWatermarkWorkspace.vue'

describe('PdfWatermarkWorkspace', () => {
  beforeEach(() => vi.clearAllMocks())

  it('加载 PDF 自动深度检测水印并默认仅勾选高置信度候选项', async () => {
    tauriCallSafe.mockResolvedValueOnce({
      ok: true,
      data: {
        totalPages: 449,
        pagesAnalyzed: 449,
        candidates: [
          {
            id: 'wm_text_1',
            kind: 'text',
            source: 'deep',
            title: '文字水印',
            previewText: '本书版权归Oxford University Press所有',
            positionLabel: '左下角',
            bboxNorm: [0, 0.96, 0.45, 0.99],
            opacity: 0.3,
            pageCount: 449,
            totalPages: 449,
            samplePages: [1, 2],
            riskLevel: 'low',
            defaultSelected: true,
          },
          {
            id: 'wm_img_1',
            kind: 'image',
            source: 'deep',
            title: '图片水印',
            thumbnailDataUrl: 'data:image/png;base64,AAAA',
            positionLabel: '右下角',
            bboxNorm: [0.55, 0.92, 1.0, 1.0],
            opacity: 0.3,
            pageCount: 449,
            totalPages: 449,
            samplePages: [1, 2],
            riskLevel: 'low',
            defaultSelected: true,
          },
          {
            id: 'wm_hf_1',
            kind: 'text',
            source: 'deep',
            title: '文字水印',
            previewText: 'CHAPTER 1',
            positionLabel: '顶部居中',
            bboxNorm: [0.3, 0.02, 0.7, 0.06],
            opacity: 1.0,
            pageCount: 100,
            totalPages: 449,
            samplePages: [5],
            riskLevel: 'high',
            defaultSelected: false,
          },
        ],
        hasDigitalSignatures: false,
      },
    })

    const exposed = {}
    PdfWatermarkWorkspace.setup({}, { expose: (api) => Object.assign(exposed, api) })
    expect(await exposed.loadFile('/docs/Law101.pdf')).toBe(true)
    expect(tauriCallSafe).toHaveBeenCalledWith('detect_pdf_watermarks', {
      args: { inputPath: '/docs/Law101.pdf', mode: 'deep' },
    })
    expect(exposed.candidates.value).toHaveLength(3)
    expect(exposed.selectedIds.value).toEqual(['wm_text_1', 'wm_img_1'])
  })

  it('支持单独选择候选项与指定页码范围移除，以及真实移除预览', async () => {
    tauriCallSafe
      .mockResolvedValueOnce({
        ok: true,
        data: {
          totalPages: 10,
          candidates: [
            { id: 'wm_text_1', kind: 'text', defaultSelected: true, samplePages: [1] },
            { id: 'wm_img_1', kind: 'image', defaultSelected: true, samplePages: [1] },
          ],
        },
      })
      .mockResolvedValueOnce({
        ok: true,
        data: { outputPath: '/docs/book_去水印.pdf', pagesModified: 3, removedOccurrences: 3 },
      })
    tauriCallQuiet.mockResolvedValue({
      ok: true,
      data: { imageDataUrl: 'data:image/png;base64,CLEAN', removedOnPage: 1, page: 2, totalPages: 10 },
    })

    const exposed = {}
    PdfWatermarkWorkspace.setup({}, { expose: (api) => Object.assign(exposed, api) })
    await exposed.loadFile('/docs/book.pdf')
    exposed.toggleCandidate('wm_img_1', false)
    expect(exposed.selectedIds.value).toEqual(['wm_text_1'])

    exposed.page.value = 2
    exposed.previewMode.value = 'removed'
    await exposed.refreshRemovedPreview()
    expect(tauriCallQuiet).toHaveBeenCalledWith('preview_pdf_watermark_removal', {
      args: {
        inputPath: '/docs/book.pdf',
        mode: 'deep',
        candidateIds: ['wm_text_1'],
        page: 2,
        dpi: 130,
      },
    })
    expect(exposed.removedPreviewUrl.value).toBe('data:image/png;base64,CLEAN')

    exposed.scope.value = 'custom'
    exposed.pageText.value = '1-3'
    await exposed.confirmRemove()
    expect(tauriCallSafe).toHaveBeenLastCalledWith('remove_pdf_watermarks', {
      args: {
        inputPath: '/docs/book.pdf',
        outputDir: null,
        mode: 'deep',
        candidateIds: ['wm_text_1'],
        pages: [1, 2, 3],
      },
    })
    expect(exposed.output.value).toBe('/docs/book_去水印.pdf')
  })
})
