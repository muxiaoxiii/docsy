import { beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('vue', async (importOriginal) => ({
  ...(await importOriginal()),
  onMounted: vi.fn(),
  onBeforeUnmount: vi.fn(),
  onDeactivated: vi.fn(),
  onActivated: vi.fn(),
}))
vi.mock('../../../core/composables/useWindowFileDrop.js', () => ({ useWindowFileDrop: vi.fn() }))
vi.mock('../../../core/composables/useWorkspacePreferences.js', () => ({
  useWorkspacePreferences: () => ({ start: vi.fn(), stop: vi.fn() }),
}))
vi.mock('../../../core/tauriBridge.js', () => ({
  tauriCallSafe: vi.fn(),
  tauriCallQuiet: vi.fn(async () => ({ ok: false })),
  userFacingError: vi.fn(),
  openPath: vi.fn(),
}))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }))
vi.mock('element-plus', () => ({
  ElMessage: { success: vi.fn(), warning: vi.fn(), error: vi.fn(), info: vi.fn() },
  ElMessageBox: { confirm: vi.fn() },
}))

import { nextTick } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { ElMessageBox } from 'element-plus'
import { tauriCallQuiet, tauriCallSafe, openPath } from '../../../core/tauriBridge.js'
import { useImagePaddlerState } from './useImagePaddlerState.js'

const images = Array.from({ length: 6 }, (_, index) => ({ path: `/images/${index}.png`, width: 100, height: 100 }))

