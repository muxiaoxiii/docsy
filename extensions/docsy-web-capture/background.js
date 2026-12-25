import {
  base64ToUint8Array,
  computePrintToPdfParams,
  sanitizeDownloadFilename,
  uint8ArrayToBase64,
} from './lib/layout-calc.js'
import { embedDocsyPdfMetadata, encodeUtf8ToBase64 } from './lib/pdf-metadata.js'

const BRIDGE_PORTS = [17654, 17655, 17656, 17657, 17658, 17659]
const STORAGE_KEY = 'docsyCaptureOptions'

export const DEFAULT_CAPTURE_OPTIONS = {
  mode: 'single', // 'single' | 'paginated'
  paperSize: 'A4',
  landscape: false,
  marginMm: 8,
  scale: 1.0,
  dualPpiPreset: 'balanced', // 'off' | 'balanced' | 'aggressive' | 'placeholder'
  mainOnly: false,
  cleanPage: true,
  loadLazyImages: true,
  removeFixed: true,
  antiSplit: true,
  preserveScreenStyle: true,
  printBackground: true,
  generateDocumentOutline: true,
  headerFooter: false,
  headerLeft: '',
  footerLeft: '',
  watermarkText: '',
  customCss: '',
  docsyAction: 'long-slice', // 'long-slice' | 'merge'
  fallbackDownload: true,
}

let cachedBridge = { checkedAt: 0, info: null }
let offscreenCreating = null

function sendDebuggerCommand(target, method, params = {}) {
  return new Promise((resolve, reject) => {
    chrome.debugger.sendCommand(target, method, params, (result) => {
      const err = chrome.runtime.lastError
      if (err) reject(new Error(err.message))
      else resolve(result)
    })
  })
}

function attachDebugger(target) {
  return new Promise((resolve, reject) => {
    chrome.debugger.attach(target, '1.3', () => {
      const err = chrome.runtime.lastError
      if (err) reject(new Error(err.message))
      else resolve()
    })
  })
}

function detachDebugger(target) {
  return new Promise((resolve) => {
    chrome.debugger.detach(target, () => {
      void chrome.runtime.lastError
      resolve()
    })
  })
}

function isRestrictedUrl(url) {
  if (!url) return true
  return (
    url.startsWith('chrome://') ||
    url.startsWith('chrome-extension://') ||
    url.startsWith('edge://') ||
    url.startsWith('vivaldi://') ||
    url.startsWith('about:') ||
    url.startsWith('devtools://') ||
    url.startsWith('view-source:') ||
    url.startsWith('https://chrome.google.com/webstore') ||
    url.startsWith('https://chromewebstore.google.com')
  )
}

async function loadSavedOptions() {
  try {
    const res = await chrome.storage.local.get(STORAGE_KEY)
    return { ...DEFAULT_CAPTURE_OPTIONS, ...(res?.[STORAGE_KEY] || {}) }
  } catch {
    return { ...DEFAULT_CAPTURE_OPTIONS }
  }
}

async function probeDocsyBridge(force = false) {
  const now = Date.now()
  if (!force && cachedBridge.info && now - cachedBridge.checkedAt < 4000) {
    return cachedBridge.info
  }

  for (const port of BRIDGE_PORTS) {
    const controller = new AbortController()
    const timer = setTimeout(() => controller.abort(), 700)
    try {
      const resp = await fetch(`http://127.0.0.1:${port}/api/health`, {
        method: 'GET',
        signal: controller.signal,
      })
      clearTimeout(timer)
      if (resp.ok) {
        const data = await resp.json()
        if (data?.ok === true && data?.app === 'Docsy') {
          const info = { online: true, port, url: `http://127.0.0.1:${port}`, version: data.version || '' }
          cachedBridge = { checkedAt: Date.now(), info }
          return info
        }
      }
    } catch {
      clearTimeout(timer)
    }
  }

  const offline = { online: false, port: null, url: null, version: '' }
  cachedBridge = { checkedAt: Date.now(), info: offline }
  return offline
}

