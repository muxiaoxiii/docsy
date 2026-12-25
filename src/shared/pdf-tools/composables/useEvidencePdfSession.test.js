import { describe, expect, it } from 'vitest'
import {
  assignPageRanges,
  buildEvidencePdfRulePayload,
  buildFileContentRows,
  resolveHeaderFooterItems,
  contentRowDisplayText,
  contentRowNumberRange,
  existingContentRange,
  buildHeaderFooterItems,
  buildHeaderText,
  buildMergeOutputPath,
  buildOutputDir,
  canWriteFooter,
  canWriteHeader,
  candidateTargetRange,
  clearStaleKeepInsertFlags,
  createDefaultHeaderGroup,
  createDefaultFooterTextGroup,
  createDefaultPageNumberGroup,
  createEvidenceFile,
  detectKeepInsertConflicts,
  expandPlaceholders,
  naturalCompare,
  pageNumberTemplateWithShowTotal,
  pageRangeText,
  resolveTextTemplate,
  sortByNatural,
  toChineseNumber,
  totalPages,
  updatePageRanges,
} from './useEvidencePdfSession.js'
import { detectedElementFromCandidate } from './existingPdfElements.js'

const baseRules = {
  normalizeA4: false,
  a4Orientation: 'preserve',
  a4ContentRotation: 'none',
  a4ContentMarginMm: 10,
  rasterDpi: 200,
  cleanupHeaderEnabled: true,
  cleanupFooterEnabled: true,
  cleanupHeaderHeightMm: 18,
  cleanupFooterHeightMm: 18,
  headerMode: 'per_file',
  headerText: '',
  headerAlign: 'right',
  headerFontSize: 10,
  headerMarginMm: 10,
  footerEnabled: true,
  footerText: '{page}/{total}',
  footerAlign: 'center',
  footerFontSize: 9,
  footerMarginMm: 10,
  removeAnnotations: false,
  annotationKinds: [],
  outputMode: 'files_only',
}

const noInsertionRules = {
  ...baseRules,
  headerMode: 'none',
  footerEnabled: false,
}

