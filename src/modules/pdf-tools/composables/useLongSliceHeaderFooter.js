import { computed, ref } from 'vue'
import { pageNumberPresets, templateForTotal, usesPageTotal } from '../../../shared/pdf-tools/pageNumberFormats.js'
import {
  PAGE_NUMBER_STYLES,
  renderPageNumberTemplate,
} from '../../../shared/pdf-tools/composables/pdfPageNumberRules.js'

export const LONG_SLICE_PLACEHOLDERS = ['{filename}', '{title}', '{url}', '{date}']

export function formatCaptureDateOnly(rawDate) {
  if (!rawDate) return ''
  const parsed = new Date(rawDate)
  if (Number.isNaN(parsed.getTime())) return ''
  const y = parsed.getFullYear()
  const m = String(parsed.getMonth() + 1).padStart(2, '0')
  const d = String(parsed.getDate()).padStart(2, '0')
  return `${y}-${m}-${d}`
}

export function useLongSliceHeaderFooter({ files, selectedItem, onConfigChange }) {
  const headerEnabled = ref(false)
  const headerTitle = ref('')
  const headerDate = ref(true)
  const headerDatePrefix = ref(true)
  const customDate = ref('')
  const footerEnabled = ref(true)
  const footerNumberStyle = ref('第{page}页 / 共{total}页')
  const footerDigitStyle = ref('arabic')
  const footerText = ref('')
  const lastTemplateWithTotal = ref('第{page}页 / 共{total}页')

  const batchHeaderDialogVisible = ref(false)
  const batchHeaderRows = ref([])

  function snapshotGlobal() {
    return {
      headerEnabled: Boolean(headerEnabled.value),
      headerTitle: headerTitle.value || '',
      headerDate: Boolean(headerDate.value),
      headerDatePrefix: Boolean(headerDatePrefix.value),
      customDate: customDate.value || '',
      footerEnabled: Boolean(footerEnabled.value),
      footerPageNumberStyle: footerNumberStyle.value,
      footerDigitStyle: footerDigitStyle.value,
      footerText: footerText.value || '',
    }
  }

  function makeScopedField(prop, globalRef) {
    return computed({
      get: () => {
        const ov = selectedItem.value?.overrides
        if (ov && prop in ov) return ov[prop]
        return globalRef.value
      },
      set: (val) => {
        const ov = selectedItem.value?.overrides
        if (ov) ov[prop] = val
        else globalRef.value = val
      },
    })
  }

  const activeHeaderEnabled = makeScopedField('headerEnabled', headerEnabled)
  const activeHeaderTitle = makeScopedField('headerTitle', headerTitle)
  const activeHeaderDate = makeScopedField('headerDate', headerDate)
  const activeHeaderDatePrefix = makeScopedField('headerDatePrefix', headerDatePrefix)
  const activeCustomDate = makeScopedField('customDate', customDate)
  const activeFooterEnabled = makeScopedField('footerEnabled', footerEnabled)
  const activeFooterNumberStyle = makeScopedField('footerPageNumberStyle', footerNumberStyle)
  const activeFooterDigitStyle = makeScopedField('footerDigitStyle', footerDigitStyle)
  const activeFooterText = makeScopedField('footerText', footerText)

  // Always stays synchronized with the currently active (global or per-file) footer template.
  const footerShowTotal = computed({
    get: () => usesPageTotal(activeFooterNumberStyle.value),
    set: (showTotal) => {
      const current = activeFooterNumberStyle.value
      if (!showTotal && usesPageTotal(current)) {
        lastTemplateWithTotal.value = current
      }
      const next = templateForTotal(current, Boolean(showTotal), lastTemplateWithTotal.value)
      activeFooterNumberStyle.value = next
      if (showTotal && usesPageTotal(next)) {
        lastTemplateWithTotal.value = next
      }
    },
  })

  const footerPresets = computed(() => pageNumberPresets(footerShowTotal.value))

  const footerPresetOptions = computed(() => {
    const base = footerPresets.value.map((preset) => ({
      ...preset,
      label: `${preset.label}：${renderPageNumberTemplate(preset.value, 1, 5, activeFooterDigitStyle.value)}`,
    }))
    const current = activeFooterNumberStyle.value
    if (current && !base.some((p) => p.value === current)) {
      base.unshift({
        value: current,
        label: `自定义：${renderPageNumberTemplate(current, 1, 5, activeFooterDigitStyle.value)}`,
      })
    }
    return base
  })

  const allFooterPresetOptions = computed(() => {
    const seen = new Set()
    const combined = [...pageNumberPresets(true), ...pageNumberPresets(false)]
    return combined
      .filter((preset) => {
        if (seen.has(preset.value)) return false
        seen.add(preset.value)
        return true
      })
      .map((preset) => ({
        ...preset,
        label: `${preset.label}：${renderPageNumberTemplate(preset.value, 1, 5, activeFooterDigitStyle.value)}`,
      }))
  })

  const footerPreview = computed(() =>
    renderPageNumberTemplate(activeFooterNumberStyle.value, 1, 5, activeFooterDigitStyle.value),
  )

  const headerScope = computed({
    get: () => (selectedItem.value?.overrides ? 'file' : 'global'),
    set: (mode) => {
      const item = selectedItem.value
      if (!item) return
      if (mode === 'file') {
        if (!item.overrides) item.overrides = snapshotGlobal()
      } else {
        item.overrides = null
      }
      onConfigChange?.()
    },
  })

  function resetSelectedOverrides() {
    if (!selectedItem.value) return
    selectedItem.value.overrides = null
    onConfigChange?.()
  }

  function appendPlaceholder(token, target = 'header') {
    if (target === 'header') {
      const cur = activeHeaderTitle.value || ''
      activeHeaderTitle.value = cur ? `${cur} ${token}` : token
    } else {
      const cur = activeFooterText.value || ''
      activeFooterText.value = cur ? `${cur} ${token}` : token
    }
    onConfigChange?.()
  }

  function onFooterShowTotalChange() {
    onConfigChange?.()
  }

  function createCaptureOverridesFromMeta(meta) {
    if (!meta) return null
    const title = String(meta.title || '').trim()
    const url = String(meta.url || '').trim()
    const formattedDate = formatCaptureDateOnly(meta.capturedAt || meta.captured_at)
    if (!title && !url && !formattedDate) return null
    return {
      ...snapshotGlobal(),
      headerEnabled: true,
      headerTitle: title || url || '{filename}',
      headerDate: true,
      customDate: formattedDate,
      footerText: url && title ? url : '',
    }
  }

  function openBatchHeaderDialog() {
    const globalSnap = snapshotGlobal()
    batchHeaderRows.value = files.value.map((item) => {
      const ov = item.overrides || null
      return {
        path: item.path,
        name: item.name,
        customized: Boolean(ov),
        headerEnabled: ov?.headerEnabled ?? globalSnap.headerEnabled,
        headerTitle: ov?.headerTitle ?? globalSnap.headerTitle,
        headerDate: ov?.headerDate ?? globalSnap.headerDate,
        headerDatePrefix: ov?.headerDatePrefix ?? globalSnap.headerDatePrefix,
        customDate: ov?.customDate ?? globalSnap.customDate,
        footerEnabled: ov?.footerEnabled ?? globalSnap.footerEnabled,
        footerText: ov?.footerText ?? globalSnap.footerText,
        footerPageNumberStyle: ov?.footerPageNumberStyle ?? globalSnap.footerPageNumberStyle,
        footerDigitStyle: ov?.footerDigitStyle ?? globalSnap.footerDigitStyle,
        captureMeta: item.captureMeta || null,
      }
    })
    batchHeaderDialogVisible.value = true
  }

  function applyBatchHeaderRows(rows) {
    const rowMap = new Map((rows || batchHeaderRows.value).map((r) => [r.path, r]))
    const base = snapshotGlobal()
    for (const item of files.value) {
      const row = rowMap.get(item.path)
      if (!row) continue
      if (row.customized) {
        item.overrides = {
          ...(item.overrides || base),
          headerEnabled: Boolean(row.headerEnabled),
          headerTitle: row.headerTitle || '',
          headerDate: Boolean(row.headerDate),
          headerDatePrefix: Boolean(row.headerDatePrefix),
          customDate: row.customDate || '',
          footerEnabled: Boolean(row.footerEnabled),
          footerText: row.footerText || '',
          footerPageNumberStyle: row.footerPageNumberStyle || base.footerPageNumberStyle,
          footerDigitStyle: row.footerDigitStyle || base.footerDigitStyle,
        }
      } else {
        item.overrides = null
      }
    }
    batchHeaderDialogVisible.value = false
    onConfigChange?.()
  }

  function resolveEffectiveHeaderFooter(item) {
    const ov = item?.overrides || null
    return {
      headerEnabled: Boolean(ov?.headerEnabled ?? headerEnabled.value),
      headerTitle: String(ov?.headerTitle ?? headerTitle.value ?? '').trim() || null,
      headerDate: Boolean(ov?.headerDate ?? headerDate.value),
      headerDatePrefix: Boolean(ov?.headerDatePrefix ?? headerDatePrefix.value),
      customDate: String(ov?.customDate ?? customDate.value ?? '').trim() || null,
      footerEnabled: Boolean(ov?.footerEnabled ?? footerEnabled.value),
      footerPageNumberStyle: ov?.footerPageNumberStyle || footerNumberStyle.value,
      footerDigitStyle: ov?.footerDigitStyle || footerDigitStyle.value,
      footerText: String(ov?.footerText ?? footerText.value ?? '').trim() || null,
    }
  }

  return {
    PAGE_NUMBER_STYLES,
    LONG_SLICE_PLACEHOLDERS,
    headerEnabled,
    headerTitle,
    headerDate,
    headerDatePrefix,
    customDate,
    footerEnabled,
    footerShowTotal,
    footerNumberStyle,
    footerDigitStyle,
    footerText,
    footerPresets,
    footerPresetOptions,
    allFooterPresetOptions,
    footerPreview,
    headerScope,
    activeHeaderEnabled,
    activeHeaderTitle,
    activeHeaderDate,
    activeHeaderDatePrefix,
    activeCustomDate,
    activeFooterEnabled,
    activeFooterNumberStyle,
    activeFooterDigitStyle,
    activeFooterText,
    batchHeaderDialogVisible,
    batchHeaderRows,
    snapshotGlobal,
    resetSelectedOverrides,
    appendPlaceholder,
    onFooterShowTotalChange,
    createCaptureOverridesFromMeta,
    openBatchHeaderDialog,
    applyBatchHeaderRows,
    resolveEffectiveHeaderFooter,
  }
}
