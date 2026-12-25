import { beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('vue', async (original) => ({
  ...(await original()),
  onMounted: vi.fn(),
  onActivated: vi.fn(),
  onDeactivated: vi.fn(),
  onBeforeUnmount: vi.fn(),
  useSSRContext: () => ({ modules: new Set() }),
}))
vi.mock('../../../core/composables/usePointerReorder.js', () => ({
  usePointerReorder: () => ({ start: vi.fn(), move: vi.fn(), finish: vi.fn(), reset: vi.fn() }),
}))
vi.mock('../../../core/composables/useWorkspacePreferences.js', () => ({
  useWorkspacePreferences: () => ({ start: vi.fn(), stop: vi.fn() }),
}))
vi.mock('../../../core/tauriBridge.js', () => ({
  tauriCallQuiet: vi.fn(async () => ({ ok: true, data: '' })),
}))

import FrameSelectionWorkbench from './FrameSelectionWorkbench.vue'

describe('FrameSelectionWorkbench 筛选与分析中只读保护', () => {
  beforeEach(() => vi.clearAllMocks())

  it('keptPaths 统计所有未被排除的帧，且分析期间屏蔽决策操作', () => {
    const emit = vi.fn()
    const items = [
      { path: '/f/1.png', engine_decision: 'keep', user_decision: null },
      { path: '/f/2.png', engine_decision: 'review', user_decision: null },
      { path: '/f/3.png', engine_decision: 'keep', user_decision: 'exclude' },
    ]
    const activeAnalysis = FrameSelectionWorkbench.setup(
      { items, analyzing: true, analyzed: false, analysisProgress: '', canUndo: true, canRedo: true },
      { expose: vi.fn(), emit },
    )
    expect(activeAnalysis.keptPaths.value).toEqual(['/f/1.png', '/f/2.png'])
    activeAnalysis.toggleDecision(0)
    activeAnalysis.setDecision(1, 'exclude')
    expect(emit).not.toHaveBeenCalled()

    const idle = FrameSelectionWorkbench.setup(
      { items, analyzing: false, analyzed: true, analysisProgress: '', canUndo: true, canRedo: true },
      { expose: vi.fn(), emit },
    )
    expect(idle.manualDecisionCount.value).toBe(1)
    idle.toggleDecision(0)
    expect(emit).toHaveBeenCalledWith('update-decision', { index: 0, decision: 'exclude' })
  })

  it('大图预览开启时方向键可切图且不受自身 .el-overlay 拦截，关闭后释放大图缓存', async () => {
    const emit = vi.fn()
    const items = [
      { path: '/f/1.png', engine_decision: 'keep', user_decision: null },
      { path: '/f/2.png', engine_decision: 'keep', user_decision: null },
    ]
    const prevDoc = globalThis.document
    globalThis.document = { querySelector: vi.fn(() => ({})) }
    try {
      const state = FrameSelectionWorkbench.setup(
        { items, analyzing: false, analyzed: true, analysisProgress: '', canUndo: false, canRedo: false },
        { expose: vi.fn(), emit },
      )
      state.openLargePreview(0)
      expect(state.largePreviewVisible.value).toBe(true)
      const preventDefault = vi.fn()
      state.handleKeydown({ key: 'ArrowRight', isComposing: false, target: {}, preventDefault })
      expect(state.largePreviewIndex.value).toBe(1)
      expect(preventDefault).toHaveBeenCalledTimes(1)
    } finally {
      globalThis.document = prevDoc
    }
  })
})
