<template>
  <ToolWorkspaceShell
    title="PDF 拆分"
    :hide-toolbar="!splitFile"
    description="翻页核对内容，按页码范围生成多个独立 PDF 文件。"
  >
    <template #toolbar>
      <el-button :disabled="splittingMerged" @click="selectSplitFile">选择 PDF 文件</el-button>
      <el-button :disabled="!splitFile || splittingMerged" @click="selectSplitOutputDir"
        >选择输出文件夹</el-button
      >
      <el-button :disabled="!splitFile || splittingMerged" @click="addSplitRange">添加页段</el-button>
      <el-button
        :disabled="!splitFile || splittingMerged || !activeSplitBatchSource"
        @click="openSplitBatchDialog"
        >批量分段</el-button
      >
      <ClearFileListButton
        v-if="splitFile"
        :link="false"
        plain
        size="default"
        label="清除文件"
        :disabled="splittingMerged"
        @clear="clearSplitFile"
      />
    </template>
    <div v-if="splitFile" class="path-line">
      <span class="path-badge">源文件</span><span>{{ splitFile }}</span>
    </div>
    <div v-if="splitOutputDir" class="path-line">
      <span class="path-badge">输出目录</span><span>{{ splitOutputDir }}</span>
    </div>

    <div v-if="splitFile" ref="splitMainRef" :inert="splittingMerged" class="split-main" :style="splitGridStyle">
      <section class="split-list-panel">
        <div class="split-options-row">
          <el-checkbox
            :model-value="removeBlankPages"
            @update:model-value="emit('update:removeBlankPages', $event)"
            >删除空白页</el-checkbox
          ><HelpTooltip
            content="勾选后移除确认空白的页面。Docsy 分隔页带专属标记；其他页面保守检查，含批注、表单或无法解析内容的页会保留。默认不删除。"
          />
          <span class="split-option-note">含批注或无法确认空白的页会保留。</span>
        </div>
        <el-alert
          v-if="splitValidationWarnings.length"
          type="warning"
          :closable="false"
          show-icon
          class="split-warning"
        >
          <template #title>页段需要核对（{{ splitValidationWarnings.length }}）</template>
          <ul class="warning-list">
            <li v-for="warning in splitValidationWarnings" :key="warning">{{ warning }}</li>
          </ul>
        </el-alert>
        <el-alert
          v-if="splitRunWarnings.length || splitFailedItems.length"
          :type="splitFailedItems.length ? 'error' : 'warning'"
          closable
          show-icon
          class="split-warning"
          @close="clearRunNotices"
        >
          <template #title>
            {{
              splitFailedItems.length
                ? `本次拆分有 ${splitFailedItems.length} 项失败（可调整后直接重新拆分）`
                : `上次拆分提示（${splitRunWarnings.length}）`
            }}
          </template>
          <ul class="warning-list">
            <li v-for="(item, idx) in splitFailedItems" :key="`fail-${idx}-${item.name}`">
              <strong>{{ item.name || `第 ${idx + 1} 段` }}</strong>：{{ item.message || '拆分失败' }}
            </li>
            <li v-for="(warning, idx) in splitRunWarnings" :key="`warn-${idx}-${warning}`">{{ warning }}</li>
          </ul>
        </el-alert>
        <el-table
          v-if="splitRanges.length"
          :data="splitRanges"
          size="small"
          border
          class="range-table"
          highlight-current-row
          @row-click="selectSplitRange"
        >
          <el-table-column width="42" align="center">
            <template #default="{ $index }">
              <button
                type="button"
                class="range-drag-handle"
                :data-split-reorder-index="$index"
                title="拖动调整页段顺序"
                @pointerdown.stop="splitReorder.start($index, $event)"
                @pointermove.stop="splitReorder.move"
                @pointerup.stop="splitReorder.finish"
                @pointercancel.stop="splitReorder.reset"
              >
                <el-icon><Rank /></el-icon>
              </button>
            </template>
          </el-table-column>
          <el-table-column label="文件名" min-width="115">
            <template #default="{ row }">
              <el-input v-model="row.name" size="small" aria-label="拆分文件名" @click.stop="selectSplitRange(row)" />
            </template>
          </el-table-column>
          <el-table-column label="起始页" width="88">
            <template #default="{ row }">
              <span
                class="split-page-cell"
                title="单击编辑页码，双击跳转预览"
                @click.stop="selectSplitRange(row)"
                @dblclick.stop="previewSplitRange(row, 'start')"
              >
                <el-input-number
                  v-model="row.pageStart"
                  aria-label="起始页"
                  :min="1"
                  :max="splitPreviewMaxPage"
                  size="small"
                  controls-position="right"
                  style="width: 76px"
                />
              </span>
            </template>
          </el-table-column>
          <el-table-column label="结束页" width="88">
            <template #default="{ row }">
              <span
                class="split-page-cell"
                title="单击编辑页码，双击跳转预览"
                @click.stop="selectSplitRange(row)"
                @dblclick.stop="previewSplitRange(row, 'end')"
              >
                <el-input-number
                  v-model="row.pageEnd"
                  aria-label="结束页"
                  :min="1"
                  :max="splitPreviewMaxPage"
                  size="small"
                  controls-position="right"
                  style="width: 76px"
                />
              </span>
            </template>
          </el-table-column>
          <el-table-column label="页数" width="48">
            <template #default="{ row }">{{ splitRangePageCount(row) || '-' }}</template>
          </el-table-column>
          <el-table-column label="状态" width="68">
            <template #default="{ row }">
              <el-tag :type="splitRangeStatus(row).type" size="small">{{ splitRangeStatus(row).text }}</el-tag>
            </template>
          </el-table-column>
          <el-table-column label="操作" width="110">
            <template #default="{ row, $index }">
              <el-button link type="primary" size="small" @click.stop="previewSplitRange(row)">预览</el-button>
              <el-button link type="primary" size="small" @click.stop="insertSplitRangeAfter($index)">续段</el-button>
              <el-button link type="danger" size="small" @click.stop="removeSplitRange($index)">移除</el-button>
            </template>
          </el-table-column>
        </el-table>
      </section>

      <div
        class="split-resizer"
        role="separator"
        aria-label="调整页段列表与预览宽度"
        aria-orientation="vertical"
        @pointerdown="startSplitResize"
      />

      <section class="split-preview">
        <div class="split-preview-head">
          <div>
            <span>页面预览</span>
            <div class="split-preview-status">
              当前页 {{ splitPreviewPage }} / {{ splitPreviewMaxPage }}
              <template v-if="splitPreviewPageRange">
                ·
                <el-tag size="small" :type="splitPreviewPositionTag.type" effect="light">
                  {{ splitPreviewPositionTag.label }}
                </el-tag>
                <span>{{ splitPreviewPageRange.pageStart }}–{{ splitPreviewPageRange.pageEnd }} 页</span>
                <el-input
                  v-model="splitPreviewPageRange.name"
                  size="small"
                  class="split-preview-name-input"
                  placeholder="输入当前段文件名"
                  aria-label="当前预览页所属文件名"
                  @focus="selectSplitRange(splitPreviewPageRange)"
                />
              </template>
              <span v-else>· 未分配页</span>
            </div>
          </div>
          <div class="split-preview-actions action-row">
            <div class="control-cluster" role="group" aria-label="预览翻页">
              <span class="toolbar-caption">浏览</span
              ><el-button-group>
                <el-button
                  size="small"
                  :disabled="splitPreviewPage <= 1"
                  title="往前跳 5 页（Shift + ←）"
                  @click="moveSplitPreviewPage(-5)"
                  >-5</el-button
                ><el-button size="small" :disabled="splitPreviewPage <= 1" @click="moveSplitPreviewPage(-1)"
                  >上一页</el-button
                ><el-button
                  size="small"
                  :disabled="splitPreviewPage >= splitPreviewMaxPage"
                  @click="moveSplitPreviewPage(1)"
                  >下一页</el-button
                ><el-button
                  size="small"
                  :disabled="splitPreviewPage >= splitPreviewMaxPage"
                  title="往后跳 5 页（Shift + →）"
                  @click="moveSplitPreviewPage(5)"
                  >+5</el-button
                > </el-button-group
              ><el-input-number
                v-model="splitPreviewPage"
                :min="1"
                :max="splitPreviewMaxPage"
                size="small"
                aria-label="预览页码"
              />
            </div>
            <div class="control-cluster" role="group" aria-label="拆分页段">
              <span class="toolbar-caption">拆分</span>
              <el-button
                size="small"
                type="primary"
                :disabled="splitPreviewPage <= 1 || isSplitPreviewAtRangeStart"
                :title="
                  splitPreviewPage <= 1
                    ? '已是文档首页'
                    : isSplitPreviewAtRangeStart
                      ? `第 ${splitPreviewPage} 页已是当前段首页`
                      : `以第 ${splitPreviewPage} 页作为新文件第 1 页，前段到第 ${splitPreviewPage - 1} 页（快捷键 [）`
                "
                @click="splitFromCurrentPage"
                >{{ isSplitPreviewAtRangeStart && splitPreviewPage > 1 ? '已是段首' : '从本页起新文件' }}</el-button
              >
              <el-button
                size="small"
                :disabled="splitPreviewPage >= splitPreviewMaxPage || isSplitNextAtRangeStart"
                :title="
                  splitPreviewPage >= splitPreviewMaxPage
                    ? '已是文档末页'
                    : isSplitNextAtRangeStart
                      ? `第 ${splitPreviewPage + 1} 页已是下段首页`
                      : `保留第 ${splitPreviewPage} 页为当前段末页，新文件从第 ${splitPreviewPage + 1} 页开始（快捷键 ]）`
                "
                @click="splitAfterCurrentPage"
                >{{ isSplitNextAtRangeStart ? '下页已分段' : '从下页起新文件' }}</el-button
              >
            </div>
            <div class="control-cluster" role="group" aria-label="设置页段边界">
              <el-button-group>
                <el-button size="small" :disabled="!selectedSplitRange" @click="setSelectedSplitStart"
                  >设为起始页</el-button
                ><el-button size="small" :disabled="!selectedSplitRange" @click="setSelectedSplitEnd"
                  >设为结束页</el-button
                >
              </el-button-group>
            </div>
            <el-button
              size="small"
              :disabled="!showSplitNextPreview && splitPreviewPage >= splitPreviewMaxPage"
              :aria-pressed="showSplitNextPreview"
              @click="emit('update:showSplitNextPreview', !showSplitNextPreview)"
            >
              {{ showSplitNextPreview ? '隐藏下一页预览' : '显示下一页预览' }}
            </el-button>
          </div>
        </div>
        <div class="split-preview-pages" :class="{ 'has-next-preview': showSplitNextPreview }">
          <PdfJsPreview
            v-if="active && splitFile"
            class="split-primary-preview"
            :file-path="splitFile"
            :page="splitPreviewPage"
            :scale="0.9"
            @error="(message) => ElMessage.error(message)"
          />
          <NextPageThumbnail
            v-if="showSplitNextPreview && active && splitFile"
            :file-path="splitFile"
            :page="splitPreviewPage"
            :max-page="splitPreviewMaxPage"
            :scale="0.9"
            show-split-action
            :split-disabled="isSplitNextAtRangeStart"
            @select="(page) => (splitPreviewPage = page)"
            @split-next="splitAfterCurrentPage"
            @error="(message) => ElMessage.error(message)"
          />
        </div>
      </section>
    </div>
    <WorkspaceEmptyState
      v-else
      scene="pdf-split"
      class="split-empty"
      title="等待选择 PDF"
      description="选择文件后，可以翻页预览并设置每个拆分文件的起止页。"
    >
      <template #actions>
        <el-button type="primary" plain :disabled="splittingMerged" @click="selectSplitFile">
          选择 PDF 文件
        </el-button>
      </template>
    </WorkspaceEmptyState>
    <template #actions>
      <el-button
        type="primary"
        @click="doSplitMerged"
        :loading="splittingMerged"
        :disabled="!splitRanges.length || !splitFile || !splitOutputDir || splitValidationWarnings.length > 0"
      >
        执行拆分
      </el-button>
      <el-button v-if="splitResultDir" @click="openToolPath(splitResultDir, '无法打开输出文件夹')"
        >打开文件夹</el-button
      >
      <FileContinueMenu
        :paths="splitResultPaths"
        source="PDF 拆分"
        exclude="pdf-split"
        :disabled="splittingMerged"
      />
    </template>
    <BatchSplitDialog
      v-model="splitBatchDialogVisible"
      :source="activeSplitBatchSource"
      :input-path="splitFile"
      :initial-page="splitPreviewPage"
      @apply="applyBatchSplitToRanges"
    />
  </ToolWorkspaceShell>
