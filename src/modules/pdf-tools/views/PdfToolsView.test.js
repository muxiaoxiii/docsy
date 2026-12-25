import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick, reactive } from 'vue'

vi.mock('vue', async (importOriginal) => ({
  ...(await importOriginal()),
  onMounted: vi.fn(),
  onBeforeUnmount: vi.fn(),
  onActivated: vi.fn(),
  onDeactivated: vi.fn(),
  useSSRContext: () => ({ modules: new Set() }),
}))
vi.mock('../../../core/composables/useWindowFileDrop.js', () => ({ useWindowFileDrop: vi.fn() }))
vi.mock('../../../core/composables/useWorkspacePreferences.js', () => ({
  useWorkspacePreferences: vi.fn(() => ({ start: vi.fn(), stop: vi.fn() })),
}))
vi.mock('../../../core/tauriBridge.js', () => ({
  tauriCallSafe: vi.fn(),
  tauriCallQuiet: vi.fn(),
  getPdfPageCount: vi.fn(),
  openPath: vi.fn(),
  userFacingError: (error) => String(error),
}))
vi.mock('element-plus', () => ({
  ElMessage: { error: vi.fn(), warning: vi.fn(), success: vi.fn(), info: vi.fn() },
  ElNotification: vi.fn(),
}))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn(), save: vi.fn() }))

import { open } from '@tauri-apps/plugin-dialog'
import { ElNotification } from 'element-plus'
import { useWorkspacePreferences } from '../../../core/composables/useWorkspacePreferences.js'
import { getPdfPageCount, tauriCallQuiet, tauriCallSafe } from '../../../core/tauriBridge.js'
import PdfToolsView from './PdfToolsView.vue'
import PdfUnlockWorkspace from '../components/PdfUnlockWorkspace.vue'
import PdfMergeWorkspace from '../components/PdfMergeWorkspace.vue'
import PdfExtractWorkspace from '../components/PdfExtractWorkspace.vue'
import PdfCompressWorkspace from '../components/PdfCompressWorkspace.vue'
import PdfSplitWorkspace from '../components/PdfSplitWorkspace.vue'
import PdfAntiCopyWorkspace from '../components/PdfAntiCopyWorkspace.vue'
import PdfLongSliceWorkspace from '../components/PdfLongSliceWorkspace.vue'
import LongSliceBatchHeaderDialog from '../components/LongSliceBatchHeaderDialog.vue'

function setupComponent(Component, props = {}) {
  const exposed = {}
  Component.setup(props, { expose: (api) => Object.assign(exposed, api), emit: vi.fn() })
  return exposed
}

describe('PdfToolsView 壳组件：路由偏好与忙态拖放保护', () => {
  beforeEach(() => vi.clearAllMocks())

  it('恢复工作区偏好时优先保留显式路由标签页，不被旧偏好覆盖', () => {
    const shell = setupComponent(PdfToolsView)
    expect(useWorkspacePreferences).toHaveBeenCalledWith(
      'pdf-tools.workspace',
      expect.any(Object),
      expect.objectContaining({ migrate: shell.migratePdfToolsPreference }),
    )
    expect(shell.migratePdfToolsPreference({ activeTab: 'unlock' }, 'split').activeTab).toBe('split')
    expect(shell.migratePdfToolsPreference({ activeTab: 'compress' }, undefined).activeTab).toBe('compress')
    expect(shell.migratePdfToolsPreference({ activeTab: 'nonexistent' }, undefined).activeTab).toBe('unlock')
  })

  it('拖入文件在 merge 标签页下转发给 mergeWorkspace；当前标签页忙态时拦截拖放（E2-50）', async () => {
    const shell = setupComponent(PdfToolsView)
    const mergeWs = setupComponent(PdfMergeWorkspace, { duplexSeparate: false })
    shell.mergeWorkspace.value = mergeWs
    shell.activeTab.value = 'merge'

    await shell.handleDroppedPdfPaths(['/test/a.docx', '/test/b.doc', '/test/c.txt', '/test/d.pdf'])
    expect(mergeWs.mergeFiles.value.map((f) => f.path)).toEqual(['/test/a.docx', '/test/b.doc', '/test/d.pdf'])

    // 忙态期间必须拒绝新拖放
    mergeWs.merging.value = true
    await shell.handleDroppedPdfPaths(['/test/e.pdf'])
    expect(mergeWs.mergeFiles.value.map((f) => f.path)).toEqual(['/test/a.docx', '/test/b.doc', '/test/d.pdf'])
  })
})

