<template>
  <ToolWorkspaceShell
    title="裁剪 PDF 页面"
    description="拖动边框选择保留区域，按当前页、全部页或指定页裁剪。生成新文件，原文件保持不变。"
    :hide-toolbar="!file"
  >
    <template #toolbar>
      <el-button :disabled="busy" @click="selectFile">选择 PDF 文件</el-button>
      <el-button :disabled="!file || busy" @click="selectDirectory">{{
        outputDir ? '更改输出目录' : '选择输出目录'
      }}</el-button>
      <el-button
        v-if="outputDir"
        text
        class="crop-directory"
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
        :disabled="busy"
        @clear="clearFile"
      />
    </template>
    <WorkspaceEmptyState
      v-if="!file"
      class="crop-empty"
      scene="pdf-crop"
      title="选择需要裁剪的 PDF"
      description="拖动边框选择保留区域，可应用到当前页或指定页面。"
      ><template #actions
        ><el-button type="primary" plain @click="selectFile">选择 PDF 文件</el-button></template
      ></WorkspaceEmptyState
    >
    <div v-else class="crop-workspace">
      <div class="crop-options">
        <div class="crop-path" :title="file">{{ fileName(file) }}</div>
        <div class="crop-controls">
          <el-button-group
            ><el-button :disabled="busy || page <= 1" @click="page--">上一页</el-button
            ><el-button :disabled="busy || page >= total" @click="page++">下一页</el-button></el-button-group
          >
          <el-input-number v-model="page" :disabled="busy" :min="1" :max="total || 1" controls-position="right" /><span
            >/ {{ total }} 页</span
          >
          <el-button :disabled="busy || cropMetrics.isFullPage" @click="box = [0, 0, 1, 1]">恢复整页</el-button>
        </div>
        <div class="crop-metrics-card">
          <div>保留区域：宽 {{ cropMetrics.widthPct }}% × 高 {{ cropMetrics.heightPct }}%</div>
          <div class="crop-margins-detail">
            裁去边距：上 {{ cropMetrics.topPct }}% · 下 {{ cropMetrics.bottomPct }}% · 左 {{ cropMetrics.leftPct }}% ·
            右 {{ cropMetrics.rightPct }}%
          </div>
        </div>
        <div class="crop-margin-grid">
          <label class="crop-margin-field">
            <span>上 %</span>
            <el-input-number
              :model-value="cropMetrics.topPct"
              :disabled="busy"
              :min="0"
              :max="95"
              :step="1"
              size="small"
              controls-position="right"
              @update:model-value="(val) => setMarginPct('top', val)"
            />
          </label>
          <label class="crop-margin-field">
            <span>下 %</span>
            <el-input-number
              :model-value="cropMetrics.bottomPct"
              :disabled="busy"
              :min="0"
              :max="95"
              :step="1"
              size="small"
              controls-position="right"
              @update:model-value="(val) => setMarginPct('bottom', val)"
            />
          </label>
          <label class="crop-margin-field">
            <span>左 %</span>
            <el-input-number
              :model-value="cropMetrics.leftPct"
              :disabled="busy"
              :min="0"
              :max="95"
              :step="1"
              size="small"
              controls-position="right"
              @update:model-value="(val) => setMarginPct('left', val)"
            />
          </label>
          <label class="crop-margin-field">
            <span>右 %</span>
            <el-input-number
              :model-value="cropMetrics.rightPct"
              :disabled="busy"
              :min="0"
              :max="95"
              :step="1"
              size="small"
              controls-position="right"
              @update:model-value="(val) => setMarginPct('right', val)"
            />
          </label>
        </div>
        <div class="crop-controls">
          <el-button size="small" :disabled="busy" @click="applyCropPreset('all-5')">裁四周 5%</el-button>
          <el-button size="small" :disabled="busy" @click="applyCropPreset('header-8')">去页眉 8%</el-button>
          <el-button size="small" :disabled="busy" @click="applyCropPreset('footer-8')">去页脚 8%</el-button>
        </div>
        <div class="crop-controls">
          <span>应用到</span
          ><el-select v-model="scope" :disabled="busy" style="width: 150px"
            ><el-option label="当前页" value="current" /><el-option label="全部页" value="all" /><el-option
              label="奇数页"
              value="odd" /><el-option label="偶数页" value="even" /><el-option
              label="指定页码"
              value="custom" /></el-select
          ><el-input
            v-if="scope === 'custom'"
            v-model="pageText"
            :disabled="busy"
            placeholder="例如 1,3,5-8"
            style="width: 200px"
          />
        </div>
        <div class="crop-controls">
          <span>图像 PPI</span>
          <el-select v-model="cropPpiPreset" :disabled="busy" style="width: 175px">
            <el-option label="保持原分辨率（无损）" value="lossless" />
            <el-option label="200 PPI（均衡清晰）" value="200" />
            <el-option label="150 PPI（扫描件推荐）" value="150" />
            <el-option label="100 PPI（紧凑小体积）" value="100" />
            <el-option label="72 PPI（极小预览）" value="72" />
            <el-option label="自定义 PPI" value="custom" />
          </el-select>
          <el-input-number
            v-if="cropPpiPreset === 'custom'"
            v-model="customPpi"
            :disabled="busy"
            :min="50"
            :max="600"
            :step="10"
            size="small"
            controls-position="right"
            style="width: 108px"
          />
        </div>
        <div class="crop-safety-note">
          多页按各自页面比例裁剪，请翻页核对。裁剪仅隐藏框外内容，不用于删除敏感信息；修改后数字签名可能失效。
        </div>
      </div>
      <div class="crop-preview">
        <PdfJsPreview :file-path="file" :page="page" compact
          ><template #default
            ><div
              ref="surface"
              class="crop-surface"
              @pointermove="move"
              @pointerup="end"
              @pointercancel="end"
              @lostpointercapture="end"
            >
              <div class="selection" :style="selectionStyle" @pointerdown.stop.prevent="start($event, 'move')">
                <button
                  v-for="h in handles"
                  :key="h"
                  type="button"
                  :aria-label="`调整裁剪${labels[h]}`"
                  :class="['handle', h]"
                  @pointerdown.stop.prevent="start($event, h)"
                  @keydown="nudge($event, h)"
                />
              </div></div></template
        ></PdfJsPreview>
      </div>
    </div>
    <template #actions>
      <el-button type="primary" :loading="busy" :disabled="!file || !total" @click="exportPdf">导出裁剪 PDF</el-button>
      <el-button v-if="output" @click="openOutputFile">打开文件</el-button>
      <el-button v-if="output" @click="openOutputFolder">打开文件夹</el-button>
      <FileContinueMenu v-if="output" :paths="[output]" source="PDF 页面裁剪" exclude="pdf-crop" :disabled="busy" />
    </template>
  </ToolWorkspaceShell>
