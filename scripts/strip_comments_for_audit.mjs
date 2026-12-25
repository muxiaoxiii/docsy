#!/usr/bin/env node
/**
 * Lexer-based comment stripper for zero-trust blind code audits.
 *
 * - Supports: .rs, .js, .mjs, .ts, .vue, .css, .html, .py
 * - Preserves string literals, raw strings (Rust r#"..."#), template literals, JS regex literals, and 1:1 line numbers.
 * - Extracts and records semantic directives (#[allow], eslint-*, etc.) separately.
 * - NEVER overwrites source files; writes stripped copies only to `--out <dir>`.
 * - Fails loudly on any parse/lex error (never silently skips).
 */
import { mkdir, readdir, readFile, stat, writeFile } from 'node:fs/promises'
import { dirname, extname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const SUPPORTED_EXTS = new Set(['.rs', '.js', '.mjs', '.ts', '.vue', '.css', '.html', '.py'])

function parseArgs(argv) {
  const opts = { outDir: '', targets: [] }
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === '--out' && argv[i + 1]) {
      opts.outDir = resolve(argv[++i])
    } else if (!argv[i].startsWith('--')) {
      opts.targets.push(argv[i])
    }
  }
  if (!opts.outDir) {
    throw new Error('Missing required --out <output-dir> (must be outside repo source tree)')
  }
  if (opts.outDir === ROOT || opts.outDir.startsWith(join(ROOT, 'src'))) {
    throw new Error(`Refusing to write stripped copies into source directory: ${opts.outDir}`)
  }
  return opts
}

function preserveNewlines(text) {
  return text.replace(/[^\r\n]/g, '')
}

function stripRust(code, directives) {
  let out = ''
  let i = 0
  let line = 1
  const n = code.length
  let commentCount = 0

  while (i < n) {
    const ch = code[i]
    const next = code[i + 1]

    // Raw string literals: r"...", r#"..."#, br#"..."#, cr#"..."#
    if (
      (ch === 'r' || ((ch === 'b' || ch === 'c') && next === 'r')) &&
      (i === 0 || !/[A-Za-z0-9_]/.test(code[i - 1]))
    ) {
      let j = ch === 'r' ? i + 1 : i + 2
      let hashes = 0
      while (j < n && code[j] === '#') {
        hashes += 1
        j += 1
      }
      if (j < n && code[j] === '"') {
        const start = i
        j += 1
        const closing = '"' + '#'.repeat(hashes)
        const endIdx = code.indexOf(closing, j)
        if (endIdx < 0) throw new Error(`Unterminated Rust raw string at line ${line}`)
        const seg = code.slice(start, endIdx + closing.length)
        line += (seg.match(/\n/g) || []).length
        out += seg
        i = endIdx + closing.length
        continue
      }
    }

    // Normal or byte string literal
    if (ch === '"' || ((ch === 'b' || ch === 'c') && next === '"' && (i === 0 || !/[A-Za-z0-9_]/.test(code[i - 1])))) {
      const start = i
      i += ch === '"' ? 1 : 2
      while (i < n) {
        if (code[i] === '\\') {
          i += 2
          continue
        }
        if (code[i] === '\n') line += 1
        if (code[i] === '"') {
          i += 1
          break
        }
        i += 1
      }
      out += code.slice(start, i)
      continue
    }

    // Char literal vs lifetime: 'x', '\n', '\x7f', '\u{1234}'
    if (ch === "'" || (ch === 'b' && next === "'" && (i === 0 || !/[A-Za-z0-9_]/.test(code[i - 1])))) {
      const start = i
      const quoteIdx = ch === "'" ? i : i + 1
      if (code[quoteIdx + 1] === '\\') {
        let j = quoteIdx + 2
        while (j < n && code[j] !== "'" && code[j] !== '\n') j += 1
        if (code[j] === "'") {
          out += code.slice(start, j + 1)
          i = j + 1
          continue
        }
      } else if (code[quoteIdx + 2] === "'") {
        out += code.slice(start, quoteIdx + 3)
        i = quoteIdx + 3
        continue
      }
      out += ch
      i += 1
      continue
    }

    // Line comment
    if (ch === '/' && next === '/') {
      const start = i
      while (i < n && code[i] !== '\n') i += 1
      const c = code.slice(start, i)
      commentCount += 1
      if (/^\/\/[!/]/.test(c) || /SAFETY:|TODO|FIXME|HACK/i.test(c)) {
        directives.push({ line, kind: 'rust-comment', text: c.slice(0, 120) })
      }
      continue
    }

    // Nested block comment
    if (ch === '/' && next === '*') {
      const start = i
      const startLine = line
      let depth = 1
      i += 2
      while (i < n && depth > 0) {
        if (code[i] === '\n') line += 1
        if (code[i] === '/' && code[i + 1] === '*') {
          depth += 1
          i += 2
        } else if (code[i] === '*' && code[i + 1] === '/') {
          depth -= 1
          i += 2
        } else {
          i += 1
        }
      }
      if (depth !== 0) throw new Error(`Unterminated Rust block comment at line ${startLine}`)
      commentCount += 1
      out += preserveNewlines(code.slice(start, i))
      continue
    }

    if (ch === '\n') line += 1
    out += ch
    i += 1
  }

  return { stripped: out, commentCount }
}

