// Keep this list aligned with OfficeOutputFormat::parse in markdown/mod.rs.
// PDF is an input-only text extraction path, not a Markdown export format.
export const MARKDOWN_OUTPUT_FORMATS = Object.freeze([
  { value: 'docx', label: 'Word' },
  { value: 'xlsx', label: 'Excel' },
  { value: 'pptx', label: 'PowerPoint' },
  { value: 'html', label: '网页' },
])

export const DEFAULT_DOCX_STYLE = 'legal'

export const DOCX_STYLE_PRESETS = Object.freeze([
  {
    value: 'legal',
    label: '法律文书（默认）',
    fontTag: '仿宋',
    hint: '仿宋正文 + Times New Roman + 首行缩进两字符，适合合同、起诉状等正式法律文书',
    swatches: Object.freeze(['#1a1a1a', '#e7e6e6', '#bfbfbf']),
  },
  {
    value: 'classic',
    label: '公文经典',
    fontTag: '宋体',
    hint: '宋体正文 + Times New Roman + 标准黑白公文版式，端庄凝重',
    swatches: Object.freeze(['#000000', '#ededed', '#b8b8b8']),
  },
  {
    value: 'professional',
    label: '商务深蓝',
    fontTag: '宋体',
    hint: '宋体正文 + Times New Roman + 商务深蓝标题与浅蓝表头，适合报告与方案',
    swatches: Object.freeze(['#1f4e79', '#d9eaf7', '#b7c3d0']),
  },
  {
    value: 'editorial',
    label: '松林暖刊',
    fontTag: '宋体',
    hint: '宋体正文 + 松绿主标下划线 + 暖棕副标与暖米底引用，雅致耐看',
    swatches: Object.freeze(['#234236', '#b7693f', '#faf5ee']),
  },
  {
    value: 'vibrant',
    label: '炫彩讲义',
    fontTag: '宋体',
    hint: '宋体正文 + 多级彩色标题 + 翡翠引用框，适合培训讲义与彩色简报',
    swatches: Object.freeze(['#1b4965', '#c85a32', '#2a9d8f']),
  },
  {
    value: 'compact',
    label: '紧凑摘要',
    fontTag: '宋体',
    hint: '宋体小号正文 + 窄边距紧行距 + 苔绿点缀，一页容纳更多内容',
    swatches: Object.freeze(['#2b3a42', '#eaf1e8', '#6c8470']),
  },
])

export function docxStyleHintText(style = DEFAULT_DOCX_STYLE) {
  return DOCX_STYLE_PRESETS.find((preset) => preset.value === style)?.hint || DOCX_STYLE_PRESETS[0].hint
}

export function migrateMarkdownPreferences(saved) {
  if (!saved || typeof saved !== 'object') return saved
  const next = { ...saved }
  const valid = DOCX_STYLE_PRESETS.some((preset) => preset.value === next.docxStyle)
  if (!next.docxStyleV2) {
    if (!valid || next.docxStyle === 'professional') {
      next.docxStyle = DEFAULT_DOCX_STYLE
    }
    next.docxStyleV2 = true
  } else if (!valid) {
    next.docxStyle = DEFAULT_DOCX_STYLE
  }
  return next
}

export const MARKDOWN_CONVERSION_DESCRIPTION =
  'Markdown 可生成 Word、Excel、PowerPoint 或 HTML；Office/HTML 可提取为 Markdown，PDF 仅提取已有文本层。'
export const MARKDOWN_SCENE_DESCRIPTION =
  'Markdown 导出 Word / Excel / PPT / HTML；Office、HTML、PDF 可提取为 Markdown，文件转换结果保存在源文件旁。'
export const PDF_CONVERSION_LIMIT = 'PDF 仅支持文本提取，不含 OCR、版面还原或表格识别；本页暂不导出 PDF。'
export const OFFICE_EXTRACTION_LIMIT = 'Office 转 Markdown 提取可表达的内容和结构，不保证保留原文档的精确版式。'

export function markdownOutputError(format = 'docx') {
  if (MARKDOWN_OUTPUT_FORMATS.some((option) => option.value === format)) return ''
  return format === 'pdf'
    ? '当前 MD 转换不支持导出 PDF；可导出 Word、Excel、PowerPoint 或 HTML。PDF 导入仅提取已有文本层。'
    : `不支持的 Markdown 输出格式：${String(format)}。可导出 Word、Excel、PowerPoint 或 HTML。`
}

export function markdownMediaHint(format, styleHint = '') {
  switch (format) {
    case 'docx':
      return `${styleHint ? styleHint + '；' : ''}支持的公式生成可编辑 Word 公式，不支持的公式回退为图片；Mermaid 图表以图片嵌入。`
    case 'xlsx':
      return '数学公式与 Mermaid 图以图片放入独立工作表，不会转换为 Excel 计算公式或原生图表。'
    case 'pptx':
      return '数学公式与 Mermaid 图以图片放入独立幻灯片，不会转换为可编辑的 PowerPoint 公式或原生图表。'
    case 'html':
      return '数学公式与 Mermaid 图以渲染图片嵌入 HTML 网页。'
    default:
      return markdownOutputError(format)
  }
}

export const MARKDOWN_EXTENSIONS = ['md', 'markdown', 'mdown', 'mkdn', 'mdwn', 'mdtxt']
export const OFFICE_EXTENSIONS = [
  'doc',
  'docx',
  'docm',
  'xls',
  'xlsx',
  'xlsm',
  'xlsb',
  'ppt',
  'pptx',
  'pptm',
  'pps',
  'ppsx',
  'ppsm',
  'pot',
  'potx',
  'potm',
  'odt',
  'ods',
  'odp',
  'rtf',
  'csv',
  'epub',
]
export const HTML_EXTENSIONS = ['html', 'htm']

export const MARKDOWN_INPUT_EXTENSIONS = [...MARKDOWN_EXTENSIONS, ...OFFICE_EXTENSIONS, ...HTML_EXTENSIONS, 'pdf']
