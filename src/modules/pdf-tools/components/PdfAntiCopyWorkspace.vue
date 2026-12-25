<template>
  <ToolWorkspaceShell
    title="PDF 防复制"
    :hide-toolbar="!antiCopyFiles.length"
    description="通过修改或移除字体 ToUnicode CMap 映射干扰文字复制提取（保留视觉外观；无法阻止截图或图像 OCR，原文件保持不变）。"
  >
    <template #toolbar>
      <el-button
        v-if="antiCopyFiles.length"
        :disabled="antiCopyProcessing || antiCopyInspecting"
        @click="selectAntiCopyFiles"
        >添加 PDF 文件</el-button
      >
    </template>
    <FileQueuePanel
      fill
      scene="pdf-anticopy"
      :celebrating="antiCopyCelebrating"
      empty-action-label="添加 PDF 文件"
      :items="antiCopyFiles"
      :busy="antiCopyProcessing || antiCopyInspecting"
      empty-text="选择一个或多个 PDF 文件检测文字防复制状态"
      @empty-action="selectAntiCopyFiles"
      @clear="clearAntiCopyFiles"
      @remove="removeAntiCopyFile"
    >
      <template #meta="{ item }">
        <el-tag :type="item.statusType" size="small">{{ item.statusText }}</el-tag>
        <el-tag v-if="item.hasAntiCopy" type="warning" size="small">已防护</el-tag>
        <el-button
          v-if="item.outputPath"
          link
          type="primary"
          size="small"
          @click="openToolPath(item.outputPath, '无法打开处理后的 PDF')"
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
          source="PDF 防复制"
          size="small"
          :disabled="antiCopyProcessing || antiCopyInspecting"
        />
      </template>
    </FileQueuePanel>
    <template #actions>
      <el-select
        :model-value="antiCopyMethod"
        :disabled="antiCopyProcessing || antiCopyInspecting"
        style="width: 132px"
        @update:model-value="emit('update:antiCopyMethod', $event)"
      >
        <el-option label="CMap 篡改" value="cmap_scramble" />
        <el-option label="CMap 移除" value="cmap_remove" />
      </el-select>
      <el-button v-if="antiCopyProcessing" type="danger" plain @click="stopAntiCopy">停止处理</el-button>
      <el-button
        type="primary"
        @click="batchAntiCopyApply"
        :loading="antiCopyProcessing"
        :disabled="antiCopyReadyCount === 0 || antiCopyInspecting"
      >
        添加防复制 {{ antiCopyReadyCount }} 个文件
      </el-button>
      <el-button
        @click="batchAntiCopyRemove"
        :loading="antiCopyProcessing"
        :disabled="antiCopyProtectedCount === 0 || antiCopyInspecting"
      >
        移除防复制 {{ antiCopyProtectedCount }} 个文件
      </el-button>
    </template>
  </ToolWorkspaceShell>
</template>

<script setup>
import { computed, onBeforeUnmount, onDeactivated, ref } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { ElMessage } from 'element-plus'
import FileContinueMenu from '../../../shared/components/FileContinueMenu.vue'
import FileQueuePanel from '../../../shared/components/FileQueuePanel.vue'
import ToolWorkspaceShell from '../../../shared/components/ToolWorkspaceShell.vue'
import { createCelebrationTrigger, withMinimumDuration } from '../../../shared/animation.js'
import { useQueueCancellation } from '../../../core/composables/useQueueCancellation.js'
import { fileName, parentDir, stripPdf } from '../../../core/filePath.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import { joinOutputPath } from '../../../core/outputFiles.js'
import * as tauriBridge from '../../../core/tauriBridge.js'
import { usePdfInspectionQueue } from '../composables/usePdfInspectionQueue.js'

const { tauriCallSafe, userFacingError } = tauriBridge
const callQuiet = (...args) => (tauriBridge.tauriCallQuiet || tauriCallSafe)(...args)

const props = defineProps({
  antiCopyMethod: { type: String, default: 'cmap_scramble' },
})
const emit = defineEmits(['update:antiCopyMethod'])

