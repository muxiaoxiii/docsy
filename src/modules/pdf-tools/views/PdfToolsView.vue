<template>
  <div class="pdf-tools-view" :class="{ 'is-file-dragging': pdfDragging }">
    <IncomingFilesNotice
      :batch="incoming.pending.value"
      :error="incoming.error.value"
      :receiving="incoming.receiving.value"
      :disabled="incoming.blocked.value"
      @retry="incoming.retry"
      @discard="incoming.discard"
    />
    <div v-if="pdfDragging" class="pdf-drop-overlay">
      <div class="pdf-drop-message">
        {{
          activeTab === 'merge'
            ? '松开以添加 PDF、Word 或图片'
            : activeTab === 'long-slice'
              ? '松开以添加长截屏图片或 PDF 文件'
              : '松开以添加 PDF 文件'
        }}
      </div>
    </div>
    <el-tabs v-model="activeTab" v-motion-tabs="activeTab" :tab-position="tabPosition" class="pdf-tabs">
      <el-tab-pane label="PDF 解锁" name="unlock" lazy>
        <PdfUnlockWorkspace ref="unlockWorkspace" />
      </el-tab-pane>

      <el-tab-pane label="PDF 合并" name="merge" lazy>
        <PdfMergeWorkspace ref="mergeWorkspace" v-model:duplex-separate="duplexSeparate" />
      </el-tab-pane>

      <el-tab-pane label="裁剪 PDF 页面" name="crop" lazy>
        <PdfCropWorkspace ref="cropWorkspace" />
      </el-tab-pane>

      <el-tab-pane label="PDF 去水印" name="watermark" lazy>
        <PdfWatermarkWorkspace ref="watermarkWorkspace" />
      </el-tab-pane>

      <el-tab-pane label="提取 PDF 页面" name="extract" lazy>
        <PdfExtractWorkspace ref="extractWorkspace" :active="activeTab === 'extract'" />
      </el-tab-pane>

      <el-tab-pane label="PDF 压缩" name="compress" lazy>
        <PdfCompressWorkspace
          ref="compressWorkspace"
          v-model:compress-image-reencode="compressImageReencode"
          v-model:compress-level="compressLevel"
        />
      </el-tab-pane>

      <el-tab-pane label="PDF 拆分" name="split" lazy>
        <PdfSplitWorkspace
          ref="splitWorkspace"
          :active="activeTab === 'split'"
          v-model:remove-blank-pages="removeBlankPages"
          v-model:split-preview-ratio="splitPreviewRatio"
          v-model:show-split-next-preview="showSplitNextPreview"
        />
      </el-tab-pane>

      <!-- Keep tab route name "anti-ocr" for route/bookmark backward compatibility; actual engine modifies PDF CMap -->
      <el-tab-pane label="PDF 防复制" name="anti-ocr" lazy>
        <PdfAntiCopyWorkspace ref="antiCopyWorkspace" v-model:anti-copy-method="antiCopyMethod" />
      </el-tab-pane>

      <el-tab-pane label="长图处理" name="long-slice" lazy>
        <PdfLongSliceWorkspace ref="longSliceWorkspace" />
      </el-tab-pane>
    </el-tabs>
  </div>
</template>

<script setup>
import { getCurrentInstance, nextTick, onActivated, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ElMessage, ElMessageBox } from 'element-plus'
import IncomingFilesNotice from '../../../shared/components/IncomingFilesNotice.vue'
import { useResponsiveTabs } from '../../../shared/composables/useResponsiveTabs.js'
import { documentKind } from '../../../shared/pdf-tools/documentImport.js'
import { useIncomingFiles } from '../../../core/composables/useIncomingFiles.js'
import { useWindowFileDrop } from '../../../core/composables/useWindowFileDrop.js'
import { useWorkspacePreferences } from '../../../core/composables/useWorkspacePreferences.js'
import { fileName } from '../../../core/filePath.js'
import { FILE_TRANSFER_TARGETS } from '../../../core/fileTransfers.js'
import { ensureImageImportReady, SUPPORTED_IMAGE_EXTENSIONS } from '../../../core/imageImportPreflight.js'
import PdfAntiCopyWorkspace from '../components/PdfAntiCopyWorkspace.vue'
import PdfCompressWorkspace from '../components/PdfCompressWorkspace.vue'
import PdfCropWorkspace from '../components/PdfCropWorkspace.vue'
import PdfExtractWorkspace from '../components/PdfExtractWorkspace.vue'
import PdfLongSliceWorkspace from '../components/PdfLongSliceWorkspace.vue'
import PdfMergeWorkspace from '../components/PdfMergeWorkspace.vue'
import PdfSplitWorkspace from '../components/PdfSplitWorkspace.vue'
import PdfUnlockWorkspace from '../components/PdfUnlockWorkspace.vue'
import PdfWatermarkWorkspace from '../components/PdfWatermarkWorkspace.vue'

