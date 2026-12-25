import { ElMessage, ElMessageBox, ElNotification } from 'element-plus'
import { open, save } from '@tauri-apps/plugin-dialog'
import { log as diagLog } from '../../../shared/diagnostics.js'
import {
  DOCUMENT_FILTERS,
  appendUniqueDocuments,
  convertImportDocument,
  documentKind,
  reviewImageImports,
} from '../../../shared/pdf-tools/documentImport.js'
import {
  buildEvidencePdfRulePayload,
  createEvidenceFile,
  fileName,
  parentDir,
} from '../../../shared/pdf-tools/composables/useEvidencePdfSession.js'
import {
  formatFileSize,
  optimizeImportsLossless,
  sizeSavingText,
  summarizeOptimizedImports,
} from '../../../shared/pdf-tools/composables/pdfLosslessOptimize.js'
import {
  annotationRemovalSummary,
  formatProcessingWarningSummary,
} from '../../../shared/pdf-tools/processingWarnings.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import {
  emitOperationUpdate,
  hideLoading,
  showLoading,
  tauriCallQuiet,
  tauriCallSafe,
  userFacingError,
} from '../../../core/tauriBridge.js'
import { catalogFromMerge, catalogRows, separatorPageJobs } from './evidenceCatalog.js'

export async function localFileExists(path) {
  const res = await tauriCallQuiet('stat_local_file', { path })
  return Boolean(res.ok && res.data?.exists)
}

/**
 * Encapsulates I/O execution flows for EvidencePdfWorkbench:
 * file import, page count refresh, non-destructive bookmark cleanup, suffix conflict
 * resolution, rule execution (applyHeaderFooter), catalog export, and immediate cleanup.
 */
