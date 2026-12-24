import { describe, expect, it, vi } from 'vitest'
import { ensureImageImportReady, SUPPORTED_IMAGE_EXTENSIONS } from './imageImportPreflight.js'

describe('imageImportPreflight 动图提示与 HEIC 缺失 FFmpeg 引导', () => {
  it('包含 gif、svg、heic、heif 与常见位图格式', () => {
    for (const ext of ['jpg', 'png', 'webp', 'bmp', 'tiff', 'gif', 'svg', 'heic', 'heif']) {
      expect(SUPPORTED_IMAGE_EXTENSIONS).toContain(ext)
    }
  })

  it('检测到动态 GIF 时弹窗确认，取消则中止导入，确认则放行', async () => {
    const confirm = vi.fn().mockRejectedValueOnce('cancel').mockResolvedValueOnce('confirm')
    const deps = {
      tauriCallQuiet: vi.fn().mockResolvedValue({
        ok: true,
        data: { animatedFiles: ['/tmp/demo.gif'], heicFiles: [], ffmpegAvailable: true },
      }),
      tauriCallSafe: vi.fn(),
      ElMessageBox: { confirm },
      ElMessage: { success: vi.fn(), error: vi.fn(), info: vi.fn(), warning: vi.fn() },
      isMac: false,
    }

    expect(await ensureImageImportReady(['/tmp/demo.gif'], deps)).toBe(false)
    expect(await ensureImageImportReady(['/tmp/demo.gif'], deps)).toBe(true)
    expect(confirm).toHaveBeenCalledWith(
      expect.stringContaining('首帧转为静态'),
      '检测到动态图片',
      expect.objectContaining({ confirmButtonText: '转为静态继续' }),
    )
  })

  it('检测到 HEIC 且缺少 FFmpeg 时引导下载安装，安装成功后继续导入', async () => {
    const confirm = vi.fn().mockResolvedValue('confirm')
    const callQuiet = vi
      .fn()
      .mockResolvedValueOnce({
        ok: true,
        data: { animatedFiles: [], heicFiles: ['/photos/IMG_001.HEIC'], ffmpegAvailable: false },
      })
      .mockResolvedValueOnce({ ok: true, data: { available: true } })
    const callSafe = vi.fn().mockResolvedValue({ ok: true, data: 'ffmpeg 已安装到 Docsy 工具目录' })
    const message = { success: vi.fn(), error: vi.fn(), info: vi.fn(), warning: vi.fn() }

    const ok = await ensureImageImportReady(['/photos/IMG_001.HEIC'], {
      tauriCallQuiet: callQuiet,
      tauriCallSafe: callSafe,
      ElMessageBox: { confirm },
      ElMessage: message,
      isMac: false,
    })

    expect(ok).toBe(true)
    expect(callSafe).toHaveBeenCalledWith('install_external_tool', { toolName: 'ffmpeg' })
    expect(message.success).toHaveBeenCalledWith(expect.stringContaining('FFmpeg 安装完成'))
  })

  it('macOS 下 HEIC 缺少 FFmpeg 时引导终端安装并轮询直至就绪', async () => {
    const confirm = vi.fn().mockResolvedValue('confirm')
    const callQuiet = vi
      .fn()
      .mockResolvedValueOnce({
        ok: true,
        data: { animatedFiles: [], heicFiles: ['/photos/a.heif'], ffmpegAvailable: false },
      })
      .mockResolvedValueOnce({ ok: true, data: { available: false } })
      .mockResolvedValueOnce({ ok: true, data: { available: true } })
    const installToolViaTerminal = vi.fn().mockResolvedValue(true)
    const message = { success: vi.fn(), error: vi.fn(), info: vi.fn(), warning: vi.fn() }

    const ok = await ensureImageImportReady(['/photos/a.heif'], {
      tauriCallQuiet: callQuiet,
      tauriCallSafe: vi.fn(),
      ElMessageBox: { confirm },
      ElMessage: message,
      isMac: true,
      installToolViaTerminal,
      macMaxChecks: 3,
      macIntervalMs: 1,
    })

    expect(ok).toBe(true)
    expect(installToolViaTerminal).toHaveBeenCalledWith('ffmpeg', 'FFmpeg')
    expect(message.success).toHaveBeenCalledWith(expect.stringContaining('FFmpeg 安装完成'))
  })
})
