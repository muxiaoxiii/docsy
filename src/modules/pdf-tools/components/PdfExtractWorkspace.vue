<template>
  <ToolWorkspaceShell
    title="提取 PDF 页面"
    :hide-toolbar="!extractFile"
    description="从一个 PDF 中挑选若干页导出，支持输入 3,7,12-15 这样的页码。"
  >
    <template #toolbar>
      <el-button :disabled="extractingPages" @click="selectExtractFile">选择 PDF 文件</el-button>
      <el-button :disabled="!extractFile || extractingPages" @click="selectExtractOutputDir"
        >选择输出文件夹</el-button
      >
      <ClearFileListButton
        v-if="extractFile"
        :link="false"
        plain
        size="default"
        label="清除文件"
        :disabled="extractingPages"
        @clear="clearExtractFile"
      />
    </template>
    <div v-if="extractFile" class="extract-workbench">
      <div class="extract-controls-panel">
        <div class="path-line">
          <span class="path-badge">源文件</span><span>{{ extractFile }}</span>
        </div>
        <div v-if="extractOutputDir" class="path-line">
          <span class="path-badge">输出目录</span><span>{{ extractOutputDir }}</span>
        </div>
        <el-alert
          v-if="extractNoticeMessage"
          type="warning"
          show-icon
          :closable="true"
          class="extract-notice"
          :title="extractNoticeMessage"
          @close="extractNoticeMessage = ''"
        />
        <div class="simple-tool-form">
          <div class="extract-preview-nav">
            <el-button-group>
              <el-button
                size="small"
                :disabled="extractingPages || extractPreviewPage <= 1"
                @click="extractPreviewPage = Math.max(1, (Number(extractPreviewPage) || 1) - 1)"
                >上一页</el-button
              >
              <el-button
                size="small"
                :disabled="extractingPages || extractPreviewPage >= extractTotalPages"
                @click="extractPreviewPage = Math.min(extractTotalPages || 1, (Number(extractPreviewPage) || 1) + 1)"
                >下一页</el-button
              >
            </el-button-group>
            <el-input-number
              v-model="extractPreviewPage"
              size="small"
              :min="1"
              :max="extractTotalPages || 1"
              :disabled="extractingPages"
              controls-position="right"
              style="width: 96px"
              aria-label="提取预览页码"
              @change="(val) => (extractPreviewPage = Math.min(extractTotalPages || 1, Math.max(1, Number(val) || 1)))"
            />
            <span class="path-hint">/ {{ extractTotalPages || '-' }} 页</span>
            <el-button
              size="small"
              :type="extractCurrentPageSelected ? 'warning' : 'primary'"
              plain
              :disabled="extractingPages || !extractTotalPages"
              @click="toggleExtractPreviewPage"
            >
              {{
                extractCurrentPageSelected
                  ? `移出第 ${safePreviewPage} 页`
                  : `加入第 ${safePreviewPage} 页`
              }}
            </el-button>
          </div>
          <el-input
            v-model="extractPageText"
            :disabled="extractingPages"
            placeholder="例如：3,7,12-15"
            clearable
            @keyup.enter="doExtractPages"
          >
            <template #prepend>页码</template>
          </el-input>
          <div class="extract-quick-actions">
            <el-button size="small" :disabled="extractingPages" @click="applyExtractQuickPages('odd')"
              >奇数页</el-button
            >
            <el-button size="small" :disabled="extractingPages" @click="applyExtractQuickPages('even')"
              >偶数页</el-button
            >
            <el-button size="small" :disabled="extractingPages" @click="applyExtractQuickPages('all')"
              >全部页</el-button
            >
            <el-button
              size="small"
              :disabled="extractingPages || !extractPageText"
              @click="applyExtractQuickPages('clear')"
              >清空</el-button
            >
          </div>
          <div v-if="extractPageText.trim() && !extractSelectedPages.length" class="extract-invalid-hint">
            页码格式无效或超出总页数（1–{{ extractTotalPages }}），请修改后重试。
          </div>
          <div v-else class="path-hint">
            共 {{ extractTotalPages || '-' }} 页；当前已选
            {{ extractSelectedPages.length }} 页，重复页会自动忽略。
          </div>
        </div>
      </div>
      <div class="extract-preview-panel">
        <PdfJsPreview
          v-if="active && extractFile"
          :file-path="extractFile"
          :page="safePreviewPage"
          :scale="0.85"
          compact
          @error="(message) => ElMessage.error(message)"
        />
      </div>
    </div>
    <WorkspaceEmptyState
      v-else
      scene="pdf-extract"
      :celebrating="extractCelebrating"
      class="extract-empty"
      title="等待选择 PDF"
      description="选择文件后，可以翻页预览并选取单页或连续页码范围导出。"
    >
      <template #actions>
        <el-button type="primary" plain :disabled="extractingPages" @click="selectExtractFile">
          选择 PDF 文件
        </el-button>
      </template>
    </WorkspaceEmptyState>
    <template #actions>
      <el-button
        type="primary"
        :loading="extractingPages"
        :disabled="!extractFile || !extractTotalPages || !extractSelectedPages.length"
        @click="doExtractPages"
      >
        导出选中页面<template v-if="extractSelectedPages.length">
          ({{ extractSelectedPages.length }} 页)</template
        >
      </el-button>
      <el-button v-if="extractResultPath" @click="openToolPath(extractResultPath, '无法打开导出的 PDF')"
        >打开文件</el-button
      >
      <el-button
        v-if="extractResultPath"
        @click="openToolPath(parentDir(extractResultPath), '无法打开输出文件夹')"
        >打开文件夹</el-button
      >
      <FileContinueMenu
        v-if="extractResultPath"
        :paths="[extractResultPath]"
        source="页面提取"
        exclude="pdf-extract"
        :disabled="extractingPages"
      />
    </template>
  </ToolWorkspaceShell>