describe('PdfSplitWorkspace & PdfExtractWorkspace：接收文件与状态隔离', () => {
  beforeEach(() => vi.clearAllMocks())

  it('clearing the split list invalidates a pending file read and resets its results', async () => {
    const split = setupComponent(PdfSplitWorkspace, { active: true })
    let finish
    getPdfPageCount.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = resolve
        }),
    )
    const pending = split.loadSplitFile('/slow.pdf')
    split.splitRanges.value = [{ name: 'old', pageStart: 1, pageEnd: 5 }]
    split.splitResultPaths.value = ['/old-output.pdf']
    split.clearSplitFile()
    finish({ ok: true, data: 10 })
    await pending
    expect(split.splitFile.value).toBe('')
    expect(split.splitRanges.value).toEqual([])
    expect(split.splitResultPaths.value).toEqual([])
  })

  it('读取失败时保留当前拆分页段和提取设置', async () => {
    const split = setupComponent(PdfSplitWorkspace, { active: true })
    const extract = setupComponent(PdfExtractWorkspace, { active: true })
    getPdfPageCount.mockResolvedValue({ ok: true, data: 12 })
    await split.loadSplitFile('/old.pdf')
    split.splitRanges.value = [{ name: '已编辑', pageStart: 2, pageEnd: 9 }]
    await extract.loadExtractFile('/old.pdf')
    extract.extractPageText.value = '2-5'
    getPdfPageCount.mockResolvedValue({ ok: false, error: '文件不存在' })
    expect(await split.loadSplitFile('/missing.pdf')).toBe(false)
    expect(await extract.loadExtractFile('/missing.pdf')).toBe(false)
    expect(split.splitFile.value).toBe('/old.pdf')
    expect(split.splitRanges.value).toEqual([{ name: '已编辑', pageStart: 2, pageEnd: 9 }])
    expect(extract.extractFile.value).toBe('/old.pdf')
    expect(extract.extractPageText.value).toBe('2-5')
  })

  it('慢请求不能覆盖后来选择的文件，清空会作废未完成读取', async () => {
    const extract = setupComponent(PdfExtractWorkspace, { active: true })
    let finish
    getPdfPageCount
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            finish = resolve
          }),
      )
      .mockResolvedValueOnce({ ok: true, data: 8 })
    const first = extract.loadExtractFile('/slow.pdf')
    await extract.loadExtractFile('/new.pdf')
    finish({ ok: true, data: 10 })
    await first
    expect(extract.extractFile.value).toBe('/new.pdf')
    expect(extract.extractTotalPages.value).toBe(8)

    let finishSecond
    getPdfPageCount.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finishSecond = resolve
        }),
    )
    const pending = extract.loadExtractFile('/slow2.pdf')
    extract.extractPageText.value = '1-3'
    extract.extractResultPath.value = '/old_extract.pdf'
    extract.clearExtractFile()
    finishSecond({ ok: true, data: 12 })
    expect(await pending).toBe(false)
    expect(extract.extractFile.value).toBe('')
    expect(extract.extractTotalPages.value).toBe(0)
    expect(extract.extractPageText.value).toBe('')
    expect(extract.extractResultPath.value).toBe('')
  })

  it('页面提取支持可视翻页勾选、快捷奇偶页，并展示后端警告（E2-10）', async () => {
    const extract = setupComponent(PdfExtractWorkspace, { active: true })
    getPdfPageCount.mockResolvedValueOnce({ ok: true, data: 6 })
    await extract.loadExtractFile('/docs/six.pdf')
    expect(extract.extractPreviewPage.value).toBe(1)

    extract.toggleExtractPreviewPage()
    extract.extractPreviewPage.value = 3
    extract.toggleExtractPreviewPage()
    extract.extractPreviewPage.value = 4
    extract.toggleExtractPreviewPage()
    expect(extract.extractPageText.value).toBe('1,3-4')
    expect(extract.extractSelectedPages.value).toEqual([1, 3, 4])

    extract.toggleExtractPreviewPage()
    expect(extract.extractPageText.value).toBe('1,3')

    extract.applyExtractQuickPages('odd')
    expect(extract.extractSelectedPages.value).toEqual([1, 3, 5])
    extract.applyExtractQuickPages('even')
    expect(extract.extractSelectedPages.value).toEqual([2, 4, 6])
    extract.applyExtractQuickPages('clear')
    expect(extract.extractPageText.value).toBe('')

    extract.extractPageText.value = '10-12'
    expect(extract.extractSelectedPages.value).toEqual([])

    extract.extractPageText.value = '1-2'
    tauriCallSafe.mockResolvedValueOnce({
      ok: true,
      data: {
        output_path: '/docs/six_p1-2.pdf',
        warnings: [{ type: 'SignatureValidityInvalidated', detail: { path: '/docs/six.pdf' } }],
      },
    })
    await extract.doExtractPages()
    expect(extract.extractResultPath.value).toBe('/docs/six_p1-2.pdf')
    expect(extract.extractNoticeMessage.value).toContain('电子签章')
  })

  it('拆分非致命运行警告不锁死再次执行，失败项展示明细，忙态快捷键被拦截（E2-13 / E2-48）', async () => {
    const split = setupComponent(PdfSplitWorkspace, { active: true })
    getPdfPageCount.mockResolvedValueOnce({ ok: true, data: 10 })
    await split.loadSplitFile('/docs/ten.pdf')
    split.openSplitBatchDialog()
    expect(split.splitBatchDialogVisible.value).toBe(true)
    split.applyBatchSplitToRanges({
      items: [
        { name: '上卷', pageStart: 1, pageEnd: 4 },
        { name: '下卷', pageStart: 5, pageEnd: 10 },
      ],
    })
    expect(split.splitBatchDialogVisible.value).toBe(false)
    expect(split.splitRanges.value).toEqual([
      { name: '上卷', pageStart: 1, pageEnd: 4 },
      { name: '下卷', pageStart: 5, pageEnd: 10 },
    ])

    tauriCallSafe.mockResolvedValueOnce({
      ok: true,
      data: {
        totalPages: 10,
        outputs: [{ outputPath: '/docs/上卷.pdf', removedBlankPages: 0 }],
        warnings: ['第 2 页包含批注已保留'],
        failed: [{ name: '下卷', message: '目标路径无权限' }],
      },
    })
    await split.doSplitMerged()
    // splitRunWarnings 与 failed 展示但不阻止重新拆分（E2-13）
    expect(split.splitRunWarnings.value).toEqual(['第 2 页包含批注已保留'])
    expect(split.splitFailedItems.value).toEqual([{ name: '下卷', message: '目标路径无权限' }])
    expect(split.splitValidationWarnings.value).toEqual([])

    // 拆分忙态时快捷键 [ 不得修改 splitRanges（E2-48）
    split.splittingMerged.value = true
    split.splitPreviewPage.value = 3
    split.handleSplitShortcut({ key: '[', preventDefault: vi.fn() })
    expect(split.splitRanges.value).toHaveLength(2)
    split.splittingMerged.value = false

    // 拖拽重排后移除页段不会错并入不相邻页段（E2-48）
    split.splitRanges.value = [
      { name: 'C', pageStart: 8, pageEnd: 10 },
      { name: 'A', pageStart: 1, pageEnd: 3 },
      { name: 'B', pageStart: 4, pageEnd: 7 },
    ]
    split.removeSplitRange(1) // 移除 A (1..3)，应并入相邻的 B (4..7) 变为 1..7，而不是 C (8..10)
    expect(split.splitRanges.value).toEqual([
      { name: 'C', pageStart: 8, pageEnd: 10 },
      { name: 'B', pageStart: 1, pageEnd: 7 },
    ])
  })
})

