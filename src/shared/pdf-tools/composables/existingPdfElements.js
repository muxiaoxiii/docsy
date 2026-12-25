import { naturalCompare } from './useEvidencePdfSession.js'

export const EXISTING_ELEMENT_KINDS = ['header', 'footerText', 'pageNumber']
export const EXISTING_ELEMENT_DECISIONS = ['keep', 'ignore', 'delete', 'edit']

export function elementRowFileKey(row) {
  return row.file?.path || row.filePath || row.fileName || ''
}

export function groupElementRowsByFile(rows, direction = 'ascending') {
  const groups = new Map()
  for (const row of rows) {
    const key = elementRowFileKey(row)
    if (!groups.has(key)) groups.set(key, { key, fileName: row.fileName || key, rows: [] })
    groups.get(key).rows.push(row)
  }
  const ordered = [...groups.values()].sort((left, right) => {
    const comparison = naturalCompare(left.fileName, right.fileName) || naturalCompare(left.key, right.key)
    return direction === 'descending' ? -comparison : comparison
  })
  return ordered.map((group) => ({
    ...group,
    duplicateName: ordered.some((other) => other.key !== group.key && other.fileName === group.fileName),
  }))
}

export function sameSequenceRowKeys(rows, selectedRow) {
  const { kind, detectedText } = selectedRow.element
  const matching = rows.filter(
    (row) => row.element.kind === kind && elementRowFileKey(row) === elementRowFileKey(selectedRow),
  )
  if (kind !== 'pageNumber')
    return matching.filter((row) => row.element.detectedText === detectedText).map((row) => row.key)
  const ordered = [...matching].sort((left, right) => left.element.pageStart - right.element.pageStart)
  const groups = []
  let current = []
  let end = 0
  for (const row of ordered) {
    if (current.length && row.element.pageStart > end + 1) {
      groups.push(current)
      current = []
      end = 0
    }
    current.push(row)
    end = Math.max(end, row.element.pageEnd)
  }
  if (current.length) groups.push(current)
  return (groups.find((group) => group.some((row) => row.key === selectedRow.key)) || []).map((row) => row.key)
}

export function detectedElementFromCandidate(candidate, kind, index = 0, pages = []) {
  const range = candidate?.pageRange || {}
  const text = String(candidate?.text || candidate?.normalizedText || '')
  const confidence = Number(candidate?.confidence || 0)
  const source = candidate?.source || 'content-text'
  const pageStart = Number(range.start || candidate?.bbox?.page || 1)
  const pageEnd = Number(range.end || range.start || candidate?.bbox?.page || 1)
  const center = (bbox) => [
    (Number(bbox?.x0 || 0) + Number(bbox?.x1 || 0)) / 2 / Number(bbox?.width || 1),
    (Number(bbox?.y0 || 0) + Number(bbox?.y1 || 0)) / 2 / Number(bbox?.height || 1),
  ]
  const origin = center(candidate?.bbox)
  const pageSamples = pages
    .filter((page) => page.page >= pageStart && page.page <= pageEnd)
    .flatMap((page) =>
      (candidate?.region === 'header' ? page.headers || [] : page.footers || [])
        .filter(
          (line) =>
            line.normalizedText === candidate?.normalizedText &&
            center(line.bbox).every((value, axis) => Math.abs(value - origin[axis]) < 0.05),
        )
        .map((line) => ({ page: page.page, text: line.text, bbox: line.bbox })),
    )
  // Low-confidence: either the score is below threshold, or this is a
  // single-page file where content-text heuristics have no repetition to
  // validate (page-number candidates from single pages are still useful for
  // cross-file sequence assembly, so they are excluded).
  const isPageNumber = (candidate?.labels || []).includes('page-number')
  const isSinglePageContentText = source === 'content-text' && pageStart === pageEnd && !isPageNumber
  const lowConfidence = confidence < 0.3 || isSinglePageContentText
  const identity = candidateIdentity(candidate)
  return {
    id: `${kind}|${identity}|${index}`,
    candidateKey: identity,
    kind,
    // 页眉/页脚区域必须随元素一起留存：页码候选在页眉与页脚都会出现，
    // 仅靠 kind（header/footerText/pageNumber）无法区分，删除目标分流、
    // 区域开关与后端按 occurrence.region 选择目标列表都会因此错配。
    region: detectedElementRegion(candidate, kind),
    detectedText: text,
    editedText: text,
    normalizedText: String(candidate?.normalizedText || text),
    source,
    artifactId: candidate?.artifactId || null,
    docsyKind: candidate?.docsyKind || null,
    bbox: candidate?.bbox || null,
    pageSamples,
    sequenceStable: candidate?.sequenceStable === true,
    fontSize: Number(candidate?.fontSize || 0) || null,
    pageStart,
    pageEnd,
    count: Number(candidate?.count || 0),
    confidence,
    lowConfidence,
    labels: [...(candidate?.labels || [])],
    sequenceForm: candidate?.sequenceForm || null,
    hasTotal: Boolean(candidate?.hasTotal),
    decision: null,
    reasons: [...(candidate?.reasons || [])],
  }
}

