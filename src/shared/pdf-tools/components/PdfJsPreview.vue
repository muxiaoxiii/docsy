<template>
  <div class="pdfjs-preview" :class="{ 'is-compact': compact }">
    <div v-if="errorText" class="preview-error">{{ errorText }}</div>
    <div v-else-if="!filePath" class="preview-empty">请选择 PDF 文件后生成预览</div>
    <div v-else class="preview-stage">
      <div class="page-preview" :style="frameStyle" :aria-busy="loading">
        <img v-if="imageDataUrl" :src="imageDataUrl" class="pdf-image" alt="PDF 页面预览" />
        <canvas v-else ref="canvasRef" class="pdf-canvas" />
        <div v-show="!loading" class="docsy-overlay">
          <slot :page-info="pageInfo" />
        </div>
        <div v-if="loading" class="preview-loading" role="status">正在加载 PDF 第 {{ page }} 页…</div>
      </div>
    </div>
  </div>
</template>

<script setup>
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import pdfWorkerUrl from 'pdfjs-dist/build/pdf.worker.mjs?url'
import { pdfPreviewCache } from '../pdfPreviewCache.js'
import { DESKTOP_ONLY_MESSAGE, hasDesktopRuntime } from '../../../core/desktopRuntime.js'
import { tauriCallQuiet } from '../../../core/tauriBridge.js'

const props = defineProps({
  filePath: { type: String, default: '' },
  page: { type: Number, default: 1 },
  scale: { type: Number, default: 1.6 },
  reloadKey: { type: Number, default: 0 },
  engine: { type: String, default: 'auto' },
  compact: { type: Boolean, default: false },
  prefetch: { type: Boolean, default: true },
})

const emit = defineEmits(['loaded', 'error'])

const canvasRef = ref(null)
const loading = ref(false)
const errorText = ref('')
const imageDataUrl = ref('')
const pdfDoc = shallowRef(null)
const renderTask = shallowRef(null)
let pdfjsLibPromise = null
let cancelRenderPromise = Promise.resolve()
let renderSeq = 0
let renderTimer = null
let prefetchTimer = null
let lastNavAt = 0
const pageInfo = ref({
  page: 1,
  pages: 0,
  widthPt: 595.28,
  heightPt: 841.89,
  widthPx: 0,
  heightPx: 0,
})

const frameStyle = computed(() => ({
  aspectRatio:
    pageInfo.value.widthPx && pageInfo.value.heightPx
      ? `${pageInfo.value.widthPx} / ${pageInfo.value.heightPx}`
      : `${pageInfo.value.widthPt} / ${pageInfo.value.heightPt}`,
}))

watch(
  () => [props.filePath, props.page, props.scale, props.reloadKey, props.engine],
  (current, previous) => {
    renderSeq += 1
    cancelRender()
    if (renderTimer) {
      clearTimeout(renderTimer)
      renderTimer = null
    }
    if (prefetchTimer) {
      clearTimeout(prefetchTimer)
      prefetchTimer = null
    }
    const force = Boolean(previous && current[0] === previous[0] && current[3] !== previous[3])
    const now = Date.now()
    const rapid = Boolean(previous && current[0] === previous[0] && !force && now - lastNavAt < 120)
    lastNavAt = now

    // Instant zero-flicker cache hit when flipping to a prefetched or recently visited page.
    const cached =
      !force && props.filePath && props.engine !== 'pdfjs' && hasDesktopRuntime()
        ? pdfPreviewCache.peek({ inputPath: props.filePath, page: props.page, dpi: previewDpi() })
        : null
    if (cached) {
      applyBackendPageData(cached)
      loading.value = false
      errorText.value = ''
      void renderCurrentPage(false, { silent: true })
      return
    }

    // First click renders immediately; only rapid continuous flipping uses a short 45ms debounce.
    if (!previous || force || current[0] !== previous[0] || !rapid) {
      void renderCurrentPage(force)
    } else {
      loading.value = true
      renderTimer = setTimeout(() => {
        renderTimer = null
        void renderCurrentPage(false)
      }, 45)
    }
  },
  { immediate: true },
)

let isUnmounted = false
let activeLoadingTask = null

onBeforeUnmount(() => {
  isUnmounted = true
  renderSeq += 1
  if (renderTimer) clearTimeout(renderTimer)
  if (prefetchTimer) clearTimeout(prefetchTimer)
  cancelRender()
  if (activeLoadingTask) {
    void activeLoadingTask.destroy()
    activeLoadingTask = null
  }
  if (pdfDoc.value) {
    void pdfDoc.value.loadingTask.destroy()
    pdfDoc.value = null
  }
})