describe('image paddler state integration', () => {
  beforeEach(() => vi.clearAllMocks())

  it('recomputes N-order for the actual remaining images and compact final-page grid', () => {
    const state = useImagePaddlerState()
    state.analysis.value = { images }
    state.settings.layout = '2x3'
    state.settings.order_mode = 'n'
    state.toggleImageExclusion({ item: images[0], excluded: true })
    expect(state.includedImages.value.map((image) => image.path)).toEqual(
      [1, 3, 5, 2, 4].map((n) => `/images/${n}.png`),
    )
    state.analysis.value = { images: images.slice(0, 4) }
    state.toggleImageExclusion({ item: images[0], excluded: false })
    state.settings.last_page_mode = 'reflow'
    expect(state.includedImages.value.map((image) => image.path)).toEqual([0, 2, 1, 3].map((n) => `/images/${n}.png`))
  })

  it('exports the displayed N-order exactly once', async () => {
    const state = useImagePaddlerState()
    state.folders.value = ['/images']
    state.analysis.value = { images }
    state.settings.layout = '2x3'
    state.settings.order_mode = 'n'
    state.settings.size_mode = 'manual'
    state.settings.scale_mode = 'fixed_width'
    state.settings.fixed_width_mm = 40
    tauriCallSafe.mockResolvedValue({ ok: true, data: { images: 6, pages: 1 } })
    await state.run()
    const payload = tauriCallSafe.mock.calls[0][1].args
    expect(payload.image_paths).toEqual([0, 2, 4, 1, 3, 5].map((index) => `/images/${index}.png`))
    expect(payload.order_mode).toBe('custom')
    expect(payload.fixed_width_mm).toBe(state.actualImageWidth.value)
  })

  it('does not restore an old analysis after clearing sources', async () => {
    let resolveRequest
    tauriCallSafe.mockReturnValue(
      new Promise((resolve) => {
        resolveRequest = resolve
      }),
    )
    const state = useImagePaddlerState()
    state.folders.value = ['/images']
    const pending = state.analyze()
    state.clearAllSources()
    resolveRequest({ ok: true, data: { images } })
    await pending
    expect(state.analysis.value).toBeNull()
    expect(state.analyzing.value).toBe(false)
  })

  it('reacts to width, layout and table mode changes', () => {
    const state = useImagePaddlerState()
    state.analysis.value = { images }
    state.settings.layout = '1x3'
    state.settings.scale_mode = 'fixed_width'
    state.settings.fixed_width_mm = 20
    const narrow = state.previewImageStyle(images[0]).width
    state.settings.fixed_width_mm = 40
    expect(parseFloat(state.previewImageStyle(images[0]).width)).toBeCloseTo(parseFloat(narrow) * 2)
    expect(state.previewGridStyle.value.gridTemplateColumns).toContain('repeat(3,')
    state.settings.output_format = 'docx'
    state.settings.use_table = false
    expect(state.previewGridStyle.value.gridTemplateColumns).toContain('repeat(1,')
    expect(state.optionLayoutLabel('1x3')).toBe('3 张（上下）')
    expect(state.previewNameStyle.value.color).toBe('#4B5563')
  })

  it('生成期间禁止清空，生成结束后清空素材与结果', async () => {
    let finishExport
    tauriCallSafe.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finishExport = resolve
        }),
    )
    const state = useImagePaddlerState()
    state.folders.value = ['/images']
    state.analysis.value = { images }
    const pending = state.run()
    state.clearAllSources()
    expect(state.folders.value).toEqual(['/images'])
    finishExport({ ok: true, data: { images: 6, pages: 1, output_path: '/old.pdf' } })
    await pending
    expect(state.generating.value).toBe(false)
    state.clearAllSources()
    expect(state.generatedResult.value).toBeNull()
    expect(state.analysis.value).toBeNull()
    expect(state.folders.value).toEqual([])
  })

  it('supports multi-page pagination navigation', () => {
    const state = useImagePaddlerState()
    state.analysis.value = { images }
    state.settings.layout = '2x1' // 2 per page, 6 images => 3 pages
    expect(state.totalPages.value).toBe(3)
    expect(state.currentPageIndex.value).toBe(0)
    expect(state.previewImages.value.length).toBe(2)
    expect(state.previewImages.value[0].path).toBe('/images/0.png')

    state.nextPage()
    expect(state.currentPageIndex.value).toBe(1)
    expect(state.previewImages.value[0].path).toBe('/images/2.png')

    state.goToPage(2)
    expect(state.currentPageIndex.value).toBe(2)
    expect(state.previewImages.value[0].path).toBe('/images/4.png')

    state.prevPage()
    expect(state.currentPageIndex.value).toBe(1)
  })

  it('handles single page scaling lifecycle with instant apply + cancel to global', () => {
    const state = useImagePaddlerState()
    state.analysis.value = { images }
    state.settings.layout = '2x1'
    state.settings.scale_mode = 'fixed_width'
    state.settings.fixed_width_mm = 50

    expect(state.activePageScale.value).toBe(100)
    expect(state.hasSavedScale.value).toBe(false)
    expect(state.isCurrentPageDirty.value).toBe(false)

    // Adjust slider on page 0 to 120% — 立即进入导出状态
    state.activePageScale.value = 120
    expect(state.isCurrentPageDirty.value).toBe(true)
    expect(state.pageScales.value[0]).toBeCloseTo(1.2)
    expect(state.hasSavedScale.value).toBe(true)

    // Switch to page 1 — 继承全局 100%
    state.nextPage()
    expect(state.currentPageIndex.value).toBe(1)
    expect(state.activePageScale.value).toBe(100)
    expect(state.hasSavedScale.value).toBe(false)
    expect(state.pageScales.value[0]).toBeCloseTo(1.2)

    // Switch back to page 0
    state.prevPage()
    expect(state.currentPageIndex.value).toBe(0)
    expect(state.activePageScale.value).toBe(120)
    expect(state.hasSavedScale.value).toBe(true)

    // Modify then cancel = 回到全局，清除局部覆盖
    state.activePageScale.value = 80
    expect(state.isCurrentPageDirty.value).toBe(true)
    state.cancelCurrentPageScale()
    expect(state.activePageScale.value).toBe(100)
    expect(state.pageScales.value[0]).toBeUndefined()
    expect(state.isCurrentPageDirty.value).toBe(false)

    // Local override then reset
    state.activePageScale.value = 130
    state.resetCurrentPageScale()
    expect(state.activePageScale.value).toBe(100)
    expect(state.hasSavedScale.value).toBe(false)
  })

  it('passes 1.0.7 arguments (page_scales, pair_mode, caption_position) to run', async () => {
    const state = useImagePaddlerState()
    state.folders.value = ['/images']
    state.analysis.value = { images }
    state.settings.layout = '2x1'
    state.pageScales.value = { 0: 1.15 }
    state.settings.pair_mode = 'page-gather'
    state.settings.caption_position = 'above'

    tauriCallSafe.mockResolvedValue({ ok: true, data: { images: 6, pages: 3 } })
    await state.run()

    const payload = tauriCallSafe.mock.calls[0][1].args
    expect(payload.page_scales).toEqual([1.15, 1.0, 1.0])
    expect(payload.pair_mode).toBe('page-gather')
    expect(payload.caption_position).toBe('above')
    expect(payload.print_safety_pad_mm).toBe(6)
  })

  it('detects page conflicts and provides badge resolvers and doclet tips', () => {
    const state = useImagePaddlerState()
    state.analysis.value = { images }
    state.settings.layout = '2x1'
    const badge = state.imageBadgeResolver(images[0])
    expect(badge).not.toBeNull()
    expect(badge.pageNumber).toBe(1)
    expect(badge.pageIndex).toBe(0)
    expect(typeof badge.color).toBe('string')
    expect(typeof state.currentPageConflictState.value.worstColor).toBe('string')
  })

  it('golden fixture: flow mode last page keeps grid by default, reflow only when opted in', () => {
    const state = useImagePaddlerState()
    const fiveImages = images.slice(0, 5)
    state.analysis.value = { images: fiveImages }
    state.settings.output_format = 'docx'
    state.settings.use_table = false
    state.settings.layout = '2x1' // Flow mode: 2 rows, 1 col per page

    expect(state.totalPages.value).toBe(3)
    // Page 0 has 2 images -> 2 rows, 1 col
    expect(state.previewSlots.value.length).toBe(2)
    expect(state.previewLayoutGrid.value).toEqual({ rows: 2, cols: 1 })

    // Jump to last page (page index 2) — 默认保留原网格，避免末页栏宽静默变化
    state.goToPage(2)
    expect(state.currentPageIndex.value).toBe(2)
    expect(state.previewSlots.value.length).toBe(1)
    expect(state.previewLayoutGrid.value).toEqual({ rows: 2, cols: 1 })

    // 显式选择末页重新铺满后才 compact
    state.settings.last_page_mode = 'reflow'
    expect(state.previewLayoutGrid.value).toEqual({ rows: 1, cols: 1 })
  })

  it('supports batch scale actions: global scale is independent, local overrides optional', () => {
    const state = useImagePaddlerState()
    state.analysis.value = { images } // 6 images, layout 2x1 -> 3 pages
    state.settings.layout = '2x1'
    expect(state.totalPages.value).toBe(3)

    // Set global scale to 85% — 不写死每页，新页自动继承
    state.activePageScale.value = 85
    state.applyScaleToAllPages()
    expect(state.globalScalePercent.value).toBe(85)
    expect(state.pageScales.value[0]).toBeUndefined()
    expect(state.pageScales.value[1]).toBeUndefined()

    // On page 1, adjust to 90% as local override
    state.goToPage(1)
    state.activePageScale.value = 90
    expect(state.pageScales.value[1]).toBeCloseTo(0.9)
    expect(state.pageScales.value[0]).toBeUndefined()
    expect(state.pageScales.value[2]).toBeUndefined()

    // Reset all
    state.resetAllPageScales()
    expect(Object.keys(state.pageScales.value).length).toBe(0)
    expect(state.globalScalePercent.value).toBe(100)
    expect(state.activePageScale.value).toBe(100)
  })

  it('supports image annotations and reserve note placeholder', () => {
    const state = useImagePaddlerState()
    state.analysis.value = { images }
    state.settings.layout = '2x1'

    const path = images[0].path
    // Default title is filename
    expect(state.imageTitle(path)).toBe('0.png')
    expect(state.imageDescription(path)).toBe('')

    // Set custom annotation
    state.setImageAnnotation(path, {
      title: '现场勘查照片 1',
      description: '拍摄时间：2026-09-18',
    })
    expect(state.imageTitle(path)).toBe('现场勘查照片 1')
    expect(state.imageDescription(path)).toBe('拍摄时间：2026-09-18')

    // Test reserve_note_placeholder
    state.settings.reserve_note_placeholder = true
    state.settings.note_placeholder_text = '[点击输入说明]'
    // Path with annotation keeps custom description
    expect(state.imageDescription(path)).toBe('拍摄时间：2026-09-18')
    // Other path gets placeholder
    expect(state.imageDescription(images[1].path)).toBe('[点击输入说明]')

    // Verify layoutMetrics reserves height for note
    expect(state.layoutMetrics.value.noteReserve).toBeGreaterThan(0)
  })

  it('P0 regression: previewImageAreaContainerStyle maps pair_mode alignment correctly', () => {
    const state = useImagePaddlerState()
    state.analysis.value = { images: images.slice(0, 2) } // 2 images, 2x1 grid
    state.settings.layout = '2x1'

    // page-gather: top image gathers down (flex-end), bottom image gathers up (flex-start)
    state.settings.pair_mode = 'page-gather'
    expect(state.previewImageAreaContainerStyle(0)).toEqual({
      justifyContent: 'center',
      alignItems: 'flex-end',
    })
    expect(state.previewImageAreaContainerStyle(1)).toEqual({
      justifyContent: 'center',
      alignItems: 'flex-start',
    })

    // page-spread: top image spreads up (flex-start), bottom image spreads down (flex-end)
    state.settings.pair_mode = 'page-spread'
    expect(state.previewImageAreaContainerStyle(0)).toEqual({
      justifyContent: 'center',
      alignItems: 'flex-start',
    })
    expect(state.previewImageAreaContainerStyle(1)).toEqual({
      justifyContent: 'center',
      alignItems: 'flex-end',
    })

    // 1x2 grid (side by side)
    state.settings.layout = '1x2'
    state.settings.pair_mode = 'page-gather'
    expect(state.previewImageAreaContainerStyle(0)).toEqual({
      justifyContent: 'flex-end',
      alignItems: 'center',
    })
    expect(state.previewImageAreaContainerStyle(1)).toEqual({
      justifyContent: 'flex-start',
      alignItems: 'center',
    })
  })

  it('P1 regression: safeColumnWidthValue does not drift on incomplete last page', () => {
    const state = useImagePaddlerState()
    // 3 images with 2x1 grid -> 2 pages: page 0 has 2 images, page 1 (last page) has 1 image
    state.analysis.value = { images: images.slice(0, 3) }
    state.settings.layout = '2x1'
    state.settings.margin_mm = 12
    state.settings.print_safety_pad_mm = 6

    const widthPage0 = state.safeColumnWidthValue.value
    state.goToPage(1) // 末页默认保留原网格
    expect(state.previewLayoutGrid.value).toEqual({ rows: 2, cols: 1 })
    expect(state.safeColumnWidthValue.value).toBe(widthPage0)
  })

  it('P1 & P2 regression: imageBadgeResolver uses per-page metrics and caches results', () => {
    const state = useImagePaddlerState()
    state.analysis.value = { images: images.slice(0, 3) } // 3 images, 2 pages
    state.settings.layout = '2x1'

    const badge0 = state.imageBadgeResolver(images[0])
    expect(badge0.pageNumber).toBe(1)
    expect(badge0.color).toBeDefined()

    const badge2 = state.imageBadgeResolver(images[2])
    expect(badge2.pageNumber).toBe(2)
    expect(badge2.color).toBeDefined()
  })

  it('renders border with robust inset box-shadow and visible white contrast', () => {
    const state = useImagePaddlerState()
    expect(state.previewCellStyle.value.boxShadow).toBe('none')

    state.settings.border_enabled = true
    state.settings.border_color = 'red'
    expect(state.previewCellStyle.value.boxShadow).toBe('inset 0 0 0 1.5px #dc2626')

    state.settings.border_color = 'white'
    expect(state.previewCellStyle.value.boxShadow).toContain('#ffffff')
    expect(state.previewCellStyle.value.boxShadow).toContain('rgba(0, 0, 0, 0.25)')
  })

  it('supports global scale controls across all pages', () => {
    const state = useImagePaddlerState()
    state.analysis.value = { images: images.slice(0, 4) }
    state.settings.layout = '2x1' // 2 per page -> 2 pages
    expect(state.totalPages.value).toBe(2)

    // Initially 100%
    expect(state.globalScalePercent.value).toBe(100)

    // Set global scale to 80% — 独立存储，导出按 effectiveScaleForPage 继承
    state.setGlobalScale(80)
    expect(state.globalScalePercent.value).toBe(80)
    expect(state.pageScales.value[0]).toBeUndefined()
    expect(state.pageScales.value[1]).toBeUndefined()

    // 重新分页后全局比例仍保留
    state.settings.layout = '1'
    expect(state.totalPages.value).toBe(4)
    expect(state.globalScalePercent.value).toBe(80)

    // Reset
    state.resetAllPageScales()
    expect(state.globalScalePercent.value).toBe(100)
    expect(Object.keys(state.pageScales.value).length).toBe(0)
  })

  it('smart width respects the narrower three-column reflow page', async () => {
    const state = useImagePaddlerState()
    state.analysis.value = {
      images: Array.from({ length: 7 }, (_, i) => ({
        path: `/images/${i}.png`,
        width: 2400,
        height: 800,
      })),
    }
    state.setImagesPerPage(4)
    state.setArrangeMode('grid')
    state.settings.last_page_mode = 'keep'
    const baseWidth = state.layoutAwareRecommendation.value.recommended_width_mm
    state.settings.last_page_mode = 'reflow'
    const width = state.layoutAwareRecommendation.value.recommended_width_mm
    const safeWidth = (210 - 2 * state.settings.margin_mm) / 3 - state.settings.print_safety_pad_mm
    expect(width).toBeLessThan(baseWidth)
    expect(width).toBeLessThanOrEqual(safeWidth)
    await nextTick()
    expect(state.settings.fixed_width_mm).toBe(width)
  })

  it('layout-aware recommendation updates with per-page count and does not overwrite layout on import apply', () => {
    const state = useImagePaddlerState()
    const wideImages = Array.from({ length: 9 }, (_, index) => ({
      path: `/images/wide_${index}.png`,
      width: 1920,
      height: 1080,
    }))
    state.analysis.value = {
      images: wideImages,
      recommended: {
        orientation: 'portrait',
        layout: '2x1',
        scale_mode: 'fixed_width',
        recommended_width_mm: 165,
        margin_mm: 12,
        show_filename: true,
        reason: '导入推荐：竖页上下 2 张',
      },
    }
    state.settings.size_mode = 'smart'
    state.settings.images_per_page = 2
    state.settings.arrange_mode = 'stack'
    state.settings.scale_mode = 'fixed_width'
    state.settings.fixed_width_mm = 165
    state.settings.layout = '2x1'

    const widthTwo = state.layoutAwareRecommendation.value.recommended_width_mm
    expect(widthTwo).toBeGreaterThan(80)

    // 切到 9 张：智能宽度必须跟着变小，而不是仍用 165
    state.setImagesPerPage(9)
    expect(state.perPage.value).toBe(9)
    const recNine = state.layoutAwareRecommendation.value
    expect(recNine.recommended_width_mm).toBeLessThan(widthTwo)
    expect(recNine.recommended_width_mm).toBeLessThanOrEqual(recNine.safe_column_width_mm + 1)
    // smart 模式自动收敛固定宽度
    expect(state.settings.fixed_width_mm).toBe(recNine.recommended_width_mm)
    expect(state.settings.layout).toBe('3x3')

    // 应用导入推荐会改回导入方案的布局
    state.applyImportRecommendation(false)
    expect(state.perPage.value).toBe(2)
    expect(state.settings.layout).toBe('2x1')
    expect(state.settings.fixed_width_mm).toBe(165)

    // 应用当前布局智能尺寸不改张数
    state.setImagesPerPage(4)
    const beforeLayout = state.settings.layout
    state.applyCurrentLayoutRecommendation(false)
    expect(state.settings.layout).toBe(beforeLayout)
    expect(state.settings.fixed_width_mm).toBe(state.layoutAwareRecommendation.value.recommended_width_mm)
    expect(state.settings.fixed_width_mm).toBeLessThan(165)
  })

  it('exports current page scale immediately (preview == export) and inherits global on new pages', async () => {
    const state = useImagePaddlerState()
    state.folders.value = ['/images']
    state.analysis.value = { images }
    state.settings.layout = '2x1'
    state.setGlobalScale(80)

    // 当前页调到 75%，无需点保存即进入导出参数
    state.activePageScale.value = 75
    tauriCallSafe.mockResolvedValue({ ok: true, data: { images: 6, pages: 3 } })
    await state.run()
    const payload = tauriCallSafe.mock.calls[0][1].args
    expect(payload.page_scales[0]).toBeCloseTo(0.75)
    expect(payload.page_scales[1]).toBeCloseTo(0.8)
    expect(payload.page_scales[2]).toBeCloseTo(0.8)
  })

  it('changing caption gap keeps image geometry and moves only text by the requested distance', async () => {
    const { nextTick } = await import('vue')
    for (const mode of ['smart', 'manual', 'fit', 'original']) {
      for (const position of ['above', 'below']) {
        const state = useImagePaddlerState()
        state.analysis.value = { images: images.slice(0, 2) }
        state.settings.caption_position = position
        state.setSizeMode(mode)
        if (mode === 'manual') state.settings.fixed_width_mm = 80
        state.settings.caption_gap_mm = 2
        await nextTick()
        const beforeDraw = state.previewImageStyle(images[0])
        const beforeArea = state.previewImageAreaStyle.value
        const beforeWidth = state.layoutAwareRecommendation.value.recommended_width_mm
        const beforeCaptionTop = parseFloat(state.previewCaptionStyle(images[0], 0).top)
        state.settings.caption_gap_mm = 8
        await nextTick()
        expect(state.previewImageStyle(images[0])).toEqual(beforeDraw)
        expect(state.previewImageAreaStyle.value).toEqual(beforeArea)
        expect(state.layoutAwareRecommendation.value.recommended_width_mm).toBe(beforeWidth)
        const caption = state.previewCaptionStyle(images[0], 0)
        expect(caption.position).toBe('absolute')
        const afterCaptionTop = parseFloat(caption.top)
        // 标题必须随间距移动（禁止“只动图、不动字”）
        const deltaPct = afterCaptionTop - beforeCaptionTop
        const deltaMm = (deltaPct / 100) * state.layoutMetrics.value.cellHeight
        expect(deltaMm).toBeCloseTo(position === 'above' ? -6 : 6, 6)
        state.settings.caption_position = position === 'above' ? 'below' : 'above'
        await nextTick()
        const flipped = parseFloat(state.previewCaptionStyle(images[0], 0).top)
        if (state.settings.caption_position === 'above') expect(flipped).toBeLessThan(afterCaptionTop)
        else expect(flipped).toBeGreaterThan(afterCaptionTop)
      }
    }
  })
})

