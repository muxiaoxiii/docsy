import { invoke } from '@tauri-apps/api/core'
import { logError } from '../services/appLogger.js'
import { DESKTOP_ONLY_MESSAGE, hasDesktopRuntime } from './desktopRuntime.js'

const operationLabels = {
  extract_frames: 'Doclet 正在抽取视频帧…',
  render_docx_template: 'Doclet 正在生成 Word…',
  apply_evidence_pdf_rules: 'Doclet 正在处理证据 PDF…',
  build_evidence_group_pdfs: 'Doclet 正在生成证据 PDF…',
  split_merged_evidence_pdf: 'Doclet 正在拆分 PDF…',
  merge_pdfs: 'Doclet 正在合并 PDF…',
  convert_word_to_pdf: 'Doclet 正在将 Word 转为 PDF…',
  export_image_pdf: 'Doclet 正在生成打印用 PDF…',
  convert_image_to_pdf: 'Doclet 正在将图片排入 A4 PDF…',
  compress_pdf: 'Doclet 正在压缩 PDF…',
  optimize_pdf_lossless: 'Doclet 正在无损优化 PDF…',
  convert_markdown: 'Doclet 正在转换文档…',
  convert_pdf_text_layer: 'Doclet 正在提取 PDF 文本层…',
  extract_pdf_pages: 'Doclet 正在提取页面…',
  detect_pdf_header_footer: 'Doclet 正在检测页眉页脚…',
  detect_pdf_watermarks: 'Doclet 正在深度分析 PDF 水印…',
  preview_pdf_watermark_removal: 'Doclet 正在生成去水印效果预览…',
  remove_pdf_watermarks: 'Doclet 正在无损移除 PDF 水印…',
  preview_pdf_header_footer: 'Doclet 正在生成真实预览…',
  scan_evidence_folder: 'Doclet 正在扫描证据文件夹…',
  install_external_tool: 'Doclet 正在下载安装工具…',
  install_external_tool_from_package: 'Doclet 正在安装工具包…',
  inspect_docx_template: 'Doclet 正在读取 Word 模板…',
  inspect_merged_evidence_pdf: 'Doclet 正在检测证据页段…',
  inspect_docsytpl: 'Doclet 正在打开模板…',
  analyze_image_paddler_folder: 'Doclet 正在分析图片文件夹…',
  render_pdf_preview: 'Doclet 正在生成 PDF 预览…',
  probe_video: 'Doclet 正在读取视频信息…',
  analyze_frame_selection: 'Doclet 正在智能分析图片…',
  unlock_pdf: 'Doclet 正在解锁 PDF…',
  run_image_paddler: 'Doclet 正在生成文档…',
  install_app_update: 'Doclet 正在下载并安装更新…',
}

let operationSeq = 0

function nextOperationId(command) {
  operationSeq += 1
  return `${command}:${operationSeq}`
}

export function emitOperationEvent(type, command, operationId) {
  if (typeof window === 'undefined') return
  window.dispatchEvent(
    new CustomEvent(`docsy-operation-${type}`, {
      detail: {
        id: operationId,
        command,
        label: operationLabels[command] || 'Doclet 正在处理…',
      },
    }),
  )
}

export function emitOperationUpdate(operationId, label) {
  if (typeof window === 'undefined') return
  window.dispatchEvent(
    new CustomEvent('docsy-operation-update', {
      detail: { id: operationId, label },
    }),
  )
}

export async function tauriCall(command, args = {}) {
  const operationId = nextOperationId(command)
  emitOperationEvent('start', command, operationId)
  try {
    return await invoke(command, args)
  } catch (err) {
    void logError('tauri.bridge', `${command} failed`, { error: err })
    throw err
  } finally {
    emitOperationEvent('finish', command, operationId)
  }
}

function formatStructuredError(parsed) {
  if (!parsed || typeof parsed !== 'object') return ''
  if (parsed.message) return String(parsed.message)
  if (parsed.reason) return String(parsed.reason)
  if (parsed.kind === 'cancelled') return '操作已取消'
  if (parsed.kind === 'fileNotFound') {
    return parsed.path ? `找不到文件：${parsed.path}` : '找不到指定文件'
  }
  return ''
}

