#!/usr/bin/env node
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const __dirname = path.dirname(fileURLToPath(import.meta.url))
const ROOT = path.resolve(__dirname, '..')
const pkg = JSON.parse(fs.readFileSync(path.join(ROOT, 'package.json'), 'utf8'))
const version = pkg.version

function parseArgs(argv) {
  const opts = {
    cliBin: null,
    platform: `${process.platform}-${process.arch}`,
    outDir: path.join(ROOT, 'dist-release'),
    skipCli: false,
    skipWebExt: false,
  }
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]
    if (arg === '--cli-bin' && argv[i + 1]) {
      opts.cliBin = path.resolve(argv[++i])
    } else if (arg === '--platform' && argv[i + 1]) {
      opts.platform = argv[++i]
    } else if (arg === '--out-dir' && argv[i + 1]) {
      opts.outDir = path.resolve(argv[++i])
    } else if (arg === '--skip-cli') {
      opts.skipCli = true
    } else if (arg === '--skip-web-ext') {
      opts.skipWebExt = true
    }
  }
  return opts
}

function copyTreeFiltered(srcDir, dstDir, excludedNames) {
  fs.mkdirSync(dstDir, { recursive: true })
  for (const entry of fs.readdirSync(srcDir, { withFileTypes: true })) {
    if (excludedNames.has(entry.name)) continue
    const src = path.join(srcDir, entry.name)
    const dst = path.join(dstDir, entry.name)
    if (entry.isDirectory()) {
      copyTreeFiltered(src, dst, excludedNames)
    } else if (entry.isFile()) {
      fs.copyFileSync(src, dst)
    }
  }
}

function createZipArchive(stageParent, folderName, outZipPath) {
  fs.rmSync(outZipPath, { force: true })
  if (process.platform === 'win32') {
    const srcGlob = path.join(stageParent, folderName, '*')
    execFileSync(
      'powershell',
      ['-NoProfile', '-Command', `Compress-Archive -Path '${srcGlob}' -DestinationPath '${outZipPath}' -Force`],
      { stdio: 'inherit' },
    )
    return
  }

  const pyScript = [
    'import os, sys, zipfile',
    'root_dir, folder_name, out_zip = sys.argv[1:4]',
    'src_root = os.path.join(root_dir, folder_name)',
    'with zipfile.ZipFile(out_zip, "w", zipfile.ZIP_DEFLATED) as zf:',
    '    for cur, _, files in os.walk(src_root):',
    '        for fn in sorted(files):',
    '            full = os.path.join(cur, fn)',
    '            rel = os.path.relpath(full, root_dir)',
    '            zf.write(full, rel)',
  ].join('\n')
  execFileSync('python3', ['-c', pyScript, stageParent, folderName, outZipPath], { stdio: 'inherit' })
}

function createTarGzArchive(stageParent, folderName, outTarPath) {
  fs.rmSync(outTarPath, { force: true })
  execFileSync('tar', ['-czf', outTarPath, '-C', stageParent, folderName], {
    stdio: 'inherit',
    env: { ...process.env, COPYFILE_DISABLE: '1' },
  })
}

function packageCliBundle(opts, tmpRoot) {
  const isWindows = opts.platform.startsWith('windows') || process.platform === 'win32'
  const binName = isWindows ? 'docsy-cli.exe' : 'docsy-cli'
  const cliBin = opts.cliBin || path.join(ROOT, 'src-tauri', 'target', 'release', binName)

  if (!fs.existsSync(cliBin)) {
    throw new Error(`找不到 docsy-cli 可执行文件: ${cliBin}（请先构建或传入 --skip-cli）`)
  }

  const folderName = `docsy-cli_${version}_${opts.platform}`
  const stageDir = path.join(tmpRoot, folderName)
  copyTreeFiltered(path.join(ROOT, 'extensions', 'docsy-cli'), stageDir, new Set(['.DS_Store', 'Thumbs.db']))

  const targetBin = path.join(stageDir, binName)
  fs.copyFileSync(cliBin, targetBin)
  if (!isWindows) {
    fs.chmodSync(targetBin, 0o755)
    const sh = path.join(stageDir, 'install.sh')
    if (fs.existsSync(sh)) fs.chmodSync(sh, 0o755)
  }

  const outFile = path.join(opts.outDir, `${folderName}.${isWindows ? 'zip' : 'tar.gz'}`)
  if (isWindows) {
    createZipArchive(tmpRoot, folderName, outFile)
  } else {
    createTarGzArchive(tmpRoot, folderName, outFile)
  }
  return outFile
}

function packageWebExtension(opts, tmpRoot) {
  const folderName = `docsy-web-capture_${version}`
  const stageDir = path.join(tmpRoot, folderName)
  copyTreeFiltered(
    path.join(ROOT, 'extensions', 'docsy-web-capture'),
    stageDir,
    new Set(['tests', '.DS_Store', 'Thumbs.db']),
  )
  const outZip = path.join(opts.outDir, `${folderName}.zip`)
  createZipArchive(tmpRoot, folderName, outZip)
  return outZip
}

const opts = parseArgs(process.argv.slice(2))
fs.mkdirSync(opts.outDir, { recursive: true })
const tmpRoot = fs.mkdtempSync(path.join(opts.outDir, '.stage-'))
const outputs = []

try {
  if (!opts.skipCli) {
    outputs.push(packageCliBundle(opts, tmpRoot))
  }
  if (!opts.skipWebExt) {
    outputs.push(packageWebExtension(opts, tmpRoot))
  }
} finally {
  fs.rmSync(tmpRoot, { recursive: true, force: true })
}

for (const out of outputs) {
  console.log(`Packaged: ${out}`)
}
