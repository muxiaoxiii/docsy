import { defineStore } from 'pinia'
import { ref } from 'vue'
import { ElMessage } from 'element-plus'
import { tauriCallSafe } from '../core/tauriBridge.js'
import { logError } from '../services/appLogger.js'

export const useAppStore = defineStore('app', () => {
  const settings = ref({
    menu_visibility: {},
    menu_order: [],
    libreoffice_path: '',
    tool_manifest_url: '',
    custom_gh_proxies: [],
    selected_gh_proxy: 'auto',
    onboarding_completed: false,
  })

  let recoveryNoticeShown = false
  let settingsLoaded = false
  let inFlightLoad = null

  function applySettingsPatch(patch = {}) {
    settings.value = {
      ...settings.value,
      ...patch,
    }
  }

  async function loadSettings({ force = false } = {}) {
    if (!force && settingsLoaded) {
      return settings.value
    }
    if (!force && inFlightLoad) {
      return inFlightLoad
    }

    inFlightLoad = (async () => {
      const result = await tauriCallSafe('get_app_settings')
      if (result.ok) {
        if (result.data?.recovery_warning && !recoveryNoticeShown) {
          recoveryNoticeShown = true
          ElMessage.warning({ message: result.data.recovery_warning, duration: 10000, showClose: true })
        }
        applySettingsPatch(result.data)
        settingsLoaded = true
      } else {
        void logError('app.store', 'load settings failed', { error: result.error })
      }
      return settings.value
    })()

    try {
      return await inFlightLoad
    } finally {
      inFlightLoad = null
    }
  }

  async function saveSettings() {
    const result = await tauriCallSafe('set_app_settings', { settings: settings.value })
    if (!result.ok) {
      void logError('app.store', 'save settings failed', { error: result.error })
    }
    return result
  }

  async function completeOnboarding() {
    settings.value.onboarding_completed = true
    await saveSettings()
  }

  return { settings, applySettingsPatch, loadSettings, saveSettings, completeOnboarding }
})