async function renderCurrentPage(force = false, { silent = false } = {}) {
  const requestId = ++renderSeq
  cancelRender()
  errorText.value = ''
  if (!props.filePath) {
    imageDataUrl.value = ''
    loading.value = false
    return
  }
  if (!hasDesktopRuntime()) {
    errorText.value = DESKTOP_ONLY_MESSAGE
    emit('error', errorText.value)
    return
  }

  if (!silent) loading.value = true
  try {
    if (props.engine === 'backend') {
      await renderWithBackend(requestId, force)
      return
    }
    if (props.engine === 'auto') {
      const rendered = await tryRenderWithBackend(requestId, force)
      if (rendered) return
    }
    // Clear backend <img> before falling back or switching to PDF.js so <canvas ref="canvasRef"> mounts.
    imageDataUrl.value = ''
    await renderWithPdfJs(requestId)
  } catch (err) {
    if (!isCurrent(requestId)) return
    if (String(err?.name || err).includes('RenderingCancelledException')) return
    errorText.value = `预览渲染失败：${String(err)}`
    emit('error', errorText.value)
  } finally {
    if (isCurrent(requestId)) {
      loading.value = false
    }
  }
}

function applyBackendPageData(data) {
  imageDataUrl.value = data.imageDataUrl
  pageInfo.value = {
    page: data.page,
    pages: data.pages,
    widthPt: data.widthPt,
    heightPt: data.heightPt,
    widthPx: data.widthPx,
    heightPx: data.heightPx,
  }
  emit('loaded', { ...pageInfo.value })
}

function scheduleNeighborPrefetch(requestId, currentPage, totalPages) {
  if (props.compact || !props.prefetch || !props.filePath || totalPages <= 1) return
  const dpi = previewDpi()
  const targets = [currentPage + 1, currentPage + 2, currentPage - 1].filter(
    (p, idx, arr) => p >= 1 && p <= totalPages && p !== currentPage && arr.indexOf(p) === idx,
  )
  if (!targets.length) return
  if (prefetchTimer) clearTimeout(prefetchTimer)
  prefetchTimer = setTimeout(() => {
    prefetchTimer = null
    if (!isCurrent(requestId)) return
    void pdfPreviewCache.prefetch({ inputPath: props.filePath, pages: targets, dpi })
  }, 60)
}

async function renderWithBackend(requestId, force = false) {
  const data = await pdfPreviewCache.load({
    inputPath: props.filePath,
    page: props.page,
    dpi: previewDpi(),
    forceRefresh: force,
  })
  if (!isCurrent(requestId)) return
  applyBackendPageData(data)
  scheduleNeighborPrefetch(requestId, data.page, data.pages)
}

async function tryRenderWithBackend(requestId, force = false) {
  try {
    await renderWithBackend(requestId, force)
    return true
  } catch {
    if (!isCurrent(requestId)) return true
    imageDataUrl.value = ''
    return false
  }
}

async function renderWithPdfJs(requestId) {
  await cancelRenderPromise
  if (!isCurrent(requestId)) return
  await nextTick()
  if (!canvasRef.value) return
  const doc = await loadDocument(props.filePath, props.reloadKey)
  if (!doc || !isCurrent(requestId)) return
  const pageNumber = Math.min(Math.max(1, props.page), doc.numPages)
  const page = await doc.getPage(pageNumber)
  try {
    if (!isCurrent(requestId)) return
    const viewport = page.getViewport({ scale: props.scale })
    const unitViewport = page.getViewport({ scale: 1 })
    const canvas = canvasRef.value
    if (!canvas) return
    const context = canvas.getContext('2d')

    canvas.width = Math.floor(viewport.width)
    canvas.height = Math.floor(viewport.height)

    const task = page.render({
      canvasContext: context,
      viewport,
    })
    renderTask.value = task
    await task.promise
    if (renderTask.value === task) renderTask.value = null
    if (!isCurrent(requestId)) return

    pageInfo.value = {
      page: pageNumber,
      pages: doc.numPages,
      widthPt: unitViewport.width,
      heightPt: unitViewport.height,
      widthPx: canvas.width,
      heightPx: canvas.height,
    }
    emit('loaded', { ...pageInfo.value })
  } finally {
    try {
      page.cleanup()
    } catch {
      // Ignore cleanup errors after document destroy
    }
  }
}