describe('Evidence PDF session helpers', () => {
  it('assigns continuous page ranges without mutating source files', () => {
    const files = [
      { ...createEvidenceFile('/tmp/证据1.pdf'), pages: 3 },
      { ...createEvidenceFile('/tmp/证据2.pdf'), pages: 2 },
    ]

    const ranged = assignPageRanges(files)

    expect(ranged[0].pageStart).toBe(1)
    expect(ranged[0].pageEnd).toBe(3)
    expect(ranged[1].pageStart).toBe(4)
    expect(ranged[1].pageEnd).toBe(6 - 1)
    expect(files[1].pageStart).toBe(1)
    expect(files[1].pageEnd).toBe(0)
    expect(pageRangeText(ranged[1])).toBe('4-5')
    expect(totalPages(files)).toBe(5)
  })

  it('updates page ranges in place for editable UI rows', () => {
    const files = [
      { ...createEvidenceFile('/tmp/证据1.pdf'), pages: 3 },
      { ...createEvidenceFile('/tmp/证据2.pdf'), pages: 2 },
    ]

    const updated = updatePageRanges(files)

    expect(updated[0]).toBe(files[0])
    expect(files[0].pageStart).toBe(1)
    expect(files[0].pageEnd).toBe(3)
    expect(files[1].pageStart).toBe(4)
    expect(files[1].pageEnd).toBe(5)
  })

  it('builds per-file headers and merged total page footer jobs', () => {
    const files = [
      { ...createEvidenceFile('/case/合同.pdf'), pages: 2, header: '证据1 合同' },
      { ...createEvidenceFile('/case/付款.pdf'), pages: 4, header: '证据2 付款' },
    ]

    const items = buildHeaderFooterItems(files, baseRules, '/out')

    expect(items).toHaveLength(2)
    expect(items[0].header.text).toBe('证据1 合同')
    expect(items[0].pageStart).toBe(1)
    expect(items[0].totalPages).toBe(6)
    expect(items[1].pageStart).toBe(3)
    expect(items[1].footer.text).toBe('{page}/{total}')
    expect(items[1].outputPath).toBe('/out/付款_processed.pdf')
  })

  it('keeps an intentionally blank per-file header', () => {
    const file = { ...createEvidenceFile('/case/合同.pdf'), header: '' }

    expect(buildHeaderText(file, 0, baseRules)).toBe('')
  })

  it('sorts Chinese file labels in natural numeric order', () => {
    const values = ['证据11-1.pdf', '证据2.pdf', '证据1.pdf', '证据10.pdf']

    expect([...values].sort(naturalCompare)).toEqual(['证据1.pdf', '证据2.pdf', '证据10.pdf', '证据11-1.pdf'])
  })

  it('sorts rows by natural values while preserving ties', () => {
    const rows = [{ name: '1-10' }, { name: '1-2' }, { name: '11-20' }, { name: '1-2' }]

    expect(sortByNatural(rows, (row) => row.name).map((row) => row.name)).toEqual(['1-2', '1-2', '1-10', '11-20'])
    expect(sortByNatural(rows, (row) => row.name, 'descending').map((row) => row.name)).toEqual([
      '11-20',
      '1-10',
      '1-2',
      '1-2',
    ])
  })

  it('supports per-file footer overrides including blank values', () => {
    const files = [
      { ...createEvidenceFile('/case/合同.pdf'), pages: 2, footer: '第{page}页' },
      { ...createEvidenceFile('/case/付款.pdf'), pages: 4, footer: '' },
    ]

    const items = buildHeaderFooterItems(files, baseRules, '/out')

    expect(items[0].footer.text).toBe('第{page}页')
    expect(items[1].footer).toBeNull()
  })

  it('keeps detected old text separate from new header and footer insertion', () => {
    const files = [
      {
        ...createEvidenceFile('/case/合同.pdf'),
        pages: 2,
        header: 'new header',
        footer: 'new footer',
        existingHeaderText: 'old plain header',
        existingFooterText: 'old plain footer',
        existingHeaderArtifact: false,
        existingFooterArtifact: false,
      },
    ]

    const items = buildHeaderFooterItems(files, baseRules, '/out')

    expect(canWriteHeader(files[0])).toBe(true)
    expect(canWriteFooter(files[0])).toBe(true)
    expect(items[0].cleanup.plainHeaderTargets).toHaveLength(0)
    expect(items[0].cleanup.plainFooterTargets).toHaveLength(0)
    expect(items[0].header.text).toBe('new header')
    expect(items[0].footer.text).toBe('new footer')
  })

  it('rejects header and footer write checks without an input path', () => {
    expect(canWriteHeader(null)).toBe(false)
    expect(canWriteFooter({})).toBe(false)
  })

  it('converts confirmed plain text headers and footers into cleanup targets plus independent overlays', () => {
    const files = [
      {
        ...createEvidenceFile('/case/合同.pdf'),
        pages: 3,
        existingHeaderText: 'new header',
        existingHeaderTargetText: 'old plain header',
        existingHeaderNormalizedText: 'oldplainheader',
        existingHeaderPageStart: 1,
        existingHeaderPageEnd: 3,
        existingFooterText: 'new footer',
        existingFooterTargetText: '1/3',
        existingFooterNormalizedText: '{page}/{total}',
        existingFooterPageStart: 1,
        existingFooterPageEnd: 3,
        convertPlainHeader: true,
        convertPlainFooter: true,
      },
    ]

    const items = buildHeaderFooterItems(files, noInsertionRules, '/out')

    expect(canWriteHeader(files[0])).toBe(true)
    expect(canWriteFooter(files[0])).toBe(true)
    expect(items[0].header).toBeNull()
    expect(items[0].footer).toBeNull()
    expect(items[0].extraOverlays.map((item) => item.text)).toEqual(['new header', 'new footer'])
    expect(items[0].extraOverlays[0]).toMatchObject({ pageStart: 1, pageEnd: 3 })
    expect(items[0].extraOverlays[1]).toMatchObject({ pageStart: 1, pageEnd: 3 })
    expect(items[0].cleanup.plainHeaderTargets[0]).toMatchObject({
      text: 'old plain header',
      normalizedText: 'oldplainheader',
      pageStart: 1,
      pageEnd: 3,
    })
    expect(items[0].cleanup.plainFooterTargets[0]).toMatchObject({
      text: '1/3',
      normalizedText: '{page}/{total}',
      pageStart: 1,
      pageEnd: 3,
    })
  })

  it('uses edited plain text header as replacement while deleting the original detected target', () => {
    const files = [
      {
        ...createEvidenceFile('/case/测试页眉3.pdf'),
        pages: 1,
        existingHeaderText: '新测试页眉3',
        existingHeaderTargetText: '测试页眉3',
        existingHeaderNormalizedText: '测试页眉3',
        existingHeaderBBox: {
          x0: 505,
          y0: 15,
          x1: 578,
          y1: 35,
          page: 1,
          width: 595,
          height: 842,
        },
        convertPlainHeader: true,
      },
    ]

    const items = buildHeaderFooterItems(files, baseRules, '/out')

    expect(items[0].cleanup.plainHeaderTargets[0]).toMatchObject({
      text: '测试页眉3',
      normalizedText: '测试页眉3',
      pageStart: 1,
      pageEnd: 1,
    })
    expect(items[0].cleanup.plainHeaderTargets[0].bbox).toMatchObject({ x0: 505, y0: 15 })
    expect(items[0].header.text).toBe('证据1')
    expect(items[0].extraOverlays[0].text).toBe('新测试页眉3')
    expect(items[0].extraOverlays[0].align).toBe('right')
    expect(items[0].extraOverlays[0].fontSize).toBeCloseTo(11.6, 2)
    expect(items[0].extraOverlays[0].marginMm).toBeCloseTo(12.347, 2)
  })

  it('keeps existing page number separate from existing footer text when editing old page numbers', () => {
    const files = [
      {
        ...createEvidenceFile('/case/测试页眉3.pdf'),
        pages: 1,
        existingFooterText: '页脚说明',
        existingFooterTargetText: '页脚说明',
        existingFooterNormalizedText: '页脚说明',
        existingFooterBBox: {
          x0: 50,
          y0: 800,
          x1: 120,
          y1: 820,
          page: 1,
          width: 595,
          height: 842,
        },
        existingPageNumberText: '第1页',
        existingPageNumberTargetText: '1',
        existingPageNumberNormalizedText: '{page}',
        existingPageNumberBBox: {
          x0: 535,
          y0: 806,
          x1: 545,
          y1: 820,
          page: 1,
          width: 595,
          height: 842,
        },
        convertPlainPageNumber: true,
      },
    ]

    const items = buildHeaderFooterItems(files, noInsertionRules, '/out')

    expect(items[0].cleanup.plainFooterTargets).toHaveLength(1)
    expect(items[0].cleanup.plainFooterTargets[0]).toMatchObject({
      text: '1',
      normalizedText: '{page}',
    })
    expect(items[0].extraOverlays).toHaveLength(1)
    expect(items[0].extraOverlays[0]).toMatchObject({
      region: 'footer',
      text: '第1页',
      align: 'right',
      fontSize: 10.08,
    })
  })

  it('can delete a confirmed plain text header without inserting a replacement', () => {
    const files = [
      {
        ...createEvidenceFile('/case/合同.pdf'),
        pages: 2,
        header: '',
        existingHeaderText: 'old plain header',
        existingHeaderPageStart: 1,
        existingHeaderPageEnd: 2,
        convertPlainHeader: true,
      },
    ]

    const items = buildHeaderFooterItems(files, baseRules, '/out')

    expect(items[0].cleanup.plainHeaderTargets).toHaveLength(1)
    expect(items[0].header).toBeNull()
  })

  it('can explicitly delete existing standard headers without inserting replacements', () => {
    const files = [
      {
        ...createEvidenceFile('/case/合同.pdf'),
        pages: 2,
        existingHeaderText: 'old standard header',
        existingHeaderArtifact: true,
        removeExistingHeader: true,
      },
    ]

    const items = buildHeaderFooterItems(
      files,
      {
        ...baseRules,
        headerMode: 'none',
        footerEnabled: false,
        cleanupHeaderEnabled: false,
        cleanupFooterEnabled: false,
      },
      '/out',
    )

    expect(items[0].cleanup.headerEnabled).toBe(true)
    expect(items[0].cleanup.forceDeleteHeader).toBe(true)
    expect(items[0].header).toBeNull()
  })

  it('can delete existing standard headers before inserting replacements', () => {
    const files = [
      {
        ...createEvidenceFile('/case/合同.pdf'),
        pages: 2,
        header: 'new header',
        existingHeaderText: 'old standard header',
        existingHeaderArtifact: true,
        removeExistingHeader: true,
      },
    ]

    const items = buildHeaderFooterItems(files, baseRules, '/out')

    expect(items[0].cleanup.forceDeleteHeader).toBe(true)
    expect(items[0].header.text).toBe('new header')
  })

  it('keeps overlay task for standard artifact header and footer edits', () => {
    const files = [
      {
        ...createEvidenceFile('/case/合同.pdf'),
        pages: 2,
        header: 'new header',
        footer: 'new footer',
        existingHeaderText: 'old standard header',
        existingFooterText: 'old standard footer',
        existingHeaderArtifact: true,
        existingFooterArtifact: true,
      },
    ]

    const items = buildHeaderFooterItems(files, baseRules, '/out')

    expect(canWriteHeader(files[0])).toBe(true)
    expect(canWriteFooter(files[0])).toBe(true)
    expect(items[0].cleanup.headerEnabled).toBe(false)
    expect(items[0].cleanup.footerEnabled).toBe(false)
    expect(items[0].header.text).toBe('new header')
    expect(items[0].footer.text).toBe('new footer')
  })

  it('edits standard existing header/footer separately from newly inserted text', () => {
    const files = [
      {
        ...createEvidenceFile('/case/合同.pdf'),
        pages: 2,
        header: 'new header',
        footer: 'new footer',
        existingHeaderText: 'edited old header',
        existingFooterText: 'edited old footer',
        existingHeaderTargetText: 'old standard header',
        existingFooterTargetText: 'old standard footer',
        existingHeaderArtifact: true,
        existingFooterArtifact: true,
        existingHeaderEdited: true,
        existingFooterEdited: true,
      },
    ]

    const items = buildHeaderFooterItems(files, baseRules, '/out')

    expect(items[0].cleanup.headerEnabled).toBe(true)
    expect(items[0].cleanup.footerEnabled).toBe(true)
    expect(items[0].cleanup.headerReplacement.text).toBe('edited old header')
    expect(items[0].cleanup.footerReplacement.text).toBe('edited old footer')
    expect(items[0].header.text).toBe('new header')
    expect(items[0].footer.text).toBe('new footer')
  })

  it('expands repeating detected header/footer targets to the full file', () => {
    expect(
      candidateTargetRange(
        {
          pageRange: { start: 1, end: 20 },
          repeating: true,
        },
        159,
      ),
    ).toEqual({ start: 1, end: 159 })

    expect(
      candidateTargetRange(
        {
          pageRange: { start: 3, end: 5 },
          repeating: false,
        },
        159,
      ),
    ).toEqual({ start: 3, end: 5 })
  })

  it('can number footers per file instead of continuously', () => {
    const files = [
      { ...createEvidenceFile('/case/合同.pdf'), pages: 2, header: '证据1 合同' },
      { ...createEvidenceFile('/case/付款.pdf'), pages: 4, header: '证据2 付款' },
    ]
    // 连续方式没有全局默认：每个文件单独编号通过单条规则单独设置
    for (const file of files) {
      file.pageNumberGroups = [
        {
          ...createDefaultPageNumberGroup(),
          numbering: { source: 'custom', pageStart: 1, sequence: 'per-file', totalMode: 'per-file' },
        },
      ]
    }

    const items = buildHeaderFooterItems(
      files,
      {
        ...baseRules,
        pageNumberEnabled: true,
      },
      '/out',
    )

    // job 基准始终是全局物理页码；单文件编号通过规则 sequence='per-file' + numberOffset 表达
    expect(items[0].pageStart).toBe(1)
    expect(items[0].totalPages).toBe(6)
    expect(items[1].pageStart).toBe(3)
    expect(items[1].totalPages).toBe(6)
    const pnOverlay = items[1].extraOverlays.find((o) => o.artifactKind === 'PageNumber')
    expect(pnOverlay).toBeTruthy()
    expect(pnOverlay.sequence).toBe('per-file')
    // 物理页 3 → 显示编号 1（每个文件重新从 1 编号）
    expect(pnOverlay.numberOffset).toBe(-2)
  })

  it('falls back to legacy global pageStart for old groups without their own start', () => {
    const files = [
      { ...createEvidenceFile('/case/合同.pdf'), pages: 2 },
      { ...createEvidenceFile('/case/付款.pdf'), pages: 4 },
    ]
    // 旧数据：跟随全局的页码规则 numbering.pageStart 为 null，回落到旧全局值
    for (const file of files) {
      file.pageNumberGroups = [
        {
          ...createDefaultPageNumberGroup(),
          numbering: { source: 'default', pageStart: null, sequence: null, totalMode: null },
        },
      ]
    }

    const items = buildHeaderFooterItems(
      files,
      {
        ...baseRules,
        pageNumberEnabled: true,
        numberingDefaults: { evidenceStart: 21, pageStart: 181 },
      },
      '/out',
    )

    // 第一个文件页码从 181 开始：物理页 1 → 显示 181，offset 180
    const pn = items[0].extraOverlays.find((o) => o.artifactKind === 'PageNumber')
    expect(pn).toBeTruthy()
    expect(pn.numberOffset).toBe(180)
    expect(pn.numberTotal).toBe(186)
  })

  it('keeps the rule-owned pageStart when stale global defaults are present', () => {
    // 新数据：页码起始收归规则自含（默认 1），残留的 defaults.pageStart 不再生效
    const files = [{ ...createEvidenceFile('/case/合同.pdf'), pages: 2 }]

    const items = buildHeaderFooterItems(
      files,
      {
        ...baseRules,
        pageNumberEnabled: true,
        numberingDefaults: { evidenceStart: 21, pageStart: 181 },
      },
      '/out',
    )

    const pn = items[0].extraOverlays.find((o) => o.artifactKind === 'PageNumber')
    expect(pn).toBeTruthy()
    expect(pn.numberOffset).toBe(0)
    expect(pn.numberTotal).toBe(2)
  })

  it('forwards global evidence start into per-file headers', () => {
    const files = [
      { ...createEvidenceFile('/case/合同.pdf'), pages: 1 },
      { ...createEvidenceFile('/case/付款.pdf'), pages: 1 },
    ]

    const items = buildHeaderFooterItems(
      files,
      {
        ...baseRules,
        headerMode: 'per_file',
        numberingDefaults: { evidenceStart: 21, pageStart: 1 },
      },
      '/out',
    )

    expect(items[0].header.text).toBe('证据21')
    expect(items[1].header.text).toBe('证据22')
  })

  it('lets a page number group override global numbering per rule', () => {
    const file = { ...createEvidenceFile('/case/合同.pdf'), pages: 3 }
    file.pageNumberGroups = [
      {
        ...createDefaultPageNumberGroup(),
        numbering: { source: 'custom', pageStart: 5, sequence: 'continuous', totalMode: 'combined' },
      },
    ]

    const items = buildHeaderFooterItems(
      [file],
      {
        ...baseRules,
        pageNumberEnabled: true,
        numberingDefaults: { evidenceStart: 1, pageStart: 100 },
      },
      '/out',
    )

    const pn = items[0].extraOverlays.find((o) => o.artifactKind === 'PageNumber')
    expect(pn).toBeTruthy()
    expect(pn.numberOffset).toBe(4)
    expect(pn.numberTotal).toBe(7)
  })

  it('builds a business-level evidence PDF rules payload', () => {
    const files = [
      { ...createEvidenceFile('/case/合同.pdf'), pages: 2, header: '证据1 合同' },
      { ...createEvidenceFile('/case/付款.pdf'), pages: 4, header: '证据2 付款' },
    ]

    const payload = buildEvidencePdfRulePayload(files, baseRules, '/out')

    expect(payload.items).toHaveLength(2)
    expect(payload.session.totalPages).toBe(6)
    expect(payload.session.items[0].evidenceLabel).toBe('证据1 合同')
    expect(payload.session.items[1].pageStart).toBe(3)
    expect(payload.session.headerRule.mode).toBe('per_file')
    expect(payload.session.outputRule.outputDir).toBe('/out')
    expect(payload.session.outputRule.outputMode).toBe('files_only')
    expect(payload.merge.enabled).toBe(false)
    expect(payload.session.annotationRule.removeAnnotations).toBe(false)
  })

  it('supports merge-only output mode in the business payload', () => {
    const files = [
      { ...createEvidenceFile('/case/合同.pdf'), pages: 2, header: '证据1 合同' },
      { ...createEvidenceFile('/case/付款.pdf'), pages: 4, header: '证据2 付款' },
    ]

    const payload = buildEvidencePdfRulePayload(
      files,
      {
        ...baseRules,
        outputMode: 'merge_only',
        mergeFileName: '提交证据.pdf',
      },
      '/out',
    )

    expect(payload.merge.enabled).toBe(true)
    expect(payload.merge.outputMode).toBe('merge_only')
    expect(payload.merge.outputPath).toBe('/out/提交证据.pdf')
    expect(payload.session.outputRule.mergeAfterProcessing).toBe(true)
  })

  it('builds merge output path for processed evidence packages', () => {
    const files = [{ ...createEvidenceFile('/case/合同.pdf'), pages: 2 }]

    expect(buildMergeOutputPath(files, '/out', '证据包')).toBe('/out/证据包.pdf')
    expect(buildMergeOutputPath(files, '', 'final.pdf')).toBe('/case/final.pdf')
    expect(buildOutputDir(files, '')).toBe('/case')
    expect(buildOutputDir([{ path: '/case/a.pdf' }, { path: '/other/b.pdf' }], '')).toBe('/case/_docsy_pdf_processed')
    expect(buildHeaderFooterItems(files, baseRules, '')[0].outputPath).toMatch(/^\/case\/[^/]+\.pdf$/)
  })

  it('keeps common header naming modes deterministic', () => {
    const file = createEvidenceFile('/case/鉴定意见.pdf')

    expect(buildHeaderText(file, 0, { ...baseRules, headerMode: 'filename' })).toBe('鉴定意见')
    expect(buildHeaderText(file, 0, { ...baseRules, headerMode: 'custom', headerText: '' })).toBe('')
    expect(buildHeaderText(file, 0, { ...baseRules, headerMode: 'custom', headerText: '固定说明' })).toBe('固定说明')
    expect(buildHeaderText(file, 2, { ...baseRules, headerMode: 'custom', headerText: '证据[##]-[文件名]' })).toBe(
      '证据03-鉴定意见',
    )
    expect(buildHeaderText(file, 10, { ...baseRules, headerMode: 'custom', headerText: '证据[中文序号]' })).toBe(
      '证据十一',
    )
    expect(buildHeaderText(file, 2, { ...baseRules, headerMode: 'filename', headerPrefix: '证据[##]-' })).toBe(
      '证据03-鉴定意见',
    )
    expect(buildHeaderText(file, 2, { ...baseRules, headerMode: 'prefix_seq', headerText: '原告' })).toBe('原告证据3')
  })

  it('expands continuous page number placeholders', () => {
    expect(expandPlaceholders('第{page}页，共{total}页', 7, 31)).toBe('第7页，共31页')
    expect(expandPlaceholders('{range}', 7, 31)).toBe('7/31')
  })

  it('formats Chinese numbers used by evidence headers', () => {
    expect(toChineseNumber(1)).toBe('一')
    expect(toChineseNumber(10)).toBe('十')
    expect(toChineseNumber(11)).toBe('十一')
    expect(toChineseNumber(23)).toBe('二十三')
  })

  it('creates evidence files with default per-file groups', () => {
    const file = createEvidenceFile('/case/合同.pdf')
    expect(file.headerGroups).toHaveLength(1)
    expect(file.headerGroups[0].id).toBe('h1')
    expect(file.footerTextGroups[0].id).toBe('ft1')
    expect(file.pageNumberGroups[0].template).toBe('{page}/{total}')
    expect(file.selectedHeaderGroupId).toBe('h1')
    expect(file.selectedPageNumberGroupId).toBe('pn1')
  })

  it('renders the selected group as main slot and other groups as extra overlays only', () => {
    const file = createEvidenceFile('/case/合同.pdf')
    file.pages = 2
    file.headerGroups = [
      createDefaultHeaderGroup(),
      { ...createDefaultHeaderGroup(), id: 'h2', label: '页眉 2', mode: 'custom', text: '第二组' },
    ]
    file.headerGroups[0].mode = 'custom'
    file.headerGroups[0].text = '第一组'
    file.selectedHeaderGroupId = 'h2'

    const items = buildHeaderFooterItems(
      [file],
      {
        ...baseRules,
        headerMode: 'custom',
        headerInsertEnabled: true,
        footerInsertEnabled: false,
        pageNumberEnabled: false,
      },
      '/out',
    )
    expect(items[0].header.text).toBe('第二组')
    const extraHeaders = items[0].extraOverlays.filter((o) => o.region === 'header')
    expect(extraHeaders).toHaveLength(1)
    expect(extraHeaders[0].text).toBe('第一组')
  })

  it('strips {total} from page number templates when showTotal is off', () => {
    const file = createEvidenceFile('/case/合同.pdf')
    file.pages = 3
    const items = buildHeaderFooterItems(
      [file],
      {
        ...baseRules,
        footerInsertEnabled: false,
        footerEnabled: true,
        pageNumberEnabled: true,
        pageNumberShowTotal: false,
      },
      '/out',
    )
    const pn = items[0].extraOverlays.find((o) => o.artifactKind === 'PageNumber')
    expect(pn).toBeTruthy()
    expect(pn.text).not.toContain('{total}')
    expect(pn.text).toBe('{page}')
  })

  it('builds content rows in kind order and skips disabled kinds', () => {
    const file = createEvidenceFile('/case/合同.pdf')
    file.footerTextGroups[0].text = '内部资料'
    const rules = {
      insertHeaderFooterEnabled: true,
      headerInsertEnabled: true,
      footerInsertEnabled: true,
      pageNumberEnabled: true,
    }
    const rows = buildFileContentRows(file, 0, rules)
    const kinds = rows.map((r) => r.kind)
    expect(kinds).toEqual(['header', 'footerText', 'pageNumber'])
    expect(rows[0].source).toBe('new')
    expect(rows[0].status).toBe('pending-write')

    // header disabled → no header row
    const noHeader = buildFileContentRows(file, 0, { ...rules, headerInsertEnabled: false })
    expect(noHeader.some((r) => r.kind === 'header')).toBe(false)

    // master switch off → empty
    expect(buildFileContentRows(file, 0, { ...rules, insertHeaderFooterEnabled: false })).toEqual([])
  })

  it('merges detected existing elements into content rows with pending status', () => {
    const file = createEvidenceFile('/case/合同.pdf')
    file.existingElements = [
      { kind: 'header', decision: 'edit', detectedText: '旧页眉', editedText: '新页眉文字', id: 'e1' },
      { kind: 'pageNumber', decision: 'delete', detectedText: '1/13 页', id: 'e2' },
    ]
    const rules = {
      insertHeaderFooterEnabled: true,
      headerInsertEnabled: true,
      footerInsertEnabled: true,
      pageNumberEnabled: true,
    }
    const rows = buildFileContentRows(file, 0, rules)
    const existingHeader = rows.find((r) => r.id === 'existing-e1')
    const existingPn = rows.find((r) => r.id === 'existing-e2')
    expect(existingHeader).toBeTruthy()
    expect(existingHeader.source).toBe('existing')
    expect(existingHeader.status).toBe('pending-edit')
    expect(existingHeader.text).toBe('新页眉文字')
    expect(existingPn.status).toBe('pending-delete')
  })

  it('resolveTextTemplate expands [文件名] and [序号] tokens in footer text', () => {
    const file = { ...createEvidenceFile('/case/鉴定意见.pdf'), pages: 2 }

    expect(resolveTextTemplate('[文件名]', file, 0)).toBe('鉴定意见')
    expect(resolveTextTemplate('证据[序号]-[文件名]', file, 2)).toBe('证据3-鉴定意见')
    expect(resolveTextTemplate('[##]号文件', file, 0)).toBe('01号文件')
    expect(resolveTextTemplate('[中文序号]', file, 9)).toBe('十')
    expect(resolveTextTemplate('', file, 0)).toBe('')
    expect(resolveTextTemplate(null, file, 0)).toBe('')
  })

  it('footer text in content rows uses resolved template', () => {
    const file = createEvidenceFile('/case/合同.pdf')
    file.footerTextGroups[0].text = '证据[序号]-[文件名]'
    const rules = {
      insertHeaderFooterEnabled: true,
      headerInsertEnabled: false,
      footerInsertEnabled: true,
      pageNumberEnabled: false,
    }
    const rows = buildFileContentRows(file, 2, rules)
    const footerRow = rows.find((r) => r.kind === 'footerText')
    expect(footerRow).toBeTruthy()
    expect(footerRow.text).toBe('证据3-合同')
  })

  it('createDefaultHeaderGroup and createDefaultFooterTextGroup include pageStart/pageEnd', () => {
    const hg = createDefaultHeaderGroup()
    const ftg = createDefaultFooterTextGroup()
    expect(hg.pageStart).toBe(1)
    expect(hg.pageEnd).toBe(0)
    expect(ftg.pageStart).toBe(1)
    expect(ftg.pageEnd).toBe(0)
  })

  it('content rows include pageStart/pageEnd from groups', () => {
    const file = createEvidenceFile('/case/合同.pdf')
    file.headerGroups[0].pageStart = 3
    file.headerGroups[0].pageEnd = 5
    const rules = {
      insertHeaderFooterEnabled: true,
      headerInsertEnabled: true,
      footerInsertEnabled: false,
      pageNumberEnabled: false,
    }
    const rows = buildFileContentRows(file, 0, rules)
    expect(rows[0].pageStart).toBe(3)
    expect(rows[0].pageEnd).toBe(5)
  })

  it('header overlay respects group page range', () => {
    const file = createEvidenceFile('/case/合同.pdf')
    file.pages = 10
    file.headerGroups = [
      { ...createDefaultHeaderGroup(), mode: 'custom', text: '前5页', pageStart: 1, pageEnd: 5 },
      { ...createDefaultHeaderGroup(), id: 'h2', mode: 'custom', text: '后5页', pageStart: 6, pageEnd: 10 },
    ]
    file.selectedHeaderGroupId = 'h1'

    const items = buildHeaderFooterItems(
      [file],
      {
        ...baseRules,
        headerMode: 'custom',
        headerInsertEnabled: true,
        footerInsertEnabled: false,
        pageNumberEnabled: false,
      },
      '/out',
    )

    expect(items[0].header.text).toBe('前5页')
    expect(items[0].header.pageStart).toBe(1)
    expect(items[0].header.pageEnd).toBe(5)
    const extra = items[0].extraOverlays.find((o) => o.text === '后5页')
    expect(extra).toBeTruthy()
    expect(extra.pageStart).toBe(6)
    expect(extra.pageEnd).toBe(10)
  })

  it('per-file header sequence honors a custom start (numeric and chinese)', () => {
    const files = [createEvidenceFile('/case/合同.pdf'), createEvidenceFile('/case/付款.pdf')]
    const group = { ...createDefaultHeaderGroup(), mode: 'per_file', perFileSeqStart: 3 }
    const rules = { ...baseRules, headerMode: 'per_file', headerInsertEnabled: true, footerEnabled: false }

    const items = buildHeaderFooterItems(files, { ...rules, _globalApply: true, _globalHeaderGroup: group }, '/out')
    expect(items[0].header.text).toBe('证据3')
    expect(items[1].header.text).toBe('证据4')

    const cnGroup = { ...group, perFileSeqType: 'chinese' }
    const cnItems = buildHeaderFooterItems(files, { ...rules, _globalApply: true, _globalHeaderGroup: cnGroup }, '/out')
    expect(cnItems[0].header.text).toBe('证据三')
    expect(cnItems[1].header.text).toBe('证据四')

    // Legacy groups without perFileSeqStart keep starting from 1
    const legacyGroup = { ...createDefaultHeaderGroup(), mode: 'per_file' }
    delete legacyGroup.perFileSeqStart
    const legacyItems = buildHeaderFooterItems(
      files,
      { ...rules, _globalApply: true, _globalHeaderGroup: legacyGroup },
      '/out',
    )
    expect(legacyItems[0].header.text).toBe('证据1')
  })

  it('respects a disabled global header group even when a legacy mode disagrees', () => {
    const file = createEvidenceFile('/case/合同.pdf')
    file.pages = 1
    const staleGroup = { ...createDefaultHeaderGroup(), mode: 'none' }
    const items = buildHeaderFooterItems(
      [file],
      {
        ...baseRules,
        _globalApply: true,
        _globalHeaderGroup: staleGroup,
        headerInsertEnabled: true,
        headerMode: 'per_file',
        footerEnabled: false,
      },
      '/out',
    )

    expect(items[0].header).toBeNull()
  })

  it('page number content row uses the same rule-contained sequence as export', () => {
    // The old group.sequence field is retained for saved-file compatibility.
    const file = createEvidenceFile('/case/合同.pdf')
    const rules = {
      insertHeaderFooterEnabled: true,
      headerInsertEnabled: false,
      footerInsertEnabled: false,
      pageNumberEnabled: true,
      pageNumberSequence: 'per-file',
    }
    file.pageNumberGroups[0].numbering.sequence = 'per-file'
    const rows = buildFileContentRows(file, 0, rules)
    const pn = rows.find((r) => r.kind === 'pageNumber')
    expect(pn.sequence).toBe('per-file')
    // The raw group keeps the file's own value so in-place editing still works
    expect(pn.group.sequence).toBe('continuous')
  })

  it('hides the main header on an exception page range and segments the rest', () => {
    const file = { ...createEvidenceFile('/case/合同.pdf'), pages: 5 }
    const items = buildHeaderFooterItems(
      [file],
      {
        ...baseRules,
        footerEnabled: false,
        insertExceptions: [
          {
            kinds: ['header'],
            scope: { type: 'global', start: 2, end: 3, fileIds: [] },
            overrides: { enabled: false },
          },
        ],
      },
      '/out',
    )

    // 主项让位给分段；第 1 页和第 4-5 页各一段 HeaderText
    expect(items[0].header).toBeNull()
    const segments = items[0].extraOverlays.filter((o) => o.artifactKind === 'HeaderText')
    expect(segments).toHaveLength(2)
    expect(segments[0]).toMatchObject({ pageStart: 1, pageEnd: 1, text: '证据1' })
    expect(segments[1]).toMatchObject({ pageStart: 4, pageEnd: 5, text: '证据1' })
  })

  it('overrides header text inside the exception range only', () => {
    const file = { ...createEvidenceFile('/case/合同.pdf'), pages: 3 }
    const items = buildHeaderFooterItems(
      [file],
      {
        ...baseRules,
        footerEnabled: false,
        insertExceptions: [
          {
            kinds: ['header'],
            scope: { type: 'global', start: 2, end: 2, fileIds: [] },
            overrides: { headerText: '补充[文件名]', align: 'center' },
          },
        ],
      },
      '/out',
    )

    const segments = items[0].extraOverlays.filter((o) => o.artifactKind === 'HeaderText')
    expect(segments).toHaveLength(3)
    expect(segments[1]).toMatchObject({ pageStart: 2, pageEnd: 2, text: '补充合同', align: 'center' })
    expect(segments[0].align).toBe('right')
  })

  it('hides footer text for the scoped file only', () => {
    const keep = { ...createEvidenceFile('/case/合同.pdf'), pages: 2 }
    const hidden = { ...createEvidenceFile('/case/付款.pdf'), pages: 2 }
    const items = buildHeaderFooterItems(
      [keep, hidden],
      {
        ...baseRules,
        headerInsertEnabled: false,
        footerInsertEnabled: true,
        pageNumberEnabled: false,
        footerTextContent: '机密',
        insertExceptions: [
          {
            kinds: ['footerText'],
            scope: { type: 'file', start: 1, end: 2, fileIds: ['/case/付款.pdf'] },
            overrides: { enabled: false },
          },
        ],
      },
      '/out',
    )

    expect(items[0].footer?.text).toBe('机密')
    // 被隐藏的文件：主项为 null 且没有任何 FooterText 分段
    expect(items[1].footer).toBeNull()
    expect(items[1].extraOverlays.filter((o) => o.artifactKind === 'FooterText')).toHaveLength(0)
  })

  it('applies a multi-kind exception to both header and page number', () => {
    const file = { ...createEvidenceFile('/case/合同.pdf'), pages: 3 }
    const items = buildHeaderFooterItems(
      [file],
      {
        ...baseRules,
        pageNumberEnabled: true,
        insertExceptions: [
          {
            kinds: ['header', 'pageNumber'],
            scope: { type: 'global', start: 1, end: 1, fileIds: [] },
            overrides: { enabled: false, count: false },
          },
        ],
      },
      '/out',
    )

    const headerSegments = items[0].extraOverlays.filter((o) => o.artifactKind === 'HeaderText')
    expect(items[0].header).toBeNull()
    expect(headerSegments).toHaveLength(1)
    expect(headerSegments[0]).toMatchObject({ pageStart: 2, pageEnd: 3 })
    // 页码第 1 页不显示且不计数：第 2 页编号 1，总页数 2
    const pn = items[0].extraOverlays.filter((o) => o.artifactKind === 'PageNumber')
    expect(pn).toHaveLength(1)
    expect(pn[0]).toMatchObject({ pageStart: 2, pageEnd: 3, numberOffset: -1, numberTotal: 2 })
  })

  it('still applies legacy per-group page number exceptions alongside shared ones', () => {
    const file = { ...createEvidenceFile('/case/合同.pdf'), pages: 3 }
    file.pageNumberGroups = [
      {
        ...createDefaultPageNumberGroup(),
        exceptions: [
          { scope: { type: 'global', start: 1, end: 1, fileIds: [] }, overrides: { enabled: false, count: true } },
        ],
      },
    ]
    const items = buildHeaderFooterItems(
      [file],
      {
        ...baseRules,
        headerInsertEnabled: false,
        pageNumberEnabled: true,
        insertExceptions: [
          {
            kinds: ['pageNumber'],
            scope: { type: 'global', start: 3, end: 3, fileIds: [] },
            overrides: { enabled: false, count: true },
          },
        ],
      },
      '/out',
    )

    // 旧例外隐藏第 1 页（仍计数）、共享例外隐藏第 3 页：只有第 2 页出页码
    const pn = items[0].extraOverlays.filter((o) => o.artifactKind === 'PageNumber')
    expect(pn).toHaveLength(1)
    expect(pn[0]).toMatchObject({ pageStart: 2, pageEnd: 2 })
  })

  it('does not let exceptions reach outside the group base page range', () => {
    const file = { ...createEvidenceFile('/case/合同.pdf'), pages: 5 }
    file.headerGroups = [{ ...createDefaultHeaderGroup(), mode: 'per_file', pageStart: 2, pageEnd: 4 }]
    const items = buildHeaderFooterItems(
      [file],
      {
        ...baseRules,
        footerEnabled: false,
        insertExceptions: [
          {
            kinds: ['header'],
            scope: { type: 'global', start: 1, end: 5, fileIds: [] },
            overrides: { enabled: false },
          },
        ],
      },
      '/out',
    )

    // 基础范围 2-4 全部隐藏，范围外的第 1、5 页本来就没有页眉
    expect(items[0].header).toBeNull()
    expect(items[0].extraOverlays.filter((o) => o.artifactKind === 'HeaderText')).toHaveLength(0)
  })

  it('suppresses new header injection only when suppressNewHeader is set and keep remains', () => {
    const files = [
      {
        ...createEvidenceFile('/case/doc1.pdf'),
        pages: 3,
        keepExistingHeader: true,
        suppressNewHeader: true,
      },
      {
        ...createEvidenceFile('/case/doc2.pdf'),
        pages: 2,
        keepExistingHeader: true,
        suppressNewHeader: false,
      },
      {
        ...createEvidenceFile('/case/doc3.pdf'),
        pages: 2,
        keepExistingHeader: false,
        suppressNewHeader: true,
      },
    ]
    const rules = {
      ...baseRules,
      headerInsertEnabled: true,
      headerMode: 'filename',
    }
    const items = buildHeaderFooterItems(files, rules, '/out')
    expect(items[0].header).toBeNull()
    expect(items[1].header?.text).toBe('doc2')
    expect(items[2].header?.text).toBe('doc3')
  })

  it('clears stale suppress flags when keep is removed', () => {
    const files = [
      {
        ...createEvidenceFile('/case/doc1.pdf'),
        pages: 1,
        keepExistingHeader: false,
        removeExistingHeader: false,
        suppressNewHeader: true,
        allowOverlapHeader: true,
      },
      {
        ...createEvidenceFile('/case/doc2.pdf'),
        pages: 1,
        keepExistingHeader: true,
        suppressNewHeader: true,
      },
    ]
    clearStaleKeepInsertFlags(files)
    expect(files[0].suppressNewHeader).toBe(false)
    expect(files[0].allowOverlapHeader).toBe(false)
    expect(files[1].suppressNewHeader).toBe(true)
  })

  it('detects potential keep-insert conflicts across files', () => {
    const files = [
      {
        ...createEvidenceFile('/case/doc1.pdf'),
        pages: 3,
        keepExistingHeader: true,
        existingHeaderText: '国家知识产权局',
      },
      {
        ...createEvidenceFile('/case/doc2.pdf'),
        pages: 2,
      },
    ]
    const rules = {
      ...baseRules,
      headerInsertEnabled: true,
      headerMode: 'filename',
    }
    const conflicts = detectKeepInsertConflicts(files, rules)
    expect(conflicts.length).toBe(1)
    expect(conflicts[0].region).toBe('header')
    expect(conflicts[0].existingText).toBe('国家知识产权局')
    expect(conflicts[0].newText).toBe('doc1')
    expect(conflicts[0].action).toBe('suppress')
  })

  it('detects footer group and page number group conflicts', () => {
    const files = [
      {
        ...createEvidenceFile('/case/doc1.pdf'),
        pages: 2,
        keepExistingFooter: true,
        existingFooterText: '原页脚',
        keepExistingPageNumber: true,
        existingPageNumberText: '1/2',
      },
    ]
    const rules = {
      ...baseRules,
      headerInsertEnabled: false,
      headerMode: 'none',
      footerInsertEnabled: true,
      footerTextContent: '',
      footerTextGroups: [{ id: 'ft1', enabled: true, text: '机密文件' }],
      pageNumberEnabled: true,
      pageNumberGroups: [{ id: 'pn1', enabled: true, template: '第{page}页' }],
      _globalApply: true,
      _globalFooterTextGroup: { id: 'ft1', enabled: true, text: '机密文件' },
      _globalPageNumberGroup: { id: 'pn1', enabled: true, template: '第{page}页' },
    }
    const conflicts = detectKeepInsertConflicts(files, rules)
    const regions = conflicts.map((item) => item.region).sort()
    expect(regions).toEqual(['footer', 'pageNumber'])
    expect(conflicts.find((item) => item.region === 'footer')?.newText).toBe('机密文件')
  })

  it('detects keep-insert conflicts from existingElements keep decision', () => {
    const file = {
      ...createEvidenceFile('/case/doc1.pdf'),
      pages: 2,
      existingElements: [{ kind: 'header', decision: 'keep', detectedText: '原件页眉' }],
      existingHeaderText: '原件页眉',
    }
    const rules = {
      ...baseRules,
      headerInsertEnabled: true,
      headerMode: 'filename',
    }
    const conflicts = detectKeepInsertConflicts([file], rules)
    expect(conflicts).toHaveLength(1)
    expect(conflicts[0].existingText).toBe('原件页眉')
    expect(conflicts[0].newText).toBe('doc1')
  })
})

