<template>
  <ToolWorkspaceShell
    title="PDF 水印识别与移除"
    description="支持标准水印检测与内容流深度检测，精准定位跨页重复文字、图片、表单、矢量与半透明水印，按对象指令级无损移除并保留正文排版与可搜索性。"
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
      description="自动识别标准水印及直接嵌入页面内容流的非标准文字、图片和半透明水印，支持前后对比预览与按项选择移除。"
    >
      <template #actions>
        <el-button type="primary" plain @click="selectFile">选择 PDF 文件</el-button>
      </template>
    </WorkspaceEmptyState>

    <div v-else class="wm-workspace">
      <div class="wm-sidebar">
        <div class="wm-file-bar">
          <div class="wm-file-name" :title="file">{{ fileName(file) }}</div>
          <el-tag v-if="totalPages > 0" size="small" type="info">{{ totalPages }} 页</el-tag>
        </div>

        <div class="wm-mode-row">
          <el-radio-group v-model="detectMode" size="small" :disabled="detecting || busy" @change="runDetect">
            <el-radio-button value="deep">深度检测</el-radio-button>
            <el-radio-button value="standard">标准检测</el-radio-button>
          </el-radio-group>
          <el-button size="small" :loading="detecting" :disabled="busy" @click="runDetect">重新检测</el-button>
        </div>

        <el-alert
          v-if="scanOnlyWarning"
          type="warning"
          :closable="false"
          show-icon
          class="wm-alert"
          :title="scanOnlyWarning"
        />
        <el-alert
          v-if="hasDigitalSignatures"
          type="warning"
          :closable="false"
          show-icon
          class="wm-alert"
          title="原文件包含电子签名/签章，移除水印后的输出副本中签名将失效（原文件不会被修改）。"
        />
        <el-alert
          v-if="detectError"
          type="error"
          :closable="false"
          show-icon
          class="wm-alert"
          :title="detectError"
        />

        <div class="wm-list-header">
          <strong v-if="detecting">正在分析页面内容流…</strong>
          <strong v-else>检测到 {{ candidates.length }} 个疑似水印</strong>
          <div v-if="candidates.length" class="wm-list-tools">
            <el-button link size="small" :disabled="busy" @click="selectAllCandidates">全选</el-button>
            <el-button link size="small" :disabled="busy" @click="clearSelectedCandidates">清空</el-button>
          </div>
        </div>

        <div v-if="detecting" class="wm-detecting-box">
          <el-skeleton :rows="4" animated />
        </div>

        <div v-else-if="!candidates.length" class="wm-empty-candidates">
          <div>当前模式下未检测到可分离的疑似水印。</div>
          <el-button
            v-if="detectMode === 'standard'"
            type="primary"
            link
            size="small"
            @click="switchToDeepMode"
          >
            切换到「深度检测」扫描内容流中的非标准水印
          </el-button>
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
              <div class="wm-card-badges">
                <el-tag size="small" :type="item.source === 'standard' ? 'success' : 'primary'" effect="plain">
                  {{ item.source === 'standard' ? '标准' : '深度' }}
                </el-tag>
                <el-tag v-if="item.riskLevel === 'high'" size="small" type="danger" effect="plain">防误删提示</el-tag>
                <el-tag v-else-if="item.riskLevel === 'medium'" size="small" type="warning" effect="plain">
                  请预览确认
                </el-tag>
              </div>
            </div>

            <div v-if="item.thumbnailDataUrl" class="wm-thumb-wrap">
              <img :src="item.thumbnailDataUrl" :alt="item.title" class="wm-thumb-img" />
            </div>
            <div v-if="item.previewText && !item.thumbnailDataUrl" class="wm-preview-text" :title="item.previewText">
              {{ item.previewText }}
            </div>

            <div class="wm-card-meta">
              <span>{{ item.positionLabel }}</span>
              <span v-if="item.opacity !== null && item.opacity !== undefined">
                · 不透明度 {{ Math.round(item.opacity * 100) }}%
              </span>
              <span>· {{ item.pageCount }}/{{ item.totalPages }} 页</span>
              <span v-if="item.fontSize">· {{ item.fontSize }}pt</span>
              <span v-if="Math.abs(item.rotationDeg || 0) >= 1">· {{ Math.round(item.rotationDeg) }}°</span>
            </div>

            <div v-if="item.overlapHint" class="wm-overlap-hint">{{ item.overlapHint }}</div>
            <div v-else-if="item.reasons?.length" class="wm-reasons">{{ item.reasons.slice(0, 3).join(' · ') }}</div>
          </div>
        </div>

        <div class="wm-scope-card">
          <div class="wm-scope-row">
            <span>应用范围</span>
            <el-select v-model="scope" size="small" :disabled="busy" style="width: 130px">
              <el-option label="全部页" value="all" />
              <el-option label="当前页" value="current" />
              <el-option label="指定页码" value="custom" />
            </el-select>
            <el-input
              v-if="scope === 'custom'"
              v-model="pageText"
              size="small"
              :disabled="busy"
              placeholder="例如 1-50, 100"
              style="flex: 1"
            />
          </div>
        </div>
      </div>

      <div class="wm-preview-pane">
        <div class="wm-preview-bar">
          <div class="wm-page-nav">
            <el-button-group size="small">
              <el-button :disabled="page <= 1" @click="page--">上一页</el-button>
              <el-button :disabled="page >= totalPages" @click="page++">下一页</el-button>
            </el-button-group>
            <el-input-number
              v-model="page"
              size="small"
              :min="1"
              :max="totalPages || 1"
              controls-position="right"
              style="width: 96px"
            />
            <span class="wm-page-total">/ {{ totalPages }} 页</span>
          </div>

          <el-radio-group v-model="previewMode" size="small">
            <el-radio-button value="original">原文预览</el-radio-button>
            <el-radio-button value="removed" :disabled="!selectedIds.length">移除效果预览</el-radio-button>
            <el-radio-button value="compare" :disabled="!selectedIds.length">前后对比</el-radio-button>
          </el-radio-group>
        </div>

        <div class="wm-preview-stage" :class="{ 'is-compare': previewMode === 'compare' }">
          <div v-if="previewMode === 'original' || previewMode === 'compare'" class="wm-preview-col">
            <div v-if="previewMode === 'compare'" class="wm-col-label">原文（第 {{ page }} 页）</div>
            <PdfJsPreview :file-path="file" :page="page" compact>
              <template #default>
                <div class="wm-overlay-layer">
                  <div
                    v-for="box in activeOverlayBoxes"
                    :key="box.id"
                    class="wm-highlight-box"
                    :class="{ 'is-focused': box.id === focusedId }"
                    :style="box.style"
                  >
                    <span class="wm-highlight-tag">{{ box.label }}</span>
                  </div>
                </div>
              </template>
            </PdfJsPreview>
          </div>

          <div v-if="previewMode === 'removed' || previewMode === 'compare'" class="wm-preview-col">
            <div v-if="previewMode === 'compare'" class="wm-col-label">
              移除效果预览
              <span v-if="removedPreviewCount > 0" class="wm-col-sub">（本页移除 {{ removedPreviewCount }} 处）</span>
            </div>
            <div class="wm-rendered-box">
              <div v-if="removedPreviewLoading" class="wm-rendered-status">正在生成真实移除预览…</div>
              <div v-else-if="removedPreviewError" class="wm-rendered-status is-error">{{ removedPreviewError }}</div>
              <img
                v-else-if="removedPreviewUrl"
                :src="removedPreviewUrl"
                alt="移除效果预览"
                class="wm-rendered-img"
              />
              <div v-else class="wm-rendered-status">请先勾选至少一个候选水印以预览移除效果</div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <template #actions>
      <el-button
        v-if="file"
        :disabled="!selectedIds.length || busy || detecting"
        @click="previewMode = previewMode === 'removed' ? 'original' : 'removed'"
      >
        {{ previewMode === 'removed' ? '原文预览' : '移除效果预览' }}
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
const scanOnlyWarning = ref('')
const hasDigitalSignatures = ref(false)
const scope = ref('all')
const pageText = ref('')

