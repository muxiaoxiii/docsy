import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
vi.mock('vue', async (original) => ({
  ...(await original()),
  onMounted: vi.fn(),
  onUnmounted: vi.fn(),
  useSSRContext: () => ({ modules: new Set() }),
}))
vi.mock('../../../core/composables/useWindowFileDrop.js', () => ({ useWindowFileDrop: vi.fn() }))
vi.mock('../../../core/composables/useWorkspacePreferences.js', () => ({
  useWorkspacePreferences: () => ({ start: vi.fn(), stop: vi.fn() }),
}))
vi.mock('../../../core/tauriBridge.js', () => ({
  tauriCallSafe: vi.fn(),
  tauriCallQuiet: vi.fn(),
  openPath: vi.fn(),
  userFacingError: (error) => String(error),
  showLoading: () => 'test-import',
  hideLoading: vi.fn(),
  emitOperationUpdate: vi.fn(),
}))
vi.mock('element-plus', () => ({
  ElMessage: { success: vi.fn(), warning: vi.fn(), error: vi.fn(), info: vi.fn() },
  ElNotification: vi.fn(),
  ElMessageBox: { confirm: vi.fn(), prompt: vi.fn() },
}))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn(), save: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => vi.fn()) }))
import { tauriCallQuiet, tauriCallSafe } from '../../../core/tauriBridge.js'
import { open, save } from '@tauri-apps/plugin-dialog'
import { ElMessage, ElMessageBox, ElNotification } from 'element-plus'
import EvidencePdfWorkbench from './EvidencePdfWorkbench.vue'
import {
  buildEvidencePdfRulePayload,
  createEvidenceFile,
} from '../../../shared/pdf-tools/composables/useEvidencePdfSession.js'