describe('file list reflects live output numbering', () => {
  it('derives editable list rows from the same resolved overlays sent to export', () => {
    const files = ['/case/甲.pdf', '/case/乙.pdf'].map((path) => ({ ...createEvidenceFile(path), pages: 3 }))
    const h1 = { ...createDefaultHeaderGroup(), mode: 'custom', text: '基础页眉' }
    const h2 = { ...createDefaultHeaderGroup(), id: 'h2', mode: 'custom', text: '仅乙', fileIds: [files[1].path] }
    const ft = { ...createDefaultFooterTextGroup(), text: '页脚', pageStart: 2 }
    const pn = {
      ...createDefaultPageNumberGroup(),
      region: 'header',
      numbering: { pageStart: 5, sequence: 'per-file', totalMode: 'file' },
    }
    const rules = {
      _globalApply: true,
      _globalHeaderGroup: h1,
      headerGroups: [h1, h2],
      headerInsertEnabled: true,
      _globalFooterTextGroup: ft,
      footerTextGroups: [ft],
      footerInsertEnabled: true,
      _globalPageNumberGroup: pn,
      pageNumberGroups: [pn],
      pageNumberEnabled: true,
      insertExceptions: [
        {
          kinds: ['header'],
          scope: { type: 'file', start: 2, end: 2, fileIds: [files[0].path] },
          overrides: { headerText: '第二页例外' },
        },
      ],
    }
    const resolved = resolveHeaderFooterItems(files, rules)
    const jobs = buildHeaderFooterItems(files, rules)
    for (const [index, entry] of resolved.entries()) {
      expect(entry.job).toEqual(jobs[index])
      expect(entry.job.records).toBeUndefined()
      const rows = buildFileContentRows(files[index], index, rules, files, entry).filter((row) => row.source === 'new')
      expect(rows.map((row) => row.id).sort()).toEqual(
        entry.records.map((record) => `${record.kind}-${record.group.id}`).sort(),
      )
      for (const record of entry.records) {
        const row = rows.find((item) => item.group === record.group)
        expect(row).toBeTruthy()
        if (record.kind === 'pageNumber') expect(row.numberOverlays).toEqual(record.overlays)
        else if (record.segmented) expect(row.textSegments).toEqual(record.overlays)
        else expect(row.text).toBe(record.overlays[0].text)
      }
    }
    expect(resolved[0].records.find((record) => record.group === h1).overlays.map((item) => item.text)).toContain(
      '第二页例外',
    )
    expect(resolved[0].records.some((record) => record.group === h2)).toBe(false)
    expect(resolved[1].records.some((record) => record.group === h2)).toBe(true)
  })
  it('does not report a header conflict when that rule excludes the file', () => {
    const file = {
      ...createEvidenceFile('/case/a.pdf'),
      pages: 2,
      keepExistingHeader: true,
      existingHeaderText: '旧页眉',
    }
    const group = { ...createDefaultHeaderGroup(), mode: 'custom', text: '新页眉', fileIds: ['/case/other.pdf'] }
    const rules = {
      _globalApply: true,
      _globalHeaderGroup: group,
      headerGroups: [group],
      headerInsertEnabled: true,
      pageNumberEnabled: false,
    }
    expect(buildHeaderFooterItems([file], rules)[0].header).toBeNull()
    expect(detectKeepInsertConflicts([file], rules)).toEqual([])
  })
  it('does not report a conflict when new content and retained content have disjoint page ranges', () => {
    const file = {
      ...createEvidenceFile('/case/a.pdf'),
      pages: 5,
      existingElements: [{ kind: 'header', decision: 'keep', detectedText: '旧页眉', pageStart: 1, pageEnd: 2 }],
    }
    const group = { ...createDefaultHeaderGroup(), mode: 'custom', text: '新页眉', pageStart: 3 }
    const rules = {
      _globalApply: true,
      _globalHeaderGroup: group,
      headerGroups: [group],
      headerInsertEnabled: true,
      pageNumberEnabled: false,
    }
    expect(detectKeepInsertConflicts([file], rules)).toEqual([])
  })
  it('retains a non-selected enabled footer when the selected footer is empty', () => {
    const file = { ...createEvidenceFile('/case/a.pdf'), pages: 2 }
    const empty = { ...createDefaultFooterTextGroup(), id: 'f1', text: '' }
    const other = { ...createDefaultFooterTextGroup(), id: 'f2', text: '页脚二' }
    const rules = {
      _globalApply: true,
      footerInsertEnabled: true,
      _globalFooterTextGroup: empty,
      footerTextGroups: [empty, other],
    }
    const job = buildHeaderFooterItems([file], rules)[0]
    expect(job.footer).toBeNull()
    expect(job.extraOverlays.map((item) => item.text)).toContain('页脚二')
    expect(
      buildFileContentRows(file, 0, rules, [file])
        .filter((row) => row.kind === 'footerText' && row.source === 'new')
        .map((row) => row.text),
    ).toEqual(['页脚二'])
  })
  it('keeps each file header when the selected file changes in non-global mode', () => {
    const a = { ...createEvidenceFile('/case/甲.pdf'), pages: 3 }
    const b = { ...createEvidenceFile('/case/乙.pdf'), pages: 3 }
    a.headerGroups[0].mode = 'filename'
    b.headerGroups[0].mode = 'custom'
    b.headerGroups[0].text = '乙自定义'
    for (const [mode, text] of [
      ['filename', ''],
      ['custom', '乙自定义'],
    ]) {
      const rules = { _globalApply: false, headerMode: mode, headerText: text, headerInsertEnabled: true }
      expect(buildHeaderFooterItems([a, b], rules).map((job) => job.header?.text)).toEqual(['甲', '乙自定义'])
      expect(buildHeaderText(b, 1, rules)).toBe('乙自定义')
      expect(
        buildFileContentRows(b, 1, rules, [a, b]).find((row) => row.kind === 'header' && row.source === 'new').text,
      ).toBe('乙自定义')
    }
  })
  it('writes a footer from its start through the last page and preserves a zero offset', () => {
    const file = { ...createEvidenceFile('/case/甲.pdf'), pages: 8 }
    const group = { ...createDefaultFooterTextGroup(), text: '页脚', pageStart: 3, pageEnd: 0, offsetXMm: 0 }
    const job = buildHeaderFooterItems([file], {
      _globalApply: true,
      _globalFooterTextGroup: group,
      footerTextGroups: [group],
      footerInsertEnabled: true,
      footerOffsetXMm: 15,
    })[0]
    expect(job.footer).toMatchObject({ pageStart: 3, pageEnd: 8, offsetXMm: 0 })
  })
  it('keeps a new header on its configured position and pages when editing an old header', () => {
    const file = {
      ...createEvidenceFile('/case/甲.pdf'),
      pages: 4,
      convertPlainHeader: true,
      existingHeaderText: '修改后的旧页眉',
      existingHeaderPageStart: 2,
      existingHeaderPageEnd: 2,
      existingHeaderBBox: { x0: 10, x1: 70, y0: 10, y1: 20, width: 600, height: 800 },
    }
    const group = { ...createDefaultHeaderGroup(), mode: 'custom', text: '新页眉', align: 'right' }
    const job = buildHeaderFooterItems([file], {
      _globalApply: true,
      _globalHeaderGroup: group,
      headerGroups: [group],
      headerInsertEnabled: true,
    })[0]
    expect(job.header).toMatchObject({ text: '新页眉', align: 'right' })
    expect(job.header.pageStart).toBeUndefined()
    expect(job.extraOverlays[0]).toMatchObject({ text: '修改后的旧页眉', align: 'left', pageStart: 2, pageEnd: 2 })
  })
  it('does not report a new page-number conflict after page numbers are disabled', () => {
    const file = {
      ...createEvidenceFile('/case/a.pdf'),
      pages: 2,
      keepExistingPageNumber: true,
      existingPageNumberText: '1',
    }
    const rules = {
      _globalApply: true,
      pageNumberEnabled: false,
      footerEnabled: false,
      headerInsertEnabled: false,
      pageNumberGroups: [createDefaultPageNumberGroup()],
    }
    expect(detectKeepInsertConflicts([file], rules)).toEqual([])
  })
  it('uses the global per-file header override for fallback and conflict text', () => {
    const file = {
      ...createEvidenceFile('/case/a.pdf'),
      pages: 2,
      keepExistingHeader: true,
      existingHeaderText: '旧页眉',
    }
    const group = {
      ...createDefaultHeaderGroup(),
      mode: 'per_file',
      fileHeaderOverrides: { '/case/a.pdf': '指定页眉' },
    }
    const rules = {
      _globalApply: true,
      _globalHeaderGroup: group,
      headerGroups: [group],
      headerInsertEnabled: true,
      headerMode: 'per_file',
      numberingDefaults: { evidenceStart: 21 },
    }
    expect(buildHeaderText(file, 0, rules)).toBe('指定页眉')
    expect(detectKeepInsertConflicts([file], rules)[0].newText).toBe('指定页眉')
  })
  it('uses the global groups and starting numbers for every file and matches export segments', () => {
    const files = [createEvidenceFile('/case/甲.pdf'), createEvidenceFile('/case/乙.pdf')]
    files[0].pages = 27
    files[1].pages = 72
    const header = { ...createDefaultHeaderGroup(), mode: 'per_file' }
    const pageNumber = createDefaultPageNumberGroup()
    pageNumber.numbering.pageStart = 492
    const rules = {
      _globalApply: true,
      _globalHeaderGroup: header,
      _globalPageNumberGroup: pageNumber,
      headerGroups: [header],
      pageNumberGroups: [pageNumber],
      footerTextGroups: [],
      headerMode: 'per_file',
      headerInsertEnabled: true,
      pageNumberEnabled: true,
      footerInsertEnabled: false,
      pageNumberShowTotal: false,
      numberingDefaults: { evidenceStart: 21, pageStart: 1 },
    }
    for (const start of [492, 650]) {
      pageNumber.numbering.pageStart = start
      const jobs = buildHeaderFooterItems(files, rules)
      files.forEach((file, index) => {
        const rows = buildFileContentRows(file, index, rules, files)
        expect(rows.find((row) => row.kind === 'header').text).toBe(`证据${21 + index}`)
        expect(rows.find((row) => row.kind === 'header').text).toBe(jobs[index].header.text)
        const row = rows.find((row) => row.kind === 'pageNumber')
        expect(row.numberOverlays).toEqual(jobs[index].extraOverlays.filter((o) => o.artifactKind === 'PageNumber'))
        const offset = index ? 27 : 0
        const ranged = { ...file, pageStart: offset + 1 }
        expect(contentRowDisplayText(row, ranged)).toBe(`${start + offset}–${start + offset + file.pages - 1}`)
        expect(contentRowNumberRange(row, ranged)).toBe(contentRowDisplayText(row, ranged))
      })
    }
    pageNumber.numbering.sequence = 'per-file'
    const rows = buildFileContentRows(files[1], 1, rules, files)
    expect(
      contentRowDisplayText(
        rows.find((row) => row.kind === 'pageNumber'),
        { ...files[1], pageStart: 28 },
      ),
    ).toBe('650–721')
  })

  it('shares exclusion and custom-format page segments with export', () => {
    const file = createEvidenceFile('/case/甲.pdf')
    file.pages = 5
    file.pageNumberGroups[0].numbering.pageStart = 492
    file.pageNumberGroups[0].template = '第{page}页'
    const rules = {
      headerInsertEnabled: false,
      footerInsertEnabled: false,
      pageNumberEnabled: true,
      pageNumberShowTotal: false,
      insertExceptions: [
        { kind: 'pageNumber', action: 'exclude', scope: 'all', pageStart: 2, pageEnd: 2, count: false },
      ],
    }
    const rows = buildFileContentRows(file, 0, rules, [file])
    const job = buildHeaderFooterItems([file], rules)[0]
    expect(rows[0].numberOverlays).toEqual(job.extraOverlays.filter((o) => o.artifactKind === 'PageNumber'))
    expect(contentRowDisplayText(rows[0], file)).toContain('492')
    expect(contentRowDisplayText(rows[0], file)).toContain('495')
  })
})