const tabPosition = useResponsiveTabs()
const PDF_TABS = new Set([
  'unlock',
  'merge',
  'crop',
  'watermark',
  'extract',
  'compress',
  'split',
  'anti-ocr',
  'long-slice',
])
const LONG_SLICE_EXTENSIONS = new Set([...SUPPORTED_IMAGE_EXTENSIONS, 'pdf'])

const unlockWorkspace = ref(null)
const mergeWorkspace = ref(null)
const cropWorkspace = ref(null)
const watermarkWorkspace = ref(null)
const extractWorkspace = ref(null)
const compressWorkspace = ref(null)
const splitWorkspace = ref(null)
const antiCopyWorkspace = ref(null)
const longSliceWorkspace = ref(null)

const currentInstance = getCurrentInstance()
const route = currentInstance ? useRoute() : null
const router = currentInstance ? useRouter() : null
const tabFromRoute = (tab) => (PDF_TABS.has(tab) ? tab : 'unlock')
const activeTab = ref(tabFromRoute(route?.params?.tab))
const pdfDragging = ref(false)

// Persisted workspace preferences shared across tabs
const duplexSeparate = ref(false)
const compressImageReencode = ref(false)
const compressLevel = ref(1)
const removeBlankPages = ref(false)
const antiCopyMethod = ref('cmap_scramble')
const splitPreviewRatio = ref(0.42)
const showSplitNextPreview = ref(false)

function migratePdfToolsPreference(saved, routeTab = route?.params?.tab) {
  if (!saved || typeof saved !== 'object') return saved
  const explicitRouteTab = PDF_TABS.has(routeTab) ? routeTab : null
  return {
    ...saved,
    activeTab: explicitRouteTab || (PDF_TABS.has(saved.activeTab) ? saved.activeTab : 'unlock'),
  }
}

const preference = useWorkspacePreferences(
  'pdf-tools.workspace',
  {
    activeTab,
    duplexSeparate,
    compressImageReencode,
    compressLevel,
    removeBlankPages,
    antiCopyMethod,
    splitPreviewRatio,
    showSplitNextPreview,
  },
  { migrate: migratePdfToolsPreference },
)

onActivated(() => {
  if (route?.name !== 'pdf-tools') return
  if (PDF_TABS.has(route.params.tab)) activeTab.value = route.params.tab
  else if (activeTab.value !== 'unlock') router.replace({ name: 'pdf-tools', params: { tab: activeTab.value } })
})

watch(
  () => [route?.name, route?.params?.tab],
  ([, tab]) => {
    if (route?.name !== 'pdf-tools') return
    if (!tab && activeTab.value !== 'unlock') {
      router.replace({ name: 'pdf-tools', params: { tab: activeTab.value } })
      return
    }
    const next = tabFromRoute(tab)
    if (next !== activeTab.value) activeTab.value = next
  },
  { flush: 'post' },
)

watch(activeTab, (tab) => {
  if (!route || !router) return
  if (route.name !== 'pdf-tools') return
  const param = tab === 'unlock' ? undefined : tab
  if (route.params.tab === param) return
  router.replace({ name: 'pdf-tools', params: param ? { tab: param } : {} })
})

function isPdfPath(path) {
  return /\.pdf$/i.test(String(path || ''))
}

function isLongSliceSupportedPath(path) {
  const ext = (
    String(path || '')
      .split('.')
      .pop() || ''
  ).toLowerCase()
  return LONG_SLICE_EXTENSIONS.has(ext)
}

