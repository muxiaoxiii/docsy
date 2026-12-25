import { execFileSync, spawnSync } from 'node:child_process'
import crypto from 'node:crypto'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { pathToFileURL } from 'node:url'

const ROOT = path.resolve(import.meta.dirname, '..')

export function loadDotEnvFile(filePath) {
  const map = {}
  if (!fs.existsSync(filePath)) return map
  const raw = fs.readFileSync(filePath, 'utf8')
  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim()
    if (!trimmed || trimmed.startsWith('#')) continue
    const eq = trimmed.indexOf('=')
    if (eq <= 0) continue
    const key = trimmed.slice(0, eq).trim()
    let val = trimmed.slice(eq + 1).trim()
    if ((val.startsWith('"') && val.endsWith('"')) || (val.startsWith("'") && val.endsWith("'"))) {
      val = val.slice(1, -1)
    }
    map[key] = val
  }
  return map
}

export function parseArgs(argv) {
  const flags = {
    skipBuild: false,
    noUpload: false,
    withDmg: true,
    mergeManifest: true,
    supports: false,
    withExtensions: false,
    files: [],
    channel: '',
    arch: '',
    installer: '',
    uploadUrl: '',
    adminKey: '',
    notes: '',
    publicBase: '',
  }
  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i]
    if (a === '--skip-build') flags.skipBuild = true
    else if (a === '--no-upload') flags.noUpload = true
    else if (a === '--no-dmg') flags.withDmg = false
    else if (a === '--with-dmg') flags.withDmg = true
    else if (a === '--merge-manifest') flags.mergeManifest = true
    else if (a === '--no-merge-manifest') flags.mergeManifest = false
    else if (a === '--supports') flags.supports = true
    else if (a === '--extensions') flags.withExtensions = true
    else if (a === '--files' && argv[i + 1]) {
      flags.files.push(...argv[++i].split(',').map((s) => s.trim()).filter(Boolean))
    } else if ((a === '--channel' || a === '--subdir') && argv[i + 1]) flags.channel = argv[++i]
    else if (a === '--arch' && argv[i + 1]) flags.arch = argv[++i]
    else if (a === '--installer' && argv[i + 1]) flags.installer = argv[++i]
    else if (a === '--upload-url' && argv[i + 1]) flags.uploadUrl = argv[++i]
    else if (a === '--admin-key' && argv[i + 1]) flags.adminKey = argv[++i]
    else if (a === '--notes' && argv[i + 1]) flags.notes = argv[++i]
    else if (a === '--public-base' && argv[i + 1]) flags.publicBase = argv[++i]
  }
  return flags
}

export function isValidChannelPath(channel) {
  if (!channel || channel.split('/').some((seg) => !seg || seg === '.' || seg === '..')) return false
  return /^[A-Za-z0-9._-]+(?:\/[A-Za-z0-9._-]+)*$/.test(channel)
}

export function resolveTargetSpec(platform = process.platform, rawArch = process.arch) {
  const normArch = String(rawArch || '').trim().toLowerCase()
  if (platform === 'darwin') {
    const isArm = normArch === 'arm64' || normArch === 'aarch64'
    return {
      osName: 'macos',
      platformKey: isArm ? 'darwin-aarch64' : 'darwin-x86_64',
      archToken: isArm ? 'aarch64' : 'x64',
      archStd: isArm ? 'aarch64' : 'x86_64',
      extPlatform: isArm ? 'macos-aarch64' : 'macos-x64',
      rustTarget: isArm ? 'aarch64-apple-darwin' : 'x86_64-apple-darwin',
      cliBinName: 'docsy-cli',
    }
  }
  if (platform === 'win32') {
    const isX86 = normArch === 'ia32' || normArch === 'x86' || normArch === 'i686'
    return {
      osName: 'windows',
      platformKey: isX86 ? 'windows-x86' : 'windows-x86_64',
      archToken: isX86 ? 'x86' : 'x64',
      archStd: isX86 ? 'x86' : 'x86_64',
      extPlatform: isX86 ? 'windows-x86' : 'windows-x64',
      rustTarget: isX86 ? 'i686-pc-windows-msvc' : 'x86_64-pc-windows-msvc',
      npmBuildScript: isX86 ? 'tauri:build:windows:x86' : 'tauri:build:windows',
      cliBinName: 'docsy-cli.exe',
    }
  }
  throw new Error(`publish-local-release.mjs 目前仅支持 macOS 与 Windows，当前平台: ${platform}`)
}

