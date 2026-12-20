export const PAPER_SIZES_IN = {
  A4: { width: 8.27, height: 11.69, label: 'A4 (210 × 297 mm)' },
  Letter: { width: 8.5, height: 11.0, label: 'Letter (8.5 × 11 in)' },
  A3: { width: 11.69, height: 16.54, label: 'A3 (297 × 420 mm)' },
  B5: { width: 6.93, height: 9.84, label: 'B5 (176 × 250 mm)' },
}

export const MAX_SINGLE_PAGE_IN = 196

export const DUAL_PPI_PRESETS = {
  off: {
    id: 'off',
    label: '原图无损（不降采）',
    targetPpi: 0,
    maxDim: 0,
    quality: 1.0,
    minNaturalPx: 0,
    placeholder: false,
  },
  balanced: {
    id: 'balanced',
    label: '智能双 PPI（正文原图 + 外围约 84 PPI）',
    targetPpi: 84,
    maxDim: 480,
    quality: 0.55,
    minNaturalPx: 72,
    placeholder: false,
  },
  aggressive: {
    id: 'aggressive',
    label: '极速省流（正文原图 + 外围约 48 PPI）',
    targetPpi: 48,
    maxDim: 240,
    quality: 0.35,
    minNaturalPx: 56,
    placeholder: false,
  },
  placeholder: {
    id: 'placeholder',
    label: '极简占位（正文原图 + 外围纯色占位框）',
    targetPpi: 36,
    maxDim: 120,
    quality: 0.25,
    minNaturalPx: 48,
    placeholder: true,
  },
}

export function clamp(value, min, max) {
  const num = Number(value)
  if (!Number.isFinite(num)) return min
  return Math.min(max, Math.max(min, num))
}

export function mmToInches(mm) {
  const num = Number(mm)
  if (!Number.isFinite(num) || num <= 0) return 0
  return Number((num / 25.4).toFixed(4))
}

