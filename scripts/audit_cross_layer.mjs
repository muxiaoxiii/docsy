#!/usr/bin/env node
/**
 * Docsy Cross-Layer Automated Code Audit Detector (Batch 0).
 *
 * Strictly READ-ONLY across the repository. Detects real cross-layer defects that
 * escape single-file reading and unit tests:
 *  1. IPC argument & Deserialize struct payload parity (Rust #[tauri::command] <-> JS tauriCall*)
 *  2. Tauri event emit <-> frontend listen parity
 *  3. Vue parent->child props & events contract parity + undeclared template bindings
 *  4. Listener / timer lifecycle leak candidates & keep-alive document listeners
 *  5. Rust production safety hotspots (non-test unwrap/expect, delete-before-copy, direct fs::write, #[ignore]/silent-skip tests)
 *  6. Monolith hotspots (>800 lines) & cross-file duplicated JS helper names
 */
import { readdir, readFile } from 'node:fs/promises'
import { dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')

async function walk(dir, pred, out = []) {
  let entries
  try {
    entries = await readdir(dir, { withFileTypes: true })
  } catch {
    return out
  }
  for (const e of entries) {
    if (['node_modules', 'target', 'dist', '.git'].includes(e.name)) continue
    const full = join(dir, e.name)
    if (e.isDirectory()) await walk(full, pred, out)
    else if (e.isFile() && pred(full)) out.push(full)
  }
  return out
}

function toCamel(snake) {
  return snake.replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase())
}

function toKebab(camel) {
  return camel.replace(/([a-z0-9])([A-Z])/g, '$1-$2').toLowerCase()
}

function kebabToCamel(str) {
  return str.replace(/-([a-z0-9])/g, (_, c) => c.toUpperCase())
}

function lineOf(text, idx) {
  let n = 1
  for (let i = 0; i < idx && i < text.length; i += 1) {
    if (text.charCodeAt(i) === 10) n += 1
  }
  return n
}

function stripRustTestModules(src) {
  // Remove only inline `#[cfg(test)] mod foo { ... }` blocks (preserving `;` module decls and code after blocks)
  const re = /#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{/g
  let out = ''
  let cursor = 0
  let m
  while ((m = re.exec(src)) !== null) {
    out += src.slice(cursor, m.index)
    const braceIdx = m.index + m[0].length - 1
    const bal = extractBalanced(src, braceIdx, '{', '}', true)
    if (!bal) {
      cursor = src.length
      break
    }
    cursor = bal.end + 1
    re.lastIndex = cursor
  }
  out += src.slice(cursor)
  return out
}

function extractBalanced(src, openIdx, openCh, closeCh, rustMode = false) {
  let depth = 0
  let inStr = null
  for (let i = openIdx; i < src.length; i += 1) {
    const ch = src[i]
    if (inStr) {
      if (ch === '\\') {
        i += 1
        continue
      }
      if (ch === inStr) inStr = null
      continue
    }
    if (ch === '"' || (!rustMode && (ch === "'" || ch === '`'))) {
      inStr = ch
      continue
    }
    if (ch === openCh) depth += 1
    else if (ch === closeCh) {
      depth -= 1
      if (depth === 0) return { inner: src.slice(openIdx + 1, i), end: i }
    }
  }
  return null
}

function splitTopLevelCommas(str, rustMode = false) {
  const parts = []
  let depthParen = 0
  let depthBrace = 0
  let depthBracket = 0
  let depthAngle = 0
  let inStr = null
  let start = 0
  for (let i = 0; i < str.length; i += 1) {
    const ch = str[i]
    if (inStr) {
      if (ch === '\\') {
        i += 1
        continue
      }
      if (ch === inStr) inStr = null
      continue
    }
    if (ch === '"' || (!rustMode && (ch === "'" || ch === '`'))) {
      inStr = ch
      continue
    }
    if (ch === '(') depthParen += 1
    else if (ch === ')') depthParen -= 1
    else if (ch === '{') depthBrace += 1
    else if (ch === '}') depthBrace -= 1
    else if (ch === '[') depthBracket += 1
    else if (ch === ']') depthBracket -= 1
    else if (ch === '<') depthAngle += 1
    else if (ch === '>' && str[i - 1] !== '=') depthAngle = Math.max(0, depthAngle - 1)
    else if (ch === ',' && !depthParen && !depthBrace && !depthBracket && !depthAngle) {
      parts.push(str.slice(start, i))
      start = i + 1
    }
  }
  if (start < str.length) parts.push(str.slice(start))
  return parts
}

