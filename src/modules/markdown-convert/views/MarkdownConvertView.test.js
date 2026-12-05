import { beforeEach, describe, expect, it, vi } from 'vitest'
vi.mock('vue', async (original) => ({
  ...(await original()),
  onMounted: vi.fn(),
  onBeforeUnmount: vi.fn(),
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
  userFacingError: String,
}))
vi.mock('element-plus', () => ({
  ElMessage: { info: vi.fn(), warning: vi.fn(), error: vi.fn(), success: vi.fn() },
  ElMessageBox: {},
  ElNotification: vi.fn(),
}))
import { tauriCallQuiet, tauriCallSafe } from '../../../core/tauriBridge.js'
import View from './MarkdownConvertView.vue'

describe('MD 转换队列操作一致性', () => {
  beforeEach(() => vi.clearAllMocks())
  it('默认使用法律文书(仿宋)版式并可切换至新增彩色模板', async () => {
    const state = View.setup({}, { expose: vi.fn() })
    expect(state.docxStyle.value).toBe('legal')
    await state.loadFiles(['/a.md'])
    state.docxStyle.value = 'editorial'
    tauriCallSafe.mockResolvedValue({ ok: true, data: { output_path: '/a.docx' } })
    await state.runQueue()
    expect(tauriCallSafe).toHaveBeenCalledWith('convert_markdown', {
      input: '/a.md',
      inputEncoding: 'auto',
      outputDir: null,
      docEngine: null,
      outputFormat: 'docx',
      docxStyle: 'editorial',
    })
  })
  it('添加后修改输出选项，执行使用当前显示的格式和版式', async () => {
    const state = View.setup({}, { expose: vi.fn() })
    await state.loadFiles(['/a.md'])
    expect(tauriCallSafe).not.toHaveBeenCalled()
    state.fileOfficeFormat.value = 'xlsx'
    state.docxStyle.value = 'legal'
    tauriCallSafe.mockResolvedValue({ ok: true, data: { output_path: '/a.xlsx' } })
    await state.runQueue()
    expect(tauriCallSafe).toHaveBeenCalledWith('convert_markdown', {
      input: '/a.md',
      inputEncoding: 'auto',
      outputDir: null,
      docEngine: null,
      outputFormat: 'xlsx',
      docxStyle: 'legal',
    })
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
  it('运行中保留整个列表，取消的项目可以再次执行', async () => {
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
    expect(state.hasPendingFiles.value).toBe(true)
    tauriCallSafe.mockResolvedValue({ ok: true, data: { output_path: '/converted.docx' } })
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
    expect(tauriCallSafe).toHaveBeenCalledWith('convert_pdf_text_layer', {
      input: '/a.pdf',
      outputDir: null,
      startPage: null,
      endPage: null,
    })

    state.files.value[0].status = 'pending'
    state.pdfStartPage.value = 5
    state.pdfEndPage.value = 2
    tauriCallSafe.mockClear()
    await state.runQueue()
    expect(tauriCallSafe).not.toHaveBeenCalled()
  })

  it('stopQueue 在处理 PDF 时触发后端取消指令', async () => {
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
    state.stopQueue()
    expect(tauriCallQuiet).toHaveBeenCalledWith('cancel_operation', {
      operationId: 'convert_pdf_text_layer:auto',
    })
    resolve({ ok: false, error: '操作已取消' })
    await running
  })
})
