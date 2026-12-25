import { commonSourceDirectory, pdfOutputFileName, joinOutputPath } from '../../../core/outputFiles.js'
import { expandSplitNameTokens } from './splitFileName.js'
import { extractFilenameHeader, filenameHeaderKey, filenameHeaderSource } from './filenameHeader.js'
import { fileName, parentDir, stripPdf } from '../../../core/filePath.js'
import { toChineseNumber } from '../../../core/numberFormat.js'
import { ptToMm } from '../../../core/unitConversion.js'
import {
  pageNumberOverlaysForFile,
  renderPageNumberTemplate,
  exceptionMatches,
  exceptionsForKind,
  normalizeInsertException,
} from './pdfPageNumberRules.js'
import { elementRegion } from './existingPdfElements.js'
import { PAGE_NUMBER_FORMATS } from '../pageNumberFormats.js'

export { fileName, parentDir, stripPdf, toChineseNumber }

export function createDefaultNumberingDefaults() {
  return {
    evidenceStart: 1,
    pageStart: 1,
  }
}

export function createDefaultHeaderGroup() {
  return {
    id: 'h1',
    label: '',
    enabled: true,
    mode: 'filename',
    text: '',
    prefix: '',
    suffix: '',
    align: 'right',
    fontSize: 10,
    fontFamily: 'auto',
    marginMm: 10,
    offsetXMm: 0,
    color: '#000000',
    pageStart: 1,
    pageEnd: 0,
    fileIds: [],
    perFilePrefix: '证据',
    perFileSeqType: 'numeric',
    perFileSeqStart: 1,
    numbering: {
      source: 'default',
      evidenceStart: null,
    },
  }
}

export function createDefaultFooterTextGroup() {
  return {
    id: 'ft1',
    label: '',
    enabled: true,
    text: '',
    align: 'left',
    fontSize: 9,
    fontFamily: 'auto',
    marginMm: 10,
    offsetXMm: 0,
    color: '#000000',
    pageStart: 1,
    pageEnd: 0,
    fileIds: [],
  }
}

export function createDefaultPageNumberGroup() {
  return {
    id: 'pn1',
    label: '',
    enabled: true,
    sequence: 'continuous',
    style: 'arabic',
    template: '{page}/{total}',
    region: 'footer',
    align: 'center',
    fontSize: 9,
    fontFamily: 'auto',
    marginMm: 10,
    offsetXMm: 0,
    color: '#000000',
    fileIds: [],
    numbering: {
      pageStart: 1,
      sequence: 'continuous',
      totalMode: 'combined',
    },
    exceptions: [],
  }
}

export function effectiveHeaderNumbering(group, defaults = createDefaultNumberingDefaults()) {
  const custom = group?.numbering?.source === 'custom'
  // 兼容旧数据：改版前的 per_file 序号起始存在 perFileSeqStart 字段，
  // 显式设置（非默认 1）仍应生效；否则跟随全局默认编号。
  const legacyStart = Number(group?.perFileSeqStart ?? 0)
  const legacyExplicit = Number.isFinite(legacyStart) && legacyStart > 1
  return {
    evidenceStart: custom
      ? Number(group.numbering.evidenceStart ?? defaults.evidenceStart)
      : legacyExplicit
        ? legacyStart
        : Number(defaults.evidenceStart),
  }
}

export function effectivePageNumbering(group, defaults = createDefaultNumberingDefaults()) {
  // 页码起始收归规则自含：不再区分跟随全局/单独设置。
  // 兼容旧数据：旧规则 numbering.pageStart 为 null 时回落到旧全局 defaults.pageStart。
  const numbering = group?.numbering || {}
  const pageStart = Number(numbering.pageStart ?? defaults.pageStart) || 1
  return {
    pageStart: Math.max(1, pageStart),
    sequence: numbering.sequence || 'continuous',
    totalMode: numbering.totalMode || 'combined',
  }
}

const GROUP_ID_KEYS = {
  header: 'selectedHeaderGroupId',
  footerText: 'selectedFooterTextGroupId',
  pageNumber: 'selectedPageNumberGroupId',
}

export function groupsFor(file, kind) {
  if (!file) return []
  if (kind === 'header') return file.headerGroups || []
  if (kind === 'footerText') return file.footerTextGroups || []
  return file.pageNumberGroups || []
}

/** Resolve the group the main slot edits/renders for a file.
 * Falls back to the first enabled group when the selected one is disabled. */
export function selectedGroupFor(file, kind) {
  const groups = groupsFor(file, kind)
  if (!groups.length) return null
  const idKey = GROUP_ID_KEYS[kind]
  const selId = file?.[idKey]
  const byId = groups.find((g) => g.id === selId)
  if (byId && byId.enabled !== false) return byId
  return groups.find((g) => g.enabled !== false) || groups[0] || null
}

export function setSelectedGroup(file, kind, id) {
  const idKey = GROUP_ID_KEYS[kind]
  if (file && idKey) file[idKey] = id
}

/** Strip {total}/{range} from a page-number template when the total is hidden. */
export function pageNumberTemplateWithShowTotal(template, showTotal) {
  if (showTotal === false) {
    const raw = String(template || '{page}')
    const known = PAGE_NUMBER_FORMATS.find((f) => f.withTotal === raw || f.withoutTotal === raw)
    if (known) return known.withoutTotal
    return (
      raw
        .replaceAll('{range}', '{page}')
        .replace(/[（(]\s*共\s*\{total\}\s*页\s*[)）]/g, '')
        .replace(/\s*\/\s*共\s*\{total\}\s*页/g, '')
        .replace(/\s*[，,]?\s*共\s*\{total\}\s*页/g, '')
        .replace(/\s*\bof\s*\{total\}/gi, '')
        .replace(/\s*\/\s*\{total\}/g, '')
        .replace(/\s*\{total\}/g, '')
        .replace(/[，,\s]+$/, '')
        .replaceAll('//', '/')
        .replace(/\s*\/+\s*$/, '')
        .trim() || '{page}'
    )
  }
  return template
}

export function nextGroupId(file, kind, prefix) {
  const groups = groupsFor(file, kind)
  let n = groups.length + 1
  let id = `${prefix}${n}`
  while (groups.some((g) => g.id === id)) {
    n += 1
    id = `${prefix}${n}`
  }
  return id
}

export function createEvidenceFile(path) {
  const name = fileName(path)
  return {
    path,
    name,
    header: undefined,
    footer: null,
    // headerEdited / footerEdited — removed, no longer needed with group-based API
    pages: 0,
    pageStart: 1,
    pageEnd: 0,
    outputPath: '',
    detectionSummary: '',
    detectionCandidates: [],
    existingHeaderText: '',
    existingFooterText: '',
    existingPageNumberText: '',
    existingHeaderTargetText: '',
    existingFooterTargetText: '',
    existingPageNumberTargetText: '',
    existingHeaderNormalizedText: '',
    existingFooterNormalizedText: '',
    existingPageNumberNormalizedText: '',
    existingPageNumberSequenceForm: '',
    existingPageNumberHasTotal: false,
    existingFooterCandidateKey: '',
    existingPageNumberCandidateKey: '',
    footerCandidateChoices: [],
    ignoredFooterCandidateKeys: [],
    existingHeaderBBox: null,
    existingFooterBBox: null,
    existingPageNumberBBox: null,
    existingHeaderFontSize: null,
    existingFooterFontSize: null,
    existingPageNumberFontSize: null,
    existingHeaderPageStart: 1,
    existingHeaderPageEnd: 0,
    existingFooterPageStart: 1,
    existingFooterPageEnd: 0,
    existingPageNumberPageStart: 1,
    existingPageNumberPageEnd: 0,
    existingHeaderArtifact: false,
    existingFooterArtifact: false,
    existingPageNumberArtifact: false,
    existingHeaderEdited: false,
    existingFooterEdited: false,
    existingPageNumberEdited: false,
    convertPlainHeader: false,
    convertPlainFooter: false,
    convertPlainPageNumber: false,
    removeExistingHeader: false,
    removeExistingFooter: false,
    removeExistingPageNumber: false,
    statusText: '等待',
    statusType: 'info',
    headerGroups: [createDefaultHeaderGroup()],
    footerTextGroups: [createDefaultFooterTextGroup()],
    pageNumberGroups: [createDefaultPageNumberGroup()],
    selectedHeaderGroupId: 'h1',
    selectedFooterTextGroupId: 'ft1',
    selectedPageNumberGroupId: 'pn1',
  }
}

