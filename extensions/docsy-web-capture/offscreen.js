import { base64ToUint8Array } from './lib/layout-calc.js'

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (!msg || typeof msg !== 'object') return false

  if (msg.type === 'DOCSY_OFFSCREEN_CREATE_BLOB_URL') {
    try {
      const bytes = base64ToUint8Array(msg.base64)
      const blob = new Blob([bytes], { type: msg.mimeType || 'application/pdf' })
      const url = URL.createObjectURL(blob)
      sendResponse({ ok: true, url })
    } catch (err) {
      sendResponse({ ok: false, error: err?.message || String(err) })
    }
    return false
  }

  if (msg.type === 'DOCSY_OFFSCREEN_REVOKE_BLOB_URL') {
    try {
      if (msg.url) URL.revokeObjectURL(msg.url)
      sendResponse({ ok: true })
    } catch {
      sendResponse({ ok: false })
    }
    return false
  }

  return false
})