export function candidateIdentity(candidate) {
  if (!candidate) return ''
  if (candidate.candidateKey) return candidate.candidateKey
  const bbox = candidate.bbox || {}
  const range = candidate.pageRange || {}
  return [
    candidate.region || 'footer',
    candidate.normalizedText || candidate.text || '',
    range.start || bbox.page || 1,
    range.end || range.start || bbox.page || 1,
    Math.round(Number(bbox.x0 || 0)),
    Math.round(Number(bbox.y0 || 0)),
    Math.round(Number(bbox.x1 || 0)),
    Math.round(Number(bbox.y1 || 0)),
  ].join('|')
}

export function mergeExistingElements(previous = [], detected = []) {
  const previousByIdentity = new Map(previous.map((element) => [elementIdentity(element), element]))
  return detected.map((element) => {
    const existing = previousByIdentity.get(elementIdentity(element))
    if (!existing) return element
    return {
      ...element,
      decision: existing.decision ?? null,
      editedText: existing.editedText || element.detectedText,
    }
  })
}

export function elementIdentity(element) {
  return [
    element?.kind || '',
    element?.normalizedText || element?.detectedText || '',
    Number(element?.pageStart || 0),
    Number(element?.pageEnd || 0),
    Math.round(Number(element?.bbox?.x0 || 0)),
    Math.round(Number(element?.bbox?.y0 || 0)),
  ].join('|')
}

export function elementDecisionText(decision) {
  return (
    {
      keep: '保留',
      ignore: '忽略识别',
      delete: '待删除',
      edit: '待编辑',
    }[decision] || '待确认'
  )
}

export function elementKindText(kind) {
  return { header: '页眉', footerText: '页脚文字', pageNumber: '页码' }[kind] || '未知'
}

export function actionableExistingElements(file, kinds = EXISTING_ELEMENT_KINDS) {
  return (file?.existingElements || []).filter(
    (element) => kinds.includes(element.kind) && ['delete', 'edit'].includes(element.decision),
  )
}

export function mergeRangeSelection(selectedKeys, rows, startIndex, endIndex) {
  const start = Math.max(0, Math.min(startIndex, endIndex))
  const end = Math.min(rows.length - 1, Math.max(startIndex, endIndex))
  const selected = new Set(selectedKeys)
  for (const row of rows.slice(start, end + 1)) {
    if (row?.key) selected.add(row.key)
  }
  return [...selected]
}

// 检测文字排序：拉丁字母开头的文本（专利号等）排在最前，其余按自然序；
// 同文本再按文件名、页段稳定次序，保证“证据X / 证据X译文”这类同族文本相邻。
export function compareDetectedTextRows(a, b) {
  const textA = a.element?.detectedText || ''
  const textB = b.element?.detectedText || ''
  const groupA = /^[A-Za-z]/.test(textA) ? 0 : 1
  const groupB = /^[A-Za-z]/.test(textB) ? 0 : 1
  if (groupA !== groupB) return groupA - groupB
  const byText = naturalCompare(textA, textB)
  if (byText !== 0) return byText
  const byFile = naturalCompare(a.fileName || '', b.fileName || '')
  if (byFile !== 0) return byFile
  return (a.element?.pageStart || 0) - (b.element?.pageStart || 0)
}

/**
 * 检测候选所在的页眉/页脚区域。
 *
 * 页码在页眉和页脚都会出现，而 `kind` 只有 header/footerText/pageNumber 三档，
 * 单靠 kind 无法定位区域——后端删除时按内容流里 Artifact 的实际 region
 * （或普通文本 y 坐标所在 zone）挑选目标列表，前端若按 kind 分流就会把页眉
 * 页码塞进页脚目标里，导致永远匹配不上。
 */
export function detectedElementRegion(candidate, kind = '') {
  const explicit = String(candidate?.region || '')
  if (explicit === 'header' || explicit === 'footer') return explicit
  if (kind === 'header') return 'header'
  if (kind === 'footerText') return 'footer'
  return 'footer'
}

/**
 * 已确认元素的实际区域。新检测结果带 region；历史存档没有该字段时退回 bbox
 * 判定（与内容行的 region 展示保持同一套规则）。
 */
export function elementRegion(element) {
  const explicit = String(element?.region || '')
  if (explicit === 'header' || explicit === 'footer') return explicit
  if (element?.kind === 'header') return 'header'
  if (element?.kind === 'footerText') return 'footer'
  const bbox = element?.bbox
  if (bbox && Number(bbox.height) > 0) {
    return Number(bbox.y0 || 0) < Number(bbox.height) / 2 ? 'header' : 'footer'
  }
  return 'footer'
}
