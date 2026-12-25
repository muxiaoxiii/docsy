import { uint8ArrayToBase64 } from './layout-calc.js'

const textEncoder = new TextEncoder()

/**
 * 将字符串编码为 PDF UTF-16BE Hex String (`<FEFF...>`)，完整保留中文与 Unicode 字符。
 */
export function encodePdfUtf16BeHex(str) {
  const text = String(str ?? '')
  let hex = 'FEFF'
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i)
    hex += code.toString(16).toUpperCase().padStart(4, '0')
  }
  return `<${hex}>`
}

export function escapePdfLiteralString(str) {
  return String(str ?? '')
    .replace(/\\/g, '\\\\')
    .replace(/\(/g, '\\(')
    .replace(/\)/g, '\\)')
    .replace(/\r/g, '\\r')
    .replace(/\n/g, '\\n')
}

export function encodeUtf8ToBase64(str) {
  const utf8 = textEncoder.encode(String(str ?? ''))
  return uint8ArrayToBase64(utf8)
}

function bytesToLatin1(bytes) {
  const CHUNK = 0x8000
  const chunks = []
  for (let i = 0; i < bytes.length; i += CHUNK) {
    chunks.push(String.fromCharCode(...bytes.subarray(i, i + CHUNK)))
  }
  return chunks.join('')
}

function isAsciiOnly(str) {
  for (let i = 0; i < str.length; i++) {
    if (str.charCodeAt(i) > 0x7e || str.charCodeAt(i) < 0x20) return false
  }
  return true
}

function formatPdfValue(str) {
  const s = String(str ?? '')
  if (isAsciiOnly(s)) {
    return `(${escapePdfLiteralString(s)})`
  }
  return encodePdfUtf16BeHex(s)
}

function extractLastTrailerBody(text) {
  let lastBody = null
  const re = /\btrailer\s*<</g
  let match
  while ((match = re.exec(text)) !== null) {
    const start = match.index + match[0].length
    let depth = 1
    let inString = false
    let parenDepth = 0
    let i = start
    while (i < text.length && depth > 0) {
      const ch = text[i]
      if (inString) {
        if (ch === '\\') {
          i += 2
          continue
        }
        if (ch === '(') parenDepth += 1
        else if (ch === ')') {
          parenDepth -= 1
          if (parenDepth === 0) inString = false
        }
        i += 1
        continue
      }
      if (ch === '(') {
        inString = true
        parenDepth = 1
        i += 1
        continue
      }
      if (ch === '<' && text[i + 1] === '<') {
        depth += 1
        i += 2
        continue
      }
      if (ch === '>' && text[i + 1] === '>') {
        depth -= 1
        if (depth === 0) {
          lastBody = text.slice(start, i)
          break
        }
        i += 2
        continue
      }
      i += 1
    }
  }
  return lastBody
}

/**
 * 为经典 xref 结构的 PDF 追加增量更新（新增 /Info 对象与 /DocsyMeta 载荷）。
 * 若检测到 PDF 1.5+ `/Type /XRef` 压缩交叉引用流或非标准尾部，则安全原样返回字节数组，避免破坏文件结构。
 */
