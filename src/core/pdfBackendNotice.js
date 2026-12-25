const WARNING_FORMATTERS = {
  SignatureValidityInvalidated: (detail) =>
    `输入文件${detail?.path ? `（${detail.path}）` : ''}含电子签章：签章视觉外观已压平保留，原数字签名有效性在输出副本中失效（原件不变）。`,
  IncompleteFormAppearances: (detail) =>
    detail?.message ||
    `输出文件${detail?.path ? `（${detail.path}）` : ''}包含缺少外观流的表单或注释，请核对打印预览内容是否完整。`,
  AntiCopyBackupDetected: (detail) =>
    `检测到防复制恢复备份${detail?.path ? `（${detail.path}）` : ''}，已切换兼容引擎保留恢复信息。`,
  FormFieldRenamed: (detail) =>
    detail?.original && detail?.renamed
      ? `同名表单字段「${detail.original}」已自动重命名为「${detail.renamed}」。`
      : '存在同名表单字段冲突，已自动重命名。',
  StructureOmittedOnExtract: (detail) =>
    detail?.item ? `页面提取结果未迁移原文档的 ${detail.item}。` : '页面提取结果省略了部分文档级结构。',
  FallbackTriggered: (detail) =>
    detail?.reason ? `已自动切换至 ${detail.to || 'Qpdf'} 后端完成处理：${detail.reason}` : '',
}

export function formatBackendNoticeMessage(payload) {
  if (!payload) return ''
  if (typeof payload === 'string') return payload.trim()
  if (typeof payload.message === 'string' && payload.message.trim()) return payload.message.trim()
  if (typeof payload.detail === 'string' && payload.detail.trim()) return payload.detail.trim()

  const parts = []
  const warnings = Array.isArray(payload.warnings) ? payload.warnings : []
  for (const warning of warnings) {
    if (!warning || typeof warning !== 'object') continue
    const formatter = WARNING_FORMATTERS[warning.type]
    const formatted = formatter ? formatter(warning.detail) : ''
    if (formatted && !parts.includes(formatted)) parts.push(formatted)
  }

  const fallbackReason = payload.fallback_reason || payload.fallbackReason
  if (!parts.length && fallbackReason) {
    parts.push(`已回退至兼容引擎完成处理（${typeof fallbackReason === 'string' ? fallbackReason : JSON.stringify(fallbackReason)}）`)
  }
  return parts.join('；')
}
