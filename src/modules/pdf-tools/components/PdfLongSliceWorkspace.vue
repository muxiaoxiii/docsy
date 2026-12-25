<template>
  <ToolWorkspaceShell
    title="长图处理"
    :hide-toolbar="!longSliceFiles.length"
    description="将网页长截图、手机长截屏及长图 PDF 智能分页切片，按标准 A4 纸张排版生成易打印文档。"
  >
    <template #toolbar>
      <el-button v-if="longSliceFiles.length" :disabled="longSliceProcessing" @click="selectLongSliceFiles"
        >添加文件</el-button
      >
      <el-button v-if="longSliceFiles.length" :disabled="longSliceProcessing" @click="hf.openBatchHeaderDialog()">
        批量配置页眉页脚
      </el-button>
      <el-button v-if="longSliceFiles.length" :disabled="longSliceProcessing" @click="selectLongSliceOutputDir">
        {{ longSliceOutputDir ? '更改输出目录' : '选择输出目录' }}
      </el-button>
      <el-button
        v-if="longSliceEffectiveOutputDir"
        text
        class="merge-directory"
        :title="longSliceEffectiveOutputDir"
        :disabled="longSliceProcessing"
        @click="selectLongSliceOutputDir"
        >{{ longSliceEffectiveOutputDir }}</el-button
      >
    </template>

    <div class="long-slice-container" :class="{ 'has-files': longSliceFiles.length }">
      <FileQueuePanel
        class="long-slice-queue"
        :fill="!longSliceFiles.length"
        max-height="min(28vh, 260px)"
        scene="pdf-long-slice"
        :celebrating="longSliceCelebrating"
        empty-action-label="选择长图或文档"
        :items="longSliceFiles"
        :busy="longSliceProcessing"
        selectable
        :selected-index="selectedLongSliceIndex"
        empty-text="选择或拖入长截图图片（PNG/JPG/WebP/BMP/TIFF/GIF/SVG/HEIC）或长图 PDF"
        @empty-action="selectLongSliceFiles"
        @clear="clearLongSliceFiles"
        @remove="removeLongSliceFile"
        @select="onSelectLongSliceItem"
      >
        <template #meta="{ item }">
          <el-tag v-if="item.dimText" size="small" type="info">{{ item.dimText }}</el-tag>
          <el-tag
            v-if="item.overrides"
            size="small"
            type="warning"
            :title="item.overrides.headerTitle || item.overrides.footerText || '已独立配置页眉页脚'"
          >
            {{ item.overrides.headerTitle ? `独立 · ${item.overrides.headerTitle.slice(0, 12)}` : '独立页眉页脚' }}
          </el-tag>
          <el-tag v-else-if="item.captureMeta?.url" size="small" type="success">网页来源</el-tag>
          <el-tag v-if="item.vectorBadge" size="small" type="success">矢量</el-tag>
          <el-tag :type="item.statusType" size="small">{{ item.statusText }}</el-tag>
          <el-button
            v-if="item.outputPath"
            link
            type="primary"
            size="small"
            @click="openToolPath(item.outputPath, '无法打开输出文件')"
            >打开文件</el-button
          >
          <el-button
            v-if="item.outputPath"
            link
            type="primary"
            size="small"
            @click="openToolPath(parentDir(item.outputPath), '无法打开输出文件夹')"
            >打开文件夹</el-button
          >
          <FileContinueMenu
            v-if="item.outputPath"
            :paths="[item.outputPath]"
            source="长图处理"
            exclude="long-slice"
            size="small"
            :disabled="longSliceProcessing"
          />
        </template>
      </FileQueuePanel>

      <div v-if="longSliceFiles.length" class="long-slice-preview-card" v-loading="previewLoading">
        <div class="preview-header">
          <span class="preview-title">A4 打印预览</span>
          <el-checkbox
            v-if="currentLongSlicePreview && currentLongSlicePreview.totalPages > 1"
            v-model="compareNextSlice"
            :disabled="longSliceProcessing"
            @change="refreshPreview"
            >对照下一页</el-checkbox
          >
          <div class="preview-pagination" v-if="currentLongSlicePreview && currentLongSlicePreview.totalPages > 1">
            <el-button
              size="small"
              circle
              :disabled="longSliceProcessing || currentPreviewPage <= 1"
              @click="changePreviewPage(-1)"
              >&lt;</el-button
            >
            <span class="page-indicator">{{ currentPreviewPage }} / {{ currentLongSlicePreview.totalPages }}</span>
            <el-button
              size="small"
              circle
              :disabled="longSliceProcessing || currentPreviewPage >= currentLongSlicePreview.totalPages"
              @click="changePreviewPage(1)"
              >&gt;</el-button
            >
          </div>
        </div>

        <div class="a4-sheet-viewport" :class="{ 'is-comparing': compareNextSlice && nextLongSlicePreview }">
          <div class="a4-sheet-canvas" :class="[longSliceOrientation]">
            <img
              v-if="currentLongSlicePreview && currentLongSlicePreview.previewDataUrl"
              :src="currentLongSlicePreview.previewDataUrl"
              class="preview-image"
              alt="A4 Preview"
            />
            <div v-else-if="slicePreviewError" class="preview-placeholder" role="alert">
              {{ slicePreviewError }}<el-button size="small" @click="refreshPreview">重试预览</el-button>
            </div>
            <div v-else class="preview-placeholder">正在生成预览…</div>
          </div>
          <div
            v-if="compareNextSlice && nextLongSlicePreview"
            class="a4-sheet-canvas"
            :class="[longSliceOrientation]"
          >
            <img :src="nextLongSlicePreview.previewDataUrl" class="preview-image" alt="下一页打印预览" />
          </div>
        </div>

        <div class="preview-footer-info" v-if="currentLongSlicePreview">
          <span v-if="currentLongSlicePreview.isPdf && currentLongSlicePreview.sourcePageCount > 1">
            PDF 来源第 {{ currentLongSlicePreview.sourcePageIndex }} /
            {{ currentLongSlicePreview.sourcePageCount }} 页
          </span>
          <span v-if="currentLongSlicePreview.isPdf && currentLongSlicePreview.sourcePageCount > 1">·</span>
          <span>{{ currentLongSlicePreview.sourceWidth }} × {{ currentLongSlicePreview.sourceHeight }} px</span>
          <span>·</span>
          <span>预计 {{ currentLongSlicePreview.totalPages }} 页</span>
        </div>
      </div>

      <div class="long-slice-options-panel">
        <el-form label-position="top" size="small" :disabled="longSliceProcessing">
          <el-form-item label="纸张方向与留白">
            <div class="opt-row">
              <el-radio-group v-model="longSliceOrientation" @change="schedulePreviewRefresh">
                <el-radio-button value="portrait">纵向 (A4)</el-radio-button>
                <el-radio-button value="landscape">横向 (A4)</el-radio-button>
              </el-radio-group>
              <el-select v-model="longSliceMarginMm" style="width: 130px" @change="schedulePreviewRefresh">
                <el-option label="无留白 (0mm)" :value="0" />
                <el-option label="窄边距 (5mm)" :value="5" />
                <el-option label="标准边距 (10mm)" :value="10" />
                <el-option label="装订边距 (15mm)" :value="15" />
              </el-select>
            </div>
          </el-form-item>

          <el-form-item label="内容宽度与对齐">
            <div class="opt-row">
              <el-radio-group v-model="longSliceWidthMode" @change="schedulePreviewRefresh">
                <el-radio-button value="fit">满版宽度</el-radio-button>
                <el-radio-button value="phone">手机适中 (55%)</el-radio-button>
                <el-radio-button value="custom">自定义</el-radio-button>
              </el-radio-group>
              <el-radio-group v-model="longSliceAlignment" @change="schedulePreviewRefresh">
                <el-radio-button value="left">靠左</el-radio-button>
                <el-radio-button value="center">居中</el-radio-button>
                <el-radio-button value="right">靠右</el-radio-button>
              </el-radio-group>
            </div>
            <div v-if="longSliceWidthMode === 'custom'" class="slider-row">
              <el-slider v-model="longSliceCustomWidth" :min="40" :max="100" @change="schedulePreviewRefresh" />
              <span class="slider-val">{{ longSliceCustomWidth }}%</span>
            </div>
          </el-form-item>

          <el-form-item label="切片防腰斩与重叠">
            <div class="opt-row align-center">
              <el-checkbox v-model="longSliceSmartCut" @change="schedulePreviewRefresh">
                智能防腰斩 (自动寻找空白缝隙)
              </el-checkbox>
              <div class="overlap-box">
                <span>相邻重叠:</span>
                <el-input-number
                  v-model="longSliceOverlapMm"
                  :min="0"
                  :max="15"
                  :step="1"
                  style="width: 80px"
                  @change="schedulePreviewRefresh"
                />
                <span>mm</span>
              </div>
            </div>
            <div class="long-slice-note">
              重叠内容会同时出现在上一页末尾和下一页开头；照片或无明显空白的页面仍可能被切开，请翻页核对。
            </div>
          </el-form-item>

          <el-form-item label="导出画质与文件体积">
            <div class="opt-row">
              <el-select v-model="longSliceQualityPreset" style="width: 100%" @change="schedulePreviewRefresh">
                <el-option label="均衡推荐（200 DPI JPEG · 大幅瘦身且打印清晰）" value="balanced" />
                <el-option label="清晰打印（300 DPI JPEG · 适合极小字/印章）" value="print" />
                <el-option label="轻量分享（150 DPI JPEG · 最小体积）" value="compact" />
                <el-option label="无损原图（Flate 编码 · 体积较大）" value="lossless" />
              </el-select>
            </div>
            <div v-if="longSliceHasPdfFiles" class="opt-row mt-2">
              <el-checkbox v-model="longSlicePdfVector" @change="schedulePreviewRefresh">
                PDF 矢量保真切片（保留可选/可搜索文字与小体积）
              </el-checkbox>
            </div>
          </el-form-item>

          <div class="header-footer-settings">
            <div class="settings-group-header">
              <div class="settings-group-title">页眉与页脚设置</div>
              <el-radio-group v-if="selectedLongSliceItem" v-model="hf.headerScope.value" size="small">
                <el-radio-button value="global">全局默认</el-radio-button>
                <el-radio-button value="file">当前文件自定义</el-radio-button>
              </el-radio-group>
            </div>
            <div v-if="selectedLongSliceItem && hf.headerScope.value === 'file'" class="per-file-banner">
              <span>正在独立配置「{{ selectedLongSliceItem.name }}」的页眉页脚</span>
              <el-button size="small" text type="primary" @click="hf.resetSelectedOverrides()"
                >恢复跟随全局</el-button
              >
            </div>

            <div class="collapse-block">
              <div class="sub-heading">
                <el-checkbox v-model="hf.activeHeaderEnabled.value" @change="schedulePreviewRefresh"
                  >开启页眉</el-checkbox
                >
              </div>
              <div v-if="hf.activeHeaderEnabled.value" class="sub-fields">
                <el-input
                  v-model="hf.activeHeaderTitle.value"
                  placeholder="网页标题或来源网址（可选，支持 {filename}/{title}/{url}）"
                  clearable
                  size="small"
                  @change="schedulePreviewRefresh"
                />
                <div class="placeholder-chips">
                  <span class="placeholder-chips-label">插入变量：</span>
                  <button
                    v-for="token in hf.LONG_SLICE_PLACEHOLDERS"
                    :key="token"
                    type="button"
                    class="placeholder-chip"
                    @click="hf.appendPlaceholder(token, 'header')"
                  >
                    {{ token }}
                  </button>
                </div>
                <div class="opt-row mt-2">
                  <el-checkbox v-model="hf.activeHeaderDate.value" @change="schedulePreviewRefresh"
                    >打印日期</el-checkbox
                  >
                  <el-checkbox
                    v-model="hf.activeHeaderDatePrefix.value"
                    :disabled="!hf.activeHeaderDate.value"
                    @change="schedulePreviewRefresh"
                  >
                    带“打印日期：”前缀
                  </el-checkbox>
                </div>
                <el-input
                  v-if="hf.activeHeaderDate.value"
                  v-model="hf.activeCustomDate.value"
                  class="mt-2"
                  placeholder="自定义打印日期（如 2026-12-08，留空默认为今天）"
                  clearable
                  size="small"
                  @change="schedulePreviewRefresh"
                />
              </div>
            </div>

            <div class="collapse-block mt-3">
              <div class="sub-heading">
                <el-checkbox v-model="hf.activeFooterEnabled.value" @change="schedulePreviewRefresh"
                  >开启页脚与页码</el-checkbox
                >
              </div>
              <div v-if="hf.activeFooterEnabled.value" class="sub-fields">
                <label class="field-label" for="long-slice-footer-note">页脚左侧备注（可选）</label>
                <el-input
                  id="long-slice-footer-note"
                  v-model="hf.activeFooterText.value"
                  placeholder="可选：来源网址或案件备注（填写后页码自动靠右）"
                  clearable
                  size="small"
                  @change="schedulePreviewRefresh"
                />
                <label class="field-label" for="long-slice-footer-template">页码模板</label>
                <el-select
                  id="long-slice-footer-template"
                  v-model="hf.activeFooterNumberStyle.value"
                  style="width: 100%"
                  @change="schedulePreviewRefresh"
                >
                  <el-option
                    v-for="preset in hf.footerPresetOptions.value"
                    :key="preset.value"
                    :label="preset.label"
                    :value="preset.value"
                  />
                </el-select>
                <label class="field-label" for="long-slice-footer-digits">数字形式</label>
                <el-select
                  id="long-slice-footer-digits"
                  v-model="hf.activeFooterDigitStyle.value"
                  style="width: 100%"
                  @change="schedulePreviewRefresh"
                >
                  <el-option
                    v-for="style in hf.PAGE_NUMBER_STYLES"
                    :key="style.value"
                    :label="`${style.label}（${style.sample}）`"
                    :value="style.value"
                  />
                </el-select>
                <el-checkbox
                  v-model="hf.footerShowTotal.value"
                  class="footer-total-toggle"
                  @change="hf.onFooterShowTotalChange()"
                  >显示总页数</el-checkbox
                >
                <div class="footer-format-preview">示例：{{ hf.footerPreview.value }}</div>
              </div>
            </div>
          </div>
        </el-form>
      </div>
    </div>

    <template #actions>
      <el-button v-if="longSliceProcessing" type="danger" plain @click="stopLongSlice">停止切片</el-button>
      <el-button
        type="primary"
        @click="batchProcessLongSlice"
        :loading="longSliceProcessing"
        :disabled="longSliceFiles.length === 0"
      >
        切片导出 {{ longSliceFiles.length }} 个文件
      </el-button>
    </template>

    <LongSliceBatchHeaderDialog
      ref="batchDialogRef"
      v-model="hf.batchHeaderDialogVisible.value"
      :rows="hf.batchHeaderRows.value"
      :footer-preset-options="hf.allFooterPresetOptions.value"
      :global-defaults="hf.snapshotGlobal()"
      @apply="hf.applyBatchHeaderRows"
    />
  </ToolWorkspaceShell>
