import { beforeEach, describe, expect, it, vi } from 'vitest'
vi.mock('vue', async (original) => ({
  ...(await original()),
  onMounted: vi.fn(),
  onDeactivated: vi.fn(),
  onBeforeUnmount: vi.fn(),
  useSSRContext: () => ({ modules: new Set() }),
}))
vi.mock('../../../core/composables/useWindowFileDrop.js', () => ({ useWindowFileDrop: vi.fn() }))
vi.mock('../../../core/composables/useWorkspacePreferences.js', () => ({
  useWorkspacePreferences: () => ({ start: vi.fn(() => Promise.resolve()), stop: vi.fn(), save: vi.fn() }),
}))
vi.mock('../../../core/tauriBridge.js', () => ({
  tauriCallSafe: vi.fn(),
  tauriCallQuiet: vi.fn(),
  openPath: vi.fn(),
  userFacingError: String,
}))
vi.mock('../../../shared/clipboard.js', () => ({
  copyPlainText: vi.fn(() => Promise.resolve()),
  copyRichText: vi.fn(() => Promise.resolve()),
}))
vi.mock('element-plus', () => ({
  ElMessage: { info: vi.fn(), warning: vi.fn(), error: vi.fn(), success: vi.fn() },
  ElMessageBox: {},
  ElNotification: vi.fn(),
}))
import { ElMessage } from 'element-plus'
import { copyRichText } from '../../../shared/clipboard.js'
import { tauriCallQuiet, tauriCallSafe } from '../../../core/tauriBridge.js'
import View from './MarkdownConvertView.vue'

