#!/usr/bin/env node
/**
 * Docsy zero-trust comment stripper for independent blind code audits.
 *
 * Generates a temporary shadow copy of source files with comments stripped
 * while preserving:
 * - exact 1:1 line numbering (newlines inside block comments are retained)
 * - all string / template / regex / raw-string literals untouched
 * - a separate directives manifest (Rust attributes, lint directives, SPDX, etc.)
 * - a complete coverage & exclusion manifest
 *
 * Never mutates the repository working tree. Fails closed on parse errors.
 */

import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdir, readdir, readFile, stat, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, extname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parse as babelParse } from '@babel/parser'
import { parse as parseVueSfc } from '@vue/compiler-sfc'
import postcss from 'postcss'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')

const EXCLUDED_DIRS = new Set([
  '.git',
  'node_modules',
  'target',
  'dist',
  '__pycache__',
  '.claude',
  '.workbuddy',
  'Archived',
  'designs',
  'release-candidate',
  'test-pdf',
  'docs',
  'image-paddler-prototype',
  'review-output',
])

const BINARY_OR_DATA_EXTS = new Set([
  '.png', '.jpg', '.jpeg', '.webp', '.gif', '.ico', '.icns', '.svg',
  '.pdf', '.doc', '.docx', '.xlsx', '.mp4', '.zip', '.gz', '.tar',
  '.bcmap', '.json', '.toml', '.lock', '.md', '.txt', '.yml', '.yaml',
  '.xml', '.sh', '.ps1', '.gitkeep', '.gitattributes', '.gitignore',
])

const SUPPORTED_EXTS = new Set(['.js', '.mjs', '.cjs', '.ts', '.tsx', '.jsx', '.vue', '.rs', '.py', '.css', '.html', '.cpp', '.h'])

function sha256(text) {
  return createHash('sha256').update(text).digest('hex')
}

function blankPreservingNewlines(slice) {
  return slice.replace(/[^\r\n]/g, ' ')
}

function lineNumberAt(text, offset) {
  let line = 1
  for (let i = 0; i < offset && i < text.length; i++) {
    if (text.charCodeAt(i) === 10) line++
  }
  return line
}

function classifyDirective(text) {
  const trimmed = text.trim()
  if (/SPDX-License-Identifier|Copyright|Licensed under/i.test(trimmed)) return 'license'
  if (/eslint-disable|eslint-enable|@ts-ignore|@ts-expect-error|@ts-nocheck|@vite-ignore|v8 ignore|c8 ignore|prettier-ignore/i.test(trimmed)) return 'lint_or_tool'
  if (/^\/\/\/|^\/\/!|^\/\*\*|^\/\*!/.test(trimmed)) return 'doc_comment'
  if (/SAFETY:/i.test(trimmed)) return 'safety_comment'
  return null
}

function applySpans(source, spans) {
  if (!spans.length) return source
  const sorted = [...spans].sort((a, b) => a.start - b.start)
  let out = ''
  let cursor = 0
  for (const span of sorted) {
    if (span.start < cursor) continue
    out += source.slice(cursor, span.start)
    out += blankPreservingNewlines(source.slice(span.start, span.end))
    cursor = span.end
  }
  out += source.slice(cursor)
  return out
}

function stripJsLike(source, filename) {
  const isTs = filename.endsWith('.ts') || filename.endsWith('.tsx')
  const ast = babelParse(source, {
    sourceType: 'unambiguous',
    allowReturnOutsideFunction: true,
    allowImportExportEverywhere: true,
    errorRecovery: false,
    plugins: [
      ...(isTs ? ['typescript'] : []),
      ...(filename.endsWith('.jsx') || filename.endsWith('.tsx') ? ['jsx'] : []),
      'importAttributes',
      'topLevelAwait',
    ],
  })
  const spans = []
  const directives = []
  for (const c of ast.comments || []) {
    const raw = source.slice(c.start, c.end)
    const kind = classifyDirective(raw)
    if (kind) {
      directives.push({
        kind,
        startLine: c.loc?.start.line ?? lineNumberAt(source, c.start),
        endLine: c.loc?.end.line ?? lineNumberAt(source, c.end),
        text: raw.slice(0, 200),
      })
    }
    spans.push({ start: c.start, end: c.end })
  }
  return { stripped: applySpans(source, spans), directives, commentCount: spans.length }
}

