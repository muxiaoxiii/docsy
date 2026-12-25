import { test } from 'node:test'
import assert from 'node:assert/strict'
import vm from 'node:vm'
import { readFileSync } from 'node:fs'

const source = readFileSync(new URL('../public/js/main.js', import.meta.url), 'utf8')
const toolsSource = readFileSync(new URL('../public/js/tools.js', import.meta.url), 'utf8')
async function loadPage(failedFeed, freshRelease) {
  const nodes = new Map()
  for (const id of [
    'cta-macos',
    'cta-windows',
    'dl-version-static',
    'dl-mac-name',
    'dl-win-name',
    'dl-mac-link',
    'dl-mac-intel',
    'dl-win-link',
    'dl-mac-mirror',
    'dl-mac-intel-mirror',
    'dl-win-mirror',
    'dl-win-x86-mirror',
    'dl-ext-cli-mirror',
    'dl-ext-web-mirror',
    'dl-ext-cli-link',
    'dl-ext-web-link',
    'changelog-list',
  ]) {
    nodes.set(id, { textContent: '', innerHTML: '', children: [], attrs: {}, setAttribute(key, value) { this.attrs[key] = value }, appendChild(child) { this.children.push(child) } })
  }
  const fresh = freshRelease || { version: '9.0.0', assets: [{ platform: 'windows', name: 'windows-only.exe', size: 100, github_url: 'https://example.com/windows-only.exe' }] }
  const feeds = {
    'data/releases.json': { releases: [fresh] },
    'data/changelog.json': [{ version: '9.0.0', date: '2026-10-23', sections: [{ title: '更新', items: ['独立加载测试'] }] }],
    'data/screenshots.json': { items: [] },
  }
  vm.runInNewContext(source, {
    document: {
      readyState: 'complete',
      querySelectorAll: () => [], querySelector: () => null,
      getElementById: (id) => nodes.get(id) || null,
      createElement: () => ({ innerHTML: '' }),
    },
    window: {}, navigator: { userAgent: 'test' },
    fetch: async (url) => { if (url === failedFeed) throw new Error('unavailable'); return { ok: true, json: async () => feeds[url] } },
  })
  await new Promise((resolve) => setImmediate(resolve))
  return nodes
}