const previewMode = ref('original')
const removedPreviewUrl = ref('')
const removedPreviewCount = ref(0)
const removedPreviewLoading = ref(false)
const removedPreviewError = ref('')

let detectToken = 0
let previewToken = 0

const activeOverlayBoxes = computed(() =>
  candidates.value
    .filter((item) => selectedIds.value.includes(item.id) || item.id === focusedId.value)
    .map((item) => {
      const [x0, y0, x1, y1] = item.bboxNorm || [0, 0, 0, 0]
      const w = Math.max(0.02, x1 - x0)
      const h = Math.max(0.02, y1 - y0)
      return {
        id: item.id,
        label: item.title,
        style: {
          left: `${Math.min(0.98, Math.max(0, x0)) * 100}%`,
          top: `${Math.min(0.98, Math.max(0, y0)) * 100}%`,
          width: `${Math.min(1 - x0, w) * 100}%`,
          height: `${Math.min(1 - y0, h) * 100}%`,
        },
      }
    }),
)

async function loadFile(path) {
  if (!path) return false
  file.value = path
  output.value = ''
  detectError.value = ''
  candidates.value = []
  selectedIds.value = []
  focusedId.value = ''
  scanOnlyWarning.value = ''
  hasDigitalSignatures.value = false
  page.value = 1
  totalPages.value = 0
  previewMode.value = 'original'
  removedPreviewUrl.value = ''
  await runDetect()
  return true
}