const REGEX_PREV_KEYWORDS = new Set(['return', 'case', 'throw', 'in', 'of', 'typeof', 'void', 'delete', 'new', 'yield', 'await'])

function canStartRegex(out) {
  const trimmed = out.trimEnd()
  if (!trimmed) return true
  const last = trimmed[trimmed.length - 1]
  if ('([{:;,=!?&|+-*%^~<>'.includes(last)) return true
  const m = trimmed.match(/([A-Za-z_$][A-Za-z0-9_$]*)$/)
  return Boolean(m && REGEX_PREV_KEYWORDS.has(m[1]))
}

function stripJs(code, directives) {
  let out = ''
  let i = 0
  let line = 1
  const n = code.length
  let commentCount = 0
  const templateBraceStack = []

  while (i < n) {
    const ch = code[i]
    const next = code[i + 1]

    // Resume template literal after closing } of ${...}
    if (ch === '}' && templateBraceStack.length > 0 && templateBraceStack[templateBraceStack.length - 1] === 0) {
      templateBraceStack.pop()
      out += '}'
      i += 1
      while (i < n) {
        if (code[i] === '\\') {
          if (code[i + 1] === '\n') line += 1
          out += code.slice(i, i + 2)
          i += 2
          continue
        }
        if (code[i] === '$' && code[i + 1] === '{') {
          templateBraceStack.push(0)
          out += '${'
          i += 2
          break
        }
        if (code[i] === '`') {
          out += '`'
          i += 1
          break
        }
        if (code[i] === '\n') line += 1
        out += code[i]
        i += 1
      }
      continue
    }

    if (templateBraceStack.length > 0) {
      if (ch === '{') templateBraceStack[templateBraceStack.length - 1] += 1
      else if (ch === '}') templateBraceStack[templateBraceStack.length - 1] -= 1
    }

    // String literals
    if (ch === "'" || ch === '"') {
      const quote = ch
      const start = i
      i += 1
      while (i < n) {
        if (code[i] === '\\') {
          if (code[i + 1] === '\n') line += 1
          i += 2
          continue
        }
        if (code[i] === '\n') line += 1
        if (code[i] === quote) {
          i += 1
          break
        }
        i += 1
      }
      out += code.slice(start, i)
      continue
    }

    // Template literal
    if (ch === '`') {
      out += '`'
      i += 1
      while (i < n) {
        if (code[i] === '\\') {
          if (code[i + 1] === '\n') line += 1
          out += code.slice(i, i + 2)
          i += 2
          continue
        }
        if (code[i] === '$' && code[i + 1] === '{') {
          templateBraceStack.push(0)
          out += '${'
          i += 2
          break
        }
        if (code[i] === '`') {
          out += '`'
          i += 1
          break
        }
        if (code[i] === '\n') line += 1
        out += code[i]
        i += 1
      }
      continue
    }

    // Line comment
    if (ch === '/' && next === '/') {
      const start = i
      while (i < n && code[i] !== '\n') i += 1
      const c = code.slice(start, i)
      commentCount += 1
      if (/eslint-|@ts-|@vitest-environment|TODO|FIXME/i.test(c)) {
        directives.push({ line, kind: 'js-directive', text: c.slice(0, 120) })
      }
      continue
    }

    // Block comment
    if (ch === '/' && next === '*') {
      const start = i
      const startLine = line
      const endIdx = code.indexOf('*/', i + 2)
      if (endIdx < 0) throw new Error(`Unterminated JS block comment at line ${startLine}`)
      const seg = code.slice(start, endIdx + 2)
      line += (seg.match(/\n/g) || []).length
      commentCount += 1
      if (/eslint-|@ts-|@vitest-environment|license/i.test(seg)) {
        directives.push({ line: startLine, kind: 'js-directive', text: seg.slice(0, 120) })
      }
      out += preserveNewlines(seg)
      i = endIdx + 2
      continue
    }

    // Regex literal
    if (ch === '/' && canStartRegex(out)) {
      const start = i
      i += 1
      let inClass = false
      while (i < n && code[i] !== '\n') {
        if (code[i] === '\\') {
          i += 2
          continue
        }
        if (code[i] === '[') inClass = true
        else if (code[i] === ']') inClass = false
        else if (code[i] === '/' && !inClass) {
          i += 1
          while (i < n && /[a-z]/i.test(code[i])) i += 1
          break
        }
        i += 1
      }
      out += code.slice(start, i)
      continue
    }

    if (ch === '\n') line += 1
    out += ch
    i += 1
  }

  return { stripped: out, commentCount }
}