function isCurrent(requestId) {
  return requestId === renderSeq
}

function previewDpi() {
  return Math.min(180, Math.max(72, Math.round(Number(props.scale || 1) * 72)))
}

async function loadDocument(path, reloadKey) {
  const loadSeq = renderSeq
  const version = await pdfPreviewCache.fingerprint(path)
  if (isUnmounted || loadSeq !== renderSeq) return null
  const cacheKey = `${path}:${reloadKey}:${version ?? renderSeq}`
  if (pdfDoc.value && pdfDoc.value.__docsyKey === cacheKey) {
    return pdfDoc.value
  }
  if (activeLoadingTask) {
    void activeLoadingTask.destroy()
    activeLoadingTask = null
  }
  if (pdfDoc.value) {
    await pdfDoc.value.loadingTask.destroy()
    pdfDoc.value = null
  }
  const readResult = await tauriCallQuiet('read_pdf_preview_bytes', { path })
  if (!readResult.ok) throw new Error(readResult.error || '读取 PDF 预览字节失败')
  const data = readResult.data instanceof Uint8Array ? readResult.data : new Uint8Array(readResult.data)
  if (isUnmounted || loadSeq !== renderSeq) return null
  if (version !== null && (await pdfPreviewCache.fingerprint(path)) !== version)
    throw new Error('文件在预览期间发生变化，请重新预览')
  const pdfjsLib = await loadPdfJs()
  if (isUnmounted || loadSeq !== renderSeq) return null
  const loadingTask = pdfjsLib.getDocument({
    data,
    enableXfa: false,
  })
  activeLoadingTask = loadingTask
  const doc = await loadingTask.promise
  if (activeLoadingTask === loadingTask) activeLoadingTask = null
  if (isUnmounted || loadSeq !== renderSeq) {
    void loadingTask.destroy()
    return null
  }
  doc.__docsyKey = cacheKey
  pdfDoc.value = doc
  return doc
}

async function loadPdfJs() {
  if (!pdfjsLibPromise) {
    pdfjsLibPromise = import('pdfjs-dist/build/pdf.mjs')
      .then((pdfjsLib) => {
        pdfjsLib.GlobalWorkerOptions.workerSrc = pdfWorkerUrl
        return pdfjsLib
      })
      .catch((err) => {
        // Never permanently cache a failed dynamic import promise.
        pdfjsLibPromise = null
        throw err
      })
  }
  return pdfjsLibPromise
}

function cancelRender() {
  if (renderTask.value) {
    const task = renderTask.value
    renderTask.value = null
    task.cancel()
    cancelRenderPromise = task.promise.catch(() => {})
  }
}
</script>

<style scoped>
.pdfjs-preview {
  width: 100%;
}

.preview-stage {
  display: flex;
  justify-content: center;
  align-items: flex-start;
  padding: 12px;
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  min-height: 520px;
}

.page-preview {
  position: relative;
  flex: 0 0 auto;
  width: 100%;
  max-width: 100%;
  background: #fff;
  box-shadow: 0 2px 14px rgba(0, 0, 0, 0.16);
  overflow: hidden;
}

.pdfjs-preview.is-compact .preview-stage {
  min-height: 0;
  padding: 3px;
}

.pdf-canvas,
.pdf-image {
  display: block;
  width: 100%;
  height: auto;
  object-fit: contain;
}

.docsy-overlay {
  position: absolute;
  inset: 0;
  pointer-events: none;
  /* overlay 与页面元素同尺寸（inset: 0 于 .page-preview 内）；
     声明为内联尺寸容器，使页眉/页脚 overlay 字号可用 cqw 随页宽缩放，
     与后端按绝对 pt 绘制保持一致（见 pdfPreviewCoordinates.textOverlayStyle）。 */
  container-type: inline-size;
}

.preview-loading {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--docsy-text);
  background: color-mix(in srgb, var(--docsy-surface-elevated) 92%, transparent);
  font-size: 13px;
}

.preview-empty,
.preview-error {
  padding: 12px;
  border-radius: var(--docsy-radius);
  font-size: 13px;
}

.preview-empty {
  color: var(--docsy-text);
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
}

.preview-error {
  color: var(--docsy-danger);
  background: var(--docsy-danger-soft);
  border: 1px solid var(--docsy-danger-border);
}
</style>