</template>

<script setup>
import { computed, onBeforeUnmount, onDeactivated, ref, watch } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { ElMessage } from 'element-plus'
import ClearFileListButton from '../../../shared/components/ClearFileListButton.vue'
import FileContinueMenu from '../../../shared/components/FileContinueMenu.vue'
import ToolWorkspaceShell from '../../../shared/components/ToolWorkspaceShell.vue'
import WorkspaceEmptyState from '../../../shared/components/WorkspaceEmptyState.vue'
import PdfJsPreview from '../../../shared/pdf-tools/components/PdfJsPreview.vue'
import { createCelebrationTrigger, withMinimumDuration } from '../../../shared/animation.js'
import { parentDir } from '../../../core/filePath.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import { formatBackendNoticeMessage } from '../../../core/pdfBackendNotice.js'
import { parsePageSelection } from '../../../core/pdfUtils.js'
import { getPdfPageCount, tauriCallSafe, userFacingError } from '../../../core/tauriBridge.js'

defineProps({
  active: { type: Boolean, default: true },
})

const extractFile = ref('')
const extractOutputDir = ref('')
const extractPageText = ref('')
const extractTotalPages = ref(0)
const extractPreviewPage = ref(1)
const extractingPages = ref(false)
const extractResultPath = ref('')
const extractNoticeMessage = ref('')
const extractCelebrating = ref(false)
const triggerExtractCelebration = createCelebrationTrigger(extractCelebrating)
let extractLoadRequest = 0

const safePreviewPage = computed(() => {
  const num = Number(extractPreviewPage.value)
  if (!Number.isInteger(num) || num < 1) return 1
  return Math.min(extractTotalPages.value || 1, num)
})

const extractSelectedPages = computed(() =>
  extractTotalPages.value > 0
    ? parsePageSelection(extractPageText.value, extractTotalPages.value).filter(
        (p) => Number.isInteger(p) && p >= 1 && p <= extractTotalPages.value,
      )
    : [],
)
const extractCurrentPageSelected = computed(() => extractSelectedPages.value.includes(safePreviewPage.value))

watch(extractPageText, () => {
  extractResultPath.value = ''
  extractNoticeMessage.value = ''
})

function normalizeSelectedPath(value) {
  return Array.isArray(value) ? value[0] : value
}

async function openToolPath(path, fallback) {
  if (path) await openPathWithFeedback(path, fallback)
}

async function selectExtractFile() {
  if (extractingPages.value) return
  const selected = await open({
    multiple: false,
    filters: [{ name: 'PDF', extensions: ['pdf'] }],
  })
  if (!selected) return
  await loadExtractFile(normalizeSelectedPath(selected))
}

function clearExtractFile() {
  if (extractingPages.value) return
  extractLoadRequest += 1
  extractFile.value = ''
  extractPageText.value = ''
  extractTotalPages.value = 0
  extractPreviewPage.value = 1
  extractOutputDir.value = ''
  extractResultPath.value = ''
  extractNoticeMessage.value = ''
}

async function loadExtractFile(path) {
  if (!path || extractingPages.value) return false
  const request = ++extractLoadRequest
  const pageCount = await getPdfPageCount(path)
  if (request !== extractLoadRequest) return false
  if (!pageCount.ok || Number(pageCount.data) < 1) {
    ElMessage.error(userFacingError(pageCount.error, '读取页数失败，已保留原文件和设置'))
    return false
  }
  extractResultPath.value = ''
  extractNoticeMessage.value = ''
  extractFile.value = path
  extractPageText.value = ''
  extractTotalPages.value = Number(pageCount.data)
  extractPreviewPage.value = 1
  extractOutputDir.value = parentDir(path)
  return true
}

