import { marked } from 'marked'
import { copyPlainText, copyRichText } from '../../../shared/clipboard.js'

function escapeHtml(value) {
  return String(value).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
}

function stripHtml(value) {
  return String(value)
    .replace(/<br\s*\/?>/gi, '\n')
    .replace(/<[^>]*>/g, '')
    .replace(/&nbsp;/g, ' ')
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
}

function inlineToPlain(tokens) {
  let out = ''
  for (const token of tokens || []) {
    switch (token.type) {
      case 'text':
      case 'escape':
        out += token.tokens ? inlineToPlain(token.tokens) : token.text || ''
        break
      case 'strong':
      case 'em':
      case 'del':
        out += inlineToPlain(token.tokens)
        break
      case 'codespan':
        out += token.text || ''
        break
      case 'link': {
        const label = inlineToPlain(token.tokens)
        out += label
        if (token.href && !token.href.startsWith('#') && token.href !== label) out += ` (${token.href})`
        break
      }
      case 'image':
        out += token.text ? `[图片：${token.text}]` : '[图片]'
        break
      case 'br':
        out += '\n'
        break
      case 'html':
        out += stripHtml(token.text)
        break
      default:
        out += token.tokens ? inlineToPlain(token.tokens) : token.text || ''
    }
  }
  return out
}

function listToPlain(list, depth) {
  const lines = []
  const indent = '  '.repeat(depth)
  const start = Number(list.start || 1)
  list.items?.forEach((item, index) => {
    const marker = item.task ? (item.checked ? '☑ ' : '☐ ') : list.ordered ? `${start + index}. ` : '• '
    const body = tokensToPlain(item.tokens || [], depth + 1).trim()
    const bodyLines = body ? body.split('\n') : ['']
    lines.push(`${indent}${marker}${bodyLines[0] || ''}`)
    for (const line of bodyLines.slice(1)) lines.push(`${indent}  ${line}`)
  })
  return lines.join('\n')
}

function tableToPlain(table) {
  const headers = (table.header || []).map((cell) => inlineToPlain(cell.tokens).trim())
  const rows = (table.rows || []).map((row) =>
    (row || [])
      .map((cell, index) => {
        const value = inlineToPlain(cell.tokens).trim()
        const label = headers[index]
        return label ? `${label}：${value}` : value
      })
      .filter(Boolean)
      .join('；'),
  )
  return rows.filter(Boolean).join('\n')
}

function cleanMathForPlainText(text) {
  return String(text)
    .replace(/\$\$([\s\S]*?)\$\$/g, (_, body) => body.trim())
    .replace(/\\\[([\s\S]*?)\\\]/g, (_, body) => body.trim())
    .replace(/\\\(([\s\S]*?)\\\)/g, (_, body) => body.trim())
    .replace(/\$([^$\n]{1,200})\$/g, (match, body) => (/[\\^_=]/.test(body) ? body.trim() : match))
}

function tokensToPlain(tokens, depth = 0) {
  let out = ''
  for (const token of tokens || []) {
    switch (token.type) {
      case 'heading':
        out += `${inlineToPlain(token.tokens)}\n\n`
        break
      case 'paragraph':
        out += `${inlineToPlain(token.tokens)}\n\n`
        break
      case 'text':
        out += `${token.tokens ? inlineToPlain(token.tokens) : token.text || ''}\n\n`
        break
      case 'code':
        out += `${String(token.text || '').replace(/\n$/, '')}\n\n`
        break
      case 'blockquote':
        out += `${tokensToPlain(token.tokens, depth).trim()}\n\n`
        break
      case 'list':
        out += `${listToPlain(token, depth)}\n`
        break
      case 'table':
        out += `${tableToPlain(token)}\n\n`
        break
      case 'hr':
        out += '────────\n\n'
        break
      case 'space':
        out += '\n'
        break
      case 'html':
        out += `${stripHtml(token.text)}\n\n`
        break
      default:
        if (token.tokens) out += `${tokensToPlain(token.tokens, depth)}`
        else if (token.text) out += `${token.text}\n\n`
    }
  }
  return out
}