it('shows observed existing page-number endpoints without inventing continuous values', () => {
  const row = {
    kind: 'pageNumber',
    text: '492',
    element: {
      detectedText: '492',
      pageStart: 1,
      pageEnd: 27,
      pageSamples: [
        { page: 1, text: '492' },
        { page: 27, text: '518' },
      ],
    },
  }
  expect(existingContentRange(row)).toBe('492–518')
  row.element.pageSamples[1].text = '530'
  expect(existingContentRange(row)).toBe('492–530')
  row.element.pageSamples = []
  expect(existingContentRange(row)).toBe('492')
  row.element.sequenceStable = true
  row.element.count = 27
  expect(existingContentRange(row)).toBe('492–518')
})

it('hides fully excluded text rules in the list and reflects partial text exceptions', () => {
  const file = createEvidenceFile('/case/甲.pdf')
  file.pages = 3
  const rules = {
    headerInsertEnabled: true,
    headerMode: 'custom',
    footerInsertEnabled: false,
    pageNumberEnabled: false,
    insertExceptions: [{ kinds: ['header'], scope: { type: 'file', start: 1, end: 3 }, overrides: { enabled: false } }],
  }
  file.headerGroups[0].text = '新页眉'
  expect(buildFileContentRows(file, 0, rules, [file])).toEqual([])
  rules.insertExceptions[0].scope.end = 1
  const row = buildFileContentRows(file, 0, rules, [file])[0]
  expect(contentRowDisplayText(row, file)).toBe('新页眉 [2–3页]')
})

