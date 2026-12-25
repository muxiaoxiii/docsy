<template>
  <ToolWorkspaceShell
    title="PDF 解锁"
    description="移除 PDF 文件的权限限制（空打开密码），原文件旁会生成已解锁副本。"
    :hide-toolbar="!unlockFiles.length"
  >
    <template #toolbar>
      <el-button v-if="unlockFiles.length" :disabled="unlocking || unlockInspecting" @click="selectUnlockFiles"
        >添加 PDF 文件</el-button
      >
    </template>
    <FileQueuePanel
      fill
      scene="pdf-unlock"
      :celebrating="unlockCelebrating"
      empty-action-label="添加 PDF 文件"
      :items="unlockFiles"
      :busy="unlocking || unlockInspecting"
      empty-text="选择一个或多个需要解锁的 PDF 文件"
      @empty-action="selectUnlockFiles"
      @clear="clearUnlockFiles"
      @remove="removeUnlockFile"
    >
      <template #meta="{ item }">
        <el-tag :type="item.statusType" size="small">{{ item.statusText }}</el-tag>
        <el-button
          v-if="item.outputPath"
          link
          type="primary"
          size="small"
          @click="openToolPath(item.outputPath, '无法打开解锁后的 PDF')"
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
          source="PDF 解锁"
          size="small"
          :disabled="unlocking || unlockInspecting"
        />
      </template>
    </FileQueuePanel>
    <template #actions>
      <el-button v-if="unlocking" type="danger" plain @click="stopUnlock">停止解锁</el-button>
      <el-button
        type="primary"
        @click="batchUnlock"
        :loading="unlocking"
        :disabled="unlockReadyCount === 0 || unlockInspecting"
      >
        解锁 {{ unlockReadyCount }} 个加密文件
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
import { fileName, parentDir } from '../../../core/filePath.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import * as tauriBridge from '../../../core/tauriBridge.js'
import { usePdfInspectionQueue } from '../composables/usePdfInspectionQueue.js'

const { tauriCallSafe, userFacingError } = tauriBridge
const callQuiet = (...args) => (tauriBridge.tauriCallQuiet || tauriCallSafe)(...args)

const unlockFiles = ref([])
const unlocking = ref(false)
const unlockCelebrating = ref(false)
const triggerUnlockCelebration = createCelebrationTrigger(unlockCelebrating)
const unlockCancellation = useQueueCancellation()
const inspector = usePdfInspectionQueue()

const unlockReadyCount = computed(() => unlockFiles.value.filter((file) => file.encrypted === true).length)
const unlockInspecting = computed(() => unlockFiles.value.some((file) => file.inspecting))

function isPdfPath(path) {
  return /\.pdf$/i.test(String(path || ''))
}

async function openToolPath(path, fallback) {
  if (path) await openPathWithFeedback(path, fallback)
}

async function selectUnlockFiles() {
  if (unlocking.value || unlockInspecting.value) return
  const selected = await open({
    multiple: true,
    filters: [{ name: 'PDF', extensions: ['pdf'] }],
  })
  if (selected) {
    const paths = Array.isArray(selected) ? selected : [selected]
    addUnlockFiles(paths)
  }
}

function addUnlockFiles(paths) {
  if (unlocking.value || unlockInspecting.value) return
  const existing = new Set(unlockFiles.value.map((file) => file.path))
  const candidates = [...new Set(paths)].filter((path) => isPdfPath(path) && !existing.has(path))
  const items = candidates.map((path) => ({
    path,
    name: fileName(path),
    encrypted: null,
    inspecting: true,
    statusText: '检测中',
    statusType: 'info',
  }))
  unlockFiles.value = [...unlockFiles.value, ...items]
  if (items.length) void inspectUnlockFiles(candidates)
}