export function assignPageRanges(files) {
  let start = 1
  return files.map((file) => {
    const pages = Number(file.pages || 0)
    const pageStart = start
    const pageEnd = pages ? start + pages - 1 : start - 1
    start += pages
    return {
      ...file,
      pageStart,
      pageEnd,
    }
  })
}

export function updatePageRanges(files) {
  let start = 1
  return files.map((file) => {
    file.pageStart = start
    file.pageEnd = file.pages ? start + Number(file.pages || 0) - 1 : start - 1
    start += Number(file.pages || 0)
    return file
  })
}

export function totalPages(files) {
  return files.reduce((sum, file) => sum + (file.pages || 0), 0)
}

export function pageRangeText(file, sequence) {
  if (!file.pages) return '-'
  if (sequence === 'per-file') return `1 (${file.pages})`
  const end = file.pageEnd || file.pageStart + file.pages - 1
  return `${file.pageStart}-${end}`
}

/**
 * Build a flat list of content rows for a file, used by the unified
 * "页眉/页脚文本" column and expand subrows.
 *
 * Row order: header → footerText → pageNumber; within each kind:
 *   new selected group → new extra enabled groups → existing detected elements.
 *
 * @param {object} file  The evidence file object
 * @param {number} [index=0]  File index in the list (for header text rendering)
 * @param {object} [rules={}]  Current rules object
 * @returns {Array<{kind:string, source:string, status:string, id:string, text:string, group?:object, element?:object}>}
 */
export function buildFileContentRows(file, index = 0, rules = {}, allFiles = [], resolved = null) {
  if (!file) return []
  const files = allFiles.length ? allFiles : [file]
  const entry =
    resolved ||
    resolveHeaderFooterItems(files, rules, '', allFiles.length ? 0 : index).find(
      (item) => item.job.inputPath === file.path,
    )
  const rows = []
  for (const kind of ['header', 'footerText', 'pageNumber']) {
    const records = (entry?.records || [])
      .filter((item) => item.kind === kind)
      .sort((a, b) => Number(b.primary) - Number(a.primary))
    for (const item of records) {
      const group = item.group
      rows.push({
        kind,
        source: 'new',
        status: item.primary ? 'pending-write' : 'pending-add',
        id: `${kind}-${group.id}`,
        text: item.text,
        group,
        region: kind === 'header' ? 'header' : group.region || 'footer',
        numberOverlays: kind === 'pageNumber' ? item.overlays : undefined,
        sequence: kind === 'pageNumber' ? effectivePageNumbering(group).sequence : undefined,
        pageStart: group.pageStart || 1,
        pageEnd: group.pageEnd || 0,
        textSegments: item.segmented ? item.overlays : null,
      })
    }
    for (const element of file.existingElements || []) {
      if (element.kind !== kind || element.decision === 'ignore') continue
      const statuses = { keep: 'confirmed', edit: 'pending-edit', delete: 'pending-delete' }
      rows.push({
        kind,
        source: 'existing',
        status: statuses[element.decision] || 'existing',
        id: `existing-${element.id || element.detectedText}`,
        text: element.editedText || element.detectedText || '',
        originalText: element.detectedText || '',
        region:
          element.bbox && element.bbox.y0 < element.bbox.height / 2
            ? 'header'
            : kind === 'header'
              ? 'header'
              : 'footer',
        element,
      })
    }
  }
  return rows
}

/**
 * @deprecated Use buildHeaderTextForGroup with selectedGroupFor instead.
 * Kept for backward compatibility only.
 */
export function buildHeaderText(file, index, rules) {
  const group = (rules._globalApply && rules._globalHeaderGroup) || selectedGroupFor(file, 'header')
  if (!group) {
    // No groups configured — fall back to rules-based resolution (legacy mode)
    const mode = rules.headerMode
    if (!mode || mode === 'none') return ''
    return buildHeaderTextForGroup(file, index, { mode, text: rules.headerText, prefix: rules.headerPrefix }, rules)
  }
  const resolved =
    rules._globalApply !== undefined
      ? group
      : {
          ...group,
          mode: rules.headerMode ?? group.mode,
          prefix: rules.headerPrefix ?? group.prefix,
          text: rules.headerText ?? group.text,
        }
  return buildHeaderTextForGroup(
    file,
    index,
    { ...resolved, perFileSeqStart: effectiveHeaderNumbering(resolved, rules.numberingDefaults).evidenceStart },
    rules,
  )
}

export function buildHeaderTextForGroup(file, index, group, rules) {
  if (group.mode === 'none') return ''
  const overrides = group.fileHeaderOverrides || {}
  const key = filenameHeaderKey(file)
  const override = overrides[key]
  // Overrides contain the complete, already-resolved text, including prefix and suffix.
  if (Object.hasOwn(overrides, key)) return String(override ?? '')
  const base = headerBaseTextForGroup(file, index, group, rules)
  return decorateHeaderTextForGroup(base, file, index, group, rules)
}

/**
 * Resolve a text template with placeholder tokens.
 * Supports [文件名], [name], [序号], [中文序号], [##], [日期], and date patterns.
 * Used by both header and footer text to ensure consistent placeholder support.
 */
export function resolveTextTemplate(text, file, index, rules = {}) {
  if (!text) return ''
  const name = stripPdf(file?.name || '')
  const contextText = String(text || '')
    .replaceAll('[name]', name)
    .replaceAll('[文件名]', name)
  return expandSplitNameTokens(contextText, index, rules.headerDateValue || '')
}

function headerBaseTextForGroup(file, index, group, _rules) {
  if (group.mode === 'filename_extract') return extractFilenameHeader(file, group.filenameExtraction).text
  if (group.mode === 'per_file') {
    if (file.header !== undefined && file.header !== null) return file.header
    const prefix = group.perFilePrefix || '证据'
    // Configurable sequence start (default 1). The UI clamps the input to >= 0;
    // toChineseNumber(0) renders '零' and negatives fall back to plain digits.
    const parsedStart = Number(group.perFileSeqStart)
    const start = Number.isFinite(parsedStart) ? parsedStart : 1
    const seq = group.perFileSeqType === 'chinese' ? toChineseNumber(index + start) : String(index + start)
    return `${prefix}${seq}`
  }
  if (group.mode === 'custom' || group.mode === 'template')
    return group.text ?? (_rules._globalApply === undefined ? _rules.headerText : '') ?? ''
  if (group.mode === 'seq') return `证据${index + 1}`
  if (group.mode === 'seq_cn') return `证据${toChineseNumber(index + 1)}`
  if (group.mode === 'prefix_seq') return `${group.text || ''}证据${index + 1}`
  return stripPdf(file.name)
}

function decorateHeaderTextForGroup(base, file, index, group, rules) {
  const name = stripPdf(file?.name || '')
  const contextText = String(base || '')
    .replaceAll('[name]', name)
    .replaceAll('[文件名]', name)
  const prefix = expandSplitNameTokens(group.prefix || '', index, rules.headerDateValue || '')
  const suffix = expandSplitNameTokens(group.suffix || '', index, rules.headerDateValue || '')
  const body = expandSplitNameTokens(contextText, index, rules.headerDateValue || '')
  return `${prefix}${body}${suffix}`.trim()
}

export function overlayConfigForGroup(file, region, text, group) {
  const config = {
    region: region || 'header',
    artifactKind: region === 'footer' ? 'FooterText' : 'HeaderText',
    text,
    fontFamily: group.fontFamily || 'auto',
    fontSize: group.fontSize,
    marginMm: group.marginMm,
    align: group.align,
    offsetXMm: group.offsetXMm || 0,
    color: group.color || '#000000',
  }
  // Apply group-level page range scoping
  if (group.pageStart > 1 || (group.pageEnd && group.pageEnd > 0)) {
    config.pageStart = group.pageStart || 1
    config.pageEnd = group.pageEnd || file.pages || 1
  }
  return config
}