describe('停更候选回归', () => {
  const squares = (count) =>
    Array.from({ length: count }, (_, i) => ({ path: `/A/${i}.png`, width: 2000, height: 2000 }))

  it('长说明立即使导出汇总与当前页冲突一致', async () => {
    const state = useImagePaddlerState()
    state.folders.value = ['/A']
    state.analysis.value = { images: squares(2) }
    state.settings.size_mode = 'manual'
    state.settings.fixed_width_mm = 125
    expect(state.conflictSummaryList.value).toHaveLength(0)
    state.imageAnnotations.value = { '/A/0.png': { description: '很长的图片说明'.repeat(50) } }
    expect(state.conflictSummaryList.value.length).toBeGreaterThan(0)
    await state.handleStartGenerate()
    expect(state.conflictDialogVisible.value).toBe(true)
  })

  it('原图 140% 的预览和预检都报告越界', () => {
    const state = useImagePaddlerState()
    state.analysis.value = { images: squares(1) }
    state.setImagesPerPage(1)
    state.setSizeMode('original')
    state.setGlobalScale(140)
    expect(parseFloat(state.previewImageStyle(squares(1)[0]).width)).toBeGreaterThan(100)
    expect(state.conflictSummaryList.value.length).toBeGreaterThan(0)
  })

  it('自定义行列与实际图注改变后在 watcher 完成时更新智能宽度', async () => {
    const { nextTick } = await import('vue')
    const state = useImagePaddlerState()
    state.analysis.value = { images: squares(8) }
    state.setImagesPerPage('custom')
    await nextTick()
    const old = state.settings.fixed_width_mm
    state.activePageScale.value = 120
    state.settings.custom_cols = 4
    await nextTick()
    expect(state.settings.fixed_width_mm).toBeLessThan(old)
    expect(state.settings.fixed_width_mm).toBe(state.currentRecommendedWidth.value)
    expect(state.pageScales.value).toEqual({})
    state.setImagesPerPage(3)
    state.setArrangeMode('stack')
    await nextTick()
    const beforeTitle = state.settings.fixed_width_mm
    state.settings.filename_font_size_pt = 24
    await nextTick()
    expect(state.settings.fixed_width_mm).toBeLessThan(beforeTitle)
    expect(state.conflictSummaryList.value).toHaveLength(0)
  })

  it('分文件夹分别分页并传递各页比例，奇数末页不混合', async () => {
    const { nextTick } = await import('vue')
    const state = useImagePaddlerState()
    state.folders.value = ['/A', '/B']
    state.analysis.value = { images: [...squares(2), { ...squares(1)[0], path: '/B/0.png' }] }
    state.settings.output_mode = 'per_folder'
    await nextTick()
    expect(state.totalPages.value).toBe(2)
    state.activePageScale.value = 80
    state.nextPage()
    expect(state.previewImages.value.map((i) => i.path)).toEqual(['/B/0.png'])
    state.activePageScale.value = 120
    tauriCallSafe.mockResolvedValue({ ok: true, data: { images: 3, pages: 2 } })
    await state.run()
    const payload = tauriCallSafe.mock.calls.findLast(([cmd]) => cmd === 'run_image_paddler')[1].args
    expect(payload.page_scales).toEqual([0.8, 1.2])
    state.settings.output_mode = 'merged'
    expect(state.pageScales.value).toEqual({})
  })

  it('同数量换素材或排除图片不会继承旧页比例', () => {
    const state = useImagePaddlerState()
    state.analysis.value = { images: squares(4) }
    state.activePageScale.value = 120
    state.analysis.value = { images: squares(4).map((i) => ({ ...i, path: i.path.replace('/A/', '/B/') })) }
    expect(state.pageScales.value).toEqual({})
    state.activePageScale.value = 80
    state.toggleImageExclusion({ item: state.analysis.value.images[0], excluded: true })
    expect(state.pageScales.value).toEqual({})
  })

  it('细长素材智能宽度允许小于 20mm；说明独立开启时保留间距', async () => {
    const { nextTick } = await import('vue')
    const state = useImagePaddlerState()
    state.analysis.value = { images: [{ path: '/A/tall.png', width: 100, height: 10000 }] }
    state.settings.show_filename = false
    state.imageAnnotations.value = { '/A/tall.png': { description: '说明' } }
    await nextTick()
    expect(state.settings.fixed_width_mm).toBeLessThan(20)
    expect(state.captionGapMm.value).toBe(2)
    expect(state.previewCaptionStyle(state.analysis.value.images[0], 0).top).toContain('%')
  })
})

