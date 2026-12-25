<template>
  <ToolWorkspaceShell
    title="PDF 压缩整理"
    :hide-toolbar="!compressFiles.length"
    description="默认只做无损结构整理；需要进一步压缩图片时再单独开启，扫描件不会被默认重编码。"
  >
    <template #toolbar>
      <el-button v-if="compressFiles.length" :disabled="compressing" @click="selectCompressFiles"
        >添加 PDF 文件</el-button
      >
    </template>
    <FileQueuePanel
      fill
      scene="pdf-compress"
      :celebrating="compressCelebrating"
      empty-action-label="添加 PDF 文件"
      :items="compressFiles"
      :busy="compressing"
      empty-text="添加或拖入 PDF，调整下方设置后点击“开始压缩”；结果保存在源文件夹"
      @empty-action="selectCompressFiles"
      @clear="clearCompressFiles"
      @remove="removeCompressFile"
    >
      <template #meta="{ item }">
        <el-tag :type="item.statusType" size="small">{{ item.statusText }}</el-tag>
        <el-button
          v-if="item.outputPath"
          link
          type="primary"
          size="small"
          @click="openToolPath(item.outputPath, '无法打开压缩后的 PDF')"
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
          source="PDF 压缩"
          exclude="pdf-compress"
          size="small"
          :disabled="compressing"
        />
        <span v-if="item.status === 'done' && item.inputSize > 0">{{
          sizeSavingText(item.inputSize, item.outputSize)
        }}</span>
      </template>
    </FileQueuePanel>
    <div v-if="compressSummary" class="path-line path-line--summary">{{ compressSummary }}</div>
    <template #actions>
      <div class="compress-options">
        <el-checkbox
          :model-value="compressImageReencode"
          :disabled="compressing"
          @update:model-value="emit('update:compressImageReencode', $event)"
        >
          进一步压缩图片（可能耗时较长）
        </el-checkbox>
        <div v-if="compressImageReencode" class="compress-level-row">
          <span class="compress-level-label">图片压缩级别：</span>
          <el-radio-group
            :model-value="compressLevel"
            :disabled="compressing"
            size="default"
            @update:model-value="emit('update:compressLevel', $event)"
          >
            <el-radio-button :value="1">清晰优先</el-radio-button>
            <el-radio-button :value="2">均衡</el-radio-button>
            <el-radio-button :value="3">体积最小</el-radio-button>
          </el-radio-group>
        </div>
      </div>
      <el-button v-if="compressing" type="danger" plain @click="stopCompress">停止压缩</el-button>
      <el-button
        type="primary"
        :loading="compressing"
        :disabled="!compressFiles.some((file) => ['pending', 'failed', 'cancelled'].includes(file.status))"
        @click="runCompressQueue"
        >开始压缩</el-button
      >
    </template>
  </ToolWorkspaceShell>
</template>

<script setup>
import { onBeforeUnmount, onDeactivated, ref, watch } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { ElNotification } from 'element-plus'
import FileContinueMenu from '../../../shared/components/FileContinueMenu.vue'
import FileQueuePanel from '../../../shared/components/FileQueuePanel.vue'
import ToolWorkspaceShell from '../../../shared/components/ToolWorkspaceShell.vue'
import { batchSummaryText, sizeSavingText } from '../../../shared/pdf-tools/composables/pdfLosslessOptimize.js'
import { createCelebrationTrigger, withMinimumDuration } from '../../../shared/animation.js'
import { useQueueCancellation } from '../../../core/composables/useQueueCancellation.js'
import { fileName, parentDir } from '../../../core/filePath.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import * as tauriBridge from '../../../core/tauriBridge.js'

const { tauriCallSafe, userFacingError } = tauriBridge
const callQuiet = (...args) => (tauriBridge.tauriCallQuiet || tauriCallSafe)(...args)

const props = defineProps({
  compressImageReencode: { type: Boolean, default: false },
  compressLevel: { type: Number, default: 1 },
})
const emit = defineEmits(['update:compressImageReencode', 'update:compressLevel'])

const compressFiles = ref([])
const compressSummary = ref('')
const compressing = ref(false)
const compressCelebrating = ref(false)
const triggerCompressCelebration = createCelebrationTrigger(compressCelebrating)
const compressCancellation = useQueueCancellation()

async function openToolPath(path, fallback) {
  if (path) await openPathWithFeedback(path, fallback)
}

async function selectCompressFiles() {
  if (compressing.value) return
  const selected = await open({
    multiple: true,
    filters: [{ name: 'PDF', extensions: ['pdf'] }],
  })
  if (!selected) return
  loadCompressFiles(Array.isArray(selected) ? selected : [selected])
}