function workspaceForTab(tab) {
  switch (tab) {
    case 'unlock':
      return unlockWorkspace.value
    case 'merge':
      return mergeWorkspace.value
    case 'crop':
      return cropWorkspace.value
    case 'watermark':
      return watermarkWorkspace.value
    case 'extract':
      return extractWorkspace.value
    case 'compress':
      return compressWorkspace.value
    case 'split':
      return splitWorkspace.value
    case 'anti-ocr':
      return antiCopyWorkspace.value
    case 'long-slice':
      return longSliceWorkspace.value
    default:
      return null
  }
}

function isAnyWorkspaceBusy() {
  return Boolean(
    unlockWorkspace.value?.isBusy() ||
      mergeWorkspace.value?.isBusy() ||
      cropWorkspace.value?.isBusy() ||
      watermarkWorkspace.value?.isBusy() ||
      extractWorkspace.value?.isBusy() ||
      compressWorkspace.value?.isBusy() ||
      splitWorkspace.value?.isBusy() ||
      antiCopyWorkspace.value?.isBusy() ||
      longSliceWorkspace.value?.isBusy(),
  )
}

function isDropBlocked() {
  if (workspaceForTab(activeTab.value)?.isBusy?.()) return true
  if (typeof document !== 'undefined' && document.querySelector('.el-overlay:not([style*="display: none"])')) {
    return true
  }
  return false
}

async function handleDroppedPdfPaths(paths) {
  if (isDropBlocked()) return

  if (activeTab.value === 'long-slice') {
    const slicePaths = [...new Set((paths || []).filter(isLongSliceSupportedPath))]
    if (!slicePaths.length) {
      ElMessage.warning('请拖入图片（PNG/JPG/WebP/BMP/TIFF/GIF/SVG/HEIC）或 PDF 文件')
      return
    }
    if (slicePaths.length < (paths || []).length) ElMessage.warning('已忽略不支持的文件格式（仅支持图片和 PDF）')
    if (!(await ensureImageImportReady(slicePaths))) return
    longSliceWorkspace.value?.addFiles(slicePaths)
    return
  }

  if (activeTab.value === 'merge') {
    const mergePaths = [...new Set((paths || []).filter((p) => documentKind(p) !== null))]
    if (!mergePaths.length) {
      ElMessage.warning('请拖入 PDF、Word 或图片（JPG / PNG / WebP / BMP / TIFF / GIF / SVG / HEIC）')
      return
    }
    if (mergePaths.length < (paths || []).length)
      ElMessage.warning('已忽略不支持的文件格式（仅支持 PDF、Word 和图片）')
    await mergeWorkspace.value?.addFiles(mergePaths)
    return
  }

  const pdfPaths = [...new Set((paths || []).filter(isPdfPath))]
  if (!pdfPaths.length) {
    ElMessage.warning('请拖入 PDF 文件')
    return
  }
  if (pdfPaths.length < (paths || []).length) ElMessage.warning('已忽略非 PDF 文件')

  if (activeTab.value === 'unlock') {
    unlockWorkspace.value?.addFiles(pdfPaths)
  } else if (activeTab.value === 'anti-ocr') {
    antiCopyWorkspace.value?.addFiles(pdfPaths)
  } else if (activeTab.value === 'compress') {
    compressWorkspace.value?.addFiles(pdfPaths)
  } else {
    if (pdfPaths.length > 1) ElMessage.info('当前工具一次处理一个 PDF，已使用第一个文件')
    await workspaceForTab(activeTab.value)?.loadFile?.(pdfPaths[0])
  }
}

useWindowFileDrop({
  onEnter: () => {
    if (!isDropBlocked()) pdfDragging.value = true
  },
  onLeave: () => {
    pdfDragging.value = false
  },
  onDrop: async (paths) => {
    pdfDragging.value = false
    await handleDroppedPdfPaths(paths)
  },
})