function groupAppliesToFile(group, file) {
  if (!group) return false
  const fileIds = group?.fileIds || []
  if (!fileIds.length) return true
  const id = String(file?.id || file?.path || '')
  return fileIds.includes(id)
}

/**
 * 把页眉/页脚文字 overlay 按共享例外拆成页段。
 * 返回 null 表示没有例外命中该文件，调用方走原有单配置路径；
 * 返回数组（可能为空 = 范围内全部隐藏）时，每段带自己的 pageStart/pageEnd 和覆盖字段。
 */
export function textOverlaySegmentsForFile(file, index, baseConfig, group, exceptions, rules = {}) {
  const pages = Number(file?.pages || 0)
  if (!pages || !exceptions?.length || !baseConfig) return null
  const normalized = exceptions.map((entry, entryIndex) => normalizeInsertException(entry, entryIndex))
  const relevant = normalized.filter((entry) => {
    const fileIds = entry.scope.fileIds || []
    return !fileIds.length || fileIds.includes(String(file?.id || file?.path || ''))
  })
  if (!relevant.length) return null
  const rangeStart = Math.max(1, Number(group?.pageStart || 1))
  const rangeEnd = Number(group?.pageEnd || 0) > 0 ? Math.min(Number(group.pageEnd), pages) : pages
  if (rangeStart > rangeEnd) return null
  const textKey = baseConfig.region === 'header' ? 'headerText' : 'footerText'
  const segments = []
  let active = null
  const pushActive = () => {
    if (!active || active.hidden) return
    segments.push({
      ...baseConfig,
      text: active.text,
      align: active.merged.align || baseConfig.align,
      fontSize: active.merged.fontSize ?? baseConfig.fontSize,
      color: active.merged.color || baseConfig.color,
      pageStart: active.pageStart,
      pageEnd: active.pageEnd,
    })
  }
  for (let localPage = rangeStart; localPage <= rangeEnd; localPage += 1) {
    const globalPage = Number(file.pageStart || 1) + localPage - 1
    const merged = relevant
      .filter((entry) => exceptionMatches(entry, file, globalPage, localPage))
      .reduce((result, entry) => ({ ...result, ...(entry.overrides || {}) }), {})
    const hidden = merged.enabled === false
    const text = merged[textKey] ? resolveTextTemplate(merged[textKey], file, index, rules) : baseConfig.text
    const signature = hidden
      ? 'hide'
      : JSON.stringify({ text, align: merged.align || '', fontSize: merged.fontSize ?? '', color: merged.color || '' })
    if (active && active.signature === signature) {
      active.pageEnd = localPage
      continue
    }
    pushActive()
    active = { signature, hidden, merged, text, pageStart: localPage, pageEnd: localPage }
  }
  pushActive()
  return segments
}

export function canWriteHeader(file) {
  return Boolean(file?.path)
}

export function canWriteFooter(file) {
  return Boolean(file?.path)
}

export function candidateTargetRange(candidate, pages = 0) {
  if (!candidate) return { start: 1, end: 0 }
  const start = candidate.pageRange?.start || 1
  const end = candidate.repeating && pages ? pages : candidate.pageRange?.end || pages || start
  return { start, end: Math.max(start, end) }
}

const NATURAL_COLLATOR = new Intl.Collator('zh-Hans-CN', {
  numeric: true,
  sensitivity: 'base',
})

export function naturalCompare(left, right) {
  const leftEmpty = left === null || left === undefined || left === ''
  const rightEmpty = right === null || right === undefined || right === ''
  if (leftEmpty && rightEmpty) return 0
  if (leftEmpty) return 1
  if (rightEmpty) return -1
  if (typeof left === 'number' && typeof right === 'number') {
    return left - right
  }
  return NATURAL_COLLATOR.compare(String(left), String(right))
}

export function sortByNatural(items, valueGetter, order = 'ascending') {
  const direction = order === 'descending' ? -1 : 1
  return [...items]
    .map((item, index) => ({ item, index, value: valueGetter(item, index) }))
    .sort((left, right) => {
      const result = naturalCompare(left.value, right.value)
      return result === 0 ? left.index - right.index : result * direction
    })
    .map(({ item }) => item)
}

export function expandPlaceholders(template, page, total, file, index, rules) {
  let text = template || ''
  if (file != null) {
    text = resolveTextTemplate(text, file, index || 0, rules || {})
  }
  return String(text)
    .replaceAll('{page}', String(page))
    .replaceAll('{total}', String(total))
    .replaceAll('{range}', `${page}/${total}`)
}

export function buildHeaderFooterItems(files, rules, outputDir = '') {
  return resolveHeaderFooterItems(files, rules, outputDir).map((entry) => entry.job)
}