</template>

<script setup>
import { computed, onBeforeUnmount, onDeactivated, onMounted, ref, watch } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { ElMessage } from 'element-plus'
import { Rank } from '@element-plus/icons-vue'
import ClearFileListButton from '../../../shared/components/ClearFileListButton.vue'
import FileContinueMenu from '../../../shared/components/FileContinueMenu.vue'
import HelpTooltip from '../../../shared/components/HelpTooltip.vue'
import ToolWorkspaceShell from '../../../shared/components/ToolWorkspaceShell.vue'
import WorkspaceEmptyState from '../../../shared/components/WorkspaceEmptyState.vue'
import BatchSplitDialog from '../../../shared/pdf-tools/components/BatchSplitDialog.vue'
import NextPageThumbnail from '../../../shared/pdf-tools/components/NextPageThumbnail.vue'
import PdfJsPreview from '../../../shared/pdf-tools/components/PdfJsPreview.vue'
import { splitRangeWarnings } from '../../../shared/pdf-tools/composables/usePdfSplitRanges.js'
import { usePointerReorder } from '../../../core/composables/usePointerReorder.js'
import { fileName, parentDir, stripPdf } from '../../../core/filePath.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import {
  buildRangeAfter,
  insertRangeAfter,
  insertRangeAtPage,
  navigatePage,
  setRangeEnd,
  setRangeStart,
} from '../../../core/pdfUtils.js'
import { getPdfPageCount, tauriCallSafe, userFacingError } from '../../../core/tauriBridge.js'