it('does not display or export a disabled global page-number section', () => {
  const file = createEvidenceFile('/case/甲.pdf')
  file.pages = 3
  const pn = createDefaultPageNumberGroup()
  const rules = {
    _globalApply: true,
    _globalPageNumberGroup: pn,
    pageNumberGroups: [pn],
    pageNumberEnabled: false,
    headerInsertEnabled: false,
    footerInsertEnabled: false,
  }
  expect(buildFileContentRows(file, 0, rules)).toEqual([])
  expect(buildHeaderFooterItems([file], rules)[0].extraOverlays).toEqual([])
})

describe('complete per-file header overrides', () => {
  it('keeps edited text literal without repeating prefixes and lets untouched rows follow numbering', () => {
    const files = ['/case/甲.pdf', '/case/乙.pdf'].map((path) => ({ ...createEvidenceFile(path), pages: 3 }))
    const group = {
      ...createDefaultHeaderGroup(),
      mode: 'per_file',
      perFilePrefix: '证据',
      prefix: '【',
      suffix: '】',
      fileHeaderOverrides: { '/case/甲.pdf': '【专属页眉】' },
    }
    const rules = {
      ...baseRules,
      _globalApply: true,
      _globalHeaderGroup: group,
      headerGroups: [group],
      headerMode: 'per_file',
      headerInsertEnabled: true,
      footerInsertEnabled: false,
      pageNumberEnabled: false,
      numberingDefaults: { evidenceStart: 21 },
    }
    let jobs = buildHeaderFooterItems(files, rules)
    expect(jobs.map((job) => job.header.text)).toEqual(['【专属页眉】', '【证据22】'])
    expect(files.map((file, index) => buildFileContentRows(file, index, rules, files)[0].text)).toEqual([
      '【专属页眉】',
      '【证据22】',
    ])
    rules.numberingDefaults.evidenceStart = 41
    jobs = buildHeaderFooterItems(files, rules)
    expect(jobs.map((job) => job.header.text)).toEqual(['【专属页眉】', '【证据42】'])
    const reordered = buildHeaderFooterItems([...files].reverse(), rules)
    expect(reordered.map((job) => job.header.text)).toEqual(['【证据41】', '【专属页眉】'])
  })
  it('keeps explicit page exceptions and scopes separate from an individual header override', () => {
    const file = { ...createEvidenceFile('/case/甲.pdf'), pages: 3 }
    const group = {
      ...createDefaultHeaderGroup(),
      mode: 'custom',
      text: '普通页眉',
      fileHeaderOverrides: { [file.path]: '专属页眉' },
    }
    const rules = {
      ...baseRules,
      _globalApply: true,
      _globalHeaderGroup: group,
      headerGroups: [group],
      headerMode: 'custom',
      headerInsertEnabled: true,
      footerInsertEnabled: false,
      pageNumberEnabled: false,
      insertExceptions: [
        { kinds: ['header'], scope: { type: 'file', start: 2, end: 2 }, overrides: { headerText: '第二页例外' } },
      ],
    }
    const job = buildHeaderFooterItems([file], rules)[0]
    expect(job.header).toBeNull()
    expect(
      job.extraOverlays
        .filter((item) => item.region === 'header')
        .map((item) => [item.pageStart, item.pageEnd, item.text]),
    ).toEqual([
      [1, 1, '专属页眉'],
      [2, 2, '第二页例外'],
      [3, 3, '专属页眉'],
    ])
    const row = buildFileContentRows(file, 0, rules, [file])[0]
    expect(contentRowDisplayText(row, file)).toContain('第二页例外')
  })
  it('allows a complete manual header to repair a legacy filename rule without affecting other files', () => {
    const file = { ...createEvidenceFile('/case/只有一段.pdf'), pages: 1 }
    const group = {
      ...createDefaultHeaderGroup(),
      mode: 'filename_extract',
      filenameExtraction: { separator: '-', start: 2, end: 2 },
      fileHeaderOverrides: { [file.path]: '手动页眉' },
    }
    const rules = {
      ...baseRules,
      _globalApply: true,
      _globalHeaderGroup: group,
      headerGroups: [group],
      headerMode: 'filename_extract',
      headerInsertEnabled: true,
      footerInsertEnabled: false,
      pageNumberEnabled: false,
    }
    expect(buildEvidencePdfRulePayload([file], rules).items[0].header.text).toBe('手动页眉')
    delete group.fileHeaderOverrides[file.path]
    expect(() => buildEvidencePdfRulePayload([file], rules)).toThrow('只有 1 段')
  })
  it('rejects an empty stored per-file header rather than silently omitting it', () => {
    const file = { ...createEvidenceFile('/case/甲.pdf'), pages: 1 }
    const group = {
      ...createDefaultHeaderGroup(),
      mode: 'custom',
      text: '正常页眉',
      fileHeaderOverrides: { [file.path]: '' },
    }
    const rules = {
      ...baseRules,
      _globalApply: true,
      _globalHeaderGroup: group,
      headerGroups: [group],
      headerMode: 'custom',
      headerInsertEnabled: true,
      footerInsertEnabled: false,
      pageNumberEnabled: false,
    }
    expect(() => buildEvidencePdfRulePayload([file], rules)).toThrow('页眉不能为空')
  })
})