// Keep edit metadata beside the exact overlays, never inside the backend payload.
// The UI can identify the originating rule without rebuilding its output.
export function resolveHeaderFooterItems(files, rules, outputDir = '', indexOffset = 0) {
  outputDir = buildOutputDir(files, outputDir)
  const rangedFiles = assignPageRanges(files)
  const total = totalPages(rangedFiles)
  const numberingDefaults = { ...createDefaultNumberingDefaults(), ...(rules.numberingDefaults || {}) }
  // 统一插入例外：按类型分发给三类规则；页码额外合并规则上残留的旧 exceptions
  const sharedExceptions = Array.isArray(rules.insertExceptions) ? rules.insertExceptions : []
  const headerExceptions = exceptionsForKind(sharedExceptions, 'header')
  const footerTextExceptions = exceptionsForKind(sharedExceptions, 'footerText')
  return rangedFiles.map((file, fileIndex) => {
    const index = fileIndex + indexOffset
    const records = []
    const record = (kind, group, overlays, text, primary, segmented = false) => {
      if (!group || (!overlays.length && Number(file.pages) > 0)) return
      records.push({ kind, group, overlays, text, primary, segmented })
    }
    const legacyFooterMode = rules.footerInsertEnabled === undefined && rules.pageNumberEnabled === undefined
    // When global apply is ON, infer enabled state from group content
    // Global mode: all files share the same group instance.
    const availableHeaderGroups = rules._globalApply ? rules.headerGroups || [] : groupsFor(file, 'header')
    const availableFooterGroups = rules._globalApply ? rules.footerTextGroups || [] : groupsFor(file, 'footerText')
    const availablePageNumberGroups = rules._globalApply ? rules.pageNumberGroups || [] : groupsFor(file, 'pageNumber')
    const requestedHeaderGroup = rules._globalHeaderGroup || selectedGroupFor(file, 'header')
    const requestedFooterGroup = rules._globalFooterTextGroup || selectedGroupFor(file, 'footerText')
    const requestedPageNumberGroup = rules._globalPageNumberGroup || selectedGroupFor(file, 'pageNumber')
    const headerGroup = groupAppliesToFile(requestedHeaderGroup, file)
      ? requestedHeaderGroup
      : availableHeaderGroups.find((group) => group.enabled !== false && groupAppliesToFile(group, file))
    let footerTextGroup = groupAppliesToFile(requestedFooterGroup, file)
      ? requestedFooterGroup
      : availableFooterGroups.find((group) => group.enabled !== false && groupAppliesToFile(group, file))
    let pageNumberGroup = groupAppliesToFile(requestedPageNumberGroup, file)
      ? requestedPageNumberGroup
      : availablePageNumberGroups.find((group) => group.enabled !== false && groupAppliesToFile(group, file))
    // When global apply is ON, inherit header settings for footer/pageNumber
    if (rules._globalApply && headerGroup) {
      const inheritIfDefault = (group, keys) => {
        if (!group) return group
        const overrides = {}
        let changed = false
        for (const k of keys) {
          if (group[k] === 'auto' || group[k] === undefined || group[k] === null) {
            overrides[k] = headerGroup[k]
            changed = true
          }
        }
        return changed ? { ...group, ...overrides } : group
      }
      footerTextGroup = inheritIfDefault(footerTextGroup, ['fontFamily'])
      pageNumberGroup = inheritIfDefault(pageNumberGroup, ['fontFamily'])
    }
    // Legacy callers may still pass a mode outside the group; current UI uses groups.
    const headerModeValue =
      rules._globalApply === undefined ? (rules.headerMode ?? headerGroup?.mode) : headerGroup?.mode
    const headerInsertEnabled = rules.insertHeaderFooterEnabled !== false && rules.headerInsertEnabled !== false
    const footerInsertEnabled = rules.insertHeaderFooterEnabled !== false && rules.footerInsertEnabled !== false
    const stillKeepsHeader = fileStillKeepsRegion(file, 'header')
    const stillKeepsFooter = fileStillKeepsRegion(file, 'footer')
    const stillKeepsPageNumber = fileStillKeepsRegion(file, 'pageNumber')
    const suppressHeader = file.suppressNewHeader === true && stillKeepsHeader
    const suppressFooter = file.suppressNewFooter === true && stillKeepsFooter
    const suppressPageNumber = file.suppressNewPageNumber === true && stillKeepsPageNumber
    const effectiveHeaderGroup = headerGroup
      ? { ...headerGroup, perFileSeqStart: effectiveHeaderNumbering(headerGroup, numberingDefaults).evidenceStart }
      : headerGroup
    const header =
      !suppressHeader &&
      headerInsertEnabled &&
      headerGroup &&
      headerGroup.enabled !== false &&
      headerModeValue !== 'none'
        ? buildHeaderTextForGroup(file, index, { ...effectiveHeaderGroup, mode: headerModeValue }, rules)
        : ''
    const outputPath = buildOverlayOutputPath(file.path, outputDir, {
      suffixEnabled: rules.fileSuffixEnabled !== false,
      suffixText: rules.fileSuffixText || 'processed',
    })
    const pageNumberEnabled =
      rules.insertHeaderFooterEnabled !== false &&
      (rules._globalApply
        ? (rules.pageNumberEnabled ?? rules.footerEnabled ?? true)
        : legacyFooterMode
          ? false
          : (rules.pageNumberEnabled ?? rules.footerEnabled ?? true))
    // The backend receives the document's real global page coordinate for every
    // overlay. Each page-number rule carries its own numberOffset/numberTotal,
    // so continuous and per-file rules can coexist without changing this base.
    const pageStart = file.pageStart
    const jobTotalPages = total
    const existingHeaderReplacement = standardArtifactReplacementConfig(file, 'header', rules)
    const existingFooterReplacement = standardArtifactReplacementConfig(file, 'footer', rules)
    const mainPageNumberOverlays =
      !suppressPageNumber && pageNumberEnabled && pageNumberGroup && pageNumberGroup.enabled !== false
        ? pageNumberConfigsForGroup(file, rangedFiles, pageNumberGroup, rules)
        : []
    if (!suppressPageNumber && pageNumberEnabled && pageNumberGroup && pageNumberGroup.enabled !== false)
      record(
        'pageNumber',
        availablePageNumberGroups.find((group) => group.id === pageNumberGroup.id) || pageNumberGroup,
        mainPageNumberOverlays,
        pageNumberTemplateWithShowTotal(
          pageNumberGroup.filePageNumberOverrides?.[filenameHeaderKey(file)] ??
            pageNumberGroup.template ??
            '{page}/{total}',
          rules.pageNumberShowTotal,
        ),
        true,
      )
    const extraOverlays = [...convertedExistingOverlays(file, rules), ...mainPageNumberOverlays]
    // Header groups: every enabled group except the main (selected) one
    if (headerInsertEnabled && !suppressHeader) {
      for (const g of availableHeaderGroups) {
        if (g.id === headerGroup?.id || g.enabled === false || g.mode === 'none' || !groupAppliesToFile(g, file))
          continue
        const groupText = buildHeaderTextForGroup(
          file,
          index,
          { ...g, perFileSeqStart: effectiveHeaderNumbering(g, numberingDefaults).evidenceStart },
          rules,
        )
        if (groupText) {
          const baseConfig = overlayConfigForGroup(file, 'header', groupText, g)
          const segments = headerExceptions.length
            ? textOverlaySegmentsForFile(file, index, baseConfig, g, headerExceptions, rules)
            : null
          record('header', g, segments || [baseConfig], groupText, false, Boolean(segments))
          if (segments) extraOverlays.push(...segments)
          else extraOverlays.push(baseConfig)
        }
      }
    }
    // Footer text groups: every enabled group except the main (selected) one
    if (footerInsertEnabled && !suppressFooter) {
      for (const g of availableFooterGroups) {
        if (g.id === footerTextGroup?.id || g.enabled === false || !groupAppliesToFile(g, file)) continue
        const footerText = g.fileFooterOverrides?.[filenameHeaderKey(file)] ?? g.text
        if (footerText) {
          const resolvedText = resolveTextTemplate(footerText, file, index, rules)
          if (resolvedText) {
            const baseConfig = footerTextOverlayConfigForGroup(resolvedText, g, rules, file.pages)
            const segments = footerTextExceptions.length
              ? textOverlaySegmentsForFile(file, index, baseConfig, g, footerTextExceptions, rules)
              : null
            record('footerText', g, segments || [baseConfig], resolvedText, false, Boolean(segments))
            if (segments) extraOverlays.push(...segments)
            else extraOverlays.push(baseConfig)
          }
        }
      }
    }
    // Page number groups: every enabled group except the main (selected) one
    if (pageNumberEnabled && !suppressPageNumber) {
      for (const g of availablePageNumberGroups) {
        if (g.id === pageNumberGroup?.id || g.enabled === false || !groupAppliesToFile(g, file)) continue
        const overlays = pageNumberConfigsForGroup(file, rangedFiles, g, rules)
        record(
          'pageNumber',
          g,
          overlays,
          pageNumberTemplateWithShowTotal(
            g.filePageNumberOverrides?.[filenameHeaderKey(file)] ?? g.template ?? '{page}/{total}',
            rules.pageNumberShowTotal,
          ),
          false,
        )
        extraOverlays.push(...overlays)
      }
    }
    // 主项页眉/页脚文字：有例外命中时拆成页段走 extraOverlays，主项字段置 null
    const mainHeaderConfig = header ? overlayConfigForGroup(file, 'header', header, headerGroup) : null
    const mainHeaderSegments =
      mainHeaderConfig && headerExceptions.length
        ? textOverlaySegmentsForFile(file, index, mainHeaderConfig, headerGroup, headerExceptions, rules)
        : null
    if (mainHeaderSegments) extraOverlays.push(...mainHeaderSegments)
    if (mainHeaderConfig)
      record(
        'header',
        availableHeaderGroups.find((group) => group.id === headerGroup.id) || headerGroup,
        mainHeaderSegments || [mainHeaderConfig],
        header,
        true,
        Boolean(mainHeaderSegments),
      )
    const mainFooterText =
      footerTextGroup?.fileFooterOverrides?.[filenameHeaderKey(file)] ??
      (footerTextGroup?.text || (rules._globalApply === undefined ? rules.footerTextContent : '') || '')
    const mainFooterConfig =
      !suppressFooter &&
      (legacyFooterMode && rules.footerEnabled && (file.footer ?? rules.footerText)
        ? footerInsertEnabled
          ? overlayConfigForFile(file, 'footer', file.footer ?? rules.footerText, rules)
          : null
        : footerInsertEnabled && footerTextGroup && footerTextGroup.enabled !== false && mainFooterText
          ? footerTextOverlayConfigForGroup(
              resolveTextTemplate(mainFooterText, file, index, rules),
              footerTextGroup,
              rules,
              file.pages,
            )
          : null)
    const mainFooterSegments =
      mainFooterConfig && footerTextExceptions.length
        ? textOverlaySegmentsForFile(file, index, mainFooterConfig, footerTextGroup, footerTextExceptions, rules)
        : null
    if (mainFooterSegments) extraOverlays.push(...mainFooterSegments)
    if (mainFooterConfig && footerTextGroup)
      record(
        'footerText',
        availableFooterGroups.find((group) => group.id === footerTextGroup.id) || footerTextGroup,
        mainFooterSegments || [mainFooterConfig],
        mainFooterConfig.text,
        true,
        Boolean(mainFooterSegments),
      )
    file.outputPath = outputPath
    const job = {
      inputPath: file.path,
      outputPath,
      pageStart,
      totalPages: jobTotalPages,
      normalizeA4: rules.normalizeA4,
      a4Orientation: rules.a4Orientation,
      a4ContentRotation: rules.a4ContentRotation || 'none',
      a4ContentMarginMm: rules.a4ContentMarginMm ?? 10,
      rasterDpi: rules.rasterDpi,
      cleanup: {
        headerEnabled: Boolean(hasArtifactDecision(file, 'header', 'delete') || existingHeaderReplacement),
        footerEnabled: Boolean(hasArtifactDecision(file, 'footer', 'delete') || existingFooterReplacement),
        forceDeleteHeader: Boolean(hasArtifactDecision(file, 'header', 'delete')),
        forceDeleteFooter: Boolean(hasArtifactDecision(file, 'footer', 'delete')),
        headerHeightMm: rules.cleanupHeaderHeightMm,
        footerHeightMm: rules.cleanupFooterHeightMm,
        plainHeaderTargets: buildPlainTextTargets(file, 'header'),
        plainFooterTargets: buildPlainTextTargets(file, 'footer'),
        artifactHeaderTargets: buildArtifactTargets(file, 'header'),
        artifactFooterTargets: buildArtifactTargets(file, 'footer'),
        headerReplacement: existingHeaderReplacement,
        footerReplacement: existingFooterReplacement,
      },
      header: mainHeaderSegments ? null : mainHeaderConfig,
      footer: mainFooterSegments ? null : mainFooterConfig,
      extraOverlays,
      bookmarks: rules.bookmarkEnabled
        ? [
            {
              enabled: true,
              label: rules.bookmarkLabelSource === 'filename' ? stripPdf(file.name) : header || stripPdf(file.name),
              pageIndex: 0,
            },
          ]
        : [],
      bookmarkRemoveExisting: rules.bookmarkRemoveExisting || false,
    }
    return { job, records }
  })
}