async function runDetect() {
  if (!file.value) return
  const token = ++detectToken
  detecting.value = true
  detectError.value = ''
  output.value = ''
  try {
    const res = await tauriCallSafe('detect_pdf_watermarks', {
      args: {
        inputPath: file.value,
        mode: detectMode.value,
      },
    })
    if (token !== detectToken) return
    if (!res.ok) {
      detectError.value = userFacingError(res.error, '水印检测失败')
      candidates.value = []
      selectedIds.value = []
      return
    }
    const data = res.data || {}
    totalPages.value = Number(data.totalPages || 0)
    page.value = Math.min(Math.max(1, page.value), totalPages.value || 1)
    candidates.value = Array.isArray(data.candidates) ? data.candidates : []
    selectedIds.value = candidates.value.filter((c) => c.defaultSelected).map((c) => c.id)
    focusedId.value = candidates.value[0]?.id || ''
    scanOnlyWarning.value = data.scanOnlyWarning || ''
    hasDigitalSignatures.value = Boolean(data.hasDigitalSignatures)
    if (candidates.value[0]?.samplePages?.length) {
      page.value = candidates.value[0].samplePages[0]
    }
  } finally {
    if (token === detectToken) detecting.value = false
  }
}

async function refreshRemovedPreview() {
  if (!file.value || !selectedIds.value.length || previewMode.value === 'original') {
    removedPreviewUrl.value = ''
    removedPreviewError.value = ''
    removedPreviewCount.value = 0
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
  if (previewMode.value !== 'original') {
    if (!selectedIds.value.length) {
      previewMode.value = 'original'
      return
    }
    refreshRemovedPreview()
  }
})

async function selectFile() {
  const picked = await open({
    multiple: false,
    filters: [{ name: 'PDF', extensions: ['pdf'] }],
  })
  if (typeof picked === 'string' && picked) {
    await loadFile(picked)
  }
}

async function selectDirectory() {
  const picked = await open({ directory: true, multiple: false })
  if (typeof picked === 'string' && picked) {
    outputDir.value = picked
  }
}

