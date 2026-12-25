;(() => {
  if (window.__docsyCaptureEngineLoaded) return
  window.__docsyCaptureEngineLoaded = true

  const ANNOTATOR_HOST_ID = '__docsy_annotator_root__'
  const ANNOTATOR_STYLE_ID = '__docsy_annotator_preview_css__'
  const CAPTURE_STYLE_ID = '__docsy_capture_style__'
  const WATERMARK_ID = '__docsy_watermark_overlay__'
  const CAPTURE_ROOT_ATTR = 'data-docsy-print-root'

  const DUAL_PPI_PRESETS = {
    off: { id: 'off', targetPpi: 0, maxDim: 0, quality: 1, minNaturalPx: 0, placeholder: false },
    balanced: { id: 'balanced', targetPpi: 84, maxDim: 480, quality: 0.55, minNaturalPx: 72, placeholder: false },
    aggressive: { id: 'aggressive', targetPpi: 48, maxDim: 240, quality: 0.35, minNaturalPx: 56, placeholder: false },
    placeholder: { id: 'placeholder', targetPpi: 36, maxDim: 120, quality: 0.25, minNaturalPx: 48, placeholder: true },
  }

  const SITE_MAIN_SELECTORS = [
    '#js_content',
    '.rich_media_content',
    '.Post-RichTextContainer',
    '.Post-RichText',
    '.RichContent-inner',
    '#article_content',
    '.blog-content-box',
    '.article-viewer',
    '.markdown-body',
    '[itemprop="articleBody"]',
    '.article-content',
    '.post-content',
    '.entry-content',
    'article',
    'main article',
    'main',
  ]

  const CLUTTER_SELECTORS = [
    'header[role="banner"]',
    'nav[role="navigation"]',
    'aside',
    '[role="complementary"]',
    '.cookie-banner',
    '.cookie-consent',
    '#cookie-banner',
    '.gdpr-banner',
    '.sidebar',
    '.side-bar',
    '.right-sidebar',
    '.left-sidebar',
    '.comments-area',
    '#comments',
    '.comment-list',
    '.related-posts',
    '.recommend-box',
    '.recommend-container',
    '.ad-banner',
    '.advertisement',
    '.floating-toolbar',
    '.float-btn',
    '.back-to-top',
    '.LoginBanner',
    '.Modal-wrapper',
  ]

  const captureSession = {
    active: false,
    restorers: [],
  }

  const annotator = {
    open: false,
    brush: 'main', // 'main' | 'low-ppi' | 'hide' | 'erase'
    host: null,
    shadow: null,
    hoverBox: null,
    hoverLabel: null,
    hoveredEl: null,
    undoStack: [],
    listenersBound: false,
  }

  function pushRestorer(fn) {
    captureSession.restorers.push(fn)
  }

  function saveInlineStyles(el, props) {
    const prev = props.map((p) => [p, el.style.getPropertyValue(p), el.style.getPropertyPriority(p)])
    pushRestorer(() => {
      for (const [p, val, prio] of prev) {
        if (val) el.style.setProperty(p, val, prio)
        else el.style.removeProperty(p)
      }
    })
  }

  function isExtensionUiElement(el) {
    if (!el || !(el instanceof Element)) return false
    return Boolean(el.closest(`#${ANNOTATOR_HOST_ID}`) || el.id === WATERMARK_ID)
  }

  function isDisplayableElement(el) {
    if (!el || !(el instanceof Element)) return false
    const style = window.getComputedStyle(el)
    return style.display !== 'none' && style.visibility !== 'hidden' && style.opacity !== '0'
  }

  function isVisibleElement(el) {
    if (!isDisplayableElement(el)) return false
    const rect = el.getBoundingClientRect()
    return rect.width > 0 && rect.height > 0
  }

  function isTopLevelMarked(el, zoneName) {
    if (!el.parentElement) return true
    return !el.parentElement.closest(`[data-docsy-zone="${zoneName}"]`)
  }

  function getManualZoneRoots(zoneName) {
    return Array.from(document.querySelectorAll(`[data-docsy-zone="${zoneName}"]`)).filter((el) =>
      isTopLevelMarked(el, zoneName),
    )
  }

  function looksNonArticle(el) {
    const cls = `${el.tagName} ${el.id || ''} ${typeof el.className === 'string' ? el.className : ''} ${el.getAttribute('role') || ''}`
    return /(?:^|[\s_-])(nav|navbar|header|footer|sidebar|side-bar|aside|comment|recommend|related|ad-|promo|popup|modal|toolbar|menu|toc)(?:$|[\s_-])/i.test(
      cls,
    )
  }

  function detectMainContent() {
    const manualMain = getManualZoneRoots('main').filter((el) => !isExtensionUiElement(el))
    if (manualMain.length > 0) {
      return { roots: manualMain, source: 'manual' }
    }

    for (const sel of SITE_MAIN_SELECTORS) {
      let candidates = []
      try {
        candidates = Array.from(document.querySelectorAll(sel))
      } catch {
        candidates = []
      }
      for (const el of candidates) {
        if (el === document.body || el === document.documentElement) continue
        if (isExtensionUiElement(el) || !isVisibleElement(el)) continue
        const textLen = (el.innerText || '').trim().length
        const rect = el.getBoundingClientRect()
        if (textLen >= 80 && rect.height >= 100 && rect.width >= 260) {
          return { roots: [el], source: 'selector' }
        }
      }
    }

    // Fallback density scoring across block containers
    let bestEl = null
    let bestScore = 0
    const blocks = document.querySelectorAll('article, main, section, div')
    const limit = Math.min(blocks.length, 450)
    for (let i = 0; i < limit; i++) {
      const el = blocks[i]
      if (el === document.body || el === document.documentElement) continue
      if (isExtensionUiElement(el) || !isVisibleElement(el)) continue
      const rect = el.getBoundingClientRect()
      if (rect.width < 280 || rect.height < 140) continue

      const text = (el.innerText || '').trim()
      if (text.length < 180) continue

      let linkTextLen = 0
      const links = el.querySelectorAll('a')
      for (let j = 0; j < Math.min(links.length, 100); j++) {
        linkTextLen += (links[j].innerText || '').trim().length
      }
      const linkDensity = linkTextLen / Math.max(1, text.length)
      if (linkDensity > 0.55) continue

      const pCount = el.querySelectorAll('p').length
      const punctCount = (text.match(/[。！？，；.!?;]/g) || []).length
      let score = text.length * (1 - linkDensity) + pCount * 90 + punctCount * 14
      if (el.tagName === 'ARTICLE' || el.tagName === 'MAIN') score *= 1.45
      if (looksNonArticle(el)) score *= 0.22
      if (rect.width > window.innerWidth * 0.96 && el.children.length > 10) score *= 0.72

      if (score > bestScore) {
        bestScore = score
        bestEl = el
      }
    }

    if (bestEl && bestScore >= 260) {
      return { roots: [bestEl], source: 'heuristic' }
    }
    return { roots: [], source: 'none' }
  }

  // ── Visual Dual-PPI Annotator ──

  function ensureAnnotatorPreviewStyle() {
    let styleEl = document.getElementById(ANNOTATOR_STYLE_ID)
    if (!styleEl) {
      styleEl = document.createElement('style')
      styleEl.id = ANNOTATOR_STYLE_ID
      styleEl.textContent = `
        [data-docsy-zone="main"] {
          outline: 2.5px solid #16a34a !important;
          outline-offset: 2px !important;
          background-color: rgba(22, 163, 74, 0.06) !important;
        }
        [data-docsy-zone="low-ppi"] {
          outline: 2.5px dashed #d97706 !important;
          outline-offset: 2px !important;
          background-color: rgba(217, 119, 6, 0.08) !important;
        }
        [data-docsy-zone="hide"] {
          outline: 2.5px dashed #dc2626 !important;
          outline-offset: 2px !important;
          opacity: 0.42 !important;
          filter: grayscale(0.6) !important;
        }
      `
      ;(document.head || document.documentElement).appendChild(styleEl)
    }
  }

  function removeAnnotatorPreviewStyle() {
    document.getElementById(ANNOTATOR_STYLE_ID)?.remove()
  }

  function getZoneCounts() {
    return {
      main: document.querySelectorAll('[data-docsy-zone="main"]').length,
      lowPpi: document.querySelectorAll('[data-docsy-zone="low-ppi"]').length,
      hide: document.querySelectorAll('[data-docsy-zone="hide"]').length,
    }
  }

  function refreshAnnotatorStatus() {
    if (!annotator.shadow) return
    const counts = getZoneCounts()
    const statsEl = annotator.shadow.getElementById('docsy-zone-stats')
    if (statsEl) {
      statsEl.textContent = `正文保真:${counts.main}  外围降质:${counts.lowPpi}  隐藏:${counts.hide}`
    }
    annotator.shadow.querySelectorAll('[data-brush]').forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.brush === annotator.brush)
    })
  }

  function describeElement(el) {
    if (!el) return ''
    const tag = el.tagName.toLowerCase()
    const id = el.id ? `#${el.id}` : ''
    const cls =
      typeof el.className === 'string' && el.className.trim()
        ? `.${el.className.trim().split(/\s+/).slice(0, 2).join('.')}`
        : ''
    return `${tag}${id}${cls}`.slice(0, 48)
  }

  function updateHoverHighlight(el) {
    if (!annotator.hoverBox || !annotator.hoverLabel) return
    if (!el || el === document.body || el === document.documentElement || isExtensionUiElement(el)) {
      annotator.hoverBox.style.display = 'none'
      annotator.hoveredEl = null
      return
    }
    const rect = el.getBoundingClientRect()
    if (rect.width <= 4 || rect.height <= 4) {
      annotator.hoverBox.style.display = 'none'
      annotator.hoveredEl = null
      return
    }
    annotator.hoveredEl = el
    const palette = {
      main: ['#16a34a', 'rgba(22, 163, 74, 0.14)', '正文原图保真'],
      'low-ppi': ['#d97706', 'rgba(217, 119, 6, 0.16)', '外围低画质降采'],
      hide: ['#dc2626', 'rgba(220, 38, 38, 0.15)', '导出时隐藏移除'],
      erase: ['#475569', 'rgba(71, 85, 105, 0.12)', '清除区域标注'],
    }
    const [border, bg, label] = palette[annotator.brush] || palette.main
    Object.assign(annotator.hoverBox.style, {
      display: 'block',
      left: `${Math.max(0, rect.left)}px`,
      top: `${Math.max(0, rect.top)}px`,
      width: `${Math.min(window.innerWidth, rect.width)}px`,
      height: `${Math.min(window.innerHeight, rect.height)}px`,
      borderColor: border,
      backgroundColor: bg,
    })
    annotator.hoverLabel.textContent = `${label} · ${describeElement(el)}`
    annotator.hoverLabel.style.backgroundColor = border
  }

  function applyZoneToElement(el, nextZone) {
    const prevZone = el.getAttribute('data-docsy-zone') || null
    const resolved = nextZone === 'erase' || prevZone === nextZone ? null : nextZone
    annotator.undoStack.push({ el, prevZone })
    if (resolved) el.setAttribute('data-docsy-zone', resolved)
    else el.removeAttribute('data-docsy-zone')
    refreshAnnotatorStatus()
  }

  function undoLastAnnotation() {
    const item = annotator.undoStack.pop()
    if (!item || !item.el) return
    if (item.prevZone) item.el.setAttribute('data-docsy-zone', item.prevZone)
    else item.el.removeAttribute('data-docsy-zone')
    refreshAnnotatorStatus()
  }

  function resetAllAnnotations() {
    document.querySelectorAll('[data-docsy-zone]').forEach((el) => el.removeAttribute('data-docsy-zone'))
    annotator.undoStack = []
    refreshAnnotatorStatus()
  }

  function autoMarkDetectedMain() {
    const detected = detectMainContent()
    if (!detected.roots.length) return
    for (const root of detected.roots) {
      if (root.getAttribute('data-docsy-zone') !== 'main') {
        annotator.undoStack.push({ el: root, prevZone: root.getAttribute('data-docsy-zone') || null })
        root.setAttribute('data-docsy-zone', 'main')
      }
    }
    detected.roots[0].scrollIntoView({ behavior: 'smooth', block: 'center' })
    refreshAnnotatorStatus()
  }

  const onMouseMove = (e) => {
    if (!annotator.open) return
    const target = document.elementFromPoint(e.clientX, e.clientY)
    updateHoverHighlight(target)
  }

  const onMouseClick = (e) => {
    if (!annotator.open) return
    if (e.composedPath && e.composedPath().includes(annotator.host)) return
    const target = document.elementFromPoint(e.clientX, e.clientY)
    if (!target || target === document.body || target === document.documentElement || isExtensionUiElement(target)) {
      return
    }
    e.preventDefault()
    e.stopPropagation()
    applyZoneToElement(target, annotator.brush)
  }

  const onKeyDown = (e) => {
    if (!annotator.open) return
    if (e.key === 'Escape') {
      e.preventDefault()
      closeAnnotator()
      return
    }
    if (e.key === '1') annotator.brush = 'main'
    else if (e.key === '2') annotator.brush = 'low-ppi'
    else if (e.key === '3') annotator.brush = 'hide'
    else if (e.key === '4') annotator.brush = 'erase'
    else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'z') {
      e.preventDefault()
      undoLastAnnotation()
    } else if (e.key === 'Enter' && !e.target?.closest?.('input,textarea')) {
      e.preventDefault()
      closeAnnotator()
      chrome.runtime.sendMessage({ type: 'DOCSY_ANNOTATOR_TRIGGER_CAPTURE' })
    }
    refreshAnnotatorStatus()
    if (annotator.hoveredEl) updateHoverHighlight(annotator.hoveredEl)
  }

  function openAnnotator() {
    if (annotator.open) {
      ensureAnnotatorPreviewStyle()
      refreshAnnotatorStatus()
      return
    }
    annotator.open = true
    ensureAnnotatorPreviewStyle()

    if (!annotator.host) {
      const host = document.createElement('div')
      host.id = ANNOTATOR_HOST_ID
      const shadow = host.attachShadow({ mode: 'open' })
      shadow.innerHTML = `
        <style>
          :host { all: initial; }
          .docsy-hover {
            position: fixed; z-index: 2147483645; pointer-events: none;
            border: 2.5px solid #16a34a; border-radius: 6px;
            box-sizing: border-box; display: none; transition: all 60ms ease-out;
          }
          .docsy-hover-tag {
            position: absolute; top: -22px; left: 0; color: #fff; font-size: 11px;
            font-weight: 600; padding: 2px 7px; border-radius: 4px; white-space: nowrap;
            font-family: -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif;
            box-shadow: 0 2px 6px rgba(0,0,0,0.2);
          }
          .docsy-bar {
            position: fixed; top: 14px; left: 50%; transform: translateX(-50%);
            z-index: 2147483647; display: flex; align-items: center; gap: 6px;
            padding: 8px 12px; border-radius: 12px;
            background: rgba(24, 44, 36, 0.96); color: #f7f3eb;
            box-shadow: 0 12px 30px rgba(0,0,0,0.28); backdrop-filter: blur(8px);
            font-family: -apple-system, BlinkMacSystemFont, "PingFang SC", "Microsoft YaHei", sans-serif;
            font-size: 12px; max-width: 96vw; flex-wrap: wrap;
          }
          .docsy-brand { font-weight: 700; color: #f7f3eb; margin-right: 4px; }
          .docsy-btn {
            border: 1px solid rgba(255,255,255,0.18); background: rgba(255,255,255,0.08);
            color: #f7f3eb; border-radius: 8px; padding: 5px 9px; cursor: pointer;
            font-size: 12px; line-height: 1.2; transition: background 120ms;
          }
          .docsy-btn:hover { background: rgba(255,255,255,0.18); }
          .docsy-btn.active[data-brush="main"] { background: #16a34a; border-color: #22c55e; }
          .docsy-btn.active[data-brush="low-ppi"] { background: #d97706; border-color: #f59e0b; }
          .docsy-btn.active[data-brush="hide"] { background: #dc2626; border-color: #ef4444; }
          .docsy-btn.active[data-brush="erase"] { background: #475569; border-color: #94a3b8; }
          .docsy-primary { background: #b7693f; border-color: #cd7e52; font-weight: 600; }
          .docsy-primary:hover { background: #c57347; }
          .docsy-stats { color: #d6d3cb; font-size: 11px; margin: 0 4px; }
        </style>
        <div class="docsy-hover" id="docsy-hover-box"><div class="docsy-hover-tag" id="docsy-hover-label"></div></div>
        <div class="docsy-bar" id="docsy-toolbar">
          <span class="docsy-brand">Docsy 区域标注</span>
          <button class="docsy-btn active" data-brush="main">1 正文保真(绿)</button>
          <button class="docsy-btn" data-brush="low-ppi">2 外围降质(黄)</button>
          <button class="docsy-btn" data-brush="hide">3 隐藏(红)</button>
          <button class="docsy-btn" data-brush="erase">4 清除</button>
          <button class="docsy-btn" id="docsy-auto-btn">自动框选正文</button>
          <button class="docsy-btn" id="docsy-undo-btn">撤销</button>
          <button class="docsy-btn" id="docsy-reset-btn">清空</button>
          <span class="docsy-stats" id="docsy-zone-stats"></span>
          <button class="docsy-btn docsy-primary" id="docsy-go-btn">完成并保存 PDF</button>
          <button class="docsy-btn" id="docsy-close-btn">退出 (Esc)</button>
        </div>
      `
      ;(document.documentElement || document.body).appendChild(host)
      annotator.host = host
      annotator.shadow = shadow
      annotator.hoverBox = shadow.getElementById('docsy-hover-box')
      annotator.hoverLabel = shadow.getElementById('docsy-hover-label')

      shadow.querySelectorAll('[data-brush]').forEach((btn) => {
        btn.addEventListener('click', () => {
          annotator.brush = btn.dataset.brush
          refreshAnnotatorStatus()
        })
      })
      shadow.getElementById('docsy-auto-btn')?.addEventListener('click', autoMarkDetectedMain)
      shadow.getElementById('docsy-undo-btn')?.addEventListener('click', undoLastAnnotation)
      shadow.getElementById('docsy-reset-btn')?.addEventListener('click', resetAllAnnotations)
      shadow.getElementById('docsy-close-btn')?.addEventListener('click', closeAnnotator)
      shadow.getElementById('docsy-go-btn')?.addEventListener('click', () => {
        closeAnnotator()
        chrome.runtime.sendMessage({ type: 'DOCSY_ANNOTATOR_TRIGGER_CAPTURE' })
      })
    } else {
      annotator.host.style.display = 'block'
    }

    if (!annotator.listenersBound) {
      document.addEventListener('mousemove', onMouseMove, true)
      document.addEventListener('click', onMouseClick, true)
      document.addEventListener('keydown', onKeyDown, true)
      annotator.listenersBound = true
    }

    refreshAnnotatorStatus()
  }

  function closeAnnotator() {
    annotator.open = false
    if (annotator.hoverBox) annotator.hoverBox.style.display = 'none'
    if (annotator.host) annotator.host.style.display = 'none'
    removeAnnotatorPreviewStyle()
  }

  // ── Pre-Capture Helpers ──

  async function promoteAndLoadLazyImages() {
    const imgs = Array.from(document.querySelectorAll('img'))
    for (const img of imgs) {
      if (isExtensionUiElement(img) || !isDisplayableElement(img)) continue
      const lazySrc =
        img.getAttribute('data-src') ||
        img.getAttribute('data-original') ||
        img.getAttribute('data-lazy-src') ||
        img.getAttribute('data-actualsrc') ||
        img.getAttribute('data-url') ||
        img.getAttribute('data-echo')
      const lazySrcset = img.getAttribute('data-srcset') || img.getAttribute('data-lazy-srcset')
      const missingSource =
        (!img.currentSrc && !img.getAttribute('src') && !img.getAttribute('srcset')) ||
        (img.complete && img.naturalWidth <= 1 && img.naturalHeight <= 1)
      let promoted = false
      if (missingSource && lazySrc && !/^data:/i.test(lazySrc) && img.getAttribute('src') !== lazySrc) {
        const prevSrc = img.getAttribute('src')
        const prevLoading = img.getAttribute('loading')
        pushRestorer(() => {
          if (prevLoading === null) img.removeAttribute('loading')
          else img.setAttribute('loading', prevLoading)
          if (prevSrc === null) img.removeAttribute('src')
          else img.setAttribute('src', prevSrc)
        })
        img.setAttribute('loading', 'eager')
        img.setAttribute('src', lazySrc)
        promoted = true
      }
      if (missingSource && lazySrcset && img.getAttribute('srcset') !== lazySrcset) {
        const prevSrcset = img.getAttribute('srcset')
        const prevLoading = img.getAttribute('loading')
        pushRestorer(() => {
          if (prevLoading === null) img.removeAttribute('loading')
          else img.setAttribute('loading', prevLoading)
          if (prevSrcset === null) img.removeAttribute('srcset')
          else img.setAttribute('srcset', prevSrcset)
        })
        img.setAttribute('loading', 'eager')
        img.setAttribute('srcset', lazySrcset)
        promoted = true
      }
      if (!promoted && img.getAttribute('loading') === 'lazy') {
        img.setAttribute('loading', 'eager')
        pushRestorer(() => img.setAttribute('loading', 'lazy'))
      }
    }

    const origX = window.scrollX
    const origY = window.scrollY
    pushRestorer(() => window.scrollTo(origX, origY))

    const totalH = Math.max(document.documentElement.scrollHeight || 0, document.body?.scrollHeight || 0)
    const viewH = Math.max(400, window.innerHeight || 800)

    if (totalH > viewH * 1.15) {
      const step = Math.max(400, Math.round(viewH * 0.88))
      const startTime = Date.now()
      const maxSteps = 28
      let count = 0
      for (let y = 0; y < totalH && count < maxSteps; y += step) {
        if (Date.now() - startTime > 1600) break
        window.scrollTo(0, y)
        count++
        await new Promise((r) => setTimeout(r, 40))
      }
      window.scrollTo(origX, origY)
      await new Promise((r) => setTimeout(r, 60))
    }

    const pending = Array.from(document.querySelectorAll('img')).filter(
      (img) =>
        !isExtensionUiElement(img) &&
        (img.getAttribute('src') || img.getAttribute('srcset')) &&
        !img.complete &&
        isDisplayableElement(img),
    )
    if (pending.length) {
      await Promise.race([
        Promise.allSettled(
          pending.slice(0, 60).map(
            (img) =>
              new Promise((resolve) => {
                if (img.complete) return resolve()
                const done = () => {
                  img.removeEventListener('load', done)
                  img.removeEventListener('error', done)
                  resolve()
                }
                img.addEventListener('load', done, { once: true })
                img.addEventListener('error', done, { once: true })
              }),
          ),
        ),
        new Promise((r) => setTimeout(r, 1200)),
      ])
    }
  }

  function applyMainIsolationAndClean(mainRoots, options) {
    // 1. Always hide user-marked hide elements
    document.querySelectorAll('[data-docsy-zone="hide"]').forEach((el) => {
      if (isExtensionUiElement(el)) return
      saveInlineStyles(el, ['display'])
      el.style.setProperty('display', 'none', 'important')
    })

    // 2. Clean clutter without hiding anything containing mainRoots or manual main marks
    if (options.cleanPage) {
      const protectedRoots = [...mainRoots, ...getManualZoneRoots('main')]
      const isProtectedAncestorOrSelf = (el) =>
        protectedRoots.some((root) => root === el || root.contains(el) || el.contains(root))

      for (const sel of CLUTTER_SELECTORS) {
        let matched = []
        try {
          matched = Array.from(document.querySelectorAll(sel))
        } catch {
          matched = []
        }
        for (const el of matched) {
          if (isExtensionUiElement(el) || isProtectedAncestorOrSelf(el)) continue
          saveInlineStyles(el, ['display'])
          el.style.setProperty('display', 'none', 'important')
        }
      }
    }

    // 3. Isolate main content only
    if (options.mainOnly && mainRoots.length > 0) {
      const keepNodes = new Set([document.documentElement, document.body])
      const ancestorContainers = new Set()
      for (const root of mainRoots) {
        keepNodes.add(root)
        let cur = root.parentElement
        while (cur && cur !== document.documentElement) {
          keepNodes.add(cur)
          ancestorContainers.add(cur)
          cur = cur.parentElement
        }
      }
      for (const ancestor of ancestorContainers) {
        if (ancestor !== document.body) {
          saveInlineStyles(ancestor, ['width', 'max-width', 'min-width', 'margin', 'overflow', 'height', 'max-height'])
          ancestor.style.setProperty('overflow', 'visible', 'important')
          ancestor.style.setProperty('height', 'auto', 'important')
          ancestor.style.setProperty('max-height', 'none', 'important')
        }
        for (const sibling of Array.from(ancestor.children)) {
          if (isExtensionUiElement(sibling) || sibling.tagName === 'SCRIPT' || sibling.tagName === 'STYLE') continue
          if (!keepNodes.has(sibling)) {
            saveInlineStyles(sibling, ['display'])
            sibling.style.setProperty('display', 'none', 'important')
          }
        }
      }
      if (mainRoots.length === 1) {
        const root = mainRoots[0]
        saveInlineStyles(root, ['margin-left', 'margin-right', 'padding', 'box-sizing', 'max-width', 'width'])
        root.style.setProperty('margin-left', 'auto', 'important')
        root.style.setProperty('margin-right', 'auto', 'important')
        root.style.setProperty('max-width', '920px', 'important')
        root.style.setProperty('width', '100%', 'important')
        root.style.setProperty('box-sizing', 'border-box', 'important')
      }
    }
  }

  function applyRemoveFixedOverlays(mainRoots) {
    const protectedRoots = [...mainRoots, ...getManualZoneRoots('main')]
    const all = document.querySelectorAll('body *')
    const limit = Math.min(all.length, 2500)
    for (let i = 0; i < limit; i++) {
      const el = all[i]
      if (isExtensionUiElement(el)) continue
      const style = window.getComputedStyle(el)
      if (style.position !== 'fixed' && style.position !== 'sticky') continue
      const rect = el.getBoundingClientRect()
      const insideMain = protectedRoots.some((root) => root.contains(el))
      if (!insideMain && rect.height < window.innerHeight * 0.55) {
        saveInlineStyles(el, ['display'])
        el.style.setProperty('display', 'none', 'important')
      } else {
        saveInlineStyles(el, ['position'])
        el.style.setProperty('position', 'static', 'important')
      }
    }
  }

  function computeLowPpiPlan(renderedWidth, renderedHeight, naturalWidth, naturalHeight, presetKey) {
    const preset = DUAL_PPI_PRESETS[presetKey]
    if (!preset || preset.id === 'off') return null
    if (naturalWidth <= 0 || naturalHeight <= 0) return null
    if (naturalWidth <= preset.minNaturalPx && naturalHeight <= preset.minNaturalPx) return null

    if (preset.placeholder) {
      return {
        targetWidth: Math.min(naturalWidth, Math.max(32, Math.round(renderedWidth || preset.maxDim))),
        targetHeight: Math.min(naturalHeight, Math.max(32, Math.round(renderedHeight || preset.maxDim))),
        quality: preset.quality,
        placeholder: true,
      }
    }

    const ratio = preset.targetPpi / 96
    let targetW = Math.round((renderedWidth || naturalWidth) * ratio)
    let targetH = Math.round((renderedHeight || naturalHeight) * ratio)
    const largest = Math.max(targetW, targetH)
    if (largest > preset.maxDim && largest > 0) {
      const s = preset.maxDim / largest
      targetW = Math.round(targetW * s)
      targetH = Math.round(targetH * s)
    }
    const natScale = Math.min(1, targetW / naturalWidth, targetH / naturalHeight)
    targetW = Math.max(16, Math.round(naturalWidth * natScale))
    targetH = Math.max(16, Math.round(naturalHeight * natScale))
    if (targetW >= naturalWidth * 0.9 && targetH >= naturalHeight * 0.9) return null

    return {
      targetWidth: targetW,
      targetHeight: targetH,
      quality: preset.quality,
      placeholder: false,
    }
  }

  function buildPlaceholderDataUrl(w, h) {
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}"><rect width="100%" height="100%" fill="#eceff4"/><rect x="1" y="1" width="${Math.max(1, w - 2)}" height="${Math.max(1, h - 2)}" fill="none" stroke="#d0d7de" stroke-width="1"/></svg>`
    return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`
  }

  function trySameOriginDownsample(img, targetWidth, targetHeight, quality) {
    try {
      const canvas = document.createElement('canvas')
      canvas.width = targetWidth
      canvas.height = targetHeight
      const ctx = canvas.getContext('2d')
      if (!ctx) return null
      ctx.fillStyle = '#ffffff'
      ctx.fillRect(0, 0, targetWidth, targetHeight)
      ctx.drawImage(img, 0, 0, targetWidth, targetHeight)
      return canvas.toDataURL('image/jpeg', quality)
    } catch {
      return null
    }
  }

  function swapImageDataUrl(img, dataUrl) {
    const prevSrc = img.getAttribute('src')
    const prevSrcset = img.getAttribute('srcset')
    const { width, height } = window.getComputedStyle(img)
    const pictureSources = []
    if (img.parentElement?.tagName === 'PICTURE') {
      img.parentElement.querySelectorAll('source').forEach((s) => {
        pictureSources.push([s, s.getAttribute('srcset')])
        s.setAttribute('srcset', dataUrl)
      })
    }
    saveInlineStyles(img, ['width', 'height'])
    pushRestorer(() => {
      if (prevSrc === null) img.removeAttribute('src')
      else img.setAttribute('src', prevSrc)
      if (prevSrcset === null) img.removeAttribute('srcset')
      else img.setAttribute('srcset', prevSrcset)
      for (const [s, val] of pictureSources) {
        if (val === null) s.removeAttribute('srcset')
        else s.setAttribute('srcset', val)
      }
    })
    if (width.endsWith('px') && height.endsWith('px')) {
      img.style.setProperty('width', width, 'important')
      img.style.setProperty('height', height, 'important')
    }
    img.removeAttribute('srcset')
    img.setAttribute('src', dataUrl)
  }

  async function processDualPpiImages(presetKey, mainRoots) {
    if (!presetKey || presetKey === 'off') {
      return { mainProtectedCount: 0, lowPpiConvertedCount: 0, skippedCount: 0 }
    }

    const manualMainRoots = getManualZoneRoots('main')
    const allMain = [...manualMainRoots, ...mainRoots]
    const imgs = Array.from(document.querySelectorAll('img')).filter((img) => {
      if (isExtensionUiElement(img) || !img.complete || img.naturalWidth <= 0 || !isVisibleElement(img)) return false
      const src = img.currentSrc || img.getAttribute('src') || ''
      return Boolean(src) && !/^data:image\/svg\+xml/i.test(src)
    })

    let mainProtectedCount = 0
    let lowPpiConvertedCount = 0
    let skippedCount = 0
    const tasks = []

    for (const img of imgs) {
      const nearestZoneEl = img.closest('[data-docsy-zone]')
      const nearestZone = nearestZoneEl ? nearestZoneEl.getAttribute('data-docsy-zone') : null

      if (nearestZone === 'main') {
        mainProtectedCount++
        continue
      }

      const insideDetectedMain = allMain.some((root) => root.contains(img))
      if (insideDetectedMain && nearestZone !== 'low-ppi') {
        mainProtectedCount++
        continue
      }

      // If detection failed to isolate any mainRoot and user did not mark low-ppi, only touch clearly peripheral containers
      if (allMain.length === 0 && nearestZone !== 'low-ppi') {
        const insidePeripheral = Boolean(
          img.closest('nav, aside, footer, .sidebar, .comments-area, #comments, .recommend-box, .related-posts'),
        )
        if (!insidePeripheral) {
          skippedCount++
          continue
        }
      }

      const rect = img.getBoundingClientRect()
      const plan = computeLowPpiPlan(
        rect.width,
        rect.height,
        img.naturalWidth || Math.round(rect.width),
        img.naturalHeight || Math.round(rect.height),
        presetKey,
      )
      if (!plan) {
        skippedCount++
        continue
      }

      tasks.push({ img, plan, url: img.currentSrc || img.getAttribute('src') })
    }

    const deadline = Date.now() + 5500
    const queue = [...tasks]
    const concurrency = 4

    async function worker() {
      while (queue.length > 0 && Date.now() < deadline) {
        const task = queue.shift()
        if (!task) break
        let dataUrl = null
        if (task.plan.placeholder) {
          dataUrl = buildPlaceholderDataUrl(task.plan.targetWidth, task.plan.targetHeight)
        } else {
          dataUrl = trySameOriginDownsample(
            task.img,
            task.plan.targetWidth,
            task.plan.targetHeight,
            task.plan.quality,
          )
          if (!dataUrl && /^https?:/i.test(task.url)) {
            try {
              const res = await chrome.runtime.sendMessage({
                type: 'DOCSY_DOWNSAMPLE_IMAGE',
                url: task.url,
                targetWidth: task.plan.targetWidth,
                targetHeight: task.plan.targetHeight,
                quality: task.plan.quality,
              })
              if (res?.ok && res.dataUrl) dataUrl = res.dataUrl
            } catch {
              // ignore slow/blocked third-party asset
            }
          }
        }
        if (dataUrl) {
          const replacement = new Image()
          replacement.src = dataUrl
          try {
            await replacement.decode()
          } catch {
            dataUrl = null
          }
        }
        if (dataUrl) {
          swapImageDataUrl(task.img, dataUrl)
          await task.img.decode().catch(() => {})
          lowPpiConvertedCount++
        } else {
          skippedCount++
        }
      }
    }

    await Promise.all(Array.from({ length: Math.min(concurrency, queue.length || 1) }, () => worker()))
    return { mainProtectedCount, lowPpiConvertedCount, skippedCount }
  }

  function injectCaptureCssAndWatermark(options, mainRoots) {
    document.getElementById(CAPTURE_STYLE_ID)?.remove()
    const style = document.createElement('style')
    style.id = CAPTURE_STYLE_ID

    const cssParts = [
      `*, *::before, *::after {
        -webkit-print-color-adjust: exact !important;
        print-color-adjust: exact !important;
        animation: none !important;
        transition: none !important;
      }`,
      `#${ANNOTATOR_HOST_ID} { display: none !important; }`,
    ]

    if (options.mode !== 'paginated') {
      if (!options.headerFooter) cssParts.push(`@page { margin: 0 !important; }`)
      cssParts.push(`html, body { overflow: visible !important; }`)
      cssParts.push(`*, *::before, *::after { break-before: auto !important; break-after: auto !important; }`)
    }

    if (options.antiSplit && options.mode === 'paginated') {
      cssParts.push(`
        img, svg, figure, pre, blockquote, table, .code-block, .highlight {
          break-inside: avoid !important;
          page-break-inside: avoid !important;
        }
        h1, h2, h3, h4, h5 {
          break-after: avoid !important;
          page-break-after: avoid !important;
        }
      `)
    }

    if (options.customCss && String(options.customCss).trim()) {
      cssParts.push(String(options.customCss))
    }

    if ((options.mainOnly || options.cleanPage) && mainRoots.length > 0) {
      for (const root of mainRoots) {
        const previous = root.getAttribute(CAPTURE_ROOT_ATTR)
        root.setAttribute(CAPTURE_ROOT_ATTR, '')
        pushRestorer(() => {
          if (previous === null) root.removeAttribute(CAPTURE_ROOT_ATTR)
          else root.setAttribute(CAPTURE_ROOT_ATTR, previous)
        })
      }
      const outside = `:is(html, body, body *):not([${CAPTURE_ROOT_ATTR}], [${CAPTURE_ROOT_ATTR}] *, #${WATERMARK_ID})`
      cssParts.push(`${outside}, ${outside}::before, ${outside}::after { background-image: none !important; }`)
      if (options.mainOnly) {
        cssParts.push(`${outside}::before, ${outside}::after { display: none !important; }`)
      }
      for (const element of document.querySelectorAll(outside)) {
        if (element.style?.getPropertyPriority('background-image') !== 'important') continue
        saveInlineStyles(element, ['background-image'])
        element.style.setProperty('background-image', 'none', 'important')
      }
    }

    style.textContent = cssParts.join('\n')
    ;(document.head || document.documentElement).appendChild(style)
    pushRestorer(() => style.remove())

    const wmText = String(options.watermarkText || '').trim()
    if (wmText) {
      document.getElementById(WATERMARK_ID)?.remove()
      const safeText = wmText.replace(/[&<>"]/g, (ch) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[ch]))
      const svgTile = `<svg xmlns="http://www.w3.org/2000/svg" width="280" height="200"><text x="140" y="100" fill="#1e293b" fill-opacity="0.11" font-size="16" font-family="sans-serif" text-anchor="middle" dominant-baseline="middle" transform="rotate(-28 140 100)">${safeText}</text></svg>`
      const overlay = document.createElement('div')
      overlay.id = WATERMARK_ID
      overlay.setAttribute(
        'style',
        `position:fixed!important;inset:0!important;z-index:2147483640!important;pointer-events:none!important;background-image:url("data:image/svg+xml;charset=utf-8,${encodeURIComponent(
          svgTile,
        )}")!important;background-repeat:repeat!important;`,
      )
      ;(document.body || document.documentElement).appendChild(overlay)
      pushRestorer(() => overlay.remove())
    }
  }

  function extractHeadings(mainRoots) {
    const scope = mainRoots.length === 1 ? mainRoots[0] : document.body || document.documentElement
    const list = []
    if (!scope) return list
    const nodes = scope.querySelectorAll('h1, h2, h3, h4')
    for (const node of nodes) {
      if (isExtensionUiElement(node) || !isVisibleElement(node)) continue
      const text = (node.innerText || '').trim().replace(/\s+/g, ' ').slice(0, 120)
      if (!text) continue
      list.push({ level: Number(node.tagName.slice(1)), text })
      if (list.length >= 80) break
    }
    return list
  }

  function measureContentBounds(mainRoots, mainOnly) {
    const docEl = document.documentElement
    const body = document.body
    const scrollH = Math.max(docEl?.scrollHeight || 0, body?.scrollHeight || 0, 800)
    let targetW = Math.max(window.innerWidth || 1280, Math.min(docEl?.scrollWidth || 1280, 1920))
    if (mainOnly && mainRoots.length === 1) {
      const rect = mainRoots[0].getBoundingClientRect()
      if (rect.width >= 360) {
        targetW = Math.max(800, Math.min(1440, Math.round(rect.width + 96)))
      }
    }
    return { contentWidthPx: targetW, contentHeightPx: scrollH }
  }

  function restoreAfterCapture() {
    while (captureSession.restorers.length > 0) {
      const fn = captureSession.restorers.pop()
      try {
        fn()
      } catch {
        // continue restoring remaining mutations
      }
    }
    captureSession.active = false
  }

  async function prepareForCapture(options = {}) {
    restoreAfterCapture()
    if (annotator.open) {
      removeAnnotatorPreviewStyle()
      if (annotator.host) annotator.host.style.display = 'none'
    }
    captureSession.active = true

    try {
      if (options.loadLazyImages !== false) await promoteAndLoadLazyImages()
      const detected = detectMainContent()
      applyMainIsolationAndClean(detected.roots, options)

      if (options.removeFixed !== false) {
        applyRemoveFixedOverlays(detected.roots)
      }

      injectCaptureCssAndWatermark(options, detected.roots)
      const dualPpiStats = await processDualPpiImages(options.dualPpiPreset || 'balanced', detected.roots)

      if (document.visibilityState === 'visible') {
        await new Promise((resolve) => {
          const timeout = setTimeout(resolve, 150)
          requestAnimationFrame(() => {
            requestAnimationFrame(() => {
              clearTimeout(timeout)
              resolve()
            })
          })
        })
      }

      const bounds = measureContentBounds(detected.roots, Boolean(options.mainOnly))
      const headings = extractHeadings(detected.roots)

      return {
        ok: true,
        title: document.title || '',
        url: window.location.href,
        capturedAt: new Date().toISOString(),
        contentWidthPx: bounds.contentWidthPx,
        contentHeightPx: bounds.contentHeightPx,
        mainDetectSource: detected.source,
        headings,
        dualPpiStats,
      }
    } catch (err) {
      restoreAfterCapture()
      return { ok: false, error: err?.message || String(err) }
    }
  }

  chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (!msg || typeof msg !== 'object') return false

    if (msg.type === 'DOCSY_PING') {
      sendResponse({ ok: true, zoneCounts: getZoneCounts(), annotatorOpen: annotator.open })
      return false
    }

    if (msg.type === 'DOCSY_TOGGLE_ANNOTATOR') {
      if (msg.force === 'open' || (!msg.force && !annotator.open)) openAnnotator()
      else closeAnnotator()
      sendResponse({ ok: true, annotatorOpen: annotator.open, zoneCounts: getZoneCounts() })
      return false
    }

    if (msg.type === 'DOCSY_PREPARE_CAPTURE') {
      prepareForCapture(msg.options || {}).then(sendResponse)
      return true
    }

    if (msg.type === 'DOCSY_RESTORE_CAPTURE') {
      restoreAfterCapture()
      if (annotator.open) {
        ensureAnnotatorPreviewStyle()
        if (annotator.host) annotator.host.style.display = 'block'
      }
      sendResponse({ ok: true })
      return false
    }

    return false
  })
})()