function stripCss(code, directives) {
  let commentCount = 0
  const stripped = code.replace(/\/\*[\s\S]*?\*\//g, (m, offset) => {
    commentCount += 1
    if (/license|stylelint/i.test(m)) {
      const line = (code.slice(0, offset).match(/\n/g) || []).length + 1
      directives.push({ line, kind: 'css-directive', text: m.slice(0, 100) })
    }
    return preserveNewlines(m)
  })
  return { stripped, commentCount }
}

function stripHtmlComments(code) {
  let commentCount = 0
  const stripped = code.replace(/<!--[\s\S]*?-->/g, (m) => {
    commentCount += 1
    return preserveNewlines(m)
  })
  return { stripped, commentCount }
}

function stripVue(code, directives) {
  // Process top-level <script ...>...</script>, <style ...>...</style>, and <template>...</template>
  let totalComments = 0
  let out = ''
  let cursor = 0
  const blockRe = /<(script|style)\b[^>]*>([\s\S]*?)<\/\1>/gi
  let m
  while ((m = blockRe.exec(code)) !== null) {
    const before = code.slice(cursor, m.index)
    const htmlRes = stripHtmlComments(before)
    out += htmlRes.stripped
    totalComments += htmlRes.commentCount

    const full = m[0]
    const tag = m[1].toLowerCase()
    const inner = m[2]
    const openTagEnd = full.indexOf('>') + 1
    const closeTagStart = full.length - (`</${m[1]}>`).length
    const res = tag === 'script' ? stripJs(inner, directives) : stripCss(inner, directives)
    out += full.slice(0, openTagEnd) + res.stripped + full.slice(closeTagStart)
    totalComments += res.commentCount
    cursor = m.index + full.length
  }
  const tail = stripHtmlComments(code.slice(cursor))
  out += tail.stripped
  totalComments += tail.commentCount
  return { stripped: out, commentCount: totalComments }
}