export function sha256File(filePath) {
  const hash = crypto.createHash('sha256')
  const fd = fs.openSync(filePath, 'r')
  const buf = Buffer.allocUnsafe(1024 * 1024)
  try {
    let bytesRead = 0
    while ((bytesRead = fs.readSync(fd, buf, 0, buf.length, null)) > 0) {
      hash.update(buf.subarray(0, bytesRead))
    }
  } finally {
    fs.closeSync(fd)
  }
  return hash.digest('hex')
}

export function formatBuildStamp(now = new Date()) {
  const pad = (n) => String(n).padStart(2, '0')
  return (
    `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}` +
    `-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`
  )
}

function getLatestCommitSummary() {
  try {
    return execFileSync('git', ['log', '-1', '--pretty=%h %s'], {
      cwd: ROOT,
      encoding: 'utf8',
    }).trim()
  } catch {
    return ''
  }
}

function runInherited(bin, args, { cwd = ROOT, env = process.env, useShellOnWin = false } = {}) {
  const res = spawnSync(bin, args, {
    cwd,
    env,
    stdio: 'inherit',
    shell: useShellOnWin && process.platform === 'win32',
  })
  if (res.error) throw res.error
  if (res.status !== 0) {
    throw new Error(`命令执行失败 (${bin} ${args.join(' ')}): exit=${res.status}`)
  }
}