function styleHtml(html) {
  return html
    .replace(
      /<table>/g,
      '<table border="1" cellspacing="0" cellpadding="6" style="border-collapse:collapse;width:100%;margin:8px 0;font-size:13px;">',
    )
    .replace(
      /<th(?:\s+align="(left|center|right)")?>/g,
      (_, align) =>
        `<th style="border:1px solid #d8d2c7;padding:5px 8px;background:#f5efe5;text-align:${align || 'left'};font-weight:600;">`,
    )
    .replace(
      /<td(?:\s+align="(left|center|right)")?>/g,
      (_, align) =>
        `<td style="border:1px solid #d8d2c7;padding:5px 8px;vertical-align:top;${align ? `text-align:${align};` : ''}">`,
    )
    .replace(
      /<pre>/g,
      '<pre style="margin:8px 0;padding:10px 12px;background:#f5efe5;border-radius:4px;white-space:pre-wrap;font-family:ui-monospace,Consolas,monospace;font-size:12px;">',
    )
    .replace(
      /<blockquote>/g,
      '<blockquote style="margin:8px 0;padding:2px 0 2px 12px;border-left:3px solid #cfc1b0;color:#46534e;">',
    )
}

export function markdownToClipboardPayload(markdown) {
  const source = String(markdown || '')
  const renderer = new marked.Renderer()
  // Raw HTML is displayed as text instead of being pasted as executable markup.
  renderer.html = ({ text }) => escapeHtml(text)
  // Local image paths would be broken in Foxmail/WeChat; keep a readable placeholder.
  renderer.image = ({ text }) => (text ? `[图片：${escapeHtml(text)}]` : '[图片]')
  renderer.link = function ({ href, tokens }) {
    const label = this.parser.parseInline(tokens || [])
    const rawHref = Array.from(String(href || ''))
      .filter((ch) => {
        const code = ch.charCodeAt(0)
        return code >= 0x20 && code !== 0x7f
      })
      .join('')
      .trim()
    if (!rawHref) return label
    const allowed = /^(https?:\/\/|mailto:|#)/i.test(rawHref)
    if (!allowed) return label
    return `<a href="${escapeHtml(rawHref)}">${label}</a>`
  }

  const rendered = marked.parse(source, { gfm: true, breaks: false, renderer })
  const body = styleHtml(String(rendered || ''))
  const html = `<div style="font-family:'Microsoft YaHei','PingFang SC',-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;font-size:14px;line-height:1.65;color:#1f2e2a;">${body}</div>`
  const text = cleanMathForPlainText(tokensToPlain(marked.lexer(source, { gfm: true })))
    .replace(/\r\n?/g, '\n')
    .replace(/[ \t]+\n/g, '\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim()

  return { html, text }
}

export function decodeMarkdownBytes(bytes, encoding = 'auto') {
  const data = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes || [])
  if (
    (data.length >= 4 && data[0] === 0xff && data[1] === 0xfe && data[2] === 0x00 && data[3] === 0x00) ||
    (data.length >= 4 && data[0] === 0x00 && data[1] === 0x00 && data[2] === 0xfe && data[3] === 0xff)
  ) {
    throw new Error('暂不支持 UTF-32，请将 Markdown 另存为 UTF-8')
  }
  const selected = String(encoding || 'auto').toLowerCase()
  let bomLabel = null
  let offset = 0
  if (data.length >= 3 && data[0] === 0xef && data[1] === 0xbb && data[2] === 0xbf) {
    bomLabel = 'utf-8'
    offset = 3
  } else if (data.length >= 2 && data[0] === 0xff && data[1] === 0xfe) {
    bomLabel = 'utf-16le'
    offset = 2
  } else if (data.length >= 2 && data[0] === 0xfe && data[1] === 0xff) {
    bomLabel = 'utf-16be'
    offset = 2
  }
  if (bomLabel && selected !== 'auto' && selected !== bomLabel) {
    throw new Error(`文件 BOM 与所选编码不一致，请选择自动识别或 ${bomLabel.toUpperCase()}`)
  }
  const label = bomLabel || (selected === 'auto' ? 'utf-8' : selected)
  const slice = offset > 0 ? data.subarray(offset) : data
  let text
  try {
    text = new globalThis.TextDecoder(label, { fatal: true }).decode(slice)
  } catch {
    throw new Error('Markdown 文件编码不匹配，请切换正确编码或另存为 UTF-8')
  }
  if (text.includes('\u0000')) {
    throw new Error('Markdown 含空字符，可能是无 BOM 的 UTF-16 文件，请选择 UTF-16 LE / BE 或另存为 UTF-8')
  }
  return text
}

export async function copyMarkdownContent(markdown, mode = 'rich') {
  const payload = markdownToClipboardPayload(markdown)
  if (mode === 'plain') {
    await copyPlainText(payload.text)
    return payload
  }
  await copyRichText(payload.html, payload.text)
  return payload
}
