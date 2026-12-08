import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'

const mocks = vi.hoisted(() => ({
  hasDesktopRuntime: vi.fn(() => true),
  listenDesktop: vi.fn(),
  tauriCallQuiet: vi.fn(),
  tauriCallSafe: vi.fn(),
}))

vi.mock('../core/desktopRuntime.js', () => ({
  DESKTOP_ONLY_MESSAGE: 'desktop only',
  hasDesktopRuntime: mocks.hasDesktopRuntime,
  listenDesktop: mocks.listenDesktop,
}))

vi.mock('../core/tauriBridge.js', () => ({
  tauriCallQuiet: mocks.tauriCallQuiet,
  tauriCallSafe: mocks.tauriCallSafe,
  userFacingError: (err, fallback = '操作失败') => (err ? String(err) : fallback),
}))

import { DEFAULT_MIRROR_URL, useUpdaterStore } from './updater.js'

describe('useUpdaterStore', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    vi.clearAllMocks()
    vi.useFakeTimers()
    mocks.hasDesktopRuntime.mockReturnValue(true)
    mocks.listenDesktop.mockResolvedValue(vi.fn())
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  it('加载更新配置并计算未读更新徽标与忽略版本逻辑', async () => {
    const store = useUpdaterStore()
    mocks.tauriCallQuiet.mockResolvedValueOnce({
      ok: true,
      data: {
        source: 'mirror',
        mirrorUrl: DEFAULT_MIRROR_URL,
        autoCheck: true,
        skippedVersion: '1.2.1',
        lastCheckedAt: '',
      },
    })

    const cfg = await store.loadConfig()
    expect(cfg.source).toBe('mirror')
    expect(cfg.mirrorUrl).toBe(DEFAULT_MIRROR_URL)

    mocks.tauriCallSafe.mockResolvedValueOnce({
      ok: true,
      data: {
        currentVersion: '1.2.0',
        latestVersion: '1.2.1',
        hasUpdate: true,
        source: 'mirror',
        mirrorUrl: DEFAULT_MIRROR_URL,
        skippedVersion: '1.2.1',
        canAutoInstall: true,
      },
    })
    await store.checkForUpdate()
    expect(store.hasUnreadUpdate).toBe(false)

    mocks.tauriCallSafe.mockResolvedValueOnce({
      ok: true,
      data: {
        currentVersion: '1.2.0',
        latestVersion: '1.2.2',
        hasUpdate: true,
        source: 'mirror',
        mirrorUrl: DEFAULT_MIRROR_URL,
        skippedVersion: '1.2.1',
        canAutoInstall: true,
      },
    })
    await store.checkForUpdate()
    expect(store.hasUnreadUpdate).toBe(true)

    mocks.tauriCallSafe.mockResolvedValueOnce({
      ok: true,
      data: {
        source: 'mirror',
        mirrorUrl: DEFAULT_MIRROR_URL,
        autoCheck: true,
        skippedVersion: '1.2.2',
      },
    })
    await store.skipVersion('v1.2.2')
    expect(store.hasUnreadUpdate).toBe(false)
  })

  it('切换更新途径并在安装过程中接收实时进度事件', async () => {
    let progressHandler = null
    mocks.listenDesktop.mockImplementation(async (_eventName, cb) => {
      progressHandler = cb
      return vi.fn()
    })

    const store = useUpdaterStore()
    mocks.tauriCallSafe.mockResolvedValueOnce({
      ok: true,
      data: {
        source: 'github',
        mirrorUrl: DEFAULT_MIRROR_URL,
        autoCheck: true,
        skippedVersion: '',
      },
    })
    const saved = await store.saveConfig({ source: 'github' })
    expect(saved.ok).toBe(true)
    expect(store.activeSource).toBe('github')

    mocks.tauriCallSafe.mockImplementationOnce(async () => {
      progressHandler?.({
        payload: {
          stage: 'downloading',
          downloadedBytes: 25_000_000,
          totalBytes: 50_000_000,
          percent: 42,
          message: '正在下载更新包…',
        },
      })
      return {
        ok: true,
        data: {
          installedVersion: '1.2.1',
          targetPath: '/Applications/Docsy.app',
          willRelaunch: true,
          message: '已更新至 v1.2.1',
        },
      }
    })

    const res = await store.installUpdate(true)
    expect(res.ok).toBe(true)
    expect(store.progress.percent).toBe(42)
    expect(store.installing).toBe(false)
  })

  it('仅在桌面运行时按 autoCheck 开关执行启动静默检查', async () => {
    const store = useUpdaterStore()
    mocks.tauriCallQuiet.mockResolvedValueOnce({
      ok: true,
      data: {
        source: 'mirror',
        mirrorUrl: DEFAULT_MIRROR_URL,
        autoCheck: true,
        skippedVersion: '',
      },
    })
    mocks.tauriCallQuiet.mockResolvedValueOnce({
      ok: true,
      data: {
        currentVersion: '1.2.0',
        latestVersion: '1.2.1',
        hasUpdate: true,
        source: 'mirror',
        mirrorUrl: DEFAULT_MIRROR_URL,
      },
    })

    await store.initAutoCheck()
    await vi.advanceTimersByTimeAsync(2600)
    expect(mocks.tauriCallQuiet).toHaveBeenCalledWith('check_app_update')
    expect(store.hasUnreadUpdate).toBe(true)
    store.dispose()
  })
})