async function ensureOffscreenDocument() {
  const offscreenUrl = chrome.runtime.getURL('offscreen.html')
  if (typeof chrome.runtime.getContexts === 'function') {
    const contexts = await chrome.runtime.getContexts({
      contextTypes: ['OFFSCREEN_DOCUMENT'],
      documentUrls: [offscreenUrl],
    })
    if (contexts.length > 0) return
  } else if (typeof chrome.offscreen?.hasDocument === 'function') {
    if (await chrome.offscreen.hasDocument()) return
  }

  if (offscreenCreating) {
    await offscreenCreating
    return
  }

  offscreenCreating = chrome.offscreen.createDocument({
    url: 'offscreen.html',
    reasons: ['BLOBS'],
    justification: '创建临时 PDF Blob URL 用于本地浏览器保存',
  })
  try {
    await offscreenCreating
  } finally {
    offscreenCreating = null
  }
}

const STREAM_BLOB_THRESHOLD_BYTES = 24 * 1024 * 1024
const STREAM_CHUNK_BYTES = 4 * 1024 * 1024

function createOffscreenBlobUrlStream(pdfBytes, mimeType) {
  return new Promise((resolve, reject) => {
    const port = chrome.runtime.connect({ name: 'docsy-blob-stream' })
    let settled = false
    const finish = (fn, value) => {
      if (settled) return
      settled = true
      try {
        port.disconnect()
      } catch {
        // ignore
      }
      fn(value)
    }
    port.onMessage.addListener((res) => {
      if (res?.ok && res.url) finish(resolve, res)
      else finish(reject, new Error(res?.error || '创建 PDF 下载链接失败'))
    })
    port.onDisconnect.addListener(() => {
      const err = chrome.runtime.lastError
      finish(reject, new Error(err?.message || 'Offscreen 通道提前断开'))
    })
    try {
      port.postMessage({ type: 'start', mimeType })
      for (let offset = 0; offset < pdfBytes.length; offset += STREAM_CHUNK_BYTES) {
        const slice = pdfBytes.subarray(offset, Math.min(pdfBytes.length, offset + STREAM_CHUNK_BYTES))
        port.postMessage({ type: 'chunk', data: uint8ArrayToBase64(slice) })
      }
      port.postMessage({ type: 'end' })
    } catch (err) {
      finish(reject, err)
    }
  })
}

async function downloadPdfBytes(pdfBytes, filename, saveAs = false) {
  await ensureOffscreenDocument()
  let blobRes
  if (pdfBytes.length > STREAM_BLOB_THRESHOLD_BYTES && typeof chrome.runtime.connect === 'function') {
    blobRes = await createOffscreenBlobUrlStream(pdfBytes, 'application/pdf')
  } else {
    const b64 = uint8ArrayToBase64(pdfBytes)
    blobRes = await chrome.runtime.sendMessage({
      type: 'DOCSY_OFFSCREEN_CREATE_BLOB_URL',
      base64: b64,
      mimeType: 'application/pdf',
    })
  }
  if (!blobRes?.ok || !blobRes.url) {
    throw new Error(blobRes?.error || '创建 PDF 下载链接失败')
  }

  const blobUrl = blobRes.url
  const downloadId = await new Promise((resolve, reject) => {
    chrome.downloads.download(
      {
        url: blobUrl,
        filename,
        saveAs: Boolean(saveAs),
        conflictAction: 'uniquify',
      },
      (id) => {
        const err = chrome.runtime.lastError
        if (err) reject(new Error(err.message))
        else resolve(id)
      },
    )
  })

  // Revoke once download finishes or after safety timeout
  const revoke = () => {
    chrome.runtime.sendMessage({ type: 'DOCSY_OFFSCREEN_REVOKE_BLOB_URL', url: blobUrl }).catch(() => {})
  }
  const listener = (delta) => {
    if (delta.id === downloadId && (delta.state?.current === 'complete' || delta.state?.current === 'interrupted')) {
      chrome.downloads.onChanged.removeListener(listener)
      setTimeout(revoke, 1500)
    }
  }
  chrome.downloads.onChanged.addListener(listener)
  setTimeout(() => {
    chrome.downloads.onChanged.removeListener(listener)
    revoke()
  }, 45000)

  return downloadId
}

const MAX_REMOTE_IMAGE_BYTES = 20 * 1024 * 1024