</template>

<script setup>
import { computed, onBeforeUnmount, onDeactivated, ref } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { ElMessage, ElNotification } from 'element-plus'
import FileContinueMenu from '../../../shared/components/FileContinueMenu.vue'
import FileQueuePanel from '../../../shared/components/FileQueuePanel.vue'
import ToolWorkspaceShell from '../../../shared/components/ToolWorkspaceShell.vue'
import { createCelebrationTrigger, withMinimumDuration } from '../../../shared/animation.js'
import { useQueueCancellation } from '../../../core/composables/useQueueCancellation.js'
import { hasDesktopRuntime } from '../../../core/desktopRuntime.js'
import { fileName, parentDir } from '../../../core/filePath.js'
import { ensureImageImportReady, SUPPORTED_IMAGE_EXTENSIONS } from '../../../core/imageImportPreflight.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import * as tauriBridge from '../../../core/tauriBridge.js'
import { useLongSliceHeaderFooter } from '../composables/useLongSliceHeaderFooter.js'
import LongSliceBatchHeaderDialog from './LongSliceBatchHeaderDialog.vue'

const { tauriCallSafe, userFacingError } = tauriBridge
const callQuiet = (...args) => (tauriBridge.tauriCallQuiet || tauriCallSafe)(...args)

const LONG_SLICE_EXTENSIONS = new Set([...SUPPORTED_IMAGE_EXTENSIONS, 'pdf'])
function isLongSliceSupportedPath(path) {
  const ext = (
    String(path || '')
      .split('.')
      .pop() || ''
  ).toLowerCase()
  return LONG_SLICE_EXTENSIONS.has(ext)
}

