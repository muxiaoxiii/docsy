import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const listenMock = vi.fn()
vi.mock('../../../core/desktopRuntime.js', () => ({
  listenDesktop: (...args) => listenMock(...args),
}))

import { useEvidenceBusyState } from './useEvidenceBusyState.js'

describe('useEvidenceBusyState', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('matches dynamic apply_evidence_pdf_rules operation IDs and cleans up listener even if disposed before listen resolves', async () => {
    let eventHandler = null
    let resolveListen = null
    const unlistenSpy = vi.fn()
    listenMock.mockImplementationOnce((_event, handler) => {
      eventHandler = handler
      return new Promise((resolve) => {
        resolveListen = resolve
      })
    })

    const busy = useEvidenceBusyState()
    busy.initProgressListener()
    busy.overlaying.value = true

    // Dynamic operation ID from Rust unique_managed_op_id
    eventHandler({ payload: { operationId: 'apply_evidence_pdf_rules:42', label: '处理第 2/5 份' } })
    expect(busy.overlayProgressLabel.value).toBe('处理第 2/5 份')
    expect(busy.overlayProgressText.value).toBe('处理第 2/5 份')

    // Unrelated operation ID must be ignored
    eventHandler({ payload: { operationId: 'compress_pdf:1', label: '其他任务' } })
    expect(busy.overlayProgressLabel.value).toBe('处理第 2/5 份')

    // Unmount BEFORE listen() promise resolves: unlisten must still fire once resolved
    busy.disposeBusyState()
    resolveListen(unlistenSpy)
    await Promise.resolve()
    expect(unlistenSpy).toHaveBeenCalledTimes(1)
  })

  it('cancels pending ResizeObserver animation frame on dispose', () => {
    const cancelAnimationFrame = vi.fn()
    const requestAnimationFrame = vi.fn(() => 99)
    let observerCallback = null
    const disconnect = vi.fn()
    class FakeResizeObserver {
      constructor(cb) {
        observerCallback = cb
      }
      observe() {}
      disconnect() {
        disconnect()
      }
    }
    vi.stubGlobal('window', {
      ResizeObserver: FakeResizeObserver,
      requestAnimationFrame,
      cancelAnimationFrame,
      clearInterval: vi.fn(),
    })

    const busy = useEvidenceBusyState()
    const onResize = vi.fn()
    busy.observePanelResize({ clientWidth: 700 }, onResize)
    observerCallback()
    expect(requestAnimationFrame).toHaveBeenCalledTimes(1)
    busy.disposeBusyState()
    expect(cancelAnimationFrame).toHaveBeenCalledWith(99)
    expect(disconnect).toHaveBeenCalledTimes(1)
  })
})