describe('MD 转换队列操作一致性', () => {
  beforeEach(() => vi.clearAllMocks())
  it('默认使用法律文书(仿宋)版式并可切换至新增彩色模板', async () => {
    const state = View.setup({}, { expose: vi.fn() })
    expect(state.docxStyle.value).toBe('legal')
    await state.loadFiles(['/a.md'])
    state.docxStyle.value = 'editorial'
    tauriCallSafe
      .mockResolvedValueOnce({ ok: true, data: { sourceHash: 'h', items: [] } })
      .mockResolvedValueOnce({ ok: true, data: { output_path: '/a.docx' } })
    await state.runQueue()
    expect(tauriCallSafe).toHaveBeenLastCalledWith(
      'convert_markdown',
      expect.objectContaining({
        input: '/a.md',
        inputEncoding: 'auto',
        outputDir: null,
        docEngine: null,
        outputFormat: 'docx',
        docxStyle: 'editorial',
        operationId: expect.stringMatching(/^convert_markdown:/),
      }),
    )
  })
  it('添加后修改输出选项，执行使用当前显示的格式和版式', async () => {
    const state = View.setup({}, { expose: vi.fn() })
    await state.loadFiles(['/a.md'])
    expect(tauriCallSafe).not.toHaveBeenCalled()
    state.fileOfficeFormat.value = 'xlsx'
    state.docxStyle.value = 'legal'
    tauriCallSafe
      .mockResolvedValueOnce({ ok: true, data: { sourceHash: 'h', items: [] } })
      .mockResolvedValueOnce({ ok: true, data: { output_path: '/a.xlsx' } })
    await state.runQueue()
    expect(tauriCallSafe).toHaveBeenLastCalledWith(
      'convert_markdown',
      expect.objectContaining({
        input: '/a.md',
        inputEncoding: 'auto',
        outputDir: null,
        docEngine: null,
        outputFormat: 'xlsx',
        docxStyle: 'legal',
        operationId: expect.stringMatching(/^convert_markdown:/),
      }),
    )
    expect(state.files.value[0].directionTag).toContain('Excel')
  })
  it('PDF 输入仅走文本层提取路径，不走 Markdown 导出器', async () => {
    const state = View.setup({}, { expose: vi.fn() })
    await state.loadFiles(['/a.pdf'])
    expect(state.files.value[0].directionTag).toBe('PDF 文本层→MD')
    tauriCallSafe.mockResolvedValue({ ok: true, data: { output_path: '/a.md' } })
    await state.runQueue()
    expect(tauriCallSafe).toHaveBeenCalledWith('convert_pdf_text_layer', expect.objectContaining({ input: '/a.pdf' }))
    expect(tauriCallSafe.mock.calls.some(([command]) => command === 'convert_markdown')).toBe(false)
  })
  it('运行中保留整个列表，取消的项目可以再次执行，且汇总分母为计划总数', async () => {
    const state = View.setup({}, { expose: vi.fn() })
    await state.loadFiles(['/a.md', '/b.md'])
    let resolve
    tauriCallSafe.mockImplementationOnce(
      () =>
        new Promise((r) => {
          resolve = r
        }),
    )
    const running = state.runQueue()
    state.clearFiles()
    state.removeFile(1)
    await state.loadFiles(['/c.md'])
    expect(state.files.value).toHaveLength(2)
    resolve({ ok: false, error: '操作已取消' })
    await running
    expect(state.summary.value).toContain('0/2')
    expect(state.hasPendingFiles.value).toBe(true)
    tauriCallSafe.mockResolvedValue({ ok: true, data: { output_path: '/converted.docx', items: [] } })
    await state.runQueue()
    expect(state.files.value.map((f) => f.status)).toEqual(['done', 'done'])
  })

  it('PDF 页码清空后传入 null 且校验倒序页码范围', async () => {
    const state = View.setup({}, { expose: vi.fn() })
    await state.loadFiles(['/a.pdf'])
    state.pdfStartPage.value = null
    state.pdfEndPage.value = null
    tauriCallSafe.mockResolvedValue({ ok: true, data: { output_path: '/a.md' } })
    await state.runQueue()
    expect(tauriCallSafe).toHaveBeenCalledWith(
      'convert_pdf_text_layer',
      expect.objectContaining({
        input: '/a.pdf',
        outputDir: null,
        startPage: null,
        endPage: null,
        operationId: expect.stringMatching(/^convert_pdf_text_layer:/),
      }),
    )

    state.files.value[0].status = 'pending'
    state.pdfStartPage.value = 5
    state.pdfEndPage.value = 2
    tauriCallSafe.mockClear()
    await state.runQueue()
    expect(tauriCallSafe).not.toHaveBeenCalled()
  })

  it('stopQueue 使用当次生成的唯一 operationId 取消后端任务', async () => {
    const state = View.setup({}, { expose: vi.fn() })
    await state.loadFiles(['/a.pdf', '/b.pdf'])
    let resolve
    tauriCallSafe.mockImplementationOnce(
      () =>
        new Promise((r) => {
          resolve = r
        }),
    )
    const running = state.runQueue()
    await Promise.resolve()
    const startedOpId = tauriCallSafe.mock.calls[0][1].operationId
    expect(startedOpId).toMatch(/^convert_pdf_text_layer:/)
    state.stopQueue()
    expect(tauriCallQuiet).toHaveBeenCalledWith('cancel_operation', {
      operationId: startedOpId,
    })
    resolve({ ok: false, error: '操作已取消' })
    await running
  })

  it('重复添加失败文件时原地重置不产生重复项，且拒绝隐藏点文件 .md', async () => {
    const state = View.setup({}, { expose: vi.fn() })
    await state.loadFiles(['/tmp/.md', '/a.md'])
    expect(state.files.value).toHaveLength(1)
    expect(state.files.value[0].path).toBe('/a.md')
    state.files.value[0].status = 'failed'
    state.files.value[0].statusText = '旧错误'
    await state.loadFiles(['/a.md'])
    expect(state.files.value).toHaveLength(1)
    expect(state.files.value[0].status).toBe('pending')
    expect(state.files.value[0].statusText).toBe('等待中')
  })

  it('复制队列 Markdown 文件经由受控后端读取，且不触发左侧队列完成横幅', async () => {
    const state = View.setup({}, { expose: vi.fn() })
    await state.loadFiles(['/external/note.md'])
    tauriCallSafe.mockResolvedValueOnce({ ok: true, data: '# 标题' })
    await state.copyMarkdownFile(state.files.value[0])
    expect(tauriCallSafe).toHaveBeenCalledWith('read_markdown_for_copy', {
      input: '/external/note.md',
      inputEncoding: 'auto',
    })
    expect(copyRichText).toHaveBeenCalled()
    expect(state.queueCelebrating.value).toBe(false)
  })

  it('粘贴转换在取消竞态下若后端已生成文件仍如实展示输出路径', async () => {
    const state = View.setup({}, { expose: vi.fn() })
    state.pasteText.value = '# 合同'
    let resolveConvert
    tauriCallSafe
      .mockResolvedValueOnce({ ok: true, data: { sourceHash: 'h', items: [] } })
      .mockImplementationOnce(
        () =>
          new Promise((r) => {
            resolveConvert = r
          }),
      )
    const pending = state.convertPastedText()
    await Promise.resolve()
    await Promise.resolve()
    state.cancelPasteConvert()
    expect(tauriCallQuiet).toHaveBeenCalledWith('cancel_operation', {
      operationId: expect.stringMatching(/^convert_markdown_text:/),
    })
    resolveConvert({ ok: true, data: { output_path: '/out/合同.docx' } })
    await pending
    expect(state.pasteOutputPath.value).toBe('/out/合同.docx')
    expect(ElMessage.warning).toHaveBeenCalledWith(expect.stringContaining('/out/合同.docx'))
  })

  it('预览区链接点击走 open_document_link 并在失败时提示', async () => {
    const state = View.setup({}, { expose: vi.fn() })
    tauriCallSafe.mockResolvedValueOnce({ ok: false, error: '被拦截' })
    const anchor = { getAttribute: () => 'http://example.com' }
    await state.handlePastePreviewClick({
      target: { closest: () => anchor },
      preventDefault: vi.fn(),
    })
    expect(tauriCallSafe).toHaveBeenCalledWith('open_document_link', { url: 'http://example.com' })
    expect(ElMessage.warning).toHaveBeenCalled()
  })
})