const batchDialogRef = ref(null)
const longSliceFiles = ref([])
const longSliceProcessing = ref(false)
const longSliceOutputDir = ref('')
const selectedLongSliceIndex = ref(0)
const currentLongSlicePreview = ref(null)
const nextLongSlicePreview = ref(null)
const compareNextSlice = ref(false)
const currentPreviewPage = ref(1)
const previewLoading = ref(false)
const slicePreviewError = ref('')
const longSliceCelebrating = ref(false)
const triggerLongSliceCelebration = createCelebrationTrigger(longSliceCelebrating)
const longSliceCancellation = useQueueCancellation()
let longSlicePreviewRequestId = 0
let longSlicePreviewTimer = null

const longSliceOrientation = ref('portrait')
const longSliceMarginMm = ref(5)
const longSliceWidthMode = ref('fit')
const longSliceCustomWidth = ref(55)
const longSliceAlignment = ref('center')
const longSliceSmartCut = ref(true)
const longSliceOverlapMm = ref(0)
const longSliceQualityPreset = ref('balanced')
const longSlicePdfVector = ref(true)

const longSliceHasPdfFiles = computed(() => longSliceFiles.value.some((f) => /\.pdf$/i.test(f.path || '')))
const selectedLongSliceItem = computed(() => longSliceFiles.value[selectedLongSliceIndex.value] || null)
const longSliceEffectiveOutputDir = computed(() => {
  if (longSliceOutputDir.value) return longSliceOutputDir.value
  const current = longSliceFiles.value[selectedLongSliceIndex.value] || longSliceFiles.value[0]
  return parentDir(current?.path || '')
})