describe('PdfAntiCopyWorkspace：防复制检测、0-CMap 状态与停止取消', () => {
  beforeEach(() => vi.clearAllMocks())

  it('按后端字体字段显示检测结果，检测中的文件不能执行', async () => {
    const antiCopy = setupComponent(PdfAntiCopyWorkspace, { antiCopyMethod: 'cmap_scramble' })
    antiCopy.antiCopyFiles.value = [{ path: '/a.pdf', name: 'a.pdf', hasAntiCopy: null }]
    expect(antiCopy.antiCopyReadyCount.value).toBe(0)
    tauriCallSafe.mockResolvedValue({
      ok: true,
      data: { has_protection: true, has_backup: true, total_fonts: 4, protected_fonts: 2 },
    })
    await antiCopy.inspectAntiCopyFiles(['/a.pdf'])
    expect(antiCopy.antiCopyProtectedCount.value).toBe(1)
    expect(antiCopy.antiCopyFiles.value[0].statusText).toContain('2/4 个字体')
  })

  it('移除操作使用刚生成的副本；0-CMap 扫描件不进入重复处理循环（E2-49）', async () => {
    const antiCopy = setupComponent(PdfAntiCopyWorkspace, { antiCopyMethod: 'cmap_scramble' })
    antiCopy.antiCopyFiles.value = [
      { path: '/a.pdf', name: 'a.pdf', hasAntiCopy: false, noModifiableText: false },
      { path: '/scan.pdf', name: 'scan.pdf', hasAntiCopy: false, noModifiableText: false },
    ]
    tauriCallSafe
      .mockResolvedValueOnce({
        ok: true,
        data: { output_path: '/a_anti_copy-2.pdf', detection: { has_protection: true, has_backup: true } },
      })
      .mockResolvedValueOnce({
        ok: true,
        data: { output_path: '/scan_anti_copy.pdf', detection: { has_protection: false, has_backup: false } },
      })
    await antiCopy.batchAntiCopyApply()
    expect(antiCopy.antiCopyFiles.value[0].statusType).toBe('success')
    expect(antiCopy.antiCopyFiles.value[1].noModifiableText).toBe(true)
    expect(antiCopy.antiCopyReadyCount.value).toBe(0)

    tauriCallSafe.mockResolvedValueOnce({
      ok: true,
      data: { output_path: '/a_restored.pdf', detection: { has_protection: false, has_backup: false } },
    })
    await antiCopy.batchAntiCopyRemove()
    expect(tauriCallSafe).toHaveBeenLastCalledWith('remove_anti_copy', {
      input: '/a_anti_copy-2.pdf',
      output: '/a_restored.pdf',
    })
    expect(antiCopy.antiCopyFiles.value[0].path).toBe('/a.pdf')
    expect(antiCopy.antiCopyFiles.value[0].outputPath).toBe('/a_restored.pdf')
    expect(antiCopy.antiCopyProtectedCount.value).toBe(0)
  })

  it('不能恢复没有原始映射备份的外部防复制文件，点击停止会调用 cancel_all_operations（E2-16）', async () => {
    const antiCopy = setupComponent(PdfAntiCopyWorkspace, { antiCopyMethod: 'cmap_scramble' })
    antiCopy.antiCopyFiles.value = [{ path: '/external.pdf', hasAntiCopy: true, hasBackup: false }]
    await antiCopy.batchAntiCopyRemove()
    expect(tauriCallSafe).not.toHaveBeenCalled()

    antiCopy.stopAntiCopy()
    expect(tauriCallQuiet).toHaveBeenCalledWith('cancel_all_operations')
  })
})

