/**
 * Composable for the Template Build (制作模板) workbench:
 * - Importing .docx/.docm/.doc (file picker or native drag-and-drop)
 * - Editing existing library templates (.docsytpl) cleanly with round-trip safety
 * - Preview text selection, merging, splitting, undo/redo, unsaved-change guard
 * - Saving new templates & overwriting existing library templates
 */
import { computed, reactive, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { open } from '@tauri-apps/plugin-dialog'
import { fileName, stripExtension } from '../../../core/filePath.js'
import { tauriCallSafe, userFacingError } from '../../../core/tauriBridge.js'
import {
  autoMergeMarks,
  buildFields,
  inferFieldFromText,
  markToRow,
  normalizeFieldRows,
  templateSeedValues as computeTemplateSeedValues,
  validateFieldRowsBeforeSave,
} from './useFieldNormalization.js'
import {
  allReferenceSuggestions as findAllReferenceSuggestions,
  bindStructureRowToTarget,
  cleanTemplateName,
  defaultCheckedText,
  defaultUncheckedText,
  fieldIsMultiple,
  findNeighborFieldRow,
  findPartCharRange,
  isGeneratedFieldName,
  isMarkerType,
  markRefsForTextRange,
  markSegmentsFromRefs,
  optionalRulePrefix,
  optionalRuleSuffix,
  positionalStructureTargetRow,
  referenceSourceKey,
  referenceSuggestion as findReferenceSuggestion,
  rowUsage,
  sameFieldRows as findSameFieldRows,
  splitPartyLabelText,
  structureTargetRow,
  syncReferenceSourceFromKey,
  typeLabel,
} from './fieldRowUtils.js'
import { usePreviewSelection } from './usePreviewSelection.js'

export function useTemplateBuild({
  activeTab,
  templatePath,
  templateManifest,
  templateLibrary,
  loadTemplateLibrary,
  openTemplatePackage,
  loadFilenameTokens,
  filenameTokens,
}) {
  const sourceDocx = ref('')
  const templateName = ref('')
  const marks = ref([])
  const documentText = ref('')
  const documentRuns = ref([])
  const fieldRows = ref([])
  const previewSampleValues = reactive({})
  const selectedRows = ref([])
  const buildTabRef = ref(null)

  const scanning = ref(false)
  const saving = ref(false)
  const editingLibraryTemplatePath = ref('')
  const groupName = ref('')
  const groupLabel = ref('')
  const groupType = ref('text')
  const splitDialog = reactive({
    visible: false,
    rowId: '',
    sourceText: '',
    partsText: '',
  })
  const showDocumentText = ref(false)
  const showTemplatePreview = ref(false)
  const undoStack = ref([])
  const buildDirty = ref(false)

  let lastPreviewAddKey = ''
  let lastPreviewAddAt = 0
  let inspectSourceRequestSeq = 0
  let editTemplateRequestSeq = 0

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

  watch(
    buildTabRef,
    (tabRef) => {
      if (tabRef) {
        sourcePreviewRef.value = tabRef.sourcePreviewRef
        documentPreviewRef.value = tabRef.documentPreviewRef
      }
    },
    { immediate: true },
  )

  const templatePreview = computed(() =>
    buildTemplatePreview(documentRuns.value, documentText.value, fieldRows.value, previewSampleValues),
  )

  const hasUnsavedBuildChanges = computed(() => buildDirty.value || undoStack.value.length > 0)

  function setPreviewSampleValue(name, value) {
    previewSampleValues[name] = value
  }

  function clearPreviewSampleValues() {
    for (const key of Object.keys(previewSampleValues)) delete previewSampleValues[key]
  }

  function uniqueFieldRowByName(name) {
    const normalized = String(name || '').trim()
    if (!normalized) return null
    const matches = fieldRows.value.filter(
      (item) => item.enabled && rowUsage(item) === 'field' && item.name.trim() === normalized,
    )
    return matches.length === 1 ? matches[0] : null
  }

  function onFieldNameInput(row) {
    if (!row || rowUsage(row) !== 'field') return
    row._nameManuallySet = true
    buildDirty.value = true
    for (const item of fieldRows.value) {
      if (rowUsage(item) !== 'prefix' && rowUsage(item) !== 'suffix') continue
      const targetsThisRow = item.structureTargetRowId
        ? item.structureTargetRowId === row.rowId
        : positionalStructureTargetRow(item, fieldRows.value) === row ||
          structureTargetRow(item, fieldRows.value) === row
      if (!targetsThisRow) continue
      bindStructureRowToTarget(item, row)
    }
  }

  function onStructureTargetNameChange(row) {
    if (!row || (rowUsage(row) !== 'prefix' && rowUsage(row) !== 'suffix')) return
    buildDirty.value = true
    const target = uniqueFieldRowByName(row.name)
    if (target) bindStructureRowToTarget(row, target)
    else row.structureTargetRowId = ''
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

  function applyReferenceSuggestion(row) {
    const suggestion = findReferenceSuggestion(row, fieldRows.value)
    if (!suggestion) return
    pushUndoSnapshot('改成引用')
    applyReferenceSuggestionToRow(row, suggestion)
    ElMessage.success(`已改为引用"${suggestion.target.name}"`)
  }

  function applyReferenceSuggestionToRow(row, suggestion) {
    const { target } = suggestion
    row.type = 'reference'
    row.name = row?.name && !isGeneratedFieldName(row.name) ? row.name : nextReferenceFieldName()
    row.label = row.name
    row.semanticKey = target.semanticKey || target.name
    row.groupName = target.groupName || ''
    row.required = false
    row.partyItems = []
    row.referenceSourceMode = 'field'
    row.referenceSourceField = target.name
    row.referenceSourceSemanticKey = ''
    row.referenceSourceIndex = suggestion.targetKind === 'party_item' ? (suggestion.sourceIndex ?? 0) : null
    row.referenceSourceKey = referenceSourceKey(
      row.referenceSourceMode,
      row.referenceSourceField,
      row.referenceSourceIndex,
    )
    if (row.referenceIncludePrefix) {
      for (const item of suggestion.prefixRows) {
        bindStructureRowToTarget(item, row)
        item.name = row.name
        item.label = '前缀'
      }
    }
    if (row.referenceIncludeSuffix) {
      for (const item of suggestion.suffixRows) {
        bindStructureRowToTarget(item, row)
        item.name = row.name
        item.label = '后缀'
      }
    }
    row.referenceHintSeen = true
  }

  function applyAllReferenceSuggestions() {
    const rows = findAllReferenceSuggestions(fieldRows.value)
    if (!rows.length) return
    pushUndoSnapshot('全部应用引用建议')
    for (const row of rows) {
      const suggestion = findReferenceSuggestion(row, fieldRows.value)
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
    for (const item of findSameFieldRows(row, fieldRows.value)) {
      if (!isMarkerType(item.type)) continue
      item.checkedText = row.checkedText
      item.uncheckedText = row.uncheckedText
    }
    ElMessage.success('已同步同组符号')
  }

  async function confirmDiscardBuildChanges() {
    if (!hasUnsavedBuildChanges.value || !fieldRows.value.length) return true
    try {
      await ElMessageBox.confirm('当前模板制作区有尚未保存的调整，切换或重新导入文档后这些修改将丢失，确定继续？', '未保存的修改', {
        confirmButtonText: '放弃修改并继续',
        cancelButtonText: '留在这里',
        type: 'warning',
      })
      return true
    } catch {
      return false
    }
  }

  async function selectSourceDocx(droppedPath = null) {
    let selected = typeof droppedPath === 'string' && droppedPath ? droppedPath : null
    if (!selected) {
      if (!(await confirmDiscardBuildChanges())) return
      selected = await open({
        multiple: false,
        filters: [{ name: 'Word 文档', extensions: ['docx', 'docm', 'doc'] }],
      })
      if (!selected) return
    } else if (!(await confirmDiscardBuildChanges())) {
      return
    }
    sourceDocx.value = selected
    templateName.value = cleanTemplateName(stripExtension(fileName(selected), /\.(docx|docm|doc)$/i))
    editingLibraryTemplatePath.value = ''
    await inspectSourceDocx()
  }

  async function inspectSourceDocx() {
    if (!sourceDocx.value) return
    const requestSeq = ++inspectSourceRequestSeq
    scanning.value = true
    undoStack.value = []
    buildDirty.value = false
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
    selectedRows.value = []
    clearPreviewSampleValues()
    fieldRows.value = normalizeFieldRows(
      autoMergeMarks(marks.value).map((mark, index) => markToRow(mark, index)),
      documentRuns.value,
    )
    if (!fieldRows.value.length) {
      ElMessage.warning('没有找到黄色高亮标记；可在左侧正文预览中直接划选文字设为字段')
    }
  }

  function groupSelectedRows() {
    const orderedRows = fieldRows.value.filter((row) => selectedRows.value.includes(row))
    const name = groupName.value.trim() || orderedRows[0]?.name?.trim()
    if (!name || !orderedRows.length) return
    pushUndoSnapshot('合并所选')
    const label = groupLabel.value.trim() || orderedRows.map((row) => row.text).join('')

    if (!isMarkerType(groupType.value)) {
      const firstIndex = fieldRows.value.findIndex((row) => row === orderedRows[0])
      const mergedRefs = orderedRows.flatMap(
        (row) => row.markRefs || [{ markId: row.markId, start: row.charStart, end: row.charEnd }],
      )
      const mergedSegments = orderedRows.flatMap((row) =>
        row.markSegments?.length ? row.markSegments : [{ markId: row.markId, text: row.text }],
      )
      const mergedRow = {
        ...orderedRows[0],
        rowId: `merged:${orderedRows.map((row) => row.rowId).join('+')}`,
        markId: orderedRows[0].markId,
        markRefs: mergedRefs,
        markSegments: mergedSegments,
        text: orderedRows.map((row) => row.text).join(''),
        context: orderedRows[0].context,
        type: groupType.value === 'party_list' ? 'text' : groupType.value,
        multiple: groupType.value === 'party_list' || orderedRows.some((row) => fieldIsMultiple(row)),
        groupName: orderedRows.find((row) => row.groupName)?.groupName || '',
        itemSeparator: orderedRows.find((row) => row.itemSeparator)?.itemSeparator || '',
        repeatPrefix: orderedRows.some((row) => row.repeatPrefix),
        repeatSuffix: orderedRows.some((row) => row.repeatSuffix),
        name,
        label: label || name,
        _nameManuallySet: true,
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
      row._nameManuallySet = true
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
    const labelMap = { prefix: '设为前缀', suffix: '设为后缀', ignore: '设为保留原文', delete_text: '设为删除文本' }
    pushUndoSnapshot(labelMap[usage] || '批量调整类型')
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
    undoStack.value = [...undoStack.value.slice(-19), { label, snapshot }]
    buildDirty.value = true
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
      const key = `${type}:${payload?.text || ''}:${payload?.refs?.map((r) => `${r.markId}:${r.start}:${r.end}`).join('|') || ''}`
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
          sourcePreviewSelectionPayload.value?.text ? '选区没有对应到 Word 文本，请重新划选正文内容' : '请先选中文字',
        )
        return
      }
      pushUndoSnapshot('从预览新增标记')
      const inferred = inferFieldFromText(selection.text, selection.context, false, fieldRows.value.length)
      const addedRow = createPreviewRow(selection, {
        type,
        text: selection.text,
        refs: selection.refs,
        inferred,
        rowKey: 'single',
      })
      fieldRows.value = normalizeFieldRows([...fieldRows.value, addedRow], documentRuns.value)
      previewFocusedRowId.value = addedRow.rowId
      sourcePreviewSelection.value = null
      sourcePreviewSelectionPayload.value = null
      window.getSelection()?.removeAllRanges()
      if ((rowUsage(addedRow) === 'prefix' || rowUsage(addedRow) === 'suffix') && !addedRow.name) {
        ElMessage.warning('已加入字段列表，请在右侧确认归属字段名')
      } else {
        ElMessage.success(type === 'delete_text' ? '已标记为删除文本' : '已加入字段列表')
      }
    } catch (err) {
      ElMessage.error(`添加失败：${err?.message || err}`)
      sourcePreviewSelection.value = null
      sourcePreviewSelectionPayload.value = null
    }
  }

  function createPreviewRow(selection, options) {
    const usageType = options.type
    const inferredField = options.inferred || inferFieldFromText(selection.text, selection.context, false, fieldRows.value.length)
    const isStructure = ['prefix', 'suffix', 'delete_text', 'ignore'].includes(usageType)
    const inferredMultiple = inferredField.type === 'party_list'
    const effectiveType = isStructure
      ? usageType
      : usageType || (inferredMultiple ? 'text' : inferredField.type) || 'text'
    const manualMeta = manualFieldMeta(selection.text, effectiveType, inferredField)
    const refs = options.refs || selection.refs
    const text = options.text ?? selection.text
    return {
      rowId: `preview:${Date.now()}:${fieldRows.value.length}:${options.rowKey || usageType}`,
      displayId: refs.map((r) => r.markId).join('+'),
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
      itemSeparator: '',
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
      options: [],
      selectOptions: [],
    }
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

  function onRowTypeChange(row, nextType) {
    if (nextType !== undefined && row.type !== nextType) {
      pushUndoSnapshot('修改字段类型')
      row.type = nextType
    }
    buildDirty.value = true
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
      row.name = row.name && !isGeneratedFieldName(row.name) ? row.name : nextReferenceFieldName()
      row.label = row.name
      if (!row.referenceSourceKey) row.referenceSourceKey = referenceSourceKey('auto', '', null)
      syncReferenceSourceFromKey(row)
    } else if (row.type === 'select') {
      if (!row.selectOptions) row.selectOptions = []
    }
    row.partyItems = fieldIsMultiple(row) ? splitPartyLabelText(row.text) : []
  }

  function addSelectOption(row) {
    if (!row.selectOptions) row.selectOptions = []
    row.selectOptions.push({ label: '', checkedText: '' })
    buildDirty.value = true
  }

  function openSplitDialog(row) {
    splitDialog.visible = true
    splitDialog.rowId = row.rowId
    splitDialog.sourceText = row.text
    splitDialog.partsText = row.text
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

    // Validate EVERY split part BEFORE pushing to undoStack (fixes F-04).
    let cursor = 0
    const computedSplit = []
    for (const [index, part] of parts.entries()) {
      const range = findPartCharRange(row.text, part, cursor)
      if (!range) {
        ElMessage.error(`在原文"${row.text}"中找不到片段：${part}`)
        return
      }
      const { start, end } = range
      cursor = end
      // Always use markRefsForTextRange so multi-run rows with `start: null` keep accurate coords.
      const refs = markRefsForTextRange(row, start, end)
      computedSplit.push({
        ...row,
        rowId: `${row.markId}:${start}:${end}:${index}`,
        text: part,
        label: part,
        name: `${row.name || '字段'}_${index + 1}`,
        markRefs: refs,
        charStart: start,
        charEnd: end,
        markSegments: markSegmentsFromRefs(refs, part),
        optionId: `${row.optionId || 'opt'}_${index + 1}`,
      })
    }

    pushUndoSnapshot('拆分字段')
    fieldRows.value.splice(rowIndex, 1, ...computedSplit)
    splitDialog.visible = false
    ElMessage.success(`已拆分为 ${computedSplit.length} 个片段`)
  }

  async function saveTemplate(overwrite = false) {
    if (saving.value) return
    const validationError = validateFieldRowsBeforeSave(fieldRows.value, marks.value)
    if (validationError) {
      ElMessage.warning(validationError)
      return
    }
    const fields = buildFields(fieldRows.value)
    if (!fields.length) {
      ElMessage.warning('请至少确认一个字段')
      return
    }
    const hasEditingLib = Boolean(editingLibraryTemplatePath.value)
    const isEditingExisting = overwrite && hasEditingLib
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
        return
      }
    }

    // F-02: When editing a library template, ALWAYS rebuild from that library template
    // (even on "另存为新模板"), never from a stale prior sourceDocx!
    const effectiveSource = hasEditingLib
      ? editingLibraryTemplatePath.value
      : sourceDocx.value || templatePath.value

    saving.value = true
    const result = await tauriCallSafe('save_docx_template_to_library', {
      args: {
        sourceDocx: effectiveSource,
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
    undoStack.value = []
    buildDirty.value = false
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
    const values = computeTemplateSeedValues(fieldRows.value)
    if (!Object.keys(values).length) return
    try {
      await ElMessageBox.confirm(
        '是否把当前模板中的标黄示例值存入这个模板的内部数据库？选择"否"则该模板的数据从空开始。',
        '保存模板数据',
        { confirmButtonText: '存入', cancelButtonText: '不存', type: 'info' },
      )
    } catch {
      return
    }
    const result = await tauriCallSafe('seed_template_history', { templatePath: path, values })
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '保存模板示例数据失败'))
      return
    }
    ElMessage.success('已存入模板初始数据')
  }

  function manifestToFieldRows(manifest) {
    const rows = []
    for (const field of manifest.fields || []) {
      if (field.type === 'checkbox' || field.type === 'radio_group' || field.type === 'checkbox_group') {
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
      } else if (field.type === 'delete_text') {
        // F-02: Check explicit `field.type === 'delete_text'`, never `name.startsWith('delete_')`!
        const refs = field.markRefs || []
        if (!refs.length) rows.push(createDeleteFieldRow(field, null, 0))
        else refs.forEach((r, i) => rows.push(createDeleteFieldRow(field, r, i)))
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

      const refRule = refs.find((r) => r.optionalRule)?.optionalRule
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
      return refs.map((r) => [r])
    }
    const groups = []
    const byParagraph = new Map()
    refs.forEach((r, index) => {
      const match = /-p(\d+)-r\d+$/.exec(r?.markId || '')
      const key = match ? `paragraph:${match[1]}` : `mark:${r.markId || index}`
      if (!byParagraph.has(key)) {
        const group = []
        byParagraph.set(key, group)
        groups.push(group)
      }
      byParagraph.get(key).push(r)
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
      itemSeparator: typeof field.itemSeparator === 'string' ? field.itemSeparator : '',
      repeatPrefix: Boolean(field.repeatPrefix),
      repeatSuffix: Boolean(field.repeatSuffix),
      dateFormat: field.type === 'date' ? field.dateFormat || 'iso' : '',
      _nameManuallySet: Boolean(field.name && field.label && field.name !== field.label),
      _fromManifestRef: true,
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
    if (!(await confirmDiscardBuildChanges())) return
    const requestSeq = ++editTemplateRequestSeq
    undoStack.value = []
    buildDirty.value = false
    const result = await tauriCallSafe('inspect_docsytpl', { path: item.path })
    if (requestSeq !== editTemplateRequestSeq) return
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '读取模板失败'))
      return
    }
    const manifest = result.data
    // F-02: Clear prior Word source & marks so Save-As never rebuilds from stale sourceDocx!
    sourceDocx.value = ''
    marks.value = []
    selectedRows.value = []
    templatePath.value = item.path
    templateManifest.value = manifest
    templateName.value = manifest.name || item.name || ''
    loadFilenameTokens(manifest)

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
    fieldRows.value = manifestToFieldRows(manifest)
    editingLibraryTemplatePath.value = item.path
    activeTab.value = 'build'
  }

  function exitLibraryEditMode() {
    editingLibraryTemplatePath.value = ''
    fieldRows.value = []
    documentText.value = ''
    documentRuns.value = []
    marks.value = []
    sourceDocx.value = ''
    templateName.value = ''
    undoStack.value = []
    buildDirty.value = false
  }

  function handleSelectionChange(filteredRows) {
    selectedRows.value = filteredRows
  }

  return {
    sourceDocx,
    templateName,
    marks,
    documentText,
    documentRuns,
    fieldRows,
    previewSampleValues,
    selectedRows,
    buildTabRef,
    scanning,
    saving,
    editingLibraryTemplatePath,
    groupName,
    groupLabel,
    groupType,
    splitDialog,
    showDocumentText,
    showTemplatePreview,
    undoStack,
    hasUnsavedBuildChanges,
    sourcePreviewSelectionPayload,
    previewFocusedRowId,
    templatePreview,
    rememberSourcePreviewSelection,
    selectSourceDocx,
    inspectSourceDocx,
    editTemplateFromLibrary,
    exitLibraryEditMode,
    groupSelectedRows,
    setSelectedRowsUsage,
    clearSelectedRows,
    handleSelectionChange,
    handleFieldTableWheel,
    openSplitDialog,
    applySplitDialog,
    onRowTypeChange,
    onFieldNameInput,
    onStructureTargetNameChange,
    applyReferenceSuggestion,
    applyAllReferenceSuggestions,
    syncMarkerSymbols,
    applyMarkerGroupMembers,
    addSelectOption,
    pushUndoSnapshot,
    undoLastAction,
    saveTemplate,
    focusPreviewRow,
    triggerPreviewSelectionAdd,
    setPreviewSampleValue,
    clearPreviewSampleValues,
  }
}