const hf = useLongSliceHeaderFooter({
  files: longSliceFiles,
  selectedItem: selectedLongSliceItem,
  onConfigChange: schedulePreviewRefresh,
})

async function openToolPath(path, fallback) {
  if (path) await openPathWithFeedback(path, fallback)
}

function getLongSliceArgs(fileOrPath, outputDir = null) {
  const item =
    typeof fileOrPath === 'string' ? longSliceFiles.value.find((f) => f.path === fileOrPath) : fileOrPath || null
  const path = typeof fileOrPath === 'string' ? fileOrPath : item?.path || ''
  const eff = hf.resolveEffectiveHeaderFooter(item)
  return {
    inputPath: path,
    outputDir: outputDir || longSliceOutputDir.value || null,
    outputFilename: null,
    orientation: longSliceOrientation.value,
    marginMm: Number(longSliceMarginMm.value) || 0,
    contentWidthMode: longSliceWidthMode.value,
    customWidthPercent: Number(longSliceCustomWidth.value) || 55,
    alignment: longSliceAlignment.value,
    smartCut: Boolean(longSliceSmartCut.value),
    overlapMm: Number(longSliceOverlapMm.value) || 0,
    qualityPreset: longSliceQualityPreset.value,
    pdfMode: longSlicePdfVector.value ? 'vector' : 'raster',
    ...eff,
    metadataTitle: item?.captureMeta?.title || null,
    metadataUrl: item?.captureMeta?.url || null,
  }
}