function isDisallowedPrivateHost(hostname) {
  const host = String(hostname || '').trim().toLowerCase().replace(/^\[|\]$/g, '').replace(/\.+$/, '')
  if (!host) return true
  if (host.includes(':')) {
    if (
      host === '::' ||
      host === '::1' ||
      /^0*(?::0*){6}:0*[01]$/.test(host) ||
      host.startsWith('::ffff:') ||
      /^0*(?::0*){4}:ffff:/.test(host) ||
      /^fe[89ab][0-9a-f]:/.test(host) ||
      /^f[cd][0-9a-f]{2}:/.test(host)
    ) {
      return true
    }
    return false
  }
  if (
    host === 'localhost' ||
    host.endsWith('.localhost') ||
    host.endsWith('.local') ||
    host.endsWith('.internal') ||
    !host.includes('.')
  ) {
    return true
  }
  const m = host.match(/^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/)
  if (m) {
    const [a, b] = [Number(m[1]), Number(m[2])]
    if (a === 0 || a === 10 || a === 127 || a >= 224) return true
    if (a === 169 && b === 254) return true
    if (a === 192 && b === 168) return true
    if (a === 172 && b >= 16 && b <= 31) return true
    if (a === 100 && b >= 64 && b <= 127) return true
  }
  return false
}

async function downsampleRemoteImage(url, targetWidth, targetHeight, quality) {
  let parsed
  try {
    parsed = new URL(url)
  } catch {
    return { ok: false, error: '无效图片地址' }
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    return { ok: false, error: '仅支持 HTTP(S) 图片' }
  }
  if (isDisallowedPrivateHost(parsed.hostname)) {
    return { ok: false, error: '禁止降采样内网或本机地址图片' }
  }

  const controller = new AbortController()
  const timer = setTimeout(() => controller.abort(), 2500)
  let bitmap = null
  try {
    // Never send user cookies/credentials and disallow redirects when fetching cross-origin
    // images that will be written back into the host page DOM (prevents SOP leakage & redirect SSRF).
    const resp = await fetch(parsed.href, {
      signal: controller.signal,
      credentials: 'omit',
      redirect: 'error',
    })
    clearTimeout(timer)
    if (!resp.ok) return { ok: false, error: `HTTP ${resp.status}` }
    const contentLength = Number.parseInt(resp.headers?.get?.('content-length') || '', 10)
    if (Number.isFinite(contentLength) && contentLength > MAX_REMOTE_IMAGE_BYTES) {
      return { ok: false, error: '图片体积超过 20 MB 限制' }
    }
    const blob = await resp.blob()
    if (blob.size > MAX_REMOTE_IMAGE_BYTES) {
      return { ok: false, error: '图片体积超过 20 MB 限制' }
    }
    bitmap = await createImageBitmap(blob)
    const w = Math.max(16, Math.min(bitmap.width || targetWidth, Math.round(targetWidth || 240)))
    const h = Math.max(16, Math.min(bitmap.height || targetHeight, Math.round(targetHeight || 240)))
    const canvas = new OffscreenCanvas(w, h)
    const ctx = canvas.getContext('2d')
    if (!ctx) return { ok: false, error: '无法创建 OffscreenCanvas 上下文' }
    ctx.fillStyle = '#ffffff'
    ctx.fillRect(0, 0, w, h)
    ctx.drawImage(bitmap, 0, 0, w, h)
    const outBlob = await canvas.convertToBlob({ type: 'image/jpeg', quality: quality || 0.5 })
    const buf = new Uint8Array(await outBlob.arrayBuffer())
    return { ok: true, dataUrl: `data:image/jpeg;base64,${uint8ArrayToBase64(buf)}` }
  } catch (err) {
    clearTimeout(timer)
    return { ok: false, error: err?.message || String(err) }
  } finally {
    if (bitmap && typeof bitmap.close === 'function') {
      try {
        bitmap.close()
      } catch {
        // ignore
      }
    }
  }
}

async function ensureCaptureEngineInjected(tabId) {
  await chrome.scripting.executeScript({
    target: { tabId },
    files: ['content/capture-engine.js'],
  })
}

