import { defineStore } from 'pinia'
import { ref } from 'vue'
import { createFileTransfer, FILE_TRANSFER_TARGETS, transferTargets } from '../core/fileTransfers.js'

const TRANSFER_KEY = 'docsy.workspace.media-transfer'
const FRAME_DRAFT_KEY = 'docsy.workspace.frame-selection-draft'
const FILE_TRANSFER_KEY = 'docsy.workspace.file-transfer'

function readSessionValue(key) {
  if (typeof window === 'undefined') return null
  try {
    return JSON.parse(window.sessionStorage.getItem(key) || 'null')
  } catch {
    return null
  }
}

function safeRemoveSession(key) {
  if (typeof window === 'undefined') return
  try {
    window.sessionStorage.removeItem(key)
  } catch {
    /* Storage may be unavailable. */
  }
}

function safeSetSession(key, value) {
  if (typeof window === 'undefined') return false
  try {
    window.sessionStorage.setItem(key, value)
    return true
  } catch {
    safeRemoveSession(key)
    return false
  }
}

export const useWorkspaceStore = defineStore('workspace', () => {
  const transferValue = readSessionValue(TRANSFER_KEY)
  const draftValue = readSessionValue(FRAME_DRAFT_KEY)
  const mediaTransfer = ref(Array.isArray(transferValue?.paths) && transferValue.paths.length ? transferValue : null)
  const frameSelectionDraft = ref(Array.isArray(draftValue?.items) && draftValue.items.length ? draftValue : null)
  const savedTransfer = readSessionValue(FILE_TRANSFER_KEY)
  const fileTransfer = ref(
    typeof savedTransfer?.id === 'string' &&
      Array.isArray(savedTransfer.paths) &&
      savedTransfer.paths.every((p) => typeof p === 'string' && p.trim() && !p.includes('\0')) &&
      transferTargets(savedTransfer.paths).some((t) => t.id === savedTransfer.target)
      ? savedTransfer
      : null,
  )
  function sendFiles(paths, target, source = '', metadataByPath = null, { replace = false } = {}) {
    let transfer = createFileTransfer(paths, target, source, metadataByPath)
    const existing = fileTransfer.value
    if (
      !replace &&
      existing &&
      existing.target === target &&
      !FILE_TRANSFER_TARGETS.find((t) => t.id === target)?.single
    ) {
      const mergedPaths = [...new Set([...(existing.paths || []), ...transfer.paths])]
      const mergedMeta =
        existing.metadataByPath || transfer.metadataByPath
          ? { ...(existing.metadataByPath || {}), ...(transfer.metadataByPath || {}) }
          : null
      transfer = {
        ...transfer,
        paths: mergedPaths,
        metadataByPath: mergedMeta,
      }
    }
    fileTransfer.value = transfer
    safeSetSession(FILE_TRANSFER_KEY, JSON.stringify(transfer))
    return transfer
  }
  function clearFileTransfer(id) {
    if (fileTransfer.value?.id !== id) return
    fileTransfer.value = null
    safeRemoveSession(FILE_TRANSFER_KEY)
  }
  function acknowledgeFileTransfer(id, consumedPaths = []) {
    const current = fileTransfer.value
    if (!current) return
    if (current.id === id) {
      clearFileTransfer(id)
      return
    }
    const consumed = new Set(consumedPaths || [])
    if (!consumed.size) return
    const remaining = (current.paths || []).filter((p) => !consumed.has(p))
    if (!remaining.length) {
      fileTransfer.value = null
      safeRemoveSession(FILE_TRANSFER_KEY)
      return
    }
    if (remaining.length === current.paths.length) return
    const remainingMeta = current.metadataByPath
      ? Object.fromEntries(Object.entries(current.metadataByPath).filter(([k]) => !consumed.has(k)))
      : null
    const next = {
      ...current,
      paths: remaining,
      metadataByPath: remainingMeta && Object.keys(remainingMeta).length ? remainingMeta : null,
    }
    fileTransfer.value = next
    safeSetSession(FILE_TRANSFER_KEY, JSON.stringify(next))
  }

  function sendImagesToLayout(paths, sourceSessionId = null, context = {}) {
    const normalized = [...new Set((paths || []).filter(Boolean))]
    mediaTransfer.value = normalized.length
      ? {
          paths: normalized,
          sourceSessionId,
          sourceKind: context.sourceKind || 'images',
          sourceLabel: context.sourceLabel || '',
          sourceStem: context.sourceStem || '',
          selection: Array.isArray(context.selection)
            ? context.selection
                .filter((item) => item?.path)
                .map((item) => ({
                  path: item.path,
                  decision: item.decision || 'review',
                  reason: item.reason || '',
                }))
            : [],
          createdAt: new Date().toISOString(),
        }
      : null
    if (mediaTransfer.value) {
      safeSetSession(TRANSFER_KEY, JSON.stringify(mediaTransfer.value))
    } else {
      safeRemoveSession(TRANSFER_KEY)
    }
  }

  function clearMediaTransfer() {
    mediaTransfer.value = null
    safeRemoveSession(TRANSFER_KEY)
  }

  function setFrameSelectionDraft(draft) {
    frameSelectionDraft.value = Array.isArray(draft?.items) && draft.items.length ? draft : null
    if (typeof window === 'undefined') return

    const trySave = () => {
      const serialized = frameSelectionDraft.value ? JSON.stringify(frameSelectionDraft.value) : ''
      if (serialized && serialized.length <= 3_000_000) {
        window.sessionStorage.setItem(FRAME_DRAFT_KEY, serialized)
      } else {
        safeRemoveSession(FRAME_DRAFT_KEY)
      }
    }

    try {
      trySave()
    } catch (e) {
      console.warn('存储草稿失败，清理旧草稿后重试', e)
      safeRemoveSession(FRAME_DRAFT_KEY)
      try {
        trySave()
      } catch (e2) {
        console.warn('清理后存储仍失败', e2)
        safeRemoveSession(FRAME_DRAFT_KEY)
      }
    }
  }

  function clearFrameSelectionDraft() {
    setFrameSelectionDraft(null)
  }

  return {
    fileTransfer,
    sendFiles,
    clearFileTransfer,
    acknowledgeFileTransfer,
    mediaTransfer,
    frameSelectionDraft,
    sendImagesToLayout,
    clearMediaTransfer,
    setFrameSelectionDraft,
    clearFrameSelectionDraft,
  }
})