async function refreshPreview() {
  clearTimeout(longSlicePreviewTimer)
  longSlicePreviewTimer = null
  const requestId = ++longSlicePreviewRequestId
  const current = longSliceFiles.value[selectedLongSliceIndex.value]
  slicePreviewError.value = ''
  currentLongSlicePreview.value = null
  nextLongSlicePreview.value = null
  if (!current) {
    previewLoading.value = false
    return
  }
  previewLoading.value = true
  try {
    const args = getLongSliceArgs(current.path)
    const res = await tauriCallSafe('preview_long_slice', {
      args,
      previewPage: currentPreviewPage.value,
    })
    if (requestId !== longSlicePreviewRequestId) return
    if (res.ok && res.data) {
      currentLongSlicePreview.value = res.data
      currentPreviewPage.value = res.data.previewPage || res.data.preview_page || 1
      const w = res.data.sourceWidth ?? res.data.source_width
      const h = res.data.sourceHeight ?? res.data.source_height
      const pages = res.data.totalPages ?? res.data.total_pages
      if (w && h) current.dimText = `${w} × ${h}`
      if (pages) current.statusText = `预计 ${pages} 页`
      current.statusType = 'info'
      if (compareNextSlice.value && currentPreviewPage.value < pages) {
        const next = await tauriCallSafe('preview_long_slice', { args, previewPage: currentPreviewPage.value + 1 })
        if (requestId !== longSlicePreviewRequestId) return
        if (next.ok) nextLongSlicePreview.value = next.data
      }
    } else {
      slicePreviewError.value = userFacingError(res.error, '无法生成当前文件的预览')
      current.statusText = '解析失败'
      current.statusType = 'danger'
    }
  } catch (err) {
    if (requestId === longSlicePreviewRequestId) slicePreviewError.value = userFacingError(err, '预览失败')
  } finally {
    if (requestId === longSlicePreviewRequestId) previewLoading.value = false
  }
}

function schedulePreviewRefresh() {
  longSlicePreviewRequestId++
  previewLoading.value = true
  clearTimeout(longSlicePreviewTimer)
  longSlicePreviewTimer = setTimeout(() => {
    longSlicePreviewTimer = null
    void refreshPreview()
  }, 250)
}

function cancelScheduledPreview() {
  clearTimeout(longSlicePreviewTimer)
  longSlicePreviewTimer = null
  longSlicePreviewRequestId++
}

function onSelectLongSliceItem(index) {
  if (longSliceProcessing.value) return
  selectedLongSliceIndex.value = index
  currentPreviewPage.value = 1
  void refreshPreview()
}

function changePreviewPage(delta) {
  if (!currentLongSlicePreview.value || longSliceProcessing.value) return
  const max = currentLongSlicePreview.value.totalPages || 1
  const target = Math.max(1, Math.min(max, currentPreviewPage.value + delta))
  if (target !== currentPreviewPage.value) {
    currentPreviewPage.value = target
    void refreshPreview()
  }
}