export function escapeHtml(str) {
  return String(str ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

/**
 * 计算外围非正文图片在 Dual-PPI 策略下的目标缩放尺寸。
 * 绝不放大图片；对过小图标跳过处理。
 */
export function computeLowPpiTarget(renderedWidth, renderedHeight, naturalWidth, naturalHeight, presetKey) {
  const preset = DUAL_PPI_PRESETS[presetKey]
  if (!preset || preset.id === 'off') {
    return {
      shouldProcess: false,
      targetWidth: naturalWidth || 0,
      targetHeight: naturalHeight || 0,
      quality: 1.0,
      placeholder: false,
      reason: 'preset-off',
    }
  }

  const natW = Math.round(Number(naturalWidth) || 0)
  const natH = Math.round(Number(naturalHeight) || 0)
  if (natW <= 0 || natH <= 0) {
    return {
      shouldProcess: false,
      targetWidth: natW,
      targetHeight: natH,
      quality: preset.quality,
      placeholder: preset.placeholder,
      reason: 'invalid-natural-size',
    }
  }

  if (natW <= preset.minNaturalPx && natH <= preset.minNaturalPx) {
    return {
      shouldProcess: false,
      targetWidth: natW,
      targetHeight: natH,
      quality: preset.quality,
      placeholder: preset.placeholder,
      reason: 'tiny-icon',
    }
  }

  if (preset.placeholder) {
    return {
      shouldProcess: true,
      targetWidth: Math.min(natW, Math.max(32, Math.round(Number(renderedWidth) || preset.maxDim))),
      targetHeight: Math.min(natH, Math.max(32, Math.round(Number(renderedHeight) || preset.maxDim))),
      quality: preset.quality,
      placeholder: true,
      reason: 'placeholder',
    }
  }

  const ratio = preset.targetPpi / 96
  const refW = Number(renderedWidth) > 0 ? Number(renderedWidth) : natW
  const refH = Number(renderedHeight) > 0 ? Number(renderedHeight) : natH

  let targetW = Math.round(refW * ratio)
  let targetH = Math.round(refH * ratio)

  const largest = Math.max(targetW, targetH)
  if (largest > preset.maxDim && largest > 0) {
    const capScale = preset.maxDim / largest
    targetW = Math.round(targetW * capScale)
    targetH = Math.round(targetH * capScale)
  }

  // Clamp to natural dimensions without upscaling, keeping proportions
  const natScale = Math.min(1, targetW / natW, targetH / natH)
  targetW = Math.min(natW, Math.max(1, Math.round(natW * natScale)))
  targetH = Math.min(natH, Math.max(1, Math.round(natH * natScale)))

  if (targetW >= natW * 0.9 && targetH >= natH * 0.9) {
    return {
      shouldProcess: false,
      targetWidth: natW,
      targetHeight: natH,
      quality: preset.quality,
      placeholder: false,
      reason: 'already-compact',
    }
  }

  return {
    shouldProcess: true,
    targetWidth: targetW,
    targetHeight: targetH,
    quality: preset.quality,
    placeholder: false,
    reason: 'downsample',
  }
}

function buildPrintHeaderFooterTemplate({ textLeft = '', textRight = '', pageNumbers = false }) {
  const left = escapeHtml(textLeft)
  const right = pageNumbers
    ? '第 <span class="pageNumber"></span> 页 / 共 <span class="totalPages"></span> 页'
    : escapeHtml(textRight)
  return `<div style="width:100%;font-size:8px;line-height:1.2;color:#57606a;padding:0 10mm;box-sizing:border-box;display:flex;justify-content:space-between;align-items:center;font-family:-apple-system,BlinkMacSystemFont,'PingFang SC','Microsoft YaHei',sans-serif;">
    <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;max-width:48%;">${left}</span>
    <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;max-width:48%;text-align:right;">${right}</span>
  </div>`
}

/**
 * 计算 CDP Page.printToPDF 参数，兼容「连续不分页长页 PDF」与「标准分页 PDF」。
 */
export function computePrintToPdfParams(options = {}) {
  const mode = options.mode === 'paginated' ? 'paginated' : 'single'
  const requestedScale = clamp(options.scale ?? 1.0, 0.25, 2.0)
  const printBackground = options.printBackground !== false
  const headerFooter = Boolean(options.headerFooter)
  const generateDocumentOutline = options.generateDocumentOutline !== false

  const headerTemplate = buildPrintHeaderFooterTemplate({
    textLeft: options.headerLeft || options.title || '',
    textRight: options.dateText || '',
  })
  const footerTemplate = buildPrintHeaderFooterTemplate({
    textLeft: options.footerLeft || options.url || '',
    textRight: 'Docsy 网页矢量采集',
    pageNumbers: mode === 'paginated',
  })

  if (mode === 'single') {
    const contentWidthPx = clamp(options.contentWidthPx ?? 1280, 320, 4000)
    const contentHeightPx = clamp(options.contentHeightPx ?? 1600, 120, 200000)

    let effectiveScale = requestedScale
    const headerPadIn = headerFooter ? 0.45 : 0
    const verticalSlackIn = 0.08 + headerPadIn * 2
    let paperHeightIn = (contentHeightPx * effectiveScale) / 96 + verticalSlackIn
    let clippedWarning = false

    if (paperHeightIn > MAX_SINGLE_PAGE_IN) {
      const fitScale = ((MAX_SINGLE_PAGE_IN - verticalSlackIn) * 96) / Math.max(1, contentHeightPx)
      const flooredScale = Math.floor(fitScale * 10000) / 10000
      effectiveScale = clamp(flooredScale, 0.25, requestedScale)
      paperHeightIn = (contentHeightPx * effectiveScale) / 96 + verticalSlackIn
      if (paperHeightIn > MAX_SINGLE_PAGE_IN + 0.01) {
        paperHeightIn = MAX_SINGLE_PAGE_IN
        clippedWarning = true
      }
    }

    const paperWidthIn = clamp(Number(((contentWidthPx * effectiveScale) / 96 + 0.04).toFixed(4)), 2.5, 200)
    const roundedHeightIn = clamp(Number(paperHeightIn.toFixed(4)), 2.0, MAX_SINGLE_PAGE_IN)

    return {
      printParams: {
        landscape: false,
        displayHeaderFooter: headerFooter,
        headerTemplate,
        footerTemplate,
        printBackground,
        scale: effectiveScale,
        paperWidth: paperWidthIn,
        paperHeight: roundedHeightIn,
        marginTop: headerFooter ? headerPadIn : 0,
        marginBottom: headerFooter ? headerPadIn : 0,
        marginLeft: 0,
        marginRight: 0,
        preferCSSPageSize: false,
        generateDocumentOutline,
        transferMode: 'ReturnAsBase64',
      },
      meta: {
        mode: 'single',
        effectiveScale,
        paperWidthIn,
        paperHeightIn: roundedHeightIn,
        clippedWarning,
      },
    }
  }

  const basePaper = PAPER_SIZES_IN[options.paperSize] || PAPER_SIZES_IN.A4
  const landscape = Boolean(options.landscape)
  const paperWidth = landscape ? basePaper.height : basePaper.width
  const paperHeight = landscape ? basePaper.width : basePaper.height

  const defaultMarginMm = clamp(options.marginMm ?? 8, 0, 40)
  const marginsMm = options.customMarginsMm || {}
  let marginTop = mmToInches(clamp(marginsMm.top ?? defaultMarginMm, 0, 40))
  let marginBottom = mmToInches(clamp(marginsMm.bottom ?? defaultMarginMm, 0, 40))
  const marginLeft = mmToInches(clamp(marginsMm.left ?? defaultMarginMm, 0, 40))
  const marginRight = mmToInches(clamp(marginsMm.right ?? defaultMarginMm, 0, 40))

  if (headerFooter) {
    marginTop = Math.max(marginTop, 0.48)
    marginBottom = Math.max(marginBottom, 0.48)
  }

  return {
    printParams: {
      landscape,
      displayHeaderFooter: headerFooter,
      headerTemplate,
      footerTemplate,
      printBackground,
      scale: requestedScale,
      paperWidth: basePaper.width,
      paperHeight: basePaper.height,
      marginTop,
      marginBottom,
      marginLeft,
      marginRight,
      preferCSSPageSize: false,
      generateDocumentOutline,
      transferMode: 'ReturnAsBase64',
    },
    meta: {
      mode: 'paginated',
      effectiveScale: requestedScale,
      paperWidthIn: paperWidth,
      paperHeightIn: paperHeight,
      clippedWarning: false,
    },
  }
}

export function sanitizeDownloadFilename(title, url, suffix = '.pdf') {
  let host = ''
  try {
    if (url) host = new URL(url).hostname.replace(/^www\./, '')
  } catch {
    host = ''
  }
  const raw = String(title || host || 'docsy-web-capture')
    .trim()
    .replace(/[\\/:*?"<>|\u0000-\u001f]+/g, '_')
    .replace(/\s+/g, ' ')
    .slice(0, 72)
    .trim()
  const safeBase = raw || 'docsy-web-capture'
  return safeBase.toLowerCase().endsWith(suffix.toLowerCase()) ? safeBase : `${safeBase}${suffix}`
}

export function base64ToUint8Array(base64) {
  const clean = String(base64 || '').replace(/\s+/g, '')
  if (typeof Buffer !== 'undefined' && typeof Buffer.from === 'function') {
    return new Uint8Array(Buffer.from(clean, 'base64'))
  }
  const binary = atob(clean)
  const bytes = new Uint8Array(binary.length)
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i)
  }
  return bytes
}

export function uint8ArrayToBase64(bytes) {
  const arr = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes)
  if (typeof Buffer !== 'undefined' && typeof Buffer.from === 'function') {
    return Buffer.from(arr).toString('base64')
  }
  const CHUNK_SIZE = 0x8000
  const parts = []
  for (let i = 0; i < arr.length; i += CHUNK_SIZE) {
    parts.push(String.fromCharCode(...arr.subarray(i, i + CHUNK_SIZE)))
  }
  return btoa(parts.join(''))
}