const props = defineProps({
  active: { type: Boolean, default: true },
  removeBlankPages: { type: Boolean, default: false },
  splitPreviewRatio: { type: Number, default: 0.42 },
  showSplitNextPreview: { type: Boolean, default: false },
})
const emit = defineEmits(['update:removeBlankPages', 'update:splitPreviewRatio', 'update:showSplitNextPreview'])

const splitFile = ref('')
const splitOutputDir = ref('')
const splitRanges = ref([])
const selectedSplitRangeIndex = ref(0)
const splittingMerged = ref(false)
const splitPreviewPage = ref(1)
const splitTotalPages = ref(1)
const splitResultDir = ref('')
const splitResultPaths = ref([])
const splitRunWarnings = ref([])
const splitFailedItems = ref([])
const splitMainRef = ref(null)
let stopSplitResize = null
let splitLoadRequest = 0

// Blocking validation warnings come strictly from range integrity; post-run warnings never lock the button.
const splitValidationWarnings = computed(() => splitRangeWarnings(splitRanges.value, splitTotalPages.value))
const splitPreviewMaxPage = computed(() => Math.max(1, splitTotalPages.value || 1))
const selectedSplitRange = computed(() => splitRanges.value[selectedSplitRangeIndex.value] || null)

function clampSplitPreviewRatio(value) {
  return Math.min(0.65, Math.max(0.3, Number(value) || 0.42))
}
const splitGridStyle = computed(() => {
  const preview = Math.round(clampSplitPreviewRatio(props.splitPreviewRatio) * 100)
  return { gridTemplateColumns: `minmax(360px, ${100 - preview}fr) 10px minmax(320px, ${preview}fr)` }
})

