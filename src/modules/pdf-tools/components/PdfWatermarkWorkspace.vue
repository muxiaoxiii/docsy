<template>
  <ToolWorkspaceShell
    title="PDF 水印识别与移除"
    description="支持标准水印检测与内容流深度检测，精准识别跨页重复文字、图片、表单与半透明水印，按指令级无损移除并保留正文排版与可搜索性。"
    :hide-toolbar="!file"
  >
    <template #toolbar>
      <el-button :disabled="busy || detecting" @click="selectFile">选择 PDF 文件</el-button>
      <el-button :disabled="!file || busy" @click="selectDirectory">{{
        outputDir ? '更改输出目录' : '选择输出目录'
      }}</el-button>
      <el-button
        v-if="outputDir"
        text
        class="wm-directory"
        :title="outputDir"
        :disabled="busy"
        @click="selectDirectory"
        >{{ outputDir }}</el-button
      >
      <ClearFileListButton
        v-if="file"
        :link="false"
        plain
        size="default"
        label="清除文件"
        :disabled="busy || detecting"
        @clear="clearFile"
      />
    </template>

    <WorkspaceEmptyState
      v-if="!file"
      class="wm-empty"
      scene="pdf-watermark"
      title="选择需要检测水印的 PDF"
      description="支持标准水印及直接嵌入页面内容流的非标准文字、图片和半透明水印，可逐项勾选并在移除前对比预览。"
    >
      <template #actions>
        <el-button type="primary" plain @click="selectFile">选择 PDF 文件</el-button>
      </template>
    </WorkspaceEmptyState>

    <div v-else class="wm-workspace">
      <aside class="wm-sidebar">
        <div class="wm-doc-header">
          <div class="wm-doc-title-row">
            <span class="wm-file-name" :title="file">{{ fileName(file) }}</span>
            <span v-if="totalPages > 0" class="wm-page-badge">{{ totalPages }} 页</span>
          </div>
          <div class="wm-mode-row">
            <div class="wm-segmented" role="radiogroup" aria-label="检测模式">
              <button
                type="button"
                class="wm-seg-btn"
                :class="{ 'is-active': detectMode === 'deep' }"
                :disabled="detecting || busy"
                @click="setDetectMode('deep')"
              >
                深度检测
              </button>
              <button
                type="button"
                class="wm-seg-btn"
                :class="{ 'is-active': detectMode === 'standard' }"
                :disabled="detecting || busy"
                @click="setDetectMode('standard')"
              >
                标准检测
              </button>
            </div>
            <el-button size="small" plain :loading="detecting" :disabled="busy" @click="runDetect">
              重新检测
            </el-button>
          </div>
        </div>

        <div v-if="detectError" class="wm-notice is-error">{{ detectError }}</div>
        <div v-if="scanOnlyWarning" class="wm-notice is-warning">{{ scanOnlyWarning }}</div>
        <div v-if="hasDigitalSignatures" class="wm-notice is-warning">
          原文件包含电子签名/签章，移除水印后输出副本的签名将失效（原文件保持不变）。
        </div>
        <div v-for="(warn, idx) in activeWarnings" :key="`${idx}-${warn}`" class="wm-notice is-warning">
          {{ warn }}
        </div>

        <div class="wm-list-header">
          <span class="wm-list-title">
            <template v-if="detecting">正在分析页面内容流…</template>
            <template v-else>检测到 <strong>{{ candidates.length }}</strong> 个疑似水印</template>
          </span>
          <div v-if="candidates.length && !detecting" class="wm-list-tools">
            <button type="button" class="wm-text-btn" :disabled="busy" @click="selectAllCandidates">全选</button>
            <span class="wm-dot-sep">·</span>
            <button type="button" class="wm-text-btn" :disabled="busy" @click="clearSelectedCandidates">清空</button>
          </div>
        </div>

        <div v-if="detecting" class="wm-state-box">
          <el-skeleton :rows="4" animated />
        </div>

        <div v-else-if="!candidates.length" class="wm-state-box">
          <div class="wm-state-text">当前模式下未检测到可分离的对象级水印。</div>
          <button
            v-if="detectMode === 'standard'"
            type="button"
            class="wm-link-btn"
            @click="switchToDeepMode"
          >
            切换到「深度检测」扫描内容流中的非标准水印 →
          </button>
        </div>

        <div v-else class="wm-candidate-list">
          <div
            v-for="item in candidates"
            :key="item.id"
            class="wm-candidate-card"
            :class="{
              'is-selected': selectedIds.includes(item.id),
              'is-focused': focusedId === item.id,
              'is-risk-high': item.riskLevel === 'high',
            }"
            @click="focusCandidate(item)"
          >
            <div class="wm-card-top">
              <el-checkbox
                :model-value="selectedIds.includes(item.id)"
                :disabled="busy"
                @click.stop
                @change="(checked) => toggleCandidate(item.id, checked)"
              >
                <span class="wm-card-title">{{ item.title }}</span>
              </el-checkbox>
              <div class="wm-card-pills">
                <span class="wm-pill" :class="item.source === 'standard' ? 'is-standard' : 'is-deep'">
                  {{ item.source === 'standard' ? '标准' : '深度' }}
                </span>
                <span v-if="item.riskLevel === 'high'" class="wm-pill is-danger">防误删</span>
                <span v-else-if="item.riskLevel === 'medium'" class="wm-pill is-warn">需确认</span>
              </div>
            </div>

            <div v-if="item.thumbnailDataUrl" class="wm-thumb-wrap">
              <img :src="item.thumbnailDataUrl" :alt="item.title" class="wm-thumb-img" />
            </div>
            <div v-else-if="item.previewText" class="wm-preview-text" :title="item.previewText">
              {{ item.previewText }}
            </div>

            <div class="wm-card-meta">
              <span>{{ item.positionLabel }}</span>
              <span v-if="item.opacity !== null && item.opacity !== undefined && item.opacity < 0.99">
                不透明度 {{ Math.round(item.opacity * 100) }}%
              </span>
              <span>{{ item.pageCount }}/{{ item.totalPages }} 页</span>
              <span v-if="item.fontSize">{{ item.fontSize }}pt</span>
              <span v-if="Math.abs(item.rotationDeg || 0) >= 1">{{ Math.round(item.rotationDeg) }}°</span>
            </div>

            <div v-if="item.pageRanges && item.pageCount < item.totalPages" class="wm-card-sub">
              分布页码：第 {{ item.pageRanges }} 页
            </div>
            <div v-if="item.overlapHint" class="wm-overlap-hint">{{ item.overlapHint }}</div>
          </div>
        </div>

        <div class="wm-scope-footer">
          <div class="wm-scope-row">
            <span class="wm-scope-label">应用范围</span>
            <el-select v-model="scope" size="small" :disabled="busy" style="width: 112px">
              <el-option label="全部页" value="all" />
              <el-option label="当前页" value="current" />
              <el-option label="指定页码" value="custom" />
            </el-select>
            <el-input
              v-if="scope === 'custom'"
              v-model="pageText"
              size="small"
              :disabled="busy"
              placeholder="如 7-558"
              style="flex: 1"
            />
          </div>
        </div>
      </aside>

      <section class="wm-preview-pane">
        <div class="wm-preview-bar">
          <div class="wm-page-nav">
            <el-button-group size="small">
              <el-button :disabled="busy || detecting || page <= 1" @click="page--">上一页</el-button>
              <el-button :disabled="busy || detecting || page >= totalPages" @click="page++">下一页</el-button>
            </el-button-group>
            <el-input-number
              v-model="page"
              size="small"
              :disabled="busy || detecting"
              :min="1"
              :max="totalPages || 1"
              controls-position="right"
              style="width: 88px"
            />
            <span class="wm-page-total">/ {{ totalPages }}</span>
            <span v-if="pageStatusText" class="wm-page-status" :class="pageStatusClass">
              {{ pageStatusText }}
            </span>
          </div>

          <div class="wm-segmented" role="radiogroup" aria-label="预览模式">
            <button
              type="button"
              class="wm-seg-btn"
              :class="{ 'is-active': previewMode === 'original' }"
              @click="previewMode = 'original'"
            >
              原文预览
            </button>
            <button
              type="button"
              class="wm-seg-btn"
              :class="{ 'is-active': previewMode === 'removed' }"
              :disabled="!selectedIds.length"
              @click="previewMode = 'removed'"
            >
              移除效果
            </button>
            <button
              type="button"
              class="wm-seg-btn"
              :class="{ 'is-active': previewMode === 'compare' }"
              :disabled="!selectedIds.length"
              @click="previewMode = 'compare'"
            >
              左右对比
            </button>
          </div>
        </div>

        <div class="wm-preview-scroll">
          <div class="wm-preview-stage" :class="{ 'is-compare': previewMode === 'compare' }">
            <div v-if="previewMode === 'original' || previewMode === 'compare'" class="wm-preview-col">
              <div v-if="previewMode === 'compare'" class="wm-col-label">原文 · 第 {{ page }} 页</div>
              <div class="wm-paper-shell">
                <PdfJsPreview :file-path="file" :page="page" compact>
                  <template #default>
                    <div class="wm-overlay-layer">
                      <div
                        v-for="box in activeOverlayBoxes"
                        :key="box.id"
                        class="wm-highlight-box"
                        :class="{ 'is-focused': box.id === focusedId }"
                        :style="box.style"
                      />
                    </div>
                  </template>
                </PdfJsPreview>
              </div>
            </div>

            <div v-if="previewMode === 'removed' || previewMode === 'compare'" class="wm-preview-col">
              <div v-if="previewMode === 'compare'" class="wm-col-label">
                移除后效果
                <span v-if="removedPreviewCount > 0" class="wm-col-sub">已移除 {{ removedPreviewCount }} 处</span>
                <span v-else-if="!removedPreviewLoading && removedPreviewUrl" class="wm-col-muted">本页无变化</span>
              </div>
              <div class="wm-paper-shell wm-rendered-shell">
                <div v-if="removedPreviewLoading" class="wm-rendered-status">正在生成真实移除预览…</div>
                <div v-else-if="removedPreviewError" class="wm-rendered-status is-error">
                  {{ removedPreviewError }}
                </div>
                <img
                  v-else-if="removedPreviewUrl"
                  :src="removedPreviewUrl"
                  alt="移除效果预览"
                  class="wm-rendered-img"
                />
                <div v-else class="wm-rendered-status">请先在左侧勾选需要移除的候选项</div>
              </div>
            </div>
          </div>
        </div>
      </section>
    </div>

    <template #actions>
      <el-button
        v-if="file"
        :disabled="!selectedIds.length || busy || detecting"
        @click="previewMode = previewMode === 'removed' ? 'original' : 'removed'"
      >
        {{ previewMode === 'removed' ? '返回原文预览' : '移除效果预览' }}
      </el-button>
      <el-button
        type="primary"
        :loading="busy"
        :disabled="!file || !selectedIds.length || detecting"
        @click="confirmRemove"
      >
        确认移除{{ selectedIds.length ? `（已选 ${selectedIds.length} 项）` : '' }}
      </el-button>
      <el-button v-if="output" @click="openOutputFile">打开文件</el-button>
      <el-button v-if="output" @click="openOutputFolder">打开文件夹</el-button>
      <FileContinueMenu v-if="output" :paths="[output]" source="PDF 去水印" exclude="pdf-watermark" :disabled="busy" />
    </template>
  </ToolWorkspaceShell>
