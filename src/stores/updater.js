import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { hasDesktopRuntime, listenDesktop } from '../core/desktopRuntime.js'
import { tauriCallQuiet, tauriCallSafe, userFacingError } from '../core/tauriBridge.js'

const AUTO_CHECK_DELAY_MS = 2500
const AUTO_CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000
export const DEFAULT_MIRROR_URL = 'https://dl.muxiaoxi.top/docsy'

export const useUpdaterStore = defineStore('updater', () => {
  const config = ref({
    source: 'mirror',
    mirrorUrl: DEFAULT_MIRROR_URL,
    githubRepo: 'muxiaoxiii/docsy',
    autoCheck: true,
    skippedVersion: '',
    lastCheckedAt: '',
    installedBuildSha256: '',
    installedBuildId: '',
  })
  const status = ref(null)
  const checking = ref(false)
  const saving = ref(false)
  const installing = ref(false)
  const progress = ref(null)
  const error = ref('')

  let unlistenProgress = null
  let progressListenerPromise = null
  let startupTimer = null
  let periodicTimer = null
  let autoCheckStarted = false

  const activeSource = computed(() => config.value?.source || status.value?.source || 'mirror')

  const hasUnreadUpdate = computed(() => {
    const st = status.value
    if (!st?.hasUpdate || !st?.latestVersion) return false
    const skipped = st.skippedVersion || config.value?.skippedVersion || ''
    return st.latestVersion !== skipped
  })

  async function ensureProgressListener() {
    if (!hasDesktopRuntime()) return
    if (unlistenProgress) return
    if (!progressListenerPromise) {
      progressListenerPromise = listenDesktop('docsy:update-progress', (event) => {
        if (event?.payload) {
          progress.value = event.payload
        }
      })
        .then((unlisten) => {
          unlistenProgress = unlisten
          return unlisten
        })
        .catch(() => null)
        .finally(() => {
          progressListenerPromise = null
        })
    }
    await progressListenerPromise
  }

  async function loadConfig() {
    const res = await tauriCallQuiet('get_update_config')
    if (res.ok && res.data) {
      config.value = {
        ...config.value,
        ...res.data,
      }
      return config.value
    }
    return config.value
  }

  async function saveConfig(patch = {}) {
    if (saving.value || installing.value || checking.value) return { ok: false, error: '更新操作正在进行，请稍候' }
    saving.value = true
    error.value = ''
    try {
      const res = await tauriCallSafe('save_update_config', { input: patch })
      if (!res.ok) {
        error.value = userFacingError(res.error, '保存更新配置失败')
        return { ok: false, error: error.value }
      }
      if (res.data) {
        if (
          (res.data.source && res.data.source !== config.value.source) ||
          (res.data.mirrorUrl && res.data.mirrorUrl !== config.value.mirrorUrl)
        ) {
          status.value = null
          progress.value = null
        }
        config.value = { ...config.value, ...res.data }
        if (status.value) {
          status.value = {
            ...status.value,
            source: res.data.source ?? status.value.source,
            mirrorUrl: res.data.mirrorUrl ?? status.value.mirrorUrl,
            autoCheck: res.data.autoCheck ?? status.value.autoCheck,
            skippedVersion: res.data.skippedVersion ?? status.value.skippedVersion,
          }
        }
      }
      return { ok: true, data: config.value }
    } finally {
      saving.value = false
    }
  }

  async function checkForUpdate({ silent = false } = {}) {
    if (installing.value || saving.value) return { ok: false, error: '更新操作正在进行，请稍候' }
    if (checking.value) {
      return { ok: false, error: '正在检查更新，请稍候', skippedInFlight: true }
    }
    checking.value = true
    if (!silent) error.value = ''
    try {
      const call = silent ? tauriCallQuiet : tauriCallSafe
      const res = await call('check_app_update')
      if (!res.ok || typeof res.data?.hasUpdate !== 'boolean') {
        const msg = userFacingError(res.error, '检查更新失败，请稍后重试')
        if (!silent) {
          error.value = msg
          status.value = null
          progress.value = null
        }
        return { ok: false, error: msg }
      }
      status.value = res.data || null
      if (res.data) {
        config.value = {
          ...config.value,
          source: res.data.source || config.value.source,
          mirrorUrl: res.data.mirrorUrl || config.value.mirrorUrl,
          autoCheck: typeof res.data.autoCheck === 'boolean' ? res.data.autoCheck : config.value.autoCheck,
          skippedVersion: res.data.skippedVersion ?? config.value.skippedVersion,
          lastCheckedAt: res.data.lastCheckedAt || config.value.lastCheckedAt,
          installedBuildId: res.data.installedBuildId ?? config.value.installedBuildId,
        }
      }
      error.value = ''
      return { ok: true, data: status.value }
    } finally {
      checking.value = false
    }
  }

  async function installUpdate(autoRelaunch = true) {
    if (installing.value) {
      return { ok: false, error: '正在安装更新，请稍候' }
    }
    if (checking.value || saving.value) return { ok: false, error: '更新操作正在进行，请稍候' }
    installing.value = true
    error.value = ''
    progress.value = {
      stage: 'checking',
      downloadedBytes: 0,
      totalBytes: 0,
      percent: 2,
      message: '正在准备下载更新…',
    }
    try {
      await ensureProgressListener()
      const res = await tauriCallSafe('install_app_update', { autoRelaunch })
      if (!res.ok) {
        const msg = userFacingError(res.error, '下载或安装更新失败')
        error.value = msg
        return { ok: false, error: msg }
      }
      return { ok: true, data: res.data }
    } finally {
      installing.value = false
    }
  }

  async function skipVersion(version) {
    const clean = String(version || '')
      .trim()
      .replace(/^[vV]/, '')
    const res = await saveConfig({ skippedVersion: clean })
    if (res.ok && status.value) {
      status.value = {
        ...status.value,
        skippedVersion: clean,
      }
    }
    return res
  }

  function applyExternalStatus(nextStatus) {
    if (!nextStatus) return
    status.value = nextStatus
    config.value = {
      ...config.value,
      source: nextStatus.source || config.value.source,
      mirrorUrl: nextStatus.mirrorUrl || config.value.mirrorUrl,
      autoCheck: typeof nextStatus.autoCheck === 'boolean' ? nextStatus.autoCheck : config.value.autoCheck,
      skippedVersion: nextStatus.skippedVersion ?? config.value.skippedVersion,
      lastCheckedAt: nextStatus.lastCheckedAt || config.value.lastCheckedAt,
    }
  }

  async function initAutoCheck() {
    if (!hasDesktopRuntime() || autoCheckStarted) return
    autoCheckStarted = true
    await ensureProgressListener()
    await loadConfig()
    if (!autoCheckStarted) return

    startupTimer = setTimeout(() => {
      startupTimer = null
      if (config.value?.autoCheck !== false) {
        void checkForUpdate({ silent: true })
      }
    }, AUTO_CHECK_DELAY_MS)

    periodicTimer = setInterval(() => {
      if (config.value?.autoCheck !== false && !installing.value) {
        void checkForUpdate({ silent: true })
      }
    }, AUTO_CHECK_INTERVAL_MS)
  }

  function dispose() {
    if (startupTimer) {
      clearTimeout(startupTimer)
      startupTimer = null
    }
    if (periodicTimer) {
      clearInterval(periodicTimer)
      periodicTimer = null
    }
    if (typeof unlistenProgress === 'function') {
      unlistenProgress()
      unlistenProgress = null
    }
    autoCheckStarted = false
  }

  return {
    config,
    status,
    checking,
    saving,
    installing,
    progress,
    error,
    activeSource,
    hasUnreadUpdate,
    ensureProgressListener,
    loadConfig,
    saveConfig,
    checkForUpdate,
    installUpdate,
    skipVersion,
    applyExternalStatus,
    initAutoCheck,
    dispose,
  }
})
