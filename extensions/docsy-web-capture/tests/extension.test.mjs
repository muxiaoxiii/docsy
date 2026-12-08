import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import test from 'node:test'
import { fileURLToPath } from 'node:url'
import vm from 'node:vm'

import {
  MAX_SINGLE_PAGE_IN,
  base64ToUint8Array,
  computeLowPpiTarget,
  computePrintToPdfParams,
  sanitizeDownloadFilename,
  uint8ArrayToBase64,
} from '../lib/layout-calc.js'
import { embedDocsyPdfMetadata, encodePdfUtf16BeHex } from '../lib/pdf-metadata.js'

const __dirname = path.dirname(fileURLToPath(import.meta.url))
const EXT_DIR = path.resolve(__dirname, '..')

function buildMinimalValidPdf() {
  const obj1 = '1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n'
  const obj2 = '2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n'
  const obj3 = '3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>\nendobj\n'
  const header = '%PDF-1.4\n'

  const off1 = header.length
  const off2 = off1 + obj1.length
  const off3 = off2 + obj2.length
  const body = header + obj1 + obj2 + obj3
  const xrefOffset = body.length

  const fmt = (n) => String(n).padStart(10, '0')
  const xref =
    'xref\n0 4\n' +
    '0000000000 65535 f \n' +
    `${fmt(off1)} 00000 n \n` +
    `${fmt(off2)} 00000 n \n` +
    `${fmt(off3)} 00000 n \n` +
    `trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n${xrefOffset}\n%%EOF\n`

  return new TextEncoder().encode(body + xref)
}

test('computePrintToPdfParams computes single-page continuous dimensions and clamps above 196in', () => {
  const normal = computePrintToPdfParams({
    mode: 'single',
    scale: 1,
    contentWidthPx: 1200,
    contentHeightPx: 4800,
  })
  assert.equal(normal.meta.mode, 'single')
  assert.equal(normal.meta.clippedWarning, false)
  assert.equal(normal.printParams.scale, 1)
  assert.ok(normal.printParams.paperHeight > 50 && normal.printParams.paperHeight < 52)
  assert.equal(normal.printParams.marginTop, 0)

  // Very tall page (~32,000px @ 96DPI => ~333in) should shrink effectiveScale to stay <= 196in
  const tall = computePrintToPdfParams({
    mode: 'single',
    scale: 1,
    contentWidthPx: 1200,
    contentHeightPx: 32000,
  })
  assert.ok(tall.printParams.paperHeight <= MAX_SINGLE_PAGE_IN)
  assert.ok(tall.meta.effectiveScale < 1 && tall.meta.effectiveScale >= 0.25)
  assert.equal(tall.meta.clippedWarning, false)

  // Extreme height (> 100,000px) hits floor scale 0.25 and emits clippedWarning
  const extreme = computePrintToPdfParams({
    mode: 'single',
    scale: 1,
    contentWidthPx: 1200,
    contentHeightPx: 120000,
  })
  assert.equal(extreme.meta.effectiveScale, 0.25)
  assert.equal(extreme.printParams.paperHeight, MAX_SINGLE_PAGE_IN)
  assert.equal(extreme.meta.clippedWarning, true)
})

test('computePrintToPdfParams handles paginated presets, landscape swap, and header/footer margins', () => {
  const { printParams } = computePrintToPdfParams({
    mode: 'paginated',
    paperSize: 'A4',
    landscape: true,
    marginMm: 5,
    headerFooter: true,
    title: '<Test> & Title',
    url: 'https://example.com/?a=1&b=2',
  })
  assert.equal(printParams.landscape, true)
  assert.equal(printParams.paperWidth, 11.69)
  assert.equal(printParams.paperHeight, 8.27)
  assert.ok(printParams.marginTop >= 0.48)
  assert.ok(printParams.marginBottom >= 0.48)
  assert.ok(printParams.headerTemplate.includes('&lt;Test&gt; &amp; Title'))
})

test('computeLowPpiTarget respects presets, skips tiny icons, and never upscales', () => {
  assert.equal(computeLowPpiTarget(600, 400, 1200, 800, 'off').shouldProcess, false)
  assert.equal(computeLowPpiTarget(32, 32, 32, 32, 'balanced').reason, 'tiny-icon')

  const bal = computeLowPpiTarget(800, 600, 1600, 1200, 'balanced')
  assert.equal(bal.shouldProcess, true)
  assert.ok(bal.targetWidth <= 480)
  assert.ok(bal.targetHeight <= 480)

  const noUpscale = computeLowPpiTarget(200, 150, 100, 75, 'balanced')
  assert.ok(noUpscale.targetWidth <= 100)
  assert.ok(noUpscale.targetHeight <= 75)

  const placeholder = computeLowPpiTarget(300, 200, 800, 600, 'placeholder')
  assert.equal(placeholder.shouldProcess, true)
  assert.equal(placeholder.placeholder, true)
})