function pageNumberConfigsForGroup(file, files, group, rules) {
  const numbering = effectivePageNumbering(group, { ...createDefaultNumberingDefaults(), ...rules.numberingDefaults })
  return pageNumberOverlaysForFile(file, {
    enabled: true,
    totalPages: totalPages(files),
    allFiles: files,
    countDuplexBlanks:
      rules.outputMode !== 'files_only' && rules.duplexSeparate === true && rules.duplexCountBlankPages === true,
    pageNumberStart: numbering.pageStart,
    totalMode: numbering.totalMode,
    sequence: numbering.sequence,
    template: pageNumberTemplateWithShowTotal(
      group.filePageNumberOverrides?.[filenameHeaderKey(file)] ?? group.template ?? '{page}/{total}',
      rules.pageNumberShowTotal,
    ),
    style: group.style || 'arabic',
    region: group.region || 'footer',
    align: group.align || rules.footerAlign || 'center',
    fontSize: group.fontSize || rules.footerFontSize || 9,
    fontFamily: group.fontFamily || rules.footerFontFamily || 'auto',
    marginMm: group.marginMm ?? rules.footerMarginMm ?? 10,
    offsetXMm: group.offsetXMm ?? rules.footerOffsetXMm ?? 0,
    color: group.color || rules.footerColor || '#000000',
    duplexMode: group.duplexMode || rules.pageNumberDuplexMode || 'none',
    exceptions: [
      ...(group.exceptions || group.overrides || []),
      ...exceptionsForKind(rules.insertExceptions || [], 'pageNumber'),
    ],
  })
}

export function existingContentRange(row, text = row.text) {
  const element = row.element
  if (row.kind !== 'pageNumber' || text !== element?.detectedText) return text || '—'
  const samples = element.pageSamples || []
  if (samples.length > 1) {
    const first = samples[0].text,
      last = samples[samples.length - 1].text
    return first === last ? first : `${first}–${last}`
  }
  const count = Number(element.pageEnd || 1) - Number(element.pageStart || 1)
  // Older saved detections without samples only support a range when the
  // detector explicitly confirmed a continuous sequence covering every page.
  if (element.sequenceStable && Number(element.count) === count + 1 && count > 0 && /^\d+$/.test(text)) {
    return `${text}–${Number(text) + count}`
  }
  return text || '—'
}

export function contentRowDisplayText(row, file) {
  if (row.source !== 'new') return row.text || ''
  if (row.kind !== 'pageNumber') {
    return row.textSegments
      ? row.textSegments.map((segment) => `${segment.text} [${segment.pageStart}–${segment.pageEnd}页]`).join('；')
      : row.pageStart > 1 || row.pageEnd > 0
        ? `${row.text || ''} [${row.pageStart || 1}–${row.pageEnd || file.pages || '?'}页]`
        : row.text || ''
  }
  return (row.numberOverlays || [])
    .map((overlay) => {
      const start = Number(file.pageStart || 1) + overlay.pageStart - 1 + overlay.numberOffset
      const end = Number(file.pageStart || 1) + overlay.pageEnd - 1 + overlay.numberOffset
      const render = (n) => renderPageNumberTemplate(overlay.text, n, overlay.numberTotal, overlay.numberStyle)
      return start === end ? render(start) : `${render(start)}–${render(end)}`
    })
    .join('；')
}

export function contentRowNumberRange(row, file) {
  return (row.numberOverlays || [])
    .map((overlay) => {
      const start = Number(file.pageStart || 1) + overlay.pageStart - 1 + overlay.numberOffset
      const end = Number(file.pageStart || 1) + overlay.pageEnd - 1 + overlay.numberOffset
      return start === end ? String(start) : `${start}–${end}`
    })
    .join('；')
}

function footerTextOverlayConfigForGroup(text, group, rules = {}, pages = 1) {
  const config = {
    text,
    region: 'footer',
    artifactKind: 'FooterText',
    fontSize: group.fontSize || rules.footerTextFontSize || rules.footerFontSize || 9,
    fontFamily: group.fontFamily || rules.footerTextFontFamily || rules.footerFontFamily || 'auto',
    marginMm: group.marginMm || rules.footerTextMarginMm || rules.footerMarginMm || 10,
    align: group.align || rules.footerTextAlign || rules.footerAlign || 'left',
    offsetXMm: group.offsetXMm ?? rules.footerTextOffsetXMm ?? 0,
    color: group.color || rules.footerTextColor || rules.footerColor || '#000000',
  }
  // Apply group-level page range scoping
  if (group.pageStart > 1 || (group.pageEnd && group.pageEnd > 0)) {
    config.pageStart = group.pageStart || 1
    config.pageEnd = group.pageEnd || pages || 1
  }
  return config
}

/**
 * 页眉/页脚区域里，`pageNumber` 这一 kind 两种区域都有；`header`/`footerText`
 * 则与区域一一对应。分流时必须以区域为准，否则页眉页码会被算进页脚目标，
 * 后端按 occurrence.region 选目标列表时就永远匹配不上。
 */
function elementInRegion(element, region) {
  return elementRegion(element) === region
}

function buildPlainTextTargets(file, region) {
  if (Array.isArray(file.existingElements) && file.existingElements.length) {
    // pageNumber 两种区域都有，必须靠 elementRegion 归位，不能只按 kind 分流。
    const kinds = ['header', 'footerText', 'pageNumber']
    return file.existingElements
      .filter(
        (element) =>
          kinds.includes(element.kind) &&
          elementInRegion(element, region) &&
          element.source !== 'artifact' &&
          ['delete', 'edit'].includes(element.decision),
      )
      .map((element) => ({
        text: element.detectedText,
        normalizedText: element.normalizedText || element.detectedText,
        pageStart: element.pageStart || 1,
        pageEnd: element.pageEnd || file.pages || 1,
        bbox: element.bbox || null,
      }))
      .filter((target) => target.text)
  }
  // 旧会话没有 existingElements：页码可能来自页眉。按 bbox 归位，否则页眉
  // 页码会被当成页脚目标下发，后端永远匹配不上（识别得到但删不掉）。
  const pageNumber = plainTextTarget(file, 'pageNumber')
  const pageNumberInHeader = Boolean(pageNumber) && bboxInHeaderHalf(pageNumber.bbox)
  if (region === 'header') {
    return [plainTextTarget(file, 'header'), pageNumberInHeader ? pageNumber : null].filter(Boolean)
  }
  return [plainTextTarget(file, 'footer'), pageNumberInHeader ? null : pageNumber].filter(Boolean)
}

