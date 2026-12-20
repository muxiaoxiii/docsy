#!/usr/bin/env node
/**
 * External dependency & toolchain sync checker.
 *
 * Offline mode (default, runs in CI):
 *   Verifies that pinned versions & SHA-256 digests in `scripts/toolchain-manifest.json`
 *   match `src-tauri/src/external/managed.rs`, `scripts/prepare-doc2x.mjs`,
 *   `.github/workflows/build-desktop.yml`, `.github/workflows/build-doclet-diagnostic.yml`,
 *   and `site/public/data/tools.json`.
 *
 * Online mode (`--online`):
 *   Queries upstream GitHub Releases (qpdf, poppler-windows) and npm registry
 *   (@jitword/doc2docx-*) to report available upstream updates so maintainers can
 *   follow external dependency releases cleanly and deterministically.
 */

import { readFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const read = (rel) => readFileSync(join(ROOT, rel), 'utf8')
const manifest = JSON.parse(read('scripts/toolchain-manifest.json'))

const errors = []
const assertContains = (rel, needle, label) => {
  const text = read(rel)
  if (!text.includes(needle)) {
    errors.push(`${rel} is out of sync with toolchain-manifest.json (${label}: expected ${needle})`)
  }
}

// 1. qpdf parity
for (const [plat, spec] of Object.entries(manifest.tools.qpdf.platforms)) {
  assertContains('src-tauri/src/external/managed.rs', spec.sha256, `qpdf ${plat} sha256`)
}
const winQpdf = manifest.tools.qpdf.platforms['windows-x86_64']
assertContains('.github/workflows/build-desktop.yml', winQpdf.url, 'build-desktop win qpdf url')
assertContains('.github/workflows/build-doclet-diagnostic.yml', winQpdf.url, 'diagnostic win qpdf url')
assertContains('site/public/data/tools.json', winQpdf.url, 'tools.json win qpdf url')
assertContains('site/public/data/tools.json', winQpdf.sha256, 'tools.json win qpdf sha256')

// 2. poppler parity
const winPoppler = manifest.tools.poppler.platforms['windows-x86_64']
assertContains('src-tauri/src/external/managed.rs', winPoppler.url, 'managed.rs win poppler url')
assertContains('src-tauri/src/external/managed.rs', winPoppler.sha256, 'managed.rs win poppler sha256')
assertContains('.github/workflows/build-desktop.yml', winPoppler.url, 'build-desktop win poppler url')
assertContains('.github/workflows/build-doclet-diagnostic.yml', winPoppler.url, 'diagnostic win poppler url')
assertContains('site/public/data/tools.json', winPoppler.url, 'tools.json win poppler url')
assertContains('site/public/data/tools.json', winPoppler.sha256, 'tools.json win poppler sha256')

// 3. doc2x parity
for (const [plat, spec] of Object.entries(manifest.tools.doc2x.platforms)) {
  assertContains('scripts/prepare-doc2x.mjs', spec.sha256, `doc2x ${plat} sha256`)
}

if (errors.length > 0) {
  console.error('External toolchain manifest drift detected:')
  for (const e of errors) console.error(' -', e)
  process.exit(1)
}
console.log('External toolchain manifest in sync across managed.rs, prepare-doc2x.mjs, workflows, and site/tools.json.')

if (process.argv.includes('--online')) {
  const checks = [
    { name: 'qpdf', current: manifest.tools.qpdf.version, api: 'https://api.github.com/repos/qpdf/qpdf/releases/latest' },
    { name: 'poppler', current: manifest.tools.poppler.version, api: 'https://api.github.com/repos/oschwartz10612/poppler-windows/releases/latest' },
    { name: 'doc2x', current: manifest.tools.doc2x.version, npm: 'https://registry.npmjs.org/@jitword/doc2docx-darwin-arm64/latest' },
  ]
  for (const c of checks) {
    try {
      const resp = await fetch(c.api || c.npm, { headers: { 'User-Agent': 'Docsy-DepCheck' } })
      if (!resp.ok) {
        console.log(`[online] ${c.name}: HTTP ${resp.status}`)
        continue
      }
      const data = await resp.json()
      const latest = String(c.api ? data.tag_name : data.version || '').replace(/^v/i, '')
      const status = latest === c.current ? 'UP-TO-DATE' : `UPDATE AVAILABLE (${c.current} -> ${latest})`
      console.log(`[online] ${c.name}: ${status}`)
    } catch (err) {
      console.log(`[online] ${c.name}: check failed (${err?.message || err})`)
    }
  }
}
