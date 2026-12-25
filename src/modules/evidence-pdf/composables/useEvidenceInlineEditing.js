import { ref } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { filenameHeaderKey } from '../../../shared/pdf-tools/composables/filenameHeader.js'
import {
  createDefaultFooterTextGroup,
  createDefaultHeaderGroup,
  createDefaultPageNumberGroup,
  groupsFor,
  selectedGroupFor,
} from '../../../shared/pdf-tools/composables/useEvidencePdfSession.js'

/**
 * Manages inline content-row editing (header/footer/pageNumber new & existing rows)
 * in the Evidence PDF Workbench main table and expanded subtable.
 */
export function useEvidenceInlineEditing({
  overlayFiles,
  overlayRows,
  globalApplyEnabled,
  globalHeaderGroups,
  globalFooterTextGroups,
  globalPageNumberGroups,
  isWorkbenchBusy,
  contentRowsForFile,
  contentGroupCount,
  removeGroupFromFile,
  syncLegacyExistingElementState,
  fileExistingStatus,
  pushEditUndo,
  refreshPreview,
  cloneData,
}) {
  const editingContentRowId = ref('')
  const editingContentRowValue = ref('')

  function clearContentRowEdit() {
    editingContentRowId.value = ''
    editingContentRowValue.value = ''
  }

  function cancelContentRowEdit() {
    clearContentRowEdit()
  }

  function startContentRowEdit(row, cr) {
    if (isWorkbenchBusy.value) return
    clearContentRowEdit()
    editingContentRowId.value = `${row.path}|${cr.id}`
    if (cr.source === 'existing') {
      editingContentRowValue.value = cr.element?.editedText || cr.element?.detectedText || ''
    } else if (cr.kind === 'pageNumber') {
      editingContentRowValue.value =
        cr.group?.filePageNumberOverrides?.[filenameHeaderKey(row)] ?? cr.group?.template ?? '{page}/{total}'
    } else {
      editingContentRowValue.value = cr.text || ''
    }
  }

  function finishMainColumnContentEdit(row, { commitExisting = false } = {}) {
    const rowPrefix = `${row.path}|`
    if (!editingContentRowId.value.startsWith(rowPrefix)) return
    const crId = editingContentRowId.value.slice(rowPrefix.length)
    const index = overlayRows.value.findIndex((item) => item.path === row.path)
    const rows = contentRowsForFile(row, index)
    const cr = rows.find((r) => r.id === crId)
    if (cr && cr.source === 'existing' && !commitExisting) {
      // Blur on an existing row discards the edit; Enter passes commitExisting=true.
      clearContentRowEdit()
    } else if (cr) {
      finishContentRowEdit(row, cr)
    } else {
      clearContentRowEdit()
    }
  }

  function finishContentRowEdit(row, cr) {
    const value = String(editingContentRowValue.value ?? '').trim()
    if (cr.source === 'new') {
      finishNewContentRowEdit(row, cr, value)
    } else {
      finishExistingContentRowEdit(row, cr, value)
    }
    clearContentRowEdit()
    refreshPreview()
  }

  function finishNewContentRowEdit(row, cr, value) {
    if (cr.kind === 'header' && !String(value || '').trim()) {
      ElMessage.warning('页眉不能为空，请输入文字或关闭页眉')
      return
    }
    const currentGroups = globalApplyEnabled.value
      ? { header: globalHeaderGroups, footerText: globalFooterTextGroups, pageNumber: globalPageNumberGroups }[cr.kind]
          .value
      : groupsFor(row, cr.kind)
    if (cr.group?.id && !currentGroups.some((item) => item.id === cr.group.id)) {
      ElMessage.warning('该规则已变化，请重新选择后编辑')
      return
    }
    let group =
      currentGroups.find((item) => item.id === cr.group?.id) || selectedGroupFor(row, cr.kind) || currentGroups[0]
    if (!group) {
      if (cr.kind === 'header') {
        group = createDefaultHeaderGroup()
        row.headerGroups = [group]
        row.selectedHeaderGroupId = group.id
      } else if (cr.kind === 'footerText') {
        group = createDefaultFooterTextGroup()
        row.footerTextGroups = [group]
        row.selectedFooterTextGroupId = group.id
      } else {
        group = createDefaultPageNumberGroup()
        row.pageNumberGroups = [group]
        row.selectedPageNumberGroupId = group.id
      }
    }
    const oldValue =
      cr.kind === 'header' ? cr.text : cr.kind === 'pageNumber' ? group.template || '{page}/{total}' : group.text || ''
    const oldGroup = cloneData(group)
    const oldHeader = row.header
    if (cr.kind === 'header') {
      group.fileHeaderOverrides = { ...(group.fileHeaderOverrides || {}), [filenameHeaderKey(row)]: value }
    } else if (cr.kind === 'footerText') {
      group.fileFooterOverrides = { ...(group.fileFooterOverrides || {}), [filenameHeaderKey(row)]: value }
    } else if (cr.kind === 'pageNumber') {
      if (!value.includes('{page}') && !value.includes('{range}')) {
        ElMessage.warning('页码模板必须包含 {page} 或 {range} 占位符')
        return
      }
      group.filePageNumberOverrides = { ...(group.filePageNumberOverrides || {}), [filenameHeaderKey(row)]: value }
    }
    pushEditUndo({
      type: 'group',
      filePath: row.path,
      kind: cr.kind,
      groupId: group.id,
      global: globalApplyEnabled.value,
      oldGroup,
      newGroup: cloneData(group),
      oldHeader,
      newHeader: row.header,
      oldValue,
      newValue: value,
    })
    overlayFiles.value = [...overlayFiles.value]
  }

  function finishExistingContentRowEdit(row, cr, value) {
    const element = cr.element
    if (!element) return
    const original = element.detectedText || ''
    const oldDecision = element.decision
    const oldEditedText = element.editedText || element.detectedText || ''
    if (!value) {
      element.decision = 'delete'
      element.editedText = ''
    } else if (value !== original) {
      element.decision = 'edit'
      element.editedText = value
      if (cr.kind === 'header') {
        row.existingHeaderText = value
        row.existingHeaderEdited = true
        if (element.source !== 'artifact') row.convertPlainHeader = true
      } else if (cr.kind === 'footerText') {
        row.existingFooterText = value
        row.existingFooterEdited = true
        if (element.source !== 'artifact') row.convertPlainFooter = true
      } else {
        row.existingPageNumberText = value
        row.existingPageNumberEdited = true
        if (element.source !== 'artifact') row.convertPlainPageNumber = true
      }
    } else {
      element.decision = 'keep'
      element.editedText = original
    }
    syncLegacyExistingElementState(row)
    const status = fileExistingStatus(row)
    row.statusText = status.text
    row.statusType = status.type
    const newDecision = element.decision
    const newEditedText = element.editedText || element.detectedText || ''
    if (newDecision !== oldDecision || newEditedText !== oldEditedText) {
      pushEditUndo({
        type: 'element',
        filePath: row.path,
        kind: cr.kind,
        elementId: element.id,
        oldDecision,
        oldValue: oldEditedText,
        newDecision,
        newValue: newEditedText,
      })
    }
    overlayFiles.value = [...overlayFiles.value]
  }

  function cancelExistingDecision(row, cr) {
    if (isWorkbenchBusy.value) return
    const element = cr.element
    if (!element) return
    element.decision = 'keep'
    element.editedText = element.detectedText
    syncLegacyExistingElementState(row)
    const status = fileExistingStatus(row)
    row.statusText = status.text
    row.statusType = status.type
    refreshPreview()
    overlayFiles.value = [...overlayFiles.value]
  }

  async function removeContentRowNew(row, cr) {
    if (isWorkbenchBusy.value) return
    if (!cr.group || contentGroupCount(row, cr.kind) <= 1) return
    if (globalApplyEnabled.value) {
      try {
        await ElMessageBox.confirm('这是一条全局规则，删除后会影响全部证据。是否继续？', '删除全局规则', {
          confirmButtonText: '删除规则',
          cancelButtonText: '取消',
          type: 'warning',
        })
      } catch {
        return
      }
      if (isWorkbenchBusy.value) return
    }
    removeGroupFromFile(row, cr.kind, cr.group.id)
  }

  async function removeContentRowExisting(row, cr) {
    if (isWorkbenchBusy.value) return
    const element = cr.element
    if (!element) return
    try {
      await ElMessageBox.confirm('确认删除该条已检测到的内容？', '删除确认', {
        confirmButtonText: '删除',
        cancelButtonText: '取消',
        type: 'warning',
      })
    } catch {
      return
    }
    if (isWorkbenchBusy.value) return
    element.decision = 'delete'
    syncLegacyExistingElementState(row)
    const status = fileExistingStatus(row)
    row.statusText = status.text
    row.statusType = status.type
    refreshPreview()
  }

  return {
    editingContentRowId,
    editingContentRowValue,
    clearContentRowEdit,
    cancelContentRowEdit,
    startContentRowEdit,
    finishMainColumnContentEdit,
    finishContentRowEdit,
    finishNewContentRowEdit,
    finishExistingContentRowEdit,
    cancelExistingDecision,
    removeContentRowNew,
    removeContentRowExisting,
  }
}
