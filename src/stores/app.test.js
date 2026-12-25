import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'

vi.mock('../core/tauriBridge.js', () => ({ tauriCallSafe: vi.fn() }))
vi.mock('../services/appLogger.js', () => ({ logError: vi.fn() }))
vi.mock('element-plus', () => ({ ElMessage: { warning: vi.fn() } }))

import { tauriCallSafe } from '../core/tauriBridge.js'
import { useAppStore } from './app.js'

describe('useAppStore', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    vi.clearAllMocks()
  })

  it('blocks saving or completing onboarding when initial settings failed to load', async () => {
    tauriCallSafe.mockResolvedValueOnce({ ok: false, error: 'disk error' })
    const store = useAppStore()
    await store.loadSettings()
    expect(store.settingsLoaded).toBe(false)
    expect(store.settingsLoadError).toBe('disk error')

    const saveRes = await store.saveSettings()
    expect(saveRes.ok).toBe(false)
    const onboardRes = await store.completeOnboarding()
    expect(onboardRes.ok).toBe(false)
    expect(tauriCallSafe).toHaveBeenCalledTimes(1)
  })

  it('allows saving after settings successfully load', async () => {
    tauriCallSafe
      .mockResolvedValueOnce({ ok: true, data: { onboarding_completed: false, selected_gh_proxy: 'direct' } })
      .mockResolvedValueOnce({ ok: true })
    const store = useAppStore()
    await store.loadSettings()
    expect(store.settingsLoaded).toBe(true)
    expect(store.settings.selected_gh_proxy).toBe('direct')

    const res = await store.completeOnboarding()
    expect(res.ok).toBe(true)
    expect(store.settings.onboarding_completed).toBe(true)
  })
})
