import { computed, getCurrentInstance, onUnmounted, ref, watch } from 'vue'
import { listenDesktop as listen } from '../../../core/desktopRuntime.js'

/**
 * Centralizes all Evidence PDF Workbench busy flags, Tauri progress event listening,
 * and panel ResizeObserver lifecycle with safe unmount cleanup.
 */
export function useEvidenceBusyState({ getMergedBatchBusy = () => false } = {}) {
  const importingEvidence = ref(false)
  const checkingOverlayPages = ref(false)
  const overlaying = ref(false)
  const deepDetecting = ref(false)
  const detectingAllHeaderFooter = ref(false)
  const clearingBookmarks = ref(false)
  const exportingCatalog = ref(false)
  const quickCleanupRunning = ref(false)

  const overlayProgressText = ref('')
  const overlayProgressLabel = ref('')

  let overlayProgressTimer = null
  let unlistenEvidenceProgress = null
  let panelResizeObserver = null
  let panelResizeRaf = 0
  let disposed = false

  const isWorkbenchBusy = computed(
    () =>
      importingEvidence.value ||
      checkingOverlayPages.value ||
      overlaying.value ||
      deepDetecting.value ||
      detectingAllHeaderFooter.value ||
      clearingBookmarks.value ||
      exportingCatalog.value ||
      quickCleanupRunning.value ||
      Boolean(getMergedBatchBusy()),
  )

  function stopOverlayProgressTimer() {
    if (overlayProgressTimer) {
      window.clearInterval(overlayProgressTimer)
      overlayProgressTimer = null
    }
  }

  function startOverlayProgressTimer(startTime = Date.now()) {
    stopOverlayProgressTimer()
    overlayProgressLabel.value = ''
    overlayProgressText.value = '正在准备…  0:00'
    overlayProgressTimer = window.setInterval(() => {
      const elapsed = Math.floor((Date.now() - startTime) / 1000)
      const m = Math.floor(elapsed / 60)
      const s = String(elapsed % 60).padStart(2, '0')
      overlayProgressText.value = `${overlayProgressLabel.value || '正在处理…'}  ${m}:${s}`
    }, 1000)
  }

  function setProgressLabel(label) {
    overlayProgressLabel.value = label
    if (!overlayProgressTimer) overlayProgressText.value = label
  }

  watch(overlaying, (active) => {
    if (active) return
    overlayProgressLabel.value = ''
    overlayProgressText.value = ''
    stopOverlayProgressTimer()
  })

  function initProgressListener() {
    listen('docsy-operation-progress', (event) => {
      if (!overlaying.value) return
      const opId = String(event.payload?.operationId || '')
      if (!opId.startsWith('apply_evidence_pdf_rules:')) return
      const label = event.payload?.label
      if (!label) return
      setProgressLabel(label)
    })
      .then((unlisten) => {
        if (disposed) {
          unlisten()
        } else {
          unlistenEvidenceProgress = unlisten
        }
      })
      .catch(() => {})
  }

  function observePanelResize(panelEl, onResize) {
    if (!panelEl || typeof window === 'undefined' || typeof window.ResizeObserver === 'undefined') return
    if (panelResizeObserver) {
      panelResizeObserver.disconnect()
      panelResizeObserver = null
    }
    panelResizeObserver = new window.ResizeObserver(() => {
      if (panelResizeRaf) window.cancelAnimationFrame(panelResizeRaf)
      panelResizeRaf = window.requestAnimationFrame(() => {
        panelResizeRaf = 0
        onResize(panelEl)
      })
    })
    panelResizeObserver.observe(panelEl)
  }

  function disposeBusyState() {
    disposed = true
    if (panelResizeRaf) {
      window.cancelAnimationFrame(panelResizeRaf)
      panelResizeRaf = 0
    }
    if (panelResizeObserver) {
      panelResizeObserver.disconnect()
      panelResizeObserver = null
    }
    if (unlistenEvidenceProgress) {
      unlistenEvidenceProgress()
      unlistenEvidenceProgress = null
    }
    stopOverlayProgressTimer()
  }

  if (getCurrentInstance()) {
    onUnmounted(disposeBusyState)
  }

  return {
    importingEvidence,
    checkingOverlayPages,
    overlaying,
    deepDetecting,
    detectingAllHeaderFooter,
    clearingBookmarks,
    exportingCatalog,
    quickCleanupRunning,
    overlayProgressText,
    overlayProgressLabel,
    isWorkbenchBusy,
    evidenceListBusy: isWorkbenchBusy,
    startOverlayProgressTimer,
    stopOverlayProgressTimer,
    setProgressLabel,
    initProgressListener,
    observePanelResize,
    disposeBusyState,
  }
}