it('custom title renders in preview and fixed width obeys the native 500mm limit', () => {
  const state = useImagePaddlerState()
  state.analysis.value = { images: [{ path: '/A/plain.png', width: 1000, height: 1000 }] }
  state.imageAnnotations.value = { '/A/plain.png': { title: '自定义标题\n第二行' } }
  expect(state.fileNameLines('/A/plain.png')).toEqual(['自定义标题', '第二行'])
  state.setSizeMode('manual')
  state.settings.fixed_width_mm = 500
  state.setGlobalScale(140)
  const drawWidth = (parseFloat(state.previewImageStyle(state.analysis.value.images[0]).width) * 186) / 100
  expect(drawWidth).toBeCloseTo(500)
})

describe('输出目录选择与结果入口', () => {
  beforeEach(() => vi.clearAllMocks())
  it('选择目录传入导出，取消选择保留原目录，执行中不能改目录', async () => {
    const state = useImagePaddlerState()
    state.folders.value = ['/images']
    state.analysis.value = { images: images.slice(0, 2) }
    open.mockResolvedValueOnce('/export/我的排版')
    await state.chooseOutputDirectory()
    expect(state.settings.output_dir).toBe('/export/我的排版')
    open.mockResolvedValueOnce(null)
    await state.chooseOutputDirectory()
    expect(state.settings.output_dir).toBe('/export/我的排版')
    state.generating.value = true
    await state.chooseOutputDirectory()
    expect(open).toHaveBeenCalledTimes(2)
    state.generating.value = false
    tauriCallSafe.mockResolvedValueOnce({ ok: true, data: { output_path: '/export/我的排版/a.pdf' } })
    await state.run()
    expect(tauriCallSafe).toHaveBeenCalledWith('run_image_paddler', {
      args: expect.objectContaining({ output_dir: '/export/我的排版' }),
    })
    openPath.mockResolvedValue({ ok: true })
    await state.openGeneratedDirectory(state.generatedOutputDirectories.value[0])
    expect(openPath).toHaveBeenCalledWith('/export/我的排版')
  })
  it('分组输出列出所有不同的结果目录', () => {
    const state = useImagePaddlerState()
    state.generatedResult.value = { output_paths: ['/A/a.pdf', '/B/b.pdf', '/A/c.pdf'] }
    expect(state.generatedOutputDirectories.value).toEqual(['/A', '/B'])
  })
})

