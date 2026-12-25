import { describe, expect, it } from 'vitest'
import { autoMergeMarks, buildFields, markToRow, normalizeFieldRows } from './useFieldNormalization.js'

function makeRow(overrides = {}) {
  return {
    rowId: 'r1',
    enabled: true,
    type: 'text',
    name: '案号',
    label: '案号',
    semanticKey: '案号',
    text: '（2026）京73行初6803号',
    required: false,
    optionalWhenEmpty: false,
    optionalScope: 'position',
    optionalPrefix: '',
    optionalSuffix: '',
    markId: 'm1',
    markRefs: [{ markId: 'm1', start: null, end: null }],
    // 默认为"用户手动定的名"，保持原有同名合并语义的测试不变；
    // 自动推断场景在各自测试里显式关掉这两个标记。
    _nameManuallySet: true,
    ...overrides,
  }
}

describe('buildFields 同名同类型字段', () => {
  it('合并为一个 fillAllPositions 字段，保留原类型(不改成自引用 reference)', () => {
    const rows = [
      makeRow({ rowId: 'r1', markId: 'm1', markRefs: [{ markId: 'm1', start: null, end: null }] }),
      makeRow({ rowId: 'r2', markId: 'm2', markRefs: [{ markId: 'm2', start: null, end: null }] }),
    ]
    const fields = buildFields(rows)
    expect(fields).toHaveLength(1)
    expect(fields[0].type).toBe('text')
    expect(fields[0].name).toBe('案号')
    expect(fields[0].fillAllPositions).toBe(true)
    expect(fields[0].reference).toBeNull()
    expect(fields[0].marks).toEqual(['m1', 'm2'])
  })

  it('两处同名日期字段同样合并为一个 date 字段', () => {
    const rows = [
      makeRow({
        rowId: 'r1',
        type: 'date',
        name: '日期',
        label: '日期',
        markId: 'm1',
        markRefs: [{ markId: 'm1', start: null, end: null }],
      }),
      makeRow({
        rowId: 'r2',
        type: 'date',
        name: '日期',
        label: '日期',
        markId: 'm2',
        markRefs: [{ markId: 'm2', start: null, end: null }],
      }),
    ]
    const fields = buildFields(rows)
    expect(fields).toHaveLength(1)
    expect(fields[0].type).toBe('date')
    expect(fields[0].fillAllPositions).toBe(true)
  })

  it('单个位置的字段不置 fillAllPositions', () => {
    const fields = buildFields([makeRow()])
    expect(fields).toHaveLength(1)
    expect(fields[0].fillAllPositions).toBe(false)
  })

  it('同名但类型不同的行仍是两个独立字段', () => {
    const rows = [
      makeRow({ rowId: 'r1', type: 'text' }),
      makeRow({
        rowId: 'r2',
        type: 'date',
        name: '案号',
        markId: 'm2',
        markRefs: [{ markId: 'm2', start: null, end: null }],
      }),
    ]
    const fields = buildFields(rows)
    expect(fields).toHaveLength(2)
    expect(fields.map((f) => f.type).sort()).toEqual(['date', 'text'])
    expect(fields.every((f) => !f.fillAllPositions)).toBe(true)
  })

  it('用户显式设置的 reference 字段保留其引用配置', () => {
    const rows = [
      makeRow({ rowId: 'r1', name: '案号' }),
      makeRow({
        rowId: 'r2',
        type: 'reference',
        name: '案号引用',
        label: '案号引用',
        markId: 'm2',
        markRefs: [{ markId: 'm2', start: null, end: null }],
        referenceSourceMode: 'field',
        referenceSourceField: '案号',
        referenceSourceSemanticKey: '',
        referenceSourceIndex: null,
      }),
    ]
    const fields = buildFields(rows)
    expect(fields).toHaveLength(2)
    const ref = fields.find((f) => f.type === 'reference')
    expect(ref.reference).toMatchObject({ sourceMode: 'field', sourceField: '案号' })
  })
})