describe('PdfUnlockWorkspace & PdfCompressWorkspace：统一队列与停止取消', () => {
  beforeEach(() => vi.clearAllMocks())

  it('添加加密 PDF 仅检测，确认执行后才解锁，点击停止调用 cancel_all_operations（E2-16）', async () => {
    const unlock = setupComponent(PdfUnlockWorkspace)
    tauriCallSafe.mockResolvedValue({ ok: true, data: { encrypted: true } })
    unlock.addUnlockFiles(['/a.pdf'])
    for (let i = 0; i < 12; i++) await Promise.resolve()
    expect(tauriCallSafe.mock.calls.map(([cmd]) => cmd)).toEqual(['inspect_pdf'])
    expect(unlock.unlockReadyCount.value).toBe(1)
    tauriCallSafe.mockResolvedValue({ ok: true, data: { output_path: '/a_unlocked.pdf', skipped: false } })
    await unlock.batchUnlock()
    expect(unlock.unlockFiles.value[0].outputPath).toBe('/a_unlocked.pdf')
    expect(tauriCallSafe).toHaveBeenLastCalledWith('unlock_pdf', { input: '/a.pdf' })

    unlock.stopUnlock()
    expect(tauriCallQuiet).toHaveBeenCalledWith('cancel_all_operations')
  })

  it('压缩仅在点击执行时运行，改设置重置已完成项并清空 outputPath，且禁止重复入队（E2-46）', async () => {
    const props = reactive({ compressImageReencode: false, compressLevel: 1 })
    const compress = setupComponent(PdfCompressWorkspace, props)
    compress.loadCompressFiles(['/a.pdf'])
    expect(tauriCallSafe).not.toHaveBeenCalled()
    props.compressImageReencode = true
    props.compressLevel = 2
    await nextTick()
    tauriCallSafe.mockResolvedValue({
      ok: true,
      data: { output_path: '/a_small.pdf', input_size: 100, output_size: 70 },
    })
    await compress.runCompressQueue()
    expect(tauriCallSafe).toHaveBeenCalledWith('compress_pdf', { input: '/a.pdf', outputDir: null, level: 2 })
    expect(compress.compressFiles.value[0].outputPath).toBe('/a_small.pdf')

    // 已完成路径不可重复入队（E2-46）
    compress.loadCompressFiles(['/a.pdf'])
    expect(compress.compressFiles.value).toHaveLength(1)

    // 改设置重置为 pending 且清空旧 outputPath，不自动重跑（E2-46）
    props.compressLevel = 3
    await nextTick()
    expect(tauriCallSafe).toHaveBeenCalledTimes(1)
    expect(compress.compressFiles.value[0].status).toBe('pending')
    expect(compress.compressFiles.value[0].outputPath).toBeNull()
    await compress.runCompressQueue()
    expect(tauriCallSafe).toHaveBeenLastCalledWith('compress_pdf', { input: '/a.pdf', outputDir: null, level: 3 })
  })

  it('处理中禁止清空、移除或追加；失败后仍可手动重试；停止触发 cancel_all_operations（E2-16）', async () => {
    const props = reactive({ compressImageReencode: false, compressLevel: 1 })
    const compress = setupComponent(PdfCompressWorkspace, props)
    compress.loadCompressFiles(['/a.pdf', '/b.pdf'])
    let resolve
    tauriCallSafe
      .mockImplementationOnce(
        () =>
          new Promise((r) => {
            resolve = r
          }),
      )
      .mockResolvedValue({ ok: true, data: { output_path: '/b_small.pdf' } })
    const running = compress.runCompressQueue()
    compress.clearCompressFiles()
    compress.removeCompressFile(1)
    compress.loadCompressFiles(['/c.pdf'])
    expect(compress.compressFiles.value.map((f) => f.path)).toEqual(['/a.pdf', '/b.pdf'])
    resolve({ ok: false, error: '读取失败' })
    await running
    expect(compress.compressFiles.value[0].status).toBe('failed')
    tauriCallSafe.mockResolvedValue({ ok: true, data: { output_path: '/a_small.pdf' } })
    await compress.runCompressQueue()
    expect(compress.compressFiles.value.map((f) => f.status)).toEqual(['done', 'done'])
    expect(tauriCallSafe.mock.calls.filter(([cmd]) => cmd === 'compress_pdf')).toHaveLength(3)

    compress.stopCompress()
    expect(tauriCallQuiet).toHaveBeenCalledWith('cancel_all_operations')
  })
})