export function embedDocsyPdfMetadata(pdfBytes, meta = {}) {
  if (!(pdfBytes instanceof Uint8Array) || pdfBytes.length < 32) {
    return pdfBytes
  }
  if (
    pdfBytes[0] !== 0x25 || // %
    pdfBytes[1] !== 0x50 || // P
    pdfBytes[2] !== 0x44 || // D
    pdfBytes[3] !== 0x46 || // F
    pdfBytes[4] !== 0x2d // -
  ) {
    return pdfBytes
  }

  const tailWindow = Math.min(pdfBytes.length, 32768)
  const tailText = bytesToLatin1(pdfBytes.subarray(pdfBytes.length - tailWindow))

  // 若是 PDF 1.5+ /Type /XRef 交叉引用流、混合引用 /XRefStm 或加密文档 /Encrypt，跳过增量修改以免破坏结构
  if (/\/Type\s*\/XRef\b|\/XRefStm\b|\/Encrypt\b/.test(tailText)) {
    return pdfBytes
  }

  const startxrefMatches = [...tailText.matchAll(/startxref\s+(\d+)\s+%%EOF/g)]
  if (!startxrefMatches.length) {
    return pdfBytes
  }
  const lastStartxref = startxrefMatches[startxrefMatches.length - 1]
  const prevXrefOffset = Number.parseInt(lastStartxref[1], 10)
  if (!Number.isFinite(prevXrefOffset) || prevXrefOffset <= 0 || prevXrefOffset >= pdfBytes.length) {
    return pdfBytes
  }

  const beforeStartxref = tailText.slice(0, lastStartxref.index)
  const lastTrailerBody = extractLastTrailerBody(beforeStartxref)
  if (lastTrailerBody === null) {
    return pdfBytes
  }
  const sizeMatch = lastTrailerBody.match(/\/Size\s+(\d+)/)
  const rootMatch = lastTrailerBody.match(/\/Root\s+(\d+\s+\d+\s+R)/)
  if (!sizeMatch || !rootMatch) {
    return pdfBytes
  }

  const prevSize = Number.parseInt(sizeMatch[1], 10)
  if (!Number.isFinite(prevSize) || prevSize < 2) {
    return pdfBytes
  }
  const rootRef = rootMatch[1].replace(/\s+/g, ' ').trim()
  const newObjNum = prevSize

  const payloadJson = JSON.stringify({
    title: String(meta.title || '').trim(),
    url: String(meta.url || '').trim(),
    capturedAt: meta.capturedAt || new Date().toISOString(),
    headingsCount: Array.isArray(meta.headings) ? meta.headings.length : Number(meta.headingsCount || 0),
    headings: Array.isArray(meta.headings) ? meta.headings.slice(0, 80) : [],
    dualPpiPreset: meta.dualPpiPreset || 'off',
  })

  const infoLines = []
  if (meta.title) {
    infoLines.push(`/Title ${encodePdfUtf16BeHex(String(meta.title))}`)
  }
  if (meta.url) {
    infoLines.push(`/Subject ${formatPdfValue(String(meta.url))}`)
  }
  infoLines.push('/Creator (Docsy Web Capture)')
  infoLines.push('/Producer (Docsy Web Capture / Chromium)')
  infoLines.push(`/DocsyMeta (${encodeUtf8ToBase64(payloadJson)})`)

  const prefix = '\n'
  const objText = `${newObjNum} 0 obj\n<<\n${infoLines.join('\n')}\n>>\nendobj\n`

  const prefixBytes = textEncoder.encode(prefix)
  const objBytes = textEncoder.encode(objText)

  const objOffset = pdfBytes.length + prefixBytes.length
  const xrefOffset = objOffset + objBytes.length
  const paddedOffset = String(objOffset).padStart(10, '0')
  const xrefEntry = `${paddedOffset} 00000 n \n` // strictly 20 bytes per PDF spec

  const idMatch = lastTrailerBody.match(/\/ID\s*(\[[\s\S]*?\])/)
  const idLine = idMatch ? `/ID ${idMatch[1].trim()}\n` : ''
  const trailerText =
    `xref\n${newObjNum} 1\n${xrefEntry}` +
    `trailer\n<<\n/Size ${newObjNum + 1}\n/Root ${rootRef}\n/Info ${newObjNum} 0 R\n${idLine}/Prev ${prevXrefOffset}\n>>\n` +
    `startxref\n${xrefOffset}\n%%EOF\n`
  const trailerBytes = textEncoder.encode(trailerText)

  const combined = new Uint8Array(pdfBytes.length + prefixBytes.length + objBytes.length + trailerBytes.length)
  let cursor = 0
  combined.set(pdfBytes, cursor)
  cursor += pdfBytes.length
  combined.set(prefixBytes, cursor)
  cursor += prefixBytes.length
  combined.set(objBytes, cursor)
  cursor += objBytes.length
  combined.set(trailerBytes, cursor)

  return combined
}