describe('buildFields 自动推断的同名合并', () => {
  const autoRow = (overrides = {}) => makeRow({ _nameManuallySet: false, _allowSameNameMerge: false, ...overrides })

  it('两处自动推断的同名日期自动加序号（日期、日期2），各自独立填值', () => {
    const rows = [
      autoRow({
        rowId: 'r1',
        type: 'date',
        name: '日期',
        label: '日期',
        semanticKey: '日期',
        markId: 'm1',
        markRefs: [{ markId: 'm1', start: null, end: null }],
      }),
      autoRow({
        rowId: 'r2',
        type: 'date',
        name: '日期',
        label: '日期',
        semanticKey: '日期',
        markId: 'm2',
        markRefs: [{ markId: 'm2', start: null, end: null }],
      }),
    ]
    const fields = buildFields(rows)
    expect(fields).toHaveLength(2)
    expect(fields.map((f) => f.name)).toEqual(['日期', '日期2'])
    expect(fields.map((f) => f.label)).toEqual(['日期', '日期2'])
    expect(fields.every((f) => !f.fillAllPositions)).toBe(true)
    expect(fields[0].marks).toEqual(['m1'])
    expect(fields[1].marks).toEqual(['m2'])
    expect(fields[0].id).not.toBe(fields[1].id)
  })

  it('三处同名依次编号为 日期、日期2、日期3', () => {
    const rows = ['r1', 'r2', 'r3'].map((rowId, i) =>
      autoRow({
        rowId,
        type: 'date',
        name: '日期',
        label: '日期',
        markId: `m${i + 1}`,
        markRefs: [{ markId: `m${i + 1}`, start: null, end: null }],
      }),
    )
    const fields = buildFields(rows)
    expect(fields.map((f) => f.name)).toEqual(['日期', '日期2', '日期3'])
  })

  it('序号避开已占用的名字（已有 日期2 时新同名编为 日期3）', () => {
    const rows = [
      autoRow({
        rowId: 'r1',
        type: 'date',
        name: '日期',
        label: '日期',
        markId: 'm1',
        markRefs: [{ markId: 'm1', start: null, end: null }],
      }),
      autoRow({
        rowId: 'r2',
        type: 'date',
        name: '日期2',
        label: '日期2',
        markId: 'm2',
        markRefs: [{ markId: 'm2', start: null, end: null }],
      }),
      autoRow({
        rowId: 'r3',
        type: 'date',
        name: '日期',
        label: '日期',
        markId: 'm3',
        markRefs: [{ markId: 'm3', start: null, end: null }],
      }),
    ]
    const fields = buildFields(rows)
    expect(fields.map((f) => f.name)).toEqual(['日期', '日期2', '日期3'])
  })

  it('勾选组同名行不加序号，仍合并为一个字段的多个选项', () => {
    const rows = [
      autoRow({
        rowId: 'r1',
        type: 'radio_group',
        name: '授权',
        label: '授权',
        optionId: 'o1',
        optionLabel: '一般授权',
        markId: 'm1',
        markRefs: [{ markId: 'm1', start: null, end: null }],
      }),
      autoRow({
        rowId: 'r2',
        type: 'radio_group',
        name: '授权',
        label: '授权',
        optionId: 'o2',
        optionLabel: '特别授权',
        markId: 'm2',
        markRefs: [{ markId: 'm2', start: null, end: null }],
      }),
    ]
    const fields = buildFields(rows)
    expect(fields).toHaveLength(1)
    expect(fields[0].options).toHaveLength(2)
  })

  it('模板库回读的同名同类型行(_allowSameNameMerge)仍合并为 fillAllPositions', () => {
    const rows = [
      autoRow({
        rowId: 'r1',
        _allowSameNameMerge: true,
        markId: 'm1',
        markRefs: [{ markId: 'm1', start: null, end: null }],
      }),
      autoRow({
        rowId: 'r2',
        _allowSameNameMerge: true,
        markId: 'm2',
        markRefs: [{ markId: 'm2', start: null, end: null }],
      }),
    ]
    const fields = buildFields(rows)
    expect(fields).toHaveLength(1)
    expect(fields[0].fillAllPositions).toBe(true)
    expect(fields[0].marks).toEqual(['m1', 'm2'])
  })

  it('多项是独立规则：普通文本同名行合并，但不设为 fillAllPositions', () => {
    const rows = [
      autoRow({
        rowId: 'r1',
        name: '受托人',
        label: '受托人',
        semanticKey: '律师',
        groupName: '代理人',
        multiple: true,
        itemSeparator: '、',
        repeatSuffix: true,
        markId: 'm1',
        markRefs: [{ markId: 'm1', start: null, end: null }],
      }),
      autoRow({
        rowId: 'r2',
        name: '受托人',
        label: '受托人',
        semanticKey: '律师',
        groupName: '代理人',
        multiple: true,
        itemSeparator: '、',
        repeatSuffix: true,
        markId: 'm2',
        markRefs: [{ markId: 'm2', start: null, end: null }],
      }),
    ]

    const fields = buildFields(rows)
    expect(fields).toHaveLength(1)
    expect(fields[0]).toMatchObject({
      type: 'text',
      name: '受托人',
      groupName: '代理人',
      multiple: true,
      itemSeparator: '、',
      repeatSuffix: true,
      fillAllPositions: false,
    })
    expect(fields[0].marks).toEqual(['m1', 'm2'])
  })

  it('重新编辑模板时保留源前后缀，并单独保存用户修改后的默认文字', () => {
    const field = makeRow({ rowId: 'field', name: '委托人', label: '委托人' })
    const rows = [
      makeRow({
        rowId: 'prefix',
        type: 'prefix',
        text: '被上诉人',
        sourceStructureText: '第三人',
        name: '委托人',
        structureTargetRowId: 'field',
        markId: '',
        markRefs: [],
      }),
      field,
      makeRow({
        rowId: 'suffix',
        type: 'suffix',
        text: '作为委托人',
        sourceStructureText: '委托',
        name: '委托人',
        structureTargetRowId: 'field',
        markId: '',
        markRefs: [],
      }),
    ]

    const fields = buildFields(rows)
    expect(fields).toHaveLength(1)
    expect(fields[0].markRefs[0].optionalRule).toEqual({
      enabled: true,
      removeEmptyPrefix: '第三人',
      removeEmptySuffix: '委托',
      defaultPrefix: '被上诉人',
      defaultSuffix: '作为委托人',
    })
  })
})