</template>

<script setup>
import { computed, ref, watch } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { ElMessage } from 'element-plus'
import ClearFileListButton from '../../../shared/components/ClearFileListButton.vue'
import FileContinueMenu from '../../../shared/components/FileContinueMenu.vue'
import WorkspaceEmptyState from '../../../shared/components/WorkspaceEmptyState.vue'
import ToolWorkspaceShell from '../../../shared/components/ToolWorkspaceShell.vue'
import PdfJsPreview from '../../../shared/pdf-tools/components/PdfJsPreview.vue'
import { parsePageSelection } from '../../../core/pdfUtils.js'
import { fileName, parentDir } from '../../../core/filePath.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import { tauriCallQuiet, tauriCallSafe, userFacingError } from '../../../core/tauriBridge.js'

const file = ref('')
const outputDir = ref('')
const output = ref('')
const totalPages = ref(0)
const page = ref(1)
const detectMode = ref('deep')
const detecting = ref(false)
const detectError = ref('')
const busy = ref(false)
const candidates = ref([])
const selectedIds = ref([])
const focusedId = ref('')
const scannedPages = ref([])
const scanOnlyWarning = ref('')
const hasDigitalSignatures = ref(false)
const detectWarnings = ref([])
const removeWarnings = ref([])
const activeWarnings = computed(() => [...new Set([...detectWarnings.value, ...removeWarnings.value])])
const scope = ref('all')
const pageText = ref('')