function stripCss(source) {
  const root = postcss.parse(source)
  const spans = []
  const directives = []
  const lineOffsets = [0]
  for (let i = 0; i < source.length; i++) {
    if (source.charCodeAt(i) === 10) lineOffsets.push(i + 1)
  }
  const offsetOf = (line, col) => (lineOffsets[line - 1] ?? 0) + (col - 1)
  root.walkComments((comment) => {
    if (!comment.source?.start || !comment.source?.end) return
    const start = offsetOf(comment.source.start.line, comment.source.start.column)
    const end = offsetOf(comment.source.end.line, comment.source.end.column) + 1
    const raw = source.slice(start, end)
    const kind = classifyDirective(raw)
    if (kind) {
      directives.push({
        kind,
        startLine: comment.source.start.line,
        endLine: comment.source.end.line,
        text: raw.slice(0, 200),
      })
    }
    spans.push({ start, end })
  })
  return { stripped: applySpans(source, spans), directives, commentCount: spans.length }
}

function stripHtmlComments(source) {
  const spans = []
  const directives = []
  let i = 0
  let inTag = false
  let quote = null
  while (i < source.length) {
    const ch = source[i]
    if (inTag) {
      if (quote) {
        if (ch === quote) quote = null
      } else if (ch === '"' || ch === "'") {
        quote = ch
      } else if (ch === '>') {
        inTag = false
      }
      i++
      continue
    }
    if (source.startsWith('<!--', i)) {
      const endIdx = source.indexOf('-->', i + 4)
      if (endIdx === -1) {
        throw new Error(`Unterminated HTML comment at line ${lineNumberAt(source, i)}`)
      }
      const end = endIdx + 3
      const raw = source.slice(i, end)
      const kind = classifyDirective(raw)
      if (kind) {
        directives.push({ kind, startLine: lineNumberAt(source, i), endLine: lineNumberAt(source, end), text: raw.slice(0, 200) })
      }
      spans.push({ start: i, end })
      i = end
      continue
    }
    if (ch === '<' && /[A-Za-z/!]/.test(source[i + 1] || '')) {
      inTag = true
    }
    i++
  }
  return { stripped: applySpans(source, spans), directives, commentCount: spans.length }
}

function stripVueSfc(source, filename) {
  const { descriptor, errors } = parseVueSfc(source, { filename })
  if (errors.length > 0) {
    throw new Error(`Vue SFC parse error: ${errors[0].message}`)
  }
  const spans = []
  const directives = []
  let commentCount = 0

  const recordBlock = (block, stripper) => {
    if (!block) return
    const baseOffset = block.loc.start.offset
    const res = stripper(block.content)
    commentCount += res.commentCount
    for (const d of res.directives) {
      directives.push({
        ...d,
        startLine: d.startLine + block.loc.start.line - 1,
        endLine: d.endLine + block.loc.start.line - 1,
      })
    }
    spans.push({
      start: baseOffset,
      end: baseOffset + block.content.length,
      replacement: res.stripped,
    })
  }

  if (descriptor.template) {
    recordBlock(descriptor.template, (content) => stripHtmlComments(content))
  }
  if (descriptor.script) {
    const ext = descriptor.script.lang === 'ts' ? '.ts' : '.js'
    recordBlock(descriptor.script, (content) => stripJsLike(content, filename + ext))
  }
  if (descriptor.scriptSetup) {
    const ext = descriptor.scriptSetup.lang === 'ts' ? '.ts' : '.js'
    recordBlock(descriptor.scriptSetup, (content) => stripJsLike(content, filename + ext))
  }
  for (const style of descriptor.styles) {
    recordBlock(style, (content) => stripCss(content))
  }

  spans.sort((a, b) => a.start - b.start)
  let out = ''
  let cursor = 0
  for (const s of spans) {
    if (s.start < cursor) continue
    out += source.slice(cursor, s.start)
    out += s.replacement
    cursor = s.end
  }
  out += source.slice(cursor)
  return { stripped: out, directives, commentCount }
}