const splitReorder = usePointerReorder({
  itemCount: () => splitRanges.value.length,
  itemAttribute: 'data-split-reorder-index',
  onReorder: ({ from, to }) => reorderSplitRanges(from, to),
})

function clearRunNotices() {
  splitRunWarnings.value = []
  splitFailedItems.value = []
}

function invalidateSplitResults() {
  splitResultDir.value = ''
  splitResultPaths.value = []
}

watch(
  () => props.removeBlankPages,
  () => invalidateSplitResults(),
)

watch(
  splitRanges,
  () => {
    invalidateSplitResults()
  },
  { deep: true },
)

watch(
  () => props.active,
  (isActive) => {
    if (!isActive) {
      stopSplitResize?.()
      splitReorder.reset()
    }
  },
)

function normalizeSelectedPath(value) {
  return Array.isArray(value) ? value[0] : value
}

async function openToolPath(path, fallback) {
  if (path) await openPathWithFeedback(path, fallback)
}

async function selectSplitFile() {
  if (splittingMerged.value) return
  const selected = await open({
    multiple: false,
    filters: [{ name: 'PDF', extensions: ['pdf'] }],
  })
  if (selected) await loadSplitFile(normalizeSelectedPath(selected))
}

function clearSplitFile() {
  if (splittingMerged.value) return
  splitLoadRequest += 1
  splitFile.value = ''
  splitRanges.value = []
  splitTotalPages.value = 0
  splitPreviewPage.value = 1
  selectedSplitRangeIndex.value = 0
  splitOutputDir.value = ''
  invalidateSplitResults()
  clearRunNotices()
}

