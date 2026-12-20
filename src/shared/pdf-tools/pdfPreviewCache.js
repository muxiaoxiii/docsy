import { tauriCallQuiet } from '../../core/tauriBridge.js'

async function statLocalFileViaBackend(path) {
  const res = await tauriCallQuiet('stat_local_file', { path })
  if (!res.ok || !res.data?.exists) return null
  return {
    size: res.data.size,
    mtime: res.data.mtimeMs,
    birthtime: res.data.birthtimeMs,
  }
}

// Share rendered pages between the main preview and thumbnails. Bound the
// retained strings conservatively as UTF-16; do not keep whole PDF files here.
export function createPdfPreviewCache({ statFile, renderPage, maxBytes = 48 * 1024 * 1024, maxEntries = 36 }) {
  const entries = new Map(),
    pending = new Map(),
    epochs = new Map(),
    lastVersions = new Map()
  let bytes = 0
  function invalidate(path) {
    epochs.set(path, (epochs.get(path) || 0) + 1)
    lastVersions.delete(path)
    for (const [key, entry] of entries) {
      if (entry.path !== path) continue
      bytes -= entry.bytes
      entries.delete(key)
    }
  }
  function peek({ inputPath, page, dpi }) {
    const version = lastVersions.get(inputPath)
    if (version == null) return null
    const epoch = epochs.get(inputPath) || 0
    const key = JSON.stringify([inputPath, version, epoch, page, dpi])
    const hit = entries.get(key)
    if (!hit) return null
    entries.delete(key)
    entries.set(key, hit)
    return hit.result
  }
  async function fingerprint(path) {
    try {
      const info = await statFile(path)
      if (info.mtime == null || !Number.isFinite(Number(info.size))) return null
      const modified = new Date(info.mtime).getTime()
      if (!Number.isFinite(modified)) return null
      const born = info.birthtime == null ? '' : new Date(info.birthtime).getTime()
      return `${info.size}:${modified}:${Number.isFinite(born) ? born : ''}`
    } catch {
      return null
    }
  }
  async function load({ inputPath, page, dpi, forceRefresh = false }, retry = true) {
    if (forceRefresh) invalidate(inputPath)
    const epoch = epochs.get(inputPath) || 0
    const version = await fingerprint(inputPath)
    if (version !== null && epoch === (epochs.get(inputPath) || 0)) {
      lastVersions.set(inputPath, version)
    }
    const key = JSON.stringify([inputPath, version, epoch, page, dpi])
    const hit = version === null ? null : entries.get(key)
    if (hit) {
      entries.delete(key)
      entries.set(key, hit)
      return hit.result
    }
    if (pending.has(key)) return pending.get(key)
    const request = (async () => {
      const args = { inputPath, page, dpi, ...(forceRefresh ? { forceRefresh: true } : {}) }
      const result = await renderPage(args)
      const after = await fingerprint(inputPath)
      if (version !== null && after !== version) {
        invalidate(inputPath)
        if (retry) return load({ inputPath, page, dpi, forceRefresh }, false)
        throw new Error('文件在预览期间发生变化，请稍后重新预览')
      }
      const size = String(result.imageDataUrl || '').length * 2
      if (version !== null && size > 0 && size <= maxBytes && epoch === (epochs.get(inputPath) || 0)) {
        // Remove obsolete versions of this file instead of retaining stale images.
        for (const [oldKey, entry] of entries) {
          if (entry.path === inputPath && entry.version !== version) {
            entries.delete(oldKey)
            bytes -= entry.bytes
          }
        }
        entries.set(key, { path: inputPath, version, bytes: size, result })
        bytes += size
        while (bytes > maxBytes || entries.size > maxEntries) {
          const oldest = entries.keys().next().value
          bytes -= entries.get(oldest).bytes
          entries.delete(oldest)
        }
      }
      return result
    })()
    pending.set(key, request)
    try {
      return await request
    } finally {
      if (pending.get(key) === request) pending.delete(key)
    }
  }
  async function prefetch({ inputPath, pages = [], dpi }) {
    if (!inputPath || !Array.isArray(pages) || !pages.length) return
    const startEpoch = epochs.get(inputPath) || 0
    for (const page of pages) {
      if (startEpoch !== (epochs.get(inputPath) || 0)) break
      if (!Number.isInteger(page) || page < 1) continue
      if (peek({ inputPath, page, dpi })) continue
      try {
        await load({ inputPath, page, dpi })
      } catch {
        // Background prefetch is best-effort and must never surface errors.
        break
      }
    }
  }
  return { load, peek, prefetch, invalidate, fingerprint }
}

export const pdfPreviewCache = createPdfPreviewCache({
  statFile: statLocalFileViaBackend,
  renderPage: async (args) => {
    const result = await tauriCallQuiet('render_pdf_preview', { args })
    if (!result.ok) throw new Error(result.error || '后端预览失败')
    return result.data
  },
})