describe('non-destructive layout rotation', () => {
  it('keeps source dimensions and annotations through reorder, export and four rotations', async () => {
    const state = useImagePaddlerState()
    const path = '/images/landscape.png'
    state.folders.value = ['/images']
    state.analysis.value = { images: [{ path, width: 1920, height: 1080 }, images[0]] }
    state.setImageAnnotation(path, { title: 'Titre 日本語 한국어', description: 'Note' })
    state.rotateImage({ path })
    expect(state.imageRotation(path)).toBe(90)
    expect(state.orderedImages.value[0]).toMatchObject({ width: 1080, height: 1920 })
    state.reorderLayoutImages({ from: 0, to: 1 })
    expect(state.analysis.value.images[1]).toMatchObject({ width: 1920, height: 1080 })
    expect(state.orderedImages.value[1]).toMatchObject({ width: 1080, height: 1920 })
    state.settings.size_mode = 'manual'
    state.settings.fixed_width_mm = 30
    tauriCallSafe.mockResolvedValue({ ok: true, data: { images: 2, pages: 1 } })
    await state.run()
    const call = tauriCallSafe.mock.calls.findLast(([command]) => command === 'run_image_paddler')
    expect(call[1].args.image_annotations[path]).toEqual({
      rotation_degrees: 90,
      title: 'Titre 日本語 한국어',
      description: 'Note',
    })
    state.generating.value = true
    state.rotateImage({ path })
    expect(state.imageRotation(path)).toBe(90)
    state.generating.value = false
    for (let i = 0; i < 3; i++) state.rotateImage({ path })
    expect(state.imageRotation(path)).toBe(0)
    expect(state.orderedImages.value[1]).toMatchObject({ width: 1920, height: 1080 })
    expect(state.getImageAnnotation(path).title).toBe('Titre 日本語 한국어')
  })

  it.each(['above', 'below'])(
    'fits mixed orientations with %s captions and exports the chosen scale',
    async (position) => {
      const state = useImagePaddlerState()
      const mixed = [
        { path: '/images/landscape.png', width: 1920, height: 1080 },
        { path: '/images/portrait.png', width: 1080, height: 1920 },
      ]
      state.folders.value = ['/images']
      state.analysis.value = { images: mixed }
      state.settings.layout = '2x1'
      state.settings.orientation = 'portrait'
      state.setSizeMode('manual')
      state.settings.fixed_width_mm = 160
      state.settings.caption_position = position
      state.settings.caption_gap_mm = 8
      state.setImageAnnotation(mixed[0].path, { description: 'First line\nSecond line' })
      await nextTick()
      state.activePageScale.value = 80
      expect(state.currentPageConflicts.value.some((item) => item.captionOverlap)).toBe(true)
      state.autoFitCurrentPageScale()
      expect(
        state.currentPageConflicts.value.every((item) => !item.overflow && !item.overlap && !item.captionOverlap),
      ).toBe(true)
      tauriCallSafe.mockResolvedValue({ ok: true, data: { images: 2, pages: 1 } })
      await state.run()
      const call = tauriCallSafe.mock.calls.findLast(([command]) => command === 'run_image_paddler')
      expect(call[1].args.page_scales[0]).toBeCloseTo(state.activePageScale.value / 100)
    },
  )
})

