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
  const { printParams, meta } = computePrintToPdfParams({
    mode: 'paginated',
    paperSize: 'A4',
    landscape: true,
    marginMm: 5,
    headerFooter: true,
    title: '<Test> & Title',
    url: 'https://example.com/?a=1&b=2',
    footerLeft: '<span class="pageNumber">user text</span>',
  })
  assert.equal(printParams.landscape, true)
  assert.equal(printParams.paperWidth, 8.27)
  assert.equal(printParams.paperHeight, 11.69)
  assert.equal(meta.paperWidthIn, 11.69)
  assert.equal(meta.paperHeightIn, 8.27)
  assert.ok(printParams.marginTop >= 0.48)
  assert.ok(printParams.marginBottom >= 0.48)
  assert.ok(printParams.headerTemplate.includes('&lt;Test&gt; &amp; Title'))
  assert.ok(printParams.footerTemplate.includes('<span class="pageNumber"></span>'))
  assert.ok(printParams.footerTemplate.includes('<span class="totalPages"></span>'))
  assert.ok(printParams.footerTemplate.includes('&lt;span class=&quot;pageNumber&quot;&gt;user text&lt;/span&gt;'))
  assert.ok(!computePrintToPdfParams({ headerFooter: true }).printParams.footerTemplate.includes('pageNumber'))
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

test('embedDocsyPdfMetadata parses trailer containing nested dictionaries and literal strings', () => {
  const base = Buffer.from(buildMinimalValidPdf()).toString('latin1')
  const withNested = base.replace(
    'trailer\n<< /Size 4 /Root 1 0 R >>',
    'trailer\n<< /Extra << /Note (hello >> world) >> /Size 4 /Root 1 0 R >>',
  )
  const input = new TextEncoder().encode(withNested)
  const out = embedDocsyPdfMetadata(input, { title: 'Nested Trailer', url: 'https://example.test/nested' })
  assert.ok(out.length > input.length)
  const text = Buffer.from(out).toString('latin1')
  assert.ok(text.includes('/Size 5'))
  assert.ok(text.includes('/Root 1 0 R'))
  assert.ok(text.includes('/Info 4 0 R'))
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

test('capture entry points save locally and only explicit handoff contacts Docsy', { timeout: 2000 }, async (context) => {
  const handlers = {}
  const downloads = []
  const requests = []
  const tab = { id: 7, title: 'Article', url: 'https://example.test/article' }
  const noListener = { addListener() {}, removeListener() {} }
  const optionalBridge = context.mock.method(globalThis, 'fetch', async (url, init) => {
    requests.push({ url, init })
    if (String(url).includes('/api/health')) {
      return new Response(JSON.stringify({ ok: true, app: 'Docsy', version: '1.5.2' }))
    }
    return new Response(JSON.stringify({ ok: true, filename: 'Article.pdf' }))
  })
  const setRealTimeout = globalThis.setTimeout
  context.mock.method(globalThis, 'setTimeout', (callback, delay, ...args) =>
    delay === 45000 ? undefined : setRealTimeout(callback, delay, ...args),
  )
  globalThis.chrome = {
    runtime: {
      onInstalled: noListener,
      onMessage: { addListener: (handler) => { handlers.message = handler } },
      getURL: (name) => name,
      getContexts: async () => [{}],
      sendMessage: async () => ({ ok: true, url: 'blob:Article' }),
    },
    storage: { local: { get: async () => ({}) } },
    commands: { onCommand: { addListener: (handler) => { handlers.command = handler } } },
    contextMenus: { onClicked: { addListener: (handler) => { handlers.contextMenu = handler } } },
    scripting: { executeScript: async () => {} },
    tabs: {
      query: async () => [tab],
      get: async () => tab,
      sendMessage: async () => ({ ok: true, ...tab }),
    },
    debugger: {
      attach: (_target, _version, callback) => callback(),
      detach: (_target, callback) => callback(),
      sendCommand: (_target, method, _params, callback) => {
        callback(method === 'Page.printToPDF' ? { data: uint8ArrayToBase64(buildMinimalValidPdf()) } : {})
      },
    },
    downloads: {
      onChanged: noListener,
      download: (details, callback) => callback(downloads.push(details)),
    },
  }
  context.after(() => { delete globalThis.chrome })
  await import('../background.js')
  const send = (message) => new Promise((resolve) => handlers.message(message, { tab }, resolve))

  const local = await send({ type: 'DOCSY_CAPTURE_TAB', tabId: tab.id })
  assert.equal(local.deliveredVia, 'download')
  const batch = await send({ type: 'DOCSY_BATCH_CAPTURE', tabIds: [tab.id] })
  assert.equal(batch.results[0].deliveredVia, 'download')
  await handlers.command('capture-to-docsy')
  await handlers.contextMenu({ menuItemId: 'docsy-capture-page' }, tab)
  const annotatorReturn = await new Promise((resolve) => {
    const keepAlive = handlers.message({ type: 'DOCSY_ANNOTATOR_TRIGGER_CAPTURE' }, { tab }, (res) =>
      resolve({ keepAlive, res }),
    )
  })
  assert.equal(annotatorReturn.keepAlive, true)
  assert.equal(annotatorReturn.res.deliveredVia, 'download')
  assert.equal(downloads.length, 5)
  assert.equal(optionalBridge.mock.callCount(), 0)

  const crop = await send({ type: 'DOCSY_CAPTURE_TAB', delivery: 'docsy', options: { docsyAction: 'crop' } })
  assert.equal(crop.deliveredVia, 'docsy')
  assert.equal(optionalBridge.mock.callCount(), 2)
  const metadata = requests[1].init.headers['X-Docsy-Meta']
  assert.equal(JSON.parse(Buffer.from(metadata, 'base64').toString('utf8')).action, 'crop')
  assert.equal(downloads.length, 5)

  // DEF-004 & SSRF hardening: remote image downsampling must block loopback/private/single-label/IPv6-mapped hosts,
  // allow public domains starting with fc/fd, and disallow redirects & credentials.
  for (const blockedUrl of [
    'http://127.0.0.1:8080/internal.png',
    'http://192.168.1.10/intranet.png',
    'http://[::1]:8080/loopback.png',
    'http://[::ffff:127.0.0.1]/mapped.png',
    'http://intranet/logo.png',
    'http://nas.local/logo.png',
  ]) {
    const res = await send({
      type: 'DOCSY_DOWNSAMPLE_IMAGE',
      url: blockedUrl,
      targetWidth: 200,
      targetHeight: 200,
      quality: 0.5,
    })
    assert.equal(res.ok, false, `expected ${blockedUrl} to be blocked`)
  }
  assert.equal(optionalBridge.mock.callCount(), 2)
  const publicReqBefore = requests.length
  await send({
    type: 'DOCSY_DOWNSAMPLE_IMAGE',
    url: 'https://fcdn.example.test/public.png',
    targetWidth: 200,
    targetHeight: 200,
    quality: 0.5,
  })
  assert.equal(requests.length, publicReqBefore + 1)
  assert.equal(requests[requests.length - 1].init?.credentials, 'omit')
  assert.equal(requests[requests.length - 1].init?.redirect, 'error')
})
