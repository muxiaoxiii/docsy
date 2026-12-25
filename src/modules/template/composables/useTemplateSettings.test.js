import { beforeEach, describe, expect, it, vi } from 'vitest'

vi.hoisted(() => {
  globalThis.window = {
    localStorage: { getItem: () => null, setItem: () => {}, removeItem: () => {} },
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: vi.fn(),
  }
  globalThis.CustomEvent = class CustomEvent {
    constructor(type, init) {
      this.type = type
      this.detail = init?.detail
    }
  }
})

vi.mock('element-plus', () => ({
  ElMessage: { success: vi.fn(), error: vi.fn(), warning: vi.fn(), info: vi.fn() },
  ElMessageBox: { confirm: vi.fn(async () => 'confirm') },
}))

vi.mock('../../../core/composables/useWorkspacePreferences.js', () => ({
  useWorkspacePreferences: () => ({
    start: vi.fn(async () => {}),
    stop: vi.fn(async () => {}),
    save: vi.fn(async () => true),
  }),
}))

vi.mock('../../../core/tauriBridge.js', () => ({
  tauriCallSafe: vi.fn(async (cmd) => {
    if (cmd === 'get_template_history_settings') {
      return { ok: true, data: { enabled: true, maxRuns: 300, retentionDays: 90 } }
    }
    if (cmd === 'save_template_history_settings') {
      return { ok: true, data: { enabled: false, maxRuns: 100, retentionDays: 30 } }
    }
    if (cmd === 'clear_template_history') return { ok: true, data: 12 }
    if (cmd === 'list_template_database') return { ok: true, data: [] }
    if (cmd === 'list_template_trash') return { ok: true, data: [] }
    if (cmd === 'permanently_delete_template') return { ok: true, data: null }
    return { ok: true, data: null }
  }),
  userFacingError: (err, fallback) => fallback || String(err),
}))

const { useTemplateSettings } = await import('./useTemplateSettings.js')
const { tauriCallSafe } = await import('../../../core/tauriBridge.js')

beforeEach(() => {
  tauriCallSafe.mockClear()
})

describe('useTemplateSettings 隐私策略与数据库联动刷新', () => {
  it('loadHistorySettings 与 saveHistorySettings 正确读写并裁剪范围', async () => {
    const reloadRuns = vi.fn(async () => {})
    const settings = useTemplateSettings(null, reloadRuns)

    await settings.loadHistorySettings()
    expect(settings.historySettings.value).toEqual({ enabled: true, maxRuns: 300, retentionDays: 90 })

    const ok = await settings.saveHistorySettings({ enabled: false, maxRuns: 5, retentionDays: 9999 })
    expect(ok).toBe(true)
    expect(tauriCallSafe).toHaveBeenCalledWith('save_template_history_settings', {
      settings: { enabled: false, maxRuns: 20, retentionDays: 3650 },
    })
    expect(tauriCallSafe).toHaveBeenCalledWith('list_template_database')
    expect(reloadRuns).toHaveBeenCalled()
  })

  it('clearAllHistory 与 permanentlyDeleteTemplate 会同步刷新模板数据库列表', async () => {
    const reloadContext = vi.fn(async () => {})
    const reloadRuns = vi.fn(async () => {})
    const settings = useTemplateSettings(reloadContext, reloadRuns)

    await settings.clearAllHistory()
    expect(tauriCallSafe).toHaveBeenCalledWith('clear_template_history')
    expect(tauriCallSafe).toHaveBeenCalledWith('list_template_database')
    expect(reloadContext).toHaveBeenCalledWith(true)
    expect(reloadRuns).toHaveBeenCalled()

    tauriCallSafe.mockClear()
    await settings.permanentlyDeleteTemplate({ name: '旧模板', path: '/trash/old.docsytpl' })
    expect(tauriCallSafe).toHaveBeenCalledWith('permanently_delete_template', {
      args: { path: '/trash/old.docsytpl', migrateToCommon: true },
    })
    expect(tauriCallSafe).toHaveBeenCalledWith('list_template_trash')
    expect(tauriCallSafe).toHaveBeenCalledWith('list_template_database')
  })
})