async function loadSplitFile(path) {
  if (!path || splittingMerged.value) return false
  const request = ++splitLoadRequest
  const pageCount = await getPdfPageCount(path)
  if (request !== splitLoadRequest) return false
  if (!pageCount.ok || Number(pageCount.data) < 1) {
    ElMessage.error(userFacingError(pageCount.error, '读取页数失败，已保留原拆分页段'))
    return false
  }
  invalidateSplitResults()
  clearRunNotices()
  splitFile.value = path
  splitPreviewPage.value = 1
  splitTotalPages.value = Number(pageCount.data)
  splitOutputDir.value = parentDir(path)
  splitRanges.value = [{ name: stripPdf(fileName(path)), pageStart: 1, pageEnd: splitTotalPages.value }]
  selectedSplitRangeIndex.value = 0
  return true
}

async function selectSplitOutputDir() {
  if (splittingMerged.value) return
  const selected = await open({
    title: '选择拆分输出文件夹（仅选择文件夹）',
    directory: true,
  })
  if (selected) {
    splitOutputDir.value = normalizeSelectedPath(selected)
    invalidateSplitResults()
  }
}

const splitBatchDialogVisible = ref(false)
const splitBatchTargetIndex = ref(0)
const activeSplitBatchSource = computed(() => {
  const index = Math.min(Math.max(0, selectedSplitRangeIndex.value), Math.max(0, splitRanges.value.length - 1))
  const range = splitRanges.value[index]
  if (!range || Number(range.pageEnd) <= Number(range.pageStart)) return null
  return range
})

function openSplitBatchDialog() {
  if (splittingMerged.value || !activeSplitBatchSource.value) return
  const index = Math.min(Math.max(0, selectedSplitRangeIndex.value), Math.max(0, splitRanges.value.length - 1))
  splitBatchTargetIndex.value = Math.max(0, index)
  splitBatchDialogVisible.value = true
}

function applyBatchSplitToRanges(payload) {
  const items = Array.isArray(payload?.items) ? payload.items : []
  if (!items.length) return
  const targetIndex = Math.min(Math.max(0, splitBatchTargetIndex.value), Math.max(0, splitRanges.value.length - 1))
  const mapped = items.map((item) => ({
    name: item.name,
    pageStart: Number(item.pageStart),
    pageEnd: Number(item.pageEnd),
  }))
  splitRanges.value.splice(targetIndex, 1, ...mapped)
  selectedSplitRangeIndex.value = targetIndex
  if (splitRanges.value[targetIndex]) previewSplitRange(splitRanges.value[targetIndex])
  splitBatchDialogVisible.value = false
}

function addSplitRange() {
  if (splittingMerged.value) return
  const item = buildRangeAfter(splitRanges.value, splitRanges.value.length - 1, splitPreviewMaxPage.value)
  splitRanges.value.push(item)
  previewSplitRange(item)
}

function selectSplitRange(row) {
  const index = splitRanges.value.indexOf(row)
  if (index >= 0) selectedSplitRangeIndex.value = index
}

function previewSplitRange(row, boundary = 'start') {
  selectSplitRange(row)
  const target = Number(boundary === 'end' ? row.pageEnd : row.pageStart)
  splitPreviewPage.value = Math.min(Math.max(1, target || 1), splitPreviewMaxPage.value)
}