// Call Tauri without triggering Doclet animation — for use in batch loops
function readableError(err) {
  let message =
    err instanceof Error
      ? err.message
      : err && typeof err === 'object'
        ? formatStructuredError(err) || JSON.stringify(err)
        : String(err)
  if (typeof message === 'string' && message.trimStart().startsWith('{')) {
    try {
      const parsed = JSON.parse(message)
      const formatted = formatStructuredError(parsed)
      if (formatted) message = formatted
    } catch {
      /* Plain text error. */
    }
  }
  if (
    !hasDesktopRuntime() &&
    /Cannot read properties of undefined.*(?:invoke|transformCallback)/i.test(String(message))
  ) {
    return DESKTOP_ONLY_MESSAGE
  }
  return String(message)
}

export async function tauriCallQuiet(command, args = {}) {
  try {
    const result = await invoke(command, args)
    return { ok: true, data: result }
  } catch (err) {
    const message = readableError(err)
    return { ok: false, error: message }
  }
}

export async function tauriCallSafe(command, args = {}) {
  const operationId = nextOperationId(command)
  emitOperationEvent('start', command, operationId)
  try {
    const result = await invoke(command, args)
    return { ok: true, data: result }
  } catch (err) {
    const message = readableError(err)
    const details = {
      message,
      stack: err instanceof Error ? err.stack : '',
      raw: err,
    }
    void logError('tauri.bridge', `${command} failed`, details)
    return { ok: false, error: message, details }
  } finally {
    emitOperationEvent('finish', command, operationId)
  }
}

/// 查询 Rust 侧活跃操作列表（用于取消功能）
export async function listActiveOperations() {
  return invoke('list_active_operations')
}

export async function confirmAppClose() {
  return invoke('confirm_app_close')
}

export async function registerCloseHandler() {
  return tauriCallQuiet('register_close_handler')
}

export async function openPath(path) {
  const result = await tauriCallQuiet('open_path', { path })
  if (!result.ok) {
    void logError('tauri.bridge', 'open_path failed', { error: result.error, path })
  }
  return result
}

export function openExternalUrl(url) {
  return tauriCallSafe('open_external_url', { url })
}

export function getPdfPageCount(input) {
  return tauriCallSafe('get_pdf_page_count', { input })
}

export function userFacingError(error, fallback = '操作失败', maxLength = 220) {
  const message = error ? readableError(error).trim() : ''
  if (!message) return fallback

  // Suppress noisy qpdf warnings that don't affect output
  if (/qpdf --json.*WARNING:.*object has offset 0.*handled correctly by qpdf/is.test(message)) {
    return `${fallback}：PDF 结构存在可修复警告，详细信息已写入日志`
  }

  // Detect which external tool caused the failure and prefix with tool name
  const toolMatch = message.match(
    /(?:执行 |使用 )?\b(qpdf|poppler|pdftoppm|pdftotext|ffmpeg|ffprobe|Word|WPS|LibreOffice)\b/i,
  )
  let prefix = ''
  if (toolMatch) {
    const tool = toolMatch[1].toLowerCase()
    const toolNames = {
      qpdf: 'qpdf（PDF 处理引擎）',
      poppler: 'Poppler（PDF 文本检测）',
      pdftoppm: 'Poppler（PDF 渲染）',
      pdftotext: 'Poppler（PDF 文本提取）',
      ffmpeg: 'FFmpeg（视频处理）',
      ffprobe: 'FFmpeg（视频信息读取）',
      word: 'Microsoft Word',
      wps: 'WPS Writer',
      libreoffice: 'LibreOffice',
    }
    prefix = (toolNames[tool] || tool) + '报错：'
  }

  // Extract the most useful part of qpdf error messages
  const qpdfDetail = message.match(/退出码\s*(\d+)[:：]\s*(.+)/)
  if (qpdfDetail) {
    const code = qpdfDetail[1]
    const detail = qpdfDetail[2].trim()
    // Exit code 2 = encrypted, 3 = warnings (ok), others = real errors
    if (code === '2' && !detail.toLowerCase().includes('error')) {
      return `${prefix || fallback}：PDF 文件可能已加密或受保护`
    }
    return `${prefix || fallback}：${detail}`
  }

  // Clean up "context" chains from anyhow — keep the most relevant message
  const compact = message.replace(/\s+/g, ' ')

  if (compact.length <= maxLength) return `${prefix}${compact}`
  return `${prefix}${compact.slice(0, maxLength).trim()}…（详情见日志）`
}

// Re-export manual loading animation API for single-import convenience
export { showLoading, hideLoading } from './loading.js'