/** bbox 落在页面上半部即视为页眉（与内容行 region 展示同一套规则）。 */
function bboxInHeaderHalf(bbox) {
  return Boolean(bbox) && Number(bbox.height) > 0 && Number(bbox.y0 || 0) < Number(bbox.height) / 2
}

/**
 * 标准页眉页脚（/Artifact）删除目标。后端按内容流中 Artifact 的 region
 * 选择 header_targets / footer_targets，所以这里也必须按区域分流：
 * 页眉里的页码 Artifact（kind=pageNumber）要进 header_targets，
 * 否则 Rust 永远查不到它，页眉页码 Artifact 就删不掉。
 */
function buildArtifactTargets(file, region) {
  if (!Array.isArray(file.existingElements) || !file.existingElements.length) return []
  return file.existingElements
    .filter(
      (element) =>
        elementInRegion(element, region) &&
        element.source === 'artifact' &&
        ['delete', 'edit'].includes(element.decision),
    )
    .map((element) => ({
      artifactId: element.artifactId || null,
      normalizedText: element.normalizedText || element.detectedText || '',
      pageStart: element.pageStart || 1,
      pageEnd: element.pageEnd || file.pages || 1,
      docsyKind: element.docsyKind || null,
      replacementText:
        element.decision === 'edit' && canEditArtifactInPlace(element)
          ? String(element.editedText || element.normalizedText || element.detectedText || '')
          : null,
    }))
}

function plainTextTarget(file, region) {
  const enabled =
    region === 'header'
      ? file.convertPlainHeader || file.removeExistingHeader
      : region === 'footer'
        ? file.convertPlainFooter || file.removeExistingFooter
        : file.convertPlainPageNumber || file.removeExistingPageNumber
  if (!enabled) return null
  const text = existingTargetText(file, region)
  if (!text) return null
  const normalizedText = existingNormalizedText(file, region)
  const pageStart = existingPageStart(file, region)
  const pageEnd = existingPageEnd(file, region)
  return {
    text,
    normalizedText: normalizedText || text,
    pageStart: pageStart || 1,
    pageEnd: pageEnd || file.pages || 1,
    bbox: existingBBox(file, region),
  }
}

function overlayConfigForFile(file, region, text, rules, group = null) {
  const isHeader = region === 'header'
  const bbox = existingBBox(file, region)
  const useDetectedPlacement =
    region === 'header'
      ? file.convertPlainHeader
      : region === 'footer'
        ? file.convertPlainFooter
        : file.convertPlainPageNumber
  const g = group || {}
  const base = isHeader
    ? {
        region: 'header',
        artifactKind: 'HeaderText',
        text,
        fontFamily: g.fontFamily || rules.headerFontFamily || 'auto',
        fontSize: g.fontSize ?? rules.headerFontSize,
        marginMm: g.marginMm ?? rules.headerMarginMm,
        align: g.align || rules.headerAlign,
        offsetXMm: g.offsetXMm ?? rules.headerOffsetXMm ?? 0,
        color: g.color || rules.headerColor || '#000000',
      }
    : {
        region: 'footer',
        artifactKind: region === 'pageNumber' ? 'PageNumber' : 'FooterText',
        text,
        fontFamily: g.fontFamily || rules.footerFontFamily || 'auto',
        fontSize: g.fontSize ?? rules.footerFontSize,
        marginMm: g.marginMm ?? rules.footerMarginMm,
        align: g.align || rules.footerAlign,
        offsetXMm: g.offsetXMm ?? rules.footerOffsetXMm ?? 0,
        color: g.color || rules.footerColor || '#000000',
      }
  const scopedBase = useDetectedPlacement
    ? {
        ...base,
        pageStart: existingPageStart(file, region) || 1,
        pageEnd: existingPageEnd(file, region) || file.pages || 1,
      }
    : g.pageStart > 1 || (g.pageEnd && g.pageEnd > 0)
      ? { ...base, pageStart: g.pageStart || 1, pageEnd: g.pageEnd || file.pages || 1 }
      : base
  if (!useDetectedPlacement || !bbox || !bbox.width || !bbox.height) return scopedBase
  const centerX = (Number(bbox.x0) + Number(bbox.x1)) / 2
  const pageWidth = Number(bbox.width)
  const pageHeight = Number(bbox.height)
  const align = centerX < pageWidth * 0.36 ? 'left' : centerX > pageWidth * 0.64 ? 'right' : 'center'
  const anchorX = align === 'left' ? Number(bbox.x0) : align === 'right' ? Number(bbox.x1) : centerX
  const baseX = align === 'left' ? 0 : align === 'right' ? pageWidth : pageWidth / 2
  const yBottom = Number(bbox.y1)
  const fontSize = existingFontSize(file, region) || inferDetectedFontSize(bbox, base.fontSize, text)
  return {
    ...scopedBase,
    region: isHeader ? 'header' : 'footer',
    fontSize,
    align,
    // Detected bbox anchorX is measured directly from page edge (0 / pageWidth),
    // so horizontal base margin MUST be 0 (not Rust's default 10mm) to avoid a 10mm shift.
    marginXMm: 0,
    offsetXMm: ptToMm(anchorX - baseX),
    marginMm: Math.max(0, isHeader ? ptToMm(yBottom) : ptToMm(pageHeight - yBottom)),
  }
}

function inferDetectedFontSize(bbox, fallback, text = '') {
  const height = Math.abs(Number(bbox?.y1 || 0) - Number(bbox?.y0 || 0))
  if (!Number.isFinite(height) || height <= 0) return fallback
  const cjk = /[\u3400-\u9fff\uf900-\ufaff]/.test(String(text || ''))
  const ratio = cjk && height > 16 ? 0.58 : 0.72
  const inferred = height * ratio
  return Math.max(6, Math.min(18, Number(inferred.toFixed(2))))
}

function convertedExistingOverlays(file, rules) {
  if (Array.isArray(file.existingElements) && file.existingElements.length) {
    return file.existingElements
      .filter(
        (element) => element.decision === 'edit' && (element.source !== 'artifact' || !canEditArtifactInPlace(element)),
      )
      .map((element) => overlayConfigForDetectedElement(element, rules, file))
      .filter(Boolean)
  }
  const overlays = []
  if (file.convertPlainHeader && !file.removeExistingHeader) {
    const text = String(file.existingHeaderText || '').trim()
    if (text) overlays.push(overlayConfigForFile(file, 'header', text, rules))
  }
  if (file.convertPlainFooter && !file.removeExistingFooter) {
    const text = String(file.existingFooterText || '').trim()
    if (text) overlays.push(overlayConfigForFile(file, 'footer', text, rules))
  }
  if (file.convertPlainPageNumber && !file.removeExistingPageNumber) {
    const text = String(file.existingPageNumberText || '').trim()
    if (text) overlays.push(overlayConfigForFile(file, 'pageNumber', text, rules))
  }
  return overlays
}

function canEditArtifactInPlace(element) {
  const before = String(element?.detectedText || '')
  const after = String(element?.editedText || before)
  const isAscii = (value) => Array.from(value).every((character) => character.codePointAt(0) <= 0x7f)
  return isAscii(before) && isAscii(after)
}

/**
 * 某个区域里是否有达到某决策的 /Artifact 元素。按区域而非 kind 判定：
 * 页眉页码 Artifact 的 kind 是 pageNumber，若只认 kind=header 就会漏掉，
 * 导致 header_enabled 关闭、后端 legacy 全删路径也不触发。
 */
function hasArtifactDecision(file, region, decision) {
  if (!Array.isArray(file.existingElements) || !file.existingElements.length) {
    if (decision !== 'delete') return false
    if (region === 'header') return Boolean(file.existingHeaderArtifact && file.removeExistingHeader)
    return Boolean(
      (file.existingFooterArtifact && file.removeExistingFooter) ||
      (file.existingPageNumberArtifact && file.removeExistingPageNumber),
    )
  }
  return (file.existingElements || []).some(
    (element) => elementInRegion(element, region) && element.source === 'artifact' && element.decision === decision,
  )
}