</template>
<script setup>
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { ElMessage } from 'element-plus'
import ClearFileListButton from '../../../shared/components/ClearFileListButton.vue'
import FileContinueMenu from '../../../shared/components/FileContinueMenu.vue'
import WorkspaceEmptyState from '../../../shared/components/WorkspaceEmptyState.vue'
import ToolWorkspaceShell from '../../../shared/components/ToolWorkspaceShell.vue'
import PdfJsPreview from '../../../shared/pdf-tools/components/PdfJsPreview.vue'
import { dragCrop } from '../../../shared/pdf-tools/imageCrop.js'
import { parsePageSelection } from '../../../core/pdfUtils.js'
import { fileName, parentDir } from '../../../core/filePath.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import { getPdfPageCount, tauriCallSafe, userFacingError } from '../../../core/tauriBridge.js'

const file = ref(''),
  outputDir = ref(''),
  output = ref(''),
  total = ref(0),
  page = ref(1),
  busy = ref(false)
const scope = ref('current'),
  pageText = ref(''),
  cropPpiPreset = ref('lossless'),
  customPpi = ref(150),
  box = ref([0, 0, 1, 1]),
  surface = ref(null)
const targetPpi = computed({
  get: () => {
    if (cropPpiPreset.value === 'lossless') return null
    if (cropPpiPreset.value === 'custom') return Math.max(50, Math.min(600, Math.round(Number(customPpi.value) || 150)))
    const num = Number(cropPpiPreset.value)
    return Number.isFinite(num) && num >= 50 ? num : null
  },
  set: (val) => {
    if (val === null || val === undefined || val === '' || val === 'lossless') {
      cropPpiPreset.value = 'lossless'
      return
    }
    const num = Math.max(50, Math.min(600, Math.round(Number(val) || 150)))
    const str = String(num)
    if (['200', '150', '100', '72'].includes(str)) {
      cropPpiPreset.value = str
    } else {
      cropPpiPreset.value = 'custom'
      customPpi.value = num
    }
  },
})
const handles = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w']
const labels = {
  nw: '左上角',
  n: '上边缘',
  ne: '右上角',
  e: '右边缘',
  se: '右下角',
  s: '下边缘',
  sw: '左下角',
  w: '左边缘',
}
const selectionStyle = computed(() => ({
  left: `${box.value[0] * 100}%`,
  top: `${box.value[1] * 100}%`,
  width: `${(box.value[2] - box.value[0]) * 100}%`,
  height: `${(box.value[3] - box.value[1]) * 100}%`,
}))
const cropMetrics = computed(() => {
  const [l, t, r, b] = box.value
  return {
    widthPct: Math.round((r - l) * 100),
    heightPct: Math.round((b - t) * 100),
    leftPct: Math.round(l * 100),
    topPct: Math.round(t * 100),
    rightPct: Math.round((1 - r) * 100),
    bottomPct: Math.round((1 - b) * 100),
    isFullPage: l === 0 && t === 0 && r === 1 && b === 1,
  }
})
const MIN_CROP_SPAN = 0.05
let drag = null
watch([box, scope, pageText, page, cropPpiPreset, customPpi, outputDir], () => {
  output.value = ''
})
onBeforeUnmount(() => {
  end()
})
let loadRequest = 0
function clearFile() {
  if (busy.value) return
  loadRequest += 1
  file.value = ''
  output.value = ''
  outputDir.value = ''
  total.value = 0
  page.value = 1
  scope.value = 'current'
  pageText.value = ''
  cropPpiPreset.value = 'lossless'
  customPpi.value = 150
  box.value = [0, 0, 1, 1]
}
async function loadFile(path) {
  if (!path || busy.value) return false
  const request = ++loadRequest
  const result = await getPdfPageCount(path)
  if (request !== loadRequest) return false
  if (!result.ok || Number(result.data) < 1) {
    ElMessage.error(userFacingError(result.error, '读取页数失败，已保留当前裁剪设置'))
    return false
  }
  file.value = path
  output.value = ''
  outputDir.value = parentDir(path)
  total.value = Number(result.data)
  page.value = 1
  scope.value = 'current'
  pageText.value = ''
  box.value = [0, 0, 1, 1]
  return true
}
async function selectFile() {
  if (busy.value) return
  const p = await open({ filters: [{ name: 'PDF', extensions: ['pdf'] }] })
  if (p) await loadFile(Array.isArray(p) ? p[0] : p)
}
async function selectDirectory() {
  if (busy.value) return
  const p = await open({
    title: '选择裁剪输出文件夹（仅选择文件夹）',
    directory: true,
  })
  if (p) outputDir.value = Array.isArray(p) ? p[0] : p
}
function start(e, handle) {
  if (busy.value || e.button !== 0 || !surface.value) return
  const bounds = surface.value.getBoundingClientRect()
  if (!(bounds.width > 0) || !(bounds.height > 0)) return
  surface.value.setPointerCapture?.(e.pointerId)
  drag = {
    id: e.pointerId,
    handle,
    x: e.clientX,
    y: e.clientY,
    bounds,
    box: [...box.value],
  }
}
function move(e) {
  if (!drag || drag.id !== e.pointerId || !(drag.bounds.width > 0) || !(drag.bounds.height > 0)) return
  box.value = dragCrop(
    drag.box,
    drag.handle,
    (e.clientX - drag.x) / drag.bounds.width,
    (e.clientY - drag.y) / drag.bounds.height,
    MIN_CROP_SPAN,
    MIN_CROP_SPAN,
  )
}
function end() {
  if (drag && surface.value?.releasePointerCapture) {
    try {
      if (!surface.value.hasPointerCapture || surface.value.hasPointerCapture(drag.id)) {
        surface.value.releasePointerCapture(drag.id)
      }
    } catch {
      // Ignore already-released pointer captures
    }
  }
  drag = null
}
function nudge(e, handle) {
  const steps = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }
  if (busy.value || !steps[e.key]) return
  e.preventDefault()
  const [x, y] = steps[e.key]
  const n = e.shiftKey ? 0.01 : 0.001
  box.value = dragCrop(box.value, handle, x * n, y * n, MIN_CROP_SPAN, MIN_CROP_SPAN)
}
async function exportPdf() {
  if (busy.value || !file.value || !total.value) return
  let pages
  if (scope.value === 'current') pages = [page.value]
  else if (scope.value === 'custom') pages = parsePageSelection(pageText.value, total.value)
  else
    pages = Array.from({ length: total.value }, (_, i) => i + 1).filter(
      (p) => scope.value === 'all' || (scope.value === 'odd' ? p % 2 === 1 : p % 2 === 0),
    )
  if (!pages.length) {
    ElMessage.warning('请选择有效的页面范围')
    return
  }
  busy.value = true
  try {
    const [left, top, right, bottom] = box.value
    const cropArgs = { inputPath: file.value, outputDir: outputDir.value, pages, left, top, right, bottom }
    if (targetPpi.value !== null) {
      cropArgs.targetPpi = targetPpi.value
    }
    const r = await tauriCallSafe('crop_pdf_pages', {
      args: cropArgs,
    })
    if (r.ok) {
      output.value = r.data
      ElMessage.success('已生成裁剪文件')
    } else ElMessage.error(userFacingError(r.error, '裁剪失败'))
  } finally {
    busy.value = false
  }
}
async function openOutputFile() {
  if (output.value) await openPathWithFeedback(output.value, '无法打开裁剪后的 PDF')
}
async function openOutputFolder() {
  if (output.value) await openPathWithFeedback(parentDir(output.value), '无法打开输出文件夹')
}
function setMarginPct(edge, rawPct) {
  if (busy.value) return
  const pct = Math.max(0, Math.min(95, Math.round(Number(rawPct) || 0)))
  const frac = pct / 100
  let [l, t, r, b] = box.value
  if (edge === 'left') l = Math.min(frac, r - MIN_CROP_SPAN)
  else if (edge === 'top') t = Math.min(frac, b - MIN_CROP_SPAN)
  else if (edge === 'right') r = Math.max(1 - frac, l + MIN_CROP_SPAN)
  else if (edge === 'bottom') b = Math.max(1 - frac, t + MIN_CROP_SPAN)
  box.value = [Number(l.toFixed(4)), Number(t.toFixed(4)), Number(r.toFixed(4)), Number(b.toFixed(4))]
}
function applyCropPreset(preset) {
  if (busy.value) return
  const [l, t, r, b] = box.value
  if (preset === 'all-5') box.value = [0.05, 0.05, 0.95, 0.95]
  else if (preset === 'header-8') box.value = [l, 0.08, r, Math.max(0.08 + MIN_CROP_SPAN, b)]
  else if (preset === 'footer-8') box.value = [l, Math.min(0.92 - MIN_CROP_SPAN, t), r, 0.92]
}
defineExpose({
  loadFile,
  clearFile,
  getPath: () => file.value,
  isBusy: () => busy.value,
  box,
  scope,
  pageText,
  outputDir,
  output,
  cropMetrics,
  cropPpiPreset,
  customPpi,
  targetPpi,
  setMarginPct,
  applyCropPreset,
  exportPdf,
})
</script>
<style scoped>
.crop-empty {
  flex: 1;
  padding: 40px;
  text-align: center;
  color: var(--docsy-text-muted);
}
.crop-workspace {
  display: flex;
  gap: 16px;
  height: 100%;
  min-height: 0;
  padding-top: 14px;
}
.crop-options {
  flex: 0 1 310px;
  min-width: 220px;
}
.crop-path {
  overflow-wrap: anywhere;
  font-weight: 600;
}
.crop-controls {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 14px;
}
.crop-controls :deep(.el-button + .el-button) {
  margin-left: 0;
}
.crop-controls :deep(.el-button-group .el-button + .el-button) {
  margin-left: -1px;
}
.crop-directory {
  max-width: min(420px, 45vw);
  color: var(--docsy-text-muted);
  font-size: 12px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.crop-metrics-card {
  margin-top: 12px;
  padding: 9px 11px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
  font-size: 12px;
  font-weight: 600;
  color: var(--docsy-text-strong);
  line-height: 1.5;
}
.crop-margins-detail {
  margin-top: 2px;
  font-weight: 400;
  color: var(--docsy-text-muted);
}
.crop-margin-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px 10px;
  margin-top: 10px;
}
.crop-margin-field {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  font-size: 12px;
  color: var(--docsy-text-muted);
}
.crop-margin-field :deep(.el-input-number) {
  width: 86px;
}
.crop-safety-note {
  margin-top: 14px;
  padding: 9px 11px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-muted);
  font-size: 12px;
  line-height: 1.55;
  color: var(--docsy-text-muted);
}
.crop-preview {
  flex: 1;
  min-width: 0;
  overflow: auto;
}
.crop-preview :deep(.preview-stage) {
  min-height: 0;
}
.crop-preview :deep(.page-preview) {
  max-width: 680px;
  margin: auto;
}
.crop-surface {
  position: absolute;
  inset: 0;
  pointer-events: auto;
  touch-action: none;
}
.selection {
  position: absolute;
  border: 2px solid var(--docsy-primary);
  box-shadow: 0 0 0 9999px #0005;
  cursor: move;
  box-sizing: border-box;
}
.handle {
  position: absolute;
  width: 14px;
  height: 14px;
  background: white;
  border: 2px solid var(--docsy-primary);
  border-radius: 50%;
  padding: 0;
  touch-action: none;
}
.nw {
  top: -8px;
  left: -8px;
  cursor: nwse-resize;
}
.n {
  top: -8px;
  left: 50%;
  transform: translateX(-50%);
  cursor: ns-resize;
}
.ne {
  top: -8px;
  right: -8px;
  cursor: nesw-resize;
}
.e {
  right: -8px;
  top: 50%;
  transform: translateY(-50%);
  cursor: ew-resize;
}
.se {
  right: -8px;
  bottom: -8px;
  cursor: nwse-resize;
}
.s {
  bottom: -8px;
  left: 50%;
  transform: translateX(-50%);
  cursor: ns-resize;
}
.sw {
  bottom: -8px;
  left: -8px;
  cursor: nesw-resize;
}
.w {
  left: -8px;
  top: 50%;
  transform: translateY(-50%);
  cursor: ew-resize;
}
@media (max-width: 850px) {
  .crop-workspace {
    flex-direction: column;
    overflow: auto;
  }
  .crop-options {
    flex: auto;
  }
  .crop-preview {
    overflow: visible;
  }
}
</style>