function clearFile() {
  detectToken += 1
  previewToken += 1
  file.value = ''
  output.value = ''
  totalPages.value = 0
  page.value = 1
  candidates.value = []
  selectedIds.value = []
  focusedId.value = ''
  detectError.value = ''
  scanOnlyWarning.value = ''
  hasDigitalSignatures.value = false
  previewMode.value = 'original'
  removedPreviewUrl.value = ''
}

function toggleCandidate(id, checked) {
  if (checked) {
    if (!selectedIds.value.includes(id)) selectedIds.value = [...selectedIds.value, id]
  } else {
    selectedIds.value = selectedIds.value.filter((x) => x !== id)
  }
}

function focusCandidate(item) {
  focusedId.value = item.id
  if (item.samplePages?.length && !item.samplePages.includes(page.value)) {
    page.value = item.samplePages[0]
  }
}

function selectAllCandidates() {
  selectedIds.value = candidates.value.map((c) => c.id)
}

function clearSelectedCandidates() {
  selectedIds.value = []
}

async function switchToDeepMode() {
  detectMode.value = 'deep'
  await runDetect()
}

function resolveTargetPages() {
  if (scope.value === 'all') return null
  if (scope.value === 'current') return [page.value]
  const pages = parsePageSelection(pageText.value, totalPages.value)
  if (!pages.length) {
    ElMessage.warning('请输入有效的页码范围，例如 1-50, 100')
    return undefined
  }
  return pages
}

async function confirmRemove() {
  if (!file.value || !selectedIds.value.length) return
  const pages = resolveTargetPages()
  if (pages === undefined) return
  busy.value = true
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
    if (!res.ok) {
      ElMessage.error(userFacingError(res.error, '移除水印失败'))
      return
    }
    output.value = res.data?.outputPath || ''
    const modified = Number(res.data?.pagesModified || 0)
    const removed = Number(res.data?.removedOccurrences || 0)
    ElMessage.success(`已无损移除 ${removed} 处水印对象（影响 ${modified} 页）`)
  } finally {
    busy.value = false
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
  previewMode,
  removedPreviewUrl,
  output,
})
</script>

<style scoped>
.wm-workspace {
  display: grid;
  grid-template-columns: minmax(340px, 420px) minmax(0, 1fr);
  gap: 16px;
  min-height: 0;
  flex: 1;
}

.wm-sidebar {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-height: 0;
  overflow: hidden;
}

.wm-file-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.wm-file-name {
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.wm-directory {
  max-width: 240px;
  overflow: hidden;
  text-overflow: ellipsis;
}

.wm-mode-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.wm-alert {
  flex-shrink: 0;
}

.wm-list-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 13px;
}

.wm-list-tools {
  display: flex;
  gap: 6px;
}

.wm-detecting-box,
.wm-empty-candidates {
  padding: 16px;
  border: 1px dashed var(--el-border-color);
  border-radius: 8px;
  font-size: 13px;
  color: var(--el-text-color-secondary);
  display: flex;
  flex-direction: column;
  gap: 8px;
  align-items: flex-start;
}

.wm-candidate-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
  overflow-y: auto;
  min-height: 0;
  flex: 1;
  padding-right: 4px;
}

