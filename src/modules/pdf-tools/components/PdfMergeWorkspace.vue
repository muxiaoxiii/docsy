<template>
  <ToolWorkspaceShell
    title="PDF 合并"
    :hide-toolbar="!mergeFiles.length"
    description="按列表顺序合并 PDF、Word 或图片；Word 自动转 PDF，图片先预览再排入 A4，可调整方向、缩放、裁剪和每页排列；合并时会压平页面注释和电子签章外观以便打印，不保留签章证书和交互。"
  >
    <template #toolbar>
      <el-button v-if="mergeFiles.length" :disabled="merging" @click="selectMergeFiles">添加文件</el-button>
      <el-button v-if="mergeFiles.length > 1" :disabled="merging" @click="selectMergeOutputDir">{{
        mergeOutputDir ? '更改输出目录' : '选择输出目录'
      }}</el-button>
      <el-button
        v-if="mergeOutputDir"
        text
        class="merge-directory"
        :title="mergeOutputDir"
        :disabled="merging"
        @click="selectMergeOutputDir"
        >{{ mergeOutputDir }}</el-button
      >
    </template>
    <div v-if="mergeFiles.length > 1" class="merge-output-settings">
      <label>合并文件名</label
      ><MergeFileNameField v-model="mergeFileName" :files="mergeFiles" :disabled="merging" />
    </div>
    <FileQueuePanel
      fill
      scene="pdf-merge"
      :celebrating="mergeCelebrating"
      empty-action-label="添加文件"
      :items="mergeFiles"
      :busy="merging"
      sortable
      empty-text="添加 PDF、Word 或图片（JPG / PNG / WebP / BMP / TIFF / GIF / SVG / HEIC）"
      @empty-action="selectMergeFiles"
      @clear="clearMergeFiles"
      @remove="removeMergeFile"
      @reorder="reorderMergeFiles"
    >
      <template #meta="{ item }">
        <el-tag :type="isWordPath(item.path) ? 'warning' : 'info'" size="small">
          {{ isWordPath(item.path) ? 'Word' : documentKind(item.path) === 'image' ? '图片' : 'PDF' }}
        </el-tag>
        <span v-if="item.statusText" class="merge-item-status">{{ item.statusText }}</span>
        <span v-if="item.conversionError" class="merge-conversion-error" role="status">{{
          item.conversionError
        }}</span>
        <span v-if="item.manualPdf" class="merge-item-status">使用：{{ fileName(item.outputPath) }}</span>
        <el-button
          v-if="item.outputPath"
          link
          type="primary"
          size="small"
          @click="openToolPath(item.outputPath, '无法打开目标文件')"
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
          source="PDF 合并"
          exclude="pdf-merge"
          size="small"
          :disabled="merging"
        />
      </template>
      <template #item-actions="{ item, index }">
        <el-button
          v-if="!isPdfPath(item.path) && !item.outputPath"
          link
          size="small"
          type="primary"
          :disabled="merging"
          @click="convertSingleMergeFile(item)"
        >
          转为 PDF
        </el-button>
        <el-button
          v-if="item.conversionError"
          :disabled="merging"
          link
          size="small"
          type="primary"
          @click="selectManualMergePdf(item)"
          >选择手动转换的 PDF</el-button
        >
        <el-button :disabled="merging" link size="small" type="danger" @click="removeMergeFile(index)">
          移除
        </el-button>
      </template>
    </FileQueuePanel>
    <template #actions>
      <div class="merge-options">
        <el-checkbox
          :model-value="duplexSeparate"
          :disabled="merging"
          @update:model-value="emit('update:duplexSeparate', $event)"
          >双面打印分隔模式</el-checkbox
        >
        <HelpTooltip
          label="双面打印分隔"
          content="文件页数为奇数时在末尾补一页空白，让每份文件独立占满双面打印的整张纸，起印页始终在正面。"
        />
      </div>
      <el-button
        type="primary"
        @click="doMerge"
        :loading="merging"
        :disabled="mergeFiles.length === 0 || (mergeFiles.length === 1 && isPdfPath(mergeFiles[0].path))"
      >
        {{ mergeFiles.length === 1 && !isPdfPath(mergeFiles[0].path) ? '转换为 PDF' : '合并为一个 PDF' }}
      </el-button>
      <el-button v-if="mergeOutputPath" @click="openToolPath(mergeOutputPath, '无法打开合并后的 PDF')"
        >打开文件</el-button
      >
      <el-button v-if="mergeOutputPath" @click="openToolPath(parentDir(mergeOutputPath), '无法打开输出文件夹')"
        >打开文件夹</el-button
      >
      <FileContinueMenu
        v-if="mergeOutputPath"
        :paths="[mergeOutputPath]"
        source="PDF 合并"
        exclude="pdf-merge"
        :disabled="merging"
      />
    </template>
    <ImagePdfImportDialog ref="imageImportDialog" />
  </ToolWorkspaceShell>