test('a missing changelog does not block current download links or cross-wire platforms', async () => {
  const nodes = await loadPage('data/changelog.json')
  assert.equal(nodes.get('dl-version-static').textContent, 'v9.0.0')
  assert.equal(nodes.get('dl-win-link').attrs.href, 'https://example.com/windows-only.exe')
  assert.notEqual(nodes.get('dl-mac-link').attrs.href, 'https://example.com/windows-only.exe')
})
test('a missing release feed does not block the changelog', async () => {
  const nodes = await loadPage('data/releases.json')
  assert.match(nodes.get('changelog-list').children.at(-1).innerHTML, /独立加载测试/)
})
test('Apple Silicon and Intel Mac downloads remain separate', async () => {
  const nodes = await loadPage(null, { version: '9.0.0', assets: [
    { platform: 'macos-intel', name: 'intel.dmg', size: 100, github_url: 'https://example.com/intel.dmg' },
    { platform: 'macos', name: 'arm.dmg', size: 100, github_url: 'https://example.com/arm.dmg' },
  ] })
  assert.equal(nodes.get('dl-mac-name').textContent, 'arm.dmg')
  assert.equal(nodes.get('dl-mac-link').attrs.href, 'https://example.com/arm.dmg')
  assert.equal(nodes.get('dl-mac-intel').attrs.href, 'https://example.com/intel.dmg')
})
test('private download buttons display only name and version without exposing URLs', async () => {
  const nodes = await loadPage(null, { version: '1.3.0', tag: 'v1.3.0', assets: [
    { platform: 'macos', name: 'Docsy_1.3.0_aarch64.dmg', size: 100, github_url: 'https://github.com/muxiaoxiii/docsy/releases/download/v1.3.0/Docsy_1.3.0_aarch64.dmg' },
    { platform: 'windows', name: 'Docsy_1.3.0_x64-setup.exe', size: 100, github_url: 'https://github.com/muxiaoxiii/docsy/releases/download/v1.3.0/Docsy_1.3.0_x64-setup.exe' },
    { platform: 'cli-macos', name: 'docsy-cli_1.3.0_macos-aarch64.tar.gz', size: 100, github_url: 'https://github.com/muxiaoxiii/docsy/releases/download/v1.3.0/docsy-cli_1.3.0_macos-aarch64.tar.gz' },
    { platform: 'web-capture', name: 'docsy-web-capture_1.3.0.zip', size: 100, github_url: 'https://github.com/muxiaoxiii/docsy/releases/download/v1.3.0/docsy-web-capture_1.3.0.zip' },
  ] })
  for (const id of ['dl-mac-mirror', 'dl-mac-intel-mirror', 'dl-win-mirror', 'dl-win-x86-mirror', 'dl-ext-cli-mirror', 'dl-ext-web-mirror']) {
    const node = nodes.get(id)
    assert.ok(node.textContent.includes('1.3.0'), `${id} should display version`)
    assert.ok(!/https?:\/\//i.test(node.textContent), `${id} must not expose URL text`)
    assert.equal(node.attrs.href, undefined)
  }
  assert.ok(nodes.get('dl-ext-cli-link').attrs.href.includes('docsy-cli_1.3.0_macos-aarch64.tar.gz'))
  assert.ok(nodes.get('dl-ext-web-link').attrs.href.includes('docsy-web-capture_1.3.0.zip'))
  assert.equal(nodes.get('cta-macos').attrs.href, 'https://dl.muxiaoxi.top/docsy/Docsy_1.3.0_aarch64.dmg')
  assert.equal(nodes.get('cta-windows').attrs.href, 'https://dl.muxiaoxi.top/docsy/Docsy_1.3.0_x64-setup.exe')
})

test('external tools page defaults Windows downloads to private supports mirror with GitHub fallback', async () => {
  const listEl = { innerHTML: '', querySelectorAll: () => [] }
  vm.runInNewContext(toolsSource, {
    document: {
      getElementById: (id) => (id === 'tool-list' ? listEl : null),
      querySelectorAll: () => [],
    },
    window: { scrollY: 0, addEventListener: () => {} },
    navigator: {},
    fetch: async () => ({ ok: false, status: 500 }),
  })
  await new Promise((resolve) => setImmediate(resolve))
  assert.ok(listEl.innerHTML.includes('https://dl.muxiaoxi.top/docsy/supports/qpdf-12.4.2-msvc64.zip'))
  assert.ok(listEl.innerHTML.includes('https://dl.muxiaoxi.top/docsy/supports/Release-26.09.0-0.zip'))
  assert.ok(listEl.innerHTML.includes('https://dl.muxiaoxi.top/docsy/supports/ffmpeg-master-latest-win64-gpl.zip'))
  assert.ok(listEl.innerHTML.includes('GitHub 官方源'))
})

test('external tools copy button does not report success when clipboard fails', async () => {
  let clickHandler = null
  const btn = {
    innerHTML: 'copy-icon',
    classList: {
      classes: new Set(),
      add(c) { this.classes.add(c) },
      remove(c) { this.classes.delete(c) },
    },
    getAttribute(k) { return k === 'data-copy-text' ? 'brew install qpdf' : '' },
    addEventListener(ev, fn) { if (ev === 'click') clickHandler = fn },
  }
  const listEl = { innerHTML: '', querySelectorAll: () => [btn] }
  vm.runInNewContext(toolsSource, {
    document: {
      getElementById: (id) => (id === 'tool-list' ? listEl : null),
      querySelectorAll: () => [],
      body: null,
    },
    window: { scrollY: 0, addEventListener: () => {} },
    navigator: { clipboard: { writeText: async () => { throw new Error('denied') } } },
    fetch: async () => ({ ok: false, status: 500 }),
    setTimeout,
  })
  await new Promise((resolve) => setImmediate(resolve))
  assert.equal(typeof clickHandler, 'function')
  clickHandler()
  await new Promise((resolve) => setImmediate(resolve))
  assert.equal(btn.classList.classes.has('is-copied'), false)
  assert.equal(btn.innerHTML, 'copy-icon')
})