const previewMode = ref('original')
const removedPreviewUrl = ref('')
const removedPreviewCount = ref(0)
const removedPreviewLoading = ref(false)
const removedPreviewError = ref('')

let detectToken = 0
let previewToken = 0
let removeToken = 0

function candidatePresentOnPage(item, pageNum) {
  if (Array.isArray(item.pages) && item.pages.length > 0) {
    return item.pages.includes(pageNum)
  }
  if (Array.isArray(item.samplePages) && item.samplePages.length > 0) {
    return item.pageCount === item.totalPages || item.samplePages.includes(pageNum)
  }
  return true
}

const activeOverlayBoxes = computed(() =>
  candidates.value
    .filter(
      (item) =>
        (selectedIds.value.includes(item.id) || item.id === focusedId.value) &&
        candidatePresentOnPage(item, page.value),
    )
    .map((item) => {
      const [x0, y0, x1, y1] = item.bboxNorm || [0, 0, 0, 0]
      const padX = 0.004
      const padY = 0.004
      const left = Math.max(0, x0 - padX)
      const top = Math.max(0, y0 - padY)
      const right = Math.min(1, x1 + padX)
      const bottom = Math.min(1, y1 + padY)
      const w = Math.max(0.018, right - left)
      const h = Math.max(0.014, bottom - top)
      return {
        id: item.id,
        style: {
          left: `${left * 100}%`,
          top: `${top * 100}%`,
          width: `${Math.min(1 - left, w) * 100}%`,
          height: `${Math.min(1 - top, h) * 100}%`,
        },
      }
    }),
)