// Hydrate capture metadata for BOTH PDFs and image sidecars (.meta.json).
async function hydrateLongSliceItemMetadata(item) {
  if (!hasDesktopRuntime() || !item?.path) return
  const res = await callQuiet('inspect_long_slice_metadata', { inputPath: item.path })
  if (!res.ok || !res.data) return
  const { title, url, capturedAt } = res.data
  if (!title && !url && !capturedAt) return
  item.captureMeta = res.data
  if (!item.overrides) {
    item.overrides = hf.createCaptureOverridesFromMeta(res.data)
    if (selectedLongSliceItem.value?.path === item.path) {
      schedulePreviewRefresh()
    }
  }
}

function addLongSliceFiles(paths, metadataByPath = null, { selectLast = false } = {}) {
  if (longSliceProcessing.value) return 0
  const existing = new Set(longSliceFiles.value.map((f) => f.path))
  const newItems = paths
    .filter((p) => !existing.has(p) && isLongSliceSupportedPath(p))
    .map((p) => {
      const meta = metadataByPath?.[p] || null
      return {
        path: p,
        name: fileName(p),
        statusText: '待处理',
        statusType: 'info',
        dimText: '',
        outputPath: null,
        vectorBadge: false,
        captureMeta: meta,
        overrides: hf.createCaptureOverridesFromMeta(meta),
      }
    })
  if (!newItems.length) return 0
  const wasEmpty = longSliceFiles.value.length === 0
  longSliceFiles.value = [...longSliceFiles.value, ...newItems]
  for (const item of newItems) {
    if (!item.captureMeta) {
      void hydrateLongSliceItemMetadata(item)
    }
  }
  if (selectLast) {
    selectedLongSliceIndex.value = longSliceFiles.value.length - 1
    currentPreviewPage.value = 1
    void refreshPreview()
  } else if (wasEmpty) {
    selectedLongSliceIndex.value = 0
    currentPreviewPage.value = 1
    void refreshPreview()
  }
  return newItems.length
}

async function selectLongSliceFiles() {
  if (longSliceProcessing.value) return
  const selected = await open({
    title: '选择长图或 PDF 文档',
    multiple: true,
    filters: [
      { name: '长图与PDF文档', extensions: [...SUPPORTED_IMAGE_EXTENSIONS, 'pdf'] },
      { name: '图片文件', extensions: SUPPORTED_IMAGE_EXTENSIONS },
      { name: 'PDF 文档', extensions: ['pdf'] },
    ],
  })
  if (selected) {
    const paths = Array.isArray(selected) ? selected : [selected]
    if (!(await ensureImageImportReady(paths))) return
    addLongSliceFiles(paths)
  }
}

async function selectLongSliceOutputDir() {
  if (longSliceProcessing.value) return
  const selected = await open({
    title: '选择切片输出文件夹（仅选择文件夹）',
    directory: true,
  })
  if (selected) {
    longSliceOutputDir.value = Array.isArray(selected) ? selected[0] : selected
  }
}

function clearLongSliceFiles() {
  if (longSliceProcessing.value) return
  cancelScheduledPreview()
  longSliceFiles.value = []
  currentLongSlicePreview.value = null
  nextLongSlicePreview.value = null
  slicePreviewError.value = ''
  selectedLongSliceIndex.value = 0
  currentPreviewPage.value = 1
  previewLoading.value = false
}

function removeLongSliceFile(index) {
  if (longSliceProcessing.value) return
  if (index < 0 || index >= longSliceFiles.value.length) return
  const prevSelected = selectedLongSliceIndex.value
  longSliceFiles.value.splice(index, 1)
  if (!longSliceFiles.value.length) {
    cancelScheduledPreview()
    currentLongSlicePreview.value = null
    nextLongSlicePreview.value = null
    slicePreviewError.value = ''
    selectedLongSliceIndex.value = 0
    currentPreviewPage.value = 1
    previewLoading.value = false
    return
  }
  if (index < prevSelected) {
    // Keep pointing at the same selected item without needlessly re-rendering it.
    selectedLongSliceIndex.value = prevSelected - 1
    return
  }
  if (index === prevSelected) {
    selectedLongSliceIndex.value = Math.min(prevSelected, longSliceFiles.value.length - 1)
    currentPreviewPage.value = 1
    void refreshPreview()
  }
}

function stopLongSlice() {
  longSliceCancellation.cancel()
  void callQuiet('cancel_all_operations')
}