// Manages PDF CMap anti-copy protection (ToUnicode scrambling/removal; does not prevent screenshot OCR).
const antiCopyFiles = ref([])
const antiCopyProcessing = ref(false)
const antiCopyCelebrating = ref(false)
const triggerAntiCopyCelebration = createCelebrationTrigger(antiCopyCelebrating)
const antiCopyCancellation = useQueueCancellation()
const inspector = usePdfInspectionQueue()

const antiCopyInspecting = computed(() => antiCopyFiles.value.some((f) => f.inspecting))
const antiCopyReadyCount = computed(
  () => antiCopyFiles.value.filter((f) => f.hasAntiCopy === false && !f.noModifiableText).length,
)
const antiCopyProtectedCount = computed(
  () => antiCopyFiles.value.filter((f) => f.hasAntiCopy && f.hasBackup).length,
)

async function openToolPath(path, fallback) {
  if (path) await openPathWithFeedback(path, fallback)
}

function addAntiCopyFiles(paths) {
  if (antiCopyProcessing.value || antiCopyInspecting.value) return
  const existing = new Set(antiCopyFiles.value.map((f) => f.path))
  const newItems = [...new Set(paths)]
    .filter((p) => /\.pdf$/i.test(String(p || '')) && !existing.has(p))
    .map((p) => ({
      path: p,
      name: fileName(p),
      statusText: '检测中',
      statusType: 'info',
      inspecting: true,
      hasAntiCopy: null,
      hasBackup: false,
      noModifiableText: false,
      outputPath: null,
    }))
  antiCopyFiles.value = [...antiCopyFiles.value, ...newItems]
  const newPaths = newItems.map((i) => i.path)
  if (newPaths.length) void inspectAntiCopyFiles(newPaths)
}

async function inspectAntiCopyFiles(paths) {
  await inspector.inspectPaths(paths, {
    getItem: (path) => antiCopyFiles.value.find((f) => f.path === path),
    run: (path) => tauriCallSafe('detect_anti_copy', { input: path }),
    onResult: (item, result) => {
      if (!result.ok || typeof result.data?.has_protection !== 'boolean') {
        item.hasAntiCopy = null
        item.statusText = userFacingError(result.error, '未获得有效检测结果，请重新添加文件')
        item.statusType = 'danger'
        return
      }
      item.hasAntiCopy = result.data.has_protection
      item.hasBackup = Boolean(result.data.has_backup)
      item.noModifiableText = false
      const { total_fonts, protected_fonts } = result.data
      if (result.data.has_protection) {
        item.statusText = `已防护（${protected_fonts}/${total_fonts} 个字体${item.hasBackup ? '' : '，无恢复备份'}）`
        item.statusType = 'warning'
      } else {
        item.statusText = `正常（${total_fonts} 个字体）`
        item.statusType = 'info'
      }
    },
    onError: (item, message) => {
      item.hasAntiCopy = null
      item.statusText = message
      item.statusType = 'danger'
    },
  })
}

async function selectAntiCopyFiles() {
  if (antiCopyProcessing.value || antiCopyInspecting.value) return
  const selected = await open({ multiple: true, filters: [{ name: 'PDF', extensions: ['pdf'] }] })
  if (!selected) return
  const paths = Array.isArray(selected) ? selected : [selected]
  addAntiCopyFiles(paths)
}

function clearAntiCopyFiles() {
  if (antiCopyProcessing.value || antiCopyInspecting.value) return
  inspector.invalidate()
  antiCopyFiles.value = []
}

function removeAntiCopyFile(index) {
  if (antiCopyProcessing.value || antiCopyInspecting.value) return
  antiCopyFiles.value.splice(index, 1)
}

function stopAntiCopy() {
  antiCopyCancellation.cancel()
  void callQuiet('cancel_all_operations')
}

async function batchAntiCopyApply() {
  await processAntiCopy(false)
}

async function batchAntiCopyRemove() {
  await processAntiCopy(true)
}