const isCurrentPageScanned = computed(() => scannedPages.value.includes(page.value))

const selectedOnCurrentPage = computed(() =>
  candidates.value.filter(
    (item) => selectedIds.value.includes(item.id) && candidatePresentOnPage(item, page.value),
  ).length,
)

const pageStatusText = computed(() => {
  if (!totalPages.value || detecting.value) return ''
  if (isCurrentPageScanned.value && selectedOnCurrentPage.value === 0) return '扫描图片页（不可分离）'
  if (selectedOnCurrentPage.value > 0) return `本页含 ${selectedOnCurrentPage.value} 处所选水印`
  if (selectedIds.value.length > 0) return '本页无所选水印'
  return ''
})

const pageStatusClass = computed(() => {
  if (isCurrentPageScanned.value && selectedOnCurrentPage.value === 0) return 'is-warn'
  if (selectedOnCurrentPage.value > 0) return 'is-hit'
  return 'is-muted'
})

function applyDetectionPayload(data, { resetPage = false } = {}) {
  totalPages.value = Number(data.totalPages || 0)
  const nextCandidates = Array.isArray(data.candidates) ? data.candidates : []
  candidates.value = nextCandidates
  selectedIds.value = nextCandidates.filter((c) => c.defaultSelected).map((c) => c.id)
  focusedId.value = nextCandidates[0]?.id || ''
  scannedPages.value = Array.isArray(data.scannedPages) ? data.scannedPages : []
  scanOnlyWarning.value = data.scanOnlyWarning || ''
  hasDigitalSignatures.value = Boolean(data.hasDigitalSignatures)
  detectWarnings.value = Array.isArray(data.warnings) ? data.warnings.filter(Boolean) : []
  removeWarnings.value = []
  if (nextCandidates[0]?.samplePages?.length) {
    page.value = Math.min(Math.max(1, nextCandidates[0].samplePages[0]), totalPages.value || 1)
  } else if (resetPage) {
    page.value = 1
  } else {
    page.value = Math.min(Math.max(1, page.value), totalPages.value || 1)
  }
}

async function loadFile(path) {
  if (!path || busy.value) return false
  const token = ++detectToken
  detecting.value = true
  try {
    const res = await tauriCallSafe('detect_pdf_watermarks', {
      args: {
        inputPath: path,
        mode: detectMode.value,
      },
    })
    if (token !== detectToken) return false
    if (!res.ok) {
      const msg = userFacingError(res.error, '水印检测失败，已保留当前文件与设置')
      if (!file.value) detectError.value = msg
      ElMessage.error(msg)
      return false
    }
    previewToken += 1
    removeToken += 1
    file.value = path
    outputDir.value = ''
    output.value = ''
    scope.value = 'all'
    pageText.value = ''
    detectError.value = ''
    previewMode.value = 'original'
    removedPreviewUrl.value = ''
    removedPreviewError.value = ''
    removedPreviewCount.value = 0
    removedPreviewLoading.value = false
    applyDetectionPayload(res.data || {}, { resetPage: true })
    return true
  } finally {
    if (token === detectToken) detecting.value = false
  }
}