describe('PdfMergeWorkspace：合并、Word/图片转换与 E2-15/E2-49 回归', () => {
  beforeEach(() => vi.clearAllMocks())

  it('支持添加并识别 docx、doc 和 pdf 文件', async () => {
    const merge = setupComponent(PdfMergeWorkspace, { duplexSeparate: false })
    await merge.addMergeFiles(['/docs/a.docx', '/docs/b.doc', '/docs/c.pdf'])
    expect(merge.mergeFiles.value).toHaveLength(3)
    expect(merge.mergeFiles.value.map((f) => f.path)).toEqual(['/docs/a.docx', '/docs/b.doc', '/docs/c.pdf'])
    expect(merge.isWordPath('/docs/a.docx')).toBe(true)
    expect(merge.isWordPath('/docs/b.doc')).toBe(true)
    expect(merge.isWordPath('/docs/c.pdf')).toBe(false)
  })

  it('单项 Word 文件可直接转 PDF；多文件队列中单项转换不会覆盖全局 mergeOutputPath（E2-15）', async () => {
    const merge = setupComponent(PdfMergeWorkspace, { duplexSeparate: false })
    await merge.addMergeFiles(['/folder/contract.docx'])
    tauriCallSafe.mockResolvedValueOnce({ ok: true, data: { output_path: '/folder/contract.pdf' } })
    await merge.doMerge()
    expect(tauriCallSafe).toHaveBeenCalledWith('convert_word_to_pdf', { input: '/folder/contract.docx' })
    expect(merge.mergeOutputPath.value).toBe('/folder/contract.pdf')

    // 添加第二个文件后单独转换第二个文件，绝不能把单项结果误设为全局合并产物（E2-15）
    await merge.addMergeFiles(['/folder/note.doc'])
    tauriCallSafe.mockResolvedValueOnce({ ok: true, data: { output_path: '/folder/note.pdf' } })
    await merge.convertSingleMergeFile(merge.mergeFiles.value[1])
    expect(merge.mergeFiles.value[1].outputPath).toBe('/folder/note.pdf')
    expect(merge.mergeOutputPath.value).toBe('')
  })

  it('多项 Word 转为 PDF 后按原顺序合并', async () => {
    const merge = setupComponent(PdfMergeWorkspace, { duplexSeparate: false })
    await merge.addMergeFiles(['/docs/cover.docx', '/docs/page.pdf', '/docs/appendix.doc'])
    open.mockResolvedValueOnce('/out')
    await merge.selectMergeOutputDir()
    tauriCallSafe.mockImplementation(async (command, args) => ({
      ok: true,
      data: { output_path: command === 'merge_pdfs' ? '/out/merged.pdf' : args.input.replace(/\.(docx|doc)$/, '.pdf') },
    }))
    await merge.doMerge()
    expect(tauriCallSafe).toHaveBeenCalledWith('merge_pdfs', {
      inputs: ['/docs/cover.pdf', '/docs/page.pdf', '/docs/appendix.pdf'],
      output: '/out/合并文件.pdf',
      duplexSeparate: false,
    })
    expect(merge.mergeOutputPath.value).toBe('/out/merged.pdf')
  })

  it('转换失败后保留列表，手动 PDF 替换原项后继续合并且不重复转换 Word', async () => {
    const merge = setupComponent(PdfMergeWorkspace, { duplexSeparate: false })
    await merge.addMergeFiles(['/docs/fail.docx', '/docs/page.pdf'])
    open.mockResolvedValueOnce('/out')
    await merge.selectMergeOutputDir()
    tauriCallSafe.mockResolvedValue({ ok: false, error: 'Word / WPS 转换失败' })
    await merge.doMerge()
    expect(merge.mergeFiles.value.map((item) => item.path)).toEqual(['/docs/fail.docx', '/docs/page.pdf'])
    expect(merge.mergeFiles.value[0].conversionError).toContain('另存为 PDF')
    expect(tauriCallSafe.mock.calls.some(([command]) => command === 'merge_pdfs')).toBe(false)
    open.mockResolvedValueOnce('/manual/fail.pdf')
    await merge.selectManualMergePdf(merge.mergeFiles.value[0])
    tauriCallSafe.mockResolvedValue({ ok: true, data: '/out/merged.pdf' })
    await merge.doMerge()
    expect(tauriCallSafe).toHaveBeenLastCalledWith('merge_pdfs', {
      inputs: ['/manual/fail.pdf', '/docs/page.pdf'],
      output: '/out/合并文件.pdf',
      duplexSeparate: false,
    })
    expect(tauriCallSafe.mock.calls.filter(([command]) => command === 'convert_word_to_pdf')).toHaveLength(1)
    expect(merge.mergeOutputDir.value).toBe('/out')
    expect(open).toHaveBeenCalledTimes(2)
  })

  it('图片先进入预览，确认后的 PDF 保持混排位置，且再次拖入同一原图自动去重（E2-49）', async () => {
    const merge = setupComponent(PdfMergeWorkspace, { duplexSeparate: false })
    const review = vi.fn().mockResolvedValueOnce('/docs/images_A4.pdf').mockResolvedValueOnce(null)
    merge.imageImportDialog.value = { open: review }
    await merge.addMergeFiles(['/docs/before.pdf', '/docs/a.png', '/docs/b.jpg', '/docs/after.docx'])
    expect(review).toHaveBeenCalledWith(['/docs/a.png', '/docs/b.jpg'])
    expect(merge.mergeFiles.value.map((item) => item.path)).toEqual([
      '/docs/before.pdf',
      '/docs/images_A4.pdf',
      '/docs/after.docx',
    ])
    // 再次添加已在 sourcePaths 中的 /docs/a.png 不得重复弹窗或重复入队
    await merge.addMergeFiles(['/docs/a.png'])
    expect(review).toHaveBeenCalledTimes(1)
    await merge.addMergeFiles(['/docs/c.png'])
    expect(merge.mergeFiles.value).toHaveLength(3)
  })

  it('uses the common input folder and custom filename, preserves manual directory and rejects invalid names', async () => {
    const merge = setupComponent(PdfMergeWorkspace, { duplexSeparate: false })
    await merge.addMergeFiles(['/case/a.pdf', '/case/b.pdf'])
    expect(merge.mergeOutputDir.value).toBe('/case')
    merge.mergeFileName.value = '提交材料'
    tauriCallSafe.mockResolvedValue({ ok: true, data: '/case/提交材料-2.pdf' })
    await merge.doMerge()
    expect(open).not.toHaveBeenCalled()
    expect(merge.mergeOutputPath.value).toBe('/case/提交材料-2.pdf')

    await merge.addMergeFiles(['/other/c.pdf'])
    expect(merge.mergeOutputDir.value).toBe('')
    merge.removeMergeFile(2)
    expect(merge.mergeOutputDir.value).toBe('/case')
    open.mockResolvedValueOnce('/chosen')
    await merge.selectMergeOutputDir()
    await merge.addMergeFiles(['/other/c.pdf'])
    merge.removeMergeFile(2)
    expect(merge.mergeOutputDir.value).toBe('/chosen')
    merge.clearMergeFiles()
    await merge.addMergeFiles(['/one/a.pdf', '/two/b.pdf'])
    merge.mergeFileName.value = '../a.pdf'
    tauriCallSafe.mockClear()
    await merge.doMerge()
    expect(tauriCallSafe).not.toHaveBeenCalled()
  })
})