</template>

<script setup>
import { onBeforeUnmount, onDeactivated, ref, watch } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { ElMessage } from 'element-plus'
import FileContinueMenu from '../../../shared/components/FileContinueMenu.vue'
import FileQueuePanel from '../../../shared/components/FileQueuePanel.vue'
import HelpTooltip from '../../../shared/components/HelpTooltip.vue'
import ToolWorkspaceShell from '../../../shared/components/ToolWorkspaceShell.vue'
import ImagePdfImportDialog from '../../../shared/pdf-tools/components/ImagePdfImportDialog.vue'
import MergeFileNameField from '../../../shared/pdf-tools/components/MergeFileNameField.vue'
import {
  DOCUMENT_FILTERS,
  MANUAL_PDF_HINT,
  convertImportDocument,
  documentKind,
  reviewImageImports,
} from '../../../shared/pdf-tools/documentImport.js'
import { createCelebrationTrigger, withMinimumDuration } from '../../../shared/animation.js'
import { fileName, parentDir } from '../../../core/filePath.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import { commonSourceDirectory, joinOutputPath, pdfOutputFileName } from '../../../core/outputFiles.js'
import { tauriCallSafe, userFacingError } from '../../../core/tauriBridge.js'

const props = defineProps({
  duplexSeparate: { type: Boolean, default: false },
})
const emit = defineEmits(['update:duplexSeparate'])

const imageImportDialog = ref(null)
const mergeFiles = ref([])
const merging = ref(false)
const mergeOutputPath = ref('')
const mergeOutputDir = ref('')
const mergeOutputDirManual = ref(false)
const mergeFileName = ref('合并文件.pdf')
const mergeCelebrating = ref(false)
const triggerMergeCelebration = createCelebrationTrigger(mergeCelebrating)

function normalizeSelectedPath(value) {
  return Array.isArray(value) ? value[0] : value
}
function isPdfPath(path) {
  return /\.pdf$/i.test(String(path || ''))
}
function isWordPath(path) {
  return /\.(docx|doc|docm)$/i.test(String(path || ''))
}
function isMergeSupportedPath(path) {
  return documentKind(path) !== null
}
function syncMergeOutputDirectory() {
  if (!mergeOutputDirManual.value) mergeOutputDir.value = commonSourceDirectory(mergeFiles.value)
}
async function openToolPath(path, fallback) {
  if (path) await openPathWithFeedback(path, fallback)
}

watch(
  () => [props.duplexSeparate, mergeFileName.value],
  () => {
    mergeOutputPath.value = ''
  },
)

async function selectMergeFiles() {
  if (merging.value) return
  const selected = await open({
    multiple: true,
    filters: DOCUMENT_FILTERS,
  })
  if (selected) {
    const paths = Array.isArray(selected) ? selected : [selected]
    await addMergeFiles(paths)
  }
}