function formatCompactPages(pages) {
  const sorted = [...new Set(pages.map(Number).filter((p) => Number.isInteger(p) && p > 0))].sort((a, b) => a - b)
  if (!sorted.length) return ''
  const parts = []
  let start = sorted[0]
  let end = sorted[0]
  for (let i = 1; i < sorted.length; i += 1) {
    if (sorted[i] === end + 1) {
      end = sorted[i]
    } else {
      parts.push(start === end ? `${start}` : `${start}-${end}`)
      start = sorted[i]
      end = sorted[i]
    }
  }
  parts.push(start === end ? `${start}` : `${start}-${end}`)
  return parts.join(',')
}

function toggleExtractPreviewPage() {
  if (!extractTotalPages.value) return
  const page = safePreviewPage.value
  const current = extractSelectedPages.value
  const next = current.includes(page) ? current.filter((p) => p !== page) : [...current, page]
  extractPageText.value = formatCompactPages(next)
}

function applyExtractQuickPages(mode) {
  if (!extractTotalPages.value) return
  if (mode === 'clear') {
    extractPageText.value = ''
    return
  }
  if (mode === 'all') {
    extractPageText.value = extractTotalPages.value === 1 ? '1' : `1-${extractTotalPages.value}`
    return
  }
  const wantOdd = mode === 'odd'
  const pages = Array.from({ length: extractTotalPages.value }, (_, i) => i + 1).filter((p) =>
    wantOdd ? p % 2 === 1 : p % 2 === 0,
  )
  extractPageText.value = formatCompactPages(pages)
}

async function selectExtractOutputDir() {
  if (extractingPages.value) return
  const selected = await open({
    title: '选择提取输出文件夹（仅选择文件夹）',
    directory: true,
  })
  if (selected) {
    extractOutputDir.value = normalizeSelectedPath(selected)
    extractResultPath.value = ''
  }
}

async function doExtractPages() {
  if (extractingPages.value || !extractFile.value || !extractTotalPages.value) return
  const pages = extractSelectedPages.value.filter(
    (p) => Number.isInteger(p) && p >= 1 && p <= extractTotalPages.value,
  )
  if (!pages.length) {
    ElMessage.warning('请输入有效页码，例如：3,7,12-15')
    return
  }
  extractingPages.value = true
  extractNoticeMessage.value = ''
  try {
    const result = await withMinimumDuration(
      () =>
        tauriCallSafe('extract_pdf_pages', {
          input: extractFile.value,
          pages,
          outputDir: extractOutputDir.value || null,
        }),
      600,
    )
    if (result.ok) {
      extractResultPath.value = result.data.output_path
      extractNoticeMessage.value = formatBackendNoticeMessage(result.data)
      triggerExtractCelebration()
      ElMessage.success(`已导出：${result.data.output_path}`)
    } else {
      ElMessage.error(userFacingError(result.error, 'PDF 页面提取失败，请确认文件未损坏'))
    }
  } finally {
    extractingPages.value = false
  }
}

onDeactivated(() => triggerExtractCelebration.cancel?.())
onBeforeUnmount(() => triggerExtractCelebration.cancel?.())

defineExpose({
  extractFile,
  extractOutputDir,
  extractPageText,
  extractTotalPages,
  extractPreviewPage,
  extractSelectedPages,
  extractResultPath,
  extractNoticeMessage,
  loadFile: loadExtractFile,
  loadExtractFile,
  clearFile: clearExtractFile,
  clearExtractFile,
  toggleExtractPreviewPage,
  applyExtractQuickPages,
  doExtractPages,
  getPath: () => extractFile.value,
  isBusy: () => extractingPages.value,
})
</script>

<style scoped>
.extract-empty {
  flex: 1;
}
.extract-workbench {
  display: grid;
  grid-template-columns: minmax(320px, 1fr) minmax(300px, 420px);
  gap: 16px;
  align-items: start;
}
.extract-controls-panel {
  min-width: 0;
}
.extract-notice {
  margin-bottom: 10px;
}
.extract-preview-panel {
  min-width: 0;
  padding: 12px 14px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
}
.extract-preview-nav {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
.extract-quick-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.extract-invalid-hint {
  color: var(--docsy-danger);
  font-size: 12px;
  line-height: 1.45;
}
.path-line {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 10px;
  margin: 0 0 8px;
  border: 0;
  border-radius: var(--docsy-radius);
  background: color-mix(in srgb, var(--docsy-surface-muted) 52%, transparent);
  color: var(--docsy-text);
  font-size: 12.5px;
  line-height: 1.45;
  overflow-wrap: anywhere;
}
.path-line > span:last-child {
  min-width: 0;
}
.path-badge {
  flex-shrink: 0;
  padding: 2px 7px;
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
  color: var(--docsy-text-muted);
  font-size: 11px;
  font-weight: 600;
}
.path-hint {
  color: var(--docsy-text-muted);
  font-size: 12px;
  line-height: 1.4;
}
.simple-tool-form {
  display: flex;
  flex-direction: column;
  gap: 10px;
  max-width: 540px;
  margin-top: 12px;
  padding: 0 2px;
}
@media (max-width: 1020px) {
  .extract-workbench {
    grid-template-columns: 1fr;
  }
}
</style>