async function sendToDocsyBridge(port, pdfBytes, meta, docsyAction = 'long-slice') {
  const filename = sanitizeDownloadFilename(meta.title, meta.url, '.pdf').slice(0, 180)
  const metaPayload = {
    title: String(meta.title || '').slice(0, 300),
    url: String(meta.url || '').slice(0, 2048),
    capturedAt: meta.capturedAt || new Date().toISOString(),
    filename,
    action: ['crop', 'merge'].includes(docsyAction) ? docsyAction : 'long-slice',
    headingsCount: Array.isArray(meta.headings) ? meta.headings.length : 0,
  }
  const controller = new AbortController()
  const timer = setTimeout(() => controller.abort(), 30000)
  let resp
  try {
    resp = await fetch(`http://127.0.0.1:${port}/api/capture`, {
      method: 'POST',
      signal: controller.signal,
      headers: {
        'Content-Type': 'application/pdf',
        'X-Docsy-Capture': '1',
        'X-Docsy-Meta': encodeUtf8ToBase64(JSON.stringify(metaPayload)),
      },
      body: pdfBytes,
    })
  } finally {
    clearTimeout(timer)
  }
  const text = await resp.text()
  let parsed = null
  try {
    parsed = JSON.parse(text)
  } catch {
    parsed = null
  }
  if (!resp.ok || !parsed?.ok) {
    throw new Error(parsed?.error || `Docsy 接收失败（HTTP ${resp.status}）`)
  }
  return { ...parsed, filename }
}

async function captureTab(tabId, rawOptions = {}, delivery = 'download') {
  const options = { ...DEFAULT_CAPTURE_OPTIONS, ...rawOptions }
  const tab = await chrome.tabs.get(tabId)
  if (!tab || isRestrictedUrl(tab.url)) {
    throw new Error('当前页面为浏览器受保护系统页面或扩展商店，不支持脚本采集')
  }

  await ensureCaptureEngineInjected(tabId)

  const target = { tabId }
  let attached = false
  let preparationStarted = false
  let cleanedUp = false
  const cleanupPage = async () => {
    if (cleanedUp) return
    cleanedUp = true
    if (preparationStarted) {
      await chrome.tabs.sendMessage(tabId, { type: 'DOCSY_RESTORE_CAPTURE' }).catch(() => {})
    }
    if (attached) {
      try {
        await sendDebuggerCommand(target, 'Emulation.setEmulatedMedia', { media: '' })
      } catch {
        // ignore
      }
      await detachDebugger(target)
      attached = false
    }
  }

  try {
    await attachDebugger(target)
    attached = true

    await sendDebuggerCommand(target, 'Emulation.setEmulatedMedia', {
      media: options.preserveScreenStyle !== false ? 'screen' : 'print',
    })

    preparationStarted = true
    const prep = await chrome.tabs.sendMessage(tabId, {
      type: 'DOCSY_PREPARE_CAPTURE',
      options,
    })
    if (!prep?.ok) {
      throw new Error(prep?.error || '页面预处理失败')
    }

    const nowText = new Date().toLocaleDateString('zh-CN')
    const { printParams, meta: layoutMeta } = computePrintToPdfParams({
      ...options,
      contentWidthPx: prep.contentWidthPx,
      contentHeightPx: prep.contentHeightPx,
      title: prep.title || tab.title || '',
      url: prep.url || tab.url || '',
      dateText: nowText,
    })

    let pdfResult
    try {
      pdfResult = await sendDebuggerCommand(target, 'Page.printToPDF', printParams)
    } catch (firstErr) {
      // 某些精简 Chromium/Vivaldi 内核不支持 generateDocumentOutline 参数，降级重试
      if (printParams.generateDocumentOutline) {
        const retryParams = { ...printParams }
        delete retryParams.generateDocumentOutline
        pdfResult = await sendDebuggerCommand(target, 'Page.printToPDF', retryParams)
      } else {
        throw firstErr
      }
    }

    // Restore DOM & detach debugger immediately after printing so save dialogs or upload latency
    // never leave the page modified or the Chrome debugging banner stuck open.
    await cleanupPage()

    if (!pdfResult?.data) {
      throw new Error('Chromium 未返回 PDF 数据')
    }

    const rawBytes = base64ToUint8Array(pdfResult.data)
    const meta = {
      title: prep.title || tab.title || '',
      url: prep.url || tab.url || '',
      capturedAt: prep.capturedAt || new Date().toISOString(),
      headings: prep.headings || [],
      dualPpiPreset: options.dualPpiPreset || 'off',
    }
    const finalBytes = embedDocsyPdfMetadata(rawBytes, meta)
    const filename = sanitizeDownloadFilename(meta.title, meta.url, '.pdf')

    if (delivery === 'docsy') {
      const bridge = await probeDocsyBridge(true)
      if (bridge.online) {
        try {
          const uploaded = await sendToDocsyBridge(bridge.port, finalBytes, meta, options.docsyAction)
          return {
            ok: true,
            deliveredVia: 'docsy',
            filename: uploaded.filename,
            path: uploaded.path,
            sizeBytes: finalBytes.length,
            dualPpiStats: prep.dualPpiStats,
            layoutMeta,
          }
        } catch (bridgeErr) {
          if (options.fallbackDownload === false) {
            throw bridgeErr
          }
          await downloadPdfBytes(finalBytes, filename, false)
          return {
            ok: true,
            deliveredVia: 'download-fallback',
            bridgeError: bridgeErr?.message || String(bridgeErr),
            filename,
            sizeBytes: finalBytes.length,
            dualPpiStats: prep.dualPpiStats,
            layoutMeta,
          }
        }
      }
      if (options.fallbackDownload === false) {
        throw new Error('未检测到运行中的 Docsy 桌面端，请先启动 Docsy')
      }
      await downloadPdfBytes(finalBytes, filename, false)
      return {
        ok: true,
        deliveredVia: 'download-fallback',
        filename,
        sizeBytes: finalBytes.length,
        dualPpiStats: prep.dualPpiStats,
        layoutMeta,
      }
    }

    await downloadPdfBytes(finalBytes, filename, delivery === 'saveAs')
    return {
      ok: true,
      deliveredVia: 'download',
      filename,
      sizeBytes: finalBytes.length,
      dualPpiStats: prep.dualPpiStats,
      layoutMeta,
    }
  } finally {
    await cleanupPage()
  }
}