// ── 1. Rust Commands + Deserialize Structs <-> Frontend IPC Payloads ─────────

async function parseRustStructsAndCommands() {
  const rsFiles = await walk(join(ROOT, 'src-tauri/src'), (f) => f.endsWith('.rs'))
  const structs = new Map() // StructName -> { camelCase, fields: Map<jsName, { required, rustName, ty }> }
  const commands = new Map() // cmdName -> { file, line, params: Map<jsName, { required, rustName, ty, structName }> }

  for (const file of rsFiles) {
    const rel = relative(ROOT, file)
    const raw = await readFile(file, 'utf8')
    const prod = stripRustTestModules(raw)

    // Parse Deserialize structs
    const structRe = /((?:#\[[^\]]*\]\s*)+)(?:pub(?:\([^)]*\))?\s+)?struct\s+([A-Z][A-Za-z0-9_]*)\s*\{/g
    let sm
    while ((sm = structRe.exec(prod)) !== null) {
      const attrs = sm[1]
      const name = sm[2]
      if (!/Deserialize/.test(attrs)) continue
      const braceIdx = sm.index + sm[0].length - 1
      const bal = extractBalanced(prod, braceIdx, '{', '}', true)
      if (!bal) continue
      const camelCase = /rename_all\s*=\s*"camelCase"/.test(attrs)
      const structDefault = /serde\([^)]*\bdefault\b/.test(attrs)
      const fields = new Map()
      let hasFlatten = false
      for (const rawField of splitTopLevelCommas(bal.inner, true)) {
        const cleaned = rawField.replace(/\/\/[^\n]*/g, '').trim()
        if (!cleaned) continue
        const fMatch = cleaned.match(/((?:#\[[^\]]*\]\s*)*)(?:pub(?:\([^)]*\))?\s+)?([a-z_][a-z0-9_]*)\s*:\s*([\s\S]+)$/)
        if (!fMatch) continue
        const fAttrs = fMatch[1] || ''
        if (/serde\([^)]*\bskip\b/.test(fAttrs)) continue
        if (/serde\([^)]*\bflatten\b/.test(fAttrs)) {
          hasFlatten = true
          continue
        }
        const rustName = fMatch[2]
        const ty = fMatch[3].trim()
        const renameMatch = fAttrs.match(/rename\s*=\s*"([^"]+)"/)
        const jsName = renameMatch ? renameMatch[1] : camelCase ? toCamel(rustName) : rustName
        const isOpt = /^Option</.test(ty) || structDefault || /serde\([^)]*\bdefault\b/.test(fAttrs)
        fields.set(jsName, { required: !isOpt, rustName, ty })
      }
      structs.set(name, { file: rel, camelCase, hasFlatten, fields })
    }

    // Parse #[tauri::command] functions (handles pub, pub(crate), private, sync/async, and doc comments)
    const cmdRe = /#\[tauri::command[^\]]*\](?:\s*(?:#\[[^\]]*\]|\/\/[^\n]*))*\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([a-z0-9_]+)\s*\(/g
    let cm
    while ((cm = cmdRe.exec(prod)) !== null) {
      const cmdName = cm[1]
      const parenIdx = cm.index + cm[0].length - 1
      const bal = extractBalanced(prod, parenIdx, '(', ')', true)
      if (!bal) continue
      const params = new Map()
      for (const rawParam of splitTopLevelCommas(bal.inner, true)) {
        const cleaned = rawParam.replace(/\/\/[^\n]*/g, '').trim()
        if (!cleaned) continue
        const pMatch = cleaned.match(/(?:mut\s+)?([a-z_][a-z0-9_]*)\s*:\s*([\s\S]+)$/)
        if (!pMatch) continue
        const rustName = pMatch[1]
        const ty = pMatch[2].trim()
        // Skip Tauri injected arguments
        if (/\b(?:State|AppHandle|Window|WebviewWindow|Channel|Invoke|Request)\b/.test(ty)) continue
        const jsName = toCamel(rustName)
        const isOpt = /^Option</.test(ty)
        const structMatch = ty.match(/(?:[a-z0-9_:]+::)?([A-Z][A-Za-z0-9_]*)$/)
        params.set(jsName, {
          required: !isOpt,
          rustName,
          ty,
          structName: structMatch ? structMatch[1] : null,
        })
      }
      commands.set(cmdName, { file: rel, line: lineOf(prod, cm.index), params })
    }
  }
  return { structs, commands }
}

function extractObjectLiteralKeys(objSrc) {
  const keys = new Map() // key -> rawValueExpr
  let hasSpread = false
  for (const part of splitTopLevelCommas(objSrc)) {
    const t = part.replace(/\/\/[^\n]*/g, '').replace(/\/\*[\s\S]*?\*\//g, '').trim()
    if (!t) continue
    if (t.startsWith('...')) {
      hasSpread = true
      continue
    }
    const kv = t.match(/^(['"]?([A-Za-z0-9_$]+)['"]?)\s*:\s*([\s\S]+)$/)
    if (kv) {
      keys.set(kv[2], kv[3].trim())
    } else if (/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(t)) {
      keys.set(t, t) // shorthand property
    }
  }
  return { keys, hasSpread }
}

async function checkIpcArgumentParity() {
  const { structs, commands } = await parseRustStructsAndCommands()
  const jsFiles = await walk(join(ROOT, 'src'), (f) => /\.(js|vue)$/.test(f) && !f.endsWith('.test.js'))
  const issues = []
  let checkedCalls = 0

  const callRe = /(?:tauriCallSafe|tauriCallQuiet|tauriCall|invoke)\(\s*['"]([a-z0-9_]+)['"]\s*(,\s*\{)?/g
  for (const file of jsFiles) {
    const rel = relative(ROOT, file)
    const text = await readFile(file, 'utf8')
    let m
    while ((m = callRe.exec(text)) !== null) {
      const cmdName = m[1]
      const cmd = commands.get(cmdName)
      if (!cmd) continue
      const line = lineOf(text, m.index)
      checkedCalls += 1

      if (!m[2]) {
        // Called with no payload object (or non-literal payload)
        const after = text.slice(m.index + m[0].length, m.index + m[0].length + 40).trim()
        if (after.startsWith(')')) {
          const missingReq = [...cmd.params.entries()].filter(([, p]) => p.required).map(([k]) => k)
          if (missingReq.length) {
            issues.push({
              severity: 'HIGH',
              kind: 'missing-required-ipc-args',
              file: rel,
              line,
              cmd: cmdName,
              missing: missingReq,
            })
          }
        }
        continue
      }

      const braceIdx = m.index + m[0].length - 1
      const bal = extractBalanced(text, braceIdx, '{', '}')
      if (!bal) continue
      const { keys, hasSpread } = extractObjectLiteralKeys(bal.inner)

      // Check unknown top-level keys
      for (const k of keys.keys()) {
        if (!cmd.params.has(k)) {
          issues.push({
            severity: 'MEDIUM',
            kind: 'unknown-ipc-param',
            file: rel,
            line,
            cmd: cmdName,
            key: k,
            expected: [...cmd.params.keys()],
          })
        }
      }

      // Check missing required top-level keys
      if (!hasSpread) {
        const missingReq = [...cmd.params.entries()]
          .filter(([k, p]) => p.required && !keys.has(k))
          .map(([k]) => k)
        if (missingReq.length) {
          issues.push({
            severity: 'HIGH',
            kind: 'missing-required-ipc-param',
            file: rel,
            line,
            cmd: cmdName,
            missing: missingReq,
          })
        }
      }

      // Inspect nested struct object literals (e.g. `{ args: { ... } }`)
      for (const [k, valExpr] of keys.entries()) {
        const p = cmd.params.get(k)
        if (!p?.structName || !structs.has(p.structName)) continue
        if (!valExpr.startsWith('{')) continue
        const innerBal = extractBalanced(valExpr, 0, '{', '}')
        if (!innerBal) continue
        const st = structs.get(p.structName)
        const innerObj = extractObjectLiteralKeys(innerBal.inner)
        if (!st.hasFlatten) {
          for (const fk of innerObj.keys.keys()) {
            if (!st.fields.has(fk)) {
              issues.push({
                severity: 'HIGH',
                kind: 'unknown-struct-field',
                file: rel,
                line,
                cmd: cmdName,
                struct: p.structName,
                field: fk,
                expected: [...st.fields.keys()],
              })
            }
          }
        }
        if (!innerObj.hasSpread) {
          const missingFields = [...st.fields.entries()]
            .filter(([fk, fd]) => fd.required && !innerObj.keys.has(fk))
            .map(([fk]) => fk)
          if (missingFields.length) {
            issues.push({
              severity: 'HIGH',
              kind: 'missing-required-struct-field',
              file: rel,
              line,
              cmd: cmdName,
              struct: p.structName,
              missing: missingFields,
            })
          }
        }
      }
    }
  }

  return { parsedCommands: commands.size, parsedStructs: structs.size, checkedCalls, issues }
}

// ── 2. Tauri Event Emit <-> Listen Parity ────────────────────────────────────

async function checkEventParity() {
  const rsFiles = await walk(join(ROOT, 'src-tauri/src'), (f) => f.endsWith('.rs'))
  const jsFiles = await walk(join(ROOT, 'src'), (f) => /\.(js|vue)$/.test(f) && !f.endsWith('.test.js'))

  const emitted = new Map() // event -> [{ file, line }]
  const listened = new Map() // event -> [{ file, line }]

  const emitRe = /\.(?:emit|emit_to|emit_event)\(\s*(?:[^,"]+,\s*)?"([a-z0-9_:-]+)"/g
  for (const file of rsFiles) {
    const rel = relative(ROOT, file)
    const prod = stripRustTestModules(await readFile(file, 'utf8'))
    let m
    while ((m = emitRe.exec(prod)) !== null) {
      const ev = m[1]
      if (!emitted.has(ev)) emitted.set(ev, [])
      emitted.get(ev).push({ file: rel, line: lineOf(prod, m.index) })
    }
  }

  const listenRe = /\b(?:listen|listenDesktop|once)\(\s*['"]([a-z0-9_:-]+)['"]/g
  for (const file of jsFiles) {
    const rel = relative(ROOT, file)
    const text = await readFile(file, 'utf8')
    let m
    while ((m = listenRe.exec(text)) !== null) {
      const ev = m[1]
      if (ev.startsWith('tauri://')) continue
      if (!listened.has(ev)) listened.set(ev, [])
      listened.get(ev).push({ file: rel, line: lineOf(text, m.index) })
    }
  }

  const emittedButUnlistened = []
  for (const [ev, locs] of emitted) {
    if (!listened.has(ev)) emittedButUnlistened.push({ event: ev, locations: locs })
  }
  const listenedButUnemitted = []
  for (const [ev, locs] of listened) {
    if (!emitted.has(ev)) listenedButUnemitted.push({ event: ev, locations: locs })
  }

  return {
    emittedCount: emitted.size,
    listenedCount: listened.size,
    emittedButUnlistened,
    listenedButUnemitted,
  }
}

// ── 3. Vue Component Props & Emits Contract Parity ───────────────────────────

const STANDARD_ATTRS = new Set([
  'class', 'style', 'id', 'ref', 'key', 'is', 'title', 'role', 'tabindex', 'inert', 'slot',
  'v-if', 'v-else', 'v-else-if', 'v-for', 'v-show', 'v-model', 'v-loading',
])
const NATIVE_DOM_EVENTS = new Set([
  'click', 'dblclick', 'mousedown', 'mouseup', 'mousemove', 'pointerdown', 'pointerup',
  'keydown', 'keyup', 'keypress', 'focus', 'focusin', 'focusout', 'blur', 'wheel', 'scroll',
  'dragover', 'dragleave', 'drop', 'contextmenu',
])

function parseVueContract(vueSrc) {
  const scriptMatch = vueSrc.match(/<script\b[^>]*>([\s\S]*?)<\/script>/i)
  if (!scriptMatch) return { props: null, emits: null, hasInheritAttrsFalse: false }
  const script = scriptMatch[1]

  let props = null
  const propsIdx = script.indexOf('defineProps(')
  if (propsIdx >= 0) {
    const bal = extractBalanced(script, propsIdx + 'defineProps('.length - 1, '(', ')')
    if (bal) {
      const inner = bal.inner.trim()
      props = new Set()
      if (inner.startsWith('[')) {
        for (const m of inner.matchAll(/['"]([A-Za-z0-9_-]+)['"]/g)) props.add(kebabToCamel(m[1]))
      } else if (inner.startsWith('{')) {
        const objBal = extractBalanced(inner, 0, '{', '}')
        if (objBal) {
          const { keys } = extractObjectLiteralKeys(objBal.inner)
          for (const k of keys.keys()) props.add(kebabToCamel(k))
        }
      }
    }
  }

  let emits = null
  const emitsIdx = script.indexOf('defineEmits(')
  if (emitsIdx >= 0) {
    const bal = extractBalanced(script, emitsIdx + 'defineEmits('.length - 1, '(', ')')
    if (bal) {
      const inner = bal.inner.trim()
      emits = new Set()
      if (inner.startsWith('[')) {
        for (const m of inner.matchAll(/['"]([A-Za-z0-9_:-]+)['"]/g)) emits.add(m[1])
      } else if (inner.startsWith('{')) {
        const objBal = extractBalanced(inner, 0, '{', '}')
        if (objBal) {
          const { keys } = extractObjectLiteralKeys(objBal.inner)
          for (const k of keys.keys()) emits.add(k)
        }
      }
    }
  }

  return { props, emits }
}

async function checkVueComponentContracts() {
  const vueFiles = await walk(join(ROOT, 'src'), (f) => f.endsWith('.vue'))
  const contracts = new Map() // absPath -> { props, emits }
  for (const file of vueFiles) {
    contracts.set(file, parseVueContract(await readFile(file, 'utf8')))
  }

  const issues = []
  for (const file of vueFiles) {
    const rel = relative(ROOT, file)
    const src = await readFile(file, 'utf8')
    const scriptMatch = src.match(/<script\b[^>]*>([\s\S]*?)<\/script>/i)
    const tplMatch = src.match(/<template\b[^>]*>([\s\S]*?)<\/template>/i)
    if (!scriptMatch || !tplMatch) continue

    const imports = new Map() // ComponentName -> absPath
    const impRe = /import\s+([A-Z][A-Za-z0-9_]*)\s+from\s+['"]([^'"]+\.vue)['"]/g
    let im
    while ((im = impRe.exec(scriptMatch[1])) !== null) {
      const rawPath = im[2]
      const targetAbs = rawPath.startsWith('@/')
        ? resolve(ROOT, 'src', rawPath.slice(2))
        : resolve(dirname(file), rawPath)
      if (contracts.has(targetAbs)) imports.set(im[1], targetAbs)
    }

    const tpl = tplMatch[1]
    const tplOffset = src.indexOf(tpl)
    for (const [compName, targetAbs] of imports) {
      const contract = contracts.get(targetAbs)
      if (!contract) continue
      const tagRe = new RegExp(`<(${compName}|${toKebab(compName)})\\b([\\s\\S]*?)\\/?>`, 'g')
      let tm
      while ((tm = tagRe.exec(tpl)) !== null) {
        const attrChunk = tm[2]
        const line = lineOf(src, tplOffset + tm.index)
        // Extract attributes: v-model:foo, :foo, @foo, foo=
        const attrRe = /(?:^|\s)(v-model(?::([A-Za-z0-9_-]+))?|:[A-Za-z0-9_-]+|@[A-Za-z0-9_.:-]+|[a-zA-Z][a-zA-Z0-9_-]*)(?:\s*=\s*(?:"[^"]*"|'[^']*'))?/g
        let am
        while ((am = attrRe.exec(attrChunk)) !== null) {
          const rawAttr = am[1]
          if (rawAttr.startsWith('v-model')) {
            const propName = am[2] ? kebabToCamel(am[2]) : 'modelValue'
            if (contract.props && !contract.props.has(propName)) {
              issues.push({
                severity: 'HIGH',
                kind: 'unknown-vmodel-prop',
                file: rel,
                line,
                component: compName,
                prop: propName,
              })
            }
          } else if (rawAttr.startsWith(':')) {
            const propName = kebabToCamel(rawAttr.slice(1))
            if (STANDARD_ATTRS.has(rawAttr.slice(1)) || rawAttr.slice(1).startsWith('aria-') || rawAttr.slice(1).startsWith('data-')) continue
            if (contract.props && !contract.props.has(propName)) {
              issues.push({
                severity: 'MEDIUM',
                kind: 'unknown-prop',
                file: rel,
                line,
                component: compName,
                prop: propName,
              })
            }
          } else if (rawAttr.startsWith('@')) {
            const evName = rawAttr.slice(1).split('.')[0]
            if (NATIVE_DOM_EVENTS.has(evName)) continue
            if (contract.emits && !contract.emits.has(evName) && !contract.emits.has(kebabToCamel(evName))) {
              issues.push({
                severity: 'HIGH',
                kind: 'unknown-emit',
                file: rel,
                line,
                component: compName,
                event: evName,
              })
            }
          } else {
            if (STANDARD_ATTRS.has(rawAttr) || rawAttr.startsWith('v-') || rawAttr.startsWith('aria-') || rawAttr.startsWith('data-')) continue
            const propName = kebabToCamel(rawAttr)
            if (contract.props && !contract.props.has(propName)) {
              issues.push({
                severity: 'LOW',
                kind: 'unknown-static-prop',
                file: rel,
                line,
                component: compName,
                prop: propName,
              })
            }
          }
        }
      }
    }
  }
  return { scannedVueComponents: vueFiles.length, issues }
}

// ── 4. Lifecycle Listener & Timer Leak Candidates ────────────────────────────

async function checkLifecycleLeaks() {
  const files = await walk(join(ROOT, 'src'), (f) => /\.(js|vue)$/.test(f) && !f.endsWith('.test.js'))
  const issues = []
  for (const file of files) {
    const rel = relative(ROOT, file)
    const src = await readFile(file, 'utf8')
    const adds = (src.match(/\b(?:window|document)\.addEventListener\(/g) || []).length
    const removes = (src.match(/\b(?:window|document)\.removeEventListener\(/g) || []).length
    if (adds > 0 && removes === 0) {
      issues.push({ kind: 'unmatched-addEventListener', file: rel, adds, removes })
    }
    const intervals = (src.match(/\bsetInterval\(/g) || []).length
    const clears = (src.match(/\bclearInterval\(/g) || []).length
    if (intervals > 0 && clears === 0) {
      issues.push({ kind: 'unmatched-setInterval', file: rel, intervals, clears })
    }
    const listens = (src.match(/\b(?:listen|listenDesktop)\(\s*['"]/g) || []).length
    const hasUnmount = /\bon(?:BeforeUnmount|Unmounted|ScopeDispose)\b/.test(src)
    if (listens > 0 && !hasUnmount && !rel.startsWith('src/stores/') && !rel.startsWith('src/core/')) {
      issues.push({ kind: 'tauri-listen-without-unmount', file: rel, listens })
    }
  }
  return issues
}

// ── 5. Rust Safety Hotspots & Ignored/Silent-Skip Tests ──────────────────────

async function checkRustHotspots() {
  const rsFiles = await walk(join(ROOT, 'src-tauri/src'), (f) => f.endsWith('.rs'))
  const prodUnwraps = []
  const ignoredTests = []
  const silentSkipTests = []

  for (const file of rsFiles) {
    const rel = relative(ROOT, file)
    const raw = await readFile(file, 'utf8')
    const prod = stripRustTestModules(raw)

    const isTestOnlyFile = /(?:^|\/)(?:tests|.*_tests|review_probe)\.rs$/.test(rel) || /^\s*#!\[cfg\(test\)\]/.test(raw)
    // Non-test unwrap() count (excluding LazyLock::new(|| Regex::new(...).unwrap()))
    let unwrapCount = 0
    if (!isTestOnlyFile) {
      for (const line of prod.split('\n')) {
        const code = line.replace(/\/\/.*$/, '')
        if (/\.unwrap\(\)/.test(code) && !/Regex::new|LazyLock::new/.test(code)) {
          unwrapCount += 1
        }
      }
    }
    if (unwrapCount > 0) prodUnwraps.push({ file: rel, count: unwrapCount })

    // Ignored tests
    const ignRe = /#\[ignore(?:\s*=\s*"([^"]*)")?\]\s*(?:#\[[^\]]*\]\s*)*(?:async\s+)?fn\s+([a-z0-9_]+)/g
    let im
    while ((im = ignRe.exec(raw)) !== null) {
      ignoredTests.push({ file: rel, fn: im[2], reason: im[1] || '' })
    }

    // Silent-skip tests (returning early when external tool / sample is absent)
    const testIdx = raw.search(/#\[cfg\(test\)\]/)
    if (testIdx >= 0) {
      const testChunk = raw.slice(testIdx)
      const skipRe = /#\[test\]\s*(?:async\s+)?fn\s+([a-z0-9_]+)\s*\([^)]*\)\s*\{([\s\S]*?)(?=\n\s*#\[|$)/g
      let sm
      while ((sm = skipRe.exec(testChunk)) !== null) {
        if (/if\s+![^\n]*(?:exists|available|which|find_|path|present)[^\n]*\{\s*(?:e?println![^\n]*;\s*)?return;?\s*\}/.test(sm[2])) {
          silentSkipTests.push({ file: rel, fn: sm[1] })
        }
      }
    }
  }

  prodUnwraps.sort((a, b) => b.count - a.count)
  return {
    prodUnwrapFiles: prodUnwraps.slice(0, 25),
    totalProdUnwraps: prodUnwraps.reduce((s, x) => s + x.count, 0),
    ignoredTestsCount: ignoredTests.length,
    ignoredTests,
    silentSkipTests,
  }
}

// ── 6. Monolith Hotspots (>800 lines) ────────────────────────────────────────

async function checkMonoliths() {
  const all = [
    ...(await walk(join(ROOT, 'src'), (f) => /\.(js|vue)$/.test(f) && !f.endsWith('.test.js'))),
    ...(await walk(join(ROOT, 'src-tauri/src'), (f) => f.endsWith('.rs'))),
  ]
  const large = []
  for (const file of all) {
    const lines = (await readFile(file, 'utf8')).split('\n').length
    if (lines >= 800) large.push({ file: relative(ROOT, file), lines })
  }
  large.sort((a, b) => b.lines - a.lines)
  return large
}

async function main() {
  const report = {
    generatedAt: new Date().toISOString(),
    ipcArgumentParity: await checkIpcArgumentParity(),
    eventParity: await checkEventParity(),
    vueComponentContracts: await checkVueComponentContracts(),
    lifecycleLeaks: await checkLifecycleLeaks(),
    rustHotspots: await checkRustHotspots(),
    monoliths: await checkMonoliths(),
  }
  console.log(JSON.stringify(report, null, 2))
}

main().catch((err) => {
  console.error(err)
  process.exit(1)
})