describe('header-region plain page number deletion (evidence33)', () => {
  const headerPageNumberCandidate = {
    text: '2',
    normalizedText: '{page}',
    region: 'header',
    pageRange: { start: 2, end: 5 },
    count: 4,
    repeating: true,
    positionStable: true,
    positionSpread: 0,
    sequenceStable: true,
    labels: ['page-number'],
    confidence: 1,
    bbox: {
      x0: 294.7101,
      y0: 14.45225,
      x1: 300.57593,
      y1: 26.22605,
      page: 2,
      width: 595.22,
      height: 842,
    },
    source: 'content-text',
    sequenceForm: 'arabic',
    hasTotal: false,
  }

  it('routes a confirmed header page number into the plain header cleanup targets', () => {
    const element = { ...detectedElementFromCandidate(headerPageNumberCandidate, 'pageNumber'), decision: 'delete' }
    const file = { ...createEvidenceFile('/case/证据33.pdf'), pages: 75, existingElements: [element] }
    const items = buildHeaderFooterItems([file], noInsertionRules, '/out')

    expect(items[0].cleanup.plainHeaderTargets).toHaveLength(1)
    expect(items[0].cleanup.plainHeaderTargets[0]).toMatchObject({
      text: '2',
      normalizedText: '{page}',
      pageStart: 2,
      pageEnd: 5,
    })
  })

  it('preserves region=header and marginXMm=0 when editing a header-zone page number element', () => {
    const element = {
      ...detectedElementFromCandidate(headerPageNumberCandidate, 'pageNumber'),
      decision: 'edit',
      editedText: 'P.{page}',
    }
    const file = { ...createEvidenceFile('/case/证据33.pdf'), pages: 5, existingElements: [element] }
    const items = buildHeaderFooterItems([file], noInsertionRules, '/out')
    const replacement = items[0].extraOverlays.find((o) => o.text === 'P.{page}')
    expect(replacement).toBeTruthy()
    expect(replacement.region).toBe('header')
    expect(replacement.marginXMm).toBe(0)
  })
})

describe('pageNumberTemplateWithShowTotal covers all built-in formats', () => {
  it('strips total tokens cleanly without leaving dangling slashes or empty parentheses', () => {
    expect(pageNumberTemplateWithShowTotal('第{page}页（共{total}页）', false)).toBe('第{page}页')
    expect(pageNumberTemplateWithShowTotal('-{page}/{total}-', false)).toBe('-{page}-')
    expect(pageNumberTemplateWithShowTotal('— {page} / {total} —', false)).toBe('— {page} —')
    expect(pageNumberTemplateWithShowTotal('（{page}/{total}）', false)).toBe('（{page}）')
    expect(pageNumberTemplateWithShowTotal('[{page}/{total}]', false)).toBe('[{page}]')
    expect(pageNumberTemplateWithShowTotal('p.{page}/{total}', false)).toBe('p.{page}')
  })
})