async function addMergeFiles(paths) {
  if (merging.value) return
  // Deduplicate against both queue item paths and original image sourcePaths.
  const existing = new Set(mergeFiles.value.flatMap((file) => [file.path, ...(file.sourcePaths || [])]))
  const raw = [...new Set(paths)].filter((path) => isMergeSupportedPath(path) && !existing.has(path))
  let candidates = raw
  const sourcePaths = new Map()
  if (raw.some((path) => documentKind(path) === 'image')) {
    merging.value = true
    try {
      candidates = await reviewImageImports(raw, async (group) => {
        if (!imageImportDialog.value?.open) return null
        const path = await imageImportDialog.value.open(group)
        if (path) sourcePaths.set(path, group)
        return path
      })
    } finally {
      merging.value = false
    }
  }
  if (!candidates) return
  if (candidates.length) mergeOutputPath.value = ''
  const items = candidates.map((path) => {
    const base = {
      path,
      name: fileName(path),
      statusText: '等待处理',
      statusType: 'info',
    }
    return raw.includes(path)
      ? base
      : {
          ...base,
          sourcePaths: sourcePaths.get(path) || [path],
          outputPath: path,
          statusText: '图片 PDF 已就绪',
          statusType: 'success',
        }
  })
  mergeFiles.value.push(...items)
  syncMergeOutputDirectory()
  if (mergeFiles.value.length === 1 && items[0]?.outputPath) mergeOutputPath.value = items[0].outputPath
}

function clearMergeFiles() {
  if (merging.value) return
  mergeOutputDir.value = ''
  mergeOutputDirManual.value = false
  mergeFileName.value = '合并文件.pdf'
  mergeOutputPath.value = ''
  mergeFiles.value = []
}

function removeMergeFile(index) {
  if (merging.value) return
  mergeOutputPath.value = ''
  mergeFiles.value.splice(index, 1)
  syncMergeOutputDirectory()
}

function reorderMergeFiles({ from, to }) {
  if (merging.value) return
  if (from === to || from < 0 || to < 0 || from >= mergeFiles.value.length || to >= mergeFiles.value.length) return
  mergeOutputPath.value = ''
  const [item] = mergeFiles.value.splice(from, 1)
  mergeFiles.value.splice(to, 0, item)
}

async function prepareMergeItem(item) {
  if (isPdfPath(item.path) || item.outputPath) return true
  item.statusText = '正在转为 PDF…'
  item.statusType = 'warning'
  item.conversionError = ''
  try {
    item.outputPath = await convertImportDocument(item.path, tauriCallSafe)
    item.statusText = 'PDF 已就绪'
    item.statusType = 'success'
    return true
  } catch (error) {
    item.statusText = '转换失败，等待补充 PDF'
    item.statusType = 'danger'
    item.conversionError = `${userFacingError(error, '转换失败')}。${isWordPath(item.path) ? MANUAL_PDF_HINT : '请在图片排版中生成 PDF，再选择生成的 PDF 继续。'}`
    return false
  }
}

async function convertSingleMergeFile(item) {
  if (merging.value) return
  merging.value = true
  try {
    if (await prepareMergeItem(item)) {
      // Only expose item output as the primary merge result when queue has this single item;
      // in a multi-file queue, keep the combined output cleared until doMerge runs.
      mergeOutputPath.value = mergeFiles.value.length === 1 ? item.outputPath : ''
      ElMessage.success(`转换完成：${fileName(item.outputPath)}`)
    } else ElMessage.warning('自动转换未完成，请查看该文件的提示并补充 PDF')
  } finally {
    merging.value = false
  }
}

async function selectManualMergePdf(item) {
  if (merging.value) return
  const selected = normalizeSelectedPath(
    await open({ multiple: false, filters: [{ name: '手动转换后的 PDF', extensions: ['pdf'] }] }),
  )
  if (!selected || merging.value || !mergeFiles.value.includes(item)) return
  item.outputPath = selected
  item.manualPdf = true
  item.conversionError = ''
  item.statusText = '手动 PDF 已就绪'
  item.statusType = 'success'
  mergeOutputPath.value = ''
}

async function selectMergeOutputDir() {
  if (merging.value) return
  const selected = normalizeSelectedPath(
    await open({
      title: '选择合并输出文件夹（仅选择文件夹）',
      directory: true,
    }),
  )
  if (selected) {
    mergeOutputDir.value = selected
    mergeOutputDirManual.value = true
    mergeOutputPath.value = ''
  }
}

