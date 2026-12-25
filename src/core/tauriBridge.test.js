import { describe, it, expect, vi, beforeEach } from 'vitest'
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('../services/appLogger.js', () => ({ logError: vi.fn() }))
import { invoke } from '@tauri-apps/api/core'
import { userFacingError, tauriCall, tauriCallQuiet, tauriCallSafe } from './tauriBridge.js'
import { DESKTOP_ONLY_MESSAGE } from './desktopRuntime.js'

describe('Tauri Bridge', () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset()
  })

  it('explains missing browser runtime instead of exposing the invoke exception', async () => {
    vi.mocked(invoke).mockRejectedValueOnce(new TypeError("Cannot read properties of undefined (reading 'invoke')"))
    expect(await tauriCallQuiet('render_pdf_preview')).toEqual({ ok: false, error: DESKTOP_ONLY_MESSAGE })
    expect(userFacingError("Cannot read properties of undefined (reading 'transformCallback')")).toBe(
      DESKTOP_ONLY_MESSAGE,
    )
  })

  it('shows readable structured errors for quiet preview calls', async () => {
    for (const error of [
      { kind: 'unknown', message: '图片读取失败' },
      '{"kind":"unknown","message":"图片读取失败"}',
      new Error('{"kind":"unknown","message":"图片读取失败"}'),
    ]) {
      vi.mocked(invoke).mockRejectedValueOnce(error)
      expect(await tauriCallQuiet('plan_image_pdf')).toEqual({ ok: false, error: '图片读取失败' })
      expect(userFacingError(error)).toBe('图片读取失败')
    }
  })

  it('tauriCall invokes backend, emits start/finish events, and propagates errors', async () => {
    const events = []
    const prevWindow = globalThis.window
    globalThis.window = {
      dispatchEvent: (ev) => events.push({ type: ev.type, detail: ev.detail }),
    }
    try {
      vi.mocked(invoke).mockResolvedValueOnce({ pages: 5 })
      const data = await tauriCall('get_pdf_page_count', { input: 'a.pdf' })
      expect(data).toEqual({ pages: 5 })
      expect(invoke).toHaveBeenCalledWith('get_pdf_page_count', { input: 'a.pdf' })
      expect(events.map((e) => e.type)).toEqual(['docsy-operation-start', 'docsy-operation-finish'])
      expect(events[0].detail.id).toBe(events[1].detail.id)

      events.length = 0
      vi.mocked(invoke).mockRejectedValueOnce(new Error('disk full'))
      await expect(tauriCall('merge_pdfs', { inputs: [] })).rejects.toThrow('disk full')
      expect(events.map((e) => e.type)).toEqual(['docsy-operation-start', 'docsy-operation-finish'])
    } finally {
      globalThis.window = prevWindow
    }
  })

  it('tauriCallSafe returns ok/error envelopes without throwing', async () => {
    vi.mocked(invoke).mockResolvedValueOnce({ output_path: '/tmp/out.pdf' })
    expect(await tauriCallSafe('compress_pdf', { input: 'a.pdf' })).toEqual({
      ok: true,
      data: { output_path: '/tmp/out.pdf' },
    })

    vi.mocked(invoke).mockRejectedValueOnce(new Error('{"message":"文件被占用"}'))
    const errRes = await tauriCallSafe('compress_pdf', { input: 'a.pdf' })
    expect(errRes.ok).toBe(false)
    expect(errRes.error).toBe('文件被占用')
    expect(errRes.details.message).toBe('文件被占用')
  })

  it('summarizes recoverable qpdf warnings for the UI', () => {
    const warning =
      'qpdf --json 失败: WARNING: test.pdf (object 1 0): object has offset 0 - a common error handled correctly by qpdf and most other applications'
    expect(userFacingError(warning, '真实预览生成失败')).toBe(
      '真实预览生成失败：PDF 结构存在可修复警告，详细信息已写入日志',
    )
  })

  it('truncates long command errors without losing the log hint', () => {
    const message = userFacingError('x'.repeat(400), '失败', 40)
    expect(message).toHaveLength(48)
    expect(message.endsWith('…（详情见日志）')).toBe(true)
  })

  it('formats structured cancelled and fileNotFound errors cleanly without raw JSON', async () => {
    vi.mocked(invoke).mockRejectedValueOnce('{"kind":"cancelled"}')
    expect(await tauriCallSafe('run_image_paddler')).toMatchObject({ ok: false, error: '操作已取消' })
    expect(userFacingError('{"kind":"fileNotFound","path":"/tmp/missing.png"}')).toBe('找不到文件：/tmp/missing.png')
  })

  it('does not mislabel password errors as Microsoft Word errors', () => {
    expect(userFacingError('Incorrect password for encrypted PDF')).toBe('Incorrect password for encrypted PDF')
    expect(userFacingError('Microsoft Word failed to export')).toBe('Microsoft Word报错：Microsoft Word failed to export')
  })
})