const splitPreviewPageRange = computed(() => {
  const page = Number(splitPreviewPage.value || 1)
  return (
    splitRanges.value.find(
      (item) =>
        Number(item.pageStart) > 0 &&
        Number(item.pageEnd) >= Number(item.pageStart) &&
        page >= item.pageStart &&
        page <= item.pageEnd,
    ) || null
  )
})
const isSplitPreviewAtRangeStart = computed(() => {
  const page = Number(splitPreviewPage.value || 1)
  return splitRanges.value.some((item) => Number(item.pageStart) === page)
})
const isSplitNextAtRangeStart = computed(() => {
  const nextPage = Number(splitPreviewPage.value || 1) + 1
  return splitRanges.value.some((item) => Number(item.pageStart) === nextPage)
})
const splitPreviewPositionTag = computed(() => {
  const seg = splitPreviewPageRange.value
  const page = Number(splitPreviewPage.value || 1)
  if (!seg) return { label: '未分配', type: 'warning' }
  if (seg.pageStart === seg.pageEnd) return { label: '单页段', type: 'success' }
  if (page === seg.pageStart) return { label: '段首', type: 'success' }
  if (page === seg.pageEnd) return { label: '段尾', type: 'warning' }
  return { label: '段中', type: 'info' }
})

function moveSplitPreviewPage(delta) {
  if (splittingMerged.value) return
  splitPreviewPage.value = navigatePage(splitPreviewPage.value, delta, splitPreviewMaxPage.value)
}

function startSplitResize(event) {
  if (event.button !== 0 || !splitMainRef.value || splittingMerged.value) return
  event.preventDefault()
  const rect = splitMainRef.value.getBoundingClientRect()
  const update = (pointerEvent) => {
    emit('update:splitPreviewRatio', clampSplitPreviewRatio((rect.right - pointerEvent.clientX) / Math.max(1, rect.width)))
  }
  const finish = () => {
    window.removeEventListener('pointermove', update)
    window.removeEventListener('pointerup', finish)
    window.removeEventListener('pointercancel', finish)
    stopSplitResize = null
  }
  stopSplitResize?.()
  stopSplitResize = finish
  window.addEventListener('pointermove', update)
  window.addEventListener('pointerup', finish, { once: true })
  window.addEventListener('pointercancel', finish, { once: true })
  update(event)
}

function splitAtPreviewPage(page, displayPage = page) {
  if (splittingMerged.value) return
  const target = Math.min(splitPreviewMaxPage.value, Math.max(1, Math.round(Number(page || 1))))
  if (target <= 1 || target > splitPreviewMaxPage.value) return
  const alreadySplit = splitRanges.value.some((item) => Number(item.pageStart) === target)
  const index = insertRangeAtPage(splitRanges.value, target, splitPreviewMaxPage.value, {
    name: `文件${splitRanges.value.length + 1}`,
    reuseBoundary: true,
  })
  if (index < 0) return
  const displayed = Math.min(splitPreviewMaxPage.value, Math.max(1, Math.round(Number(displayPage || target))))
  const activeIndex = splitRanges.value.findIndex((item) => displayed >= item.pageStart && displayed <= item.pageEnd)
  selectedSplitRangeIndex.value = activeIndex >= 0 ? activeIndex : index
  splitPreviewPage.value = displayed
  if (alreadySplit) {
    ElMessage.info('此处已经分段，无需重复拆分')
  } else {
    const createdName = splitRanges.value[index]?.name ? `「${splitRanges.value[index].name}」` : ''
    ElMessage.success(`已从第 ${target} 页起新文件${createdName}（前段至第 ${target - 1} 页）`)
  }
}

function splitFromCurrentPage() {
  splitAtPreviewPage(splitPreviewPage.value)
}

function splitAfterCurrentPage() {
  if (splitPreviewPage.value >= splitPreviewMaxPage.value) return
  splitAtPreviewPage(Number(splitPreviewPage.value) + 1, splitPreviewPage.value)
}

function handleSplitShortcut(event) {
  if (event.isComposing || event.keyCode === 229) return
  if (!props.active || !splitFile.value || splittingMerged.value || event.ctrlKey || event.metaKey || event.altKey) return
  if (typeof document !== 'undefined' && document.querySelector('.el-overlay:not([style*="display: none"])')) return
  const tag = String(event.target?.tagName || '').toLowerCase()
  if (tag === 'input' || tag === 'textarea' || tag === 'select' || event.target?.isContentEditable) return
  if (event.key === 'ArrowLeft') moveSplitPreviewPage(event.shiftKey ? -5 : -1)
  else if (event.key === 'ArrowRight') moveSplitPreviewPage(event.shiftKey ? 5 : 1)
  else if (event.key === '[') splitFromCurrentPage()
  else if (event.key === ']') splitAfterCurrentPage()
  else return
  event.preventDefault()
}

function setSelectedSplitStart() {
  if (splittingMerged.value) return
  setRangeStart(selectedSplitRange.value, splitPreviewPage.value)
}

