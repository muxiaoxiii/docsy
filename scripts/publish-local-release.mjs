import { execFileSync, spawnSync } from 'node:child_process'
import crypto from 'node:crypto'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

const ROOT = path.resolve(import.meta.dirname, '..')

function loadDotEnvFile(filePath) {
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

function parseArgs(argv) {
  const flags = {
    skipBuild: false,
    noUpload: false,
    withDmg: true,
    supports: false,
    withExtensions: false,
    files: [],
    channel: '',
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
    else if (a === '--supports') flags.supports = true
    else if (a === '--extensions') flags.withExtensions = true
    else if (a === '--files' && argv[i + 1]) {
      flags.files.push(...argv[++i].split(',').map((s) => s.trim()).filter(Boolean))
    } else if ((a === '--channel' || a === '--subdir') && argv[i + 1]) flags.channel = argv[++i]
    else if (a === '--upload-url' && argv[i + 1]) flags.uploadUrl = argv[++i]
    else if (a === '--admin-key' && argv[i + 1]) flags.adminKey = argv[++i]
    else if (a === '--notes' && argv[i + 1]) flags.notes = argv[++i]
    else if (a === '--public-base' && argv[i + 1]) flags.publicBase = argv[++i]
  }
  return flags
}

function isValidChannelPath(channel) {
  if (!channel || channel.split('/').some((seg) => !seg || seg === '.' || seg === '..')) return false
  return /^[A-Za-z0-9._-]+(?:\/[A-Za-z0-9._-]+)*$/.test(channel)
}

function sha256File(filePath) {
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

function formatBuildStamp(now = new Date()) {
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

function curlUploadFile({ uploadUrl, adminKey, channel, filePath }) {
  const escapedHeader = `header = "X-Admin-Key: ${adminKey.replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"\n`
  const res = spawnSync(
    'curl',
    [
      '-sS',
      '--config',
      '-',
      '-w',
      '\n__HTTP_CODE__:%{http_code}',
      '-F',
      `channel=${channel}`,
      '-F',
      `file=@${filePath}`,
      uploadUrl,
    ],
    {
      input: escapedHeader,
      encoding: 'utf8',
    },
  )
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

function main() {
  if (process.platform !== 'darwin') {
    throw new Error('publish-local-release.mjs 目前仅支持在 macOS 上打包 .app/.dmg')
  }

  const localEnv = loadDotEnvFile(path.join(ROOT, '.env.local'))
  const getCfg = (flagVal, envName, fallback = '') =>
    (flagVal || process.env[envName] || localEnv[envName] || fallback).trim()

  const flags = parseArgs(process.argv.slice(2))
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
  const publicBase = getCfg(flags.publicBase, 'DOCSY_TEST_PUBLIC_BASE', '').replace(
    /\/+$/,
    '',
  )

  const pkg = JSON.parse(fs.readFileSync(path.join(ROOT, 'package.json'), 'utf8'))
  const version = pkg.version

  if (flags.supports) {
    const outDir = path.join(ROOT, 'dist-release', channel.replace(/\//g, '-'))
    fs.mkdirSync(outDir, { recursive: true })
    const supportFiles = [...flags.files.map((p) => path.resolve(ROOT, p))]

    if (flags.withExtensions) {
      if (!flags.skipBuild) {
        execFileSync(
          'cargo',
          ['build', '--release', '--locked', '--manifest-path', 'src-tauri/Cargo.toml', '--bin', 'docsy-cli'],
          { cwd: ROOT, stdio: 'inherit' },
        )
      }
      const cliBin = path.join(ROOT, 'src-tauri/target/release/docsy-cli')
      const archLabel = process.arch === 'arm64' ? 'macos-aarch64' : 'macos-x64'
      const packArgs = ['scripts/package-extensions.mjs', '--platform', archLabel, '--out-dir', outDir]
      if (fs.existsSync(cliBin)) {
        packArgs.push('--cli-bin', cliBin)
      } else {
        packArgs.push('--skip-cli')
      }
      execFileSync('node', packArgs, { cwd: ROOT, stdio: 'inherit' })
      for (const name of fs.readdirSync(outDir)) {
        if (name.startsWith('docsy-cli_') || name.startsWith('docsy-web-capture_')) {
          supportFiles.push(path.join(outDir, name))
        }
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

  if (!flags.skipBuild) {
    console.log('[release:local] 开始编译 Release 包 (--bundles app)...')
    execFileSync('npm', ['run', 'tauri', 'build', '--', '--bundles', 'app'], {
      cwd: ROOT,
      stdio: 'inherit',
    })
  }

  const builtAppPath = path.join(ROOT, 'src-tauri/target/release/bundle/macos/Docsy.app')
  const hasInfo = fs.existsSync(path.join(builtAppPath, 'Contents/Info.plist'))
  const hasBin =
    fs.existsSync(path.join(builtAppPath, 'Contents/MacOS/docsy')) ||
    fs.existsSync(path.join(builtAppPath, 'Contents/MacOS/Docsy'))
  if (!hasInfo || !hasBin) {
    throw new Error(`未找到已编译的 Docsy.app (${builtAppPath})，请去掉 --skip-build 后重试`)
  }

  const archToken = process.arch === 'arm64' ? 'aarch64' : 'x64'
  const archStd = process.arch === 'arm64' ? 'aarch64' : 'x86_64'
  const tarName = `Docsy_${archToken}.app.tar.gz`
  const dmgName = `Docsy_${version}_${archToken}.dmg`

  const outDir = path.join(ROOT, 'dist-release', channel)
  fs.mkdirSync(outDir, { recursive: true })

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
      } finally {
        fs.rmSync(dmgStage, { recursive: true, force: true })
      }
    }

    const now = new Date()
    const buildId = formatBuildStamp(now)
    const displayVersion = `${version}-test.${buildId}`
    const commitSummary = getLatestCommitSummary()
    const notes =
      flags.notes ||
      [
        `Docsy 本地通道构建 ${buildId}（基准版本 v${version}）`,
        commitSummary ? `最新提交：${commitSummary}` : '',
        `架构：darwin-${archStd} · SHA-256：${tarSha.slice(0, 12)}…`,
      ]
        .filter(Boolean)
        .join('\n')

    const assets = [
      {
        name: tarName,
        url: tarName,
        os: 'macos',
        arch: archStd,
        size: tarStat.size,
        sha256: tarSha,
      },
    ]
    if (dmgOutPath && dmgStat) {
      assets.push({
        name: dmgName,
        url: dmgName,
        os: 'macos',
        arch: archStd,
        size: dmgStat.size,
        sha256: dmgSha,
      })
    }

    const manifest = {
      channel,
      version,
      buildId,
      displayVersion,
      releaseName: `Docsy v${displayVersion}`,
      releaseNotes: notes,
      publishedAt: now.toISOString(),
      releaseUrl: publicBase
        ? dmgOutPath
          ? `${publicBase}/${channel}/${dmgName}`
          : `${publicBase}/${channel}/latest.json`
        : 'https://docsy.muxiaoxi.top',
      assets,
    }

    const manifestPath = path.join(outDir, 'latest.json')
    fs.writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`, 'utf8')
    fs.chmodSync(manifestPath, 0o644)

    let uploadedRemote = false
    if (!flags.noUpload && uploadUrl && adminKey) {
      console.log(`[release:local] 上传更新包至 ${uploadUrl} (channel=${channel})...`)
      curlUploadFile({ uploadUrl, adminKey, channel, filePath: tarOutPath })
      if (dmgOutPath) {
        curlUploadFile({ uploadUrl, adminKey, channel, filePath: dmgOutPath })
      }
      curlUploadFile({ uploadUrl, adminKey, channel, filePath: manifestPath })
      uploadedRemote = true
    } else if (!flags.noUpload) {
      console.log('[release:local] 未配置 DOCSY_RELEASE_ADMIN_KEY，仅生成本地 dist-release 产物（跳过远端上传）。')
    }

    console.log('')
    console.log('=== Docsy 本地通道打包完成 ===')
    console.log(`通道目录 (channel): ${channel}`)
    console.log(`构建标识 (buildId): ${buildId}`)
    console.log(`热更新包 (tar.gz) : ${tarName} (${(tarStat.size / 1_048_576).toFixed(2)} MB)`)
    console.log(`SHA-256           : ${tarSha}`)
    if (dmgOutPath && dmgStat) {
      console.log(`首次安装包 (.dmg) : ${dmgName} (${(dmgStat.size / 1_048_576).toFixed(2)} MB)`)
    }
    console.log(`本地产出目录      : ${outDir}`)
    if (publicBase) {
      console.log(`更新源目录        : ${publicBase}/${channel}`)
      console.log(`清单直链          : ${publicBase}/${channel}/latest.json`)
    }
    console.log(`远端推送状态      : ${uploadedRemote ? '已推送至远端存储' : '仅本地产出'}`)
  } finally {
    fs.rmSync(stageDir, { recursive: true, force: true })
  }
}

main()
