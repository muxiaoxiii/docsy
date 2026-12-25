/**
 * Facade composable for TemplateView — composes:
 * - useTemplateSettings (separator, history privacy policy, trash, template database)
 * - useTemplateBuild (Word scanning, field editing, split/merge, undo, save)
 * - useTemplateFill (filling, references, autocomplete, live preview, rendering)
 * - useBatchFill (3-step batch wizard, live progress & cancel, atomic batch history)
 *
 * Preserves the full public contract consumed by TemplateView.vue and tests.
 */
import { computed, getCurrentInstance, onActivated, onDeactivated, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { open } from '@tauri-apps/plugin-dialog'
import { hasDesktopRuntime } from '../../../core/desktopRuntime.js'
import { fileName } from '../../../core/filePath.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import { tauriCallSafe, userFacingError } from '../../../core/tauriBridge.js'
import { registerSnapshotProvider } from '../../../shared/diagnostics.js'
import { groupHistoryRuns, syncReferenceSourceFromKey } from './fieldRowUtils.js'
import { useTemplateSettings } from './useTemplateSettings.js'
import { useTemplateBuild } from './useTemplateBuild.js'
import { useTemplateFill } from './useTemplateFill.js'
import { useBatchFill } from './useBatchFill.js'

const PINNED_STORAGE_KEY = 'docsy.template.pinnedPaths'

function loadPinnedPaths() {
  try {
    const raw = window.localStorage.getItem(PINNED_STORAGE_KEY)
    const parsed = raw ? JSON.parse(raw) : []
    return Array.isArray(parsed) ? parsed : []
  } catch {
    return []
  }
}

export function useTemplateState() {
  const activeTab = ref('build')
  const templatePath = ref('')
  const templateManifest = ref(null)
  const templateLibrary = ref([])
  const templateLibraryLoading = ref(false)
  const templateLibrarySearch = ref('')
  const pinnedTemplatePaths = ref(loadPinnedPaths())
  const filenameTokens = ref([])

  // Export dialog state
  const exportDialogVisible = ref(false)
  const exportTemplateList = ref([])
  const exportSelectedPaths = ref([])
  const exportResult = ref('')
  let exportResultDir = ''

  // History runs state
  const historyRuns = ref([])
  const historyRunsLoading = ref(false)
  const historySearch = ref('')
  const expandedHistoryGroups = reactive(new Set())

  // Forward declarations for cross-composable callbacks
  let loadHistoryContextRef = null
  let openTemplatePackageRef = null

  function loadFilenameTokens(manifest) {
    const savedTokens = manifest?.filenameTemplate?.tokens
    filenameTokens.value = savedTokens?.length
      ? savedTokens.map((token) => ({ ...token }))
      : [
          { id: crypto.randomUUID(), type: 'preset', value: '模板名' },
          { id: crypto.randomUUID(), type: 'literal', value: '-' },
          { id: crypto.randomUUID(), type: 'preset', value: '日期' },
        ]
  }

  // ── 1. Settings composable ────────────────────────────────────────────────────
  const settings = useTemplateSettings(
    (applyLast) => loadHistoryContextRef?.(applyLast),
    loadTemplateHistoryRuns,
  )

  // ── 2. Build composable ───────────────────────────────────────────────────────
  const build = useTemplateBuild({
    activeTab,
    templatePath,
    templateManifest,
    templateLibrary,
    loadTemplateLibrary,
    openTemplatePackage: (path, manifest) => openTemplatePackageRef?.(path, manifest),
    loadFilenameTokens,
    filenameTokens,
  })

  // ── 3. Fill composable ────────────────────────────────────────────────────────
  const batchProcessingRef = ref(false)
  const fill = useTemplateFill({
    templatePath,
    templateManifest,
    filenameTokens,
    itemSeparatorSetting: settings.itemSeparatorSetting,
    batchProcessing: batchProcessingRef,
    loadTemplateHistoryRuns,
    undoStack: build.undoStack,
    loadFilenameTokens,
  })
  loadHistoryContextRef = fill.loadHistoryContext
  openTemplatePackageRef = fill.openTemplatePackage

  // ── 4. Batch composable ───────────────────────────────────────────────────────
  const batch = useBatchFill(
    templatePath,
    templateManifest,
    fill.normalizeValues,
    fill.normalizeStructureOverrides,
    settings.itemSeparatorSetting,
    loadTemplateHistoryRuns,
  )
  watch(batch.batchProcessing, (val) => {
    batchProcessingRef.value = val
  })

  // ── Library sorting / pinning / search ────────────────────────────────────────
  const sortedTemplateLibrary = computed(() => {
    const query = templateLibrarySearch.value.trim().toLowerCase()
    const pinnedSet = new Set(pinnedTemplatePaths.value)
    return templateLibrary.value
      .filter((item) => !query || (item.name || '').toLowerCase().includes(query))
      .map((item) => ({ ...item, pinned: pinnedSet.has(item.path) }))
      .sort((a, b) => Number(b.pinned) - Number(a.pinned))
  })

  function togglePinTemplate(path) {
    if (!path) return
    const next = pinnedTemplatePaths.value.includes(path)
      ? pinnedTemplatePaths.value.filter((p) => p !== path)
      : [path, ...pinnedTemplatePaths.value]
    pinnedTemplatePaths.value = next
    try {
      window.localStorage.setItem(PINNED_STORAGE_KEY, JSON.stringify(next))
    } catch {
      // Ignore storage quota errors
    }
  }

  // ── History computed & actions ────────────────────────────────────────────────
  const groupedHistoryRuns = computed(() => groupHistoryRuns(historyRuns.value))

  function runMatchesKeyword(run, keyword) {
    if ((run.templateName || '').toLowerCase().includes(keyword)) return true
    if ((run.outputPath || '').toLowerCase().includes(keyword)) return true
    if (
      Array.isArray(run.fieldSummaries) &&
      run.fieldSummaries.some(
        (item) =>
          (item.label || '').toLowerCase().includes(keyword) || (item.display || '').toLowerCase().includes(keyword),
      )
    ) {
      return true
    }
    const vals = run.fieldValues || {}
    return Object.entries(vals).some(([k, v]) => {
      if (k.toLowerCase().includes(keyword)) return true
      if (typeof v === 'string') return v.toLowerCase().includes(keyword)
      if (Array.isArray(v)) return JSON.stringify(v).toLowerCase().includes(keyword)
      return String(v ?? '')
        .toLowerCase()
        .includes(keyword)
    })
  }

  const filteredGroupedHistoryRuns = computed(() => {
    const keyword = historySearch.value.trim().toLowerCase()
    if (!keyword) return groupedHistoryRuns.value
    return groupedHistoryRuns.value
      .map((group) => {
        if ((group.templateName || '').toLowerCase().includes(keyword)) return group
        const matchingRuns = group.runs.filter((run) => runMatchesKeyword(run, keyword))
        return matchingRuns.length ? { ...group, runs: matchingRuns } : null
      })
      .filter(Boolean)
  })

  function expandHistoryGroup(templateId) {
    expandedHistoryGroups.add(templateId)
  }

  function collapseHistoryGroup(templateId) {
    expandedHistoryGroups.delete(templateId)
  }

  function templatePackageDialogOptions() {
    const options = { multiple: false, title: '选择 Docsy 模板包（.docsytpl）' }
    if (!/Mac/i.test(navigator.platform || '')) {
      options.filters = [{ name: 'Docsy 模板包', extensions: ['docsytpl'] }]
    }
    return options
  }

  async function selectTemplatePackage() {
    const selected = await open(templatePackageDialogOptions())
    if (!selected) return
    const path = Array.isArray(selected) ? selected[0] : selected
    if (!String(path || '').toLowerCase().endsWith('.docsytpl')) {
      ElMessage.warning('请选择 .docsytpl 格式的 Docsy 模板文件')
      return
    }
    await fill.openTemplatePackage(path)
  }

  async function loadTemplateLibrary() {
    templateLibraryLoading.value = true
    const result = await tauriCallSafe('list_template_library')
    templateLibraryLoading.value = false
    if (result.ok) {
      templateLibrary.value = result.data || []
    } else {
      ElMessage.error(userFacingError(result.error, '读取模板库失败'))
    }
  }

  async function loadTemplateHistoryRuns() {
    historyRunsLoading.value = true
    const result = await tauriCallSafe('list_template_generation_runs', { limit: 120 })
    historyRunsLoading.value = false
    if (result.ok) {
      historyRuns.value = result.data || []
    } else {
      ElMessage.error(userFacingError(result.error, '读取填写历史失败'))
    }
  }

  async function applyHistoryRun(run) {
    if (!run?.templatePath) return
    const ok = await fill.openTemplatePackage(run.templatePath)
    if (!ok) return
    fill.applyValuesToForm(run.fieldValues || {}, true)
    activeTab.value = 'render'
    ElMessage.success('已载入历史填写内容')
  }

  async function deleteHistoryRun(run) {
    if (!run?.id) return
    try {
      await ElMessageBox.confirm('确定删除这条填写记录？不会影响已生成的 Word 文件。', '删除记录', {
        confirmButtonText: '删除',
        cancelButtonText: '取消',
        type: 'warning',
      })
    } catch {
      return
    }
    const result = await tauriCallSafe('delete_template_generation_run', { runId: run.id })
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '删除记录失败'))
      return
    }
    await loadTemplateHistoryRuns()
    if (templatePath.value) await fill.loadHistoryContext(false)
    ElMessage.success('记录已删除')
  }

  async function deleteTemplate(item) {
    if (!item?.path) return
    try {
      await ElMessageBox.confirm(`删除"${item.name}"？模板会先放入回收站，可在设置里恢复。`, '删除模板', {
        confirmButtonText: '删除',
        cancelButtonText: '取消',
        type: 'warning',
      })
    } catch {
      return
    }
    const result = await tauriCallSafe('move_template_to_trash', { args: { path: item.path } })
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '删除模板失败'))
      return
    }
    if (templatePath.value === item.path) {
      templatePath.value = ''
      templateManifest.value = null
      fill.clearTypeOverrides()
      fill.clearStructureOverrides()
      fill.clearFillPreviewState()
      fill.resetFormValues([])
    }
    if (build.editingLibraryTemplatePath.value === item.path) {
      build.exitLibraryEditMode()
    }
    await loadTemplateLibrary()
    await loadTemplateHistoryRuns()
    ElMessage.success('模板已移入回收站')
  }

  async function openTemplateFromLibrary(item) {
    if (!item?.path) return
    build.editingLibraryTemplatePath.value = ''
    await fill.openTemplatePackage(item.path, item.manifest)
  }

  async function openHistoryTemplate(path) {
    const ok = await fill.openTemplatePackage(path)
    if (ok) activeTab.value = 'render'
  }

  async function importTemplateToLibrary() {
    const selected = await open(templatePackageDialogOptions())
    if (!selected) return
    const path = Array.isArray(selected) ? selected[0] : selected
    if (!String(path || '').toLowerCase().endsWith('.docsytpl')) {
      ElMessage.warning('请选择 .docsytpl 格式的 Docsy 模板文件')
      return
    }
    const sourceName = fileName(path)
    const existing = templateLibrary.value.find((item) => fileName(item.path) === sourceName)
    if (existing) {
      try {
        await ElMessageBox.confirm(`模板库中已存在同名模板"${sourceName}"，是否覆盖？`, '重名提示', {
          confirmButtonText: '覆盖',
          cancelButtonText: '取消',
          type: 'warning',
        })
      } catch {
        return
      }
    }
    const result = await tauriCallSafe('import_template_to_library', {
      sourcePath: path,
      overwrite: Boolean(existing),
    })
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '导入失败'))
      return
    }
    ElMessage.success(existing ? '模板已覆盖导入' : '模板已导入')
    await loadTemplateLibrary()
  }

  async function openExportDialog() {
    await loadTemplateLibrary()
    exportTemplateList.value = [...templateLibrary.value]
    exportSelectedPaths.value = []
    exportResult.value = ''
    exportResultDir = ''
    exportDialogVisible.value = true
  }

  async function executeExportTemplates() {
    if (!exportSelectedPaths.value.length) return
    const dir = await open({
      title: '选择模板导出文件夹（仅选择文件夹）',
      directory: true,
      multiple: false,
    })
    if (!dir) return
    const result = await tauriCallSafe('export_templates', {
      templatePaths: exportSelectedPaths.value,
      outputDir: dir,
    })
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '导出失败'))
      return
    }
    exportResultDir = result.data
    const count = exportSelectedPaths.value.length
    exportResult.value = count > 1 ? `已导出 ${count} 个模板到 Docsy模板 文件夹` : '已导出 1 个模板'
    ElMessage.success('模板导出成功；同名文件已自动另存')
  }

  async function openExportFolder() {
    if (exportResultDir) await openPathWithFeedback(exportResultDir, '无法打开导出文件夹')
  }

  async function openTemplatePath(path) {
    if (path) await openPathWithFeedback(path, '无法打开目标文件')
  }

  // ── Lifecycle & global listener scoping (F-08) ────────────────────────────────
  function attachSelectionListeners() {
    if (typeof document === 'undefined') return
    document.addEventListener('selectionchange', build.rememberSourcePreviewSelection)
    document.addEventListener('pointerup', build.rememberSourcePreviewSelection)
  }

  function detachSelectionListeners() {
    if (typeof document === 'undefined') return
    document.removeEventListener('selectionchange', build.rememberSourcePreviewSelection)
    document.removeEventListener('pointerup', build.rememberSourcePreviewSelection)
  }

  function refreshLibraryAndHistory() {
    void loadTemplateLibrary()
    if (activeTab.value === 'history') void loadTemplateHistoryRuns()
  }

  watch(activeTab, (tab) => {
    if (tab === 'history') {
      void loadTemplateHistoryRuns()
    } else if (tab === 'settings') {
      void settings.loadTemplateDatabase()
      void settings.loadTemplateTrash()
      void settings.loadHistorySettings()
    } else if (tab === 'render' && templateLibrary.value.length === 0) {
      void loadTemplateLibrary()
    }
  })

  async function initTemplateData() {
    await loadTemplateLibrary()
    if (activeTab.value === 'history') {
      await loadTemplateHistoryRuns()
    } else if (activeTab.value === 'settings') {
      await settings.loadTemplateDatabase()
      await settings.loadTemplateTrash()
      await settings.loadHistorySettings()
    }
  }

  if (getCurrentInstance()) {
    onMounted(async () => {
      attachSelectionListeners()
      window.addEventListener('docsy-template-library-changed', refreshLibraryAndHistory)
      if (import.meta.env.DEV) {
        const demo = await import('./templateDemoFixtures.js')
        if (demo.shouldUseFillUiDemo()) {
          demo.applyFillUiDemo({
            activeTab,
            templateLibrary,
            templatePath,
            templateManifest,
            loadFilenameTokens,
            resetFormValues: fill.resetFormValues,
            formValues: fill.formValues,
            fillSourceRuns: fill.fillSourceRuns,
            fillDocumentRuns: fill.fillDocumentRuns,
            buildLocalFillPreview: fill.buildLocalFillPreview,
          })
        } else if (demo.shouldUseBuildUiDemo()) {
          demo.applyBuildUiDemo({
            activeTab,
            sourceDocx: build.sourceDocx,
            templateName: build.templateName,
            marks: build.marks,
            documentRuns: build.documentRuns,
            documentText: build.documentText,
            fieldRows: build.fieldRows,
          })
        } else if (hasDesktopRuntime()) {
          void initTemplateData()
        }
      } else if (hasDesktopRuntime()) {
        void initTemplateData()
      }

      registerSnapshotProvider('template', () => ({
        templatePath: templatePath.value,
        templateName: build.templateName.value,
        fieldRowCount: build.fieldRows.value.length,
        markCount: build.marks.value.length,
        activeTab: activeTab.value,
        filenameTokens: filenameTokens.value.length,
      }))
    })

    onActivated(attachSelectionListeners)
    onDeactivated(detachSelectionListeners)

    onUnmounted(() => {
      detachSelectionListeners()
      window.removeEventListener('docsy-template-library-changed', refreshLibraryAndHistory)
    })
  }

  return {
    // Core state
    activeTab,
    templatePath,
    templateManifest,
    templateLibrary,
    templateLibraryLoading,
    templateLibrarySearch,
    sortedTemplateLibrary,
    pinnedTemplatePaths,
    togglePinTemplate,
    filenameTokens,

    // Build tab state & actions
    ...build,

    // Fill/Render tab state & actions
    ...fill,

    // History tab state & actions
    historyRunsLoading,
    historySearch,
    groupedHistoryRuns,
    filteredGroupedHistoryRuns,
    expandedHistoryGroups,
    loadTemplateHistoryRuns,
    applyHistoryRun,
    deleteHistoryRun,
    openHistoryTemplate,
    expandHistoryGroup,
    collapseHistoryGroup,

    // Library / Import / Export actions
    loadTemplateLibrary,
    selectTemplatePackage,
    openTemplateFromLibrary,
    deleteTemplate,
    exportDialogVisible,
    exportTemplateList,
    exportSelectedPaths,
    exportResult,
    importTemplateToLibrary,
    openExportDialog,
    executeExportTemplates,
    openExportFolder,

    // Settings state & actions
    ...settings,

    // Batch state & actions (including batchSaving!)
    ...batch,

    // Re-exports
    openPath: openTemplatePath,
    syncReferenceSourceFromKey,
  }
}