describe('第 2 批缓存清理与流转保护', () => {
  beforeEach(() => vi.clearAllMocks())

  it('clearAllSources 清空排除记录、比例与预览缓存，analyze 自动剪枝失效记录', async () => {
    const state = useImagePaddlerState()
    state.folders.value = ['/A']
    state.analysis.value = { images: images.slice(0, 2) }
    state.toggleImageExclusion({ item: images[0], excluded: true })
    state.toggleImageExclusion({ item: images[1], excluded: true })
    state.toggleImageExclusion({ item: images[1], excluded: false })
    expect(state.exclusionByPath.value['/images/1.png']).toBeUndefined()
    state.setImageAnnotation('/images/0.png', { title: '保留注释' })
    state.setImageAnnotation('/images/stale.png', { title: '过期注释' })
    state.pageScales.value = { 0: 0.9 }
    state.previewSources[JSON.stringify(['/images/0.png', 0])] = 'data:image/png;base64,old'

    tauriCallSafe.mockResolvedValueOnce({ ok: true, data: { images: [images[1]] } })
    await state.analyze()
    expect(state.exclusionByPath.value['/images/0.png']).toBeUndefined()
    expect(state.imageAnnotations.value['/images/stale.png']).toBeUndefined()

    state.toggleImageExclusion({ item: images[1], excluded: true })
    state.clearAllSources()
    expect(state.exclusionByPath.value).toEqual({})
    expect(state.pageScales.value).toEqual({})
    expect(Object.keys(state.previewSources)).toEqual([])
  })

  it('预览缓存超过 48 项时执行 LRU 淘汰且保留当前页可见图片', async () => {
    const state = useImagePaddlerState()
    const visibleImg = { path: '/img/visible.png', width: 100, height: 100 }
    const pool = [
      visibleImg,
      ...Array.from({ length: 55 }, (_, i) => ({ path: `/img/${i}.png`, width: 100, height: 100 })),
    ]
    state.analysis.value = { images: pool }
    state.settings.layout = '1'
    tauriCallQuiet.mockImplementation(async (_cmd, { path }) => ({ ok: true, data: `data:${path}` }))

    await state.preloadImages(pool.map((i) => i.path))
    expect(Object.keys(state.previewSources)).toHaveLength(48)
    expect(state.imageSrc('/img/visible.png')).toBe('data:/img/visible.png')
  })

  it('工作台已有素材时传入新图片会先弹窗确认，取消后保留原素材', async () => {
    const onInitialPathsLoaded = vi.fn()
    const state = useImagePaddlerState({
      initialTransfer: () => ({ paths: ['/new/1.png', '/new/2.png'], sourceLabel: '视频抽帧' }),
      onInitialPathsLoaded,
    })
    state.folders.value = ['/existing']
    ElMessageBox.confirm.mockRejectedValueOnce('cancel')
    await state.consumeIncomingTransfer()
    expect(ElMessageBox.confirm).toHaveBeenCalledTimes(1)
    expect(state.folders.value).toEqual(['/existing'])
    expect(onInitialPathsLoaded).toHaveBeenCalledTimes(1)
  })

  it('追加普通图片会清理残留的抽帧 sourceDecisions，且分析中禁止重入选择器', async () => {
    const state = useImagePaddlerState()
    state.loadImagePaths(['/frames/1.jpg'], {
      sourceKind: 'video-frames',
      selection: [{ path: '/frames/1.jpg', decision: 'exclude', reason: '重复' }],
    })
    expect(state.isImageExcluded({ path: '/frames/1.jpg' })).toBe(true)

    state.analyzing.value = true
    open.mockResolvedValueOnce(['/extra/a.png'])
    await state.addImages()
    expect(open).not.toHaveBeenCalled()

    state.analyzing.value = false
    open.mockResolvedValueOnce(['/extra/a.png'])
    await state.addImages()
    expect(state.isImageExcluded({ path: '/frames/1.jpg' })).toBe(false)
    expect(state.folders.value).toContain('/extra/a.png')
  })

  it('Batch 4 回归：DOCX 段落切换不破坏排列模式、手动宽度不被智能全局覆盖、loadImagePaths 清理旧状态、run 异常复位并规范化空值', async () => {
    const { nextTick } = await import('vue')
    const state = useImagePaddlerState()
    state.setImagesPerPage(2)
    state.setArrangeMode('side')
    expect(state.settings.layout).toBe('1x2')

    // 切到 DOCX 段落模式再切回表格，应恢复 'side' (1x2)
    state.settings.output_format = 'docx'
    state.settings.use_table = false
    await nextTick()
    expect(state.effectiveArrangeMode.value).toBe('stack')
    state.settings.use_table = true
    await nextTick()
    expect(state.effectiveArrangeMode.value).toBe('side')
    expect(state.settings.layout).toBe('1x2')

    // 手动固定宽度模式下点击全局智能比例不应覆盖用户的 fixed_width_mm
    state.folders.value = ['/A']
    state.analysis.value = { images: images.slice(0, 2) }
    state.setSizeMode('manual')
    state.settings.fixed_width_mm = 95
    state.autoFitAllPagesScale()
    expect(state.settings.fixed_width_mm).toBe(95)

    // 同目录多张图片时 effectiveOutputMode 收敛为 merged
    state.folders.value = ['/same/1.png', '/same/2.png']
    state.analysis.value = {
      images: [
        { path: '/same/1.png', width: 200, height: 200 },
        { path: '/same/2.png', width: 200, height: 200 },
      ],
    }
    state.settings.output_mode = 'per_folder'
    expect(state.hasMultipleFolders.value).toBe(false)
    expect(state.effectiveOutputMode.value).toBe('merged')

    // run() 规范化空数值，且底层抛异常时 finally 复位 generating
    state.settings.margin_mm = null
    state.settings.filename_font_size_pt = ''
    tauriCallSafe.mockResolvedValueOnce({ ok: true, data: { images: 2, pages: 1 } })
    await state.run()
    const runArgs = tauriCallSafe.mock.calls.findLast(([c]) => c === 'run_image_paddler')[1].args
    expect(runArgs.margin_mm).toBe(12)
    expect(runArgs.filename_font_size_pt).toBe(8)
    expect(runArgs.output_mode).toBe('merged')

    tauriCallSafe.mockRejectedValueOnce(new Error('IPC broken'))
    await state.run()
    expect(state.generating.value).toBe(false)

    // loadImagePaths 替换素材时清空旧排除/批注/页比例与预览缓存
    state.toggleImageExclusion({ item: { path: '/same/1.png' }, excluded: true })
    state.setImageAnnotation('/same/1.png', { title: '旧标题' })
    state.pageScales.value = { 0: 0.85 }
    state.previewSources['stale'] = 'data:old'
    state.loadImagePaths(['/fresh/1.png'])
    expect(state.exclusionByPath.value).toEqual({})
    expect(state.imageAnnotations.value).toEqual({})
    expect(state.pageScales.value).toEqual({})
    expect(Object.keys(state.previewSources)).toEqual([])
  })
})
