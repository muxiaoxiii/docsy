const STORAGE_KEY = 'docsyCaptureOptions'

const DEFAULT_OPTIONS = {
  mode: 'single',
  paperSize: 'A4',
  landscape: false,
  marginMm: 8,
  scale: 1.0,
  dualPpiPreset: 'balanced',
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
  docsyAction: 'long-slice',
  fallbackDownload: true,
}

let currentTab = null
let allCapturableTabs = []
let busy = false

const $ = (id) => document.getElementById(id)

function setStatus(bannerId, message, kind = 'info') {
  const el = $(bannerId)
  if (!el) return
  if (!message) {
    el.className = 'status-banner hidden'
    el.textContent = ''
    return
  }
  el.className = `status-banner ${kind}`
  el.textContent = message
}

function readFormOptions() {
  const activeMode = document.querySelector('#modeSegment .seg-btn.active')?.dataset.mode || 'single'
  const rawScale = activeMode === 'paginated' ? $('scalePaginated').value : $('scaleSingle').value
  const scale = Math.min(1.5, Math.max(0.5, (Number(rawScale) || 100) / 100))

  return {
    mode: activeMode,
    paperSize: $('paperSize').value || 'A4',
    landscape: $('landscape').value === 'true',
    marginMm: Math.min(40, Math.max(0, Number($('marginMm').value) || 0)),
    scale: Number(scale.toFixed(2)),
    dualPpiPreset: $('dualPpiPreset').value || 'balanced',
    mainOnly: $('mainOnly').checked,
    cleanPage: $('cleanPage').checked,
    loadLazyImages: $('loadLazyImages').checked,
    removeFixed: $('removeFixed').checked,
    antiSplit: $('antiSplit').checked,
    preserveScreenStyle: $('preserveScreenStyle').checked,
    printBackground: $('printBackground').checked,
    generateDocumentOutline: $('generateDocumentOutline').checked,
    headerFooter: $('headerFooter').checked,
    headerLeft: $('headerLeft').value || '',
    footerLeft: $('footerLeft').value || '',
    watermarkText: $('watermarkText').value || '',
    customCss: $('customCss').value || '',
    docsyAction: $('docsyAction').value || 'long-slice',
    fallbackDownload: $('fallbackDownload').checked,
  }
}

function applyOptionsToForm(opts) {
  const merged = { ...DEFAULT_OPTIONS, ...opts }
  document.querySelectorAll('#modeSegment .seg-btn').forEach((btn) => {
    btn.classList.toggle('active', btn.dataset.mode === merged.mode)
  })
  const isPaginated = merged.mode === 'paginated'
  $('paginatedOptions').classList.toggle('hidden', !isPaginated)
  $('singleScaleRow').classList.toggle('hidden', isPaginated)

  $('paperSize').value = merged.paperSize
  $('landscape').value = String(Boolean(merged.landscape))
  $('marginMm').value = String(merged.marginMm)
  const pct = String(Math.round((Number(merged.scale) || 1) * 100))
  $('scalePaginated').value = pct
  $('scaleSingle').value = pct
  $('dualPpiPreset').value = merged.dualPpiPreset
  $('mainOnly').checked = Boolean(merged.mainOnly)
  $('cleanPage').checked = Boolean(merged.cleanPage)
  $('loadLazyImages').checked = Boolean(merged.loadLazyImages)
  $('removeFixed').checked = Boolean(merged.removeFixed)
  $('antiSplit').checked = Boolean(merged.antiSplit)
  $('preserveScreenStyle').checked = Boolean(merged.preserveScreenStyle)
  $('printBackground').checked = Boolean(merged.printBackground)
  $('generateDocumentOutline').checked = Boolean(merged.generateDocumentOutline)
  $('headerFooter').checked = Boolean(merged.headerFooter)
  $('hfCustomRow').classList.toggle('hidden', !merged.headerFooter)
  $('headerLeft').value = merged.headerLeft || ''
  $('footerLeft').value = merged.footerLeft || ''
  $('watermarkText').value = merged.watermarkText || ''
  $('customCss').value = merged.customCss || ''
  $('docsyAction').value = merged.docsyAction || 'long-slice'
  $('fallbackDownload').checked = merged.fallbackDownload !== false
}

async function saveOptions() {
  const opts = readFormOptions()
  await chrome.storage.local.set({ [STORAGE_KEY]: opts })
  return opts
}

async function refreshBridgeStatus(force = false) {
  const badge = $('bridgeBadge')
  const label = $('bridgeLabel')
  try {
    const res = await chrome.runtime.sendMessage({ type: 'DOCSY_HEALTH_CHECK', force })
    if (res?.online) {
      badge.className = 'bridge-badge online'
      label.textContent = 'Docsy 已连接'
    } else {
      badge.className = 'bridge-badge offline'
      label.textContent = 'Docsy 未连接'
    }
  } catch {
    badge.className = 'bridge-badge offline'
    label.textContent = 'Docsy 未连接'
  }
}

