/**
 * Composable for batch fill state, 3-step wizard, live progress & cancellation,
 * and atomic batch history saving.
 */
import { getCurrentInstance, onUnmounted, reactive, ref } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { open, save } from '@tauri-apps/plugin-dialog'
import { hasDesktopRuntime } from '../../../core/desktopRuntime.js'
import { fileName, parentDir, stripExtension } from '../../../core/filePath.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import { tauriCallSafe, userFacingError } from '../../../core/tauriBridge.js'
import { ensureExtension } from './fieldRowUtils.js'

export function useBatchFill(
  templatePath,
  templateManifest,
  normalizeValues,
  normalizeStructureOverrides,
  itemSeparatorSetting,
  loadTemplateHistoryRuns,
) {
  const batchProcessing = ref(false)
  const batchSaving = ref(false)
  const batchSaveVisible = ref(false)
  const batchSaveRows = ref([])
  const batchSaveSelected = ref([])
  const batchCompleteVisible = ref(false)
  const batchCompleteResult = ref({ success: 0, failed: 0, outputDir: '', rows: [], errors: [], templatePath: '' })
  const batchCompleteDataSaved = ref(false)
  const batchSaveTemplatePath = ref('')

  // ── 3-Step Batch Wizard state ────────────────────────────────────────────────
  const batchWizardVisible = ref(false)
  const batchWizardStep = ref(0) // 0: export xlsx, 1: pick & validate xlsx, 2: progress & result
  const batchIncludeSample = ref(false) // Privacy default: never silently embed form/history data
  const batchXlsxPath = ref('')
  const batchValidating = ref(false)
  const batchValidation = ref(null)
  const batchNamePattern = ref('')
  const batchProgress = reactive({
    active: false,
    done: 0,
    total: 0,
    percent: 0,
    operationId: '',
    cancelling: false,
  })
  let unlistenProgress = null

  async function ensureProgressListener() {
    if (unlistenProgress || !hasDesktopRuntime()) return
    try {
      const { listen } = await import('@tauri-apps/api/event')
      unlistenProgress = await listen('template-batch-progress', (event) => {
        const p = event?.payload || {}
        if (batchProgress.operationId && p.operationId && p.operationId !== batchProgress.operationId) return
        batchProgress.done = Number(p.done) || 0
        batchProgress.total = Number(p.total) || 0
        batchProgress.percent = Number(p.percent) || 0
      })
    } catch {
      // Running in browser/unit-test without Tauri event API
    }
  }

  function cleanupProgressListener() {
    if (unlistenProgress) {
      unlistenProgress()
      unlistenProgress = null
    }
  }

  if (getCurrentInstance()) onUnmounted(cleanupProgressListener)

  function openBatchWizard(initialStep = 0) {
    if (!templatePath.value || !templateManifest.value) {
      ElMessage.warning('请先选择一个模板')
      return
    }
    batchWizardStep.value = initialStep
    batchWizardVisible.value = true
  }

  async function handleBatchCommand(command) {
    if (command === 'wizard') {
      openBatchWizard(0)
    } else if (command === 'export') {
      await exportBatchTemplate(batchIncludeSample.value)
    } else if (command === 'import') {
      await importAndBatchRender()
    }
  }

  async function exportBatchTemplate(includeSample = batchIncludeSample.value) {
    if (!templatePath.value || !templateManifest.value) return false
    const defaultName = `${stripExtension(fileName(templatePath.value), /\.docsytpl$/i)}-批量填写模板.xlsx`
    const outputPath = await save({
      defaultPath: `${parentDir(templatePath.value)}/${defaultName}`,
      filters: [{ name: 'Excel 文件', extensions: ['xlsx'] }],
    })
    if (!outputPath) return false

    batchProcessing.value = true
    const result = await tauriCallSafe('export_template_fields_xlsx', {
      templatePath: templatePath.value,
      outputPath: ensureExtension(outputPath, 'xlsx'),
      defaultValues: includeSample ? normalizeValues() : {},
      includeSample: Boolean(includeSample),
    })
    batchProcessing.value = false

    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '导出失败'))
      return false
    }
    ElMessage.success(includeSample ? '字段表已导出（已附带当前表单作为示例行）' : '空白字段表已导出')
    await openPathWithFeedback(result.data, '字段表已导出但无法自动打开，请到保存目录查看')
    return true
  }

  async function pickAndValidateBatchXlsx() {
    if (batchValidating.value || batchProcessing.value || !templatePath.value) return null
    const selected = await open({
      multiple: false,
      filters: [{ name: 'Excel 文件', extensions: ['xlsx'] }],
    })
    if (!selected) return null
    return validateBatchFile(typeof selected === 'string' ? selected : selected[0])
  }

  async function validateBatchFile(xlsxPath) {
    if (!xlsxPath || !templatePath.value) return null
    batchXlsxPath.value = xlsxPath
    batchValidating.value = true
    batchValidation.value = null
    try {
      const validation = await tauriCallSafe('validate_batch_import', {
        templatePath: templatePath.value,
        xlsxPath,
      })
      if (!validation.ok) {
        ElMessage.error(userFacingError(validation.error, '校验 Excel 失败'))
        return null
      }
      batchValidation.value = validation.data
      return validation.data
    } finally {
      batchValidating.value = false
    }
  }

  async function executeBatchRender({ sourceTemplatePath, xlsxPath, outputDir, skipRows = [], namePattern = '' }) {
    const structureOverrides = normalizeStructureOverrides()
    const itemSeparator = itemSeparatorSetting.value || '、'
    const operationId = `batch_render:${Date.now()}`
    await ensureProgressListener()

    batchProgress.active = true
    batchProgress.done = 0
    batchProgress.total = 0
    batchProgress.percent = 0
    batchProgress.operationId = operationId
    batchProgress.cancelling = false

    try {
      const result = await tauriCallSafe('batch_render_from_xlsx', {
        templatePath: sourceTemplatePath,
        xlsxPath,
        outputDir,
        namePattern,
        skipRows,
        structureOverrides,
        itemSeparator,
        operationId,
      })
      if (!result.ok) {
        ElMessage.error(userFacingError(result.error, batchProgress.cancelling ? '已取消批量生成' : '批量生成失败'))
        return null
      }
      const r = result.data || {}
      const summary = {
        templatePath: sourceTemplatePath,
        success: r.success || 0,
        failed: r.failed || 0,
        outputDir: typeof outputDir === 'string' ? outputDir : '',
        rows: r.rows || [],
        errors: r.errors || [],
      }
      batchCompleteResult.value = summary
      batchCompleteDataSaved.value = false
      return summary
    } finally {
      batchProgress.active = false
      batchProgress.cancelling = false
      batchProgress.operationId = ''
    }
  }

  async function cancelBatchRender() {
    if (!batchProgress.active || !batchProgress.operationId || batchProgress.cancelling) return
    batchProgress.cancelling = true
    await tauriCallSafe('cancel_operation', { operationId: batchProgress.operationId })
  }

  async function runBatchRenderFromWizard(skipErrorRows = true) {
    if (batchProcessing.value || !templatePath.value || !batchXlsxPath.value || !batchValidation.value) return
    const v = batchValidation.value
    if (!v.validRows) {
      ElMessage.warning('没有有效数据行，请修正 Excel 后重新校验')
      return
    }
    const sourceTemplatePath = templatePath.value
    const outputDir = await open({
      title: '选择批量生成输出文件夹（仅选择文件夹）',
      directory: true,
      multiple: false,
      defaultPath: parentDir(sourceTemplatePath),
    })
    if (!outputDir) return

    const skipRows = skipErrorRows
      ? Array.from(new Set((v.errors || []).filter((e) => e.row > 0).map((e) => e.row)))
      : []

    batchWizardStep.value = 2
    batchProcessing.value = true
    try {
      await executeBatchRender({
        sourceTemplatePath,
        xlsxPath: batchXlsxPath.value,
        outputDir,
        skipRows,
        namePattern: batchNamePattern.value.trim(),
      })
    } finally {
      batchProcessing.value = false
    }
  }

  async function importAndBatchRender() {
    if (batchProcessing.value || !templatePath.value || !templateManifest.value) return
    const sourceTemplatePath = templatePath.value
    batchProcessing.value = true
    try {
      const selected = await open({
        multiple: false,
        filters: [{ name: 'Excel 文件', extensions: ['xlsx'] }],
      })
      if (!selected) return

      const xlsxPath = selected
      const validation = await tauriCallSafe('validate_batch_import', {
        templatePath: sourceTemplatePath,
        xlsxPath,
      })
      if (!validation.ok) {
        ElMessage.error(userFacingError(validation.error, '校验失败'))
        return
      }

      const v = validation.data
      const { proceed, skipRows } = await showValidationDialog(v)
      if (!proceed) return

      const outputDir = await open({
        title: '选择批量生成输出文件夹（仅选择文件夹）',
        directory: true,
        multiple: false,
        defaultPath: parentDir(sourceTemplatePath),
      })
      if (!outputDir) return

      const summary = await executeBatchRender({
        sourceTemplatePath,
        xlsxPath,
        outputDir,
        skipRows,
        namePattern: '',
      })
      if (summary) {
        batchCompleteVisible.value = true
      }
    } finally {
      batchProcessing.value = false
    }
  }

  async function openBatchOutputDir() {
    const outputDir = batchCompleteResult.value.outputDir
    if (!outputDir) return
    await openPathWithFeedback(outputDir, '无法打开输出目录，请手动查看')
  }

  function openBatchSaveFromCompletion() {
    if (batchCompleteResult.value.rows.length) {
      openBatchSaveDialog(batchCompleteResult.value.rows, batchCompleteResult.value.templatePath)
    }
  }

  function openBatchSaveDialog(rows, sourceTemplatePath = templatePath.value) {
    batchSaveTemplatePath.value = sourceTemplatePath
    batchSaveRows.value = (rows || []).map((row, index) => ({
      key: `${index}`,
      outputPath: row.outputPath || '',
      values: row.values || {},
    }))
    batchSaveSelected.value = batchSaveRows.value.map((row) => row.key)
    batchSaveVisible.value = true
  }

  function toggleBatchSaveAll(value) {
    batchSaveSelected.value = value ? batchSaveRows.value.map((row) => row.key) : []
  }

  function invertBatchSaveSelection() {
    const selected = new Set(batchSaveSelected.value)
    batchSaveSelected.value = batchSaveRows.value.map((row) => row.key).filter((key) => !selected.has(key))
  }

  function toggleBatchSaveRow(key) {
    const idx = batchSaveSelected.value.indexOf(key)
    if (idx >= 0) {
      batchSaveSelected.value = batchSaveSelected.value.filter((k) => k !== key)
    } else {
      batchSaveSelected.value = [...batchSaveSelected.value, key]
    }
  }

  function batchSaveRowSummary(row) {
    const values = row.values || {}
    const parts = Object.values(values)
      .map((value) => {
        if (Array.isArray(value))
          return value
            .map((item) => {
              if (item && typeof item === 'object') {
                return `${item.prefix || ''}${item.text ?? item.name ?? ''}${item.suffix || ''}`
              }
              return String(item ?? '')
            })
            .filter(Boolean)
            .join('、')
        if (value && typeof value === 'object') {
          return `${value.prefix || ''}${value.text ?? value.name ?? ''}${value.suffix || ''}`
        }
        return String(value ?? '')
      })
      .filter(Boolean)
      .slice(0, 5)
    return parts.length ? parts.join(' | ') : '（空）'
  }

  async function submitBatchSave() {
    if (batchSaving.value) return
    const rows = batchSaveRows.value.filter((row) => batchSaveSelected.value.includes(row.key))
    if (!rows.length) {
      ElMessage.warning('请至少选择一行')
      return
    }
    batchSaving.value = true
    try {
      const payload = rows.map((row) => ({
        templatePath: batchSaveTemplatePath.value,
        outputPath: row.outputPath,
        values: row.values,
      }))
      const result = await tauriCallSafe('save_batch_history_rows', { rows: payload })
      if (result.ok) {
        ElMessage.success(`已保存 ${result.data} 行填写记录到模板历史`)
        batchSaveVisible.value = false
        batchCompleteDataSaved.value = true
        if (loadTemplateHistoryRuns) loadTemplateHistoryRuns()
      } else {
        ElMessage.error(userFacingError(result.error, '保存填写记录失败'))
      }
    } finally {
      batchSaving.value = false
    }
  }

  async function showValidationDialog(validation) {
    const v = validation
    const lines = []
    if (!v.templateIdMatch) {
      lines.push('⚠️ Excel 文件的模板 ID 与当前模板不一致，将按字段名称匹配导入。')
      lines.push('')
    }
    lines.push(`共 ${v.totalRows} 份记录，${v.validRows} 份有效。`)
    if (v.warnings?.length) {
      lines.push('', '警告：')
      for (const w of v.warnings) lines.push(`  · ${w.message}`)
    }
    const errorRowSet = new Set((v.errors || []).filter((e) => e.row > 0).map((e) => e.row))
    if (v.errors?.length) {
      lines.push('', '错误：')
      for (const e of v.errors.slice(0, 10)) {
        lines.push(e.row > 0 ? `  · 第 ${e.row + 1} 行：${e.message}` : `  · ${e.message}`)
      }
      if (v.errors.length > 10) lines.push(`  · ...还有 ${v.errors.length - 10} 个错误`)
    }
    if (v.validRows === 0) {
      if (v.totalRows > 0) lines.push('', '❌ 没有有效数据行，无法生成。')
      try {
        await ElMessageBox.alert(lines.join('\n'), '无有效数据', {
          confirmButtonText: '知道了',
          type: 'warning',
          customStyle: { whiteSpace: 'pre-line' },
        })
      } catch {
        // dismissed
      }
      return { proceed: false, skipRows: [] }
    }
    const hasErrors = v.errors.length > 0
    try {
      await ElMessageBox.confirm(lines.join('\n'), hasErrors ? '校验结果（有错误）' : '校验结果', {
        confirmButtonText: hasErrors ? '跳过错误行继续' : '开始生成',
        cancelButtonText: '取消',
        type: hasErrors ? 'warning' : 'info',
        customStyle: { whiteSpace: 'pre-line' },
      })
      return { proceed: true, skipRows: Array.from(errorRowSet) }
    } catch {
      return { proceed: false, skipRows: [] }
    }
  }

  return {
    batchProcessing,
    batchSaving,
    batchSaveVisible,
    batchSaveRows,
    batchSaveSelected,
    batchCompleteVisible,
    batchCompleteResult,
    batchCompleteDataSaved,
    batchWizardVisible,
    batchWizardStep,
    batchIncludeSample,
    batchXlsxPath,
    batchValidating,
    batchValidation,
    batchNamePattern,
    batchProgress,
    openBatchWizard,
    exportBatchTemplate,
    pickAndValidateBatchXlsx,
    validateBatchFile,
    runBatchRenderFromWizard,
    cancelBatchRender,
    handleBatchCommand,
    openBatchOutputDir,
    openBatchSaveFromCompletion,
    openBatchSaveDialog,
    toggleBatchSaveAll,
    invertBatchSaveSelection,
    toggleBatchSaveRow,
    batchSaveRowSummary,
    submitBatchSave,
  }
}