test('large buffer base64 roundtrip avoids call stack overflow (>64KB)', () => {
  const large = new Uint8Array(256 * 1024)
  for (let i = 0; i < large.length; i++) large[i] = (i * 31) & 0xff
  const b64 = uint8ArrayToBase64(large)
  const decoded = base64ToUint8Array(b64)
  assert.equal(decoded.length, large.length)
  assert.deepEqual(decoded.slice(0, 64), large.slice(0, 64))
  assert.deepEqual(decoded.slice(-64), large.slice(-64))
})

test('embedDocsyPdfMetadata appends valid incremental update with exact xref byte offsets and CJK UTF-16BE', () => {
  const orig = buildMinimalValidPdf()
  const updated = embedDocsyPdfMetadata(orig, {
    title: '最高院典型案例：证据目录梳理',
    url: 'https://example.com/news/123',
    capturedAt: '2026-04-02T12:00:00Z',
    headings: [{ level: 1, text: '一、案情摘要' }],
    dualPpiPreset: 'balanced',
  })

  const text = Buffer.from(updated).toString('latin1')
  assert.ok(text.includes(`/Title ${encodePdfUtf16BeHex('最高院典型案例：证据目录梳理')}`))
  assert.ok(text.includes('/Subject (https://example.com/news/123)'))

  // Extract appended DocsyMeta payload and confirm JSON roundtrip
  const metaMatch = text.match(/\/DocsyMeta \(([^)]+)\)/)
  assert.ok(metaMatch, 'expected /DocsyMeta entry')
  const metaJson = JSON.parse(Buffer.from(metaMatch[1], 'base64').toString('utf8'))
  assert.equal(metaJson.title, '最高院典型案例：证据目录梳理')
  assert.equal(metaJson.headingsCount, 1)

  // Verify exact xref entry byte offset points right at "4 0 obj"
  const xrefLineMatch = text.match(/xref\n4 1\n(\d{10} 00000 n \n)/)
  assert.ok(xrefLineMatch, 'expected 20-byte xref entry for object 4')
  assert.equal(xrefLineMatch[1].length, 20)
  const objOffset = Number.parseInt(xrefLineMatch[1].slice(0, 10), 10)
  assert.equal(Buffer.from(updated.subarray(objOffset, objOffset + 7)).toString('ascii'), '4 0 obj')

  // Verify startxref points right at the second xref keyword
  const startxrefMatches = [...text.matchAll(/startxref\n(\d+)\n%%EOF/g)]
  assert.equal(startxrefMatches.length, 2)
  const secondXrefOffset = Number.parseInt(startxrefMatches[1][1], 10)
  assert.equal(Buffer.from(updated.subarray(secondXrefOffset, secondXrefOffset + 4)).toString('ascii'), 'xref')
})

test('embedDocsyPdfMetadata leaves /Type /XRef PDFs untouched instead of corrupting them', () => {
  const fakeXrefStreamPdf = new TextEncoder().encode(
    '%PDF-1.5\n1 0 obj\n<< /Type /XRef /Size 2 /Root 1 0 R >>\nstream\n...\nendstream\nendobj\nstartxref\n9\n%%EOF\n',
  )
  const out = embedDocsyPdfMetadata(fakeXrefStreamPdf, { title: 'Test', url: 'https://example.com' })
  assert.equal(out, fakeXrefStreamPdf)
})

test('sanitizeDownloadFilename strips illegal path chars and falls back cleanly', () => {
  assert.equal(sanitizeDownloadFilename('A/B:C*D?', 'https://example.com'), 'A_B_C_D_.pdf')
  assert.equal(sanitizeDownloadFilename('', 'https://docs.example.org/post'), 'docs.example.org.pdf')
})

test('manifest, icons, and classic content script syntax are valid', () => {
  const manifest = JSON.parse(fs.readFileSync(path.join(EXT_DIR, 'manifest.json'), 'utf8'))
  assert.equal(manifest.manifest_version, 3)
  assert.ok(Array.isArray(manifest.permissions) && manifest.permissions.includes('debugger'))

  for (const relPath of Object.values(manifest.icons)) {
    const abs = path.join(EXT_DIR, relPath)
    assert.ok(fs.existsSync(abs), `missing icon ${relPath}`)
    assert.ok(fs.statSync(abs).size > 50, `icon ${relPath} unexpectedly empty`)
  }

  // capture-engine.js must parse cleanly as a classic non-module script (no import/export)
  const contentScript = fs.readFileSync(path.join(EXT_DIR, 'content/capture-engine.js'), 'utf8')
  assert.doesNotThrow(() => new vm.Script(contentScript, { filename: 'capture-engine.js' }))
})
