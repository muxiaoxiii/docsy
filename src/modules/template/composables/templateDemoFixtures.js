/**
 * DEV-only demo fixtures for `?ui-demo=build` and `?ui-demo=fill`.
 * Kept separate from production template state so release bundles stay lean.
 */
import { referenceSourceKey } from './fieldRowUtils.js'

export function shouldUseFillUiDemo() {
  return import.meta.env.DEV && new window.URLSearchParams(window.location.search).get('ui-demo') === 'fill'
}

export function shouldUseBuildUiDemo() {
  return import.meta.env.DEV && new window.URLSearchParams(window.location.search).get('ui-demo') === 'build'
}

export function applyBuildUiDemo(ctx) {
  const demoMarks = [
    { id: 'build-p1-r1', text: '上海澄明科技有限公司', context: '原告：', checkboxLike: false },
    { id: 'build-p2-r1', text: '杭州远川网络有限公司', context: '被告：', checkboxLike: false },
    { id: 'build-p3-r1', text: '上海市浦东新区人民法院', context: '受理法院：', checkboxLike: false },
    { id: 'build-p4-r1', text: '（2026）沪0115民初12345号', context: '案号：', checkboxLike: false },
    { id: 'build-p5-r1', text: '2026年8月18日', context: '开庭日期：', checkboxLike: false },
    { id: 'build-p6-r1', text: '□', context: '是否申请财产保全：', checkboxLike: true, optionLabel: '申请财产保全' },
  ].map((mark, index) => ({ ...mark, displayId: mark.id, part: 'document', runIndex: index * 2 + 1 }))

  const fieldDefinitions = [
    { type: 'text', name: '原告', label: '原告', required: true },
    { type: 'text', name: '被告', label: '被告', required: true },
    { type: 'text', name: '受理法院', label: '受理法院', required: true },
    { type: 'text', name: '案号', label: '案号', required: false, optionalWhenEmpty: true, optionalPrefix: '案号：' },
    { type: 'date', name: '开庭日期', label: '开庭日期', required: false, dateFormat: 'cn' },
    { type: 'checkbox', name: '申请财产保全', label: '申请财产保全', required: false },
  ]

  ctx.sourceDocx.value = '/Users/demo/民事起诉状-标黄版.docx'
  ctx.templateName.value = '民事起诉状'
  ctx.marks.value = demoMarks
  ctx.documentRuns.value = demoMarks.flatMap((mark, index) => [
    { id: `build-p${index + 1}-r0`, paragraphIndex: index, text: mark.context },
    { id: mark.id, paragraphIndex: index, text: mark.text, highlighted: true },
  ])
  ctx.documentText.value = demoMarks.map((mark) => `${mark.context}${mark.text}`).join('\n')
  ctx.fieldRows.value = demoMarks.map((mark, index) => {
    const def = fieldDefinitions[index]
    return {
      rowId: `demo:${mark.id}`,
      displayId: mark.id,
      markId: mark.id,
      markRefs: [{ markId: mark.id, start: null, end: null }],
      markSegments: [{ markId: mark.id, text: mark.text }],
      charStart: null,
      charEnd: null,
      text: mark.text,
      context: mark.context,
      enabled: true,
      type: def.type,
      name: def.name,
      label: def.label,
      semanticKey: def.name,
      groupName: '',
      multiple: false,
      itemSeparator: '',
      repeatPrefix: false,
      repeatSuffix: false,
      required: def.required,
      optionalWhenEmpty: Boolean(def.optionalWhenEmpty),
      optionalScope: 'position',
      optionalPrefix: def.optionalPrefix || '',
      optionalSuffix: '',
      optionId: def.type === 'checkbox' ? 'opt_1' : '',
      optionLabel: mark.optionLabel || '',
      checkedText: '☑',
      uncheckedText: '□',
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
  })
  ctx.activeTab.value = 'build'
}

export function applyFillUiDemo(ctx) {
  const demoManifest = {
    name: '民事起诉状',
    fields: [
      { id: 'plaintiff', name: '原告', label: '原告', semanticKey: '当事人', type: 'text', required: true, markRefs: [{ markId: 'demo-p0-r1', tag: 'plaintiff' }] },
      { id: 'defendant', name: '被告', label: '被告', semanticKey: '当事人', type: 'text', required: true, markRefs: [{ markId: 'demo-p1-r1', tag: 'defendant' }] },
      { id: 'court', name: '受理法院', label: '受理法院', semanticKey: '法院', type: 'text', required: true, markRefs: [{ markId: 'demo-p2-r1', tag: 'court' }] },
      { id: 'case_no', name: '案号', label: '案号', semanticKey: '案号', type: 'text', required: false, markRefs: [{ markId: 'demo-p3-r1', tag: 'case_no' }] },
      { id: 'hearing_date', name: '开庭日期', label: '开庭日期', semanticKey: '日期', type: 'date', dateFormat: 'cn', required: false, markRefs: [{ markId: 'demo-p4-r1', tag: 'hearing_date' }] },
      { id: 'claims', name: '诉讼请求', label: '诉讼请求', semanticKey: '诉讼请求', type: 'textarea', required: false, markRefs: [{ markId: 'demo-p5-r1', tag: 'claims' }] },
    ],
    filenameTemplate: {
      tokens: [
        { id: 't1', type: 'preset', value: '模板名' },
        { id: 't2', type: 'literal', value: '-' },
        { id: 't3', type: 'field', value: '原告' },
      ],
    },
  }
  ctx.templateLibrary.value = [
    { name: '民事起诉状', path: '/demo/民事起诉状.docsytpl', fieldCount: 6, updated: '2026-12-20', manifest: demoManifest },
    { name: '授权委托书', path: '/demo/授权委托书.docsytpl', fieldCount: 4, updated: '2026-12-18', manifest: demoManifest },
  ]
  ctx.templatePath.value = '/demo/民事起诉状.docsytpl'
  ctx.templateManifest.value = demoManifest
  ctx.loadFilenameTokens(demoManifest)
  ctx.resetFormValues(demoManifest.fields)
  ctx.formValues.plaintiff = '上海澄明科技有限公司'
  ctx.formValues.defendant = '杭州远川网络有限公司'
  ctx.formValues.court = '上海市浦东新区人民法院'
  ctx.fillSourceRuns.value = [
    { id: 'demo-p0-r0', paragraphIndex: 0, text: '原告：' },
    { id: 'demo-p0-r1', paragraphIndex: 0, text: '{{plaintiff}}' },
    { id: 'demo-p1-r0', paragraphIndex: 1, text: '被告：' },
    { id: 'demo-p1-r1', paragraphIndex: 1, text: '{{defendant}}' },
    { id: 'demo-p2-r0', paragraphIndex: 2, text: '受理法院：' },
    { id: 'demo-p2-r1', paragraphIndex: 2, text: '{{court}}' },
    { id: 'demo-p3-r0', paragraphIndex: 3, text: '案号：' },
    { id: 'demo-p3-r1', paragraphIndex: 3, text: '{{case_no}}' },
    { id: 'demo-p4-r0', paragraphIndex: 4, text: '开庭日期：' },
    { id: 'demo-p4-r1', paragraphIndex: 4, text: '{{hearing_date}}' },
    { id: 'demo-p5-r0', paragraphIndex: 5, text: '诉讼请求：' },
    { id: 'demo-p5-r1', paragraphIndex: 5, text: '{{claims}}' },
  ]
  ctx.fillDocumentRuns.value = [...ctx.fillSourceRuns.value]
  ctx.buildLocalFillPreview()
  ctx.activeTab.value = 'render'
}