async function getActiveTab() {
  const tabs = await chrome.tabs.query({ active: true, lastFocusedWindow: true })
  return tabs[0] || null
}

async function toggleAnnotatorOnTab(tabId, force = null) {
  const tab = await chrome.tabs.get(tabId)
  if (!tab || isRestrictedUrl(tab.url)) {
    throw new Error('当前页面不支持区域标注（浏览器系统页面或扩展商店）')
  }
  await ensureCaptureEngineInjected(tabId)
  return chrome.tabs.sendMessage(tabId, { type: 'DOCSY_TOGGLE_ANNOTATOR', force })
}

async function handleBatchCapture(tabIds, options, delivery = 'download') {
  if (delivery === 'docsy' && options.docsyAction === 'crop' && tabIds.length > 1) {
    throw new Error('精确裁剪一次接收一份 PDF。请只选一个标签页，或将交接方式改为长页切片或合并。')
  }
  const results = []
  for (let i = 0; i < tabIds.length; i++) {
    const tabId = tabIds[i]
    let tabTitle = ''
    try {
      const tab = await chrome.tabs.get(tabId)
      tabTitle = tab?.title || tab?.url || `#${tabId}`
      const res = await captureTab(tabId, options, delivery)
      results.push({ tabId, title: tabTitle, ...res })
    } catch (err) {
      results.push({ tabId, title: tabTitle || `#${tabId}`, ok: false, error: err?.message || String(err) })
    }
    chrome.runtime
      .sendMessage({
        type: 'DOCSY_BATCH_PROGRESS',
        completed: i + 1,
        total: tabIds.length,
        lastResult: results[results.length - 1],
      })
      .catch(() => {})
  }
  return { ok: true, results }
}

function setupContextMenus() {
  if (!chrome.contextMenus) return
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: 'docsy-capture-page',
      title: '采集当前网页并保存 PDF',
      contexts: ['page', 'selection', 'image'],
    })
    chrome.contextMenus.create({
      id: 'docsy-toggle-annotator',
      title: '打开 Docsy 双 PPI 区域标注工具',
      contexts: ['page', 'image'],
    })
  })
}

chrome.runtime.onInstalled.addListener(() => {
  setupContextMenus()
})

