import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import test from 'node:test'
import {
  buildPlatformManifest,
  buildUploadCurlArgs,
  findWindowsNsisInstaller,
  isValidChannelPath,
  parseArgs,
  resolveTargetSpec,
} from './publish-local-release.mjs'

test('parseArgs enables mergeManifest by default and supports override flags', () => {
  const defaults = parseArgs([])
  assert.equal(defaults.mergeManifest, true)
  assert.equal(defaults.arch, '')
  assert.equal(defaults.installer, '')

  const custom = parseArgs([
    '--no-merge-manifest',
    '--arch',
    'x86',
    '--installer',
    'dist/Docsy_1.5.0_x86-setup.exe',
    '--channel',
    'docsy-test',
  ])
  assert.equal(custom.mergeManifest, false)
  assert.equal(custom.arch, 'x86')
  assert.equal(custom.installer, 'dist/Docsy_1.5.0_x86-setup.exe')
  assert.equal(custom.channel, 'docsy-test')
})

test('resolveTargetSpec handles macOS and Windows architectures accurately', () => {
  const macArm = resolveTargetSpec('darwin', 'arm64')
  assert.equal(macArm.osName, 'macos')
  assert.equal(macArm.platformKey, 'darwin-aarch64')
  assert.equal(macArm.archToken, 'aarch64')
  assert.equal(macArm.archStd, 'aarch64')

  const macX64 = resolveTargetSpec('darwin', 'x64')
  assert.equal(macX64.platformKey, 'darwin-x86_64')
  assert.equal(macX64.archToken, 'x64')
  assert.equal(macX64.archStd, 'x86_64')

  const winX64 = resolveTargetSpec('win32', 'x64')
  assert.equal(winX64.osName, 'windows')
  assert.equal(winX64.platformKey, 'windows-x86_64')
  assert.equal(winX64.archToken, 'x64')
  assert.equal(winX64.archStd, 'x86_64')
  assert.equal(winX64.rustTarget, 'x86_64-pc-windows-msvc')
  assert.equal(winX64.npmBuildScript, 'tauri:build:windows')
  assert.equal(winX64.cliBinName, 'docsy-cli.exe')

  const winX86 = resolveTargetSpec('win32', 'x86')
  assert.equal(winX86.platformKey, 'windows-x86')
  assert.equal(winX86.archToken, 'x86')
  assert.equal(winX86.archStd, 'x86')
  assert.equal(winX86.rustTarget, 'i686-pc-windows-msvc')
  assert.equal(winX86.npmBuildScript, 'tauri:build:windows:x86')

  assert.throws(() => resolveTargetSpec('linux', 'x64'), /仅支持 macOS 与 Windows/)
})

test('buildUploadCurlArgs passes merge_manifest=1 only when requested', () => {
  const plain = buildUploadCurlArgs({
    uploadUrl: 'https://upload.example.test/api/upload',
    channel: 'docsy-test',
    filePath: '/tmp/Docsy_1.5.0_x64-setup.exe',
    mergeManifest: false,
  })
  assert.ok(!plain.includes('merge_manifest=1'))
  assert.ok(plain.includes('channel=docsy-test'))
  assert.ok(plain.includes('--max-time'))

  const merged = buildUploadCurlArgs({
    uploadUrl: 'https://upload.example.test/api/upload',
    channel: 'docsy-test',
    filePath: '/tmp/latest.json',
    mergeManifest: true,
  })
  assert.ok(merged.includes('merge_manifest=1'))
  assert.ok(merged.includes('file=@"/tmp/latest.json"'))
})

test('findWindowsNsisInstaller locates target-specific NSIS setup exe', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'docsy-win-test-'))
  try {
    const x64Dir = path.join(tmp, 'src-tauri', 'target', 'x86_64-pc-windows-msvc', 'release', 'bundle', 'nsis')
    const x86Dir = path.join(tmp, 'src-tauri', 'target', 'i686-pc-windows-msvc', 'release', 'bundle', 'nsis')
    fs.mkdirSync(x64Dir, { recursive: true })
    fs.mkdirSync(x86Dir, { recursive: true })
    const x64Exe = path.join(x64Dir, 'Docsy_1.5.0_x64-setup.exe')
    const x86Exe = path.join(x86Dir, 'Docsy_1.5.0_x86-setup.exe')
    fs.writeFileSync(x64Exe, 'x64-binary')
    fs.writeFileSync(x86Exe, 'x86-binary')

    assert.equal(
      findWindowsNsisInstaller({ rootDir: tmp, version: '1.5.0', target: resolveTargetSpec('win32', 'x64') }),
      x64Exe,
    )
    assert.equal(
      findWindowsNsisInstaller({ rootDir: tmp, version: '1.5.0', target: resolveTargetSpec('win32', 'x86') }),
      x86Exe,
    )
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true })
  }
})

test('buildPlatformManifest produces assets + platforms compatible with updater and NAS merge', () => {
  const asset = {
    name: 'Docsy_1.5.0_x64-setup.exe',
    url: 'Docsy_1.5.0_x64-setup.exe',
    os: 'windows',
    arch: 'x86_64',
    size: 64284568,
    sha256: 'abc123',
  }
  const manifest = buildPlatformManifest({
    channel: 'docsy-test',
    version: '1.5.0',
    buildId: '20261221-133500',
    notes: 'Windows test build',
    publishedAt: '2026-12-21T05:35:00.000Z',
    publicBase: 'https://dl.example.test',
    primaryAsset: asset,
    assets: [asset],
    platformKey: 'windows-x86_64',
  })
  assert.equal(manifest.version, '1.5.0')
  assert.equal(manifest.releaseUrl, 'https://dl.example.test/docsy-test/Docsy_1.5.0_x64-setup.exe')
  assert.equal(manifest.assets.length, 1)
  assert.equal(manifest.platforms['windows-x86_64'].sha256, 'abc123')
})

test('isValidChannelPath accepts flat & two-level channels and rejects traversal', () => {
  assert.equal(isValidChannelPath('docsy-test'), true)
  assert.equal(isValidChannelPath('docsy/supports'), true)
  assert.equal(isValidChannelPath('../evil'), false)
  assert.equal(isValidChannelPath(''), false)
})