async function refreshActiveTabState() {
  const tabs = await chrome.tabs.query({ active: true, currentWindow: true })
  currentTab = tabs[0] || null
  if (!currentTab) return

  $('pageTitle').textContent = currentTab.title || '无标题网页'
  $('pageUrl').textContent = currentTab.url || ''

  const state = await chrome.runtime.sendMessage({ type: 'DOCSY_GET_TAB_STATE', tabId: currentTab.id })
  if (state?.restricted) {
    $('zoneSummary').textContent = '当前为受保护系统页，不支持采集与区域标注'
    $('btnAnnotator').disabled = true
    $('btnCaptureDocsy').disabled = true
    $('btnCaptureDownload').disabled = true
    return
  }

  $('btnAnnotator').disabled = false
  $('btnCaptureDocsy').disabled = false
  $('btnCaptureDownload').disabled = false
  const z = state?.zoneCounts || { main: 0, lowPpi: 0, hide: 0 }
  $('zoneSummary').textContent = `正文标注: ${z.main} · 外围降质: ${z.lowPpi} · 隐藏: ${z.hide}`
}

function setCaptureBusy(flag) {
  busy = flag
  $('btnCaptureDocsy').disabled = flag
  $('btnCaptureDownload').disabled = flag
  $('btnBatchToDocsy').disabled = flag
  $('btnBatchDownload').disabled = flag
  $('btnAnnotator').disabled = flag
}

async function runSingleCapture(delivery) {
  if (busy || !currentTab?.id) return
  const options = await saveOptions()
  setCaptureBusy(true)
  setStatus('statusBanner', '正在处理懒加载与双 PPI 图像，生成矢量 PDF…', 'info')
  try {
    const res = await chrome.runtime.sendMessage({
      type: 'DOCSY_CAPTURE_TAB',
      tabId: currentTab.id,
      options,
      delivery,
    })
    if (!res?.ok) {
      setStatus('statusBanner', res?.error || '采集失败', 'error')
      return
    }
    const kb = Math.max(1, Math.round((res.sizeBytes || 0) / 1024))
    const ppi = res.dualPpiStats
      ? ` · 正文原图保护 ${res.dualPpiStats.mainProtectedCount} 张，外围降采 ${res.dualPpiStats.lowPpiConvertedCount} 张`
      : ''
    const clip = res.layoutMeta?.clippedWarning ? ' · 超过单页尺寸上限，请核对完整性或改用标准分页' : ''
    if (res.deliveredVia === 'docsy') {
      setStatus('statusBanner', `已发送到 Docsy (${kb} KB)${ppi}${clip}`, 'info')
    } else if (res.deliveredVia === 'download-fallback') {
      setStatus('statusBanner', `Docsy 未连接，已保存本地文件：${res.filename} (${kb} KB)${ppi}${clip}`, 'warn')
    } else {
      setStatus('statusBanner', `已保存本地文件：${res.filename} (${kb} KB)${ppi}${clip}`, 'info')
    }
  } catch (err) {
    setStatus('statusBanner', err?.message || String(err), 'error')
  } finally {
    setCaptureBusy(false)
  }
}

async function loadBatchTabs() {
  const tabs = await chrome.tabs.query({ currentWindow: true })
  allCapturableTabs = tabs.filter((t) => /^https?:/i.test(t.url || ''))
  const listEl = $('batchTabList')
  if (!allCapturableTabs.length) {
    listEl.innerHTML = '<div class="empty-hint">当前窗口没有可采集的 HTTP/HTTPS 网页标签</div>'
    updateBatchSelectedCount()
    return
  }

  listEl.innerHTML = ''
  for (const tab of allCapturableTabs) {
    const row = document.createElement('label')
    row.className = 'tab-item'

    const chk = document.createElement('input')
    chk.type = 'checkbox'
    chk.value = String(tab.id)
    chk.dataset.url = tab.url || ''
    chk.checked = tab.active
    chk.addEventListener('change', updateBatchSelectedCount)

    const textWrap = document.createElement('div')
    textWrap.className = 'tab-item-text'
    const titleEl = document.createElement('div')
    titleEl.className = 'tab-item-title'
    titleEl.textContent = tab.title || '无标题'
    const urlEl = document.createElement('div')
    urlEl.className = 'tab-item-url'
    urlEl.textContent = tab.url || ''
    textWrap.appendChild(titleEl)
    textWrap.appendChild(urlEl)

    row.appendChild(chk)
    row.appendChild(textWrap)
    listEl.appendChild(row)
  }
  updateBatchSelectedCount()
}

function updateBatchSelectedCount() {
  const checked = document.querySelectorAll('#batchTabList input[type="checkbox"]:checked')
  $('batchCountLabel').textContent = `已选 ${checked.length} 个`
}

