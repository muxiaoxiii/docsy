#!/usr/bin/env node
/**
 * External dependency, toolchain & vendored upstream sync checker.
 *
 * Offline mode (default, runs in CI):
 *   Verifies that pinned versions & SHA-256 digests in `scripts/toolchain-manifest.json`
 *   match `src-tauri/src/external/managed.rs`, `scripts/prepare-doc2x.mjs`,
 *   `.github/workflows/build-desktop.yml`, `.github/workflows/build-doclet-diagnostic.yml`,
 *   `site/public/data/tools.json`, `src-tauri/vendor/pdfcraft/VENDOR.md`, and
 *   `src-tauri/vendor/docsy-anydoc/Cargo.toml`.
 *
 * Online mode (`--online`):
 *   Uses `git ls-remote` (avoids unauthenticated GitHub REST API 403 rate limits) and npm registry
 *   to check upstream tags for qpdf, poppler-windows, doc2x, storytold/pdfcraft, and firecrawl/anydoc.
 */

import { execFileSync } from 'node:child_process'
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

// 4. Vendored crate parity (pdfcraft, docsy-anydoc)
if (manifest.vendored?.pdfcraft) {
  const pc = manifest.vendored.pdfcraft
  assertContains('src-tauri/vendor/pdfcraft/VENDOR.md', `v${pc.version}`, 'pdfcraft VENDOR.md version')
  assertContains('src-tauri/vendor/pdfcraft/VENDOR.md', pc.upstreamCommit, 'pdfcraft VENDOR.md commit')
  assertContains('src-tauri/vendor/pdfcraft/crates/organize/Cargo.toml', `version = "${pc.version}"`, 'pdfcraft-organize Cargo.toml version')
}
if (manifest.vendored?.['docsy-anydoc']) {
  const ad = manifest.vendored['docsy-anydoc']
  assertContains('src-tauri/vendor/docsy-anydoc/Cargo.toml', `version = "${ad.version}"`, 'docsy-anydoc Cargo.toml version')
}

if (errors.length > 0) {
  console.error('External toolchain / vendor manifest drift detected:')
  for (const e of errors) console.error(' -', e)
  process.exit(1)
}
console.log('External toolchain & vendored crate manifest in sync.')

function compareSemverParts(a, b) {
  const pa = a.split(/[.-]/).map((x) => (/^\d+$/.test(x) ? Number(x) : x))
  const pb = b.split(/[.-]/).map((x) => (/^\d+$/.test(x) ? Number(x) : x))
  const len = Math.max(pa.length, pb.length)
  for (let i = 0; i < len; i++) {
    const va = pa[i] ?? 0
    const vb = pb[i] ?? 0
    if (va === vb) continue
    if (typeof va === 'number' && typeof vb === 'number') return va - vb
    return String(va).localeCompare(String(vb))
  }
  return 0
}

function latestStableGitTag(repo) {
  const out = execFileSync('git', ['ls-remote', '--tags', `https://github.com/${repo}.git`], {
    encoding: 'utf8',
    timeout: 15000,
    stdio: ['ignore', 'pipe', 'pipe'],
  })
  const tags = []
  for (const line of out.split(/\r?\n/)) {
    const m = line.match(/refs\/tags\/v?(\d+\.\d+\.\d+(?:-\d+)?)$/)
    if (m) tags.push(m[1])
  }
  if (tags.length === 0) return null
  tags.sort(compareSemverParts)
  return tags[tags.length - 1]
}

if (process.argv.includes('--online')) {
  const gitChecks = [
    { name: 'qpdf', current: manifest.tools.qpdf.version, repo: manifest.tools.qpdf.upstreamRepo, policy: 'track' },
    { name: 'poppler', current: manifest.tools.poppler.version, repo: manifest.tools.poppler.upstreamRepo, policy: 'track' },
    {
      name: 'pdfcraft (vendor)',
      current: manifest.vendored.pdfcraft.version,
      repo: manifest.vendored.pdfcraft.upstreamRepo,
      policy: manifest.vendored.pdfcraft.policy || 'track',
      backports: manifest.vendored.pdfcraft.backportedCommits || [],
    },
    {
      name: 'docsy-anydoc (vendor)',
      current: manifest.vendored['docsy-anydoc'].version,
      repo: manifest.vendored['docsy-anydoc'].upstreamRepo,
      policy: manifest.vendored['docsy-anydoc'].policy || 'track',
      backports: manifest.vendored['docsy-anydoc'].backportedCommits || [],
    },
  ]
  for (const c of gitChecks) {
    try {
      const latest = latestStableGitTag(c.repo)
      if (!latest) {
        console.log(`[online] ${c.name}: no stable tags found`)
        continue
      }
      let status
      if (latest === c.current) {
        status = 'UP-TO-DATE'
      } else if (c.policy === 'selective-backport') {
        const bp = c.backports?.length ? `, backports: ${c.backports.join(',')}` : ''
        status = `SELECTIVE-BACKPORT (pinned ${c.current}${bp}; upstream latest ${latest} — review only watched call surface)`
      } else {
        status = `UPDATE AVAILABLE (${c.current} -> ${latest})`
      }
      console.log(`[online] ${c.name}: ${status}`)
    } catch (err) {
      console.log(`[online] ${c.name}: check failed (${err?.message || err})`)
    }
  }
  try {
    const resp = await fetch('https://registry.npmjs.org/@jitword/doc2docx-darwin-arm64/latest', {
      headers: { 'User-Agent': 'Docsy-DepCheck' },
    })
    if (resp.ok) {
      const data = await resp.json()
      const latest = String(data.version || '')
      const cur = manifest.tools.doc2x.version
      console.log(`[online] doc2x: ${latest === cur ? 'UP-TO-DATE' : `UPDATE AVAILABLE (${cur} -> ${latest})`}`)
    } else {
      console.log(`[online] doc2x: HTTP ${resp.status}`)
    }
  } catch (err) {
    console.log(`[online] doc2x: check failed (${err?.message || err})`)
  }
}