const incomingReady = ref(false)
const incoming = useIncomingFiles(
  'pdf-tools',
  async ({ paths, target, metadataByPath }) => {
    const tab = target === 'long-slice' ? target : target.replace('pdf-', '')
    const previousPath = ['extract', 'split', 'crop', 'watermark'].includes(tab)
      ? workspaceForTab(tab)?.getPath?.() || ''
      : ''
    if (previousPath && previousPath !== paths[0]) {
      const label = FILE_TRANSFER_TARGETS.find((item) => item.id === target)?.label || '目标工具'
      try {
        await ElMessageBox.confirm(
          `${label}已有文件“${fileName(previousPath)}”。是否替换这份文件及其设置？`,
          '切换文件',
          { confirmButtonText: '替换当前文件', cancelButtonText: '保留当前文件' },
        )
      } catch {
        return false
      }
    }
    activeTab.value = tab
    await nextTick()
    if (!workspaceForTab(tab)) await nextTick()
    if (previousPath === paths[0]) return true

    const targetWs = workspaceForTab(tab)
    if (!targetWs) return false

    if (tab === 'merge') {
      await targetWs.addFiles(paths)
      return paths.every((path) => targetWs.hasPath(path))
    }
    if (['crop', 'watermark', 'extract', 'split'].includes(tab)) {
      return (await targetWs.loadFile(paths[0])) === true
    }
    if (tab === 'compress') {
      targetWs.addFiles(paths)
      return paths.every((path) => targetWs.hasPath(path))
    }
    if (tab === 'long-slice') {
      targetWs.addFiles(paths, metadataByPath || null, { selectLast: true })
      return true
    }
    return false
  },
  {
    ready: () => incomingReady.value,
    busy: () => isAnyWorkspaceBusy(),
  },
)

onMounted(() => {
  void preference.start().finally(() => {
    incomingReady.value = true
  })
})
onBeforeUnmount(() => {
  void preference.stop()
})

defineExpose({
  activeTab,
  pdfDragging,
  unlockWorkspace,
  mergeWorkspace,
  cropWorkspace,
  watermarkWorkspace,
  extractWorkspace,
  compressWorkspace,
  splitWorkspace,
  antiCopyWorkspace,
  longSliceWorkspace,
  migratePdfToolsPreference,
  handleDroppedPdfPaths,
  isDropBlocked,
  isAnyWorkspaceBusy,
})
</script>

<style scoped>
.pdf-tools-view {
  display: flex;
  flex-direction: column;
  position: relative;
  height: 100%;
  min-height: 0;
  overflow: hidden;
  background: var(--docsy-canvas);
}
.pdf-tools-view > .pdf-tabs {
  flex: 1;
  min-height: 0;
}

.pdf-drop-overlay {
  position: absolute;
  z-index: 30;
  display: grid;
  inset: 12px;
  pointer-events: none;
  border: 2px dashed var(--docsy-primary);
  border-radius: var(--docsy-radius);
  background: color-mix(in srgb, var(--docsy-surface) 88%, transparent);
  place-items: center;
}

.pdf-drop-message {
  padding: 12px 18px;
  color: var(--docsy-primary);
  font-size: 14px;
  font-weight: 600;
  border-radius: var(--docsy-radius);
  background: var(--docsy-primary-soft);
}

.pdf-tabs {
  height: 100%;
}

:deep(.pdf-tabs .tool-workspace) {
  padding-block: clamp(12px, 2.2dvh, 20px);
  padding-inline: 20px;
  background: var(--docsy-canvas);
}

:deep(.pdf-tabs .workspace-header),
:deep(.pdf-tabs .workspace-content),
:deep(.pdf-tabs .workspace-actions) {
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
  box-shadow: 0 6px 18px rgba(48, 41, 32, 0.035);
}

:deep(.pdf-tabs .workspace-header) {
  min-height: 0;
  padding-block: clamp(14px, 2.1dvh, 18px);
  padding-inline: 20px;
}

:deep(.pdf-tabs .workspace-toolbar) {
  min-height: 40px;
  margin-block: clamp(8px, 1.5dvh, 12px) 0;
  padding: 0 2px;
  border: 0;
  border-radius: 0;
  background: transparent;
}

:deep(.pdf-tabs .workspace-content) {
  margin-top: clamp(8px, 1.5dvh, 12px);
  padding: 0;
  background: transparent;
}

:deep(.pdf-tabs .workspace-actions) {
  min-height: clamp(50px, 6.5dvh, 58px);
  margin-top: clamp(8px, 1.5dvh, 12px);
  padding-block: 12px;
  padding-inline: 14px;
  box-shadow: none;
}

:deep(.pdf-tabs > .el-tabs__content),
:deep(.pdf-tabs > .el-tabs__content > .el-tab-pane) {
  height: 100%;
  min-width: 0;
}
</style>