export function useEvidenceExecution({
  workflowMode,
  stage,
  overlayFiles,
  overlayRows,
  failedDocumentImports,
  overlayOutputDir,
  plannedOutputDir,
  selectedOverlayIndex,
  mergedImportPlan,
  mergedImportPlans,
  completedMergePath,
  completedEvidencePaths,
  existingBookmarkCount,
  existingBookmarkAlertVisible,
  optimizeSizeEnabled,
  outputMode,
  duplexSeparate,
  duplexCountBlankPages,
  fileSuffixEnabled,
  cleanupHeaderHeightMm,
  cleanupFooterHeightMm,
  existingElementsFilter,
  existingElementsVisible,
  truePreview,
  imageImportDialog,
  currentRules,
  numberedSeparatorMode,
  numberedSeparatorFiles,
  numberedSeparatorRules,
  resolvedHeaderFooter,
  canApplyOverlay,
  hasDetectedExistingHeaderFooter,
  busyState,
  detectAllHeaderFooter,
  fileExistingStatus,
  hasExistingHeader,
  hasExistingFooter,
  hasExistingPageNumber,
  hasExistingHeaderFooter,
  syncLegacyExistingElementState,
  checkAndConfirmKeepInsertConflicts,
  catalogFilesForCurrentRules,
  importMergedPdfAsEvidence,
  refreshPreview,
}) {
  const {
    importingEvidence,
    checkingOverlayPages,
    overlaying,
    deepDetecting,
    clearingBookmarks,
    exportingCatalog,
    quickCleanupRunning,
    isWorkbenchBusy,
    startOverlayProgressTimer,
    stopOverlayProgressTimer,
    setProgressLabel,
  } = busyState

  async function selectOverlayFiles() {
    if (isWorkbenchBusy.value) return
    const selected = await open({ multiple: true, filters: DOCUMENT_FILTERS })
    if (selected) await loadEvidenceFiles(Array.isArray(selected) ? selected : [selected])
  }

  async function handleEvidenceDrop(paths) {
    if (isWorkbenchBusy.value) {
      ElMessage.warning('当前正在读取或处理证据，请完成后再导入')
      return
    }
    if (workflowMode.value === 'split') {
      const pdfPaths = paths.filter((path) => documentKind(path) === 'pdf')
      if (pdfPaths.length) await importMergedPdfAsEvidence(pdfPaths)
      return
    }
    const supported = paths.filter((path) => documentKind(path))
    if (supported.length < paths.length) ElMessage.warning('已忽略不支持的格式；可添加 PDF、Word、JPG、PNG、WebP 或 BMP')
    if (supported.length) await loadEvidenceFiles(supported)
  }

  async function addManualEvidencePdf(failure) {
    if (isWorkbenchBusy.value) return
    const selected = await open({ multiple: false, filters: [{ name: '手动转换后的 PDF', extensions: ['pdf'] }] })
    const path = Array.isArray(selected) ? selected[0] : selected
    if (!path) return
    await loadEvidenceFiles([path])
    if (overlayFiles.value.some((file) => file.path === path)) {
      failedDocumentImports.value = failedDocumentImports.value.filter((item) => item.path !== failure.path)
      ElMessage.success('手动 PDF 已添加，可在文件列表中拖动调整顺序')
    }
  }

  async function loadEvidenceFiles(paths) {
    if (isWorkbenchBusy.value) {
      ElMessage.warning('当前正在读取或处理证据，请完成后再导入')
      return
    }
    importingEvidence.value = true
    let loadingId = null
    try {
      const existing = new Set(
        overlayFiles.value.flatMap((file) => [file.path, file.sourcePath, ...(file.sourcePaths || [])].filter(Boolean)),
      )
      const imageSources = new Map()
      const candidates = await reviewImageImports(
        [...new Set(paths)].filter((path) => documentKind(path) && !existing.has(path)),
        async (group) => {
          if (!imageImportDialog.value?.open) return null
          const path = await imageImportDialog.value.open(group)
          if (path) imageSources.set(path, group)
          return path
        },
      )
      if (!candidates) return
      const converted = []
      for (const [index, path] of candidates.entries()) {
        try {
          if (documentKind(path) !== 'pdf') {
            loadingId ??= showLoading('正在将文档或图片转为 PDF…')
            emitOperationUpdate(loadingId, `准备 PDF (${index + 1}/${candidates.length})：${fileName(path)}`)
          }
          const resolved = await convertImportDocument(path, tauriCallQuiet)
          converted.push({ ...createEvidenceFile(resolved), sourcePath: path, sourcePaths: imageSources.get(path) })
          failedDocumentImports.value = failedDocumentImports.value.filter((item) => item.path !== path)
        } catch (error) {
          const failure = { path, error: userFacingError(error, '自动转换失败') }
          failedDocumentImports.value = [...failedDocumentImports.value.filter((item) => item.path !== path), failure]
        }
      }
      if (!converted.length) return
      stage.value = 0
      mergedImportPlan.value = null
      mergedImportPlans.value = []
      const addedPaths = new Set(converted.map((item) => item.path))
      overlayFiles.value = appendUniqueDocuments(overlayFiles.value, converted)
      if (selectedOverlayIndex.value >= overlayFiles.value.length) selectedOverlayIndex.value = 0
      await refreshOverlayPageCounts({ onlyPaths: addedPaths, preserveExistingStatus: true })
      await checkExistingBookmarks()
    } finally {
      if (loadingId) hideLoading(loadingId)
      importingEvidence.value = false
    }
  }

  async function optimizePayloadInputsLossless(payload) {
    const noop = (data) => data
    if (!optimizeSizeEnabled.value || !payload?.items?.length) return noop
    const originals = [...new Set(payload.items.map((item) => item.inputPath).filter(Boolean))]
    if (!originals.length) return noop
    const outputDir = payload.session?.outputRule?.outputDir || parentDir(payload.items[0]?.outputPath || '')
    const loadingId = showLoading('Doclet 正在无损优化 PDF…')
    const reportOptimizeProgress = (index, total, path) => {
      const label = `正在优化体积 ${index}/${total}: ${fileName(path)}`
      emitOperationUpdate(loadingId, label)
      setProgressLabel(label)
    }
    let decisions
    try {
      decisions = await optimizeImportsLossless(originals, outputDir, reportOptimizeProgress)
    } finally {
      hideLoading(loadingId)
    }
    const originalToCopy = new Map()
    const copyToOriginal = new Map()
    decisions.forEach((decision, index) => {
      if (!decision.optimized) return
      originalToCopy.set(originals[index], decision.path)
      copyToOriginal.set(decision.path, originals[index])
    })
    const summary = summarizeOptimizedImports(decisions)
    if (summary.count > 0) {
      ElMessage.success(
        `处理前已优化 ${summary.count} 个文件(共 ${formatFileSize(summary.inputSize)} → ${formatFileSize(summary.outputSize)});原件未修改,优化副本保存在输出文件夹`,
      )
    }
    if (originalToCopy.size) {
      payload.items.forEach((item) => {
        const copy = originalToCopy.get(item.inputPath)
        if (copy) item.inputPath = copy
      })
    }
    return (data) => {
      if (!copyToOriginal.size || !data) return data
      ;(data.results || []).forEach((item) => {
        const original = copyToOriginal.get(item.inputPath)
        if (original) item.inputPath = original
      })
      ;(data.failed || []).forEach((item) => {
        const original = copyToOriginal.get(item.path)
        if (original) item.path = original
      })
      return data
    }
  }

  function notifyExportOptimizeSummary(data) {
    const opt = data?.optimize
    if (!opt || !opt.count) return
    ElMessage.success(`导出结果已就地优化 ${opt.count} 个文件：共 ${sizeSavingText(opt.inputSize, opt.outputSize)}`)
  }

  async function checkExistingBookmarks() {
    existingBookmarkCount.value = 0
    existingBookmarkAlertVisible.value = true
    const files = overlayFiles.value
    if (!files.length) return
    let count = 0
    for (const file of files) {
      try {
        const result = await tauriCallQuiet('has_pdf_bookmarks', { input: file.path })
        if (result.ok && result.data) count++
      } catch {
        // Ignore per-file probe error
      }
    }
    existingBookmarkCount.value = count
  }

  async function clearExistingBookmarks() {
    if (clearingBookmarks.value || isWorkbenchBusy.value) return
    try {
      await ElMessageBox.confirm(
        `确认清除这 ${existingBookmarkCount.value} 个 PDF 文件中的已有书签吗？将生成无书签副本并自动切换至队列，原文件保持不变。`,
        '清除书签确认',
        {
          confirmButtonText: '生成无书签副本',
          cancelButtonText: '取消',
          type: 'warning',
        },
      )
    } catch {
      return
    }
    if (isWorkbenchBusy.value || !overlayFiles.value.length) return
    clearingBookmarks.value = true
    let cleared = 0
    let failed = 0
    let firstError = ''
    try {
      const files = [...overlayFiles.value]
      for (const file of files) {
        try {
          const result = await tauriCallSafe('has_pdf_bookmarks', { input: file.path })
          if (result.ok && result.data) {
            const rm = await tauriCallSafe('remove_pdf_bookmarks', { input: file.path })
            if (rm.ok) {
              if (typeof rm.data === 'string' && rm.data && rm.data !== file.path) {
                file.sourcePath = file.sourcePath || file.path
                file.path = rm.data
                file.name = fileName(rm.data)
                file.outputPath = ''
              }
              cleared++
            } else {
              failed++
              if (!firstError) firstError = rm.error || '清除书签失败'
            }
          }
        } catch (err) {
          failed++
          if (!firstError) firstError = err?.message || '清除书签失败'
        }
      }
      if (cleared > 0) {
        overlayFiles.value = [...overlayFiles.value]
        refreshPreview()
      }
      if (failed === 0 && cleared > 0) {
        existingBookmarkCount.value = 0
        existingBookmarkAlertVisible.value = false
        ElMessage.success(`已为 ${cleared} 个文件生成无书签副本，原文件保持不变`)
      } else if (failed > 0 && cleared > 0) {
        await checkExistingBookmarks()
        ElMessage.warning(`已为 ${cleared} 个文件生成无书签副本，${failed} 个失败：${firstError}`)
      } else if (failed > 0) {
        ElMessage.error(`清除书签失败：${firstError}`)
      } else {
        existingBookmarkCount.value = 0
        existingBookmarkAlertVisible.value = false
        ElMessage.info('未发现需要清除的书签')
      }
    } finally {
      clearingBookmarks.value = false
    }
  }

  async function selectOverlayOutputDir() {
    if (isWorkbenchBusy.value) return
    const selected = await open({
      title: '选择证据输出文件夹（仅选择文件夹）',
      directory: true,
    })
    if (selected) overlayOutputDir.value = selected
  }

  async function openWorkbenchPath(path, fallback = '无法打开目标路径') {
    if (path) await openPathWithFeedback(path, fallback)
  }

  async function openPlannedOutputDir() {
    if (!overlayFiles.value.length) return
    await openPathWithFeedback(plannedOutputDir.value, '无法打开文件夹')
  }

  async function openEvidenceFile(row) {
    const path = row?.outputPath || row?.path
    if (!path) return
    await openPathWithFeedback(path, '无法打开 PDF 文件')
  }

  async function refreshOverlayPageCounts({ onlyPaths = null, preserveExistingStatus = false } = {}) {
    if (checkingOverlayPages.value) return
    checkingOverlayPages.value = true
    try {
      for (const file of overlayFiles.value) {
        if (onlyPaths && !onlyPaths.has(file.path) && Number(file.pages) > 0) continue
        const hadExisting = Boolean(file.existingElements?.length || hasExistingHeaderFooter(file))
        if (!preserveExistingStatus || !hadExisting) {
          file.statusText = '读取页数'
          file.statusType = 'warning'
        }
        const result = await tauriCallQuiet('get_pdf_page_count', { input: file.path })
        if (result.ok) {
          file.pages = result.data
          if (preserveExistingStatus && hadExisting) {
            const status = fileExistingStatus(file)
            file.statusText = status.text
            file.statusType = status.type
          } else {
            file.statusText = '就绪'
            file.statusType = 'success'
          }
        } else {
          file.pages = 0
          file.statusText = '页数失败'
          file.statusType = 'danger'
        }
      }
    } finally {
      checkingOverlayPages.value = false
    }
  }

  /**
   * When suffix is disabled in non-merge_only modes, check whether output files already exist.
   * Because the Rust backend never overwrites existing files (unique_output_path),
   * always allocate non-colliding numbered copies across the entire batch.
   */
  async function resolveSuffixConflicts(payload) {
    if (payload.merge?.outputMode === 'merge_only') return payload
    if (fileSuffixEnabled.value) return payload
    const items = payload.items || []
    const conflicts = []
    const seenOutputs = new Set()
    for (const item of items) {
      const duplicateInBatch = seenOutputs.has(item.outputPath)
      seenOutputs.add(item.outputPath)
      if (duplicateInBatch) {
        conflicts.push(item)
        continue
      }
      try {
        if (await localFileExists(item.outputPath)) conflicts.push(item)
      } catch {
        /* ignore check errors */
      }
    }
    if (!conflicts.length) return payload

    try {
      await ElMessageBox.confirm(
        `${conflicts.length} 个输出路径已存在同名文件。为保护原文件与已有导出，将自动添加编号后缀保存新副本。`,
        '文件名冲突提示',
        {
          confirmButtonText: '自动编号并继续',
          cancelButtonText: '取消处理',
          type: 'warning',
        },
      )
    } catch {
      return null
    }

    const reserved = new Set(items.filter((it) => !conflicts.includes(it)).map((it) => it.outputPath))
    for (const item of items) {
      if (!conflicts.includes(item)) continue
      const dot = item.outputPath.lastIndexOf('.')
      const base = dot > 0 ? item.outputPath.slice(0, dot) : item.outputPath
      const ext = dot > 0 ? item.outputPath.slice(dot) : '.pdf'
      let seq = 1
      let candidate
      do {
        candidate = `${base}_${seq}${ext}`
        seq++
      } while (reserved.has(candidate) || (await localFileExists(candidate).catch(() => false)))
      reserved.add(candidate)
      item.outputPath = candidate
    }
    for (const sessionItem of payload.session?.items || []) {
      const matched = items.find((it) => it.inputPath === sessionItem.sourcePath)
      if (matched) sessionItem.outputPath = matched.outputPath
    }
    return payload
  }

  async function applyHeaderFooter() {
    if (!canApplyOverlay.value || isWorkbenchBusy.value) return
    completedMergePath.value = ''
    completedEvidencePaths.value = []
    overlaying.value = true
    try {
      overlayRows.value.forEach((file) => syncLegacyExistingElementState(file))
      const conflictConfirmed = await checkAndConfirmKeepInsertConflicts(overlayRows.value, currentRules.value)
      if (!conflictConfirmed) return

      const effectiveRules =
        outputMode.value === 'merge_only'
          ? { ...numberedSeparatorRules.value, fileSuffixEnabled: true, fileSuffixText: 'processed' }
          : numberedSeparatorRules.value
      let payload = buildEvidencePdfRulePayload(numberedSeparatorFiles.value, effectiveRules, overlayOutputDir.value)
      if (numberedSeparatorMode.value) payload.session.outputRule.duplexCountBlankPages = true
      const catalogFileSnapshot = catalogFilesForCurrentRules()
      if (payload.merge.enabled && payload.merge.duplexSeparate && currentRules.value.duplexCountBlankPages) {
        try {
          payload.merge.blankPageJobs = separatorPageJobs(overlayRows.value, resolvedHeaderFooter.value)
        } catch (sepErr) {
          ElMessage.warning(sepErr?.message || '请先启用页码后再将空白分隔页计入页码')
          return
        }
      }
      payload = await resolveSuffixConflicts(payload)
      if (!payload) return
      payload.optimizeOutput = optimizeSizeEnabled.value
      const restoreInputs = await optimizePayloadInputsLossless(payload)

      overlayFiles.value.forEach((file) => {
        file.statusText = '处理中…'
        file.statusType = 'info'
        file.statusDetail = ''
      })

      const startTime = Date.now()
      startOverlayProgressTimer(startTime)

      const result = await tauriCallSafe('apply_evidence_pdf_rules', { args: payload })
      restoreInputs(result.ok ? result.data : null)
      const elapsedMs = Date.now() - startTime
      stopOverlayProgressTimer()
      if (!result.ok) {
        ElMessage.error(userFacingError(result.error, 'PDF 处理失败'))
        overlayFiles.value.forEach((file) => {
          file.statusText = '失败'
          file.statusType = 'danger'
        })
        return
      }
      notifyExportOptimizeSummary(result.data)

      const merge = result.data.merge
      const intermediatesRemoved = merge?.status === 'done' && merge.outputMode === 'merge_only'
      const successByInput = new Map((result.data.results || []).map((item) => [item.inputPath, item]))
      const failedByInput = new Map((result.data.failed || []).map((item) => [item.path, item]))
      overlayFiles.value.forEach((file) => {
        const success = successByInput.get(file.path)
        const failed = failedByInput.get(file.path)
        if (success) {
          file.outputPath = intermediatesRemoved ? '' : success.outputPath
          const warnings = success.warnings || []
          file.statusDetail = [
            annotationRemovalSummary([success]),
            ...formatProcessingWarningSummary([{ inputPath: file.path, warnings }]),
          ]
            .filter(Boolean)
            .join('；')
          file.statusText = warnings.length ? '完成，需注意' : '完成'
          file.statusType = warnings.length ? 'warning' : 'success'
        } else if (failed) {
          file.statusText = '失败'
          file.statusType = 'danger'
          file.statusDetail = userFacingError(failed.message, '处理失败', 300)
        } else {
          file.statusText = result.data.cancelled ? '已取消' : '未处理'
          file.statusType = 'info'
          file.statusDetail = ''
        }
      })

      const failedCount = result.data.failed?.length || 0
      const successCount = result.data.results?.length || 0
      const warningCount = (result.data.results || []).filter((item) => item.warnings?.length).length
      completedMergePath.value = merge?.status === 'done' ? merge.outputPath || '' : ''
      if (workflowMode.value === 'merge' && completedMergePath.value) {
        try {
          const duplex = Boolean(payload.merge?.duplexSeparate)
          const count = await tauriCallQuiet('get_pdf_page_count', { input: completedMergePath.value })
          if (!count.ok) throw new Error('无法读取合并 PDF 的总页数')
          const rows = catalogFromMerge(
            result.data.results || [],
            catalogFileSnapshot,
            duplex,
            count.data,
            Boolean(payload.session?.outputRule?.duplexCountBlankPages),
          )
          const catalog = await tauriCallSafe('export_merged_evidence_catalog', {
            mergedPath: completedMergePath.value,
            rows,
          })
          if (!catalog.ok) throw new Error(userFacingError(catalog.error, '目录保存失败'))
          ElNotification({
            title: '证据目录已生成',
            message: `目录与合并 PDF 保存在同一文件夹：${catalog.data}`,
            type: 'success',
            duration: 0,
          })
        } catch (error) {
          ElNotification({
            title: '合并完成，但目录未生成',
            message: error.message || '无法核对页码',
            type: 'warning',
            duration: 0,
          })
        }
      }
      completedEvidencePaths.value = intermediatesRemoved
        ? []
        : (result.data.results || []).map((item) => item.outputPath).filter(Boolean)

      diagLog.info(
        'processing.result',
        `处理完成 ${successCount}/${successCount + failedCount} (${(elapsedMs / 1000).toFixed(1)}s)`,
        {
          elapsedMs,
          successCount,
          failedCount,
          warningCount,
          results: (result.data.results || []).map((r) => ({
            file: r.inputPath?.split(/[/\\]/).pop(),
            warnings: r.warnings,
          })),
          failed: (result.data.failed || []).map((f) => ({
            file: f.path?.split(/[/\\]/).pop(),
            error: f.message?.slice(0, 100),
          })),
          rules: {
            cleanupHeaderEnabled: currentRules.value.cleanupHeaderEnabled,
            cleanupFooterEnabled: currentRules.value.cleanupFooterEnabled,
            headerMode: currentRules.value.headerMode,
            headerInsertEnabled: currentRules.value.headerInsertEnabled,
          },
        },
      )

      const warningDetails = [
        ...formatProcessingWarningSummary(result.data.results || []),
        ...(merge?.warnings || []).map((w) => `合并提示：${w}`),
      ]
      const annotationSummary = annotationRemovalSummary(result.data.results || [])
      if (annotationSummary)
        ElNotification({ title: '批注清理结果', message: annotationSummary, type: 'info', duration: 0 })

      if (result.data.cancelled) {
        ElNotification({
          title: '处理已取消',
          message: `已完成 ${successCount} 个 PDF；未处理文件保持原样`,
          type: 'warning',
          duration: 0,
        })
        return
      }

      if (merge?.status === 'done') {
        const cleanupText =
          merge.outputMode === 'merge_only' ? `，已清理 ${merge.removedIntermediates || 0} 个中间副本` : ''
        const msg = `已完成 ${successCount} 个 PDF，并已合并${cleanupText}`
        ElNotification({ title: '处理完成', message: msg, type: 'success', duration: 0 })
      } else if (failedCount) {
        ElMessage.warning(`已完成 ${successCount} 个，失败 ${failedCount} 个`)
      } else if (merge?.status === 'skipped') {
        ElMessage.warning(`已完成 ${successCount} 个 PDF，${merge.message || '未合并'}`)
      } else if (!warningDetails.length) {
        ElMessage.success(`已完成 ${successCount} 个 PDF`)
      }

      if (warningDetails.length) {
        ElNotification({
          title: '处理提示（已汇总）',
          message: warningDetails.join('\n'),
          type: 'warning',
          duration: 0,
        })
      }
    } catch (err) {
      stopOverlayProgressTimer()
      ElMessage.error(userFacingError(err?.message || err, 'PDF 处理失败'))
      overlayFiles.value.forEach((file) => {
        file.statusText = '失败'
        file.statusType = 'danger'
      })
    } finally {
      overlaying.value = false
    }
  }

  async function exportEvidenceCatalog() {
    if (exportingCatalog.value || isWorkbenchBusy.value) return
    exportingCatalog.value = true
    try {
      if (failedDocumentImports.value.length) throw new Error('有文件导入失败，请先处理或移除失败项')
      checkingOverlayPages.value = true
      try {
        for (const file of overlayFiles.value) {
          const result = await tauriCallQuiet('get_pdf_page_count', { input: file.path })
          if (!result.ok || !Number.isInteger(Number(result.data)) || Number(result.data) <= 0) {
            file.pages = 0
            throw new Error(`无法读取 ${file.name} 的页数，请检查文件后重试`)
          }
          file.pages = Number(result.data)
        }
      } finally {
        checkingOverlayPages.value = false
      }
      const rows = catalogRows(
        catalogFilesForCurrentRules(),
        outputMode.value !== 'files_only' && duplexSeparate.value && duplexCountBlankPages.value,
      )
      const sourcePaths = overlayFiles.value.flatMap((file) =>
        [file.path, file.sourcePath, ...(file.sourcePaths || [])].filter(Boolean),
      )
      const path = await save({ defaultPath: '证据目录.docx', filters: [{ name: 'Word 文档', extensions: ['docx'] }] })
      if (!path) return
      const result = await tauriCallSafe('export_evidence_catalog', { outputPath: path, rows, sourcePaths })
      if (!result.ok) throw new Error(userFacingError(result.error, '导出失败'))
      ElMessage.success('已按当前列表导出目录；合并设置或列表改变后请重新导出')
    } catch (error) {
      ElMessage.error(error.message || '证据目录导出失败')
    } finally {
      exportingCatalog.value = false
    }
  }

  async function deepDetectAllHeaderFooter() {
    if (isWorkbenchBusy.value) return
    if (!overlayFiles.value.length) {
      ElMessage.info('请先导入 PDF 文件')
      return
    }
    deepDetecting.value = true
    try {
      await detectAllHeaderFooter({ silent: false })
    } finally {
      deepDetecting.value = false
    }
  }

  async function markRemoveExistingHeaderFooter() {
    if (isWorkbenchBusy.value) return
    const targets = overlayFiles.value.filter(hasExistingHeaderFooter)
    if (!targets.length) {
      ElMessage.info('当前列表没有检测到现有页眉页脚')
      return
    }
    try {
      await ElMessageBox.confirm(
        '将标记删除已确认的现有页眉、页脚和页码。不会遮盖正文；无法可靠删除的内容会保留并提示。是否插入新内容由当前设置决定。',
        '删除现有页眉页脚',
        {
          confirmButtonText: '标记删除',
          cancelButtonText: '取消',
          type: 'warning',
        },
      )
    } catch {
      return
    }
    if (isWorkbenchBusy.value) return
    overlayFiles.value.filter(hasExistingHeaderFooter).forEach((file) => {
      ;(file.existingElements || []).forEach((element) => {
        element.decision = 'delete'
      })
      syncLegacyExistingElementState(file)
      if (hasExistingHeader(file)) {
        file.removeExistingHeader = true
        file.existingHeaderEdited = false
      }
      if (hasExistingFooter(file)) {
        file.removeExistingFooter = true
        file.existingFooterEdited = false
      }
      if (hasExistingPageNumber(file)) {
        file.removeExistingPageNumber = true
        file.existingPageNumberEdited = false
      }
      const status = fileExistingStatus(file)
      file.statusText = status.text
      file.statusType = status.type
    })
    truePreview.value = null
    refreshPreview()
  }

  async function immediateDeleteExistingHeaderFooter() {
    if (isWorkbenchBusy.value) return
    if (!overlayFiles.value.length) {
      ElMessage.info('请先导入 PDF 文件')
      return
    }
    if (!hasDetectedExistingHeaderFooter.value) {
      deepDetecting.value = true
      try {
        await detectAllHeaderFooter({ silent: true })
      } finally {
        deepDetecting.value = false
      }
    }
    if (!overlayFiles.value.length || !hasDetectedExistingHeaderFooter.value) {
      ElMessage.info('未检测到现有页眉页脚或页码')
      return
    }
    const hasDecision = overlayFiles.value.some((file) => (file.existingElements || []).some((el) => el.decision))
    if (!hasDecision) {
      try {
        await ElMessageBox.confirm(
          '尚未确认任何页眉页脚内容。请先使用"一键保留"或"一键忽略"确认检测结果，然后再执行删除。',
          '需要先确认',
          { confirmButtonText: '打开确认面板', cancelButtonText: '取消', type: 'info' },
        )
        existingElementsFilter.value = 'all'
        existingElementsVisible.value = true
      } catch {
        // user cancelled
      }
      return
    }
    let action
    try {
      await ElMessageBox.confirm('请选择操作方式：', '删除已确认的页眉页脚', {
        confirmButtonText: '立即删除',
        cancelButtonText: '标记删除',
        distinguishCancelAndClose: true,
        type: 'warning',
      })
      action = 'immediate'
    } catch (e) {
      action = e === 'cancel' ? 'mark' : null
    }
    if (!action || isWorkbenchBusy.value || !overlayFiles.value.length) return
    if (action === 'mark') {
      await markRemoveExistingHeaderFooter()
      return
    }
    await executeImmediateDelete()
  }

  async function executeImmediateDelete() {
    if (isWorkbenchBusy.value) return
    const deleteCount = overlayFiles.value.reduce(
      (sum, file) => sum + (file.existingElements || []).filter((e) => e.decision === 'delete').length,
      0,
    )
    if (!deleteCount) {
      ElMessage.info('没有标记为删除的内容')
      return
    }

    try {
      await ElMessageBox.confirm(
        `将立即删除 ${deleteCount} 项已确认的页眉页脚内容。处理后的文件将放在源文件旁边的 _cleaned 文件夹中。`,
        '确认立即删除',
        { confirmButtonText: '执行删除', cancelButtonText: '取消', type: 'warning' },
      )
    } catch {
      return
    }

    if (isWorkbenchBusy.value || !overlayFiles.value.length) return
    const firstFile = overlayFiles.value[0]
    if (!firstFile?.path) return
    const sourceDir = parentDir(firstFile.path)
    const outputDir = `${sourceDir}/_cleaned`

    overlayFiles.value.forEach((file) => syncLegacyExistingElementState(file))

    quickCleanupRunning.value = true
    overlaying.value = true
    try {
      const hasHeaderDelete = overlayFiles.value.some((f) =>
        (f.existingElements || []).some((e) => e.kind === 'header' && e.decision === 'delete'),
      )
      const hasFooterDelete = overlayFiles.value.some((f) =>
        (f.existingElements || []).some(
          (e) => (e.kind === 'footerText' || e.kind === 'pageNumber') && e.decision === 'delete',
        ),
      )
      const cleanupRules = {
        headerMode: 'none',
        headerInsertEnabled: false,
        footerInsertEnabled: false,
        pageNumberEnabled: false,
        footerEnabled: false,
        normalizeA4: false,
        removeAnnotations: false,
        outputMode: 'files_only',
        cleanupHeaderEnabled: hasHeaderDelete,
        cleanupFooterEnabled: hasFooterDelete,
        cleanupHeaderHeightMm: cleanupHeaderHeightMm.value,
        cleanupFooterHeightMm: cleanupFooterHeightMm.value,
      }
      const payload = buildEvidencePdfRulePayload(overlayRows.value, cleanupRules, outputDir)
      payload.optimizeOutput = optimizeSizeEnabled.value
      const restoreInputs = await optimizePayloadInputsLossless(payload)
      overlayRows.value.forEach((file) => {
        file.statusText = '处理中'
        file.statusType = 'warning'
        file.statusDetail = ''
      })

      const result = await tauriCallSafe('apply_evidence_pdf_rules', { args: payload })
      restoreInputs(result.ok ? result.data : null)
      if (!result.ok) {
        ElMessage.error(userFacingError(result.error, '页眉页脚删除失败'))
        overlayFiles.value.forEach((file) => {
          file.statusText = '失败'
          file.statusType = 'danger'
        })
        return
      }
      notifyExportOptimizeSummary(result.data)

      const successByInput = new Map((result.data.results || []).map((item) => [item.inputPath, item]))
      const failedByInput = new Map((result.data.failed || []).map((item) => [item.path, item]))
      overlayFiles.value.forEach((file) => {
        const success = successByInput.get(file.path)
        const failed = failedByInput.get(file.path)
        if (success) {
          const warnings = success.warnings || []
          file.outputPath = success.outputPath
          file.statusText = warnings.length ? '完成，需注意' : '已完成'
          file.statusType = warnings.length ? 'warning' : 'success'
          file.statusDetail = formatProcessingWarningSummary([
            { inputPath: file.path, warnings },
          ]).join('；')
        } else if (failed) {
          file.statusText = '失败'
          file.statusType = 'danger'
          file.statusDetail = userFacingError(failed.message, '处理失败', 300)
        } else {
          file.statusText = result.data.cancelled ? '已取消' : '未处理'
          file.statusType = 'info'
          file.statusDetail = ''
        }
      })

      const successCount = result.data.results?.length || 0
      const failedCount = result.data.failed?.length || 0
      const warningDetails = formatProcessingWarningSummary(result.data.results || [])
      if (result.data.cancelled) {
        ElMessage.warning(`删除已取消，已完成 ${successCount} 个 PDF；未处理文件保持原样`)
      } else if (failedCount) {
        ElMessage.warning(`已完成 ${successCount} 个，失败 ${failedCount} 个。输出文件夹：${outputDir}`)
      } else if (warningDetails.length) {
        ElMessage.warning(`已完成 ${successCount} 个 PDF，但有 ${warningDetails.length} 条提示，请查看列表详情`)
      } else {
        ElMessage.success(`已完成 ${successCount} 个 PDF，输出文件夹：${outputDir}`)
      }
      if (warningDetails.length && !result.data.cancelled) {
        ElNotification({
          title: '删除提示（已汇总）',
          message: warningDetails.join('\n'),
          type: 'warning',
          duration: 0,
        })
      }
    } catch (err) {
      ElMessage.error(userFacingError(err?.message || err, '页眉页脚删除失败'))
    } finally {
      quickCleanupRunning.value = false
      overlaying.value = false
    }
  }

  return {
    selectOverlayFiles,
    handleEvidenceDrop,
    addManualEvidencePdf,
    loadEvidenceFiles,
    optimizePayloadInputsLossless,
    notifyExportOptimizeSummary,
    checkExistingBookmarks,
    clearExistingBookmarks,
    selectOverlayOutputDir,
    openWorkbenchPath,
    openPlannedOutputDir,
    openEvidenceFile,
    refreshOverlayPageCounts,
    resolveSuffixConflicts,
    applyHeaderFooter,
    exportEvidenceCatalog,
    deepDetectAllHeaderFooter,
    markRemoveExistingHeaderFooter,
    immediateDeleteExistingHeaderFooter,
    executeImmediateDelete,
  }
}