async function setDetectMode(mode) {
  if (detectMode.value === mode || detecting.value || busy.value) return
  previewToken += 1
  previewMode.value = 'original'
  removedPreviewUrl.value = ''
  removedPreviewError.value = ''
  removedPreviewCount.value = 0
  removedPreviewLoading.value = false
  detectMode.value = mode
  await runDetect()
}

async function runDetect() {
  if (!file.value || busy.value) return false
  const token = ++detectToken
  previewToken += 1
  detecting.value = true
  detectError.value = ''
  output.value = ''
  removeWarnings.value = []
  removedPreviewLoading.value = false
  try {
    const res = await tauriCallSafe('detect_pdf_watermarks', {
      args: {
        inputPath: file.value,
        mode: detectMode.value,
      },
    })
    if (token !== detectToken) return false
    if (!res.ok) {
      detectError.value = userFacingError(res.error, '水印检测失败')
      candidates.value = []
      selectedIds.value = []
      scannedPages.value = []
      detectWarnings.value = []
      return false
    }
    applyDetectionPayload(res.data || {})
    return true
  } finally {
    if (token === detectToken) detecting.value = false
  }
}

async function refreshRemovedPreview() {
  if (!file.value || !selectedIds.value.length || previewMode.value === 'original' || detecting.value) {
    previewToken += 1
    removedPreviewUrl.value = ''
    removedPreviewError.value = ''
    removedPreviewCount.value = 0
    removedPreviewLoading.value = false
    return
  }
  const token = ++previewToken
  removedPreviewLoading.value = true
  removedPreviewError.value = ''
  try {
    const res = await tauriCallQuiet('preview_pdf_watermark_removal', {
      args: {
        inputPath: file.value,
        mode: detectMode.value,
        candidateIds: [...selectedIds.value],
        page: page.value,
        dpi: 130,
      },
    })
    if (token !== previewToken) return
    if (!res.ok) {
      removedPreviewError.value = userFacingError(res.error, '生成移除预览失败')
      removedPreviewUrl.value = ''
      return
    }
    removedPreviewUrl.value = res.data?.imageDataUrl || ''
    removedPreviewCount.value = Number(res.data?.removedOnPage || 0)
  } finally {
    if (token === previewToken) removedPreviewLoading.value = false
  }
}

watch([previewMode, page, () => selectedIds.value.join(','), detectMode], () => {
  if (detecting.value) return
  if (previewMode.value !== 'original') {
    if (!selectedIds.value.length) {
      previewMode.value = 'original'
      return
    }
    void refreshRemovedPreview()
  }
})

watch([() => selectedIds.value.join(','), scope, pageText, outputDir, detectMode], () => {
  output.value = ''
  removeWarnings.value = []
})

watch(page, () => {
  if (scope.value === 'current') {
    output.value = ''
    removeWarnings.value = []
  }
})

async function selectFile() {
  if (busy.value || detecting.value) return
  const picked = await open({
    multiple: false,
    filters: [{ name: 'PDF', extensions: ['pdf'] }],
  })
  if (typeof picked === 'string' && picked) {
    await loadFile(picked)
  }
}

async function selectDirectory() {
  if (busy.value) return
  const picked = await open({
    title: '选择去水印输出文件夹（仅选择文件夹）',
    directory: true,
    multiple: false,
  })
  if (typeof picked === 'string' && picked) {
    outputDir.value = picked
  }
}

function clearFile() {
  if (busy.value) return
  detectToken += 1
  previewToken += 1
  removeToken += 1
  detecting.value = false
  file.value = ''
  outputDir.value = ''
  output.value = ''
  scope.value = 'all'
  pageText.value = ''
  totalPages.value = 0
  page.value = 1
  candidates.value = []
  selectedIds.value = []
  focusedId.value = ''
  scannedPages.value = []
  detectError.value = ''
  scanOnlyWarning.value = ''
  hasDigitalSignatures.value = false
  detectWarnings.value = []
  removeWarnings.value = []
  previewMode.value = 'original'
  removedPreviewUrl.value = ''
  removedPreviewError.value = ''
  removedPreviewCount.value = 0
  removedPreviewLoading.value = false
}

function toggleCandidate(id, checked) {
  if (busy.value || detecting.value) return
  if (checked) {
    if (!selectedIds.value.includes(id)) selectedIds.value = [...selectedIds.value, id]
  } else {
    selectedIds.value = selectedIds.value.filter((x) => x !== id)
  }
}