function setSelectedSplitEnd() {
  if (splittingMerged.value) return
  setRangeEnd(selectedSplitRange.value, splitPreviewPage.value)
}

function insertSplitRangeAfter(index) {
  if (splittingMerged.value) return
  const item = insertRangeAfter(splitRanges.value, index, splitPreviewMaxPage.value)
  previewSplitRange(item)
}

function removeSplitRange(index) {
  if (splittingMerged.value) return
  const items = splitRanges.value
  if (index < 0 || index >= items.length) return
  const [removed] = items.splice(index, 1)
  // Only expand a neighbor if it is genuinely contiguous in page space (safe after drag reorder).
  if (removed && items.length) {
    const rStart = Number(removed.pageStart || 0)
    const rEnd = Number(removed.pageEnd || 0)
    if (rStart > 0 && rEnd >= rStart) {
      const prevNeighbor = items.find((item) => Number(item.pageEnd) + 1 === rStart)
      const nextNeighbor = items.find((item) => Number(item.pageStart) === rEnd + 1)
      if (prevNeighbor) {
        prevNeighbor.pageEnd = rEnd
      } else if (nextNeighbor) {
        nextNeighbor.pageStart = rStart
      }
    }
  }
  selectedSplitRangeIndex.value = Math.min(selectedSplitRangeIndex.value, Math.max(0, items.length - 1))
}

function reorderSplitRanges(from, to) {
  if (splittingMerged.value) return
  if (from === to || from < 0 || to < 0 || from >= splitRanges.value.length || to >= splitRanges.value.length) return
  const [item] = splitRanges.value.splice(from, 1)
  splitRanges.value.splice(to, 0, item)
  selectedSplitRangeIndex.value = to
}

async function doSplitMerged() {
  if (splittingMerged.value) return
  if (!splitFile.value || !splitOutputDir.value || !splitRanges.value.length) return
  const warnings = splitRangeWarnings(splitRanges.value, splitTotalPages.value)
  if (warnings.length) {
    ElMessage.warning(`请先核对页段：${warnings[0]}`)
    return
  }
  splittingMerged.value = true
  invalidateSplitResults()
  clearRunNotices()
  try {
    const result = await tauriCallSafe('split_merged_evidence_pdf', {
      args: {
        inputPath: splitFile.value,
        outputDir: splitOutputDir.value,
        items: splitRanges.value,
        removeBlankPages: props.removeBlankPages,
      },
    })
    if (result.ok) {
      splitTotalPages.value = result.data.totalPages || splitTotalPages.value
      splitResultPaths.value = (result.data.outputs || []).map((item) => item.outputPath).filter(Boolean)
      splitRunWarnings.value = Array.isArray(result.data.warnings) ? result.data.warnings : []
      splitFailedItems.value = Array.isArray(result.data.failed) ? result.data.failed : []
      const failed = splitFailedItems.value.length
      const outputs = result.data.outputs?.length || 0
      if (outputs) splitResultDir.value = splitOutputDir.value
      const removedBlanks = (result.data.outputs || []).reduce(
        (sum, output) => sum + Number(output.removedBlankPages || 0),
        0,
      )
      const blankSuffix = removedBlanks > 0 ? `（已删除 ${removedBlanks} 个空白页）` : ''
      if (failed) {
        ElMessage.warning(`已拆分 ${outputs} 个，失败 ${failed} 个${blankSuffix}，请查看详情`)
      } else {
        ElMessage.success(`已拆分 ${outputs} 个 PDF${blankSuffix}`)
      }
    } else {
      ElMessage.error(userFacingError(result.error, 'PDF 拆分失败，请确认文件未损坏且页码范围正确'))
    }
  } finally {
    splittingMerged.value = false
  }
}

function splitRangePageCount(row) {
  const pageStart = Number(row?.pageStart || 0)
  const pageEnd = Number(row?.pageEnd || 0)
  return pageStart > 0 && pageEnd >= pageStart ? pageEnd - pageStart + 1 : 0
}

function splitRangeStatus(row) {
  const pageStart = Number(row?.pageStart || 0)
  const pageEnd = Number(row?.pageEnd || 0)
  const total = Number(splitTotalPages.value || 0)
  if (!String(row?.name || '').trim() || !pageStart || !pageEnd || pageStart > pageEnd || pageEnd > total) {
    return { type: 'danger', text: '错误' }
  }
  return { type: 'success', text: '正常' }
}

