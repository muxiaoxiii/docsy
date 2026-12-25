import { ref } from 'vue'
import { groupsFor } from '../../../shared/pdf-tools/composables/useEvidencePdfSession.js'

/**
 * Manages inline & global rule edit undo/redo stacks for EvidencePdfWorkbench.
 * Global rule snapshots remain undoable/redoable even if the file that was selected
 * when the edit occurred has since been removed from the list.
 */
export function useEvidenceEditHistory({
  overlayFiles,
  selectedOverlayFile,
  globalApplyEnabled,
  globalHeaderGroups,
  globalFooterTextGroups,
  globalPageNumberGroups,
  numberingDefaults,
  isWorkbenchBusy,
  cloneData,
}) {
  const editUndoStack = ref([])
  const editRedoStack = ref([])

  function pushEditUndo(snap) {
    editUndoStack.value.push(snap)
    if (editUndoStack.value.length > 30) editUndoStack.value.shift()
    editRedoStack.value = []
  }

  function recordHeaderGroupEdit({ before, after, headerChanges = [] }) {
    const file = selectedOverlayFile.value || overlayFiles.value[0]
    if (!file && !globalApplyEnabled.value) return
    pushEditUndo({
      type: 'group',
      filePath: file?.path || '',
      kind: 'header',
      groupId: before.id,
      global: globalApplyEnabled.value,
      oldGroup: cloneData(before),
      newGroup: cloneData(after),
      headerChanges,
    })
  }

  function undoEdit() {
    if (isWorkbenchBusy?.value) return false
    const snap = editUndoStack.value.pop()
    if (!snap) return false
    editRedoStack.value.push(snap)
    if (snap.type === 'evidence-start') {
      restoreEvidenceStartEdit(snap, false)
      return true
    }
    if (snap.type === 'global-apply') {
      if (globalApplyEnabled.value === snap.newValue) globalApplyEnabled.value = snap.oldValue
      return true
    }
    const file = overlayFiles.value.find((f) => f.path === snap.filePath) || null
    if (snap.type === 'group') {
      if (!file && !snap.global) return true
      restoreContentGroupEdit(file, snap, false)
    } else if (snap.type === 'element') {
      if (!file) return true
      const el = (file.existingElements || []).find((e) => e.id === snap.elementId)
      if (el) {
        el.editedText = snap.oldValue
        el.decision = snap.oldDecision
        syncLegacyField(file, snap.kind, el)
      }
    }
    overlayFiles.value = [...overlayFiles.value]
    return true
  }

  function redoEdit() {
    if (isWorkbenchBusy?.value) return false
    const snap = editRedoStack.value.pop()
    if (!snap) return false
    editUndoStack.value.push(snap)
    if (snap.type === 'evidence-start') {
      restoreEvidenceStartEdit(snap, true)
      return true
    }
    if (snap.type === 'global-apply') {
      if (globalApplyEnabled.value === snap.oldValue) globalApplyEnabled.value = snap.newValue
      return true
    }
    const file = overlayFiles.value.find((f) => f.path === snap.filePath) || null
    if (snap.type === 'group') {
      if (!file && !snap.global) return true
      restoreContentGroupEdit(file, snap, true)
    } else if (snap.type === 'element') {
      if (!file) return true
      const el = (file.existingElements || []).find((e) => e.id === snap.elementId)
      if (el) {
        el.editedText = snap.newValue
        el.decision = snap.newDecision
        syncLegacyField(file, snap.kind, el)
      }
    }
    overlayFiles.value = [...overlayFiles.value]
    return true
  }

  function restoreEvidenceStartEdit(snapshot, redo) {
    const expected = redo ? snapshot.oldValue : snapshot.newValue
    if (Number(numberingDefaults.value.evidenceStart) === expected)
      numberingDefaults.value.evidenceStart = redo ? snapshot.newValue : snapshot.oldValue
    for (const change of snapshot.changes) {
      const file = overlayFiles.value.find((item) => item.path === change.filePath) || null
      if (file || change.global) restoreContentGroupEdit(file, change, redo)
    }
    restoreHeaderValues(snapshot.headerChanges, redo)
  }

  function restoreHeaderValues(changes = [], redo) {
    for (const change of changes) {
      const file = overlayFiles.value.find((item) => item.path === change.path)
      const expected = redo ? change.before : change.after
      if (file && file.header === expected) file.header = redo ? change.after : change.before
    }
  }

  function restoreContentGroupEdit(file, snapshot, redo) {
    const groups = snapshot.global
      ? { header: globalHeaderGroups, footerText: globalFooterTextGroups, pageNumber: globalPageNumberGroups }[
          snapshot.kind
        ].value
      : groupsFor(file, snapshot.kind)
    const group = groups.find((item) => item.id === snapshot.groupId)
    if (!group) return
    const state = redo ? snapshot.newGroup : snapshot.oldGroup
    const expected = redo ? snapshot.oldGroup : snapshot.newGroup
    const equal = (a, b) => JSON.stringify(a) === JSON.stringify(b)
    if (state && expected) {
      for (const key of new Set([...Object.keys(state), ...Object.keys(expected)])) {
        if (['fileHeaderOverrides', 'fileFooterOverrides', 'filePageNumberOverrides'].includes(key)) {
          const oldMap = expected[key] || {},
            newMap = state[key] || {},
            current = { ...(group[key] || {}) }
          for (const id of new Set([...Object.keys(oldMap), ...Object.keys(newMap)])) {
            if (equal(oldMap[id], newMap[id]) || !equal(current[id], oldMap[id])) continue
            if (Object.hasOwn(newMap, id)) current[id] = newMap[id]
            else delete current[id]
          }
          if (Object.keys(current).length || Object.hasOwn(state, key)) group[key] = current
          else delete group[key]
        } else if (!equal(state[key], expected[key]) && equal(group[key], expected[key])) {
          if (Object.hasOwn(state, key)) group[key] = cloneData(state[key])
          else delete group[key]
        }
      }
    } else group[snapshot.kind === 'pageNumber' ? 'template' : 'text'] = redo ? snapshot.newValue : snapshot.oldValue
    if (file && snapshot.kind === 'header' && Object.hasOwn(snapshot, 'oldHeader')) {
      const expectedHeader = redo ? snapshot.oldHeader : snapshot.newHeader
      if (equal(file.header, expectedHeader)) file.header = redo ? snapshot.newHeader : snapshot.oldHeader
    }
    restoreHeaderValues(snapshot.headerChanges, redo)
  }

  function syncLegacyField(file, kind, el) {
    if (kind === 'header') {
      file.existingHeaderText = el.editedText
      file.existingHeaderEdited = el.decision === 'edit'
      if (el.source !== 'artifact') file.convertPlainHeader = el.decision === 'edit'
    } else if (kind === 'footerText') {
      file.existingFooterText = el.editedText
      file.existingFooterEdited = el.decision === 'edit'
      if (el.source !== 'artifact') file.convertPlainFooter = el.decision === 'edit'
    } else {
      file.existingPageNumberText = el.editedText
      file.existingPageNumberEdited = el.decision === 'edit'
      if (el.source !== 'artifact') file.convertPlainPageNumber = el.decision === 'edit'
    }
  }

  return {
    editUndoStack,
    editRedoStack,
    pushEditUndo,
    recordHeaderGroupEdit,
    undoEdit,
    redoEdit,
    restoreEvidenceStartEdit,
    restoreHeaderValues,
    restoreContentGroupEdit,
    syncLegacyField,
  }
}