async function processAntiCopy(removeProtection) {
  if (antiCopyProcessing.value || antiCopyInspecting.value) return
  const targets = antiCopyFiles.value.filter((file) =>
    removeProtection ? file.hasAntiCopy && file.hasBackup : file.hasAntiCopy === false && !file.noModifiableText,
  )
  if (!targets.length) return
  antiCopyProcessing.value = true
  antiCopyCancellation.reset()
  const method = props.antiCopyMethod
  let succeededCount = 0
  let skippedNoTextCount = 0
  let failedCount = 0
  try {
    for (const file of targets) {
      if (antiCopyCancellation.cancelled.value) break
      file.statusText = '处理中'
      file.statusType = 'warning'
      const input = file.outputPath || file.path
      const output = joinOutputPath(
        parentDir(file.path),
        `${stripPdf(file.name)}_${removeProtection ? 'restored' : 'anti_copy'}.pdf`,
      )
      const result = await withMinimumDuration(
        () =>
          tauriCallSafe(removeProtection ? 'remove_anti_copy' : 'apply_anti_copy', {
            input,
            output,
            ...(removeProtection ? {} : { method }),
          }),
        500,
      )
      if (!result.ok) {
        const cancelled = /操作已取消/.test(String(result.error))
        if (cancelled) {
          antiCopyCancellation.cancel()
          file.statusText = '已取消'
          file.statusType = 'info'
        } else {
          failedCount += 1
          file.statusText = userFacingError(result.error, '处理失败')
          file.statusType = 'danger'
        }
        continue
      }
      file.outputPath = result.data.output_path
      file.hasAntiCopy = Boolean(result.data.detection?.has_protection)
      file.hasBackup = Boolean(result.data.detection?.has_backup)
      if (removeProtection) {
        file.noModifiableText = false
        file.statusText = '已恢复到副本'
        file.statusType = 'success'
        succeededCount += 1
      } else if (file.hasAntiCopy) {
        file.noModifiableText = false
        file.statusText = '已生成防复制副本'
        file.statusType = 'success'
        succeededCount += 1
      } else {
        // Scanned PDF or font without modifiable ToUnicode CMap: mark clearly and exclude from repeated re-runs.
        file.noModifiableText = true
        file.statusText = '无可处理的文字映射（如扫描件）'
        file.statusType = 'info'
        skippedNoTextCount += 1
      }
    }
  } finally {
    antiCopyProcessing.value = false
  }
  if (antiCopyCancellation.cancelled.value) {
    ElMessage.warning(succeededCount ? `防复制处理已停止，已完成 ${succeededCount} 个文件` : '防复制处理已停止')
    if (succeededCount > 0 && !failedCount) triggerAntiCopyCelebration()
  } else if (failedCount > 0) {
    ElMessage.warning(
      succeededCount
        ? `已完成 ${succeededCount} 个文件，${failedCount} 个失败`
        : `${failedCount} 个文件处理失败`,
    )
  } else if (succeededCount > 0) {
    triggerAntiCopyCelebration()
    ElMessage.success(
      removeProtection
        ? `已恢复 ${succeededCount} 个文件的文字映射`
        : `已为 ${succeededCount} 个文件生成防复制副本${skippedNoTextCount ? `（${skippedNoTextCount} 个无文字映射）` : ''}`,
    )
  } else if (skippedNoTextCount > 0) {
    ElMessage.info(`${skippedNoTextCount} 个文件没有可修改的文字 CMap 映射（如纯扫描件）`)
  }
}

onDeactivated(() => triggerAntiCopyCelebration.cancel?.())
onBeforeUnmount(() => {
  triggerAntiCopyCelebration.cancel?.()
  if (antiCopyProcessing.value) stopAntiCopy()
})

defineExpose({
  antiCopyFiles,
  antiCopyProcessing,
  antiCopyInspecting,
  antiCopyReadyCount,
  antiCopyProtectedCount,
  addFiles: addAntiCopyFiles,
  addAntiCopyFiles,
  inspectAntiCopyFiles,
  clearAntiCopyFiles,
  removeAntiCopyFile,
  batchAntiCopyApply,
  batchAntiCopyRemove,
  stopAntiCopy,
  isBusy: () => antiCopyProcessing.value || antiCopyInspecting.value,
})
</script>