export function buildUploadCurlArgs({ uploadUrl, channel, filePath, mergeManifest = false }) {
  if (/[\r\n]/.test(String(filePath || ''))) {
    throw new Error(`上传文件路径包含非法换行符: ${filePath}`)
  }
  const quotedPath = String(filePath).replace(/\\/g, '\\\\').replace(/"/g, '\\"')
  const args = [
    '-sS',
    '--connect-timeout',
    '15',
    '--max-time',
    '600',
    '--config',
    '-',
    '-w',
    '\n__HTTP_CODE__:%{http_code}',
    '-F',
    `channel=${channel}`,
  ]
  if (mergeManifest) {
    args.push('-F', 'merge_manifest=1')
  }
  args.push('-F', `file=@"${quotedPath}"`, uploadUrl)
  return args
}

function curlUploadFile({ uploadUrl, adminKey, channel, filePath, mergeManifest = false }) {
  if (/[\r\n]/.test(String(adminKey || ''))) {
    throw new Error('DOCSY_RELEASE_ADMIN_KEY 包含非法换行符')
  }
  const curlBin = process.platform === 'win32' ? 'curl.exe' : 'curl'
  const escapedHeader = `header = "X-Admin-Key: ${adminKey.replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"\n`
  const res = spawnSync(
    curlBin,
    buildUploadCurlArgs({ uploadUrl, channel, filePath, mergeManifest }),
    {
      input: escapedHeader,
      encoding: 'utf8',
    },
  )
  if (res.error) {
    throw new Error(`调用 ${curlBin} 失败: ${res.error.message}`)
  }
  const rawOut = res.stdout || ''
  const codeMatch = rawOut.match(/\n__HTTP_CODE__:(\d{3})\s*$/)
  const httpCode = codeMatch ? Number(codeMatch[1]) : 0
  const body = rawOut.replace(/\n__HTTP_CODE__:\d{3}\s*$/, '').trim()
  if (res.status !== 0 || httpCode < 200 || httpCode >= 300) {
    throw new Error(
      `上传 ${path.basename(filePath)} 失败 (exit=${res.status}, HTTP ${httpCode}): ${body || (res.stderr || '').trim()}`,
    )
  }
  return body
}

export function findWindowsNsisInstaller({ rootDir = ROOT, version, target, explicitInstaller = '' }) {
  if (explicitInstaller) {
    const resolved = path.resolve(rootDir, explicitInstaller)
    if (!fs.existsSync(resolved)) {
      throw new Error(`指定的 Windows 安装包不存在: ${resolved}`)
    }
    return resolved
  }

  const candidateDirs = [
    path.join(rootDir, 'src-tauri', 'target', target.rustTarget, 'release', 'bundle', 'nsis'),
    path.join(rootDir, 'src-tauri', 'target', 'release', 'bundle', 'nsis'),
  ]
  const matches = []
  for (const dir of candidateDirs) {
    if (!fs.existsSync(dir)) continue
    for (const name of fs.readdirSync(dir)) {
      if (!name.toLowerCase().endsWith('.exe')) continue
      const full = path.join(dir, name)
      const stat = fs.statSync(full)
      if (!stat.isFile()) continue
      const low = name.toLowerCase()
      const archMatch =
        target.archToken === 'x86'
          ? (low.includes('x86') && !low.includes('x86_64')) || low.includes('i686')
          : low.includes('x64') || low.includes('x86_64')
      const verMatch = version ? low.includes(version.toLowerCase()) : false
      const score = (archMatch ? 4 : 0) + (verMatch ? 2 : 0) + (low.includes('setup') ? 1 : 0)
      matches.push({ full, score, mtimeMs: stat.mtimeMs })
    }
  }
  if (!matches.length) {
    throw new Error(
      `未找到已编译的 Windows NSIS 安装包（已检查 ${candidateDirs.join(' 与 ')}），请去掉 --skip-build 或使用 --installer 指定路径`,
    )
  }
  matches.sort((a, b) => b.score - a.score || b.mtimeMs - a.mtimeMs)
  return matches[0].full
}

export function buildPlatformManifest({
  channel,
  version,
  buildId,
  notes,
  publishedAt,
  publicBase,
  primaryAsset,
  assets,
  platformKey,
}) {
  const displayVersion = `${version}-test.${buildId}`
  return {
    channel,
    version,
    buildId,
    displayVersion,
    releaseName: `Docsy v${displayVersion}`,
    releaseNotes: notes,
    publishedAt,
    releaseUrl: publicBase
      ? `${publicBase}/${channel}/${primaryAsset.name}`
      : 'https://docsy.muxiaoxi.top',
    assets,
    platforms: {
      [platformKey]: {
        name: primaryAsset.name,
        url: primaryAsset.url,
        size: primaryAsset.size,
        sha256: primaryAsset.sha256,
      },
    },
  }
}

function buildMacArtifacts({ flags, version, target, outDir }) {
  const hostTarget = resolveTargetSpec(process.platform, process.arch)
  const crossTarget = Boolean(flags.arch && target.rustTarget !== hostTarget.rustTarget)
  if (!flags.skipBuild) {
    runInherited(process.execPath, ['scripts/prepare-doc2x.mjs', '--target', target.rustTarget])
    console.log(`[release:local] 开始编译 macOS (${target.archToken}) Release 包 (--bundles app)...`)
    const buildArgs = ['run', 'tauri', 'build', '--', '--bundles', 'app']
    if (crossTarget) buildArgs.push('--target', target.rustTarget)
    runInherited('npm', buildArgs, { useShellOnWin: true })
  }

  const targetSpecificApp = path.join(ROOT, 'src-tauri/target', target.rustTarget, 'release/bundle/macos/Docsy.app')
  const defaultApp = path.join(ROOT, 'src-tauri/target/release/bundle/macos/Docsy.app')
  const builtAppPath = flags.installer
    ? path.resolve(ROOT, flags.installer)
    : crossTarget || fs.existsSync(targetSpecificApp)
      ? targetSpecificApp
      : defaultApp
  const hasInfo = fs.existsSync(path.join(builtAppPath, 'Contents/Info.plist'))
  const hasBin =
    fs.existsSync(path.join(builtAppPath, 'Contents/MacOS/docsy')) ||
    fs.existsSync(path.join(builtAppPath, 'Contents/MacOS/Docsy'))
  if (!hasInfo || !hasBin) {
    throw new Error(`未找到已编译的 Docsy.app (${builtAppPath})，请去掉 --skip-build 后重试`)
  }

  const tarName = `Docsy_${target.archToken}.app.tar.gz`
  const dmgName = `Docsy_${version}_${target.archToken}.dmg`
  const stageDir = fs.mkdtempSync(path.join(os.tmpdir(), 'docsy-local-stage-'))
  const stagedApp = path.join(stageDir, 'Docsy.app')

  try {
    execFileSync('/usr/bin/ditto', [builtAppPath, stagedApp], { stdio: 'inherit' })
    execFileSync('/usr/bin/xattr', ['-cr', stagedApp], { stdio: 'inherit' })
    execFileSync('/usr/bin/codesign', ['--force', '--deep', '--sign', '-', stagedApp], {
      stdio: 'inherit',
    })
    execFileSync('/usr/bin/codesign', ['--verify', '--deep', '--strict', stagedApp], {
      stdio: 'inherit',
    })

    const tarOutPath = path.join(outDir, tarName)
    execFileSync('/usr/bin/tar', ['-czf', tarOutPath, '-C', stageDir, 'Docsy.app'], {
      env: { ...process.env, COPYFILE_DISABLE: '1' },
      stdio: 'inherit',
    })
    fs.chmodSync(tarOutPath, 0o644)

    const tarStat = fs.statSync(tarOutPath)
    const tarSha = sha256File(tarOutPath)
    const uploadFiles = [tarOutPath]
    const primaryAsset = {
      name: tarName,
      url: tarName,
      os: target.osName,
      arch: target.archStd,
      size: tarStat.size,
      sha256: tarSha,
    }
    const assets = [primaryAsset]

    let dmgOutPath = ''
    let dmgStat = null
    let dmgSha = ''
    if (flags.withDmg) {
      dmgOutPath = path.join(outDir, dmgName)
      const dmgStage = fs.mkdtempSync(path.join(os.tmpdir(), 'docsy-dmg-stage-'))
      try {
        execFileSync('/usr/bin/ditto', [stagedApp, path.join(dmgStage, 'Docsy.app')], {
          stdio: 'inherit',
        })
        fs.symlinkSync('/Applications', path.join(dmgStage, 'Applications'))
        if (fs.existsSync(dmgOutPath)) fs.unlinkSync(dmgOutPath)
        execFileSync(
          '/usr/bin/hdiutil',
          ['create', '-volname', 'Docsy', '-srcfolder', dmgStage, '-ov', '-format', 'UDZO', dmgOutPath],
          { stdio: 'inherit' },
        )
        fs.chmodSync(dmgOutPath, 0o644)
        dmgStat = fs.statSync(dmgOutPath)
        dmgSha = sha256File(dmgOutPath)
        uploadFiles.push(dmgOutPath)
        assets.push({
          name: dmgName,
          url: dmgName,
          os: target.osName,
          arch: target.archStd,
          size: dmgStat.size,
          sha256: dmgSha,
        })
      } finally {
        fs.rmSync(dmgStage, { recursive: true, force: true })
      }
    }

    return {
      primaryAsset,
      releaseLinkAsset: dmgOutPath ? assets[1] : primaryAsset,
      assets,
      uploadFiles,
      summaryLines: [
        `热更新包 (tar.gz) : ${tarName} (${(tarStat.size / 1_048_576).toFixed(2)} MB)`,
        `SHA-256           : ${tarSha}`,
        ...(dmgOutPath && dmgStat
          ? [`首次安装包 (.dmg) : ${dmgName} (${(dmgStat.size / 1_048_576).toFixed(2)} MB)`]
          : []),
      ],
    }
  } finally {
    fs.rmSync(stageDir, { recursive: true, force: true })
  }
}

function buildWindowsArtifacts({ flags, version, target, outDir }) {
  if (!flags.skipBuild) {
    runInherited(process.execPath, ['scripts/prepare-doc2x.mjs', '--target', target.rustTarget])
    console.log(`[release:local] 开始编译 Windows (${target.archToken}) NSIS 安装包 (${target.npmBuildScript})...`)
    runInherited('npm', ['run', target.npmBuildScript], { useShellOnWin: true })
  }

  const builtExePath = findWindowsNsisInstaller({
    rootDir: ROOT,
    version,
    target,
    explicitInstaller: flags.installer,
  })
  const exeName = `Docsy_${version}_${target.archToken}-setup.exe`
  const exeOutPath = path.join(outDir, exeName)
  fs.copyFileSync(builtExePath, exeOutPath)

  const exeStat = fs.statSync(exeOutPath)
  const exeSha = sha256File(exeOutPath)
  const primaryAsset = {
    name: exeName,
    url: exeName,
    os: target.osName,
    arch: target.archStd,
    size: exeStat.size,
    sha256: exeSha,
  }

  return {
    primaryAsset,
    releaseLinkAsset: primaryAsset,
    assets: [primaryAsset],
    uploadFiles: [exeOutPath],
    summaryLines: [
      `Windows 安装包    : ${exeName} (${(exeStat.size / 1_048_576).toFixed(2)} MB)`,
      `SHA-256           : ${exeSha}`,
    ],
  }
}

export function main() {
  const localEnv = loadDotEnvFile(path.join(ROOT, '.env.local'))
  const getCfg = (flagVal, envName, fallback = '') =>
    (flagVal || process.env[envName] || localEnv[envName] || fallback).trim()

  const flags = parseArgs(process.argv.slice(2))
  const target = resolveTargetSpec(process.platform, flags.arch || process.arch)

  const defaultChannel = flags.supports ? 'docsy/supports' : 'docsy-test'
  const channel = (getCfg(flags.channel, 'DOCSY_TEST_CHANNEL', defaultChannel) || defaultChannel).replace(
    /^\/+|\/+$/g,
    '',
  )
  if (!isValidChannelPath(channel)) {
    throw new Error(`非法发布通道目录名: ${channel}`)
  }

  const uploadUrl = getCfg(flags.uploadUrl, 'DOCSY_RELEASE_UPLOAD_URL', '')
  const adminKey = getCfg(flags.adminKey, 'DOCSY_RELEASE_ADMIN_KEY', '')
  const publicBase = getCfg(flags.publicBase, 'DOCSY_TEST_PUBLIC_BASE', '').replace(/\/+$/, '')

  const pkg = JSON.parse(fs.readFileSync(path.join(ROOT, 'package.json'), 'utf8'))
  const version = pkg.version

  if (flags.supports) {
    const outDir = path.join(ROOT, 'dist-release', channel.replace(/\//g, '-'))
    fs.mkdirSync(outDir, { recursive: true })
    const supportFiles = [...flags.files.map((p) => path.resolve(ROOT, p))]

    if (flags.withExtensions) {
      if (!flags.skipBuild) {
        runInherited('cargo', [
          'build',
          '--release',
          '--locked',
          '--manifest-path',
          'src-tauri/Cargo.toml',
          '--target',
          target.rustTarget,
          '--features',
          'cli-bin',
          '--bin',
          'docsy-cli',
        ])
      }
      const targetCliBin = path.join(ROOT, 'src-tauri/target', target.rustTarget, 'release', target.cliBinName)
      const defaultCliBin = path.join(ROOT, 'src-tauri/target/release', target.cliBinName)
      const cliBin = fs.existsSync(targetCliBin) ? targetCliBin : defaultCliBin
      const packArgs = ['scripts/package-extensions.mjs', '--platform', target.extPlatform, '--out-dir', outDir]
      const expectedExtFiles = [`docsy-web-capture_${version}.zip`]
      if (fs.existsSync(cliBin)) {
        packArgs.push('--cli-bin', cliBin)
        const cliExt = target.extPlatform.startsWith('windows') ? 'zip' : 'tar.gz'
        expectedExtFiles.unshift(`docsy-cli_${version}_${target.extPlatform}.${cliExt}`)
      } else {
        packArgs.push('--skip-cli')
      }
      runInherited(process.execPath, packArgs)
      for (const name of expectedExtFiles) {
        const full = path.join(outDir, name)
        if (fs.existsSync(full)) supportFiles.push(full)
      }
    }

    if (!supportFiles.length) {
      throw new Error('supports 模式需要传入 --files <path1,path2> 或 --extensions')
    }

    const lines = supportFiles.map((filePath) => `${sha256File(filePath)}  ${path.basename(filePath)}`)
    const sumsPath = path.join(outDir, 'SHA256SUMS.txt')
    fs.writeFileSync(sumsPath, `${lines.join('\n')}\n`, 'utf8')
    supportFiles.push(sumsPath)

    if (!flags.noUpload && uploadUrl && adminKey) {
      for (const filePath of supportFiles) {
        curlUploadFile({ uploadUrl, adminKey, channel, filePath })
        console.log(`[release:supports] 已上传: ${path.basename(filePath)} -> ${publicBase}/${channel}/${path.basename(filePath)}`)
      }
    } else {
      console.log(`[release:supports] 本地支持包已输出到: ${outDir}`)
    }
    return
  }

  const outDir = path.join(ROOT, 'dist-release', channel.replace(/\//g, '-'))
  fs.mkdirSync(outDir, { recursive: true })

  const built =
    process.platform === 'darwin'
      ? buildMacArtifacts({ flags, version, target, outDir })
      : buildWindowsArtifacts({ flags, version, target, outDir })

  const now = new Date()
  const buildId = formatBuildStamp(now)
  const commitSummary = getLatestCommitSummary()
  const notes =
    flags.notes ||
    [
      `Docsy 本地通道构建 ${buildId}（基准版本 v${version}）`,
      commitSummary ? `最新提交：${commitSummary}` : '',
      `架构：${target.platformKey} · SHA-256：${built.primaryAsset.sha256.slice(0, 12)}…`,
    ]
      .filter(Boolean)
      .join('\n')

  const manifest = buildPlatformManifest({
    channel,
    version,
    buildId,
    notes,
    publishedAt: now.toISOString(),
    publicBase,
    primaryAsset: built.primaryAsset,
    assets: built.assets,
    platformKey: target.platformKey,
  })
  if (publicBase && built.releaseLinkAsset) {
    manifest.releaseUrl = `${publicBase}/${channel}/${built.releaseLinkAsset.name}`
  }

  const manifestPath = path.join(outDir, 'latest.json')
  fs.writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`, 'utf8')
  if (process.platform !== 'win32') {
    fs.chmodSync(manifestPath, 0o644)
  }

  let uploadedRemote = false
  if (!flags.noUpload && uploadUrl && adminKey) {
    console.log(
      `[release:local] 上传 ${target.platformKey} 更新包至 ${uploadUrl} (channel=${channel}, merge_manifest=${flags.mergeManifest ? '1' : '0'})...`,
    )
    for (const filePath of built.uploadFiles) {
      curlUploadFile({ uploadUrl, adminKey, channel, filePath })
    }
    curlUploadFile({
      uploadUrl,
      adminKey,
      channel,
      filePath: manifestPath,
      mergeManifest: flags.mergeManifest,
    })
    uploadedRemote = true
  } else if (!flags.noUpload) {
    const missing = []
    if (!uploadUrl) missing.push('DOCSY_RELEASE_UPLOAD_URL')
    if (!adminKey) missing.push('DOCSY_RELEASE_ADMIN_KEY')
    console.log(`[release:local] 未配置 ${missing.join(' / ')}，仅生成本地 dist-release 产物（跳过远端上传）。`)
  }

  console.log('')
  console.log('=== Docsy 本地通道打包完成 ===')
  console.log(`目标平台          : ${target.platformKey}`)
  console.log(`通道目录 (channel): ${channel}`)
  console.log(`构建标识 (buildId): ${buildId}`)
  for (const line of built.summaryLines) {
    console.log(line)
  }
  console.log(`本地产出目录      : ${outDir}`)
  if (publicBase) {
    console.log(`更新源目录        : ${publicBase}/${channel}`)
    console.log(`清单直链          : ${publicBase}/${channel}/latest.json`)
  }
  console.log(
    `远端推送状态      : ${
      uploadedRemote
        ? `已推送至远端存储（${flags.mergeManifest ? '按平台合并 latest.json' : '覆盖 latest.json'}）`
        : '仅本地产出'
    }`,
  )
}

const isEntrypoint =
  process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href
if (isEntrypoint) {
  main()
}
