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

  it('手动检查失败时清除旧版下载入口', async () => {
    const store = useUpdaterStore()
    store.applyExternalStatus({ hasUpdate: true, latestVersion: '2.0' })
    mocks.tauriCallSafe.mockResolvedValueOnce({ ok: false, error: '离线' })
    await store.checkForUpdate()
    expect(store.status).toBeNull()
    expect(store.error).toBe('离线')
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
  it('切换来源后旧版本不可安装，检查失败时不报告已是最新', async () => {
    const store = useUpdaterStore()
    store.applyExternalStatus({ hasUpdate: true, latestVersion: '2.0', source: 'mirror' })
    mocks.tauriCallSafe.mockResolvedValueOnce({ ok: true, data: { source: 'github' } })
    await store.saveConfig({ source: 'github' })
    expect(store.status).toBeNull()
    mocks.tauriCallSafe.mockResolvedValueOnce({ ok: true, data: null })
    expect((await store.checkForUpdate()).ok).toBe(false)
    expect(store.error).toBeTruthy()
  })

  it('安装入口连续触发时只发送一个请求', async () => {
    const store = useUpdaterStore()
    mocks.tauriCallSafe.mockResolvedValue({ ok: true, data: {} })
    const results = await Promise.all([store.installUpdate(), store.installUpdate()])
    expect(results.map((result) => result.ok)).toEqual([true, false])
    expect(mocks.tauriCallSafe).toHaveBeenCalledTimes(1)
    store.dispose()
  })

  it('启动时关闭自动检查，重新开启后无需重启', async () => {
    const store = useUpdaterStore()
    mocks.tauriCallQuiet.mockResolvedValueOnce({ ok: true, data: { autoCheck: false } })
    await store.initAutoCheck()
    await vi.advanceTimersByTimeAsync(3000)
    expect(mocks.tauriCallQuiet).not.toHaveBeenCalledWith('check_app_update')
    mocks.tauriCallSafe.mockResolvedValueOnce({ ok: true, data: { autoCheck: true } })
    await store.saveConfig({ autoCheck: true })
    mocks.tauriCallQuiet.mockResolvedValueOnce({ ok: true, data: { hasUpdate: false } })
    await vi.advanceTimersByTimeAsync(6 * 60 * 60 * 1000)
    expect(mocks.tauriCallQuiet).toHaveBeenCalledWith('check_app_update')
    store.dispose()
  })
})