chrome.contextMenus?.onClicked.addListener(async (info, tab) => {
  if (!tab?.id) return
  try {
    if (info.menuItemId === 'docsy-toggle-annotator') {
      await toggleAnnotatorOnTab(tab.id)
    } else if (info.menuItemId === 'docsy-capture-page') {
      const opts = await loadSavedOptions()
      await captureTab(tab.id, opts)
    }
  } catch (err) {
    console.warn('[Docsy Capture] context menu action failed:', err)
  }
})

chrome.commands?.onCommand.addListener(async (command) => {
  const tab = await getActiveTab()
  if (!tab?.id) return
  try {
    if (command === 'toggle-annotator') {
      await toggleAnnotatorOnTab(tab.id)
    } else if (command === 'capture-to-docsy') {
      const opts = await loadSavedOptions()
      await captureTab(tab.id, opts)
    }
  } catch (err) {
    console.warn('[Docsy Capture] command failed:', err)
  }
})

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  if (!msg || typeof msg !== 'object') return false

  if (msg.type === 'DOCSY_HEALTH_CHECK') {
    probeDocsyBridge(Boolean(msg.force))
      .then(sendResponse)
      .catch(() => sendResponse({ online: false }))
    return true
  }

  if (msg.type === 'DOCSY_DOWNSAMPLE_IMAGE') {
    downsampleRemoteImage(msg.url, msg.targetWidth, msg.targetHeight, msg.quality)
      .then(sendResponse)
      .catch((err) => sendResponse({ ok: false, error: err?.message || String(err) }))
    return true
  }

  if (msg.type === 'DOCSY_TOGGLE_ANNOTATOR_ACTIVE') {
    ;(async () => {
      const tabId = msg.tabId || (await getActiveTab())?.id
      if (!tabId) throw new Error('未找到活动标签页')
      return toggleAnnotatorOnTab(tabId, msg.force || null)
    })()
      .then(sendResponse)
      .catch((err) => sendResponse({ ok: false, error: err?.message || String(err) }))
    return true
  }

  if (msg.type === 'DOCSY_GET_TAB_STATE') {
    ;(async () => {
      const tabId = msg.tabId || (await getActiveTab())?.id
      if (!tabId) return { ok: false, restricted: true }
      const tab = await chrome.tabs.get(tabId)
      if (!tab || isRestrictedUrl(tab.url)) {
        return { ok: true, restricted: true, url: tab?.url || '', title: tab?.title || '' }
      }
      try {
        await ensureCaptureEngineInjected(tabId)
        const state = await chrome.tabs.sendMessage(tabId, { type: 'DOCSY_PING' })
        return { ok: true, restricted: false, url: tab.url, title: tab.title, ...state }
      } catch (err) {
        return { ok: true, restricted: true, url: tab.url, title: tab.title, error: err?.message }
      }
    })()
      .then(sendResponse)
      .catch((err) => sendResponse({ ok: false, error: err?.message || String(err) }))
    return true
  }

  if (msg.type === 'DOCSY_CAPTURE_TAB') {
    ;(async () => {
      const tabId = msg.tabId || (await getActiveTab())?.id
      if (!tabId) throw new Error('未找到活动标签页')
      return captureTab(tabId, msg.options || {}, msg.delivery)
    })()
      .then(sendResponse)
      .catch((err) => sendResponse({ ok: false, error: err?.message || String(err) }))
    return true
  }

  if (msg.type === 'DOCSY_ANNOTATOR_TRIGGER_CAPTURE') {
    const tabId = sender?.tab?.id
    if (!tabId) {
      sendResponse({ ok: false, error: '未找到发起标签页' })
      return false
    }
    loadSavedOptions()
      .then((opts) => captureTab(tabId, opts))
      .then((res) => sendResponse(res))
      .catch((err) => {
        console.warn('[Docsy Capture] annotator trigger failed:', err)
        sendResponse({ ok: false, error: err?.message || String(err) })
      })
    return true
  }

  if (msg.type === 'DOCSY_BATCH_CAPTURE') {
    handleBatchCapture(msg.tabIds || [], msg.options || {}, msg.delivery)
      .then(sendResponse)
      .catch((err) => sendResponse({ ok: false, error: err?.message || String(err) }))
    return true
  }

  return false
})
