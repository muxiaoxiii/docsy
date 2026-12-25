import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'

vi.mock('vue', async (original) => ({
  ...(await original()),
  onBeforeUnmount: vi.fn(),
  useSSRContext: () => ({ modules: new Set() }),
}))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }))
vi.mock('element-plus', () => ({
  ElMessage: { error: vi.fn(), warning: vi.fn(), success: vi.fn() },
}))
vi.mock('../../../core/tauriBridge.js', () => ({
  getPdfPageCount: vi.fn(),
  openPath: vi.fn(),
  tauriCallSafe: vi.fn(),
  userFacingError: (error) => String(error),
}))

import { getPdfPageCount, tauriCallSafe } from '../../../core/tauriBridge.js'
import PdfCropWorkspace from './PdfCropWorkspace.vue'

describe('PdfCropWorkspace', () => {
  beforeEach(() => vi.clearAllMocks())

  it('加载 PDF 后计算裁剪指标，清空时会作废未完成的读取请求', async () => {
    let finishSlow
    getPdfPageCount.mockResolvedValueOnce({ ok: true, data: 6 }).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finishSlow = resolve
        }),
    )

    const exposed = {}
    PdfCropWorkspace.setup({}, { expose: (api) => Object.assign(exposed, api) })

    expect(await exposed.loadFile('/docs/sample.pdf')).toBe(true)
    expect(exposed.getPath()).toBe('/docs/sample.pdf')
    expect(exposed.cropMetrics.value).toEqual({
      widthPct: 100,
      heightPct: 100,
      leftPct: 0,
      topPct: 0,
      rightPct: 0,
      bottomPct: 0,
      isFullPage: true,
    })

    exposed.box.value = [0.1, 0.2, 0.9, 0.8]
    expect(exposed.cropMetrics.value).toEqual({
      widthPct: 80,
      heightPct: 60,
      leftPct: 10,
      topPct: 20,
      rightPct: 10,
      bottomPct: 20,
      isFullPage: false,
    })

    const pending = exposed.loadFile('/docs/slow.pdf')
    exposed.clearFile()
    finishSlow({ ok: true, data: 12 })
    expect(await pending).toBe(false)
    expect(exposed.getPath()).toBe('')
    expect(exposed.box.value).toEqual([0, 0, 1, 1])
  })

  it('按选定裁剪坐标与页码导出裁剪后的 PDF，且修改 outputDir 会清空过期输出，切换文件重置 scope/pageText', async () => {
    getPdfPageCount.mockResolvedValueOnce({ ok: true, data: 4 }).mockResolvedValueOnce({ ok: true, data: 8 })
    tauriCallSafe.mockResolvedValueOnce({ ok: true, data: '/docs/sample_cropped.pdf' })

    const exposed = {}
    PdfCropWorkspace.setup({}, { expose: (api) => Object.assign(exposed, api) })
    await exposed.loadFile('/docs/sample.pdf')
    exposed.scope.value = 'custom'
    exposed.pageText.value = '1-2'
    exposed.box.value = [0.1, 0.15, 0.85, 0.9]
    await exposed.exportPdf()

    expect(tauriCallSafe).toHaveBeenCalledWith('crop_pdf_pages', {
      args: {
        inputPath: '/docs/sample.pdf',
        outputDir: '/docs',
        pages: [1, 2],
        left: 0.1,
        top: 0.15,
        right: 0.85,
        bottom: 0.9,
      },
    })
    expect(exposed.output.value).toBe('/docs/sample_cropped.pdf')

    // 变更输出目录必须清空旧输出链接（E2-45）
    exposed.outputDir.value = '/other'
    await nextTick()
    expect(exposed.output.value).toBe('')

    // 加载新文件必须重置 scope 和 pageText（E2-45）
    await exposed.loadFile('/docs/next.pdf')
    expect(exposed.scope.value).toBe('current')
    expect(exposed.pageText.value).toBe('')
  })

  it('支持精确百分比边距输入与快捷裁剪预设', async () => {
    getPdfPageCount.mockResolvedValueOnce({ ok: true, data: 3 })
    const exposed = {}
    PdfCropWorkspace.setup({}, { expose: (api) => Object.assign(exposed, api) })
    await exposed.loadFile('/docs/crop.pdf')

    exposed.applyCropPreset('all-5')
    expect(exposed.box.value).toEqual([0.05, 0.05, 0.95, 0.95])
    exposed.applyCropPreset('header-8')
    expect(exposed.cropMetrics.value.topPct).toBe(8)
    exposed.setMarginPct('left', 12)
    expect(exposed.cropMetrics.value.leftPct).toBe(12)
    exposed.setMarginPct('right', 95)
    expect(exposed.box.value[2] - exposed.box.value[0]).toBeGreaterThanOrEqual(0.05)
  })

  it('开启目标 PPI 降采后会将 targetPpi 传入 crop_pdf_pages', async () => {
    getPdfPageCount.mockResolvedValueOnce({ ok: true, data: 2 })
    tauriCallSafe.mockResolvedValueOnce({ ok: true, data: '/docs/sample_cropped.pdf' })

    const exposed = {}
    PdfCropWorkspace.setup({}, { expose: (api) => Object.assign(exposed, api) })
    await exposed.loadFile('/docs/sample.pdf')
    exposed.box.value = [0.05, 0.05, 0.95, 0.95]
    exposed.targetPpi.value = 150
    await exposed.exportPdf()

    expect(tauriCallSafe).toHaveBeenCalledWith('crop_pdf_pages', {
      args: {
        inputPath: '/docs/sample.pdf',
        outputDir: '/docs',
        pages: [1],
        left: 0.05,
        top: 0.05,
        right: 0.95,
        bottom: 0.95,
        targetPpi: 150,
      },
    })
  })
})