async function batchProcessLongSlice() {
  if (longSliceProcessing.value || !longSliceFiles.value.length) return
  longSliceProcessing.value = true
  longSliceCancellation.reset()
  let successCount = 0
  let failedCount = 0
  try {
    for (const file of longSliceFiles.value) {
      if (longSliceCancellation.cancelled.value) break
      file.statusText = '切片中…'
      file.statusType = 'warning'
      file.outputPath = null
      file.vectorBadge = false
      const args = getLongSliceArgs(file)
      const res = await withMinimumDuration(() => tauriCallSafe('process_long_slice', { args }), 450)
      if (res.ok && res.data) {
        file.outputPath = res.data.outputPath
        file.vectorBadge = Boolean(res.data.usedVectorMode)
        file.statusText = `已生成 ${res.data.totalPages} 页`
        file.statusType = 'success'
        successCount++
      } else {
        const cancelled = /操作已取消/.test(String(res.error))
        if (cancelled) {
          longSliceCancellation.cancel()
          file.statusText = '已取消'
          file.statusType = 'info'
        } else {
          failedCount++
          file.statusText = '处理失败'
          file.statusType = 'danger'
          ElMessage.error(userFacingError(res.error, '长图切片处理失败'))
        }
      }
    }
    if (longSliceCancellation.cancelled.value) {
      ElMessage.warning(successCount ? `长图切片已停止，已完成 ${successCount} 个文件` : '长图切片已停止')
      if (successCount && !failedCount) triggerLongSliceCelebration()
    } else if (failedCount > 0) {
      ElNotification({
        title: '长图处理部分失败',
        message: successCount
          ? `成功 ${successCount} 个，失败 ${failedCount} 个，请查看失败项提示`
          : `共 ${failedCount} 个文件处理失败`,
        type: 'warning',
      })
    } else if (successCount > 0) {
      triggerLongSliceCelebration()
      ElNotification({
        title: '长图处理完成',
        message: `成功切片导出 ${successCount} 个 A4 文档`,
        type: 'success',
      })
    }
  } catch (err) {
    ElMessage.error('处理过程出现异常: ' + String(err))
  } finally {
    longSliceProcessing.value = false
  }
}

onDeactivated(() => {
  cancelScheduledPreview()
  triggerLongSliceCelebration.cancel?.()
})
onBeforeUnmount(() => {
  cancelScheduledPreview()
  triggerLongSliceCelebration.cancel?.()
  if (longSliceProcessing.value) stopLongSlice()
})

defineExpose({
  batchDialogRef,
  longSliceFiles,
  longSliceProcessing,
  longSliceOutputDir,
  longSliceEffectiveOutputDir,
  selectedLongSliceIndex,
  currentLongSlicePreview,
  nextLongSlicePreview,
  compareNextSlice,
  currentPreviewPage,
  previewLoading,
  slicePreviewError,
  longSliceOrientation,
  longSliceMarginMm,
  longSliceWidthMode,
  longSliceCustomWidth,
  longSliceAlignment,
  longSliceSmartCut,
  longSliceOverlapMm,
  longSliceQualityPreset,
  longSlicePdfVector,
  longSliceHeaderEnabled: hf.headerEnabled,
  longSliceHeaderTitle: hf.headerTitle,
  longSliceHeaderDate: hf.headerDate,
  longSliceHeaderDatePrefix: hf.headerDatePrefix,
  longSliceCustomDate: hf.customDate,
  longSliceFooterEnabled: hf.footerEnabled,
  longSliceFooterShowTotal: hf.footerShowTotal,
  longSliceFooterNumberStyle: hf.footerNumberStyle,
  longSliceFooterDigitStyle: hf.footerDigitStyle,
  longSliceFooterText: hf.footerText,
  longSliceFooterPresets: hf.footerPresets,
  longSliceFooterPresetOptions: hf.footerPresetOptions,
  longSliceFooterPreview: hf.footerPreview,
  longSliceHeaderScope: hf.headerScope,
  batchHeaderDialogVisible: hf.batchHeaderDialogVisible,
  batchHeaderRows: hf.batchHeaderRows,
  openBatchHeaderDialog: hf.openBatchHeaderDialog,
  applyBatchHeaderDialog: () => hf.applyBatchHeaderRows(),
  resetSelectedLongSliceOverrides: hf.resetSelectedOverrides,
  onLongSliceFooterShowTotalChange: hf.onFooterShowTotalChange,
  getLongSliceArgs,
  addFiles: addLongSliceFiles,
  addLongSliceFiles,
  clearLongSliceFiles,
  removeLongSliceFile,
  onSelectLongSliceItem,
  refreshPreview,
  schedulePreviewRefresh,
  batchProcessLongSlice,
  stopLongSlice,
  isBusy: () => longSliceProcessing.value,
})
</script>

