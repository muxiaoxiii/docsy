import { hasDesktopRuntime } from '../../../core/desktopRuntime.js'
/**
 * Central composable for TemplateView — holds all state, computed properties,
 * and operations for the template module.
 *
 * Extracted from TemplateView.vue (2651 lines) to separate logic from template.
 */
import { computed, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { open, save } from '@tauri-apps/plugin-dialog'
import { writeTextFile } from '@tauri-apps/plugin-fs'
import { fileName, parentDir, stripExtension } from '../../../core/filePath.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import { tauriCallSafe, userFacingError } from '../../../core/tauriBridge.js'
import {
  normalizeSuggestionSearchText,
  PUBLIC_CAUSE_ACTIONS,
  PUBLIC_COURT_NAMES,
  PUBLIC_LITIGATION_STAGES,
} from '../rules/publicRules.js'
import { useTemplateSettings } from './useTemplateSettings.js'
import { useBatchFill } from './useBatchFill.js'
import {
  markToRow,
  normalizeFieldRows,
  autoMergeMarks,
  inferFieldFromText,
  validateFieldRowsBeforeSave,
  buildFields,
} from './useFieldNormalization.js'
import {
  ensureExtension,
  splitPartyLabelSegments,
  fieldFormKey,
  sliceChars,
  charLength,
  referenceSourceKey,
  formatDateValue,
  parseReferenceSourceKey,
  syncReferenceSourceFromKey,
  partyItemsToValues,
  displayPartyValue,
  inputValueForField,
  resolveReferenceValueFromSource,
  fieldIsMultiple,
  filenamePreviewText,
  optionalRulePrefix,
  optionalRuleSuffix,
} from './fieldRowUtils.js'
import { usePreviewSelection } from './usePreviewSelection.js'
import { registerSnapshotProvider } from '../../../shared/diagnostics.js'

const typeHelpItems = [
  { value: 'text', label: '文本', description: '普通可替换文字，如法院、案号、律所名称。' },
  { value: 'date', label: '日期', description: '日期字段，填写时用日期选择器，生成时输出中文日期格式。' },
  { value: 'select', label: '下拉选择', description: '从预设选项中选择或手动输入，如案由、诉讼阶段。' },
  { value: 'reference', label: '引用', description: '复用前面字段的值；来源由填写时选择或在设置里指定。' },
  { value: 'checkbox', label: '单个勾选', description: '一个独立方框，只控制是否勾选。' },
  { value: 'radio_group', label: '互斥勾选组', description: '多个方框只能选一个，如一般授权/特别授权。' },
  { value: 'checkbox_group', label: '多选勾选组', description: '多个方框可同时选中，如多个保全事项。' },
  {
    value: 'prefix',
    label: '前缀',
    description: '字段为空时随字段一起删除的前缀文字，如"原告""，第三人""（案号："。',
  },
  { value: 'suffix', label: '后缀', description: '字段为空时随字段一起删除的后置文字，如"律师""）"。' },
  { value: 'delete_text', label: '删除文本', description: '保存模板时从 Word 原文中删除这段文字。' },
  { value: 'ignore', label: '保留原文', description: '不作为字段或规则保存；保存模板时只清除黄色高亮，正文仍保留。' },
]

export function useTemplateState() {
  const activeTab = ref('build')

  // ── Settings: template trash + history database (composable) ────────────────
  const {
    itemSeparatorSetting,
    templateTrash,
    templateTrashLoading,
    clearingHistory,
    templateDatabase,
    templateDatabaseLoading,
    saveItemSeparatorSetting,
    loadTemplateTrash,
    restoreTemplate,
    permanentlyDeleteTemplate,
    clearAllHistory,
    loadTemplateDatabase,
    deleteTemplateDatabaseEntry,
  } = useTemplateSettings(loadHistoryContext, loadTemplateHistoryRuns)

  const sourceDocx = ref('')
  const templateName = ref('')
  const filenameTokens = ref([])
  const marks = ref([])
  const documentText = ref('')
  const documentRuns = ref([])
  const fieldRows = ref([])
  const previewSampleValues = reactive({})
  const selectedRows = ref([])
  const buildTabRef = ref(null)

  // ── Preview selection (composable) ──────────────────────────────────────────
  const {
    sourcePreviewRef,
    documentPreviewRef,
    sourcePreviewSelection,
    sourcePreviewSelectionPayload,
    previewFocusedRowId,
    buildTemplatePreview,
    rememberSourcePreviewSelection,
    collectSourcePreviewSelection,
    nextReferenceFieldName,
  } = usePreviewSelection(documentRuns, documentText, fieldRows, previewSampleValues)

  // Sync composable's DOM refs with child component's exposed refs
  watch(
    buildTabRef,
    (ref) => {
      if (ref) {
        sourcePreviewRef.value = ref.sourcePreviewRef
        documentPreviewRef.value = ref.documentPreviewRef
      }
    },
    { immediate: true },
  )

  const scanning = ref(false)
  const saving = ref(false)
  let lastPreviewAddKey = ''
  let lastPreviewAddAt = 0
  const groupName = ref('')
  const groupLabel = ref('')
  const groupType = ref('text')
  const splitDialog = reactive({
    visible: false,
    rowId: '',
    partsText: '',
  })
  const showDocumentText = ref(false)
  const showTemplatePreview = ref(false)
  const undoStack = ref([])

  const templatePath = ref('')
  const templateManifest = ref(null)
  const templateLibrary = ref([])
  const templateLibraryLoading = ref(false)
  const editingLibraryTemplatePath = ref('')
  const fillDocumentRuns = ref([])
  const fillPreviewVisible = ref(false)
  const fillPreviewLoading = ref(false)
  const fillPreviewError = ref('')
  const fillPreviewOverlays = ref([])
  const fillPreviewText = ref('')
  // Export dialog state
  const exportDialogVisible = ref(false)
  const exportTemplateList = ref([])
  const exportSelectedPaths = ref([])
  const exportResult = ref('')
  let exportResultDir = ''
  const historyRuns = ref([])
  const historyRunsLoading = ref(false)
  const renderableTemplateFields = computed(() => {
    const rawFields = (templateManifest.value?.fields || []).filter(isRenderableField)
    // 同名去重规则（浅拷贝避免改动 manifest 原对象）：
    // - 同名同类型：视为同一字段的多处出现，首个为主字段，其余标记
    //   _isDuplicate 并自动转为 reference 跟随主字段（与 buildFields 的
    //   合并语义一致）；
    // - 同名异类型：是各自独立的字段（id 含类型、表单值按 id 存取，互不
    //   串扰），全部保留，不做去重或类型改写。
    const byName = new Map()
    for (const field of rawFields) {
      if (!byName.has(field.name)) byName.set(field.name, [])
      byName.get(field.name).push(field)
    }
    const seenNames = new Set()
    const fields = []
    for (const field of rawFields) {
      const group = byName.get(field.name)
      const mixedTypes = group.some((item) => item.type !== group[0].type)
      const copy = { ...field }
      if (mixedTypes || !seenNames.has(field.name)) {
        copy._isDuplicate = false
        seenNames.add(field.name)
      } else {
        copy._isDuplicate = true
        copy._primaryFieldName = field.name
        // Auto-set reference type for duplicate follower fields (matches buildFields behavior)
        if (copy.type !== 'reference' && !['marker', 'prefix', 'suffix', 'delete_text', 'ignore'].includes(copy.type)) {
          copy.type = 'reference'
          if (!copy.reference) {
            copy.reference = { sourceMode: 'field', sourceField: field.name, sourceSemanticKey: '', sourceIndex: null }
          }
        }
      }
      fields.push(copy)
    }
    return fields
  })
  const fieldSearch = ref('')
  const onlyUnfilledRequired = ref(false)
  const historySearch = ref('')
  const filteredRenderableFields = computed(() => {
    const query = fieldSearch.value.trim().toLowerCase()
    const onlyReq = onlyUnfilledRequired.value
    if (!query && !onlyReq) return renderableTemplateFields.value
    return renderableTemplateFields.value.filter((field) => {
      if (onlyReq && (!field.required || !isEmptyValue(formValues[fieldFormKey(field)]))) return false
      if (!query) return true
      return (
        field.label?.toLowerCase().includes(query) ||
        field.name?.toLowerCase().includes(query) ||
        (field.semanticKey || '').toLowerCase().includes(query)
      )
    })
  })

  // Fill-page position entries: same-name multi-position (fillAllPositions)
  // fields are expanded into one card per document position. The first position
  // is editable (its value fills every slot on render); later positions follow
  // the primary value and only allow type changes. Editable cards come first,
  // follower/reference cards last; each group is ordered by document position.
  const markIdPosition = (markId) => {
    const m = /-p(\d+)-r(\d+)$/.exec(markId || '')
    return m ? [Number(m[1]), Number(m[2])] : [Number.MAX_SAFE_INTEGER, 0]
  }
  const fillPositionEntries = computed(() => {
    const entries = []
    const manifestIndex = new Map()
    renderableTemplateFields.value.forEach((f, i) => manifestIndex.set(f.id, i))
    for (const field of renderableTemplateFields.value) {
      const refs = (field.markRefs || []).slice().sort((a, b) => {
        const [ap, ar] = markIdPosition(a.markId)
        const [bp, br] = markIdPosition(b.markId)
        return ap - bp || ar - br
      })
      const isReference = field.type === 'reference'
      if (field.fillAllPositions && refs.length > 1 && !field._isDuplicate) {
        refs.forEach((ref, i) => {
          const [p, r] = markIdPosition(ref.markId)
          entries.push({
            ...field,
            posIndex: i,
            editable: i === 0,
            isReference: false,
            isDuplicate: false,
            _entryMarkId: ref.markId,
            _entryP: p,
            _entryR: r,
          })
        })
      } else {
        const [p, r] = markIdPosition(refs[0]?.markId)
        entries.push({
          ...field,
          posIndex: 0,
          editable: !isReference && !field._isDuplicate,
          isReference,
          isDuplicate: !!field._isDuplicate,
          _entryMarkId: refs[0]?.markId,
          _entryP: p,
          _entryR: r,
        })
      }
    }
    entries.sort((a, b) => {
      const ka = [a.editable && !a.isReference ? 0 : 1, a._entryP, a._entryR, manifestIndex.get(a.id) ?? 0]
      const kb = [b.editable && !b.isReference ? 0 : 1, b._entryP, b._entryR, manifestIndex.get(b.id) ?? 0]
      for (let i = 0; i < ka.length; i += 1) {
        if (ka[i] !== kb[i]) return ka[i] - kb[i]
      }
      return 0
    })
    return entries
  })
  const filteredFillPositionEntries = computed(() => {
    const query = fieldSearch.value.trim().toLowerCase()
    const onlyReq = onlyUnfilledRequired.value
    if (!query && !onlyReq) return fillPositionEntries.value
    return fillPositionEntries.value.filter((field) => {
      if (onlyReq && (!field.required || !isEmptyValue(formValues[fieldFormKey(field)]))) return false
      if (!query) return true
      return (
        field.label?.toLowerCase().includes(query) ||
        field.name?.toLowerCase().includes(query) ||
        (field.semanticKey || '').toLowerCase().includes(query)
      )
    })
  })
  const formValues = reactive({})
  const referenceSelections = reactive({})
  const structureOverrides = reactive({})
  // Per-field temporary type override editable from the fill page's "…" menu
  const typeOverrides = reactive({})

  function effectiveFieldType(field) {
    return typeOverrides[field.id] || field.type
  }

  function setFieldTypeOverride(field, type) {
    // Per-position override for follower cards (fillAllPositions slots).
    const slotKey = (field?.posIndex ?? 0) > 0 ? `${field.id}#${field.posIndex}` : field.id
    const isFollower = (field?.posIndex ?? 0) > 0 && field.fillAllPositions
    if (!type) {
      delete typeOverrides[slotKey]
      return
    }
    // Follower picking "reference" restores following behavior: clear all
    // per-slot state so the position reverts to the primary value.
    if (isFollower && type === 'reference') {
      delete typeOverrides[slotKey]
      delete formValues[slotKey]
      delete referenceSelections[slotKey]
      return
    }
    // Plain fields: picking the original type clears the override. Follower
    // positions are independent by default (following is the fillAllPositions
    // behaviour, not a type), so any type pick — including the stored one —
    // detaches this slot from the primary value for good.
    if (!isFollower && type === field.type) {
      delete typeOverrides[slotKey]
      return
    }
    typeOverrides[slotKey] = type
    persistFieldTypeToManifest(field, type)
  }

  function persistFieldTypeToManifest(field, type) {
    if (!templateManifest.value?.fields) return
    const manifestField = templateManifest.value.fields.find((f) => f.id === field.id)
    if (!manifestField) return
    const skip = ['reference', 'checkbox', 'radio_group', 'checkbox_group', 'prefix', 'suffix', 'delete_text', 'ignore']
    if (skip.includes(type)) return
    if (manifestField.type === type) return
    manifestField.type = type
  }
  const rendering = ref(false)
  const renderedOutputPath = ref('')
  const historyContext = ref({
    lastValues: {},
    fieldSuggestions: {},
    semanticSuggestions: {},
    associationSuggestions: {},
  })
  let historyRefreshTimer = null
  let cachedFieldSuggestions = null
  let cachedSemanticSuggestions = null
  let templateOpenRequestSeq = 0
  let historyContextRequestSeq = 0
  let inspectSourceRequestSeq = 0
  let editTemplateRequestSeq = 0
  let fillPreviewRequestSeq = 0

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
  const unfilledRequiredCount = computed(
    () =>
      renderableTemplateFields.value.filter((field) => field.required && isEmptyValue(formValues[fieldFormKey(field)]))
        .length,
  )
  const templatePreview = computed(() =>
    buildTemplatePreview(documentRuns.value, documentText.value, fieldRows.value, previewSampleValues),
  )

  // ── Lifecycle ──────────────────────────────────────────────────────────────

  function shouldUseFillUiDemo() {
    return import.meta.env.DEV && new window.URLSearchParams(window.location.search).get('ui-demo') === 'fill'
  }

  function shouldUseBuildUiDemo() {
    return import.meta.env.DEV && new window.URLSearchParams(window.location.search).get('ui-demo') === 'build'
  }

  function applyBuildUiDemo() {
    const demoMarks = [
      { id: 'build-p1-r1', text: '上海澄明科技有限公司', context: '原告：', checkboxLike: false },
      { id: 'build-p2-r1', text: '杭州远川网络有限公司', context: '被告：', checkboxLike: false },
      { id: 'build-p3-r1', text: '上海市浦东新区人民法院', context: '受理法院：', checkboxLike: false },
      { id: 'build-p4-r1', text: '（2026）沪0115民初12345号', context: '案号：', checkboxLike: false },
      { id: 'build-p5-r1', text: '2026年8月18日', context: '开庭日期：', checkboxLike: false },
      { id: 'build-p6-r1', text: '□', context: '是否申请财产保全：', checkboxLike: true, optionLabel: '申请财产保全' },
    ].map((mark, index) => ({ ...mark, displayId: mark.id, part: 'document', runIndex: index * 2 + 1 }))
    const fieldDefinitions = [
      { type: 'text', name: '原告', label: '原告', required: true },
      { type: 'text', name: '被告', label: '被告', required: true },
      { type: 'text', name: '受理法院', label: '受理法院', required: true },
      { type: 'text', name: '案号', label: '案号', required: false, optionalWhenEmpty: true, optionalPrefix: '案号：' },
      { type: 'date', name: '开庭日期', label: '开庭日期', required: false, dateFormat: 'cn' },
      { type: 'checkbox', name: '申请财产保全', label: '申请财产保全', required: false },
    ]

    activeTab.value = 'build'
    sourceDocx.value = '/演示文档/民事起诉状（标黄）.docx'
    templateName.value = '民事起诉状'
    marks.value = demoMarks
    documentRuns.value = [
      { id: 'build-title', paragraphIndex: 0, runIndex: 0, text: '民事起诉状', bold: true },
      { id: 'build-label-1', paragraphIndex: 1, runIndex: 1, text: '原告：' },
      { id: 'build-p1-r1', paragraphIndex: 1, runIndex: 2, text: demoMarks[0].text },
      { id: 'build-label-2', paragraphIndex: 2, runIndex: 3, text: '被告：' },
      { id: 'build-p2-r1', paragraphIndex: 2, runIndex: 4, text: demoMarks[1].text },
      { id: 'build-label-3', paragraphIndex: 3, runIndex: 5, text: '受理法院：' },
      { id: 'build-p3-r1', paragraphIndex: 3, runIndex: 6, text: demoMarks[2].text },
      { id: 'build-label-4', paragraphIndex: 4, runIndex: 7, text: '案号：' },
      { id: 'build-p4-r1', paragraphIndex: 4, runIndex: 8, text: demoMarks[3].text },
      { id: 'build-label-5', paragraphIndex: 5, runIndex: 9, text: '开庭日期：' },
      { id: 'build-p5-r1', paragraphIndex: 5, runIndex: 10, text: demoMarks[4].text },
      { id: 'build-label-6', paragraphIndex: 6, runIndex: 11, text: '是否申请财产保全：' },
      { id: 'build-p6-r1', paragraphIndex: 6, runIndex: 12, text: demoMarks[5].text },
    ]
    documentText.value = documentRuns.value.map((run) => run.text).join('')
    fieldRows.value = demoMarks.map((mark, index) => ({
      ...markToRow(mark, index),
      ...fieldDefinitions[index],
      markRefs: [{ markId: mark.id, start: 0, end: charLength(mark.text) }],
      markSegments: [{ markId: mark.id, text: mark.text }],
      semanticKey: fieldDefinitions[index].name,
    }))
    filenameTokens.value = [
      { id: 'build-filename-1', type: 'preset', value: '模板名' },
      { id: 'build-filename-2', type: 'literal', value: '-' },
      { id: 'build-filename-3', type: 'field', value: '案号' },
    ]
    Object.assign(previewSampleValues, {
      原告: '上海澄明科技有限公司',
      被告: '杭州远川网络有限公司',
      受理法院: '上海市浦东新区人民法院',
      案号: '（2026）沪0115民初12345号',
      开庭日期: '2026年8月18日',
    })
    showTemplatePreview.value = true
  }

  function applyFillUiDemo() {
    const demoFields = [
      {
        id: 'demo-plaintiff',
        name: '原告',
        label: '原告',
        type: 'party_list',
        required: true,
        markRefs: [{ markId: 'demo-p1-r1' }],
      },
      {
        id: 'demo-defendant',
        name: '被告',
        label: '被告',
        type: 'party_list',
        required: true,
        markRefs: [{ markId: 'demo-p2-r1' }],
      },
      {
        id: 'demo-court',
        name: '受理法院',
        label: '受理法院',
        type: 'text',
        required: true,
        fillAllPositions: true,
        markRefs: [{ markId: 'demo-p3-r1' }, { markId: 'demo-p8-r1' }],
      },
      {
        id: 'demo-case-no',
        name: '案号',
        label: '案号',
        type: 'text',
        required: false,
        markRefs: [{ markId: 'demo-p4-r1' }],
      },
      {
        id: 'demo-stage',
        name: '审理程序',
        label: '审理程序',
        type: 'select',
        required: true,
        options: [
          { id: 'first', label: '一审', checkedText: '一审' },
          { id: 'second', label: '二审', checkedText: '二审' },
          { id: 'retrial', label: '再审', checkedText: '再审' },
        ],
        markRefs: [{ markId: 'demo-p5-r1' }],
      },
      {
        id: 'demo-hearing-date',
        name: '开庭日期',
        label: '开庭日期',
        type: 'date',
        required: false,
        markRefs: [{ markId: 'demo-p6-r1' }],
      },
      {
        id: 'demo-preservation',
        name: '申请财产保全',
        label: '申请财产保全',
        type: 'checkbox',
        required: false,
        options: [{ id: 'enabled', label: '随案提交财产保全申请' }],
        markRefs: [{ markId: 'demo-p7-r1' }],
      },
    ]
    const manifest = {
      template: { id: 'ui-demo-civil-complaint', name: '民事起诉状（填写态演示）' },
      name: '民事起诉状（填写态演示）',
      fields: demoFields,
      filenameTemplate: {
        tokens: [
          { id: 'demo-filename-1', type: 'preset', value: '模板名' },
          { id: 'demo-filename-2', type: 'literal', value: '-' },
          { id: 'demo-filename-3', type: 'field', value: '案号' },
        ],
      },
    }

    activeTab.value = 'render'
    templatePath.value = 'demo://civil-complaint'
    templateManifest.value = manifest
    templateLibrary.value = [
      {
        path: templatePath.value,
        name: manifest.template.name,
        fieldCount: demoFields.length,
        updated: new Date().toISOString(),
      },
    ]
    filenameTokens.value = manifest.filenameTemplate.tokens
    resetFormValues(demoFields)
    Object.assign(formValues, {
      'demo-plaintiff': [{ text: '上海澄明科技有限公司', suffix: '' }],
      'demo-defendant': [{ text: '杭州远川网络有限公司', suffix: '' }],
      'demo-court': '上海市浦东新区人民法院',
      'demo-case-no': '',
      'demo-stage': '一审',
      'demo-hearing-date': '2026-08-18',
      'demo-preservation': false,
    })
    fillDocumentRuns.value = [
      { id: 'demo-title', paragraphIndex: 0, text: '民事起诉状', bold: true },
      { id: 'demo-label-1', paragraphIndex: 1, text: '原告：' },
      { id: 'demo-p1-r1', paragraphIndex: 1, text: '原告名称' },
      { id: 'demo-label-2', paragraphIndex: 2, text: '被告：' },
      { id: 'demo-p2-r1', paragraphIndex: 2, text: '被告名称' },
      { id: 'demo-label-3', paragraphIndex: 3, text: '受理法院：' },
      { id: 'demo-p3-r1', paragraphIndex: 3, text: '法院名称' },
      { id: 'demo-label-4', paragraphIndex: 4, text: '案号：' },
      { id: 'demo-p4-r1', paragraphIndex: 4, text: '案号' },
      { id: 'demo-label-5', paragraphIndex: 5, text: '审理程序：' },
      { id: 'demo-p5-r1', paragraphIndex: 5, text: '程序' },
      { id: 'demo-label-6', paragraphIndex: 6, text: '开庭日期：' },
      { id: 'demo-p6-r1', paragraphIndex: 6, text: '日期' },
      { id: 'demo-label-7', paragraphIndex: 7, text: '其他申请：' },
      { id: 'demo-p7-r1', paragraphIndex: 7, text: '财产保全' },
      { id: 'demo-label-8', paragraphIndex: 8, text: '此致\n' },
      { id: 'demo-p8-r1', paragraphIndex: 8, text: '法院名称' },
    ]
    fillPreviewVisible.value = true
    buildFillPreview()
  }

  watch(activeTab, (tab) => {
    if (!hasDesktopRuntime()) return
    if (tab === 'history' && historyRuns.value.length === 0) {
      void loadTemplateHistoryRuns()
    } else if (tab === 'settings' && templateDatabase.value.length === 0) {
      void loadTemplateDatabase()
      void loadTemplateTrash()
    } else if (tab === 'render' && templateLibrary.value.length === 0) {
      void loadTemplateLibrary()
    }
  })

  async function initTemplateData() {
    await loadTemplateLibrary()
    if (activeTab.value === 'history') {
      await loadTemplateHistoryRuns()
    } else if (activeTab.value === 'settings') {
      await loadTemplateDatabase()
      await loadTemplateTrash()
    }
  }

  onMounted(() => {
    document.addEventListener('selectionchange', rememberSourcePreviewSelection)
    document.addEventListener('pointerup', rememberSourcePreviewSelection)
    window.addEventListener('docsy-template-library-changed', refreshLibraryAndHistory)
    if (shouldUseFillUiDemo()) {
      applyFillUiDemo()
    } else if (shouldUseBuildUiDemo()) {
      applyBuildUiDemo()
    } else if (hasDesktopRuntime()) {
      void initTemplateData()
    }

    registerSnapshotProvider('template', () => ({
      templatePath: templatePath.value,
      templateName: templateName.value,
      fieldRowCount: fieldRows.value.length,
      markCount: marks.value.length,
      activeTab: activeTab.value,
      filenameTokens: filenameTokens.value.length,
    }))
  })

  onUnmounted(() => {
    document.removeEventListener('selectionchange', rememberSourcePreviewSelection)
    document.removeEventListener('pointerup', rememberSourcePreviewSelection)
    window.removeEventListener('docsy-template-library-changed', refreshLibraryAndHistory)
  })

  function refreshLibraryAndHistory() {
    void loadTemplateLibrary()
    if (activeTab.value === 'history') {
      void loadTemplateHistoryRuns()
    }
  }

  function setPreviewSampleValue(name, value) {
    previewSampleValues[name] = value
  }

  function clearPreviewSampleValues() {
    for (const key of Object.keys(previewSampleValues)) delete previewSampleValues[key]
  }

  function isMarkerType(type) {
    return ['checkbox', 'radio_group', 'checkbox_group'].includes(type)
  }

  function rowUsage(row) {
    if (['prefix', 'suffix', 'ignore', 'delete_text'].includes(row?.type)) return row.type
    return 'field'
  }

  function typeLabel(type) {
    return typeHelpItems.find((item) => item.value === type)?.label || type
  }

  function structureTargetRow(structureRow) {
    const usage = rowUsage(structureRow)
    if (usage !== 'prefix' && usage !== 'suffix') return null
    const boundTarget = fieldRows.value.find(
      (row) => row.enabled && rowUsage(row) === 'field' && row.rowId === structureRow.structureTargetRowId,
    )
    if (boundTarget) return boundTarget
    const sameNameFields = fieldRows.value.filter(
      (row) => row.enabled && rowUsage(row) === 'field' && row.name.trim() === structureRow.name.trim(),
    )
    if (sameNameFields.length === 1) return sameNameFields[0]
    const positionalTarget = positionalStructureTargetRow(structureRow)
    if (positionalTarget) return positionalTarget
    return null
  }

  function positionalStructureTargetRow(structureRow) {
    const usage = rowUsage(structureRow)
    if (usage !== 'prefix' && usage !== 'suffix') return null
    const direction = usage === 'prefix' ? 1 : -1
    return findNeighborFieldRow(fieldRows.value, fieldRows.value.indexOf(structureRow), direction)
  }

  function bindStructureRowToTarget(row, target) {
    if (!row || !target) return
    row.structureTargetRowId = target.rowId || ''
    row.name = target.name || row.name || ''
  }

  function onFieldNameInput(row) {
    if (!row || rowUsage(row) !== 'field') return
    for (const item of fieldRows.value) {
      if (rowUsage(item) !== 'prefix' && rowUsage(item) !== 'suffix') continue
      const targetsThisRow = item.structureTargetRowId
        ? item.structureTargetRowId === row.rowId
        : positionalStructureTargetRow(item) === row || structureRowTargetsField(item, row)
      if (!targetsThisRow) continue
      bindStructureRowToTarget(item, row)
    }
  }

  function onStructureTargetNameChange(row) {
    if (!row || (rowUsage(row) !== 'prefix' && rowUsage(row) !== 'suffix')) return
    const target = uniqueFieldRowByName(row.name)
    if (target) bindStructureRowToTarget(row, target)
    else row.structureTargetRowId = ''
  }

  function uniqueFieldRowByName(name) {
    const normalized = String(name || '').trim()
    if (!normalized) return null
    const matches = fieldRows.value.filter(
      (item) => item.enabled && rowUsage(item) === 'field' && item.name.trim() === normalized,
    )
    return matches.length === 1 ? matches[0] : null
  }

  function sameFieldRows(row) {
    return fieldRows.value.filter(
      (item) =>
        item.enabled &&
        rowUsage(item) === 'field' &&
        item.name.trim() &&
        item.name.trim() === row.name.trim() &&
        item.type === row.type,
    )
  }

  function handleFieldTableWheel(event) {
    const wrap = buildTabRef.value?.fieldTableRef?.$el?.querySelector('.el-table__body-wrapper .el-scrollbar__wrap')
    if (!wrap) return
    const maxScrollLeft = wrap.scrollWidth - wrap.clientWidth
    if (maxScrollLeft <= 1) return
    const delta = Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY
    if (!delta) return
    const before = wrap.scrollLeft
    const next = Math.max(0, Math.min(maxScrollLeft, before + delta))
    if (next === before) return
    wrap.scrollLeft = next
    event.preventDefault()
  }

  function referenceSuggestion(row) {
    if (!row || rowUsage(row) !== 'field' || isMarkerType(row.type)) return null
    const text = normalizeComparableText(row.text)
    if (!text) return null
    const rowIndex = fieldRows.value.indexOf(row)
    if (rowIndex <= 0) return null
    const target = findReferenceTarget(row, text, rowIndex)
    if (!target) return null
    return {
      target: target.row,
      targetLabel: target.label,
      targetKind: target.kind,
      sourceIndex: target.sourceIndex,
      prefixRows: adjacentStructureRows(row, 'prefix'),
      suffixRows: adjacentStructureRows(row, 'suffix'),
    }
  }

  function findReferenceTarget(row, text, rowIndex) {
    const previousRows = fieldRows.value.slice(0, rowIndex).reverse()
    const partyTotalsBeforeRow = partySourceTotalsBefore(rowIndex)
    for (const item of previousRows) {
      if (!item.enabled || rowUsage(item) !== 'field' || isMarkerType(item.type)) continue
      if (normalizeComparableText(item.text) === text) {
        return {
          row: item,
          kind: 'field',
          label: item.name || item.label || item.text,
        }
      }
      if (fieldIsMultiple(item)) {
        const itemIndex = (item.partyItems || []).findIndex((party) => normalizeComparableText(party) === text)
        if (itemIndex >= 0) {
          const sourceIndex = partySourceIndexForRow(item, rowIndex, partyTotalsBeforeRow) + itemIndex
          return {
            row: item,
            kind: 'party_item',
            sourceIndex,
            label: `${item.name || item.label || '当事人列表'} · 第 ${sourceIndex + 1} 项`,
          }
        }
      }
    }
    return null
  }

  function partySourceTotalsBefore(rowIndex) {
    const totals = new Map()
    for (const item of fieldRows.value.slice(0, Math.max(0, rowIndex))) {
      if (!item.enabled || rowUsage(item) !== 'field' || !fieldIsMultiple(item)) continue
      const name = item.name?.trim()
      if (!name) continue
      totals.set(name, (totals.get(name) || 0) + Math.max(1, item.partyItems?.length || 0))
    }
    return totals
  }

  function partySourceIndexForRow(row, rowIndex, totalsBeforeRow = partySourceTotalsBefore(rowIndex)) {
    const name = row?.name?.trim()
    if (!name) return 0
    let cursor = totalsBeforeRow.get(name) || 0
    for (let index = Math.max(0, rowIndex) - 1; index >= 0; index -= 1) {
      const item = fieldRows.value[index]
      if (item === row) return cursor - Math.max(1, item.partyItems?.length || 0)
      if (!item.enabled || rowUsage(item) !== 'field' || !fieldIsMultiple(item) || item.name?.trim() !== name) continue
      cursor -= Math.max(1, item.partyItems?.length || 0)
    }
    return 0
  }

  function normalizeComparableText(text) {
    return String(text || '')
      .replace(/\s+/g, '')
      .trim()
  }

  function adjacentStructureRows(row, usage) {
    const index = fieldRows.value.indexOf(row)
    if (index < 0) return []
    const direction = usage === 'prefix' ? -1 : 1
    const rows = []
    for (let cursor = index + direction; cursor >= 0 && cursor < fieldRows.value.length; cursor += direction) {
      const candidate = fieldRows.value[cursor]
      if (rowUsage(candidate) !== usage) break
      rows.push(candidate)
    }
    return usage === 'prefix' ? rows.reverse() : rows
  }

  function applyReferenceSuggestion(row) {
    const suggestion = referenceSuggestion(row)
    if (!suggestion) return
    pushUndoSnapshot('改成引用')
    applyReferenceSuggestionToRow(row, suggestion)
    ElMessage.success(`已改为引用"${suggestion.target.name}"`)
  }

  function applyReferenceSuggestionToRow(row, suggestion) {
    const { target } = suggestion
    row.type = 'reference'
    row.name = referenceFieldNameForRow(row)
    row.label = row.name
    row.semanticKey = target.semanticKey || target.name
    row.groupName = target.groupName || ''
    row.required = false
    row.partyItems = []
    if (suggestion.targetKind === 'party_item') {
      row.referenceSourceMode = 'field'
      row.referenceSourceField = target.name
      row.referenceSourceSemanticKey = ''
      row.referenceSourceIndex = suggestion.sourceIndex ?? 0
    } else {
      row.referenceSourceMode = 'field'
      row.referenceSourceField = target.name
      row.referenceSourceSemanticKey = ''
      row.referenceSourceIndex = null
    }
    row.referenceSourceKey = referenceSourceKey(
      row.referenceSourceMode,
      row.referenceSourceField,
      row.referenceSourceIndex,
    )
    const structureTargetName = row.name
    if (row.referenceIncludePrefix) {
      for (const item of suggestion.prefixRows) {
        bindStructureRowToTarget(item, row)
        item.name = structureTargetName
        item.label = '前缀'
      }
    }
    if (row.referenceIncludeSuffix) {
      for (const item of suggestion.suffixRows) {
        bindStructureRowToTarget(item, row)
        item.name = structureTargetName
        item.label = '后缀'
      }
    }
    row.referenceHintSeen = true
  }

  function referenceFieldNameForRow(row) {
    return row?.name && !isGeneratedFieldName(row.name) ? row.name : nextReferenceFieldName()
  }

  function onReferenceSelectionChange(field, key) {
    const formKey = fieldFormKey(field)
    // Record the selection itself so the dropdown reflects it (回显), then
    // snapshot the resolved value for immediate display.
    if (key) {
      referenceSelections[formKey] = key
    } else {
      delete referenceSelections[formKey]
    }
    const source = parseReferenceFillKey(key)
    const values = normalizeValuesForReferenceSources()
    formValues[formKey] = resolveReferenceValueFromSource(source, values)
    scheduleHistoryRefresh()
  }

  // Persist a follower position's reference source into the template manifest.
  async function onSaveFieldReference(field, key) {
    const slotKey = `${field.id}#${field.posIndex ?? 0}`
    const slotBase = `${field.id}#${field.posIndex ?? 0}`
    if (key) {
      const source = parseReferenceFillKey(key)
      referenceSelections[slotKey] = key
      // Follower value follows the chosen source field.
      formValues[slotBase] = resolveReferenceValueFromSource(source, normalizeValuesForReferenceSources())
      const result = await tauriCallSafe('save_template_field_settings', {
        templatePath: templatePath.value,
        fieldId: field.id,
        reference: {
          sourceMode: 'field',
          sourceField: source.field || '',
          sourceSemanticKey: '',
          sourceIndex: source.index ?? null,
        },
        dateFormat: null,
      })
      if (!result.ok) {
        ElMessage.error(userFacingError(result.error, '保存引用来源失败'))
        return
      }
      if (templateManifest.value) {
        const target = templateManifest.value.fields.find((f) => f.id === field.id)
        if (target) {
          target.reference = {
            sourceMode: 'field',
            sourceField: source.field || '',
            sourceSemanticKey: '',
            sourceIndex: source.index ?? null,
          }
        }
      }
      ElMessage.success('引用来源已保存到模板')
    } else {
      delete referenceSelections[slotKey]
      // Back to following the primary position's value: drop any type override
      // that made this slot independent.
      delete typeOverrides[slotKey]
      delete formValues[slotBase]
      const result = await tauriCallSafe('save_template_field_settings', {
        templatePath: templatePath.value,
        fieldId: field.id,
        reference: null,
        dateFormat: null,
      })
      if (!result.ok) {
        ElMessage.error(userFacingError(result.error, '保存引用来源失败'))
        return
      }
      if (templateManifest.value) {
        const target = templateManifest.value.fields.find((f) => f.id === field.id)
        if (target) target.reference = null
      }
    }
    scheduleHistoryRefresh()
  }

  // Persist a date field's format into the template manifest.
  async function onSaveFieldDateFormat(field, fmt) {
    const result = await tauriCallSafe('save_template_field_settings', {
      templatePath: templatePath.value,
      fieldId: field.id,
      reference: null,
      dateFormat: fmt || 'iso',
    })
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '保存日期格式失败'))
      return
    }
    if (templateManifest.value) {
      const target = templateManifest.value.fields.find((f) => f.id === field.id)
      if (target) target.dateFormat = fmt || 'iso'
    }
    ElMessage.success('日期格式已保存到模板')
    scheduleHistoryRefresh()
  }

  function allReferenceSuggestions() {
    return fieldRows.value.filter((row) => referenceSuggestion(row))
  }

  function applyAllReferenceSuggestions() {
    const rows = allReferenceSuggestions()
    if (!rows.length) return
    pushUndoSnapshot('全部应用引用建议')
    for (const row of rows) {
      const suggestion = referenceSuggestion(row)
      if (!suggestion) continue
      applyReferenceSuggestionToRow(row, suggestion)
    }
    ElMessage.success(`已应用 ${rows.length} 条引用建议`)
  }

  function applyMarkerGroupMembers(row, members) {
    pushUndoSnapshot('调整勾选组成员')
    const selected = new Set(members)
    for (const item of fieldRows.value) {
      if (rowUsage(item) !== 'field' || !isMarkerType(item.type)) continue
      if (selected.has(item.rowId)) {
        item.name = row.name
        item.label = row.label || row.name
        item.type = row.type
      } else if (item !== row && item.name === row.name && item.type === row.type) {
        item.name = `${item.name}_${fieldRows.value.indexOf(item) + 1}`
      }
    }
  }

  function syncMarkerSymbols(row) {
    if (!isMarkerType(row.type) || !row.name) return
    pushUndoSnapshot('同步勾选符号')
    for (const item of sameFieldRows(row)) {
      if (!isMarkerType(item.type)) continue
      item.checkedText = row.checkedText
      item.uncheckedText = row.uncheckedText
    }
    ElMessage.success('已同步同组符号')
  }

  async function selectSourceDocx() {
    const selected = await open({
      multiple: false,
      filters: [{ name: 'Word 文档', extensions: ['docx', 'docm', 'doc'] }],
    })
    if (!selected) return
    // Legacy .doc is converted in the backend (office_oxide first, doc2x sidecar fallback).
    // If conversion drops yellow highlights, the subsequent scan reports that clearly.
    sourceDocx.value = selected
    templateName.value = cleanTemplateName(stripExtension(fileName(selected), /\.(docx|docm|doc)$/i))
    editingLibraryTemplatePath.value = ''
    await inspectSourceDocx()
  }

  async function inspectSourceDocx() {
    if (!sourceDocx.value) return
    // 请求序号守卫：连续触发时旧响应直接丢弃，避免覆盖新文档的状态。
    const requestSeq = ++inspectSourceRequestSeq
    scanning.value = true
    // New source document: drop undo history from the previous context so old
    // fieldRows can never be restored onto the new document.
    undoStack.value = []
    const result = await tauriCallSafe('inspect_docx_template', { path: sourceDocx.value })
    if (requestSeq !== inspectSourceRequestSeq) return
    scanning.value = false
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, 'Word 文档读取失败，请确认文件未损坏且不是加密文件'))
      return
    }
    marks.value = result.data.marks || []
    documentText.value = result.data.documentText || ''
    documentRuns.value = result.data.documentRuns || []
    sourcePreviewSelection.value = null
    sourcePreviewSelectionPayload.value = null
    clearPreviewSampleValues()
    fieldRows.value = normalizeFieldRows(
      autoMergeMarks(marks.value).map((mark, index) => markToRow(mark, index)),
      documentRuns.value,
    )
    if (!fieldRows.value.length) {
      ElMessage.warning('没有找到黄色高亮标记')
    }
  }

  function refsForRowTextRange(row, start, end) {
    const refs = row.markRefs?.length
      ? row.markRefs
      : [{ markId: row.markId, start: row.charStart || 0, end: row.charEnd }]
    const result = []
    let cursor = 0
    for (const ref of refs) {
      const refStart = ref.start ?? 0
      const refEnd = ref.end ?? refStart
      const length = Math.max(0, refEnd - refStart)
      const segmentStart = cursor
      const segmentEnd = cursor + length
      const overlapStart = Math.max(start, segmentStart)
      const overlapEnd = Math.min(end, segmentEnd)
      if (overlapEnd > overlapStart && ref.markId) {
        result.push({
          markId: ref.markId,
          start: refStart + overlapStart - segmentStart,
          end: refStart + overlapEnd - segmentStart,
        })
      }
      cursor = segmentEnd
    }
    if (!result.length && row.markId) result.push({ markId: row.markId, start, end })
    return result
  }

  function findNeighborFieldRow(rows, startIndex, direction) {
    for (let index = startIndex + direction; index >= 0 && index < rows.length; index += direction) {
      const row = rows[index]
      if (row.enabled && rowUsage(row) === 'field') return row
      if (rowUsage(row) === 'prefix' || rowUsage(row) === 'suffix') continue
      break
    }
    return null
  }

  function isGeneratedFieldName(name) {
    return /^field_\d+$/.test(String(name || '')) || /^字段\d+$/.test(String(name || ''))
  }

  function cleanTemplateName(name) {
    return String(name || '')
      .replace(/[-_ ]?(标黄|模板|可替换|待填|字段版)$/i, '')
      .trim()
  }

  function groupSelectedRows() {
    const orderedRows = fieldRows.value.filter((row) => selectedRows.value.includes(row))
    const name = groupName.value.trim() || orderedRows[0]?.name?.trim()
    if (!name || !orderedRows.length) return
    pushUndoSnapshot('合并所选')
    const label = groupLabel.value.trim() || orderedRows.map((row) => row.text).join('')

    if (!isMarkerType(groupType.value)) {
      const firstIndex = fieldRows.value.findIndex((row) => row === orderedRows[0])
      const mergedRow = {
        ...orderedRows[0],
        rowId: `merged:${orderedRows.map((row) => row.rowId).join('+')}`,
        markId: orderedRows[0].markId,
        markRefs: orderedRows.flatMap(
          (row) => row.markRefs || [{ markId: row.markId, start: row.charStart, end: row.charEnd }],
        ),
        text: orderedRows.map((row) => row.text).join(''),
        context: orderedRows[0].context,
        type: groupType.value === 'party_list' ? 'text' : groupType.value,
        multiple: groupType.value === 'party_list' || orderedRows.some((row) => fieldIsMultiple(row)),
        groupName: orderedRows.find((row) => row.groupName)?.groupName || '',
        itemSeparator: orderedRows.find((row) => row.itemSeparator)?.itemSeparator || '、',
        repeatPrefix: orderedRows.some((row) => row.repeatPrefix),
        repeatSuffix: orderedRows.some((row) => row.repeatSuffix),
        name,
        label: label || name,
        semanticKey: orderedRows.find((row) => row.semanticKey)?.semanticKey || '',
        required: orderedRows.some((row) => row.required),
        optionalWhenEmpty: orderedRows.some((row) => row.optionalWhenEmpty),
        optionalScope: orderedRows.find((row) => row.optionalScope)?.optionalScope || 'position',
        optionalPrefix: orderedRows.find((row) => row.optionalPrefix)?.optionalPrefix || '',
        optionalSuffix: orderedRows.find((row) => row.optionalSuffix)?.optionalSuffix || '',
      }
      fieldRows.value = fieldRows.value.filter((row) => !selectedRows.value.includes(row))
      fieldRows.value.splice(firstIndex, 0, mergedRow)
      selectedRows.value = []
      buildTabRef.value?.fieldTableRef?.clearSelection?.()
      ElMessage.success('已合并为一个字段')
      return
    }

    for (const row of orderedRows) {
      row.name = name
      row.label = label || name
      row.type = groupType.value
      if (isMarkerType(groupType.value)) {
        row.optionId = row.optionId || `option_${fieldRows.value.indexOf(row) + 1}`
        row.optionLabel = row.optionLabel || row.text
      }
    }
    clearSelectedRows()
    ElMessage.success('已合并所选字段')
  }

  function setSelectedRowsUsage(usage) {
    if (!selectedRows.value.length) return
    pushUndoSnapshot(usage === 'prefix' ? '设为前缀' : '设为后缀')
    for (const row of selectedRows.value) {
      row.type = usage
      onRowTypeChange(row)
    }
    clearSelectedRows()
  }

  function clearSelectedRows() {
    selectedRows.value = []
    buildTabRef.value?.fieldTableRef?.clearSelection?.()
  }

  function rowsSnapshot() {
    return JSON.parse(JSON.stringify(fieldRows.value))
  }

  function restoreRows(snapshot) {
    fieldRows.value = JSON.parse(JSON.stringify(snapshot))
    selectedRows.value = []
    buildTabRef.value?.fieldTableRef?.clearSelection?.()
  }

  function pushUndoSnapshot(label) {
    const snapshot = rowsSnapshot()
    undoStack.value = [...undoStack.value.slice(-9), { label, snapshot }]
  }

  function undoLastAction() {
    const item = undoStack.value.pop()
    if (!item) {
      ElMessage.info('没有可撤销的操作')
      return
    }
    restoreRows(item.snapshot)
    ElMessage.success(`已撤销：${item.label}`)
  }

  function focusPreviewRow(row) {
    previewFocusedRowId.value = row.rowId
    row.referenceHintSeen = true
    buildTabRef.value?.fieldTableRef?.setCurrentRow?.(row)
  }

  function triggerPreviewSelectionAdd(type) {
    try {
      const payload = sourcePreviewSelectionPayload.value
      const key = `${type}:${payload?.text || ''}:${payload?.refs?.map((ref) => `${ref.markId}:${ref.start}:${ref.end}`).join('|') || ''}`
      const now = Date.now()
      if (key && key === lastPreviewAddKey && now - lastPreviewAddAt < 350) return
      lastPreviewAddKey = key
      lastPreviewAddAt = now
      addPreviewSelection(type)
    } catch (err) {
      ElMessage.error(`操作失败：${err?.message || err}`)
    }
  }

  function addPreviewSelection(type) {
    try {
      const selection = collectSourcePreviewSelection()
      if (!selection.refs.length) {
        ElMessage.warning(
          sourcePreviewSelectionPayload.value?.text ? '选区没有对应到 Word 文本，请换到模板全文中选择' : '请先选中文字',
        )
        return
      }
      pushUndoSnapshot('从预览新增标记')
      const addedRows = rowsFromPreviewSelection(selection, type)
      fieldRows.value = normalizeFieldRows([...fieldRows.value, ...addedRows], documentRuns.value)
      sourcePreviewSelection.value = null
      sourcePreviewSelectionPayload.value = null
      window.getSelection()?.removeAllRanges()
      if (addedRows.some((row) => (rowUsage(row) === 'prefix' || rowUsage(row) === 'suffix') && !row.name)) {
        ElMessage.warning('已加入字段列表，请在设置里确认归属字段名')
      } else {
        ElMessage.success(type === 'delete_text' ? '已标记为删除文本' : '已加入字段列表')
      }
    } catch (err) {
      ElMessage.error(`添加失败：${err?.message || err}`)
      sourcePreviewSelection.value = null
      sourcePreviewSelectionPayload.value = null
    }
  }

  function rowsFromPreviewSelection(selection, type) {
    const inferred = inferFieldFromText(selection.text, selection.context, false, fieldRows.value.length)
    return [
      createPreviewRow(selection, {
        type,
        text: selection.text,
        refs: selection.refs,
        inferred,
        rowKey: 'single',
      }),
    ]
  }

  function createPreviewRow(selection, options) {
    const usageType = options.type
    const inferred = inferFieldFromText(selection.text, selection.context, false, fieldRows.value.length)
    const inferredField = options.inferred || inferred
    const isStructure = ['prefix', 'suffix', 'delete_text', 'ignore'].includes(usageType)
    const inferredMultiple = inferredField.type === 'party_list'
    const effectiveType = isStructure
      ? usageType
      : usageType || (inferredMultiple ? 'text' : inferredField.type) || 'text'
    const manualMeta = manualFieldMeta(selection.text, effectiveType, inferredField)
    const refs = options.refs || selection.refs
    const text = options.text ?? selection.text
    const row = {
      rowId: `preview:${Date.now()}:${fieldRows.value.length}:${options.rowKey || usageType}`,
      displayId: refs.map((ref) => ref.markId).join('+'),
      markId: refs[0]?.markId,
      markRefs: refs,
      charStart: refs[0]?.start,
      charEnd: refs[0]?.end,
      text,
      context: selection.context,
      enabled: true,
      type: effectiveType,
      name: isStructure ? options.structureName || '' : manualMeta.name,
      label: isStructure ? options.structureLabel || typeLabel(usageType) : manualMeta.label,
      semanticKey: isStructure ? '' : manualMeta.semanticKey,
      groupName: isStructure ? '' : inferredMultiple ? inferredField.semanticKey || inferredField.name : '',
      multiple: inferredMultiple,
      itemSeparator: '、',
      repeatPrefix: false,
      repeatSuffix: false,
      userSelectedType: isStructure ? '' : effectiveType,
      markSegments: markSegmentsFromRefs(refs, text),
      required: false,
      optionalWhenEmpty: false,
      optionalScope: 'position',
      optionalPrefix: '',
      optionalSuffix: '',
      optionId: '',
      optionLabel: '',
      checkedText: defaultCheckedText(text),
      uncheckedText: defaultUncheckedText(text),
      partyItems: inferredMultiple ? splitPartyLabelText(text) : [],
      referenceHintSeen: true,
      referenceIncludePrefix: true,
      referenceIncludeSuffix: true,
      referenceSourceMode: 'auto',
      referenceSourceField: '',
      referenceSourceSemanticKey: '',
      referenceSourceIndex: null,
      referenceSourceKey: referenceSourceKey('auto', '', null),
    }
    return row
  }

  function manualFieldMeta(text, effectiveType, inferredField) {
    if (
      inferredField?.type === effectiveType &&
      !['prefix', 'suffix', 'ignore', 'delete_text'].includes(effectiveType)
    ) {
      return {
        name: inferredField.name,
        label: inferredField.label,
        semanticKey: inferredField.semanticKey || inferredField.name,
      }
    }
    const fallbackName = String(text || '').trim() || `字段${fieldRows.value.length + 1}`
    if (effectiveType === 'date') {
      return { name: '日期', label: '日期', semanticKey: '日期' }
    }
    if (effectiveType === 'reference') {
      const name = nextReferenceFieldName()
      return { name, label: name, semanticKey: '' }
    }
    return { name: fallbackName, label: fallbackName, semanticKey: fallbackName }
  }

  function markSegmentsFromRefs(refs, text) {
    const segments = []
    let cursor = 0
    for (const ref of refs) {
      const length = Math.max(0, (ref.end ?? ref.start ?? 0) - (ref.start ?? 0))
      segments.push({
        markId: ref.markId,
        text: sliceChars(text, cursor, cursor + length),
      })
      cursor += length
    }
    return segments
  }

  function onRowTypeChange(row, nextType) {
    if (nextType !== undefined && row.type !== nextType) {
      pushUndoSnapshot('修改字段类型')
      row.type = nextType
    }
    const usage = rowUsage(row)
    if (usage === 'prefix' || usage === 'suffix') {
      row.required = false
      row.optionalWhenEmpty = false
      row.label = usage === 'prefix' ? '前缀' : '后缀'
      if (!row.structureTargetRowId) {
        const index = fieldRows.value.indexOf(row)
        const target =
          uniqueFieldRowByName(row.name) || findNeighborFieldRow(fieldRows.value, index, usage === 'prefix' ? 1 : -1)
        if (target) bindStructureRowToTarget(row, target)
      }
    } else if (usage === 'ignore') {
      row.required = false
      row.optionalWhenEmpty = false
      row.name = ''
      row.label = '保留原文'
    } else if (usage === 'delete_text') {
      row.required = false
      row.optionalWhenEmpty = false
      row.name = ''
      row.label = '删除文本'
    } else if (row.type === 'reference') {
      row.required = false
      row.optionalWhenEmpty = false
      row.name = row.name && !isGeneratedFieldName(row.name) ? row.name : referenceFieldNameForRow(row)
      row.label = row.name
      if (!row.referenceSourceKey) row.referenceSourceKey = referenceSourceKey('auto', '', null)
      syncReferenceSourceFromKey(row)
    } else if (row.type === 'select') {
      if (!row.selectOptions) row.selectOptions = []
    }
    row.partyItems = fieldIsMultiple(row) ? splitPartyLabelText(row.text) : []
  }

  function splitPartyLabelText(text) {
    return splitPartyLabelSegments(text).map((item) => item.text)
  }

  function openSplitDialog(row) {
    splitDialog.visible = true
    splitDialog.rowId = row.rowId
    splitDialog.partsText = row.text
  }

  async function runDiagnostic() {
    const validationError = validateFieldRowsBeforeSave(fieldRows.value, marks.value)
    const manifestFields = buildFields(fieldRows.value)
    const diagnostic = {
      fieldRows: fieldRows.value.map((row) => ({
        rowId: row.rowId,
        markId: row.markId,
        markRefs: row.markRefs,
        text: row.text,
        type: row.type,
        name: row.name,
        label: row.label,
        enabled: row.enabled,
        semanticKey: row.semanticKey,
        required: row.required,
        optionalWhenEmpty: row.optionalWhenEmpty,
        optionalScope: row.optionalScope,
        optionalPrefix: row.optionalPrefix,
        optionalSuffix: row.optionalSuffix,
        referenceSourceMode: row.referenceSourceMode,
        referenceSourceField: row.referenceSourceField,
        referenceSourceSemanticKey: row.referenceSourceSemanticKey,
        referenceSourceIndex: row.referenceSourceIndex,
        referenceSourceKey: row.referenceSourceKey,
        partyItems: row.partyItems,
        selectOptions: row.selectOptions,
        checkedText: row.checkedText,
        uncheckedText: row.uncheckedText,
        optionId: row.optionId,
        optionLabel: row.optionLabel,
      })),
      marks: marks.value,
      manifestFields,
      validationError: validationError || null,
    }
    try {
      const logResult = await tauriCallSafe('get_log_file_path')
      if (!logResult.ok) throw new Error(logResult.error || '获取日志路径失败')
      const logDir = logResult.data.replace(/[/\\][^/\\]+$/, '')
      const outPath = `${logDir}/template-diagnostic.json`
      const json = JSON.stringify(diagnostic, null, 2)
      await writeTextFile(outPath, json)
      ElMessage.success(`诊断已写入 ${outPath}`)
    } catch (err) {
      ElMessage.error(`诊断写入失败：${err}`)
    }
  }

  function applySplitDialog() {
    const rowIndex = fieldRows.value.findIndex((row) => row.rowId === splitDialog.rowId)
    if (rowIndex < 0) return
    const row = fieldRows.value[rowIndex]
    const parts = splitDialog.partsText
      .split(/[\n|]/)
      .map((item) => item.trim())
      .filter(Boolean)
    if (parts.length < 2) {
      ElMessage.warning('至少拆成两个片段')
      return
    }

    pushUndoSnapshot('拆分字段')
    let cursor = 0
    const splitRows = []
    for (const [index, part] of parts.entries()) {
      const range = findPartCharRange(row.text, part, cursor)
      if (!range) {
        ElMessage.error(`找不到片段：${part}`)
        return
      }
      const { start, end } = range
      cursor = end
      const refs = refsForRowTextRange(row, start, end)
      splitRows.push({
        ...row,
        rowId: `${row.markId}:${start}:${end}:${index}`,
        text: part,
        label: part,
        name: `${row.name}_${index + 1}`,
        markRefs: refs,
        charStart: start,
        charEnd: end,
        markSegments: markSegmentsFromRefs(refs, part),
        optionId: `${row.optionId}_${index + 1}`,
      })
    }
    fieldRows.value.splice(rowIndex, 1, ...splitRows)
    splitDialog.visible = false
    ElMessage.success('已拆分字段')
  }

  function findPartCharRange(text, part, cursor = 0) {
    const source = [...String(text || '')]
    const target = [...String(part || '')]
    if (!target.length) return null
    for (let start = Math.max(0, cursor); start <= source.length - target.length; start += 1) {
      let matched = true
      for (let offset = 0; offset < target.length; offset += 1) {
        if (source[start + offset] !== target[offset]) {
          matched = false
          break
        }
      }
      if (matched) return { start, end: start + target.length }
    }
    return null
  }

  function defaultCheckedText(text) {
    const trimmed = String(text || '').trim()
    if (trimmed.includes('(') || trimmed.includes('（')) return '(√)'
    return '☑'
  }

  function defaultUncheckedText(text) {
    const trimmed = String(text || '').trim()
    if (trimmed.includes('(') || trimmed.includes('（')) return '( )'
    if (trimmed === '□') return '□'
    return '☐'
  }

  async function saveTemplate(overwrite = false) {
    const validationError = validateFieldRowsBeforeSave(fieldRows.value, marks.value)
    if (validationError) {
      ElMessage.warning(validationError)
      // Auto-dump diagnostic info to console for debugging
      runDiagnostic()
      return
    }
    const fields = buildFields(fieldRows.value)
    if (!fields.length) {
      ElMessage.warning('请至少确认一个字段')
      return
    }
    const isEditingExisting = overwrite && Boolean(editingLibraryTemplatePath.value)
    let confirmedName = templateName.value || '未命名模板'
    if (!isEditingExisting) {
      try {
        const result = await ElMessageBox.prompt('保存到 Docsy 模板库，之后可在填写页直接选择。', '确认模板名称', {
          confirmButtonText: '保存',
          cancelButtonText: '取消',
          inputValue: confirmedName,
          inputPattern: /\S+/,
          inputErrorMessage: '请输入模板名称',
        })
        confirmedName = result.value.trim()
      } catch {
        return
      }
    }

    // 保存前检查模板库是否已有同名模板（排除正在编辑的自身），避免静默创建同名副本
    const nameConflict = templateLibrary.value.find(
      (item) => item.name === confirmedName && item.path !== editingLibraryTemplatePath.value,
    )
    if (nameConflict) {
      try {
        await ElMessageBox.confirm(
          `模板库中已存在同名模板"${confirmedName}"，继续保存将创建一个同名的重复模板。是否继续？`,
          '重名提示',
          { confirmButtonText: '继续保存', cancelButtonText: '取消', type: 'warning' },
        )
      } catch {
        return // User cancelled
      }
    }

    saving.value = true
    const result = await tauriCallSafe('save_docx_template_to_library', {
      args: {
        // Editing a library template has no source Word file: pass the docsytpl
        // package itself so the backend rebuilds from its embedded document.
        sourceDocx:
          isEditingExisting || !sourceDocx.value
            ? editingLibraryTemplatePath.value || templatePath.value
            : sourceDocx.value,
        outputPath: isEditingExisting ? editingLibraryTemplatePath.value : '',
        templateName: confirmedName,
        fields,
        filenameTemplate: filenameTokens.value.length ? { tokens: filenameTokens.value, separator: '-' } : null,
      },
    })
    saving.value = false
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '保存模板失败，请检查文件是否被其他程序占用'))
      return
    }
    const actualOutputPath = result.data?.outputPath || ''
    templateName.value = confirmedName
    editingLibraryTemplatePath.value = ''
    ElMessage.success(isEditingExisting ? '模板已更新' : '模板已保存到 Docsy 模板库')
    templatePath.value = actualOutputPath
    if (!isEditingExisting) {
      await maybeSeedTemplateHistory(actualOutputPath)
    }
    await loadTemplateLibrary()
    if (actualOutputPath) {
      await openTemplatePackage(actualOutputPath, result.data?.manifest || null)
      activeTab.value = 'render'
    }
  }

  async function maybeSeedTemplateHistory(path) {
    if (!path) return
    const values = templateSeedValues()
    if (!Object.keys(values).length) return
    try {
      await ElMessageBox.confirm(
        '是否把当前模板中的标黄示例值存入这个模板的内部数据库？选择"否"则该模板的数据从空开始。',
        '保存模板数据',
        {
          confirmButtonText: '存入',
          cancelButtonText: '不存',
          type: 'info',
        },
      )
    } catch {
      return
    }
    const result = await tauriCallSafe('seed_template_history', {
      templatePath: path,
      values,
    })
    if (!result.ok) {
      ElMessage.warning(result.error || '模板数据保存失败')
    }
  }

  function templateSeedValues() {
    const values = {}
    const partyValues = new Map()
    for (const row of fieldRows.value) {
      if (!row.enabled || rowUsage(row) !== 'field' || isMarkerType(row.type) || isGeneratedFieldName(row.name))
        continue
      const name = row.name.trim()
      const text = String(row.text || '').trim()
      if (!name || !text) continue
      if (fieldIsMultiple(row)) {
        if (!partyValues.has(name)) partyValues.set(name, [])
        const items = row.partyItems?.length ? row.partyItems : splitPartyLabelText(text)
        for (const item of items.length ? items : [text]) {
          const value = String(item || '').trim()
          if (value && !partyValues.get(name).includes(value)) partyValues.get(name).push(value)
        }
      } else if (!(name in values)) {
        values[name] = text
      }
    }
    for (const [name, items] of partyValues.entries()) {
      if (items.length) values[name] = items
    }
    return values
  }

  function structureRowTargetsField(structureRow, fieldRow) {
    return structureTargetRow(structureRow) === fieldRow
  }

  async function selectTemplatePackage() {
    const selected = await open({
      multiple: false,
      filters: [{ name: 'Docsy 模板', extensions: ['docsytpl'] }],
    })
    if (!selected) return
    await openTemplatePackage(selected)
  }

  async function loadTemplateLibrary() {
    templateLibraryLoading.value = true
    const result = await tauriCallSafe('list_template_library')
    templateLibraryLoading.value = false
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '读取模板库失败'))
      return
    }
    templateLibrary.value = result.data || []
  }

  async function loadTemplateHistoryRuns() {
    historyRunsLoading.value = true
    const result = await tauriCallSafe('list_template_generation_runs', { limit: 300 })
    historyRunsLoading.value = false
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '读取填写历史失败'))
      return
    }
    historyRuns.value = result.data || []
  }

  function groupHistoryRuns(runs) {
    const groups = new Map()
    for (const run of runs || []) {
      const key = run.templateId || run.templatePath || run.templateName || 'unknown'
      if (!groups.has(key)) {
        groups.set(key, {
          templateId: key,
          templateName: run.templateName || '未命名模板',
          templatePath: run.templatePath || '',
          runs: [],
        })
      }
      groups.get(key).runs.push(run)
    }
    return Array.from(groups.values())
  }

  async function applyHistoryRun(run) {
    if (!run?.templatePath) return
    const opened = await openTemplatePackage(run.templatePath)
    if (!opened) return
    applyValuesToForm(run.fieldValues || {}, true)
    activeTab.value = 'render'
    ElMessage.success('已填入该次历史表单')
  }

  async function deleteHistoryRun(run) {
    if (run?.id == null) return
    const result = await tauriCallSafe('delete_template_generation_run', { runId: run.id })
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '删除历史记录失败'))
      return
    }
    historyRuns.value = historyRuns.value.filter((item) => item.id !== run.id)
    ElMessage.success('已删除该条历史记录')
    if (templatePath.value) {
      cachedFieldSuggestions = null
      cachedSemanticSuggestions = null
      void loadHistoryContext(false)
    }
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
      resetFormValues([])
    }
    await loadTemplateLibrary()
    await loadTemplateHistoryRuns()
    ElMessage.success('模板已移入回收站')
  }

  async function openTemplateFromLibrary(item) {
    if (!item?.path) return
    editingLibraryTemplatePath.value = ''
    await openTemplatePackage(item.path, item.manifest)
  }

  function manifestToFieldRows(manifest) {
    const rows = []
    const fields = manifest.fields || []

    for (const field of fields) {
      if (field.type === 'checkbox' || field.type === 'radio_group' || field.type === 'checkbox_group') {
        // Marker fields: one row per option
        for (const opt of field.options || []) {
          rows.push({
            rowId: `edit:${field.id}:${opt.id}`,
            displayId: opt.markerMarkId || '',
            markId: opt.markerMarkId || '',
            markRefs: opt.markerMarkId ? [{ markId: opt.markerMarkId, start: null, end: null }] : [],
            markSegments: [],
            charStart: null,
            charEnd: null,
            text: opt.label || '',
            context: '',
            enabled: true,
            type: field.type,
            name: field.name,
            label: field.label,
            semanticKey: field.semanticKey,
            required: field.required,
            optionalWhenEmpty: false,
            optionalScope: 'position',
            optionalPrefix: '',
            optionalSuffix: '',
            optionId: opt.id,
            optionLabel: opt.label || '',
            checkedText: opt.checkedText || '☑',
            uncheckedText: opt.uncheckedText || '☐',
            partyItems: [],
            referenceHintSeen: true,
            referenceIncludePrefix: true,
            referenceIncludeSuffix: true,
            referenceSourceMode: 'auto',
            referenceSourceField: '',
            referenceSourceSemanticKey: '',
            referenceSourceIndex: null,
            referenceSourceKey: referenceSourceKey('auto', '', null),
            options: [],
            selectOptions: [],
          })
        }
      } else if (field.type === 'select') {
        appendEditableFieldPositions(rows, field, field.options || [])
      } else if (field.name?.startsWith('delete_')) {
        // Delete text field: one row per markRef
        const refs = field.markRefs || []
        if (refs.length === 0) {
          rows.push(createDeleteFieldRow(field, null, 0))
        } else {
          for (let i = 0; i < refs.length; i++) {
            rows.push(createDeleteFieldRow(field, refs[i], i))
          }
        }
      } else if (field.type === 'reference') {
        appendEditableFieldPositions(rows, field, [])
      } else {
        appendEditableFieldPositions(rows, field, [])
      }
    }

    return rows
  }

  function appendEditableFieldPositions(rows, field, options) {
    const groups = groupManifestRefsByPosition(field)
    const positions = groups.length ? groups : [[]]
    positions.forEach((refs, index) => {
      const row = createSimpleFieldRow(field, options, refs[0] || null, index)
      row.rowId = `edit:${field.id}:position${index}`
      row.markRefs = refs
      row._fromManifestRef = true
      applyManifestReferenceToRow(row, field)

      const refRule = refs.find((ref) => ref.optionalRule)?.optionalRule
      const fieldRule = field.optionalRule || null
      const prefixRule = refRule || (index === 0 ? fieldRule : null)
      const suffixRule = refRule || (index + 1 === positions.length ? fieldRule : null)
      appendEditableStructureRow(rows, row, prefixRule, 'prefix', index)
      rows.push(row)
      appendEditableStructureRow(rows, row, suffixRule, 'suffix', index)
    })
  }

  function groupManifestRefsByPosition(field) {
    const refs = field.markRefs || []
    if (field.multiple || field.type === 'party_list' || field.type === 'reference') {
      return refs.map((ref) => [ref])
    }
    const groups = []
    const byParagraph = new Map()
    refs.forEach((ref, index) => {
      const match = /-p(\d+)-r\d+$/.exec(ref?.markId || '')
      const key = match ? `paragraph:${match[1]}` : `mark:${ref.markId || index}`
      if (!byParagraph.has(key)) {
        const group = []
        byParagraph.set(key, group)
        groups.push(group)
      }
      byParagraph.get(key).push(ref)
    })
    return groups
  }

  function applyManifestReferenceToRow(row, field) {
    if (field.type !== 'reference' || !field.reference) return
    row.referenceSourceMode = field.reference.sourceMode || 'auto'
    row.referenceSourceField = field.reference.sourceField || ''
    row.referenceSourceSemanticKey = field.reference.sourceSemanticKey || ''
    row.referenceSourceIndex = field.reference.sourceIndex ?? null
    row.referenceSourceKey = referenceSourceKey(
      row.referenceSourceMode,
      row.referenceSourceField || row.referenceSourceSemanticKey,
      row.referenceSourceIndex,
    )
  }

  function appendEditableStructureRow(rows, target, rule, usage, index) {
    if (!rule?.enabled) return
    const source = usage === 'prefix' ? rule.removeEmptyPrefix || '' : rule.removeEmptySuffix || ''
    const text = usage === 'prefix' ? optionalRulePrefix(rule) : optionalRuleSuffix(rule)
    if (!source && !text) return
    rows.push({
      ...target,
      rowId: `${target.rowId}:${usage}`,
      displayId: '',
      markId: '',
      markRefs: [],
      text,
      sourceStructureText: source,
      type: usage,
      label: `${target.label || target.name}${usage === 'prefix' ? '前缀' : '后缀'}`,
      semanticKey: '',
      groupName: '',
      multiple: false,
      required: false,
      structureTargetRowId: target.rowId,
      structureTargetIndex: index,
      partyItems: [],
    })
  }

  function createSimpleFieldRow(field, options, markRef, refIndex) {
    const markId = markRef?.markId || field.marks?.[0] || ''
    const suffix = refIndex != null && refIndex > 0 ? `:ref${refIndex}` : ''
    return {
      rowId: `edit:${field.id}${suffix}`,
      displayId: markId,
      markId,
      markRefs: markRef ? [markRef] : field.markRefs || [],
      markSegments: [],
      charStart: null,
      charEnd: null,
      text: field.label || field.name,
      context: '',
      enabled: true,
      type: field.type === 'party_list' ? 'text' : field.type,
      name: field.name,
      label: field.label,
      semanticKey: field.semanticKey,
      groupName: field.groupName || '',
      multiple: Boolean(field.multiple || field.type === 'party_list'),
      itemSeparator: field.itemSeparator || '、',
      repeatPrefix: Boolean(field.repeatPrefix),
      repeatSuffix: Boolean(field.repeatSuffix),
      dateFormat: field.type === 'date' ? field.dateFormat || 'iso' : '',
      _nameManuallySet: Boolean(field.name && field.label && field.name !== field.label),
      _fromManifestRef: true,
      // 从既有模板回读的行：同名同类型本就是一个字段的多处位置，
      // 保存时允许 buildFields 合并回去（不走自动加序号）。
      _allowSameNameMerge: true,
      required: field.required,
      optionalWhenEmpty: false,
      optionalScope: 'position',
      optionalPrefix: '',
      optionalSuffix: '',
      optionId: '',
      optionLabel: '',
      checkedText: '☑',
      uncheckedText: '☐',
      partyItems: [],
      referenceHintSeen: true,
      referenceIncludePrefix: true,
      referenceIncludeSuffix: true,
      referenceSourceMode: 'auto',
      referenceSourceField: '',
      referenceSourceSemanticKey: '',
      referenceSourceIndex: null,
      referenceSourceKey: referenceSourceKey('auto', '', null),
      options: options.map((opt, i) => ({
        id: opt.id || `opt_${i + 1}`,
        label: opt.label || '',
        checkedText: opt.checkedText || '',
        uncheckedText: '',
      })),
      selectOptions: options.map((opt) => ({
        label: opt.label || '',
        checkedText: opt.checkedText || '',
      })),
    }
  }

  function createDeleteFieldRow(field, markRef, refIndex) {
    const markId = markRef?.markId || field.marks?.[0] || ''
    const suffix = refIndex > 0 ? `:ref${refIndex}` : ''
    return {
      rowId: `${field.name.replace('delete_', '')}${suffix}`,
      displayId: markId,
      markId,
      markRefs: markRef ? [markRef] : field.markRefs || [],
      markSegments: [],
      charStart: null,
      charEnd: null,
      text: field.label || '',
      context: '',
      enabled: true,
      type: 'delete_text',
      name: field.name,
      label: field.label,
      semanticKey: '',
      required: false,
      optionalWhenEmpty: false,
      optionalScope: 'position',
      optionalPrefix: '',
      optionalSuffix: '',
      optionId: '',
      optionLabel: '',
      checkedText: '☑',
      uncheckedText: '☐',
      partyItems: [],
      referenceHintSeen: true,
      referenceIncludePrefix: true,
      referenceIncludeSuffix: true,
      referenceSourceMode: 'auto',
      referenceSourceField: '',
      referenceSourceSemanticKey: '',
      referenceSourceIndex: null,
      referenceSourceKey: referenceSourceKey('auto', '', null),
      options: [],
      selectOptions: [],
    }
  }

  async function editTemplateFromLibrary(item) {
    if (!item?.path) return
    // 请求序号守卫：连续点击编辑时旧响应直接丢弃，避免覆盖新模板的状态。
    const requestSeq = ++editTemplateRequestSeq
    // Editing another template: drop undo history from the previous context.
    undoStack.value = []
    const result = await tauriCallSafe('inspect_docsytpl', { path: item.path })
    if (requestSeq !== editTemplateRequestSeq) return
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '读取模板失败'))
      return
    }
    const manifest = result.data
    templatePath.value = item.path
    templateManifest.value = manifest
    templateName.value = manifest.name || item.name || ''

    loadFilenameTokens(manifest)

    // Load document content so full-text and preview buttons work
    const contentResult = await tauriCallSafe('inspect_docsytpl_content', { path: item.path })
    if (requestSeq !== editTemplateRequestSeq) return
    if (contentResult.ok) {
      documentText.value = contentResult.data.documentText || ''
      documentRuns.value = contentResult.data.documentRuns || []
    } else {
      documentText.value = ''
      documentRuns.value = []
    }
    sourcePreviewSelection.value = null
    sourcePreviewSelectionPayload.value = null
    clearPreviewSampleValues()

    // Convert manifest fields back to editable fieldRows. Same-name same-type
    // rows intentionally keep their type: 行上带 _allowSameNameMerge 标记，
    // buildFields 会把它们合并回单个 fillAllPositions 字段（不做自动加序号、
    // 也不转成自引用）。
    fieldRows.value = manifestToFieldRows(manifest)

    editingLibraryTemplatePath.value = item.path
    activeTab.value = 'build'
  }

  async function openTemplatePackage(path, knownManifest = null) {
    const requestSeq = ++templateOpenRequestSeq
    cachedFieldSuggestions = null
    cachedSemanticSuggestions = null
    // Opening another template: drop undo history from the previous context.
    undoStack.value = []
    const result = knownManifest ? { ok: true, data: knownManifest } : await tauriCallSafe('inspect_docsytpl', { path })
    if (requestSeq !== templateOpenRequestSeq) return false
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '读取模板失败，文件可能已被移动或删除'))
      return false
    }
    renderedOutputPath.value = ''
    onlyUnfilledRequired.value = false
    templatePath.value = path
    templateManifest.value = result.data
    loadFilenameTokens(result.data)
    clearStructureOverrides()
    resetFormValues((result.data.fields || []).filter(isRenderableField))

    // Load document content for fill preview (non-blocking)
    void loadFillPreviewContent(path, requestSeq)

    await loadHistoryContext(false)
    return true
  }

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

  // Opening a template from the history tab should land on the fill form.
  async function openHistoryTemplate(path) {
    const ok = await openTemplatePackage(path)
    if (ok) activeTab.value = 'render'
  }

  function clearStructureOverrides() {
    for (const key of Object.keys(structureOverrides)) delete structureOverrides[key]
  }

  function clearReferenceSelections() {
    for (const key of Object.keys(referenceSelections)) delete referenceSelections[key]
  }

  function resetFormValues(fields) {
    for (const key of Object.keys(formValues)) delete formValues[key]
    clearReferenceSelections()
    for (const field of fields) {
      const key = fieldFormKey(field)
      if (field.type === 'checkbox') {
        formValues[key] = false
      } else if (field.type === 'checkbox_group') {
        formValues[key] = []
      } else if (field.type === 'date') {
        formValues[key] = todayText()
      } else if (fieldIsMultiple(field)) {
        formValues[key] = [{ text: '', prefix: '', suffix: '' }]
      } else if (field.type === 'reference') {
        const source = fixedReferenceSource(field.reference)
        referenceSelections[key] =
          source.mode === 'field' ? referenceSourceKey('field', source.sourceField, source.sourceIndex) : ''
        formValues[key] = ''
      } else {
        formValues[key] = ''
      }
    }
  }

  function resetCurrentForm() {
    if (!templateManifest.value || rendering.value || batchProcessing.value) return
    for (const key of Object.keys(typeOverrides)) delete typeOverrides[key]
    clearStructureOverrides()
    resetFormValues((templateManifest.value.fields || []).filter(isRenderableField))
    renderedOutputPath.value = ''
    onlyUnfilledRequired.value = false
    scheduleHistoryRefresh()
    ElMessage.success('已清空当前填写内容')
  }

  // ── Fill Preview ──────────────────────────────────────────────────────────────

  async function loadFillPreviewContent(path = templatePath.value, requestSeq = templateOpenRequestSeq) {
    if (!path) return
    await buildFillPreview(path, requestSeq)
  }

  function reloadFillPreview() {
    return loadFillPreviewContent()
  }

  async function buildFillPreview(path = templatePath.value, templateRequestSeq = templateOpenRequestSeq) {
    if (!path || !templateManifest.value) return
    // Keep a fast local representation available while the real OOXML render
    // is running. The backend result replaces it and is the source of truth.
    buildLocalFillPreview()
    const requestSeq = ++fillPreviewRequestSeq
    fillPreviewLoading.value = true
    fillPreviewError.value = ''
    const result = await tauriCallSafe('preview_docx_template', {
      args: {
        templatePath: path,
        values: normalizeValues(),
        structureOverrides: normalizeStructureOverrides(),
        itemSeparator: itemSeparatorSetting.value || '、',
      },
    })
    if (
      requestSeq !== fillPreviewRequestSeq ||
      templateRequestSeq !== templateOpenRequestSeq ||
      path !== templatePath.value
    ) {
      return
    }
    fillPreviewLoading.value = false
    const renderedRuns = result.data?.documentRuns
    if (result.ok && Array.isArray(renderedRuns)) {
      fillDocumentRuns.value = renderedRuns
      fillPreviewText.value = result.data?.documentText || ''
      fillPreviewOverlays.value = []
      if (!renderedRuns.length) fillPreviewError.value = '模板中没有可预览的正文内容'
      return
    }

    // Browser-only development and damaged templates may not support the
    // render command. Keep the structured source preview as a fallback, while
    // clearly reporting that it is not the final-render result.
    const contentResult = await tauriCallSafe('inspect_docsytpl_content', { path })
    if (requestSeq !== fillPreviewRequestSeq || path !== templatePath.value) return
    if (contentResult.ok) {
      fillDocumentRuns.value = contentResult.data?.documentRuns || []
      buildLocalFillPreview()
    }
    fillPreviewError.value = result.ok ? '' : userFacingError(result.error, '实时预览生成失败')
    if (!fillDocumentRuns.value.length && !fillPreviewError.value) {
      fillPreviewError.value = '模板中没有可预览的正文内容'
    }
  }

  function buildLocalFillPreview() {
    const runs = fillDocumentRuns.value
    const manifest = templateManifest.value
    if (!runs?.length || !manifest?.fields?.length) {
      fillPreviewText.value = ''
      fillPreviewOverlays.value = []
      return
    }

    // 已保存模板内的 sdt tag 才是稳定身份；保存时拆分前后缀可能改变
    // 后续 runIndex，因此带 tag 的字段不能再用初次导入时的 markId 匹配。
    const tagToField = new Map()
    const markToField = new Map()
    for (const field of manifest.fields) {
      if (!isRenderableField(field)) continue
      for (const [refIndex, markRef] of (field.markRefs || []).entries()) {
        const tag = String(markRef.tag || '').trim()
        if (tag) {
          tagToField.set(tag, { field, refIndex })
        } else if (markRef.markId && !markToField.has(markRef.markId)) {
          markToField.set(markRef.markId, { field, refIndex })
        }
      }
    }

    const normalizedValues = normalizeValues()
    const parts = []
    const overlays = []
    let lastParagraph = null
    const renderedFieldAtParagraph = new Set()
    for (const run of runs) {
      if (lastParagraph !== null && run.paragraphIndex !== lastParagraph) {
        parts.push('\n')
      }
      lastParagraph = run.paragraphIndex

      const storedTag = /^\{\{([A-Za-z0-9_.:-]+)\}\}$/.exec(String(run.text || '').trim())?.[1] || ''
      const matched = (storedTag && tagToField.get(storedTag)) || markToField.get(run.id)
      if (matched) {
        const { field, refIndex } = matched
        const paraKey = `${field.id}:${run.paragraphIndex}:${fieldIsMultiple(field) ? refIndex : 'field'}`
        if (renderedFieldAtParagraph.has(paraKey)) continue
        renderedFieldAtParagraph.add(paraKey)
        const slotKey = refIndex > 0 ? `${field.id}#${refIndex}` : field.id
        const value = normalizedValues[slotKey] ?? normalizedValues[field.id] ?? normalizedValues[field.name]
        let displayValue
        let isFilled = false
        if (!isEmptyValue(value) && value !== false) {
          if (fieldIsMultiple(field) && Array.isArray(value) && (field.markRefs || []).length > 1) {
            displayValue = displayPartyValue(value[refIndex])
          } else if (Array.isArray(value)) {
            displayValue = value
              .map(displayPartyValue)
              .filter(Boolean)
              .join(field.itemSeparator || '、')
          } else {
            displayValue = String(value)
          }
          isFilled = Boolean(displayValue)
        } else {
          displayValue = `[${field.label || field.name}]`
        }
        if (!displayValue) displayValue = `[${field.label || field.name}]`
        parts.push(displayValue)
        overlays.push({
          runId: run.id,
          start: 0,
          // 字符长度统一按码点统计（与 charLength/sliceChars 一致），
          // 不要用 .length 的码元数，否则 emoji 等非 BMP 字符会错位。
          end: charLength(run.text),
          label: displayValue,
          type: field.type || 'text',
          filled: isFilled,
          clickable: true,
        })
      } else {
        parts.push(run.text || '')
      }
    }
    fillPreviewText.value = parts.join('')
    fillPreviewOverlays.value = overlays
  }

  // Debounced watcher: every input that affects final OOXML also refreshes the
  // HTML preview. Stale backend results are discarded by fillPreviewRequestSeq.
  let fillPreviewTimer = null
  watch(
    [
      () => JSON.stringify(formValues),
      () => JSON.stringify(referenceSelections),
      () => JSON.stringify(structureOverrides),
      () => JSON.stringify(typeOverrides),
      () => itemSeparatorSetting.value,
    ],
    () => {
      if (!fillPreviewVisible.value) return
      if (fillPreviewTimer) window.clearTimeout(fillPreviewTimer)
      fillPreviewTimer = window.setTimeout(() => void buildFillPreview(), 250)
    },
  )

  // Build preview immediately when panel opens
  watch(fillPreviewVisible, (visible) => {
    if (visible) void buildFillPreview()
  })

  async function loadHistoryContext(applyLastValues = false) {
    if (!templatePath.value || !templateManifest.value) return
    const requestSeq = ++historyContextRequestSeq
    const requestPath = templatePath.value
    const fullRefresh = applyLastValues || cachedFieldSuggestions == null
    const filledValues = {}
    for (const [key, value] of Object.entries(normalizeValues())) {
      const empty =
        value === undefined || value === null || value === '' || (Array.isArray(value) && value.length === 0)
      if (!empty) filledValues[key] = value
    }
    const result = await tauriCallSafe('get_template_history_context', {
      templatePath: requestPath,
      values: filledValues,
      fullRefresh,
    })
    if (requestSeq !== historyContextRequestSeq || requestPath !== templatePath.value) return
    if (!result.ok) return

    let merged = result.data
    if (cachedFieldSuggestions != null && !fullRefresh) {
      merged = {
        ...merged,
        fieldSuggestions: cachedFieldSuggestions,
        semanticSuggestions: cachedSemanticSuggestions || {},
      }
    } else {
      cachedFieldSuggestions = result.data.fieldSuggestions || {}
      cachedSemanticSuggestions = result.data.semanticSuggestions || {}
    }
    historyContext.value = merged

    if (applyLastValues) {
      applyLastValuesToForm(result.data.lastValues || {})
    }
  }

  function applyLastValuesToForm(lastValues) {
    applyValuesToForm(lastValues, false)
  }

  function applyValuesToForm(values, overwrite = false) {
    for (const field of renderableTemplateFields.value) {
      const key = fieldFormKey(field)
      const value = values[field.id] ?? values[field.name]
      if (value === undefined) continue
      if (overwrite || isEmptyValue(formValues[key])) {
        formValues[key] = inputValueForField(field, value)
      }
    }
    scheduleHistoryRefresh()
  }

  function isEmptyValue(value) {
    if (Array.isArray(value)) {
      return !value.length || !partyItemsToValues(value).length
    }
    return value === '' || value == null
  }

  // ── Template Import/Export ────────────────────────────────────────────────────

  async function importTemplateToLibrary() {
    const selected = await open({
      multiple: false,
      filters: [{ name: 'Docsy 模板', extensions: ['docsytpl'] }],
    })
    if (!selected) return
    // Check for existing templates with the same name
    const sourceName = fileName(selected)
    const existing = templateLibrary.value.find((item) => fileName(item.path) === sourceName)
    if (existing) {
      try {
        await ElMessageBox.confirm(`模板库中已存在同名模板"${sourceName}"，是否覆盖？`, '重名提示', {
          confirmButtonText: '覆盖',
          cancelButtonText: '取消',
          type: 'warning',
        })
      } catch {
        return // User cancelled
      }
    }
    const result = await tauriCallSafe('import_template_to_library', {
      sourcePath: selected,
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
    const dir = await open({ directory: true, multiple: false })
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
    exportResult.value = count > 1 ? `已导出 ${count} 个模板到 Docsy模板 文件夹` : `已导出 1 个模板`
    ElMessage.success('模板导出成功；同名文件已自动另存')
  }

  async function openExportFolder() {
    if (exportResultDir) await openPathWithFeedback(exportResultDir, '无法打开导出文件夹')
  }

  async function openTemplatePath(path) {
    if (path) await openPathWithFeedback(path, '无法打开目标文件')
  }

  async function openRenderedOutputDir() {
    if (renderedOutputPath.value) {
      await openPathWithFeedback(parentDir(renderedOutputPath.value), '无法打开输出文件夹')
    }
  }

  function scheduleHistoryRefresh() {
    if (historyRefreshTimer) window.clearTimeout(historyRefreshTimer)
    historyRefreshTimer = window.setTimeout(() => {
      void loadHistoryContext(false)
    }, 350)
  }

  async function renderTemplate() {
    if (rendering.value || batchProcessing.value || !templatePath.value || !templateManifest.value) return
    const missing = requiredMissingFields()
    if (missing.length) {
      ElMessage.warning(`请先填写必填字段：${missing.join('、')}`)
      return
    }
    rendering.value = true
    try {
      const previewName = filenamePreviewText(filenameTokens.value, {
        formValues,
        fields: renderableTemplateFields.value,
        manifestName: templateManifest.value?.template?.name || templateManifest.value?.name || '',
      })
      const defaultName = previewName || `${stripExtension(fileName(templatePath.value), /\.docsytpl$/i)}-output.docx`
      const outputPath = await save({
        defaultPath: `${parentDir(templatePath.value)}/${defaultName}`,
        filters: [{ name: 'Word 文档', extensions: ['docx'] }],
      })
      if (!outputPath) return
      const finalOutputPath = ensureExtension(outputPath, 'docx')

      const result = await tauriCallSafe('render_docx_template', {
        args: {
          templatePath: templatePath.value,
          outputPath: finalOutputPath,
          values: normalizeValues(),
          // History records the pre-normalization form values so a refill gets
          // back what the user entered (e.g. 2026-08-05, not 二零二六年八月五日).
          historyValues: rawValuesForHistory(),
          structureOverrides: normalizeStructureOverrides(),
          itemSeparator: itemSeparatorSetting.value || '、',
        },
      })
      if (!result.ok) {
        ElMessage.error(userFacingError(result.error, 'Word 文书生成失败，请检查模板字段是否完整'))
        return
      }
      renderedOutputPath.value = result.data || finalOutputPath
      ElMessage.success('Word 文书已生成')
      await loadHistoryContext(false)
      await loadTemplateHistoryRuns()
    } catch (error) {
      ElMessage.error(userFacingError(error, '生成 Word 失败'))
    } finally {
      rendering.value = false
    }
  }

  // ── Batch Fill (composable) ─────────────────────────────────────────────────
  const {
    batchProcessing,
    batchSaveVisible,
    batchSaveRows,
    batchSaveSelected,
    batchCompleteVisible,
    batchCompleteResult,
    batchCompleteDataSaved,
    handleBatchCommand,
    openBatchOutputDir,
    openBatchSaveFromCompletion,
    toggleBatchSaveAll,
    invertBatchSaveSelection,
    toggleBatchSaveRow,
    batchSaveRowSummary,
    submitBatchSave,
  } = useBatchFill(
    templatePath,
    templateManifest,
    normalizeValues,
    normalizeStructureOverrides,
    itemSeparatorSetting,
    loadTemplateHistoryRuns,
  )

  function normalizeValues() {
    // Source values are collected once, before the loop, so reference fields
    // resolve against the source fields' CURRENT values at render time —
    // never a stale snapshot taken when the user last touched the dropdown.
    const sourceValues = normalizeValuesForReferenceSources()
    const values = {}
    for (const field of renderableTemplateFields.value) {
      const key = fieldFormKey(field)
      const value = formValues[key]
      let normalizedValue
      if (fieldIsMultiple(field)) {
        normalizedValue = multipleItemsToValues(field, value)
      } else if (effectiveFieldType(field) === 'date') {
        normalizedValue = formatDateValue(value, field.dateFormat)
      } else if (effectiveFieldType(field) === 'reference') {
        normalizedValue = resolveReferenceValueFromSource(currentReferenceSource(field), sourceValues)
      } else {
        normalizedValue = value
      }
      values[field.id] = normalizedValue
      if (!(field.name in values)) {
        values[field.name] = normalizedValue
      }
      if (effectiveFieldType(field) !== 'reference') {
        addSemanticAliasValue(values, field, normalizedValue)
      }
    }
    const independentSlots = new Set(Object.keys(typeOverrides).filter((k) => k.includes('#')))
    for (const key of Object.keys(referenceSelections)) {
      if (key.includes('#')) independentSlots.add(key)
    }
    for (const slotKey of independentSlots) {
      const slotType = typeOverrides[slotKey]
      const rawValue = formValues[slotKey] ?? ''
      if (slotType === 'date') {
        const fieldId = slotKey.split('#')[0]
        const baseField = renderableTemplateFields.value.find((f) => f.id === fieldId)
        values[slotKey] = formatDateValue(rawValue, baseField?.dateFormat)
      } else if (slotType === 'party_list') {
        values[slotKey] = partyItemsToValues(rawValue)
      } else if (!slotType && referenceSelections[slotKey]) {
        // Follower slot with a saved reference source: resolve live too.
        values[slotKey] = resolveReferenceValueFromSource(
          parseReferenceFillKey(referenceSelections[slotKey]),
          sourceValues,
        )
      } else {
        values[slotKey] = rawValue
      }
    }
    return values
  }

  // Raw (pre-normalization) values for history recording: dates stay in the
  // entered form (YYYY-MM-DD / 留空) so a later refill doesn't have to undo
  // the render format (cn_full etc.), reference fields store their currently
  // resolved value.
  function rawValuesForHistory() {
    const sourceValues = normalizeValuesForReferenceSources()
    const values = {}
    for (const field of renderableTemplateFields.value) {
      const key = fieldFormKey(field)
      let value
      if (fieldIsMultiple(field)) {
        value = multipleItemsToValues(field, formValues[key])
      } else if (effectiveFieldType(field) === 'reference') {
        value = resolveReferenceValueFromSource(currentReferenceSource(field), sourceValues)
      } else {
        value = formValues[key]
      }
      values[field.id] = value
      if (!(field.name in values)) {
        values[field.name] = value
      }
    }
    return values
  }

  // The reference source to resolve at render time: the template-fixed source
  // when configured, otherwise the filler's current dropdown selection.
  function currentReferenceSource(field) {
    const fixed = fixedReferenceSource(field.reference)
    if (fixed.mode !== 'auto') return fixed
    return parseReferenceFillKey(referenceSelections[fieldFormKey(field)])
  }

  function normalizeStructureOverrides() {
    const result = {}
    for (const field of templateManifest.value?.fields || []) {
      const name = structureOverrideKey(field)
      if (!name) continue
      const override = structureOverrides[name] || {}
      if (!fieldIsMultiple(field) && !structureOverrides[name]) continue
      const inferredRepeatSuffix =
        Boolean(field.repeatSuffix) ||
        (field.markRefs || []).some((markRef) => Boolean(optionalRuleSuffix(markRef.optionalRule)))
      result[name] = {
        prefix: Object.prototype.hasOwnProperty.call(override, 'prefix') ? override.prefix : undefined,
        suffix: Object.prototype.hasOwnProperty.call(override, 'suffix') ? override.suffix : undefined,
        itemSeparator: override.itemSeparator ?? field.itemSeparator ?? '、',
        repeatPrefix: Boolean(override.repeatPrefix ?? field.repeatPrefix),
        repeatSuffix: Boolean(override.repeatSuffix ?? inferredRepeatSuffix),
      }
    }
    return result
  }

  function addSemanticAliasValue(values, field, value) {
    const key = String(field.semanticKey || '').trim()
    if (!key || key === field.name || isEmptyValue(value)) return
    if (Array.isArray(value)) {
      const existing = Array.isArray(values[key]) ? values[key] : values[key] ? [values[key]] : []
      values[key] = [...existing, ...value].filter(Boolean)
    } else if (values[key] == null || values[key] === '') {
      values[key] = value
    }
  }

  function fixedReferenceSource(reference) {
    if (!reference) return { mode: 'auto', sourceField: '', sourceSemanticKey: '', sourceIndex: null }
    const mode =
      reference.sourceMode || (reference.sourceSemanticKey ? 'semantic' : reference.sourceField ? 'field' : 'auto')
    return {
      mode,
      sourceField: reference.sourceField || '',
      sourceSemanticKey: reference.sourceSemanticKey || '',
      sourceIndex: reference.sourceIndex == null ? null : reference.sourceIndex,
    }
  }

  function normalizeValuesForReferenceSources() {
    const values = {}
    for (const field of renderableTemplateFields.value) {
      if (field.type === 'reference') continue
      const value = fieldIsMultiple(field)
        ? multipleItemsToValues(field, formValues[fieldFormKey(field)] || [])
        : formValues[fieldFormKey(field)]
      values[field.id] = value
      if (!(field.name in values)) values[field.name] = value
      addSemanticAliasValue(values, field, value)
    }
    return values
  }

  function parseReferenceFillKey(key) {
    const parsed = parseReferenceSourceKey(key)
    return parsed.sourceField || parsed.sourceSemanticKey
      ? parsed
      : { mode: 'auto', sourceField: '', sourceSemanticKey: '', sourceIndex: null }
  }

  function structureOverrideKey(field) {
    return field?.id || field?.name || ''
  }

  function splitPartyInput(value) {
    return value
      .split(/[、\n]/)
      .map((item) => item.trim())
      .filter(Boolean)
  }

  function partyListRows(field) {
    const key = fieldFormKey(field)
    const current = formValues[key]
    if (!Array.isArray(current)) {
      formValues[key] = splitPartyInput(String(current || '')).map(parsePartyItem)
    }
    if (!formValues[key].length) {
      formValues[key].push({
        text: '',
        prefix: defaultPartyPrefix(field, 0),
        suffix: defaultPartySuffix(field, 0),
      })
    }
    formValues[key].forEach((item, index) => {
      if (!item.prefix && partyFieldUsesPrefix(field)) item.prefix = defaultPartyPrefix(field, index)
      if (!item.suffix && partyFieldUsesSuffix(field)) item.suffix = defaultPartySuffix(field, index)
    })
    return formValues[key]
  }

  function partyFieldUsesSuffix(field) {
    return fieldUsesRepeatableSuffix(field)
  }

  function partyFieldUsesPrefix(field) {
    return fieldIsMultiple(field) && Boolean(getStructureOverrideValue(field, 'repeatPrefix', field?.repeatPrefix))
  }

  function fieldUsesRepeatableSuffix(field) {
    const inferredDefault =
      Boolean(field?.repeatSuffix) ||
      (field?.markRefs || []).some((markRef) => Boolean(optionalRuleSuffix(markRef.optionalRule)))
    return fieldIsMultiple(field) && Boolean(getStructureOverrideValue(field, 'repeatSuffix', inferredDefault))
  }

  function getStructureOverrideValue(field, prop, fallback) {
    const key = structureOverrideKey(field)
    return key && structureOverrides[key]?.[prop] != null ? structureOverrides[key][prop] : fallback
  }

  function multipleItemsToValues(field, value) {
    const items = partyItemsToValues(value)
    if (field?.type !== 'date') return items
    return items.map((item) => {
      if (typeof item === 'string') return formatDateValue(item, field.dateFormat)
      return { ...item, name: formatDateValue(item.name, field.dateFormat) }
    })
  }

  function partyPrefixOptions(field) {
    return Array.from(
      new Set((field.markRefs || []).map((markRef) => optionalRulePrefix(markRef.optionalRule)).filter(Boolean)),
    )
  }

  function partySuffixOptions(field) {
    return Array.from(
      new Set((field.markRefs || []).map((markRef) => optionalRuleSuffix(markRef.optionalRule)).filter(Boolean)),
    )
  }

  function defaultPartySuffix(field, index) {
    const options = partySuffixOptions(field)
    if (!options.length) return ''
    return options[index] || options[0]
  }

  function defaultPartyPrefix(field, index) {
    const options = partyPrefixOptions(field)
    if (!options.length) return ''
    return options[index] || options[0]
  }

  function parsePartyItem(value) {
    if (value && typeof value === 'object') {
      const row = {
        text: String(value.name || value.label || value.text || '').trim(),
        suffix: String(value.suffix || '').trim(),
      }
      const prefix = String(value.prefix || '').trim()
      if (prefix) row.prefix = prefix
      return row
    }
    return {
      text: String(value || '').trim(),
      suffix: '',
    }
  }

  function addPartyItem(field) {
    const rows = partyListRows(field)
    rows.push({
      text: '',
      prefix: defaultPartyPrefix(field, rows.length),
      suffix: defaultPartySuffix(field, rows.length),
    })
    scheduleHistoryRefresh()
  }

  function addSelectOption(row) {
    if (!row.selectOptions) row.selectOptions = []
    row.selectOptions.push({ label: '', checkedText: '' })
  }

  function removePartyItem(field, index) {
    const rows = partyListRows(field)
    rows.splice(index, 1)
    if (!rows.length) rows.push({ text: '', prefix: '', suffix: '' })
    scheduleHistoryRefresh()
  }

  function movePartyItem(field, index, delta) {
    const rows = partyListRows(field)
    const next = index + delta
    if (next < 0 || next >= rows.length) return
    const [item] = rows.splice(index, 1)
    rows.splice(next, 0, item)
    scheduleHistoryRefresh()
  }

  function requiredMissingFields() {
    return renderableTemplateFields.value
      .filter((field) => field.required && isEmptyValue(formValues[fieldFormKey(field)]))
      .map((field) => field.label || field.name)
  }

  function isRenderableField(field) {
    return !['delete_text', 'prefix', 'suffix', 'ignore'].includes(field?.type)
  }

  function allFieldSuggestionItems(field) {
    const combined = [
      ...(historyContext.value.associationSuggestions?.[field.id] || []).map((item) => ({
        ...item,
        source: '关联',
      })),
      ...(historyContext.value.fieldSuggestions?.[field.id] || []),
      ...(historyContext.value.semanticSuggestions?.[field.id] || []),
      ...publicSuggestionItems(field),
    ]
    const seen = new Set()
    return combined.filter((item) => {
      const key = item.display || JSON.stringify(item.value)
      if (!key || seen.has(key)) return false
      seen.add(key)
      return true
    })
  }

  function completeField(field, query, callback) {
    const rawTokens = String(query || '')
      .split(/\s+/)
      .filter(Boolean)
    const tokens = rawTokens.map(normalizeSuggestionSearchText).filter(Boolean)
    const fullNormalized = normalizeSuggestionSearchText(query || '')
    const items = allFieldSuggestionItems(field)
      .filter((item) => {
        if (tokens.length === 0) return true
        if (fullNormalized.length > 0 && suggestionMatches(item, fullNormalized)) return true
        return multiTokenMatches(item, tokens)
      })
      .sort((a, b) => {
        if (tokens.length === 0) return (b.count || 0) - (a.count || 0)
        const aScore = matchScore(a, tokens)
        const bScore = matchScore(b, tokens)
        if (aScore !== bScore) return bScore - aScore
        return (b.count || 0) - (a.count || 0)
      })
      .slice(0, 20)
      .map((item) => ({ value: item.display, rawValue: item.value }))
    callback(items)
  }

  function multiTokenMatches(item, tokens) {
    return tokens.every((token) => suggestionMatches(item, token))
  }

  function suggestionMatches(item, normalizedKeyword) {
    const parts = [item.display, item.value, item.source].filter(Boolean)
    return parts.some((part) => {
      const normalized = normalizeSuggestionSearchText(part)
      return normalized.includes(normalizedKeyword) || normalizedKeyword.includes(normalized)
    })
  }

  function matchScore(item, tokens) {
    const text = normalizeSuggestionSearchText(item.display || '')
    if (tokens.length === 0) return 0
    let score = 0
    for (const token of tokens) {
      if (text.includes(token)) {
        score += 1
        if (text.startsWith(token)) score += 2
      } else if (token.includes(text) && text.length > 0) {
        score += 1
      }
      const allTokensMatch = tokens.every((t) => text.includes(t) || (t.includes(text) && text.length > 0))
      if (allTokensMatch && tokens.length > 1) score += 1
    }
    return score
  }

  function publicSuggestionItems(field) {
    const key = (field.semanticKey || field.name || '').trim()
    if (!key) return []
    const registry = publicDataRegistry()
    if (registry.has(key)) return mapPublicSuggestions(registry.get(key)())
    const name = `${field.name || ''}${field.label || ''}`
    if (/法院/.test(name)) return mapPublicSuggestions(PUBLIC_COURT_NAMES)
    if (/案由|纠纷/.test(name)) return mapPublicSuggestions(PUBLIC_CAUSE_ACTIONS)
    if (/诉讼阶段|阶段|程序/.test(name) && !/代理人/.test(name)) return mapPublicSuggestions(PUBLIC_LITIGATION_STAGES)
    return []
  }

  function publicDataRegistry() {
    return new Map([
      ['法院', () => PUBLIC_COURT_NAMES],
      ['案号', () => []],
      ['案由', () => PUBLIC_CAUSE_ACTIONS],
      ['诉讼阶段', () => PUBLIC_LITIGATION_STAGES],
      ['律所名称', () => []],
      ['地址', () => []],
      ['当事人', () => []],
      ['律师', () => []],
      ['法定代表人', () => []],
      ['负责人', () => []],
      ['统一社会信用代码', () => []],
      ['身份证号', () => []],
      ['护照号', () => []],
    ])
  }

  function mapPublicSuggestions(values) {
    return values.map((value) => ({
      source: '公共',
      display: value,
      value,
      count: 0,
    }))
  }

  function applySuggestion(field, value) {
    formValues[fieldFormKey(field)] = inputValueForField(field, value)
    scheduleHistoryRefresh()
  }

  const expandedHistoryGroups = reactive(new Set())
  function expandHistoryGroup(templateId) {
    expandedHistoryGroups.add(templateId)
  }
  function collapseHistoryGroup(templateId) {
    expandedHistoryGroups.delete(templateId)
  }

  function todayText() {
    const now = new Date()
    const year = now.getFullYear()
    const month = String(now.getMonth() + 1).padStart(2, '0')
    const day = String(now.getDate()).padStart(2, '0')
    return `${year}-${month}-${day}`
  }

  // ── Wrapper functions for component emits ────────────────────────────────────

  function handleSelectionChange(filteredRows) {
    selectedRows.value = filteredRows
  }

  function handleUpdateFormValue(key, value) {
    formValues[key] = value
  }

  function handleUpdateStructureOverride(key, prop, value) {
    if (!structureOverrides[key]) {
      structureOverrides[key] = {}
    }
    structureOverrides[key][prop] = value
  }

  function toggleFillPreview() {
    fillPreviewVisible.value = !fillPreviewVisible.value
  }

  // ── Return ──────────────────────────────────────────────────────────────────
  return {
    // Core state
    activeTab,
    buildTabRef,

    // Build tab state
    sourceDocx,
    scanning,
    marks,
    documentText,
    templateName,
    fieldRows,
    selectedRows,
    saving,
    showDocumentText,
    showTemplatePreview,
    groupName,
    groupLabel,
    groupType,
    undoStack,
    previewSampleValues,
    sourcePreviewSelectionPayload,
    previewFocusedRowId,
    templatePreview,
    editingLibraryTemplatePath,
    filenameTokens,
    splitDialog,

    // Fill/Render tab state
    templatePath,
    templateManifest,
    templateLibrary,
    templateLibraryLoading,
    formValues,
    referenceSelections,
    structureOverrides,
    typeOverrides,
    historyContext,
    rendering,
    renderedOutputPath,
    fieldSearch,
    onlyUnfilledRequired,
    unfilledRequiredCount,
    renderableTemplateFields,
    filteredFillPositionEntries,
    filteredRenderableFields,
    fillPreviewVisible,
    fillPreviewLoading,
    fillPreviewError,
    fillPreviewText,
    fillPreviewOverlays,
    fillDocumentRuns,

    // History tab state
    historyRunsLoading,
    historySearch,
    groupedHistoryRuns,
    filteredGroupedHistoryRuns,
    expandedHistoryGroups,

    // Settings state
    itemSeparatorSetting,
    templateTrash,
    templateTrashLoading,
    clearingHistory,
    templateDatabase,
    templateDatabaseLoading,
    exportDialogVisible,
    exportTemplateList,
    exportSelectedPaths,
    exportResult,

    // Batch state
    batchProcessing,
    batchSaveVisible,
    batchSaveRows,
    batchSaveSelected,
    batchCompleteVisible,
    batchCompleteResult,
    batchCompleteDataSaved,

    // Build tab events
    selectSourceDocx,
    groupSelectedRows,
    setSelectedRowsUsage,
    clearSelectedRows,
    handleSelectionChange,
    handleFieldTableWheel,
    openSplitDialog,
    onRowTypeChange,
    onFieldNameInput,
    onStructureTargetNameChange,
    applyReferenceSuggestion,
    applyAllReferenceSuggestions,
    syncMarkerSymbols,
    applyMarkerGroupMembers,
    addSelectOption,
    undoLastAction,
    saveTemplate,
    rememberSourcePreviewSelection,
    focusPreviewRow,
    triggerPreviewSelectionAdd,
    setPreviewSampleValue,

    // Fill/Render tab events
    loadTemplateLibrary,
    selectTemplatePackage,
    openTemplateFromLibrary,
    editTemplateFromLibrary,
    deleteTemplate,
    renderTemplate,
    resetCurrentForm,
    handleBatchCommand,
    scheduleHistoryRefresh,
    completeField,
    movePartyItem,
    removePartyItem,
    addPartyItem,
    onReferenceSelectionChange,
    applySuggestion,
    setFieldTypeOverride,
    handleUpdateFormValue,
    handleUpdateStructureOverride,
    onSaveFieldReference,
    onSaveFieldDateFormat,
    toggleFillPreview,
    reloadFillPreview,

    // History tab events
    loadTemplateHistoryRuns,
    applyHistoryRun,
    deleteHistoryRun,
    openHistoryTemplate,
    expandHistoryGroup,
    collapseHistoryGroup,

    // Settings tab events
    saveItemSeparatorSetting,
    restoreTemplate,
    permanentlyDeleteTemplate,
    clearAllHistory,
    loadTemplateTrash,
    loadTemplateDatabase,
    deleteTemplateDatabaseEntry,
    importTemplateToLibrary,
    openExportDialog,
    executeExportTemplates,
    openExportFolder,

    // Dialog events
    applySplitDialog,
    toggleBatchSaveAll,
    invertBatchSaveSelection,
    toggleBatchSaveRow,
    batchSaveRowSummary,
    submitBatchSave,
    openBatchOutputDir,
    openBatchSaveFromCompletion,

    // Re-exports for template event handlers
    openPath: openTemplatePath,
    openRenderedOutputDir,
    syncReferenceSourceFromKey,
  }
}