function focusCandidate(item) {
  if (busy.value || detecting.value) return
  focusedId.value = item.id
  if (!candidatePresentOnPage(item, page.value) && item.samplePages?.length) {
    page.value = item.samplePages[0]
  }
}

function selectAllCandidates() {
  if (busy.value || detecting.value) return
  selectedIds.value = candidates.value.map((c) => c.id)
}

function clearSelectedCandidates() {
  if (busy.value || detecting.value) return
  selectedIds.value = []
}

async function switchToDeepMode() {
  await setDetectMode('deep')
}

function resolveTargetPages() {
  if (scope.value === 'all') return null
  if (scope.value === 'current') return [page.value]
  const pages = parsePageSelection(pageText.value, totalPages.value)
  if (!pages.length) {
    ElMessage.warning('请输入有效的页码范围，例如 7-558')
    return undefined
  }
  return pages
}

async function confirmRemove() {
  if (busy.value || detecting.value || !file.value || !selectedIds.value.length) return
  const pages = resolveTargetPages()
  if (pages === undefined) return
  const token = ++removeToken
  busy.value = true
  removeWarnings.value = []
  try {
    const res = await tauriCallSafe('remove_pdf_watermarks', {
      args: {
        inputPath: file.value,
        outputDir: outputDir.value || null,
        mode: detectMode.value,
        candidateIds: [...selectedIds.value],
        pages,
      },
    })
    if (token !== removeToken) return
    if (!res.ok) {
      ElMessage.error(userFacingError(res.error, '移除水印失败'))
      return
    }
    output.value = res.data?.outputPath || ''
    removeWarnings.value = Array.isArray(res.data?.warnings) ? res.data.warnings.filter(Boolean) : []
    const modified = Number(res.data?.pagesModified || 0)
    const removed = Number(res.data?.removedOccurrences || 0)
    if (removeWarnings.value.length) {
      ElMessage.warning(`已移除 ${removed} 处水印对象（影响 ${modified} 页），请注意侧栏提示`)
    } else {
      ElMessage.success(`已移除 ${removed} 处水印对象（影响 ${modified} 页）`)
    }
  } finally {
    if (token === removeToken) busy.value = false
  }
}

function openOutputFile() {
  if (output.value) openPathWithFeedback(output.value, '无法打开输出 PDF')
}

function openOutputFolder() {
  if (output.value) openPathWithFeedback(parentDir(output.value), '无法打开输出文件夹')
}

defineExpose({
  loadFile,
  clearFile,
  runDetect,
  setDetectMode,
  toggleCandidate,
  selectAllCandidates,
  clearSelectedCandidates,
  confirmRemove,
  refreshRemovedPreview,
  getPath: () => file.value,
  isBusy: () => busy.value || detecting.value,
  candidates,
  selectedIds,
  detectMode,
  scope,
  pageText,
  page,
  outputDir,
  previewMode,
  removedPreviewUrl,
  removedPreviewLoading,
  activeWarnings,
  output,
})
</script>

<style scoped>
.wm-workspace {
  display: flex;
  gap: 18px;
  height: 100%;
  min-height: 0;
  padding-top: 12px;
}

.wm-sidebar {
  flex: 0 0 364px;
  min-width: 300px;
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-height: 0;
  padding: 14px;
  background: var(--docsy-surface-elevated);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  box-shadow: var(--docsy-shadow-soft);
}

.wm-doc-header {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--docsy-border-subtle);
}

.wm-doc-title-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.wm-file-name {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--docsy-text-strong);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.wm-page-badge {
  flex-shrink: 0;
  font-size: 11.5px;
  font-variant-numeric: tabular-nums;
  padding: 2px 7px;
  border-radius: 999px;
  background: var(--docsy-surface-muted);
  color: var(--docsy-text-muted);
}

