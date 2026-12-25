import { base64ToUint8Array } from './lib/layout-calc.js'

const BLOB_TTL_MS = 60000
const IDLE_CLOSE_MS = 5000
const activeUrls = new Map()
let activeStreams = 0
let idleTimer = null

function cancelIdleClose() {
  if (idleTimer !== null) {
    clearTimeout(idleTimer)
    idleTimer = null
  }
}

function scheduleIdleClose() {
  cancelIdleClose()
  if (activeUrls.size > 0 || activeStreams > 0) return
  idleTimer = setTimeout(() => {
    idleTimer = null
    if (activeUrls.size === 0 && activeStreams === 0 && typeof window !== 'undefined' && typeof window.close === 'function') {
      window.close()
    }
  }, IDLE_CLOSE_MS)
}

function registerBlobUrl(blob) {
  cancelIdleClose()
  const url = URL.createObjectURL(blob)
  const timer = setTimeout(() => {
    revokeTrackedUrl(url)
  }, BLOB_TTL_MS)
  activeUrls.set(url, timer)
  return url
}

function revokeTrackedUrl(url) {
  if (!url) return
  const timer = activeUrls.get(url)
  if (timer !== undefined) {
    clearTimeout(timer)
    activeUrls.delete(url)
  }
  try {
    URL.revokeObjectURL(url)
  } catch {
    // ignore
  }
  scheduleIdleClose()
}

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (!msg || typeof msg !== 'object') return false

  if (msg.type === 'DOCSY_OFFSCREEN_CREATE_BLOB_URL') {
    try {
      const bytes = base64ToUint8Array(msg.base64)
      const blob = new Blob([bytes], { type: msg.mimeType || 'application/pdf' })
      const url = registerBlobUrl(blob)
      sendResponse({ ok: true, url })
    } catch (err) {
      sendResponse({ ok: false, error: err?.message || String(err) })
    }
    return false
  }

  if (msg.type === 'DOCSY_OFFSCREEN_REVOKE_BLOB_URL') {
    try {
      revokeTrackedUrl(msg.url)
      sendResponse({ ok: true })
    } catch {
      sendResponse({ ok: false })
    }
    return false
  }

  return false
})

chrome.runtime.onConnect?.addListener((port) => {
  if (port.name !== 'docsy-blob-stream') return
  activeStreams += 1
  cancelIdleClose()
  let mimeType = 'application/pdf'
  const parts = []
  let finished = false

  const cleanup = () => {
    if (finished) return
    finished = true
    parts.length = 0
    activeStreams = Math.max(0, activeStreams - 1)
    scheduleIdleClose()
  }

  port.onMessage.addListener((msg) => {
    if (!msg || typeof msg !== 'object') return
    try {
      if (msg.type === 'start') {
        mimeType = msg.mimeType || 'application/pdf'
      } else if (msg.type === 'chunk') {
        parts.push(base64ToUint8Array(msg.data))
      } else if (msg.type === 'end') {
        const blob = new Blob(parts, { type: mimeType })
        const url = registerBlobUrl(blob)
        port.postMessage({ ok: true, url })
        cleanup()
      }
    } catch (err) {
      port.postMessage({ ok: false, error: err?.message || String(err) })
      cleanup()
    }
  })

  port.onDisconnect.addListener(cleanup)
})
