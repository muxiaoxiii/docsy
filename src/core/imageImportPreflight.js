import * as elementPlus from 'element-plus'
import { fileName } from './filePath.js'
import * as tauriBridge from './tauriBridge.js'
import { isMac, installToolViaTerminal } from './terminalInstall.js'

export const SUPPORTED_IMAGE_EXTENSIONS = [
  'jpg',
  'jpeg',
  'png',
  'webp',
  'bmp',
  'tif',
  'tiff',
  'gif',
  'svg',
  'heic',
  'heif',
]

function summarizeFileNames(paths, limit = 3) {
  const names = (paths || []).map((p) => fileName(p) || String(p)).filter(Boolean)
  if (!names.length) return ''
  const head = names.slice(0, limit).join('、')
  return names.length > limit ? `${head} 等 ${names.length} 个文件` : head
}

function abortableDelay(ms, signal) {
  if (signal?.aborted) return Promise.resolve(false)
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      signal?.removeEventListener?.('abort', onAbort)
      resolve(true)
    }, ms)
    const onAbort = () => {
      clearTimeout(timer)
      resolve(false)
    }
    signal?.addEventListener?.('abort', onAbort, { once: true })
  })
}

async function waitForMacFfmpegInstall({ callQuiet, message, signal, maxChecks = 90, intervalMs = 2000 }) {
  for (let i = 0; i < maxChecks; i += 1) {
    const waited = await abortableDelay(intervalMs, signal)
    if (!waited || signal?.aborted) return false
    const check = await callQuiet('check_ffmpeg')
    if (signal?.aborted) return false
    if (check?.ok && check.data?.available) {
      message?.success?.('已检测到 FFmpeg 安装完成，继续导入 HEIC / HEIF 图片')
      return true
    }
  }
  if (!signal?.aborted) {
    message?.warning?.('等待 FFmpeg 安装超时，请待终端安装完成后重新导入 HEIC / HEIF 图片')
  }
  return false
}

/**
 * Preflight check before importing images (files or folders):
 * 1. Warns when animated images (GIF / animated WebP / APNG) are present and asks confirmation to use static first frame.
 * 2. Detects HEIC / HEIF images when FFmpeg is missing and guides the user to download & install FFmpeg with progress.
 *
 * Returns `true` if import should proceed, `false` if user cancelled or FFmpeg installation failed.
 */
function safeExportValue(mod, key) {
  try {
    return mod?.[key] ?? null
  } catch {
    return null
  }
}

function safeExport(mod, key) {
  const val = safeExportValue(mod, key)
  return typeof val === 'function' ? val : null
}

export async function ensureImageImportReady(paths, deps = {}) {
  const candidates = Array.isArray(paths) ? paths.filter(Boolean) : []
  if (!candidates.length) return true

  const callQuiet = deps.tauriCallQuiet || safeExport(tauriBridge, 'tauriCallQuiet')
  const callSafe = deps.tauriCallSafe || safeExport(tauriBridge, 'tauriCallSafe')
  const formatError = safeExport(tauriBridge, 'userFacingError') || ((_e, fallback) => fallback)
  const message = deps.ElMessage || safeExportValue(elementPlus, 'ElMessage')
  const messageBox = deps.ElMessageBox || safeExportValue(elementPlus, 'ElMessageBox')
  const macPlatform = typeof deps.isMac === 'boolean' ? deps.isMac : isMac
  const installViaTerminal = deps.installToolViaTerminal || installToolViaTerminal
  const signal = deps.signal || null

  if (signal?.aborted) return false
  if (!callQuiet) return true
  const res = await callQuiet('inspect_image_import_requirements', { paths: candidates })
  if (signal?.aborted) return false
  if (!res?.ok || !res.data) {
    return true
  }

  const animatedFiles = Array.isArray(res.data.animatedFiles) ? res.data.animatedFiles : []
  const heicFiles = Array.isArray(res.data.heicFiles) ? res.data.heicFiles : []
  const ffmpegAvailable = Boolean(res.data.ffmpegAvailable)

  if (animatedFiles.length > 0 && typeof messageBox?.confirm === 'function') {
    const names = summarizeFileNames(animatedFiles)
    try {
      await messageBox.confirm(
        `检测到 ${animatedFiles.length} 张动态图片（${names}）。\n动图在文档或 PDF 排版中无法播放动画，仅支持提取首帧转为静态图片继续处理（不会修改原文件）。是否转为静态继续？`,
        '检测到动态图片',
        {
          confirmButtonText: '转为静态继续',
          cancelButtonText: '取消',
          type: 'warning',
        },
      )
    } catch {
      return false
    }
    if (signal?.aborted) return false
  }

  if (heicFiles.length > 0 && !ffmpegAvailable && typeof messageBox?.confirm === 'function') {
    const names = summarizeFileNames(heicFiles)
    const promptBody = macPlatform
      ? `检测到 ${heicFiles.length} 张 HEIC / HEIF 图片（${names}），需要通过 FFmpeg 转码后才能预览与排版。\n当前未检测到 FFmpeg，是否立即通过 Homebrew 终端一键安装？`
      : `检测到 ${heicFiles.length} 张 HEIC / HEIF 图片（${names}），需要通过 FFmpeg 转码后才能预览与排版。\n当前未检测到 FFmpeg，是否立即从 Docsy 高速镜像通道下载并安装？（下载与解压进度会实时显示）`
    try {
      await messageBox.confirm(promptBody, '需要安装 FFmpeg', {
        confirmButtonText: macPlatform ? '终端一键安装 FFmpeg' : '立即高速下载安装',
        cancelButtonText: '暂不导入',
        type: 'info',
      })
    } catch {
      return false
    }
    if (signal?.aborted) return false

    if (macPlatform) {
      const started = await installViaTerminal('ffmpeg', 'FFmpeg')
      if (!started || signal?.aborted) return false
      message?.info?.('已在终端启动 FFmpeg 安装，完成后将自动继续导入…')
      return waitForMacFfmpegInstall({
        callQuiet,
        message,
        signal,
        maxChecks: deps.macMaxChecks ?? 90,
        intervalMs: deps.macIntervalMs ?? 2000,
      })
    }

    const installRes = callSafe ? await callSafe('install_external_tool', { toolName: 'ffmpeg' }) : null
    if (signal?.aborted) return false
    if (!installRes?.ok) {
      message?.error?.(formatError(installRes?.error, 'FFmpeg 下载安装失败，请稍后重试或在设置中手动安装'))
      return false
    }
    const verify = await callQuiet('check_ffmpeg')
    if (signal?.aborted) return false
    if (!verify?.ok || !verify.data?.available) {
      message?.error?.('FFmpeg 安装完成后仍未检测到可执行文件，请在设置页检查外部工具状态')
      return false
    }
    message?.success?.('FFmpeg 安装完成，继续导入 HEIC / HEIF 图片')
  }

  return true
}