.wm-directory {
  max-width: min(360px, 40vw);
  color: var(--docsy-text-muted);
  font-size: 12px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.wm-mode-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.wm-segmented {
  display: inline-flex;
  padding: 2px;
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  gap: 2px;
}

.wm-seg-btn {
  border: 0;
  background: transparent;
  color: var(--docsy-text-muted);
  font-size: 12px;
  font-weight: 500;
  padding: 4px 10px;
  border-radius: 6px;
  cursor: pointer;
  transition: background-color 0.15s, color 0.15s, box-shadow 0.15s;
}

.wm-seg-btn:hover:not(:disabled) {
  color: var(--docsy-text-strong);
}

.wm-seg-btn.is-active {
  background: var(--docsy-surface-elevated);
  color: var(--docsy-primary);
  font-weight: 600;
  box-shadow: 0 1px 2px rgba(48, 41, 32, 0.08);
}

.wm-seg-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.wm-notice {
  padding: 8px 10px;
  border-radius: 6px;
  font-size: 12px;
  line-height: 1.5;
  flex-shrink: 0;
}

.wm-notice.is-warning {
  background: var(--docsy-conflict-yellow-bg);
  border: 1px solid var(--docsy-conflict-yellow-border);
  color: var(--docsy-conflict-yellow-fg);
}

.wm-notice.is-error {
  background: var(--docsy-danger-soft);
  border: 1px solid var(--docsy-danger-border);
  color: var(--docsy-danger);
}

.wm-list-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12.5px;
  color: var(--docsy-text-muted);
}

.wm-list-title strong {
  color: var(--docsy-text-strong);
  font-weight: 600;
}

.wm-list-tools {
  display: flex;
  align-items: center;
  gap: 5px;
}

.wm-text-btn {
  border: 0;
  background: transparent;
  padding: 0;
  font-size: 12px;
  color: var(--docsy-primary);
  cursor: pointer;
}

.wm-text-btn:hover:not(:disabled) {
  text-decoration: underline;
}

.wm-text-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.wm-dot-sep {
  color: var(--docsy-border-strong);
}

.wm-state-box {
  padding: 18px 14px;
  border: 1px dashed var(--docsy-border-strong);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface);
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.wm-state-text {
  font-size: 12.5px;
  color: var(--docsy-text-muted);
  line-height: 1.5;
}

.wm-link-btn {
  align-self: flex-start;
  border: 0;
  background: transparent;
  padding: 0;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--docsy-primary);
  cursor: pointer;
}

.wm-link-btn:hover {
  text-decoration: underline;
}

.wm-candidate-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
  overflow-y: auto;
  min-height: 0;
  flex: 1;
  padding-right: 2px;
}

.wm-candidate-card {
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  padding: 10px 12px;
  background: var(--docsy-surface);
  cursor: pointer;
  transition: border-color 0.15s, background-color 0.15s, box-shadow 0.15s;
  display: flex;
  flex-direction: column;
  gap: 7px;
}

.wm-candidate-card:hover {
  border-color: var(--docsy-border-strong);
  background: var(--docsy-surface-elevated);
}

.wm-candidate-card.is-selected {
  border-color: color-mix(in srgb, var(--docsy-primary) 55%, var(--docsy-border-subtle));
  background: color-mix(in srgb, var(--docsy-primary-soft) 52%, var(--docsy-surface-elevated));
}

.wm-candidate-card.is-focused {
  box-shadow: 0 0 0 1.5px var(--docsy-primary);
}

.wm-candidate-card.is-risk-high {
  border-left: 3px solid var(--docsy-danger);
}

.wm-card-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}

.wm-card-title {
  font-weight: 600;
  font-size: 13px;
  color: var(--docsy-text-strong);
}

.wm-card-pills {
  display: flex;
  gap: 4px;
  flex-shrink: 0;
}

.wm-pill {
  font-size: 11px;
  line-height: 1;
  padding: 3px 6px;
  border-radius: 4px;
  font-weight: 500;
}

.wm-pill.is-standard {
  background: var(--docsy-success-soft);
  color: var(--docsy-success);
}

.wm-pill.is-deep {
  background: var(--docsy-info-soft);
  color: var(--docsy-info);
}

.wm-pill.is-warn {
  background: var(--docsy-conflict-yellow-bg);
  color: var(--docsy-conflict-yellow-fg);
}

.wm-pill.is-danger {
  background: var(--docsy-danger-soft);
  color: var(--docsy-danger);
}

.wm-thumb-wrap {
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 8px 10px;
  border-radius: 6px;
  border: 1px solid var(--docsy-border-subtle);
  background-color: #faf8f4;
  background-image:
    linear-gradient(45deg, rgba(48, 41, 32, 0.06) 25%, transparent 25%),
    linear-gradient(-45deg, rgba(48, 41, 32, 0.06) 25%, transparent 25%),
    linear-gradient(45deg, transparent 75%, rgba(48, 41, 32, 0.06) 75%),
    linear-gradient(-45deg, transparent 75%, rgba(48, 41, 32, 0.06) 75%);
  background-size: 12px 12px;
  background-position: 0 0, 0 6px, 6px -6px, -6px 0;
}