<style scoped>
.merge-directory {
  max-width: min(420px, 45vw);
  color: var(--docsy-text-muted);
  font-size: 12px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.long-slice-container.has-files {
  display: grid;
  grid-template-columns: minmax(340px, 1fr) minmax(360px, 1fr);
  gap: 16px;
  align-items: start;
}
.long-slice-queue {
  grid-column: 1;
  grid-row: 2;
  min-width: 0;
}
.long-slice-preview-card {
  grid-column: 2;
  grid-row: 1 / span 2;
  display: flex;
  min-width: 0;
  flex-direction: column;
  padding: 12px 14px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
}
.preview-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 8px;
}
.preview-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--docsy-text);
}
.preview-pagination {
  display: flex;
  align-items: center;
  gap: 6px;
}
.page-indicator {
  font-size: 12px;
  color: var(--docsy-text-muted);
}
.a4-sheet-viewport {
  display: flex;
  flex: 1;
  justify-content: center;
  align-items: flex-start;
  width: 100%;
  height: clamp(320px, calc(100vh - 340px), 720px);
  background: var(--docsy-surface-muted);
  padding: 12px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  min-height: 320px;
  overflow: auto;
  gap: 12px;
}
.a4-sheet-viewport.is-comparing .a4-sheet-canvas {
  width: calc((100% - 12px) / 2);
}
.long-slice-note {
  color: var(--docsy-text-muted);
  font-size: 12px;
  line-height: 1.5;
}
.a4-sheet-canvas {
  flex: 0 0 auto;
  max-width: 100%;
  box-shadow: 0 2px 14px rgba(0, 0, 0, 0.16);
  background: #fff;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}
.a4-sheet-canvas.portrait {
  width: min(100%, calc((100vh - 380px) * 210 / 297));
  max-width: calc(720px * 210 / 297);
  aspect-ratio: 210 / 297;
}
.a4-sheet-canvas.landscape {
  width: min(100%, calc((100vh - 380px) * 297 / 210));
  max-width: 720px;
  aspect-ratio: 297 / 210;
}
.preview-image {
  display: block;
  width: 100%;
  height: auto;
  object-fit: contain;
}
.preview-placeholder {
  font-size: 12px;
  color: var(--docsy-text-muted);
}
.preview-footer-info {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  justify-content: center;
  align-items: center;
  margin-top: 10px;
  font-size: 11px;
  color: var(--docsy-text-muted);
}
.long-slice-options-panel {
  grid-column: 1;
  grid-row: 1;
  min-width: 0;
  padding: 14px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
}
.field-label {
  display: block;
  margin: 8px 0 4px;
  color: var(--docsy-text);
  font-size: 12px;
}
.footer-total-toggle {
  margin-top: 8px;
}
.footer-format-preview {
  margin-top: 8px;
  padding: 8px 10px;
  border-radius: 6px;
  background: var(--docsy-surface-muted);
  color: var(--docsy-text-muted);
  font-size: 12px;
  text-align: center;
}
.opt-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px;
}
.opt-row.align-center {
  align-items: center;
  justify-content: space-between;
}
.slider-row {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-top: 4px;
  width: 100%;
}
.slider-val {
  font-size: 12px;
  font-weight: 500;
  width: 40px;
}
.overlap-box {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--docsy-text);
}
.header-footer-settings {
  border-top: 1px solid var(--docsy-border-subtle);
  margin-top: 8px;
}
.settings-group-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
  margin: 10px 0 8px;
}
.settings-group-title {
  margin: 0;
  color: var(--docsy-text-strong);
  font-size: 12px;
  font-weight: 600;
}
.per-file-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 8px;
  padding: 6px 10px;
  border-radius: 6px;
  border: 1px solid color-mix(in srgb, var(--docsy-primary) 28%, var(--docsy-border-subtle));
  background: var(--docsy-primary-soft);
  font-size: 11.5px;
  color: var(--docsy-text-strong);
}
.placeholder-chips {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 6px;
}
.placeholder-chips-label {
  font-size: 11px;
  color: var(--docsy-text-muted);
}
.placeholder-chip {
  padding: 2px 7px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: 999px;
  background: var(--docsy-surface-muted);
  color: var(--docsy-text);
  font-family: var(--docsy-font-mono);
  font-size: 10.5px;
  cursor: pointer;
}
.placeholder-chip:hover {
  border-color: var(--docsy-primary);
  color: var(--docsy-primary);
}
.sub-fields {
  margin-top: 8px;
  padding-left: 4px;
}
.mt-2 {
  margin-top: 8px;
}
.mt-3 {
  margin-top: 12px;
}
@media (max-width: 1120px) {
  .long-slice-container.has-files {
    grid-template-columns: 1fr;
  }
  .long-slice-queue,
  .long-slice-options-panel,
  .long-slice-preview-card {
    grid-column: 1;
    position: static;
  }
  .long-slice-options-panel {
    grid-row: 1;
  }
  .long-slice-preview-card {
    grid-row: 2;
  }
  .long-slice-queue {
    grid-row: 3;
  }
}
</style>