// Deduplicate against all paths already present in the queue.
function loadCompressFiles(paths) {
  if (compressing.value) return
  const existing = new Set(compressFiles.value.map((f) => f.path))
  const items = [...new Set(paths)]
    .filter((path) => /\.pdf$/i.test(String(path || '')) && !existing.has(path))
    .map((path) => ({
      path,
      name: fileName(path),
      status: 'pending',
      statusText: '等待中',
      statusType: 'info',
      inputSize: 0,
      outputSize: 0,
      outputPath: null,
    }))
  if (!items.length) return
  compressFiles.value = [...compressFiles.value, ...items]
  compressSummary.value = ''
}

function clearCompressFiles() {
  if (compressing.value) return
  compressFiles.value = []
  compressSummary.value = ''
}

function removeCompressFile(index) {
  if (compressing.value) return
  const item = compressFiles.value[index]
  if (item && item.status !== 'processing') {
    compressFiles.value.splice(index, 1)
    compressSummary.value = ''
  }
}

// Changing compression settings resets completed/failed/cancelled items back to pending and clears stale output links.
watch(
  () => [props.compressLevel, props.compressImageReencode],
  () => {
    if (compressing.value) return
    let resetAny = false
    for (const item of compressFiles.value) {
      if (item.status === 'processing') continue
      if (item.status !== 'pending' || item.outputPath) {
        item.status = 'pending'
        item.statusText = '等待中'
        item.statusType = 'info'
        item.inputSize = 0
        item.outputSize = 0
        item.outputPath = null
        resetAny = true
      }
    }
    if (resetAny) compressSummary.value = ''
  },
)

function stopCompress() {
  compressCancellation.cancel()
  void callQuiet('cancel_all_operations')
}

async function runCompressQueue() {
  if (compressing.value) return
  for (const item of compressFiles.value) {
    if (['failed', 'cancelled'].includes(item.status)) {
      item.status = 'pending'
      item.outputPath = null
    }
  }
  const batchTargets = compressFiles.value.filter((item) => item.status === 'pending')
  if (!batchTargets.length) return
  compressing.value = true
  compressCancellation.reset()
  const level = props.compressLevel
  const imageReencode = props.compressImageReencode
  try {
    for (const item of batchTargets) {
      if (compressCancellation.cancelled.value) {
        item.status = 'cancelled'
        item.statusText = '已取消'
        item.statusType = 'info'
        continue
      }
      item.status = 'processing'
      item.statusText = '压缩中'
      item.statusType = 'warning'
      item.outputPath = null
      const result = await withMinimumDuration(
        () =>
          tauriCallSafe('compress_pdf', {
            input: item.path,
            outputDir: null,
            level: imageReencode ? level : null,
          }),
        500,
      )
      if (result.ok) {
        const data = result.data || {}
        item.status = 'done'
        item.statusText = '完成'
        item.statusType = 'success'
        item.inputSize = Number(data.input_size) || 0
        item.outputSize = Number(data.output_size) || 0
        item.outputPath = data.output_path
      } else {
        const cancelled = /操作已取消/.test(String(result.error))
        if (cancelled) compressCancellation.cancel()
        item.status = cancelled ? 'cancelled' : 'failed'
        item.statusText = cancelled ? '已取消' : userFacingError(result.error, '压缩失败')
        item.statusType = cancelled ? 'info' : 'danger'
        item.outputPath = null
      }
    }
  } finally {
    compressing.value = false
  }
  const hasFailed = batchTargets.some((i) => i.status === 'failed')
  if (batchTargets.some((i) => i.status === 'done') && !hasFailed) {
    triggerCompressCelebration()
  }
  reportCompressSummary(batchTargets)
}

function reportCompressSummary(batchTargets) {
  if (!batchTargets.length) return
  const text = batchSummaryText(compressCancellation.cancelled.value ? '压缩已停止' : '压缩完成', batchTargets)
  compressSummary.value = text
  const hasFailed = batchTargets.some((item) => item.status === 'failed')
  ElNotification({
    type: hasFailed ? 'warning' : compressCancellation.cancelled.value ? 'info' : 'success',
    title: text,
    duration: 6000,
  })
}

function hasPath(path) {
  return compressFiles.value.some((file) => file.path === path)
}

onDeactivated(() => triggerCompressCelebration.cancel?.())
onBeforeUnmount(() => {
  triggerCompressCelebration.cancel?.()
  if (compressing.value) stopCompress()
})

defineExpose({
  compressFiles,
  compressSummary,
  compressing,
  addFiles: loadCompressFiles,
  loadCompressFiles,
  clearCompressFiles,
  removeCompressFile,
  runCompressQueue,
  stopCompress,
  hasPath,
  isBusy: () => compressing.value,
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
.path-line--summary {
  margin-top: 10px;
  background: var(--docsy-primary-soft);
  color: var(--docsy-text-strong);
  font-weight: 500;
}
.compress-options {
  display: flex;
  align-items: center;
  gap: 10px 18px;
  flex-wrap: wrap;
  margin-right: auto;
}
.compress-level-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
}
.compress-level-label {
  font-size: 13px;
  color: var(--docsy-text);
  white-space: nowrap;
}
</style>
