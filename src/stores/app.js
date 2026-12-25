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

  const settingsLoaded = ref(false)
  const settingsLoadError = ref('')
  let recoveryNoticeShown = false
  let inFlightLoad = null
  let loadSeq = 0

  function applySettingsPatch(patch = {}) {
    settings.value = {
      ...settings.value,
      ...patch,
    }
  }

  async function loadSettings({ force = false } = {}) {
    if (!force && settingsLoaded.value) {
      return settings.value
    }
    if (!force && inFlightLoad) {
      return inFlightLoad
    }

    const seq = ++loadSeq
    const promise = (async () => {
      const result = await tauriCallSafe('get_app_settings')
      if (seq !== loadSeq) return settings.value
      if (result.ok) {
        settingsLoadError.value = ''
        if (result.data?.recovery_warning && !recoveryNoticeShown) {
          recoveryNoticeShown = true
          ElMessage.warning({ message: result.data.recovery_warning, duration: 10000, showClose: true })
        }
        applySettingsPatch(result.data)
        settingsLoaded.value = true
      } else {
        settingsLoadError.value = result.error || '加载设置失败'
        void logError('app.store', 'load settings failed', { error: result.error })
      }
      return settings.value
    })()
    inFlightLoad = promise

    try {
      return await promise
    } finally {
      if (inFlightLoad === promise) inFlightLoad = null
    }
  }

  async function saveSettings({ allowBeforeLoad = false } = {}) {
    if (!settingsLoaded.value && !allowBeforeLoad) {
      const error = '设置尚未成功加载，已阻止写入以保护原有配置'
      void logError('app.store', 'save settings blocked before initial load', { error })
      return { ok: false, error }
    }
    const result = await tauriCallSafe('set_app_settings', { settings: settings.value })
    if (!result.ok) {
      void logError('app.store', 'save settings failed', { error: result.error })
    }
    return result
  }

  async function completeOnboarding() {
    if (!settingsLoaded.value) {
      return { ok: false, error: '设置尚未加载，未写入引导完成状态' }
    }
    settings.value.onboarding_completed = true
    return saveSettings()
  }

  return {
    settings,
    settingsLoaded,
    settingsLoadError,
    applySettingsPatch,
    loadSettings,
    saveSettings,
    completeOnboarding,
  }
})