function overlayConfigForDetectedElement(element, rules, file = null) {
  const region = element.region === 'header' || element.kind === 'header' ? 'header' : 'footer'
  const isHeader = region === 'header'
  const bbox = element.bbox || null
  const pageWidth = Number(bbox?.width || 0)
  const pageHeight = Number(bbox?.height || 0)
  const centerX = bbox ? (Number(bbox.x0) + Number(bbox.x1)) / 2 : 0
  const align = !bbox
    ? isHeader
      ? rules.headerAlign
      : rules.footerAlign
    : centerX < pageWidth * 0.36
      ? 'left'
      : centerX > pageWidth * 0.64
        ? 'right'
        : 'center'
  const anchorX = !bbox ? 0 : align === 'left' ? Number(bbox.x0) : align === 'right' ? Number(bbox.x1) : centerX
  const baseX = align === 'left' ? 0 : align === 'right' ? pageWidth : pageWidth / 2
  const fallbackFontSize = isHeader ? rules.headerFontSize : rules.footerFontSize
  const fallbackPages = Number(file?.pages || element.pageStart || 1)
  return {
    text: String(element.editedText || element.detectedText || ''),
    region,
    artifactKind: element.kind === 'pageNumber' ? 'PageNumber' : isHeader ? 'HeaderText' : 'FooterText',
    pageStart: element.pageStart || 1,
    pageEnd: element.pageEnd || fallbackPages,
    fontFamily: isHeader ? rules.headerFontFamily || 'auto' : rules.footerFontFamily || 'auto',
    fontSize: Number(element.fontSize || inferDetectedFontSize(bbox, fallbackFontSize, element.editedText)),
    align,
    // Anchor is computed from page edge (0 / pageWidth) when bbox is present, so marginXMm must be 0.
    ...(bbox ? { marginXMm: 0 } : {}),
    offsetXMm: bbox ? ptToMm(anchorX - baseX) : 0,
    marginMm: bbox
      ? Math.max(0, isHeader ? ptToMm(Number(bbox.y1 || 0)) : ptToMm(pageHeight - Number(bbox.y1 || 0)))
      : isHeader
        ? (rules.headerMarginMm ?? 10)
        : (rules.footerMarginMm ?? 10),
    color: isHeader ? rules.headerColor || '#000000' : rules.footerColor || '#000000',
  }
}

function existingTargetText(file, region) {
  if (region === 'header') return file.existingHeaderTargetText || file.existingHeaderText
  if (region === 'footer') return file.existingFooterTargetText || file.existingFooterText
  return file.existingPageNumberTargetText || file.existingPageNumberText
}

function existingNormalizedText(file, region) {
  if (region === 'header') return file.existingHeaderNormalizedText
  if (region === 'footer') return file.existingFooterNormalizedText
  return file.existingPageNumberNormalizedText
}

function existingBBox(file, region) {
  if (region === 'header') return file.existingHeaderBBox
  if (region === 'footer') return file.existingFooterBBox
  return file.existingPageNumberBBox
}

function existingFontSize(file, region) {
  const value =
    region === 'header'
      ? file.existingHeaderFontSize
      : region === 'footer'
        ? file.existingFooterFontSize
        : file.existingPageNumberFontSize
  const size = Number(value || 0)
  return Number.isFinite(size) && size > 0 ? Math.max(6, Math.min(18, size)) : null
}

function existingPageStart(file, region) {
  if (region === 'header') return file.existingHeaderPageStart
  if (region === 'footer') return file.existingFooterPageStart
  return file.existingPageNumberPageStart
}

function existingPageEnd(file, region) {
  if (region === 'header') return file.existingHeaderPageEnd
  if (region === 'footer') return file.existingFooterPageEnd
  return file.existingPageNumberPageEnd
}

function standardArtifactReplacementConfig(file, region, rules) {
  const isHeader = region === 'header'
  const artifact = isHeader ? file.existingHeaderArtifact : file.existingFooterArtifact
  const edited = isHeader ? file.existingHeaderEdited : file.existingFooterEdited
  const removed = isHeader ? file.removeExistingHeader : file.removeExistingFooter
  const text = isHeader ? file.existingHeaderText : file.existingFooterText
  if (!artifact || !edited || removed || !String(text || '').trim()) return null
  return isHeader
    ? {
        text,
        artifactKind: 'HeaderText',
        fontSize: rules.headerFontSize,
        fontFamily: rules.headerFontFamily || 'auto',
        marginMm: rules.headerMarginMm,
        align: rules.headerAlign,
        offsetXMm: rules.headerOffsetXMm || 0,
        color: rules.headerColor || '#000000',
      }
    : {
        text,
        artifactKind: 'FooterText',
        fontSize: rules.footerFontSize,
        fontFamily: rules.footerFontFamily || 'auto',
        marginMm: rules.footerMarginMm,
        align: rules.footerAlign,
        offsetXMm: rules.footerOffsetXMm || 0,
        color: rules.footerColor || '#000000',
      }
}

export function buildEvidencePdfRulePayload(files, rules, outputDir = '') {
  const filenameErrors = filenameHeaderErrors(files, rules)
  if (filenameErrors.length) throw new Error(filenameErrors.join('；'))
  outputDir = buildOutputDir(files, outputDir)
  const rangedFiles = assignPageRanges(files)
  const items = buildHeaderFooterItems(rangedFiles, rules, outputDir)
  const total = totalPages(rangedFiles)
  const outputMode = rules.outputMode || (rules.mergeAfterProcessing ? 'files_and_merge' : 'files_only')
  const mergeOutputPath = buildMergeOutputPath(
    rangedFiles,
    outputDir,
    outputMode === 'files_only' ? '' : rules.mergeFileName,
  )
  return {
    session: {
      items: rangedFiles.map((file, index) => ({
        id: file.id || file.path,
        sourcePath: file.path,
        displayName: file.name,
        evidenceLabel: items[index]?.header?.text || buildHeaderText(file, index, rules),
        order: index + 1,
        pageCount: file.pages || 0,
        pageStart: file.pageStart,
        pageEnd: file.pageEnd,
        outputPath: file.outputPath || items[index]?.outputPath || '',
        status: file.statusText || 'ready',
      })),
      totalPages: total,
      headerRule: {
        mode: rules.headerMode,
        text: rules.headerText,
        prefix: rules.headerPrefix || '',
        suffix: rules.headerSuffix || '',
        align: rules.headerAlign,
        fontSize: rules.headerFontSize,
        fontFamily: rules.headerFontFamily || 'auto',
        marginMm: rules.headerMarginMm,
        offsetXMm: rules.headerOffsetXMm || 0,
        color: rules.headerColor || '#000000',
        groups: rules.headerGroups || [],
      },
      footerRule: {
        enabled: Boolean(rules.footerInsertEnabled),
        text: rules.footerTextContent || '',
        align: rules.footerTextAlign || 'left',
        fontSize: rules.footerTextFontSize || 9,
        fontFamily: rules.footerTextFontFamily || 'auto',
        marginMm: rules.footerTextMarginMm ?? 10,
        offsetXMm: rules.footerTextOffsetXMm || 0,
        color: rules.footerTextColor || '#000000',
        groups: rules.footerTextGroups || [],
      },
      pageNumberRule: {
        enabled: rules.pageNumberEnabled ?? rules.footerEnabled,
        template: rules.pageNumberTemplate || rules.footerText || '{page}/{total}',
        style: rules.pageNumberStyle || 'arabic',
        sequence: rules.pageNumberSequence || (rules.footerContinuous === false ? 'per-file' : 'continuous'),
        region: rules.pageNumberRegion || 'footer',
        align: rules.pageNumberAlign || rules.footerAlign,
        fontSize: rules.pageNumberFontSize || rules.footerFontSize,
        fontFamily: rules.pageNumberFontFamily || rules.footerFontFamily || 'auto',
        marginMm: rules.pageNumberMarginMm ?? rules.footerMarginMm,
        offsetXMm: rules.pageNumberOffsetXMm ?? rules.footerOffsetXMm ?? 0,
        color: rules.pageNumberColor || rules.footerColor || '#000000',
        duplexMode: rules.pageNumberDuplexMode || 'none',
        numberingDefaults: rules.numberingDefaults || createDefaultNumberingDefaults(),
        groups: rules.pageNumberGroups || [],
      },
      cleanupRule: {
        headerEnabled: rules.cleanupHeaderEnabled,
        footerEnabled: rules.cleanupFooterEnabled,
        headerHeightMm: rules.cleanupHeaderHeightMm,
        footerHeightMm: rules.cleanupFooterHeightMm,
      },
      pageFormatRule: {
        normalizeA4: rules.normalizeA4,
        a4Orientation: rules.a4Orientation,
        a4ContentRotation: rules.a4ContentRotation || 'none',
        a4ContentMarginMm: rules.a4ContentMarginMm ?? 10,
        rasterDpi: rules.rasterDpi,
      },
      annotationRule: {
        removeAnnotations: Boolean(rules.removeAnnotations),
        kinds: rules.annotationKinds || [],
      },
      outputRule: {
        outputDir,
        outputMode,
        duplexSeparate: Boolean(rules.duplexSeparate),
        duplexCountBlankPages: Boolean(rules.duplexCountBlankPages),
        mergeAfterProcessing: outputMode !== 'files_only',
        mergeOutputPath,
      },
    },
    items,
    merge: {
      enabled: outputMode !== 'files_only',
      outputPath: mergeOutputPath,
      outputMode,
      duplexSeparate: Boolean(rules.duplexSeparate),
    },
  }
}