.wm-candidate-card {
  border: 1px solid var(--el-border-color);
  border-radius: 8px;
  padding: 10px 12px;
  background: var(--el-bg-color);
  cursor: pointer;
  transition: border-color 0.15s, background-color 0.15s;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.wm-candidate-card:hover {
  border-color: var(--el-color-primary-light-5);
}

.wm-candidate-card.is-selected {
  border-color: var(--el-color-primary);
  background: var(--el-color-primary-light-9);
}

.wm-candidate-card.is-focused {
  box-shadow: 0 0 0 1px var(--el-color-primary);
}

.wm-candidate-card.is-risk-high {
  border-left: 3px solid var(--el-color-danger);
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
}

.wm-card-badges {
  display: flex;
  gap: 4px;
  flex-shrink: 0;
}

.wm-thumb-wrap {
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 8px;
  border-radius: 6px;
  border: 1px solid var(--el-border-color-lighter);
  background-image:
    linear-gradient(45deg, rgba(128, 128, 128, 0.14) 25%, transparent 25%),
    linear-gradient(-45deg, rgba(128, 128, 128, 0.14) 25%, transparent 25%),
    linear-gradient(45deg, transparent 75%, rgba(128, 128, 128, 0.14) 75%),
    linear-gradient(-45deg, transparent 75%, rgba(128, 128, 128, 0.14) 75%);
  background-size: 12px 12px;
  background-position: 0 0, 0 6px, 6px -6px, -6px 0;
}

.wm-thumb-img {
  max-width: 100%;
  max-height: 76px;
  object-fit: contain;
}

.wm-preview-text {
  font-size: 12px;
  color: var(--el-text-color-primary);
  background: var(--el-fill-color-light);
  padding: 4px 8px;
  border-radius: 4px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.wm-card-meta {
  font-size: 12px;
  color: var(--el-text-color-secondary);
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

.wm-overlap-hint {
  font-size: 12px;
  color: var(--el-color-warning-dark-2);
  line-height: 1.4;
}

.wm-reasons {
  font-size: 11px;
  color: var(--el-text-color-placeholder);
}

.wm-scope-card {
  border-top: 1px solid var(--el-border-color-lighter);
  padding-top: 10px;
}

.wm-scope-row {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
}

.wm-preview-pane {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-height: 0;
  min-width: 0;
}

.wm-preview-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
}

.wm-page-nav {
  display: flex;
  align-items: center;
  gap: 8px;
}

.wm-page-total {
  font-size: 13px;
  color: var(--el-text-color-secondary);
}

.wm-preview-stage {
  display: grid;
  grid-template-columns: 1fr;
  gap: 12px;
  flex: 1;
  min-height: 0;
}

.wm-preview-stage.is-compare {
  grid-template-columns: 1fr 1fr;
}

.wm-preview-col {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-height: 0;
  min-width: 0;
}

.wm-col-label {
  font-size: 12px;
  font-weight: 600;
  color: var(--el-text-color-secondary);
}

.wm-col-sub {
  font-weight: 400;
  color: var(--el-color-success);
}

.wm-overlay-layer {
  position: absolute;
  inset: 0;
  pointer-events: none;
}

.wm-highlight-box {
  position: absolute;
  border: 1.5px dashed var(--el-color-danger);
  background: rgba(245, 108, 108, 0.14);
  border-radius: 2px;
  box-sizing: border-box;
}

.wm-highlight-box.is-focused {
  border-style: solid;
  border-width: 2px;
  background: rgba(245, 108, 108, 0.24);
}

.wm-highlight-tag {
  position: absolute;
  left: 0;
  top: -18px;
  font-size: 10px;
  line-height: 16px;
  padding: 0 4px;
  border-radius: 3px;
  background: var(--el-color-danger);
  color: #fff;
  white-space: nowrap;
}

.wm-rendered-box {
  flex: 1;
  min-height: 360px;
  border: 1px solid var(--el-border-color-lighter);
  border-radius: 8px;
  background: var(--el-fill-color-lighter);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 12px;
  overflow: auto;
}

.wm-rendered-img {
  max-width: 100%;
  max-height: 100%;
  object-fit: contain;
  box-shadow: 0 2px 12px rgba(0, 0, 0, 0.12);
  background: #fff;
}

.wm-rendered-status {
  font-size: 13px;
  color: var(--el-text-color-secondary);
}

.wm-rendered-status.is-error {
  color: var(--el-color-danger);
}

@media (max-width: 960px) {
  .wm-workspace {
    grid-template-columns: 1fr;
  }
  .wm-preview-stage.is-compare {
    grid-template-columns: 1fr;
  }
}
</style>