describe('PdfLongSliceWorkspace：长图切片、页眉页脚同步与部分失败处理', () => {
  beforeEach(() => vi.clearAllMocks())

  it('添加长图文件后生成预览并更新尺寸与预计页数，预览失败清除旧图', async () => {
    const ls = setupComponent(PdfLongSliceWorkspace)
    tauriCallSafe.mockResolvedValue({
      ok: true,
      data: {
        sourceWidth: 1080,
        sourceHeight: 7500,
        totalPages: 4,
        previewPage: 1,
        previewDataUrl: 'data:image/png;base64,mock',
      },
    })
    ls.addLongSliceFiles(['/photos/long_screen.png'])
    expect(ls.longSliceFiles.value.length).toBe(1)
    await ls.refreshPreview()
    expect(ls.longSliceFiles.value[0].dimText).toBe('1080 × 7500')
    expect(ls.longSliceFiles.value[0].statusText).toBe('预计 4 页')

    tauriCallSafe.mockResolvedValueOnce({ ok: false, error: '读取失败' })
    await ls.refreshPreview()
    expect(ls.currentLongSlicePreview.value).toBeNull()
    expect(ls.slicePreviewError.value).toBeTruthy()
    expect(ls.previewLoading.value).toBe(false)
  })

  it('快速切换文件时忽略过期的预览响应；移除前序文件时保持选中索引与页码一致（E2-47）', async () => {
    const ls = setupComponent(PdfLongSliceWorkspace)
    let resolveFirst
    let resolveSecond
    tauriCallSafe
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            resolveFirst = resolve
          }),
      )
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            resolveSecond = resolve
          }),
      )
    ls.addLongSliceFiles(['/first.png', '/second.png'])
    ls.onSelectLongSliceItem(1)

    resolveSecond({
      ok: true,
      data: {
        sourceWidth: 200,
        sourceHeight: 600,
        sourcePageIndex: 2,
        sourcePageCount: 3,
        totalPages: 2,
        previewPage: 1,
        previewDataUrl: 'second-preview',
      },
    })
    await Promise.resolve()
    await Promise.resolve()
    expect(ls.currentLongSlicePreview.value.previewDataUrl).toBe('second-preview')

    resolveFirst({
      ok: true,
      data: {
        sourceWidth: 100,
        sourceHeight: 1000,
        totalPages: 9,
        previewPage: 1,
        previewDataUrl: 'stale-preview',
      },
    })
    await Promise.resolve()
    await Promise.resolve()
    expect(ls.currentLongSlicePreview.value.previewDataUrl).toBe('second-preview')

    // 移除第 0 项时，原选中的第 1 项平滑前移到索引 0 且不清空当前预览
    ls.removeLongSliceFile(0)
    expect(ls.selectedLongSliceIndex.value).toBe(0)
    expect(ls.longSliceFiles.value[0].path).toBe('/second.png')
  })

  it('页脚模板与显示总页数自动同步，且支持批量粘贴、停止取消与部分失败警告（E2-16 / E2-47）', async () => {
    vi.useFakeTimers()
    try {
      const ls = setupComponent(PdfLongSliceWorkspace)
      expect(ls.longSliceFooterPresets.value.length).toBeGreaterThanOrEqual(10)
      ls.longSliceFooterNumberStyle.value = 'Page {page} of {total}'
      ls.longSliceFooterDigitStyle.value = 'roman-upper'
      expect(ls.longSliceFooterPresetOptions.value[0].label).toContain('I/V')
      expect(ls.longSliceFooterPreview.value).toBe('Page I of V')
      expect(ls.longSliceFooterShowTotal.value).toBe(true)

      ls.longSliceFooterShowTotal.value = false
      ls.onLongSliceFooterShowTotalChange()
      expect(ls.longSliceFooterNumberStyle.value).toBe('Page {page}')
      expect(ls.longSliceFooterPreview.value).toBe('Page I')
      ls.longSliceFooterShowTotal.value = true
      ls.onLongSliceFooterShowTotalChange()
      expect(ls.longSliceFooterNumberStyle.value).toBe('Page {page} of {total}')

      ls.longSliceHeaderEnabled.value = true
      ls.longSliceHeaderTitle.value = '全局证据标题'
      tauriCallSafe.mockResolvedValue({ ok: true, data: { sourceWidth: 800, sourceHeight: 1600, totalPages: 2 } })
      ls.addLongSliceFiles(['/case/web-capture.pdf', '/case/screenshot.png'], {
        '/case/web-capture.pdf': {
          title: '最高院典型案例全文',
          url: 'https://example.com/article/42',
          capturedAt: '2026-04-02T10:30:00Z',
        },
      })
      expect(ls.longSliceHeaderScope.value).toBe('file')

      // 批量弹窗粘贴并应用
      ls.openBatchHeaderDialog()
      const dialog = setupComponent(LongSliceBatchHeaderDialog, {
        modelValue: true,
        rows: ls.batchHeaderRows.value,
        footerPresetOptions: ls.longSliceFooterPresetOptions.value,
        globalDefaults: {},
      })
      dialog.applyPasteLines('证据一：网页存证 | 2026-12-08 | https://example.com/1\n证据二：手机长截图')
      ls.applyBatchHeaderDialog()
      expect(ls.getLongSliceArgs('/case/web-capture.pdf')).toMatchObject({
        headerTitle: '证据一：网页存证',
        customDate: '2026-12-08',
        footerText: 'https://example.com/1',
      })

      await vi.advanceTimersByTimeAsync(300)
      tauriCallSafe.mockReset()
      // 模拟第 1 个成功、第 2 个失败（验证部分失败弹 warning 而非绿色成功，且清空失败项旧 outputPath）
      ls.longSliceFiles.value[1].outputPath = '/case/stale.pdf'
      tauriCallSafe
        .mockResolvedValueOnce({ ok: true, data: { outputPath: '/case/out1.pdf', totalPages: 3, usedVectorMode: true } })
        .mockResolvedValueOnce({ ok: false, error: '图片损坏' })
      const runPromise = ls.batchProcessLongSlice()
      await vi.advanceTimersByTimeAsync(1500)
      await runPromise
      expect(ls.longSliceFiles.value[0].vectorBadge).toBe(true)
      expect(ls.longSliceFiles.value[1].outputPath).toBeNull()
      expect(ElNotification).toHaveBeenCalledWith(expect.objectContaining({ type: 'warning' }))

      ls.stopLongSlice()
      expect(tauriCallQuiet).toHaveBeenCalledWith('cancel_all_operations')
    } finally {
      vi.useRealTimers()
    }
  })
})
