/**
 * Composable for the Template Fill & Render (填写模板) workflow:
 * - Form values, reference resolution, structure overrides, type overrides
 * - Bidirectional live fill preview (immutable `fillSourceRuns` + backend OOXML verify)
 * - Smart field autocomplete (history + semantic + public legal dictionaries + associations)
 * - Rendering & saving output Word document
 */
import { computed, getCurrentInstance, onUnmounted, reactive, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import { save } from '@tauri-apps/plugin-dialog'
import { fileName, parentDir, stripExtension } from '../../../core/filePath.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import { tauriCallSafe, userFacingError } from '../../../core/tauriBridge.js'
import {
  normalizeSuggestionSearchText,
  PUBLIC_CAUSE_ACTIONS,
  PUBLIC_COURT_NAMES,
  PUBLIC_LITIGATION_STAGES,
} from '../rules/publicRules.js'
import {
  charLength,
  displayPartyValue,
  ensureExtension,
  fieldFormKey,
  fieldIsMultiple,
  fieldUsesRepeatablePrefix,
  fieldUsesRepeatableSuffix,
  filenamePreviewText,
  formatDateValue,
  inputValueForField,
  isEmptyValue,
  isRenderableField,
  optionalRulePrefix,
  optionalRuleSuffix,
  parsePartyItem,
  parseReferenceSourceKey,
  partyItemsToValues,
  referenceSelectionFor,
  referenceSourceKey,
  resolveReferenceValueFromSource,
  structureOverrideKey,
  todayText,
} from './fieldRowUtils.js'

const PUBLIC_DATA_REGISTRY = new Map([
  ['法院', () => PUBLIC_COURT_NAMES],
  ['案由', () => PUBLIC_CAUSE_ACTIONS],
  ['诉讼阶段', () => PUBLIC_LITIGATION_STAGES],
])

export function useTemplateFill({
  templatePath,
  templateManifest,
  filenameTokens,
  itemSeparatorSetting,
  batchProcessing,
  loadTemplateHistoryRuns,
  undoStack,
  loadFilenameTokens,
}) {
  const fieldSearch = ref('')
  const onlyUnfilledRequired = ref(false)
  const formValues = reactive({})
  const referenceSelections = reactive({})
  const structureOverrides = reactive({})
  const typeOverrides = reactive({})
  const activeFillFieldKey = ref('')

  const rendering = ref(false)
  const renderedOutputPath = ref('')
  const historyContext = ref({
    lastValues: {},
    fieldSuggestions: {},
    semanticSuggestions: {},
    associationSuggestions: {},
  })

  // Separate immutable source runs (containing {{tag}} placeholders) from rendered runs
  // so local instant preview & clickable field overlays keep working on EVERY keystroke!
  const fillSourceRuns = ref([])
  const fillDocumentRuns = ref([])
  const fillPreviewVisible = ref(false)
  const fillPreviewLoading = ref(false)
  const fillPreviewError = ref('')
  const fillPreviewOverlays = ref([])
  const fillPreviewText = ref('')

  let historyRefreshTimer = null
  let fillPreviewTimer = null
  let cachedFieldSuggestions = null
  let cachedSemanticSuggestions = null
  let templateOpenRequestSeq = 0
  let historyContextRequestSeq = 0
  let fillPreviewRequestSeq = 0

  if (getCurrentInstance()) {
    onUnmounted(() => {
      if (historyRefreshTimer) window.clearTimeout(historyRefreshTimer)
      if (fillPreviewTimer) window.clearTimeout(fillPreviewTimer)
    })
  }

  const renderableTemplateFields = computed(() => {
    const rawFields = (templateManifest.value?.fields || []).filter(isRenderableField)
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
        refs.forEach((r, i) => {
          const [p, rn] = markIdPosition(r.markId)
          entries.push({
            ...field,
            posIndex: i,
            editable: i === 0,
            isReference: false,
            isDuplicate: false,
            _entryMarkId: r.markId,
            _entryP: p,
            _entryR: rn,
          })
        })
      } else {
        const [p, rn] = markIdPosition(refs[0]?.markId)
        entries.push({
          ...field,
          posIndex: 0,
          editable: !isReference && !field._isDuplicate,
          isReference,
          isDuplicate: Boolean(field._isDuplicate),
          _entryMarkId: refs[0]?.markId,
          _entryP: p,
          _entryR: rn,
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

  const unfilledRequiredCount = computed(
    () =>
      renderableTemplateFields.value.filter((field) => field.required && isEmptyValue(formValues[fieldFormKey(field)]))
        .length,
  )

  // Sample values formatted for FilenameTokenInput & filename preview
  const filenameSampleValues = computed(() => {
    const samples = {}
    for (const field of renderableTemplateFields.value) {
      const val = formValues[fieldFormKey(field)]
      if (!isEmptyValue(val)) {
        samples[field.name] = val
        if (field.label) samples[field.label] = val
      }
    }
    return samples
  })

  function effectiveFieldType(field) {
    return typeOverrides[field.id] || field.type
  }

  function setFieldTypeOverride(field, type) {
    const slotKey = (field?.posIndex ?? 0) > 0 ? `${field.id}#${field.posIndex}` : field.id
    const isFollower = (field?.posIndex ?? 0) > 0 && field.fillAllPositions
    if (!type) {
      delete typeOverrides[slotKey]
      return
    }
    if (isFollower && type === 'reference') {
      delete typeOverrides[slotKey]
      delete formValues[slotKey]
      delete referenceSelections[slotKey]
      return
    }
    if (!isFollower && type === field.type) {
      delete typeOverrides[slotKey]
      return
    }
    typeOverrides[slotKey] = type
    // Session-only override: do NOT silently mutate templateManifest.fields!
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

  function parseReferenceFillKey(key) {
    const parsed = parseReferenceSourceKey(key)
    return parsed.sourceField || parsed.sourceSemanticKey
      ? parsed
      : { mode: 'auto', sourceField: '', sourceSemanticKey: '', sourceIndex: null }
  }

  // F-01: Read via referenceSelectionFor so both `field.id` and `field.id#0` work consistently.
  function currentReferenceSource(field) {
    const selectedKey = referenceSelectionFor(referenceSelections, field)
    if (selectedKey) return parseReferenceFillKey(selectedKey)
    const fixed = fixedReferenceSource(field.reference)
    if (fixed.mode !== 'auto') return fixed
    return { mode: 'auto', sourceField: '', sourceSemanticKey: '', sourceIndex: null }
  }

  function onReferenceSelectionChange(field, key) {
    const formKey = fieldFormKey(field)
    if (key) {
      referenceSelections[formKey] = key
    } else {
      delete referenceSelections[formKey]
    }
    const source = parseReferenceFillKey(key)
    formValues[formKey] = resolveReferenceValueFromSource(source, normalizeValuesForReferenceSources())
    scheduleHistoryRefresh()
  }

  // F-01: Fixed `source.sourceField` / `source.sourceIndex` & explicit `clearReference`!
  async function onSaveFieldReference(field, key) {
    const slotKey = (field.posIndex ?? 0) > 0 ? `${field.id}#${field.posIndex}` : fieldFormKey(field)
    if (key) {
      const source = parseReferenceFillKey(key)
      referenceSelections[slotKey] = key
      formValues[slotKey] = resolveReferenceValueFromSource(source, normalizeValuesForReferenceSources())
      const nextRef = {
        sourceMode: source.mode === 'auto' ? 'field' : source.mode,
        sourceField: source.sourceField || '',
        sourceSemanticKey: source.sourceSemanticKey || '',
        sourceIndex: source.sourceIndex ?? null,
      }
      const result = await tauriCallSafe('save_template_field_settings', {
        templatePath: templatePath.value,
        fieldId: field.id,
        reference: nextRef,
        clearReference: false,
        dateFormat: null,
      })
      if (!result.ok) {
        ElMessage.error(userFacingError(result.error, '保存引用来源失败'))
        return
      }
      if (templateManifest.value) {
        const target = templateManifest.value.fields.find((f) => f.id === field.id)
        if (target) target.reference = nextRef
      }
      ElMessage.success('引用来源已保存到模板')
    } else {
      delete referenceSelections[slotKey]
      delete referenceSelections[`${field.id}#${field.posIndex ?? 0}`]
      delete typeOverrides[slotKey]
      delete formValues[slotKey]
      const result = await tauriCallSafe('save_template_field_settings', {
        templatePath: templatePath.value,
        fieldId: field.id,
        reference: null,
        clearReference: true,
        dateFormat: null,
      })
      if (!result.ok) {
        ElMessage.error(userFacingError(result.error, '清除引用来源失败'))
        return
      }
      if (templateManifest.value) {
        const target = templateManifest.value.fields.find((f) => f.id === field.id)
        if (target) target.reference = null
      }
      ElMessage.success('已恢复自动引用')
    }
    scheduleHistoryRefresh()
  }

  async function onSaveFieldDateFormat(field, fmt) {
    const result = await tauriCallSafe('save_template_field_settings', {
      templatePath: templatePath.value,
      fieldId: field.id,
      reference: null,
      clearReference: false,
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

  function clearTypeOverrides() {
    for (const key of Object.keys(typeOverrides)) delete typeOverrides[key]
  }

  function clearStructureOverrides() {
    for (const key of Object.keys(structureOverrides)) delete structureOverrides[key]
  }

  function clearReferenceSelections() {
    for (const key of Object.keys(referenceSelections)) delete referenceSelections[key]
  }

  function clearFillPreviewState() {
    fillSourceRuns.value = []
    fillDocumentRuns.value = []
    fillPreviewText.value = ''
    fillPreviewOverlays.value = []
    fillPreviewError.value = ''
    fillPreviewLoading.value = false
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
          source.mode === 'field'
            ? referenceSourceKey('field', source.sourceField, source.sourceIndex)
            : source.mode === 'semantic'
              ? referenceSourceKey('semantic', source.sourceSemanticKey, source.sourceIndex)
              : ''
        formValues[key] = ''
      } else {
        formValues[key] = ''
      }
    }
  }

  function resetCurrentForm() {
    if (!templateManifest.value || rendering.value || batchProcessing.value) return
    clearTypeOverrides()
    clearStructureOverrides()
    resetFormValues((templateManifest.value.fields || []).filter(isRenderableField))
    renderedOutputPath.value = ''
    onlyUnfilledRequired.value = false
    scheduleHistoryRefresh()
    ElMessage.success('已清空当前填写内容')
  }

  async function openTemplatePackage(path, knownManifest = null) {
    const requestSeq = ++templateOpenRequestSeq
    cachedFieldSuggestions = null
    cachedSemanticSuggestions = null
    undoStack.value = []
    const result = knownManifest ? { ok: true, data: knownManifest } : await tauriCallSafe('inspect_docsytpl', { path })
    if (requestSeq !== templateOpenRequestSeq) return false
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '读取模板失败，文件可能已被移动或删除'))
      return false
    }
    // F-07: Clean every piece of per-template session state when switching templates.
    renderedOutputPath.value = ''
    onlyUnfilledRequired.value = false
    fieldSearch.value = ''
    activeFillFieldKey.value = ''
    clearTypeOverrides()
    clearStructureOverrides()
    clearFillPreviewState()

    templatePath.value = path
    templateManifest.value = result.data
    loadFilenameTokens(result.data)
    resetFormValues((result.data.fields || []).filter(isRenderableField))

    void loadFillPreviewContent(path, requestSeq)
    await loadHistoryContext(false)
    return true
  }

  // ── Fill Preview ──────────────────────────────────────────────────────────────

  async function ensureFillSourceRuns(path, templateRequestSeq) {
    if (fillSourceRuns.value.length && path === templatePath.value) return true
    const contentResult = await tauriCallSafe('inspect_docsytpl_content', { path })
    if (templateRequestSeq !== templateOpenRequestSeq || path !== templatePath.value) return false
    if (contentResult.ok && Array.isArray(contentResult.data?.documentRuns)) {
      fillSourceRuns.value = contentResult.data.documentRuns
      return true
    }
    return false
  }

  async function loadFillPreviewContent(path = templatePath.value, requestSeq = templateOpenRequestSeq) {
    if (!path) return
    await ensureFillSourceRuns(path, requestSeq)
    if (requestSeq !== templateOpenRequestSeq || path !== templatePath.value) return
    buildLocalFillPreview()
    await buildFillPreview(path, requestSeq)
  }

  function reloadFillPreview() {
    return loadFillPreviewContent()
  }

  async function buildFillPreview(path = templatePath.value, templateRequestSeq = templateOpenRequestSeq) {
    if (!path || !templateManifest.value) return
    if (!fillSourceRuns.value.length) {
      await ensureFillSourceRuns(path, templateRequestSeq)
    }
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
      // Keep `fillSourceRuns` untouched! Use backend rendered runs for exact OOXML preview text
      // while keeping local field-overlay rendering interactive when `fillSourceRuns` is present.
      if (!fillSourceRuns.value.length) {
        fillDocumentRuns.value = renderedRuns
        fillPreviewText.value = result.data?.documentText || ''
      } else {
        // Prefer interactive source runs + live overlays when source placeholders exist,
        // and fall back to backend rendered runs if there are zero placeholder overlays.
        buildLocalFillPreview()
        if (!fillPreviewOverlays.value.length) {
          fillDocumentRuns.value = renderedRuns
          fillPreviewText.value = result.data?.documentText || ''
        }
      }
      if (!renderedRuns.length && !fillSourceRuns.value.length) {
        fillPreviewError.value = '模板中没有可预览的正文内容'
      }
      return
    }
    fillPreviewError.value = result.ok ? '' : userFacingError(result.error, '实时预览生成失败')
    if (!fillDocumentRuns.value.length && !fillPreviewError.value) {
      fillPreviewError.value = '模板中没有可预览的正文内容'
    }
  }

  function buildLocalFillPreview() {
    const runs = fillSourceRuns.value
    const manifest = templateManifest.value
    if (!runs?.length || !manifest?.fields?.length) {
      fillDocumentRuns.value = runs || []
      fillPreviewText.value = ''
      fillPreviewOverlays.value = []
      return
    }

    const tagToField = new Map()
    const markToField = new Map()
    for (const field of manifest.fields) {
      if (!isRenderableField(field)) continue
      for (const [refIndex, markRef] of (field.markRefs || []).entries()) {
        const tag = String(markRef.tag || '').trim()
        if (tag) tagToField.set(tag, { field, refIndex })
        else if (markRef.markId && !markToField.has(markRef.markId)) {
          markToField.set(markRef.markId, { field, refIndex })
        }
      }
      for (const opt of field.options || []) {
        const tag = String(opt.markerTag || `${field.id}.option.${opt.id}`).trim()
        if (tag) tagToField.set(tag, { field, refIndex: 0, option: opt })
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
        const { field, refIndex, option } = matched
        const slotKey = refIndex > 0 ? `${field.id}#${refIndex}` : field.id
        const value = normalizedValues[slotKey] ?? normalizedValues[field.id] ?? normalizedValues[field.name]
        let displayText = ''
        let isFilled = false
        if (option) {
          const checked =
            field.type === 'checkbox'
              ? Boolean(value)
              : field.type === 'radio_group'
                ? value === option.id || value === option.label
                : Array.isArray(value) && (value.includes(option.id) || value.includes(option.label))
          displayText = checked ? option.checkedText || '☑' : option.uncheckedText || '□'
          isFilled = checked
        } else {
          const paraKey = `${field.id}:${run.paragraphIndex}:${fieldIsMultiple(field) ? refIndex : 'field'}`
          if (renderedFieldAtParagraph.has(paraKey)) continue
          renderedFieldAtParagraph.add(paraKey)
          if (!isEmptyValue(value) && value !== false) {
            if (fieldIsMultiple(field) && Array.isArray(value) && (field.markRefs || []).length > 1) {
              displayText = displayPartyValue(value[refIndex])
            } else if (Array.isArray(value)) {
              const sep = structureOverrides[structureOverrideKey(field)]?.itemSeparator || field.itemSeparator || itemSeparatorSetting.value || '、'
              displayText = value.map(displayPartyValue).filter(Boolean).join(sep)
            } else {
              displayText = String(value)
            }
            isFilled = Boolean(displayText)
          }
          if (!displayText) displayText = `[${field.label || field.name}]`
        }
        parts.push(displayText)
        overlays.push({
          runId: run.id,
          fieldKey: fieldFormKey(field),
          fieldName: field.label || field.name,
          start: 0,
          end: charLength(run.text),
          label: displayText,
          type: field.type || 'text',
          filled: isFilled,
          active: activeFillFieldKey.value === fieldFormKey(field),
          clickable: true,
        })
      } else {
        parts.push(run.text || '')
      }
    }
    fillDocumentRuns.value = runs
    fillPreviewText.value = parts.join('')
    fillPreviewOverlays.value = overlays
  }

  watch(
    [
      () => JSON.stringify(formValues),
      () => JSON.stringify(referenceSelections),
      () => JSON.stringify(structureOverrides),
      () => JSON.stringify(typeOverrides),
      () => itemSeparatorSetting.value,
      () => activeFillFieldKey.value,
    ],
    () => {
      if (!fillPreviewVisible.value) return
      // Instant zero-latency local preview update on every keystroke!
      buildLocalFillPreview()
      if (fillPreviewTimer) window.clearTimeout(fillPreviewTimer)
      fillPreviewTimer = window.setTimeout(() => void buildFillPreview(), 320)
    },
  )

  watch(fillPreviewVisible, (visible) => {
    if (visible) void loadFillPreviewContent()
  })

  // ── History context & smart suggestions ───────────────────────────────────────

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
    if (applyLastValues) applyValuesToForm(result.data.lastValues || {}, false)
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

  function applyAllAssociationSuggestions() {
    const assoc = historyContext.value?.associationSuggestions || {}
    let applied = 0
    for (const field of renderableTemplateFields.value) {
      const key = fieldFormKey(field)
      if (!isEmptyValue(formValues[key])) continue
      const items = assoc[field.id] || assoc[field.name] || []
      if (!items.length) continue
      formValues[key] = inputValueForField(field, items[0].value)
      applied += 1
    }
    if (applied > 0) {
      ElMessage.success(`已自动回填 ${applied} 个关联字段`)
      scheduleHistoryRefresh()
    }
  }

  function scheduleHistoryRefresh() {
    if (historyRefreshTimer) window.clearTimeout(historyRefreshTimer)
    historyRefreshTimer = window.setTimeout(() => {
      void loadHistoryContext(false)
    }, 350)
  }

  // ── Normalization & Render ────────────────────────────────────────────────────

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

  function getStructureOverrideValue(field, prop, fallback) {
    const override = structureOverrides[structureOverrideKey(field)]
    return override && prop in override ? override[prop] : fallback
  }

  function multipleItemsToValues(field, value) {
    const includePrefix = Boolean(getStructureOverrideValue(field, 'repeatPrefix', fieldUsesRepeatablePrefix(field)))
    const includeSuffix = Boolean(getStructureOverrideValue(field, 'repeatSuffix', fieldUsesRepeatableSuffix(field)))
    return partyItemsToValues(value, { includePrefix, includeSuffix })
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

  function normalizeValues() {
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
      if (!(field.name in values)) values[field.name] = normalizedValue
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

  function rawValuesForHistory() {
    const sourceValues = normalizeValuesForReferenceSources()
    const values = {}
    for (const field of renderableTemplateFields.value) {
      const key = fieldFormKey(field)
      let value
      if (fieldIsMultiple(field)) value = multipleItemsToValues(field, formValues[key])
      else if (effectiveFieldType(field) === 'reference') {
        value = resolveReferenceValueFromSource(currentReferenceSource(field), sourceValues)
      } else value = formValues[key]
      values[field.id] = value
      if (!(field.name in values)) values[field.name] = value
    }
    return values
  }

  // F-03: Omit `itemSeparator` unless explicitly overridden or custom-set on the field,
  // so global `itemSeparatorSetting` genuinely takes effect!
  function normalizeStructureOverrides() {
    const result = {}
    for (const field of templateManifest.value?.fields || []) {
      const name = structureOverrideKey(field)
      if (!name) continue
      const override = structureOverrides[name] || {}
      if (!fieldIsMultiple(field) && !structureOverrides[name]) continue
      const inferredRepeatSuffix =
        Boolean(field.repeatSuffix) ||
        (field.markRefs || []).some((r) => Boolean(optionalRuleSuffix(r.optionalRule)))
      const explicitSep =
        override.itemSeparator !== undefined && override.itemSeparator !== ''
          ? override.itemSeparator
          : field.itemSeparator || undefined
      result[name] = {
        prefix: Object.prototype.hasOwnProperty.call(override, 'prefix') ? override.prefix : undefined,
        suffix: Object.prototype.hasOwnProperty.call(override, 'suffix') ? override.suffix : undefined,
        ...(explicitSep ? { itemSeparator: explicitSep } : {}),
        repeatPrefix: Boolean(override.repeatPrefix ?? field.repeatPrefix),
        repeatSuffix: Boolean(override.repeatSuffix ?? inferredRepeatSuffix),
      }
    }
    return result
  }

  function requiredMissingFields() {
    return renderableTemplateFields.value
      .filter((field) => field.required && isEmptyValue(formValues[fieldFormKey(field)]))
      .map((field) => field.label || field.name)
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

  // ── Party list row helpers ────────────────────────────────────────────────────

  function partyPrefixOptions(field) {
    return Array.from(
      new Set((field.markRefs || []).map((r) => optionalRulePrefix(r.optionalRule)).filter(Boolean)),
    )
  }

  function partySuffixOptions(field) {
    return Array.from(
      new Set((field.markRefs || []).map((r) => optionalRuleSuffix(r.optionalRule)).filter(Boolean)),
    )
  }

  function partyListRows(field) {
    const key = fieldFormKey(field)
    const current = formValues[key]
    if (Array.isArray(current)) {
      if (current.length) return current
      const fallback = [{ text: '', prefix: '', suffix: '' }]
      formValues[key] = fallback
      return fallback
    }
    const items = current ? [parsePartyItem(current)] : [{ text: '', prefix: '', suffix: '' }]
    formValues[key] = items
    return items
  }

  function addPartyItem(field) {
    const rows = partyListRows(field)
    const prefixes = partyPrefixOptions(field)
    const suffixes = partySuffixOptions(field)
    rows.push({
      text: '',
      prefix: fieldUsesRepeatablePrefix(field) ? prefixes[rows.length] || prefixes[0] || '' : '',
      suffix: fieldUsesRepeatableSuffix(field) ? suffixes[rows.length] || suffixes[0] || '' : '',
    })
  }

  function removePartyItem(field, index) {
    const rows = partyListRows(field)
    if (rows.length <= 1) {
      rows[0] = { text: '', prefix: '', suffix: '' }
    } else {
      rows.splice(index, 1)
    }
    scheduleHistoryRefresh()
  }

  function movePartyItem(field, index, delta) {
    const rows = partyListRows(field)
    const target = index + delta
    if (target < 0 || target >= rows.length) return
    const [item] = rows.splice(index, 1)
    rows.splice(target, 0, item)
    scheduleHistoryRefresh()
  }

  // ── Autocomplete suggestions ──────────────────────────────────────────────────

  function publicSuggestionItems(field) {
    const key = (field.semanticKey || field.name || '').trim()
    if (!key) return []
    if (PUBLIC_DATA_REGISTRY.has(key)) {
      return PUBLIC_DATA_REGISTRY.get(key)().map((v) => ({ source: '公共', display: v, value: v, count: 0 }))
    }
    const name = `${field.name || ''}${field.label || ''}`
    if (/法院/.test(name)) return PUBLIC_COURT_NAMES.map((v) => ({ source: '公共', display: v, value: v, count: 0 }))
    if (/案由|纠纷/.test(name)) return PUBLIC_CAUSE_ACTIONS.map((v) => ({ source: '公共', display: v, value: v, count: 0 }))
    if (/诉讼阶段|阶段|程序/.test(name) && !/代理人/.test(name)) {
      return PUBLIC_LITIGATION_STAGES.map((v) => ({ source: '公共', display: v, value: v, count: 0 }))
    }
    return []
  }

  function allFieldSuggestionItems(field) {
    const assoc = historyContext.value?.associationSuggestions?.[field.id] || historyContext.value?.associationSuggestions?.[field.name] || []
    const local = historyContext.value?.fieldSuggestions?.[field.id] || historyContext.value?.fieldSuggestions?.[field.name] || []
    const semantic = historyContext.value?.semanticSuggestions?.[field.semanticKey] || []
    const pub = publicSuggestionItems(field)
    const seen = new Set()
    const merged = []
    for (const item of [...assoc, ...local, ...semantic, ...pub]) {
      const display = String(item?.display ?? '').trim()
      if (!display || seen.has(display)) continue
      seen.add(display)
      merged.push(item)
    }
    return merged
  }

  function completeField(field, query, callback) {
    const items = allFieldSuggestionItems(field)
    const tokens = String(query || '')
      .trim()
      .split(/\s+/)
      .map(normalizeSuggestionSearchText)
      .filter(Boolean)
    if (!tokens.length) {
      callback(items.slice(0, 12))
      return
    }
    const ranked = items
      .map((item) => {
        const text = normalizeSuggestionSearchText(item.display)
        if (!tokens.every((t) => text.includes(t))) return null
        let score = 0
        if (text === tokens.join('')) score += 10
        else if (text.startsWith(tokens[0])) score += 5
        else score += 2
        if (item.source === '关联') score += 4
        else if (item.source === '历史') score += 2
        return { item, score }
      })
      .filter(Boolean)
      .sort((a, b) => b.score - a.score)
      .slice(0, 20)
      .map((entry) => entry.item)
    callback(ranked)
  }

  function applySuggestion(field, value) {
    formValues[fieldFormKey(field)] = inputValueForField(field, value)
    scheduleHistoryRefresh()
  }

  function handleUpdateFormValue(key, value) {
    formValues[key] = value
  }

  function handleUpdateStructureOverride(key, prop, value) {
    if (!structureOverrides[key]) structureOverrides[key] = {}
    structureOverrides[key][prop] = value
  }

  function toggleFillPreview() {
    fillPreviewVisible.value = !fillPreviewVisible.value
  }

  async function openRenderedOutputDir() {
    if (renderedOutputPath.value) {
      await openPathWithFeedback(parentDir(renderedOutputPath.value), '无法打开输出文件夹')
    }
  }

  return {
    fieldSearch,
    onlyUnfilledRequired,
    formValues,
    referenceSelections,
    structureOverrides,
    typeOverrides,
    activeFillFieldKey,
    rendering,
    renderedOutputPath,
    historyContext,
    fillSourceRuns,
    fillDocumentRuns,
    fillPreviewVisible,
    fillPreviewLoading,
    fillPreviewError,
    fillPreviewOverlays,
    fillPreviewText,
    renderableTemplateFields,
    filteredRenderableFields,
    fillPositionEntries,
    filteredFillPositionEntries,
    unfilledRequiredCount,
    filenameSampleValues,
    effectiveFieldType,
    setFieldTypeOverride,
    onReferenceSelectionChange,
    onSaveFieldReference,
    onSaveFieldDateFormat,
    clearTypeOverrides,
    clearStructureOverrides,
    clearReferenceSelections,
    clearFillPreviewState,
    resetFormValues,
    resetCurrentForm,
    openTemplatePackage,
    loadFillPreviewContent,
    reloadFillPreview,
    buildFillPreview,
    buildLocalFillPreview,
    loadHistoryContext,
    applyValuesToForm,
    applyAllAssociationSuggestions,
    scheduleHistoryRefresh,
    normalizeValues,
    normalizeStructureOverrides,
    renderTemplate,
    partyListRows,
    addPartyItem,
    removePartyItem,
    movePartyItem,
    completeField,
    applySuggestion,
    handleUpdateFormValue,
    handleUpdateStructureOverride,
    toggleFillPreview,
    openRenderedOutputDir,
  }
}