describe('evidence mixed import recovery', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.stubGlobal('window', {
      localStorage: { getItem: () => null, setItem: vi.fn() },
      setInterval: vi.fn(() => 1),
      clearInterval: vi.fn(),
    })
    tauriCallQuiet.mockImplementation(async (command) =>
      command === 'convert_word_to_pdf'
        ? { ok: false, error: 'Office unavailable' }
        : { ok: true, data: command === 'get_pdf_page_count' ? 3 : false },
    )
  })
  afterEach(() => vi.unstubAllGlobals())
  it('移除或移动其他证据时保持当前预览文件和页码', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = ['/a.pdf', '/b.pdf', '/c.pdf'].map((path) => ({ ...createEvidenceFile(path), pages: 3 }))
    state.selectedOverlayIndex.value = 1
    await Promise.resolve()
    state.previewPage.value = 2
    state.moveOverlayFile(0, 1)
    await Promise.resolve()
    expect(state.selectedOverlayFile.value.path).toBe('/b.pdf')
    state.moveOverlayFile(0, 1)
    state.removeOverlayFile(0)
    await Promise.resolve()
    expect(state.selectedOverlayFile.value.path).toBe('/b.pdf')
    expect(state.previewPage.value).toBe(2)
  })
  it('真实预览返回前更改处理规则时丢弃过期结果', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = [{ ...createEvidenceFile('/a.pdf'), pages: 3 }]
    await Promise.resolve()
    let complete
    tauriCallSafe.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          complete = resolve
        }),
    )
    const pending = state.renderTruePreview()
    state.normalizeA4.value = !state.normalizeA4.value
    complete({ ok: true, data: { imageDataUrl: 'stale' } })
    await pending
    expect(state.truePreview.value).toBeNull()
    expect(state.truePreviewLoading.value).toBe(false)
  })
  it('手动导出按当前列表、刷新页数并按空白页设置计算目录', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = ['/b.pdf', '/a.pdf'].map((path) => ({ ...createEvidenceFile(path), pages: 99 }))
    state.insertHeaderFooterEnabled.value = false
    state.duplexSeparate.value = true
    state.duplexCountBlankPages.value = false
    save.mockResolvedValueOnce('/catalog.docx')
    tauriCallSafe.mockResolvedValueOnce({ ok: true })
    await state.exportEvidenceCatalog()
    expect(tauriCallSafe).toHaveBeenLastCalledWith(
      'export_evidence_catalog',
      expect.objectContaining({
        rows: [
          { number: '1', name: 'b', pageRange: '1–3' },
          { number: '2', name: 'a', pageRange: '4–6' },
        ],
      }),
    )
    state.duplexCountBlankPages.value = true
    save.mockResolvedValueOnce('/catalog2.docx')
    tauriCallSafe.mockResolvedValueOnce({ ok: true })
    await state.exportEvidenceCatalog()
    expect(tauriCallSafe).toHaveBeenLastCalledWith(
      'export_evidence_catalog',
      expect.objectContaining({
        rows: [
          { number: '1', name: 'b', pageRange: '1–4' },
          { number: '2', name: 'a', pageRange: '5–8' },
        ],
      }),
    )
  })
  it.each([
    [false, false, 3, '1', '2–3'],
    [true, false, 4, '1', '2–3'],
    [true, true, 4, '1–2', '3–4'],
  ])('合并后自动导出目录，双面 %s，空白页计入 %s', async (duplex, countBlank, mergedPages, firstRange, secondRange) => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = [
      { ...createEvidenceFile('/a.pdf'), pages: 1 },
      { ...createEvidenceFile('/b.pdf'), pages: 2 },
    ]
    state.duplexSeparate.value = duplex
    state.duplexCountBlankPages.value = countBlank
    state.optimizeSizeEnabled.value = false
    state.insertHeaderFooterEnabled.value = true
    state.globalApplyEnabled.value = true
    state.footerEnabled.value = true
    state.outputMode.value = 'files_and_merge'
    tauriCallQuiet.mockImplementation(async (command) => ({
      ok: true,
      data: command === 'get_pdf_page_count' ? mergedPages : false,
    }))
    let mergePayload
    tauriCallSafe.mockImplementation(async (command, data) => {
      if (command === 'apply_evidence_pdf_rules') {
        mergePayload = data.args
        return {
          ok: true,
          data: {
            results: [
              { inputPath: '/a.pdf', outputPath: '/out-a.pdf', pages: 1, warnings: [] },
              { inputPath: '/b.pdf', outputPath: '/out-b.pdf', pages: 2, warnings: [] },
            ],
            failed: [],
            merge: { status: 'done', outputPath: '/merged.pdf', outputMode: 'files_and_merge' },
          },
        }
      }
      if (command === 'export_merged_evidence_catalog') return { ok: true, data: '/merged_证据目录.docx' }
      return { ok: true, data: false }
    })
    expect(state.canApplyOverlay.value).toBe(true)
    await state.applyHeaderFooter()
    expect(mergePayload).toBeDefined()
    const secondJob = mergePayload.items[1]
    const printed = secondJob.extraOverlays.find((item) => item.artifactKind === 'PageNumber')
    expect(secondJob.pageStart + printed.numberOffset).toBe(countBlank ? 3 : 2)
    expect(printed.numberTotal).toBe(countBlank ? 4 : 3)
    const exportCall = tauriCallSafe.mock.calls.find((call) => call[0] === 'export_merged_evidence_catalog')
    expect(exportCall?.[1].rows.map((row) => row.pageRange)).toEqual([firstRange, secondRange])
    if (countBlank) {
      expect(mergePayload.merge.blankPageJobs[0].extraOverlays.some((item) => item.artifactKind === 'PageNumber')).toBe(
        true,
      )
      expect(mergePayload.merge.blankPageJobs[1]).toBeNull()
    } else expect(mergePayload.merge.blankPageJobs).toBeUndefined()
  })
  it.each(['merge', 'split'])(
    'clears %s task files, review plans and previews together while retaining processing settings',
    (workflow) => {
      const state = EvidencePdfWorkbench.setup({ workflow }, { expose: vi.fn() })
      state.overlayFiles.value = [createEvidenceFile('/a.pdf')]
      state.failedDocumentImports.value = [{ path: '/bad.docx' }]
      state.mergedImportPlan.value = { inputPath: '/source.pdf', items: [], totalPages: 10 }
      state.mergedImportPlans.value = [state.mergedImportPlan.value]
      state.truePreview.value = { imageDataUrl: 'old' }
      state.previewData.value = { page: 7 }
      state.previewPage.value = 7
      state.completedMergePath.value = '/old-output.pdf'
      state.editUndoStack.value = [{ filePath: '/a.pdf' }]
      state.headerPerFilePrefix.value = '对比文件'
      state.clearEvidenceFiles()
      expect(state.overlayFiles.value).toEqual([])
      expect(state.failedDocumentImports.value).toEqual([])
      expect(state.mergedImportPlans.value).toEqual([])
      expect(state.mergedImportPlan.value).toBeNull()
      expect(state.truePreview.value).toBeNull()
      expect(state.previewPage.value).toBe(1)
      expect(state.previewData.value).toEqual({})
      expect(state.completedMergePath.value).toBe('')
      expect(state.editUndoStack.value).toEqual([])
      expect(state.headerPerFilePrefix.value).toBe('对比文件')
      expect(tauriCallQuiet).not.toHaveBeenCalled()
    },
  )
  it('does not clear a working evidence queue during import, detection, export or preview', () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = [createEvidenceFile('/a.pdf')]
    for (const busy of [
      state.importingEvidence,
      state.importingMergedPdf,
      state.overlaying,
      state.deepDetecting,
      state.truePreviewLoading,
    ]) {
      busy.value = true
      state.clearEvidenceFiles()
      expect(state.overlayFiles.value).toHaveLength(1)
      busy.value = false
    }
  })
  it('preserves files and rules, blocks partial execution, and accepts a manual PDF after failure', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    const original = { ...createEvidenceFile('/a.pdf'), pages: 3, removeExistingHeader: true, customNote: 'keep' }
    state.overlayFiles.value = [original]
    await state.loadEvidenceFiles(['/fail.docx', '/b.pdf'])
    expect(state.overlayFiles.value.map((item) => item.path)).toEqual(['/a.pdf', '/b.pdf'])
    expect(state.overlayFiles.value[0]).toMatchObject({ removeExistingHeader: true, customNote: 'keep' })
    expect(state.failedDocumentImports.value).toHaveLength(1)
    expect(state.canApplyOverlay.value).toBe(false)
    open.mockResolvedValueOnce('/manual/fail.pdf')
    await state.addManualEvidencePdf(state.failedDocumentImports.value[0])
    expect(state.overlayFiles.value.map((item) => item.path)).toEqual(['/a.pdf', '/b.pdf', '/manual/fail.pdf'])
    expect(state.failedDocumentImports.value).toHaveLength(0)
    expect(state.canApplyOverlay.value).toBe(true)
    await state.loadEvidenceFiles(['/manual/fail.pdf'])
    expect(state.overlayFiles.value).toHaveLength(3)
  })
  it('cannot remove, reorder or sort the evidence queue during import or processing', () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = [createEvidenceFile('/b.pdf'), createEvidenceFile('/a.pdf')]
    for (const busy of [state.importingEvidence, state.overlaying]) {
      busy.value = true
      state.removeOverlayFile(0)
      state.moveOverlayFile(0, 1)
      state.reorderOverlayFiles(0, 1)
      state.sortOverlayFiles({ prop: 'name', order: 'ascending' })
      expect(state.overlayFiles.value.map((file) => file.path)).toEqual(['/b.pdf', '/a.pdf'])
      busy.value = false
    }
  })
  it('keeps pending header rows, live preview and export in sync while changing the name prefix and starting number', () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = ['9. 证据文件1-原专利号.pdf', '10. 证据文件2-另一专利号.pdf'].map((name) => ({
      ...createEvidenceFile(`/case/${name}`),
      pages: 3,
    }))
    state.insertHeaderFooterEnabled.value = true
    state.headerInsertEnabled.value = true
    state.globalApplyEnabled.value = true
    state.headerMode.value = 'per_file'
    for (const prefix of ['证据', '对比文件']) {
      state.headerPerFilePrefix.value = prefix
      state.numberingDefaults.value.evidenceStart = 8
      const jobs = buildEvidencePdfRulePayload(state.overlayRows.value, state.currentRules.value).items
      state.overlayRows.value.forEach((file, index) => {
        const row = state.contentRowsForFile(file).find((row) => row.source === 'new' && row.kind === 'header')
        expect(row.text).toBe(`${prefix}${8 + index}`)
        expect(row.text).toBe(jobs[index].header.text)
      })
      expect(state.previewHeaderText.value).toBe(`${prefix}8`)
    }
  })
  it('uses extracted original numbers in the list, preview and payload, with individual edits and a missing-segment guard', () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = ['9. 证据文件1-202210346271.7-CN114843352A.pdf', '10. 对比文件8-专利号.pdf'].map(
      (name) => ({ ...createEvidenceFile(`/case/${name}`), pages: 3 }),
    )
    state.insertHeaderFooterEnabled.value = true
    state.headerInsertEnabled.value = true
    state.globalApplyEnabled.value = true
    state.headerMode.value = 'filename_extract'
    state.selectedHeaderGroup.value.filenameExtraction = {
      separator: '-',
      start: 1,
      end: 1,
      removeOrder: true,
      replaceFrom: '证据文件',
      replaceTo: '对比文件',
    }
    const files = state.overlayRows.value
    let jobs = buildEvidencePdfRulePayload(files, state.currentRules.value).items
    expect(jobs.map((job) => job.header.text)).toEqual(['对比文件1', '对比文件8'])
    expect(state.previewHeaderText.value).toBe('对比文件1')
    const row = state.contentRowsForFile(files[0]).find((row) => row.source === 'new' && row.kind === 'header')
    expect(row.text).toBe(jobs[0].header.text)
    state.finishNewContentRowEdit(files[0], row, '对比文件一')
    jobs = buildEvidencePdfRulePayload(files, state.currentRules.value).items
    expect(jobs[0].header.text).toBe('对比文件一')
    expect(state.previewHeaderText.value).toBe('对比文件一')
    state.selectedHeaderGroup.value.filenameExtraction.start = 3
    state.selectedHeaderGroup.value.filenameExtraction.end = 3
    expect(state.filenameExtractionErrors.value).toHaveLength(1)
    expect(state.canApplyOverlay.value).toBe(false)
    expect(() => buildEvidencePdfRulePayload(files, state.currentRules.value)).toThrow('只有 2 段')
  })
  it('undoes a dialog edit independently of an earlier inline header edit', () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = [{ ...createEvidenceFile('/case/a.pdf'), pages: 2 }]
    state.insertHeaderFooterEnabled.value = true
    state.headerInsertEnabled.value = true
    state.globalApplyEnabled.value = true
    const file = state.overlayRows.value[0]
    const row = state.contentRowsForFile(file).find((item) => item.source === 'new' && item.kind === 'header')
    state.finishNewContentRowEdit(file, row, '行内修改')
    const before = JSON.parse(JSON.stringify(state.selectedHeaderGroup.value))
    const after = { ...before, fileHeaderOverrides: { '/case/a.pdf': '弹窗修改' } }
    state.recordHeaderGroupEdit({ before, after })
    Object.assign(state.selectedHeaderGroup.value, after)
    state.undoEdit()
    expect(state.selectedHeaderGroup.value.fileHeaderOverrides['/case/a.pdf']).toBe('行内修改')
    state.undoEdit()
    expect(state.selectedHeaderGroup.value.fileHeaderOverrides).toBeUndefined()
    state.redoEdit()
    state.redoEdit()
    expect(state.selectedHeaderGroup.value.fileHeaderOverrides['/case/a.pdf']).toBe('弹窗修改')
  })
  it('preserves later settings and other file overrides when undoing an earlier row edit', () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = ['/case/a.pdf', '/case/b.pdf'].map((path) => ({ ...createEvidenceFile(path), pages: 2 }))
    state.insertHeaderFooterEnabled.value = true
    state.headerInsertEnabled.value = true
    state.globalApplyEnabled.value = true
    const file = state.overlayRows.value[0]
    const row = state.contentRowsForFile(file).find((item) => item.source === 'new' && item.kind === 'header')
    state.finishNewContentRowEdit(file, row, '第一项')
    state.selectedHeaderGroup.value.align = 'left'
    state.selectedHeaderGroup.value.fileHeaderOverrides['/case/b.pdf'] = '后改第二项'
    state.undoEdit()
    expect(state.selectedHeaderGroup.value.align).toBe('left')
    expect(state.selectedHeaderGroup.value.fileHeaderOverrides).toEqual({ '/case/b.pdf': '后改第二项' })
    state.redoEdit()
    expect(state.selectedHeaderGroup.value.fileHeaderOverrides).toEqual({
      '/case/a.pdf': '第一项',
      '/case/b.pdf': '后改第二项',
    })
  })
  it('does not overwrite a later value for the same file when undoing an older edit', () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = [{ ...createEvidenceFile('/case/a.pdf'), pages: 2 }]
    state.insertHeaderFooterEnabled.value = true
    state.headerInsertEnabled.value = true
    state.globalApplyEnabled.value = true
    const file = state.overlayRows.value[0]
    const row = state.contentRowsForFile(file).find((item) => item.source === 'new' && item.kind === 'header')
    state.finishNewContentRowEdit(file, row, '较早页眉')
    state.selectedHeaderGroup.value.fileHeaderOverrides[file.path] = '最后页眉'
    state.undoEdit()
    expect(state.selectedHeaderGroup.value.fileHeaderOverrides[file.path]).toBe('最后页眉')
    expect(buildEvidencePdfRulePayload(state.overlayRows.value, state.currentRules.value).items[0].header.text).toBe(
      '最后页眉',
    )
  })
  it('asks once with all individually edited files before applying a global header change and can undo it', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = ['/case/a.pdf', '/case/b.pdf'].map((path) => ({ ...createEvidenceFile(path), pages: 2 }))
    state.insertHeaderFooterEnabled.value = true
    state.headerInsertEnabled.value = true
    state.globalApplyEnabled.value = true
    state.selectedHeaderGroup.value.fileHeaderOverrides = { '/case/a.pdf': '单独一', '/case/b.pdf': '单独二' }
    ElMessageBox.confirm.mockResolvedValueOnce('confirm')
    await state.setHeaderRulePatch({ mode: 'per_file' })
    expect(ElMessageBox.confirm).toHaveBeenCalledTimes(1)
    expect(state.selectedHeaderGroup.value.fileHeaderOverrides).toEqual({})
    expect(
      buildEvidencePdfRulePayload(state.overlayRows.value, state.currentRules.value).items.map(
        (item) => item.header.text,
      ),
    ).toEqual(['证据1', '证据2'])
    state.undoEdit()
    expect(state.selectedHeaderGroup.value.fileHeaderOverrides).toEqual({
      '/case/a.pdf': '单独一',
      '/case/b.pdf': '单独二',
    })
    state.redoEdit()
    expect(state.selectedHeaderGroup.value.fileHeaderOverrides).toEqual({})
  })
  it('keeps other file headers when updating a single file rule', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = ['/case/a.pdf', '/case/b.pdf'].map((path) => ({ ...createEvidenceFile(path), pages: 2 }))
    state.globalApplyEnabled.value = false
    state.overlayFiles.value.forEach((file, index) => {
      file.headerGroups[0].fileHeaderOverrides = { [file.path]: `特设${index}` }
    })
    await state.setHeaderRulePatch({ mode: 'per_file' })
    expect(ElMessageBox.confirm).not.toHaveBeenCalled()
    expect(state.overlayFiles.value[0].headerGroups[0].fileHeaderOverrides).toEqual({})
    expect(state.overlayFiles.value[1].headerGroups[0].fileHeaderOverrides).toEqual({ '/case/b.pdf': '特设1' })
    state.undoEdit()
    expect(state.overlayFiles.value[0].headerGroups[0].fileHeaderOverrides).toEqual({ '/case/a.pdf': '特设0' })
  })
  it('keeps an inline footer or page-number edit on its own file and can apply a later global value', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = ['/case/a.pdf', '/case/b.pdf'].map((path) => ({ ...createEvidenceFile(path), pages: 2 }))
    state.insertHeaderFooterEnabled.value = true
    state.globalApplyEnabled.value = true
    state.footerInsertEnabled.value = true
    state.footerTextContent.value = '全局页脚'
    state.footerEnabled.value = true
    const file = state.overlayRows.value[0]
    let row = state.contentRowsForFile(file).find((item) => item.kind === 'footerText' && item.source === 'new')
    state.finishNewContentRowEdit(file, row, '单独页脚')
    row = state.contentRowsForFile(file).find((item) => item.kind === 'pageNumber' && item.source === 'new')
    state.finishNewContentRowEdit(file, row, '第{page}页')
    let jobs = buildEvidencePdfRulePayload(state.overlayRows.value, state.currentRules.value).items
    expect(jobs.map((job) => job.footer.text)).toEqual(['单独页脚', '全局页脚'])
    expect(jobs.map((job) => job.extraOverlays.find((item) => item.artifactKind === 'PageNumber').text)).toEqual([
      '第{page}页',
      '{page}/{total}',
    ])
    ElMessageBox.confirm.mockResolvedValueOnce('confirm')
    await state.setOtherTextRulePatch('footerText', { text: '新全局页脚' })
    jobs = buildEvidencePdfRulePayload(state.overlayRows.value, state.currentRules.value).items
    expect(jobs.map((job) => job.footer.text)).toEqual(['新全局页脚', '新全局页脚'])
    state.undoEdit()
    expect(buildEvidencePdfRulePayload(state.overlayRows.value, state.currentRules.value).items[0].footer.text).toBe(
      '单独页脚',
    )
    ElMessageBox.confirm.mockResolvedValueOnce('confirm')
    await state.setOtherTextRulePatch('pageNumber', { template: '- {page} -' })
    jobs = buildEvidencePdfRulePayload(state.overlayRows.value, state.currentRules.value).items
    expect(jobs.map((job) => job.extraOverlays.find((item) => item.artifactKind === 'PageNumber').text)).toEqual([
      '- {page} -',
      '- {page} -',
    ])
    state.undoEdit()
    expect(
      buildEvidencePdfRulePayload(state.overlayRows.value, state.currentRules.value).items[0].extraOverlays.find(
        (item) => item.artifactKind === 'PageNumber',
      ).text,
    ).toBe('第{page}页')
  })
  it('confirms and undoes a global evidence-number change affecting individual headers', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = ['/case/a.pdf', '/case/b.pdf'].map((path) => ({ ...createEvidenceFile(path), pages: 2 }))
    state.insertHeaderFooterEnabled.value = true
    state.headerInsertEnabled.value = true
    state.globalApplyEnabled.value = true
    state.selectedHeaderGroup.value.mode = 'per_file'
    state.selectedHeaderGroup.value.fileHeaderOverrides = { '/case/a.pdf': '特设1', '/case/b.pdf': '特设2' }
    ElMessageBox.confirm.mockResolvedValueOnce('confirm')
    await state.setEvidenceStart(21)
    expect(ElMessageBox.confirm).toHaveBeenCalledTimes(1)
    expect(
      buildEvidencePdfRulePayload(state.overlayRows.value, state.currentRules.value).items.map(
        (item) => item.header.text,
      ),
    ).toEqual(['证据21', '证据22'])
    state.undoEdit()
    expect(state.numberingDefaults.value.evidenceStart).toBe(1)
    expect(state.selectedHeaderGroup.value.fileHeaderOverrides).toEqual({
      '/case/a.pdf': '特设1',
      '/case/b.pdf': '特设2',
    })
    state.redoEdit()
    expect(state.numberingDefaults.value.evidenceStart).toBe(21)
  })
  it('leaves every individual override intact if the global change is cancelled', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = [{ ...createEvidenceFile('/case/a.pdf'), pages: 2 }]
    state.globalApplyEnabled.value = true
    state.selectedHeaderGroup.value.fileHeaderOverrides = { '/case/a.pdf': '保留' }
    ElMessageBox.confirm.mockRejectedValueOnce('cancel')
    await state.setHeaderRulePatch({ mode: 'per_file' })
    expect(state.selectedHeaderGroup.value.mode).toBe('filename')
    expect(state.selectedHeaderGroup.value.fileHeaderOverrides).toEqual({ '/case/a.pdf': '保留' })
  })
  it('asks before switching independent files to global settings and makes the switch undoable', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = ['/case/a.pdf', '/case/b.pdf'].map((path) => ({ ...createEvidenceFile(path), pages: 2 }))
    state.insertHeaderFooterEnabled.value = true
    state.headerInsertEnabled.value = true
    state.globalApplyEnabled.value = false
    state.overlayFiles.value[0].headerGroups[0].mode = 'custom'
    state.overlayFiles.value[0].headerGroups[0].text = '单独页眉'
    ElMessageBox.confirm.mockResolvedValueOnce('confirm')
    await state.changeGlobalApply(true)
    expect(ElMessageBox.confirm).toHaveBeenCalledTimes(1)
    expect(state.globalApplyEnabled.value).toBe(true)
    expect(state.overlayFiles.value[0].headerGroups[0].text).toBe('单独页眉')
    state.undoEdit()
    expect(state.globalApplyEnabled.value).toBe(false)
    expect(buildEvidencePdfRulePayload(state.overlayRows.value, state.currentRules.value).items[0].header.text).toBe(
      '单独页眉',
    )
    state.redoEdit()
    expect(state.globalApplyEnabled.value).toBe(true)
  })
  it('leaves independent settings active when global application is cancelled', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = [{ ...createEvidenceFile('/case/a.pdf'), pages: 2 }]
    state.insertHeaderFooterEnabled.value = true
    state.headerInsertEnabled.value = true
    state.globalApplyEnabled.value = false
    state.overlayFiles.value[0].headerGroups[0].mode = 'custom'
    state.overlayFiles.value[0].headerGroups[0].text = '保留独立设置'
    ElMessageBox.confirm.mockRejectedValueOnce('cancel')
    await state.changeGlobalApply(true)
    expect(state.globalApplyEnabled.value).toBe(false)
    expect(state.overlayFiles.value[0].headerGroups[0].text).toBe('保留独立设置')
  })
  it('edits the current rule even if an older list row still references a replaced group', () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = [{ ...createEvidenceFile('/case/a.pdf'), pages: 2 }]
    state.insertHeaderFooterEnabled.value = true
    state.headerInsertEnabled.value = true
    state.globalApplyEnabled.value = true
    const file = state.overlayRows.value[0]
    const row = state.contentRowsForFile(file).find((item) => item.source === 'new' && item.kind === 'header')
    state.headerGroupsModel.value = [{ ...state.selectedHeaderGroup.value, text: '较新规则' }]
    state.finishNewContentRowEdit(file, row, '最后修改')
    expect(state.selectedHeaderGroup.value.fileHeaderOverrides[file.path]).toBe('最后修改')
    expect(buildEvidencePdfRulePayload(state.overlayRows.value, state.currentRules.value).items[0].header.text).toBe(
      '最后修改',
    )
  })
  it('shows the first-page sample from actual ranges and numbering formats', () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = [{ ...createEvidenceFile('/case/a.pdf'), pages: 3 }]
    state.insertHeaderFooterEnabled.value = true
    state.headerInsertEnabled.value = true
    state.globalApplyEnabled.value = true
    state.selectedHeaderGroup.value.pageStart = 2
    expect(state.firstHeaderPreview.value).toBe('')
    state.selectedHeaderGroup.value.pageStart = 1
    expect(state.firstHeaderPreview.value).toBe('a')
    state.footerEnabled.value = true
    state.pageNumberShowTotal.value = false
    state.selectedPageNumberGroup.value.template = '{range}'
    expect(state.firstFooterPreview.value).toBe('1')
  })

  it('commits main-column existing row edits on Enter while discarding on blur (E1-23)', () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    const file = {
      ...createEvidenceFile('/case/a.pdf'),
      pages: 3,
      existingElements: [
        {
          id: 'header|header|旧页眉|1|3|0|0|100|20|0',
          kind: 'header',
          region: 'header',
          detectedText: '旧页眉',
          editedText: '旧页眉',
          source: 'content-text',
          pageStart: 1,
          pageEnd: 3,
          decision: null,
        },
      ],
    }
    state.overlayFiles.value = [file]
    const cr = state.contentRowsForFile(file).find((row) => row.source === 'existing')
    expect(cr).toBeTruthy()
    // Blur without commitExisting discards edit
    state.startContentRowEdit(file, cr)
    state.editingContentRowValue.value = '临时草稿'
    state.finishMainColumnContentEdit(file)
    expect(file.existingElements[0].decision).toBeNull()
    expect(file.existingElements[0].editedText).toBe('旧页眉')
    // Enter with commitExisting: true commits edit
    state.startContentRowEdit(file, cr)
    state.editingContentRowValue.value = '新页眉'
    state.finishMainColumnContentEdit(file, { commitExisting: true })
    expect(file.existingElements[0].decision).toBe('edit')
    expect(file.existingElements[0].editedText).toBe('新页眉')
  })

  it('switches to per_file cleanly when file.header is set and fileHeaderOverrides is undefined (E1-24)', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    const file = { ...createEvidenceFile('/case/split1.pdf'), pages: 2, header: '拆分原名' }
    state.overlayFiles.value = [file]
    state.globalApplyEnabled.value = true
    delete state.selectedHeaderGroup.value.fileHeaderOverrides
    ElMessageBox.confirm.mockResolvedValueOnce('confirm')
    await state.setHeaderRulePatch({ mode: 'per_file' })
    expect(state.selectedHeaderGroup.value.mode).toBe('per_file')
    expect(file.header).toBeUndefined()
  })

  it('clears file.outputPath in merge_only, marks cancelled rows, and surfaces merge warnings (E1-25/E1-27/E1-31/E1-46)', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = [
      { ...createEvidenceFile('/a.pdf'), pages: 2 },
      { ...createEvidenceFile('/b.pdf'), pages: 2 },
    ]
    state.optimizeSizeEnabled.value = false
    state.outputMode.value = 'merge_only'
    state.fileSuffixEnabled.value = false // hidden in merge_only — must NOT trigger suffix conflict dialog
    tauriCallQuiet.mockImplementation(async (cmd) => ({
      ok: true,
      data: cmd === 'get_pdf_page_count' ? 4 : cmd === 'stat_local_file' ? { exists: true } : false,
    }))
    tauriCallSafe.mockImplementation(async (cmd) => {
      if (cmd === 'apply_evidence_pdf_rules') {
        return {
          ok: true,
          data: {
            results: [
              { inputPath: '/a.pdf', outputPath: '/tmp/a.pdf', pages: 2, warnings: [] },
              { inputPath: '/b.pdf', outputPath: '/tmp/b.pdf', pages: 2, warnings: [] },
            ],
            failed: [],
            merge: {
              status: 'done',
              outputPath: '/merged.pdf',
              outputMode: 'merge_only',
              removedIntermediates: 2,
              warnings: ['已压平电子签章外观'],
            },
          },
        }
      }
      if (cmd === 'export_merged_evidence_catalog') return { ok: true, data: '/merged_证据目录.docx' }
      return { ok: true, data: false }
    })
    await state.applyHeaderFooter()
    expect(ElMessageBox.confirm).not.toHaveBeenCalled()
    expect(state.overlayFiles.value[0].outputPath).toBe('')
    expect(state.overlayFiles.value[1].outputPath).toBe('')
    expect(ElNotification).toHaveBeenCalledWith(
      expect.objectContaining({ message: expect.stringContaining('已压平电子签章外观') }),
    )

    // Now test cancellation leaves unprocessed row as '已取消' instead of stuck on '处理中…'
    tauriCallSafe.mockResolvedValueOnce({
      ok: true,
      data: {
        cancelled: true,
        results: [{ inputPath: '/a.pdf', outputPath: '/out/a.pdf', pages: 2, warnings: [] }],
        failed: [],
        merge: null,
      },
    })
    state.outputMode.value = 'files_only'
    state.normalizeA4.value = true
    state.fileSuffixEnabled.value = true
    await state.applyHeaderFooter()
    expect(state.overlayFiles.value[0].statusText).toBe('完成')
    expect(state.overlayFiles.value[1].statusText).toBe('已取消')
  })

  it('resolves suffix conflicts with non-colliding numbered copies across same-batch duplicates (E1-26)', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.fileSuffixEnabled.value = false
    tauriCallQuiet.mockImplementation(async (cmd, args) => {
      if (cmd === 'stat_local_file') return { ok: true, data: { exists: args.path === '/out/doc.pdf' } }
      return { ok: true, data: false }
    })
    ElMessageBox.confirm.mockResolvedValueOnce('confirm')
    const payload = {
      merge: { outputMode: 'files_only' },
      items: [
        { inputPath: '/dir1/doc.pdf', outputPath: '/out/doc.pdf' },
        { inputPath: '/dir2/doc.pdf', outputPath: '/out/doc.pdf' },
      ],
      session: {
        items: [
          { sourcePath: '/dir1/doc.pdf', outputPath: '/out/doc.pdf' },
          { sourcePath: '/dir2/doc.pdf', outputPath: '/out/doc.pdf' },
        ],
      },
    }
    const resolved = await state.resolveSuffixConflicts(payload)
    expect(resolved.items.map((i) => i.outputPath)).toEqual(['/out/doc_1.pdf', '/out/doc_2.pdf'])
  })

  it('swaps queue path to non-destructive copy when clearing existing bookmarks (E1-07)', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = [{ ...createEvidenceFile('/case/signed.pdf'), pages: 2 }]
    state.existingBookmarkCount.value = 1
    ElMessageBox.confirm.mockResolvedValueOnce('confirm')
    tauriCallSafe.mockImplementation(async (cmd) => {
      if (cmd === 'has_pdf_bookmarks') return { ok: true, data: true }
      if (cmd === 'remove_pdf_bookmarks') return { ok: true, data: '/case/signed_无书签.pdf' }
      return { ok: true, data: false }
    })
    await state.clearExistingBookmarks()
    expect(state.overlayFiles.value[0].sourcePath).toBe('/case/signed.pdf')
    expect(state.overlayFiles.value[0].path).toBe('/case/signed_无书签.pdf')
    expect(state.overlayFiles.value[0].name).toBe('signed_无书签.pdf')
    expect(state.existingBookmarkCount.value).toBe(0)
  })

  it('blocks edits/imports across all 9 busy flags and supports global undo after file removal (E1-27/E1-44)', async () => {
    const expose = vi.fn()
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose })
    const exposed = expose.mock.calls[0][0]
    state.overlayFiles.value = [
      { ...createEvidenceFile('/a.pdf'), pages: 2 },
      { ...createEvidenceFile('/b.pdf'), pages: 2 },
    ]
    state.globalApplyEnabled.value = true
    state.insertHeaderFooterEnabled.value = true
    state.headerInsertEnabled.value = true

    for (const busy of [
      state.detectingAllHeaderFooter,
      state.exportingCatalog,
      state.clearingBookmarks,
      state.quickCleanupRunning,
    ]) {
      busy.value = true
      expect(exposed.isBusy()).toBe(true)
      expect(state.undoEdit()).toBe(false)
      busy.value = false
    }

    // Record a global header edit while /a.pdf is selected, remove /a.pdf, then undo!
    const before = JSON.parse(JSON.stringify(state.selectedHeaderGroup.value))
    const after = { ...before, mode: 'custom', text: '新全局页眉' }
    state.recordHeaderGroupEdit({ before, after })
    Object.assign(state.selectedHeaderGroup.value, after)
    state.removeOverlayFile(0)
    expect(state.overlayFiles.value.map((f) => f.path)).toEqual(['/b.pdf'])
    expect(state.undoEdit()).toBe(true)
    expect(state.selectedHeaderGroup.value.mode).toBe('filename')
  })

  it('reports immediate delete warnings as 完成，需注意 instead of false success (E1-22)', async () => {
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = [
      {
        ...createEvidenceFile('/a.pdf'),
        pages: 2,
        existingElements: [
          {
            id: 'h1',
            kind: 'header',
            detectedText: '旧页眉',
            decision: 'delete',
            pageStart: 1,
            pageEnd: 2,
            source: 'content-text',
          },
        ],
      },
    ]
    state.optimizeSizeEnabled.value = false
    ElMessageBox.confirm.mockResolvedValueOnce('confirm')
    tauriCallSafe.mockResolvedValueOnce({
      ok: true,
      data: {
        results: [{ inputPath: '/a.pdf', outputPath: '/_cleaned/a.pdf', warnings: ['未找到可安全删除的匹配内容'] }],
        failed: [],
      },
    })
    await state.executeImmediateDelete()
    expect(state.overlayFiles.value[0].statusText).toBe('完成，需注意')
    expect(state.overlayFiles.value[0].statusType).toBe('warning')
    expect(ElMessage.warning).toHaveBeenCalled()
  })

  it('aligns files_only bookmark rules, overlap risk, and Roman filePageRangeText (E1-45/E1-54)', async () => {
    const { nextTick } = await import('vue')
    const state = EvidencePdfWorkbench.setup({ workflow: 'merge' }, { expose: vi.fn() })
    state.overlayFiles.value = [{ ...createEvidenceFile('/a.pdf'), pages: 3 }]
    state.optimizeSizeEnabled.value = false
    state.insertHeaderFooterEnabled.value = false
    state.bookmarkEnabled.value = true
    state.bookmarkRemoveExisting.value = true
    state.outputMode.value = 'files_only'
    await nextTick()
    expect(state.bookmarkEnabled.value).toBe(false)
    expect(state.bookmarkRemoveExisting.value).toBe(false)
    expect(state.hasApplicableProcessingRule.value).toBe(false)

    // Roman page number formatting in filePageRangeText
    state.outputMode.value = 'files_and_merge'
    state.insertHeaderFooterEnabled.value = true
    state.footerEnabled.value = true
    state.globalApplyEnabled.value = true
    state.selectedPageNumberGroup.value.style = 'roman-upper'
    expect(state.filePageRangeText(state.overlayRows.value[0])).toBe('I–III（1–3）')
  })
})