.wm-thumb-img {
  max-width: 100%;
  max-height: 64px;
  object-fit: contain;
}

.wm-preview-text {
  font-size: 12px;
  line-height: 1.45;
  color: var(--docsy-text-strong);
  background: var(--docsy-surface-muted);
  padding: 6px 8px;
  border-radius: 6px;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  word-break: break-all;
}

.wm-card-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 10px;
  font-size: 11.5px;
  color: var(--docsy-text-muted);
  font-variant-numeric: tabular-nums;
}

.wm-card-sub {
  font-size: 11.5px;
  color: var(--docsy-text-muted);
}

.wm-overlap-hint {
  font-size: 11.5px;
  line-height: 1.45;
  color: var(--docsy-conflict-yellow-fg);
  background: var(--docsy-conflict-yellow-bg);
  padding: 5px 8px;
  border-radius: 5px;
}

.wm-scope-footer {
  padding-top: 10px;
  border-top: 1px solid var(--docsy-border-subtle);
}

.wm-scope-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.wm-scope-label {
  font-size: 12.5px;
  color: var(--docsy-text-muted);
  flex-shrink: 0;
}

.wm-preview-pane {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.wm-preview-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
  padding: 8px 12px;
  background: var(--docsy-surface-elevated);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
}

.wm-page-nav {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.wm-page-total {
  font-size: 12.5px;
  color: var(--docsy-text-muted);
  font-variant-numeric: tabular-nums;
}

.wm-page-status {
  font-size: 11.5px;
  padding: 2px 8px;
  border-radius: 999px;
}

.wm-page-status.is-hit {
  background: var(--docsy-danger-soft);
  color: var(--docsy-danger);
}

.wm-page-status.is-warn {
  background: var(--docsy-conflict-yellow-bg);
  color: var(--docsy-conflict-yellow-fg);
}

.wm-page-status.is-muted {
  background: var(--docsy-surface-muted);
  color: var(--docsy-text-muted);
}

.wm-preview-scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 14px;
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
}

.wm-preview-stage {
  display: flex;
  justify-content: center;
  align-items: flex-start;
  gap: 16px;
  min-height: 100%;
}

.wm-preview-stage.is-compare {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  align-items: start;
}

.wm-preview-col {
  width: 100%;
  max-width: 580px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}

.wm-preview-stage.is-compare .wm-preview-col {
  max-width: none;
}

.wm-col-label {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12px;
  font-weight: 600;
  color: var(--docsy-text-strong);
  padding: 0 2px;
}

.wm-col-sub {
  font-weight: 500;
  color: var(--docsy-success);
}

.wm-col-muted {
  font-weight: 400;
  color: var(--docsy-text-muted);
}

.wm-paper-shell :deep(.preview-stage) {
  padding: 0;
  background: transparent;
  border: 0;
  min-height: 0;
}

.wm-paper-shell :deep(.page-preview) {
  border-radius: 3px;
  box-shadow: 0 4px 18px rgba(48, 41, 32, 0.14);
}

.wm-overlay-layer {
  position: absolute;
  inset: 0;
  pointer-events: none;
}

.wm-highlight-box {
  position: absolute;
  border: 1.5px solid var(--docsy-danger);
  background: rgba(181, 82, 75, 0.14);
  border-radius: 2px;
  box-sizing: border-box;
  transition: background-color 0.15s, box-shadow 0.15s;
}

.wm-highlight-box.is-focused {
  border-width: 2px;
  background: rgba(181, 82, 75, 0.22);
  box-shadow: 0 0 0 2px rgba(181, 82, 75, 0.18);
}

.wm-rendered-shell {
  background: var(--docsy-preview-paper);
  border-radius: 3px;
  box-shadow: 0 4px 18px rgba(48, 41, 32, 0.14);
  min-height: 460px;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}

.wm-rendered-img {
  display: block;
  width: 100%;
  height: auto;
  object-fit: contain;
}

.wm-rendered-status {
  padding: 32px 16px;
  font-size: 13px;
  color: var(--docsy-text-muted);
  text-align: center;
}

.wm-rendered-status.is-error {
  color: var(--docsy-danger);
}

@media (max-width: 960px) {
  .wm-workspace {
    flex-direction: column;
    overflow: auto;
  }
  .wm-sidebar {
    flex: auto;
    min-width: 0;
  }
  .wm-preview-stage.is-compare {
    grid-template-columns: 1fr;
  }
}
</style>