async function runBatchCapture(delivery) {
  if (busy) return
  const tabIds = Array.from(document.querySelectorAll('#batchTabList input[type="checkbox"]:checked')).map((c) =>
    Number(c.value),
  )
  if (!tabIds.length) {
    setStatus('batchStatusBanner', '请先至少勾选一个网页标签页', 'warn')
    return
  }
  const options = await saveOptions()
  setCaptureBusy(true)
  setStatus('batchStatusBanner', `正在顺序采集 ${tabIds.length} 个标签页，请勿关闭窗口…`, 'info')
  try {
    const res = await chrome.runtime.sendMessage({
      type: 'DOCSY_BATCH_CAPTURE',
      tabIds,
      options,
      delivery,
    })
    if (!res?.ok) {
      setStatus('batchStatusBanner', res?.error || '批量采集失败', 'error')
      return
    }
    const results = res?.results || []
    const okCount = results.filter((r) => r.ok).length
    const failCount = results.length - okCount
    setStatus(
      'batchStatusBanner',
      failCount === 0
        ? `批量完成：全部 ${okCount} 个标签页已导出。`
        : `批量完成：成功 ${okCount} 个，失败 ${failCount} 个（${results.find((r) => !r.ok)?.error || ''}）。`,
      failCount ? 'warn' : 'info',
    )
  } catch (err) {
    setStatus('batchStatusBanner', err?.message || String(err), 'error')
  } finally {
    setCaptureBusy(false)
  }
}

function bindEvents() {
  document.querySelectorAll('.tab-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      document.querySelectorAll('.tab-btn').forEach((b) => b.classList.remove('active'))
      document.querySelectorAll('.tab-panel').forEach((p) => p.classList.remove('active'))
      btn.classList.add('active')
      $(`panel-${btn.dataset.tab}`)?.classList.add('active')
      if (btn.dataset.tab === 'batch') void loadBatchTabs()
    })
  })

  $('bridgeBadge').addEventListener('click', () => refreshBridgeStatus(true))

  document.querySelectorAll('#modeSegment .seg-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      document.querySelectorAll('#modeSegment .seg-btn').forEach((b) => b.classList.remove('active'))
      btn.classList.add('active')
      const isPaginated = btn.dataset.mode === 'paginated'
      $('paginatedOptions').classList.toggle('hidden', !isPaginated)
      $('singleScaleRow').classList.toggle('hidden', isPaginated)
      void saveOptions()
    })
  })

  $('headerFooter').addEventListener('change', () => {
    $('hfCustomRow').classList.toggle('hidden', !$('headerFooter').checked)
    void saveOptions()
  })

  const autoSaveIds = [
    'paperSize',
    'landscape',
    'marginMm',
    'scalePaginated',
    'scaleSingle',
    'dualPpiPreset',
    'mainOnly',
    'cleanPage',
    'loadLazyImages',
    'removeFixed',
    'antiSplit',
    'preserveScreenStyle',
    'printBackground',
    'generateDocumentOutline',
    'headerLeft',
    'footerLeft',
    'watermarkText',
    'customCss',
    'docsyAction',
    'fallbackDownload',
  ]
  for (const id of autoSaveIds) {
    $(id)?.addEventListener('change', () => void saveOptions())
  }

  $('btnAnnotator').addEventListener('click', async () => {
    if (!currentTab?.id) return
    await chrome.runtime.sendMessage({ type: 'DOCSY_TOGGLE_ANNOTATOR_ACTIVE', tabId: currentTab.id, force: 'open' })
    window.close()
  })

  $('btnCaptureDocsy').addEventListener('click', () => void runSingleCapture('docsy'))
  $('btnCaptureDownload').addEventListener('click', () => void runSingleCapture('download'))

  $('btnBatchSelectAll').addEventListener('click', () => {
    document.querySelectorAll('#batchTabList input[type="checkbox"]').forEach((c) => {
      c.checked = true
    })
    updateBatchSelectedCount()
  })

  $('btnBatchSelectNone').addEventListener('click', () => {
    document.querySelectorAll('#batchTabList input[type="checkbox"]').forEach((c) => {
      c.checked = false
    })
    updateBatchSelectedCount()
  })

  $('btnBatchSameHost').addEventListener('click', () => {
    let host = ''
    try {
      host = currentTab?.url ? new URL(currentTab.url).hostname : ''
    } catch {
      host = ''
    }
    document.querySelectorAll('#batchTabList input[type="checkbox"]').forEach((c) => {
      try {
        c.checked = Boolean(host && new URL(c.dataset.url).hostname === host)
      } catch {
        c.checked = false
      }
    })
    updateBatchSelectedCount()
  })

  $('btnBatchToDocsy').addEventListener('click', () => void runBatchCapture('docsy'))
  $('btnBatchDownload').addEventListener('click', () => void runBatchCapture('download'))

  chrome.runtime.onMessage.addListener((msg) => {
    if (msg?.type === 'DOCSY_BATCH_PROGRESS') {
      const tag = msg.lastResult?.ok ? '完成' : '失败'
      setStatus(
        'batchStatusBanner',
        `进度 ${msg.completed}/${msg.total}：${msg.lastResult?.title || ''}（${tag}）`,
        'info',
      )
    }
  })
}

async function init() {
  bindEvents()
  try {
    const stored = await chrome.storage.local.get(STORAGE_KEY)
    applyOptionsToForm(stored?.[STORAGE_KEY] || {})
  } catch {
    applyOptionsToForm({})
  }
  await refreshActiveTabState()
}

void init()