onMounted(() => {
  window.addEventListener('keydown', handleSplitShortcut)
})
onDeactivated(() => {
  stopSplitResize?.()
  splitReorder.reset()
})
onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleSplitShortcut)
  stopSplitResize?.()
  splitReorder.reset()
})

defineExpose({
  splitFile,
  splitOutputDir,
  splitRanges,
  splitTotalPages,
  splitPreviewPage,
  splitResultDir,
  splitResultPaths,
  splitValidationWarnings,
  splitRunWarnings,
  splitFailedItems,
  splittingMerged,
  splitBatchDialogVisible,
  activeSplitBatchSource,
  loadFile: loadSplitFile,
  loadSplitFile,
  clearFile: clearSplitFile,
  clearSplitFile,
  openSplitBatchDialog,
  applyBatchSplitToRanges,
  addSplitRange,
  removeSplitRange,
  reorderSplitRanges,
  splitFromCurrentPage,
  splitAfterCurrentPage,
  handleSplitShortcut,
  doSplitMerged,
  getPath: () => splitFile.value,
  isBusy: () => splittingMerged.value,
})
</script>

<style scoped>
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
.range-table {
  margin-top: 16px;
}
.range-table :deep(.cell) {
  padding-inline: 5px;
}
.range-table :deep(.el-button + .el-button) {
  margin-left: 3px;
}
.range-drag-handle {
  display: inline-grid;
  width: 28px;
  height: 28px;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--docsy-text-muted);
  cursor: grab;
  touch-action: none;
  place-items: center;
}
.range-drag-handle:active {
  color: var(--docsy-primary);
  cursor: grabbing;
}
.split-main {
  display: grid;
  gap: 0;
  align-items: start;
  margin-top: 4px;
}
.split-list-panel,
.split-preview {
  min-width: 0;
}
.split-list-panel {
  margin-right: 8px;
  overflow-x: auto;
}
.split-preview {
  position: sticky;
  top: 0;
  margin-left: 8px;
  padding: 12px 14px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
}
.split-resizer {
  align-self: stretch;
  min-height: 360px;
  border-radius: 999px;
  background: linear-gradient(
    90deg,
    transparent 3px,
    var(--docsy-border-subtle) 3px,
    var(--docsy-border-subtle) 7px,
    transparent 7px
  );
  cursor: col-resize;
  touch-action: none;
}
.split-resizer:hover {
  background: linear-gradient(
    90deg,
    transparent 3px,
    var(--docsy-primary) 3px,
    var(--docsy-primary) 7px,
    transparent 7px
  );
}
.split-warning {
  margin: 10px 0;
}
.split-options-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 14px;
  margin-bottom: 10px;
  padding: 10px 13px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
}
.split-option-note {
  color: var(--docsy-text-muted);
  font-size: 12px;
}
.warning-list {
  margin: 4px 0 0;
  padding-left: 18px;
  line-height: 1.5;
}
.split-preview-head {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 10px;
  margin-bottom: 10px;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--docsy-border-subtle);
  color: var(--docsy-text-strong);
  font-size: 13px;
  font-weight: 600;
}
.split-preview-status {
  margin-top: 4px;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  color: var(--docsy-text-muted);
  font-size: 12px;
  font-weight: 400;
  line-height: 1.4;
}
.split-preview-name-input {
  width: 170px;
}
.split-page-cell {
  display: inline-flex;
  align-items: center;
}
.split-preview-actions {
  display: flex;
  width: 100%;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 14px;
  justify-content: flex-start;
}
.split-preview-actions :deep(.el-button + .el-button) {
  margin-left: 0;
}
.split-preview-actions :deep(.el-button-group .el-button + .el-button) {
  margin-left: -1px;
}
.split-preview-pages {
  display: flex;
  align-items: flex-start;
  gap: 12px;
}
.split-primary-preview {
  flex: 1 1 auto;
  min-width: 0;
}
.split-empty {
  min-height: 100%;
}
@media (max-width: 960px) {
  .split-main {
    grid-template-columns: 1fr !important;
  }
  .split-resizer {
    display: none;
  }
  .split-list-panel,
  .split-preview {
    margin: 0;
  }
  .split-preview {
    margin-top: 16px;
  }
}
</style>