function stripPython(code, directives) {
  let out = ''
  let i = 0
  let line = 1
  const n = code.length
  let commentCount = 0
  while (i < n) {
    const ch = code[i]
    if (ch === '"' || ch === "'") {
      const triple = code.slice(i, i + 3) === ch.repeat(3)
      const delim = triple ? ch.repeat(3) : ch
      const start = i
      i += delim.length
      while (i < n) {
        if (code[i] === '\\') {
          if (code[i + 1] === '\n') line += 1
          i += 2
          continue
        }
        if (code[i] === '\n') line += 1
        if (code.slice(i, i + delim.length) === delim) {
          i += delim.length
          break
        }
        i += 1
      }
      out += code.slice(start, i)
      continue
    }
    if (ch === '#') {
      const start = i
      while (i < n && code[i] !== '\n') i += 1
      const c = code.slice(start, i)
      commentCount += 1
      if (line === 1 && c.startsWith('#!')) {
        out += c // preserve shebang
      } else if (/noqa|type:|pylint|TODO|FIXME/i.test(c)) {
        directives.push({ line, kind: 'py-directive', text: c.slice(0, 120) })
      }
      continue
    }
    if (ch === '\n') line += 1
    out += ch
    i += 1
  }
  return { stripped: out, commentCount }
}

async function collectFiles(targetPath, out = []) {
  const full = resolve(ROOT, targetPath)
  const st = await stat(full)
  if (st.isFile()) {
    if (SUPPORTED_EXTS.has(extname(full))) out.push(full)
    return out
  }
  const entries = await readdir(full, { withFileTypes: true })
  for (const entry of entries) {
    if (['node_modules', 'target', 'dist', '.git'].includes(entry.name)) continue
    const next = join(full, entry.name)
    if (entry.isDirectory()) await collectFiles(next, out)
    else if (entry.isFile() && SUPPORTED_EXTS.has(extname(next))) out.push(next)
  }
  return out
}

async function main() {
  const { outDir, targets } = parseArgs(process.argv.slice(2))
  const scanTargets = targets.length ? targets : ['src', 'src-tauri/src']
  const files = []
  for (const t of scanTargets) await collectFiles(t, files)

  const uniqueFiles = [...new Set(files)].sort()
  const summary = {
    outDir,
    scanned: 0,
    failed: [],
    totalCommentsStripped: 0,
    directivesCount: 0,
    directivesSample: [],
  }

  for (const file of uniqueFiles) {
    const rel = relative(ROOT, file)
    const ext = extname(file)
    try {
      const code = await readFile(file, 'utf8')
      const directives = []
      let res
      if (ext === '.rs') res = stripRust(code, directives)
      else if (ext === '.vue') res = stripVue(code, directives)
      else if (ext === '.css') res = stripCss(code, directives)
      else if (ext === '.html') res = stripHtmlComments(code)
      else if (ext === '.py') res = stripPython(code, directives)
      else res = stripJs(code, directives)

      // Sanity check: line count must remain 100% identical for line-number mapping
      const origLines = code.split('\n').length
      const strippedLines = res.stripped.split('\n').length
      if (origLines !== strippedLines) {
        throw new Error(`Line count drift (${origLines} -> ${strippedLines})`)
      }

      const dest = join(outDir, rel)
      await mkdir(dirname(dest), { recursive: true })
      await writeFile(dest, res.stripped, 'utf8')
      summary.scanned += 1
      summary.totalCommentsStripped += res.commentCount
      summary.directivesCount += directives.length
      if (summary.directivesSample.length < 30 && directives.length) {
        for (const d of directives.slice(0, 3)) {
          summary.directivesSample.push({ file: rel, ...d })
        }
      }
    } catch (err) {
      summary.failed.push({ file: rel, error: String(err?.message || err) })
    }
  }

  console.log(JSON.stringify(summary, null, 2))
  if (summary.failed.length > 0) process.exit(1)
}

main().catch((err) => {
  console.error(err)
  process.exit(1)
})
