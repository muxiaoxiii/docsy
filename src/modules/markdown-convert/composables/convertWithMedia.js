import { tauriCallSafe } from '../../../core/tauriBridge.js'
import { markdownOutputError } from './conversionCapabilities.js'

export async function convertWithMedia(command, args, onProgress = () => {}) {
  const format = command === 'convert_markdown_text' ? args.format : args.outputFormat
  const formatError = markdownOutputError(format ?? 'docx')
  if (formatError) return { ok: false, error: formatError }
  const prepared = await tauriCallSafe(
    'prepare_markdown_media',
    command === 'convert_markdown_text'
      ? { text: args.text }
      : { input: args.input, inputEncoding: args.inputEncoding },
  )
  if (!prepared.ok) return prepared
  try {
    const total = prepared.data?.items?.length || 0
    onProgress(0, total, false)
    let renderedMedia
    if (prepared.data?.items?.length) {
      const { renderMarkdownMedia } = await import('./renderMarkdownMedia.js')
      renderedMedia = await renderMarkdownMedia(prepared.data, onProgress)
    }
    onProgress(total, total, true)
    return await tauriCallSafe(command, renderedMedia ? { ...args, renderedMedia } : args)
  } catch (error) {
    return { ok: false, error: String(error.message || error) }
  }
}