export function filenameHeaderErrors(files, rules) {
  if (rules.headerInsertEnabled === false || rules.insertHeaderFooterEnabled === false) return []
  const errors = []
  for (const file of files) {
    if (file.suppressNewHeader && fileStillKeepsRegion(file, 'header')) continue
    const groups = rules._globalApply ? rules.headerGroups || [] : groupsFor(file, 'header')
    const selected = rules._globalHeaderGroup || selectedGroupFor(file, 'header')
    for (const group of groups) {
      const mode =
        rules._globalApply === undefined && group.id === selected?.id ? (rules.headerMode ?? group.mode) : group.mode
      if (mode === 'none' || group.enabled === false || !groupAppliesToFile(group, file)) continue
      const overrides = group.fileHeaderOverrides || {}
      const key = filenameHeaderKey(file)
      const override = overrides[key]
      if (Object.hasOwn(overrides, key)) {
        if (!String(override ?? '').trim()) errors.push(`${filenameHeaderSource(file)}：单独设置的页眉不能为空`)
        continue
      }
      if (mode !== 'filename_extract') continue
      const result = extractFilenameHeader(file, group.filenameExtraction)
      if (result.error) errors.push(`${filenameHeaderSource(file)}：${result.error}`)
    }
  }
  return errors
}

export function buildOverlayOutputPath(
  inputPath,
  outputDir = '',
  { suffixEnabled = true, suffixText = 'processed' } = {},
) {
  const name = fileName(inputPath)
  const stem = stripPdf(name)
  const dir = outputDir || `${parentDir(inputPath)}/_docsy_pdf_processed`
  if (suffixEnabled && suffixText) {
    return `${dir}/${stem}_${suffixText}.pdf`
  }
  return `${dir}/${stem}.pdf`
}

export function buildMergeOutputPath(files, outputDir = '', fileName = '') {
  const dir = buildOutputDir(files, outputDir)
  const name = pdfOutputFileName(fileName, '合并证据.pdf')
  return joinOutputPath(dir, name)
}

export function buildOutputDir(files, outputDir = '') {
  if (outputDir) return outputDir
  const common = commonSourceDirectory(files)
  if (common) return common
  const first = files[0]
  return `${parentDir(first?.sourcePath || first?.path || '.')}/_docsy_pdf_processed`
}

const KEEP_REGION_LEGACY = {
  header: { legacy: 'Header', elementKind: 'header' },
  footer: { legacy: 'Footer', elementKind: 'footerText' },
  pageNumber: { legacy: 'PageNumber', elementKind: 'pageNumber' },
}

function fileStillKeepsRegion(file, region) {
  const meta = KEEP_REGION_LEGACY[region]
  if (!meta || !file) return false
  const elements = file.existingElements || []
  return (
    (file[`keepExisting${meta.legacy}`] ||
      elements.some((element) => element.kind === meta.elementKind && element.decision === 'keep')) &&
    !file[`removeExisting${meta.legacy}`]
  )
}

/** 清理已不再保留原件时残留的 suppress/allowOverlap 标志，避免误抑制后续插入。 */
export function clearStaleKeepInsertFlags(files) {
  if (!Array.isArray(files)) return
  for (const file of files) {
    for (const [region, meta] of Object.entries(KEEP_REGION_LEGACY)) {
      if (fileStillKeepsRegion(file, region)) continue
      if (file[`suppressNew${meta.legacy}`] != null) file[`suppressNew${meta.legacy}`] = false
      if (file[`allowOverlap${meta.legacy}`] != null) file[`allowOverlap${meta.legacy}`] = false
    }
  }
}

function preferredConflictAction(file, region) {
  const meta = KEEP_REGION_LEGACY[region]
  if (file[`allowOverlap${meta.legacy}`]) return 'overlap'
  return 'suppress'
}

export function detectKeepInsertConflicts(files, rules) {
  if (!Array.isArray(files) || !files.length) return []
  const conflicts = []
  const rangedFiles = assignPageRanges(files)
  const resolved = resolveHeaderFooterItems(rangedFiles, rules)

  rangedFiles.forEach((file, index) => {
    const records = resolved[index].records
    const keptRanges = (region) => {
      const kind = region === 'footer' ? 'footerText' : region
      const matches = (file.existingElements || []).filter(
        (element) => element.kind === kind && element.decision === 'keep',
      )
      return matches.length
        ? matches
        : [{ pageStart: existingPageStart(file, region), pageEnd: existingPageEnd(file, region) }]
    }
    const overlapsKept = (overlay, region) =>
      keptRanges(region).some(
        (range) =>
          Math.max(Number(overlay.pageStart || 1), Number(range.pageStart || 1)) <=
          Math.min(Number(overlay.pageEnd || file.pages || 1), Number(range.pageEnd || file.pages || 1)),
      )
    const overlaysFor = (kind) => records.filter((item) => item.kind === kind).flatMap((item) => item.overlays)
    const headerOverlay = overlaysFor('header').find((item) => overlapsKept(item, 'header'))
    const footerOverlay = overlaysFor('footerText').find((item) => overlapsKept(item, 'footer'))
    const pageOverlay = overlaysFor('pageNumber').find((item) => overlapsKept(item, 'pageNumber'))
    if (fileStillKeepsRegion(file, 'header')) {
      const existingText =
        file.existingHeaderText ||
        (file.existingElements || []).find((e) => e.kind === 'header' && e.decision === 'keep')?.detectedText ||
        '（原件保留页眉）'
      const newText = headerOverlay?.text || ''
      if (newText) {
        conflicts.push({
          id: `${file.path}-header`,
          filePath: file.path,
          fileName: file.name,
          region: 'header',
          regionLabel: '页眉',
          existingText,
          newText,
          action: preferredConflictAction(file, 'header'),
        })
      }
    }

    if (fileStillKeepsRegion(file, 'footer')) {
      const existingText =
        file.existingFooterText ||
        (file.existingElements || []).find((e) => e.kind === 'footerText' && e.decision === 'keep')?.detectedText ||
        '（原件保留页脚）'
      const newText = footerOverlay?.text || ''
      if (newText) {
        conflicts.push({
          id: `${file.path}-footer`,
          filePath: file.path,
          fileName: file.name,
          region: 'footer',
          regionLabel: '页脚',
          existingText,
          newText,
          action: preferredConflictAction(file, 'footer'),
        })
      }
    }

    if (fileStillKeepsRegion(file, 'pageNumber') && pageOverlay) {
      const existingText =
        file.existingPageNumberText ||
        (file.existingElements || []).find((e) => e.kind === 'pageNumber' && e.decision === 'keep')?.detectedText ||
        '（原件保留页码）'
      conflicts.push({
        id: `${file.path}-pageNumber`,
        filePath: file.path,
        fileName: file.name,
        region: 'pageNumber',
        regionLabel: '页码',
        existingText,
        newText: pageOverlay.text,
        action: preferredConflictAction(file, 'pageNumber'),
      })
    }
  })

  return conflicts
}
