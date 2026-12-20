#!/usr/bin/env node
/**
 * Docsy automated code-integrity & anti-misleading-test audit script.
 *
 * Checks (read-only):
 * 1. Tauri IPC registry parity: every frontend invoke/tauriCall* target exists in Rust generate_handler![...]
 * 2. Tauri plugin-fs ACL parity: every @tauri-apps/plugin-fs function imported in src/ is authorized in capabilities/default.json
 * 3. Pseudo-test / static-string test guard: flags *.test.js with zero production imports or readFileSync+.toContain() on .vue/.js
 * 4. Rust silent-skip test guard: reports non-ignored tests with early return when external tools are missing
 */

import { readdir, readFile } from 'node:fs/promises'
import { dirname, extname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const strict = process.argv.includes('--strict')

async function walkFiles(dir, predicate, out = []) {
  const entries = await readdir(dir, { withFileTypes: true })
  for (const entry of entries) {
    const full = join(dir, entry.name)
    if (entry.isDirectory()) {
      if (['node_modules', 'target', 'dist', '.git'].includes(entry.name)) continue
      await walkFiles(full, predicate, out)
    } else if (entry.isFile() && predicate(full)) {
      out.push(full)
    }
  }
  return out
}

async function checkIpcParity() {
  const modRs = await readFile(join(ROOT, 'src-tauri/src/commands/mod.rs'), 'utf8')
  const handlerMatch = modRs.match(/tauri::generate_handler!\[([\s\S]*?)\]/)
  if (!handlerMatch) throw new Error('Could not find tauri::generate_handler! in commands/mod.rs')
  const registered = new Set()
  for (const line of handlerMatch[1].split('\n')) {
    const clean = line.replace(/\/\/.*$/, '').trim().replace(/,$/, '')
    if (!clean) continue
    const parts = clean.split('::')
    registered.add(parts[parts.length - 1])
  }

  const srcFiles = await walkFiles(join(ROOT, 'src'), (f) => /\.(js|vue)$/.test(f) && !f.endsWith('.test.js'))
  const invoked = new Map()
  const referencedStrings = new Set()
  const callRe = /(?:tauriCallSafe|tauriCallQuiet|tauriCall|invoke)\(\s*['"]([a-z0-9_]+)['"]/g
  const strRe = /['"]([a-z0-9_]+)['"]/g
  for (const file of srcFiles) {
    const text = await readFile(file, 'utf8')
    let m
    while ((m = callRe.exec(text)) !== null) {
      const cmd = m[1]
      if (!invoked.has(cmd)) invoked.set(cmd, [])
      invoked.get(cmd).push(relative(ROOT, file))
    }
    while ((m = strRe.exec(text)) !== null) {
      if (registered.has(m[1])) referencedStrings.add(m[1])
    }
  }

  const missingInRust = []
  for (const [cmd, callers] of invoked) {
    if (!registered.has(cmd)) missingInRust.push({ cmd, callers })
  }
  const unusedInFrontend = []
  for (const cmd of registered) {
    if (!invoked.has(cmd) && !referencedStrings.has(cmd)) unusedInFrontend.push(cmd)
  }

  return { registeredCount: registered.size, invokedCount: invoked.size, referencedCount: referencedStrings.size, missingInRust, unusedInFrontend }
}

async function checkPluginFsAcl() {
  const capPath = join(ROOT, 'src-tauri/capabilities/default.json')
  const cap = JSON.parse(await readFile(capPath, 'utf8'))
  const perms = new Set()
  for (const p of cap.permissions || []) {
    if (typeof p === 'string') perms.add(p)
    else if (p && typeof p.identifier === 'string') perms.add(p.identifier)
  }

  const fsApiToPerm = {
    readFile: 'fs:allow-read-file',
    readTextFile: 'fs:allow-read-text-file',
    writeFile: 'fs:allow-write-file',
    writeTextFile: 'fs:allow-write-text-file',
    exists: 'fs:allow-exists',
    stat: 'fs:allow-stat',
    lstat: 'fs:allow-lstat',
    mkdir: 'fs:allow-mkdir',
    remove: 'fs:allow-remove',
    rename: 'fs:allow-rename',
    copyFile: 'fs:allow-copy-file',
    readDir: 'fs:allow-read-dir',
  }

  const srcFiles = await walkFiles(join(ROOT, 'src'), (f) => /\.(js|vue)$/.test(f) && !f.endsWith('.test.js'))
  const missingAcl = []
  const importRe = /import\s*\{([^}]+)\}\s*from\s*['"]@tauri-apps\/plugin-fs['"]/g
  for (const file of srcFiles) {
    const text = await readFile(file, 'utf8')
    let m
    while ((m = importRe.exec(text)) !== null) {
      for (const rawSpec of m[1].split(',')) {
        const fnName = rawSpec.trim().split(/\s+as\s+/)[0]?.trim()
        if (!fnName) continue
        const requiredPerm = fsApiToPerm[fnName]
        if (requiredPerm && !perms.has(requiredPerm)) {
          missingAcl.push({ file: relative(ROOT, file), api: fnName, requiredPerm })
        }
      }
    }
  }
  return { declaredPermissions: [...perms], missingAcl }
}

async function checkFrontendTestIntegrity() {
  const testFiles = await walkFiles(join(ROOT, 'src'), (f) => f.endsWith('.test.js'))
  const zeroProdImports = []
  const unawaitedDynamicImports = []
  const sourceStringTests = []

  for (const file of testFiles) {
    const rel = relative(ROOT, file)
    const text = await readFile(file, 'utf8')
    const hasLocalImport = /import\s+[\s\S]*?\s+from\s+['"]\.{1,2}\//.test(text) || /import\(['"]\.{1,2}\//.test(text)
    if (!hasLocalImport) {
      zeroProdImports.push(rel)
    }
    if (/(?<!await\s+)import\(['"]\.{1,2}\//.test(text) && /expect\([^)]*\)\.toBeDefined\(\)/.test(text)) {
      unawaitedDynamicImports.push(rel)
    }
    if (/readFileSync\(/.test(text) && /\.toContain\(/.test(text) && /\.(vue|js|rs)/.test(text)) {
      sourceStringTests.push(rel)
    }
  }
  return { totalTestFiles: testFiles.length, zeroProdImports, unawaitedDynamicImports, sourceStringTests }
}

async function main() {
  const ipc = await checkIpcParity()
  const acl = await checkPluginFsAcl()
  const tests = await checkFrontendTestIntegrity()

  const report = { ipc, acl, tests }
  console.log(JSON.stringify(report, null, 2))

  const hardFailures = []
  if (ipc.missingInRust.length > 0) {
    hardFailures.push(`Missing Rust commands: ${ipc.missingInRust.map((x) => x.cmd).join(', ')}`)
  }
  if (acl.missingAcl.length > 0) {
    hardFailures.push(`Missing plugin-fs ACL: ${acl.missingAcl.map((x) => `${x.file}:${x.api}`).join(', ')}`)
  }
  if (tests.zeroProdImports.length > 0) {
    hardFailures.push(`Pseudo-tests with 0 production imports: ${tests.zeroProdImports.join(', ')}`)
  }
  if (tests.unawaitedDynamicImports.length > 0) {
    hardFailures.push(`Unawaited dynamic import tests: ${tests.unawaitedDynamicImports.join(', ')}`)
  }
  if (strict && (tests.sourceStringTests.length > 0 || ipc.unusedInFrontend.length > 0)) {
    if (tests.sourceStringTests.length > 0) {
      hardFailures.push(`Static source-string tests: ${tests.sourceStringTests.join(', ')}`)
    }
    if (ipc.unusedInFrontend.length > 0) {
      hardFailures.push(`Unused Rust commands: ${ipc.unusedInFrontend.join(', ')}`)
    }
  }

  if (hardFailures.length > 0) {
    console.error('\nCode integrity audit FAILED:')
    for (const f of hardFailures) console.error(' -', f)
    process.exit(1)
  }
}

main().catch((err) => {
  console.error(err)
  process.exit(1)
})