function stripRust(source) {
  const spans = []
  const directives = []
  let i = 0
  const n = source.length
  while (i < n) {
    const ch = source[i]
    const next = source[i + 1]

    // Record Rust attributes like #[allow(...)] / #[cfg(...)] as semantic directives (kept in output)
    if (ch === '#' && (next === '[' || (next === '!' && source[i + 2] === '['))) {
      const startLine = lineNumberAt(source, i)
      const lineEnd = source.indexOf('\n', i)
      const snippet = source.slice(i, lineEnd === -1 ? n : lineEnd).trim()
      if (/allow\(|cfg\(|deny\(|warn\(|tauri::command/.test(snippet)) {
        directives.push({ kind: 'rust_attribute', startLine, endLine: startLine, text: snippet.slice(0, 200) })
      }
      i++
      continue
    }

    // Raw string literal: r"...", r#"..."#, br#"..."#, cr#"..."#
    if (
      (ch === 'r' || ((ch === 'b' || ch === 'c') && next === 'r')) &&
      (i === 0 || !/[A-Za-z0-9_]/.test(source[i - 1]))
    ) {
      let j = ch === 'r' ? i + 1 : i + 2
      let hashes = 0
      while (j < n && source[j] === '#') {
        hashes++
        j++
      }
      if (j < n && source[j] === '"') {
        j++
        const closeSeq = '"' + '#'.repeat(hashes)
        const endIdx = source.indexOf(closeSeq, j)
        if (endIdx === -1) {
          throw new Error(`Unterminated Rust raw string at line ${lineNumberAt(source, i)}`)
        }
        i = endIdx + closeSeq.length
        continue
      }
    }

    // Normal or byte/c string literal
    if (ch === '"' || ((ch === 'b' || ch === 'c') && next === '"' && (i === 0 || !/[A-Za-z0-9_]/.test(source[i - 1])))) {
      let j = ch === '"' ? i + 1 : i + 2
      while (j < n) {
        if (source[j] === '\\') {
          j += 2
          continue
        }
        if (source[j] === '"') {
          j++
          break
        }
        j++
      }
      i = j
      continue
    }

    // Character literal (distinguish from lifetime 'a)
    if (ch === "'" || (ch === 'b' && next === "'" && (i === 0 || !/[A-Za-z0-9_]/.test(source[i - 1])))) {
      const startQuote = ch === "'" ? i : i + 1
      if (source[startQuote + 1] === '\\') {
        const endQuote = source.indexOf("'", startQuote + 3)
        if (endQuote !== -1 && endQuote - startQuote <= 12) {
          i = endQuote + 1
          continue
        }
      } else if (source[startQuote + 2] === "'") {
        i = startQuote + 3
        continue
      }
      i++
      continue
    }

    // Line comment
    if (ch === '/' && next === '/') {
      const start = i
      let j = i + 2
      while (j < n && source[j] !== '\n' && source[j] !== '\r') j++
      const raw = source.slice(start, j)
      const kind = classifyDirective(raw)
      if (kind) {
        const line = lineNumberAt(source, start)
        directives.push({ kind, startLine: line, endLine: line, text: raw.slice(0, 200) })
      }
      spans.push({ start, end: j })
      i = j
      continue
    }

    // Nested block comment /* ... /* ... */ ... */
    if (ch === '/' && next === '*') {
      const start = i
      let depth = 1
      let j = i + 2
      while (j < n && depth > 0) {
        if (source[j] === '/' && source[j + 1] === '*') {
          depth++
          j += 2
        } else if (source[j] === '*' && source[j + 1] === '/') {
          depth--
          j += 2
        } else {
          j++
        }
      }
      if (depth !== 0) {
        throw new Error(`Unterminated Rust block comment at line ${lineNumberAt(source, start)}`)
      }
      const raw = source.slice(start, j)
      const kind = classifyDirective(raw)
      if (kind) {
        directives.push({
          kind,
          startLine: lineNumberAt(source, start),
          endLine: lineNumberAt(source, j),
          text: raw.slice(0, 200),
        })
      }
      spans.push({ start, end: j })
      i = j
      continue
    }

    i++
  }
  return { stripped: applySpans(source, spans), directives, commentCount: spans.length }
}

function stripCpp(source) {
  const spans = []
  const directives = []
  let i = 0
  const n = source.length
  while (i < n) {
    const ch = source[i]
    const next = source[i + 1]
    if (ch === '"' || ch === "'") {
      let j = i + 1
      while (j < n) {
        if (source[j] === '\\') {
          j += 2
          continue
        }
        if (source[j] === ch) {
          j++
          break
        }
        j++
      }
      i = j
      continue
    }
    if (ch === '/' && next === '/') {
      const start = i
      let j = i + 2
      while (j < n && source[j] !== '\n' && source[j] !== '\r') j++
      spans.push({ start, end: j })
      i = j
      continue
    }
    if (ch === '/' && next === '*') {
      const start = i
      const endIdx = source.indexOf('*/', i + 2)
      if (endIdx === -1) throw new Error(`Unterminated C++ comment at line ${lineNumberAt(source, start)}`)
      spans.push({ start, end: endIdx + 2 })
      i = endIdx + 2
      continue
    }
    i++
  }
  return { stripped: applySpans(source, spans), directives, commentCount: spans.length }
}

function stripPython(filePath) {
  const pyCode = `
import io, json, sys, tokenize
with open(sys.argv[1], 'r', encoding='utf-8') as f:
    src = f.read()
lines = src.splitlines(keepends=True)
offsets = [0]
for ln in lines:
    offsets.append(offsets[-1] + len(ln))
spans = []
directives = []
for tok in tokenize.generate_tokens(io.StringIO(src).readline):
    if tok.type == tokenize.COMMENT:
        sline, scol = tok.start
        eline, ecol = tok.end
        start = offsets[sline - 1] + scol
        end = offsets[eline - 1] + ecol
        spans.append({'start': start, 'end': end})
        if any(k in tok.string for k in ('noqa', 'type:', 'SPDX', 'Copyright', '#!')):
            directives.append({'kind': 'py_directive', 'startLine': sline, 'endLine': eline, 'text': tok.string[:200]})
print(json.dumps({'spans': spans, 'directives': directives}))
`
  const out = execFileSync('python3', ['-c', pyCode, filePath], { encoding: 'utf8' })
  return JSON.parse(out)
}

async function walk(dir, files, excluded) {
  const entries = await readdir(dir, { withFileTypes: true })
  for (const entry of entries) {
    const full = join(dir, entry.name)
    const rel = relative(ROOT, full)
    if (entry.isDirectory()) {
      if (EXCLUDED_DIRS.has(entry.name) || rel.startsWith('src-tauri/vendor/pdfcraft/vendor')) {
        excluded.push({ path: rel, reason: rel.startsWith('src-tauri/vendor/pdfcraft/vendor') ? 'upstream_vendored_dependency' : 'excluded_directory' })
        continue
      }
      await walk(full, files, excluded)
    } else if (entry.isFile()) {
      const ext = extname(entry.name).toLowerCase()
      if (SUPPORTED_EXTS.has(ext)) {
        files.push({ full, rel, ext })
      } else {
        excluded.push({ path: rel, reason: BINARY_OR_DATA_EXTS.has(ext) ? 'non_code_or_data_asset' : 'unsupported_extension' })
      }
    }
  }
}

async function main() {
  const args = process.argv.slice(2)
  const outIdx = args.indexOf('--out')
  const outDir = outIdx >= 0 && args[outIdx + 1]
    ? resolve(args[outIdx + 1])
    : join(tmpdir(), `docsy-audit-stripped-${Date.now()}`)

  if (outDir === ROOT || outDir.startsWith(ROOT + '/')) {
    throw new Error(`Refusing to write stripped audit copy inside repository root: ${outDir}`)
  }

  await mkdir(outDir, { recursive: true })
  const files = []
  const excluded = []
  await walk(ROOT, files, excluded)

  const directivesManifest = {}
  const parseErrors = []
  const lineIntegrity = []
  const byLanguage = {}
  let totalCommentsStripped = 0

  for (const file of files) {
    byLanguage[file.ext] = (byLanguage[file.ext] || 0) + 1
    const source = await readFile(file.full, 'utf8')
    try {
      let res
      if (file.ext === '.vue') {
        res = stripVueSfc(source, file.rel)
      } else if (['.js', '.mjs', '.cjs', '.ts', '.tsx', '.jsx'].includes(file.ext)) {
        res = stripJsLike(source, file.rel)
      } else if (file.ext === '.css') {
        res = stripCss(source)
      } else if (file.ext === '.html') {
        res = stripHtmlComments(source)
      } else if (file.ext === '.rs') {
        res = stripRust(source)
      } else if (file.ext === '.cpp' || file.ext === '.h') {
        res = stripCpp(source)
      } else if (file.ext === '.py') {
        const py = stripPython(file.full)
        res = { stripped: applySpans(source, py.spans), directives: py.directives, commentCount: py.spans.length }
      }

      const origLines = source.split('\n').length
      const strippedLines = res.stripped.split('\n').length
      if (origLines !== strippedLines) {
        throw new Error(`Line-count drift: original=${origLines}, stripped=${strippedLines}`)
      }

      const dest = join(outDir, 'files', file.rel)
      await mkdir(dirname(dest), { recursive: true })
      await writeFile(dest, res.stripped, 'utf8')
      totalCommentsStripped += res.commentCount
      if (res.directives.length > 0) {
        directivesManifest[file.rel] = res.directives
      }
      lineIntegrity.push({ path: file.rel, lines: origLines, commentsStripped: res.commentCount, originalSha256: sha256(source) })
    } catch (err) {
      parseErrors.push({ path: file.rel, error: err?.message || String(err) })
    }
  }

  const coverage = {
    generatedAt: new Date().toISOString(),
    outputDir: outDir,
    scannedFiles: files.length,
    parsedSuccessfully: files.length - parseErrors.length,
    parseErrorCount: parseErrors.length,
    totalCommentsStripped,
    byLanguage,
    excludedCount: excluded.length,
    excluded,
  }

  await writeFile(join(outDir, 'coverage_manifest.json'), JSON.stringify(coverage, null, 2), 'utf8')
  await writeFile(join(outDir, 'directives_manifest.json'), JSON.stringify(directivesManifest, null, 2), 'utf8')
  await writeFile(join(outDir, 'line_map.json'), JSON.stringify(lineIntegrity, null, 2), 'utf8')
  await writeFile(join(outDir, 'parse_errors.json'), JSON.stringify(parseErrors, null, 2), 'utf8')

  console.log(JSON.stringify({
    outputDir: outDir,
    scannedFiles: coverage.scannedFiles,
    parsedSuccessfully: coverage.parsedSuccessfully,
    parseErrorCount: coverage.parseErrorCount,
    totalCommentsStripped,
    byLanguage,
  }, null, 2))

  if (parseErrors.length > 0) {
    console.error('FAIL-CLOSED: parse errors encountered:', parseErrors)
    process.exit(1)
  }
}

main().catch((err) => {
  console.error(err)
  process.exit(1)
})