describe('autoMergeMarks 与文档顺序排序', () => {
  it('只合并同一段落内相邻标黄片段，不跨段误合并', () => {
    const merged = autoMergeMarks([
      {
        id: 'word/document.xml-p4-r5',
        part: 'word/document.xml',
        paragraphIndex: 4,
        runIndex: 5,
        text: '6',
        context: '（2026）京73行初6506号',
        checkboxLike: false,
      },
      {
        id: 'word/document.xml-p4-r6',
        part: 'word/document.xml',
        paragraphIndex: 4,
        runIndex: 6,
        text: '506',
        context: '（2026）京73行初6506号',
        checkboxLike: false,
      },
      {
        id: 'word/document.xml-p5-r0',
        part: 'word/document.xml',
        paragraphIndex: 5,
        runIndex: 0,
        text: '张三',
        context: '',
        checkboxLike: false,
      },
      {
        id: 'word/document.xml-p6-r1',
        part: 'word/document.xml',
        paragraphIndex: 6,
        runIndex: 1,
        text: '李四',
        context: '',
        checkboxLike: false,
      },
    ])

    expect(merged).toHaveLength(3)
    expect(merged[0].text).toBe('6506')
    expect(merged[1].text).toBe('张三')
    expect(merged[2].text).toBe('李四')
  })

  it('normalizeFieldRows 按全文顺序而非段内 runIndex 排序', () => {
    const documentRuns = [
      { id: 'word/document.xml-p4-r5', paragraphIndex: 4, runIndex: 5, text: '6506' },
      { id: 'word/document.xml-p31-r0', paragraphIndex: 31, runIndex: 0, text: '张三' },
    ]
    const rows = [
      markToRow(
        {
          id: 'word/document.xml-p4-r5',
          part: 'word/document.xml',
          paragraphIndex: 4,
          runIndex: 5,
          text: '6506',
          context: '（2026）京73行初6506号',
          checkboxLike: false,
        },
        0,
      ),
      markToRow(
        {
          id: 'word/document.xml-p31-r0',
          part: 'word/document.xml',
          paragraphIndex: 31,
          runIndex: 0,
          text: '张三',
          context: '签收人：张三',
          checkboxLike: false,
        },
        1,
      ),
    ]

    const normalized = normalizeFieldRows(rows, documentRuns)
    expect(normalized.map((r) => r.text)).toEqual(['6506', '张三'])
    expect(normalized[0].name).toBe('案号')
  })
})
