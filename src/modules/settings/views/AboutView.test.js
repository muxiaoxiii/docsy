import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('vue', async (original) => ({
  ...(await original()),
  useSSRContext: () => ({ modules: new Set() }),
}))
vi.mock('vue-router', () => ({
  useRouter: () => ({ push: vi.fn() }),
}))
vi.mock('element-plus', () => ({
  ElMessage: { success: vi.fn(), error: vi.fn() },
}))
vi.mock('../../../core/tauriBridge.js', () => ({
  openExternalUrl: vi.fn(),
  tauriCallSafe: vi.fn(),
  userFacingError: (error) => String(error),
}))

import { ElMessage } from 'element-plus'
import { openExternalUrl, tauriCallSafe } from '../../../core/tauriBridge.js'
import AboutView from './AboutView.vue'

describe('AboutView', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    setActivePinia(createPinia())
  })

  it('包含完整第三方开源声明文本并支持跳转更新日志', () => {
    const exposed = {}
    AboutView.setup({}, { expose: (api) => Object.assign(exposed, api) })

    expect(exposed.thirdPartyNotices).toContain('Docsy AnyDoc')
    expect(exposed.thirdPartyNotices).toContain('PdfCraft')

    exposed.openChangelog()
    expect(openExternalUrl).toHaveBeenCalledWith('https://docsy.muxiaoxi.top/#changelog')
  })

  it('检查更新正确处理有新版与已是最新两种状态', async () => {
    const exposed = {}
    AboutView.setup({}, { expose: (api) => Object.assign(exposed, api) })

    tauriCallSafe.mockResolvedValueOnce({
      ok: true,
      data: {
        currentVersion: '1.1.7',
        latestVersion: '1.2.0',
        hasUpdate: true,
        releaseUrl: 'https://github.com/muxiaoxiii/docsy/releases/tag/v1.2.0',
        publishedAt: '2026-12-10T00:00:00Z',
      },
    })
    await exposed.checkUpdate()
    expect(exposed.updateInfo.value.hasUpdate).toBe(true)
    expect(ElMessage.success).toHaveBeenCalledWith('发现新版本 v1.2.0')
    exposed.openUpdateSettings()
    exposed.openReleaseDownload()
    expect(openExternalUrl).toHaveBeenCalledWith('https://github.com/muxiaoxiii/docsy/releases/tag/v1.2.0')

    tauriCallSafe.mockResolvedValueOnce({
      ok: true,
      data: {
        currentVersion: '1.1.7',
        latestVersion: '1.1.7',
        hasUpdate: false,
        releaseUrl: 'https://docsy.muxiaoxi.top',
      },
    })
    await exposed.checkUpdate()
    expect(exposed.updateInfo.value.hasUpdate).toBe(false)
    expect(ElMessage.success).toHaveBeenLastCalledWith(expect.stringContaining('当前已是最新版本'))
  })
})