async function inspectUnlockFiles(paths) {
  await inspector.inspectPaths(paths, {
    getItem: (path) => unlockFiles.value.find((f) => f.path === path),
    run: (path) => tauriCallSafe('inspect_pdf', { input: path }),
    onResult: (item, result) => {
      if (!result.ok || typeof result.data?.encrypted !== 'boolean') {
        item.encrypted = null
        item.statusText = userFacingError(result.error, '未获得有效检测结果，请重新添加文件')
        item.statusType = 'danger'
      } else if (result.data.encrypted) {
        item.encrypted = true
        item.statusText = '已加密，待解锁'
        item.statusType = 'warning'
      } else {
        item.encrypted = false
        item.statusText = '未加密，无需处理'
        item.statusType = 'info'
      }
    },
    onError: (item, message) => {
      item.encrypted = null
      item.statusText = message
      item.statusType = 'danger'
    },
  })
}

function clearUnlockFiles() {
  if (unlocking.value || unlockInspecting.value) return
  inspector.invalidate()
  unlockFiles.value = []
}

function removeUnlockFile(index) {
  if (unlocking.value || unlockInspecting.value) return
  unlockFiles.value.splice(index, 1)
}

function stopUnlock() {
  unlockCancellation.cancel()
  void callQuiet('cancel_all_operations')
}

async function batchUnlock() {
  if (unlocking.value || unlockInspecting.value) return
  const encryptedFiles = unlockFiles.value.filter((file) => file.encrypted === true)
  if (!encryptedFiles.length) {
    ElMessage.info('所选文件均未加密，无需处理')
    return
  }
  unlocking.value = true
  unlockCancellation.reset()
  let successCount = 0
  let failedCount = 0
  try {
    for (const file of encryptedFiles) {
      if (unlockCancellation.cancelled.value) break
      file.statusText = '处理中'
      file.statusType = 'warning'
      const result = await withMinimumDuration(() => tauriCallSafe('unlock_pdf', { input: file.path }), 450)
      if (result.ok && !result.data.skipped) {
        file.outputPath = result.data.output_path
        file.statusText = '解锁成功'
        file.statusType = 'success'
        file.encrypted = false
        successCount += 1
      } else if (result.ok) {
        file.statusText = '未加密，已跳过'
        file.statusType = 'info'
        file.encrypted = false
      } else {
        const cancelled = /操作已取消/.test(String(result.error))
        if (cancelled) {
          unlockCancellation.cancel()
          file.statusText = '已取消'
          file.statusType = 'info'
        } else {
          failedCount += 1
          file.statusText = userFacingError(result.error, '解锁失败')
          file.statusType = 'danger'
        }
      }
    }
  } finally {
    unlocking.value = false
  }
  if (unlockCancellation.cancelled.value) {
    ElMessage.warning(successCount ? `解锁已停止，已完成 ${successCount} 个文件` : '解锁已停止')
    if (successCount && !failedCount) triggerUnlockCelebration()
  } else if (failedCount > 0 && successCount > 0) {
    ElMessage.warning(`已解锁 ${successCount} 个文件，${failedCount} 个失败`)
  } else if (failedCount > 0) {
    ElMessage.error(`${failedCount} 个文件解锁失败，请确认文件未设置打开密码`)
  } else if (successCount) {
    triggerUnlockCelebration()
    ElMessage.success(`已解锁 ${successCount} 个文件`)
  }
}

onDeactivated(() => {
  triggerUnlockCelebration.cancel?.()
})
onBeforeUnmount(() => {
  triggerUnlockCelebration.cancel?.()
  if (unlocking.value) stopUnlock()
})

defineExpose({
  unlockFiles,
  unlocking,
  unlockInspecting,
  unlockReadyCount,
  addFiles: addUnlockFiles,
  addUnlockFiles,
  inspectUnlockFiles,
  clearUnlockFiles,
  removeUnlockFile,
  batchUnlock,
  stopUnlock,
  isBusy: () => unlocking.value || unlockInspecting.value,
})
</script>