async function doMerge() {
  if (merging.value || !mergeFiles.value.length) return
  if (mergeFiles.value.length === 1 && isPdfPath(mergeFiles.value[0].path)) return

  if (mergeFiles.value.length === 1 && !isPdfPath(mergeFiles.value[0].path)) {
    await convertSingleMergeFile(mergeFiles.value[0])
    return
  }

  try {
    pdfOutputFileName(mergeFileName.value)
  } catch (error) {
    ElMessage.warning(error.message)
    return
  }
  merging.value = true
  try {
    let output = mergeOutputDir.value || commonSourceDirectory(mergeFiles.value)
    if (!output) {
      output = normalizeSelectedPath(
        await open({
          title: '选择合并输出文件夹（仅选择文件夹）',
          directory: true,
        }),
      )
      if (output) mergeOutputDirManual.value = true
    }
    if (output) {
      mergeOutputDir.value = output
      const outputPath = joinOutputPath(output, pdfOutputFileName(mergeFileName.value))
      let failed = 0
      for (const file of mergeFiles.value) if (!(await prepareMergeItem(file))) failed += 1
      if (failed) {
        ElMessage.warning(`${failed} 个文件未能转为 PDF，请补充手动转换的 PDF 后继续合并；列表已保留`)
        return
      }
      for (const file of mergeFiles.value) {
        file.statusText = isWordPath(file.path) && !file.outputPath ? '转换并合并中…' : '合并中…'
        file.statusType = 'warning'
      }
      const result = await withMinimumDuration(
        () =>
          tauriCallSafe('merge_pdfs', {
            inputs: mergeFiles.value.map((file) => file.outputPath || file.path),
            output: outputPath,
            duplexSeparate: props.duplexSeparate,
          }),
        650,
      )
      if (result.ok) {
        mergeOutputPath.value = result.data?.output_path || result.data || outputPath
        for (const file of mergeFiles.value) {
          file.statusText = '已合并'
          file.statusType = 'success'
        }
        triggerMergeCelebration()
        ElMessage.success('合并完成')
      } else {
        for (const file of mergeFiles.value) {
          file.statusText = '合并失败'
          file.statusType = 'danger'
        }
        ElMessage.error(userFacingError(result.error, '合并失败，请确认文件未损坏且未被其他程序占用'))
      }
    }
  } finally {
    merging.value = false
  }
}

function hasPath(path) {
  return mergeFiles.value.some((file) => file.path === path || file.sourcePaths?.includes(path))
}

onDeactivated(() => triggerMergeCelebration.cancel?.())
onBeforeUnmount(() => triggerMergeCelebration.cancel?.())

defineExpose({
  imageImportDialog,
  mergeFiles,
  merging,
  mergeOutputPath,
  mergeOutputDir,
  mergeFileName,
  isWordPath,
  isPdfPath,
  addFiles: addMergeFiles,
  addMergeFiles,
  clearMergeFiles,
  removeMergeFile,
  reorderMergeFiles,
  convertSingleMergeFile,
  selectManualMergePdf,
  selectMergeOutputDir,
  doMerge,
  hasPath,
  isBusy: () => merging.value,
})
</script>

<style scoped>
.merge-output-settings {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 10px;
  align-items: start;
  padding: 10px 0;
}
.merge-output-settings > label {
  line-height: 32px;
  white-space: nowrap;
  font-size: 13px;
}
.merge-options {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  margin-right: auto;
}
.merge-options .el-checkbox {
  margin-right: 0;
}
.merge-directory {
  max-width: min(420px, 45vw);
  color: var(--docsy-text-muted);
  font-size: 12px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.merge-item-status {
  font-size: 12px;
  color: var(--docsy-text-muted);
  margin-left: 8px;
}
.merge-conversion-error {
  flex-basis: 100%;
  color: var(--docsy-danger);
  font-size: 12px;
  line-height: 1.6;
  white-space: normal;
  overflow-wrap: anywhere;
}
</style>
