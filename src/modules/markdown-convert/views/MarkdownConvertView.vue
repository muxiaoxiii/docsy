<template>
  <div class="markdown-convert-view" :class="{ 'is-file-dragging': dragging }">
    <div v-if="dragging" class="document-drop-overlay">
      <div class="document-drop-message">松开以添加 Markdown、Office、HTML 或 PDF 文件</div>
    </div>

    <ToolWorkspaceShell title="MD 转换" :description="MARKDOWN_CONVERSION_DESCRIPTION" :hide-toolbar="!files.length">
      <IncomingFilesNotice
        :batch="incoming.pending.value"
        :error="incoming.error.value"
        :receiving="incoming.receiving.value"
        :disabled="incoming.blocked.value"
        @retry="incoming.retry"
        @discard="incoming.discard"
      />
      <template #toolbar>
        <el-button :disabled="converting" @click="selectFiles"> 添加文件 </el-button>
        <el-button v-if="converting" type="danger" plain :disabled="queueCancellation.cancelled.value" @click="stopQueue">
          {{ queueCancellation.cancelled.value ? '正在停止…' : '停止转换' }}
        </el-button>
        <el-button type="primary" :loading="converting" :disabled="!hasPendingFiles" @click="runQueue">
          开始转换
        </el-button>
      </template>

      <div
        ref="convertWorkspaceRef"
        class="convert-workspace"
        :class="{ 'is-resizing': isResizing }"
        :style="convertGridStyle"
      >
        <!-- ── Left Panel: File Conversion ── -->
        <section class="conversion-panel file-panel">
          <div class="panel-header-row">
            <div class="title-group">
              <div class="title-with-badge">
                <h3>文件互转</h3>
                <el-tooltip
                  :content="markdownMediaHint(fileOfficeFormat, docxStyleHint)"
                  placement="top"
                  :show-after="180"
                  :trigger="['hover', 'focus', 'click']"
                >
                  <button type="button" class="feature-pill" aria-label="公式与图表支持说明">
                    <el-icon><Compass /></el-icon>
                    <span>公式与图表</span>
                  </button>
                </el-tooltip>
                <span class="direction-badge">MD ⇄ Office / HTML · PDF → MD</span>
              </div>
              <p class="panel-desc">{{ PDF_CONVERSION_LIMIT }}<HelpTooltip :content="OFFICE_EXTRACTION_LIMIT" /></p>
            </div>
          </div>

          <!-- Format & Style Toolbar -->
          <div class="format-toolbar">
            <div class="format-group">
              <span class="field-label">MD 转出</span>
              <el-radio-group
                v-model="fileOfficeFormat"
                v-motion-selection="fileOfficeFormat"
                :disabled="converting"
                size="small"
              >
                <el-radio-button v-for="option in MARKDOWN_OUTPUT_FORMATS" :key="option.value" :value="option.value">{{
                  option.label
                }}</el-radio-button>
              </el-radio-group>
            </div>

            <div v-if="fileOfficeFormat === 'docx'" class="style-group">
              <span class="field-label">版式</span>
              <el-select v-model="docxStyle" :disabled="converting || pasteConverting" class="style-select" size="small">
                <el-option
                  v-for="preset in DOCX_STYLE_PRESETS"
                  :key="preset.value"
                  :label="preset.label"
                  :value="preset.value"
                >
                  <div class="style-option">
                    <span class="style-swatches" aria-hidden="true">
                      <span
                        v-for="(swatch, idx) in preset.swatches"
                        :key="idx"
                        class="style-swatch"
                        :style="{ backgroundColor: swatch }"
                      />
                    </span>
                    <span class="style-option-label">{{ preset.label }}</span>
                    <span class="style-font-tag">{{ preset.fontTag }}</span>
                  </div>
                </el-option>
              </el-select>
            </div>
          </div>

          <!-- PDF Page Range Settings (appears only when PDF present) -->
          <div v-if="hasPdfInQueue" class="pdf-convert-note">
            <span class="pdf-note-title">PDF → Markdown（仅文本层）：</span>
            <div class="pdf-page-range">
              <span class="option-label">页码范围（留空为全文）：</span>
              <el-input-number
                v-model="pdfStartPage"
                :min="1"
                :precision="0"
                :value-on-clear="null"
                placeholder="起始页"
                :disabled="converting"
                size="small"
                controls-position="right"
              />
              <span class="option-sep">至</span>
              <el-input-number
                v-model="pdfEndPage"
                :min="1"
                :precision="0"
                :value-on-clear="null"
                placeholder="结束页"
                :disabled="converting"
                size="small"
                controls-position="right"
              />
            </div>
          </div>

          <!-- Active Queue Scene Banner (visible while files are queued & converting/celebrating) -->
          <div
            v-if="files.length && (converting || queueCelebrating)"
            class="queue-scene-banner"
            :class="{ 'is-converting': converting, 'is-celebrating': queueCelebrating && !converting }"
            role="status"
          >
            <DocletSprite
              :interactive="false"
              :size="42"
              :motion="converting ? 'working' : 'celebrate'"
              :gaze-tracking="false"
            />
            <div class="queue-scene-copy">
              <strong>{{ converting ? activeConvertingStatus : summary || '转换已完成' }}</strong>
              <span>{{
                converting ? '正在按所选格式生成或提取文档…' : '可打开生成文件、所在文件夹或继续流转至其他工具'
              }}</span>
            </div>
            <el-button
              v-if="converting"
              size="small"
              type="danger"
              plain
              :disabled="queueCancellation.cancelled.value"
              @click="stopQueue"
            >
              {{ queueCancellation.cancelled.value ? '正在停止…' : '停止' }}
            </el-button>
          </div>

          <!-- Main File Queue with Lively Empty Scene -->
          <FileQueuePanel fill :items="files" :busy="converting" @clear="clearFiles" @remove="removeFile">
            <!-- Custom Rich Scene for Empty State -->
            <template #empty>
              <MdConvertScene
                :converting="converting"
                :dragging="dragging"
                :celebrating="queueCelebrating"
                :progress-text="activeConvertingStatus"
                :target-format="fileOfficeFormat"
                @select-files="selectFiles"
              />
            </template>

            <template #meta="{ item }">
              <el-tag size="small" type="info">{{ item.directionTag }}</el-tag>
              <el-tag :type="item.statusType" size="small">{{ item.statusText }}</el-tag>
              <span v-if="item.warning" class="queue-warning">{{ item.warning }}</span>
            </template>

            <template #item-actions="{ item, index }">
              <FileContinueMenu
                v-if="item.status === 'done' && item.outputPath"
                :paths="[item.outputPath]"
                source="MD 转换"
                exclude="markdown"
                size="small"
                :disabled="converting"
              />
              <el-button
                v-if="item.status === 'done' && item.outputPath"
                link
                type="primary"
                size="small"
                @click="openOutput(item)"
              >
                打开文件
              </el-button>
              <el-button
                v-if="item.status === 'done' && item.outputPath"
                link
                type="primary"
                size="small"
                @click="openOutputDir(item)"
              >
                打开文件夹
              </el-button>
              <el-button
                v-if="isMarkdownPath(item.path)"
                link
                type="primary"
                size="small"
                :loading="copyingId === item.id"
                :disabled="converting"
                title="同时复制富文本和纯文本，粘贴效果取决于目标软件。"
                @click="copyMarkdownFile(item)"
              >
                复制
              </el-button>
              <el-button
                v-if="item.status !== 'processing'"
                :disabled="converting"
                link
                type="danger"
                size="small"
                @click="removeFile(index)"
              >
                移除
              </el-button>
            </template>
          </FileQueuePanel>

          <!-- Subtle Bottom Footer: Compact Encoding Setting -->
          <div class="panel-bottom-bar">
            <div class="encoding-compact-setting">
              <span class="compact-label">编码<HelpTooltip content="默认自动识别，极少数旧编码可手动切换。" /></span>
              <el-select
                v-model="inputEncoding"
                :disabled="converting"
                size="small"
                class="encoding-compact-select"
                aria-label="Markdown 文件编码"
              >
                <el-option label="自动识别 (UTF-8 / BOM)" value="auto" />
                <el-option label="简体中文 (GB18030 / GBK)" value="gb18030" />
                <el-option label="UTF-8" value="utf-8" />
                <el-option label="UTF-16 LE" value="utf-16le" />
                <el-option label="UTF-16 BE" value="utf-16be" />
                <el-option label="繁体中文 (Big5)" value="big5" />
                <el-option label="日文 (Shift-JIS)" value="shift_jis" />
                <el-option label="韩文 (EUC-KR)" value="euc-kr" />
                <el-option label="西欧 (Windows-1252)" value="windows-1252" />
              </el-select>
            </div>

            <div v-if="summary" class="summary-badge">
              <span>{{ summary }}</span>
            </div>
          </div>
        </section>

        <!-- ── Resizer Grip ── -->
        <div
          class="convert-resizer"
          :class="{ 'is-resizing': isResizing }"
          role="separator"
          aria-label="拖拽调整左右分栏宽度"
          @pointerdown="startConvertResize"
        >
          <div class="resizer-thumb">
            <span class="grip-dot" />
            <span class="grip-dot" />
            <span class="grip-dot" />
          </div>
        </div>

        <!-- ── Right Panel: Paste Markdown ── -->
        <section class="conversion-panel paste-panel">
          <div class="panel-header-row">
            <div class="title-group">
              <div class="title-with-badge">
                <h3>粘贴 Markdown</h3>
                <span v-if="pasteText.trim()" class="char-count-badge"> {{ pasteText.length }} 字符 </span>
              </div>
              <p class="panel-desc">
                生成 Word / Excel / PPT / HTML，或复制到邮件与聊天<HelpTooltip
                  :content="markdownMediaHint(pasteFormat, docxStyleHint)"
                  label="公式与图表"
                />
              </p>
            </div>

            <div class="paste-header-actions">
              <el-segmented
                v-model="pasteViewMode"
                size="small"
                :disabled="pasteConverting"
                :options="[
                  { label: '编辑', value: 'edit' },
                  { label: '预览', value: 'preview' },
                ]"
                aria-label="粘贴区视图"
              />
              <el-button link size="small" :disabled="pasteConverting" @click="pasteFromClipboard">粘贴</el-button>
              <el-button
                v-if="pasteText"
                link
                size="small"
                class="clear-text-btn"
                :disabled="pasteConverting"
                @click="clearPasteText"
              >
                清空
              </el-button>
            </div>
          </div>

          <!-- Textarea Editor / Live HTML Preview Area -->
          <div class="paste-editor-wrapper">
            <el-input
              v-if="pasteViewMode === 'edit'"
              v-model="pasteText"
              :disabled="pasteConverting"
              type="textarea"
              placeholder="在此粘贴 Markdown 文本… 支持公式 $...$、表格、代码块与 Mermaid 图表"
            />
            <div v-else class="paste-preview-pane" @click="handlePastePreviewClick">
              <div v-if="pastePreviewHtml" v-html="pastePreviewHtml" />
              <p v-else class="paste-preview-empty">暂无可预览的 Markdown 内容</p>
            </div>
          </div>

          <!-- Paste Controls & Actions -->
          <div class="paste-footer-controls">
            <div class="format-toolbar compact">
              <div class="format-group">
                <span class="field-label">转出格式</span>
                <el-radio-group
                  v-model="pasteFormat"
                  v-motion-selection="pasteFormat"
                  :disabled="pasteConverting"
                  size="small"
                >
                  <el-radio-button
                    v-for="option in MARKDOWN_OUTPUT_FORMATS"
                    :key="option.value"
                    :value="option.value"
                    >{{ option.label }}</el-radio-button
                  >
                </el-radio-group>
              </div>

              <div v-if="pasteFormat === 'docx'" class="style-group">
                <span class="field-label">版式</span>
                <el-select
                  v-model="docxStyle"
                  :disabled="pasteConverting || converting"
                  class="style-select"
                  size="small"
                >
                  <el-option
                    v-for="preset in DOCX_STYLE_PRESETS"
                    :key="preset.value"
                    :label="preset.label"
                    :value="preset.value"
                  >
                    <div class="style-option">
                      <span class="style-swatches" aria-hidden="true">
                        <span
                          v-for="(swatch, idx) in preset.swatches"
                          :key="idx"
                          class="style-swatch"
                          :style="{ backgroundColor: swatch }"
                        />
                      </span>
                      <span class="style-option-label">{{ preset.label }}</span>
                      <span class="style-font-tag">{{ preset.fontTag }}</span>
                    </div>
                  </el-option>
                </el-select>
              </div>
            </div>

            <div class="paste-output-dir-row">
              <span class="field-label">输出目录</span>
              <span class="paste-output-dir-path" :title="pasteOutputDir || '默认下载目录'">{{
                pasteOutputDir || '默认下载目录'
              }}</span>
              <el-button link type="primary" size="small" :disabled="pasteConverting" @click="selectPasteOutputDir">
                {{ pasteOutputDir ? '更改' : '选择目录' }}
              </el-button>
              <el-button
                v-if="pasteOutputDir"
                link
                size="small"
                :disabled="pasteConverting"
                @click="resetPasteOutputDir"
              >
                恢复默认
              </el-button>
            </div>

            <div class="paste-action-row">
              <el-input
                v-model="pasteFileName"
                placeholder="文件名（可选）"
                :disabled="pasteConverting"
                class="file-name-input"
                size="default"
              />

              <el-dropdown
                trigger="click"
                :disabled="pasteConverting || copyingPaste || !pasteText.trim()"
                @command="copyPastedMarkdown"
              >
                <el-button
                  :disabled="pasteConverting || copyingPaste || !pasteText.trim()"
                  :loading="copyingPaste"
                  size="default"
                >
                  <el-icon><CopyDocument /></el-icon>
                  <span style="margin: 0 4px">复制</span>
                  <el-icon class="el-icon--right"><ArrowDown /></el-icon>
                </el-button>
                <template #dropdown>
                  <el-dropdown-menu>
                    <el-dropdown-item command="rich">
                      <div class="dropdown-item-meta">
                        <strong>复制为富文本</strong>
                        <small>复制富文本；表格与样式的保留取决于目标软件</small>
                      </div>
                    </el-dropdown-item>
                    <el-dropdown-item command="plain">
                      <div class="dropdown-item-meta">
                        <strong>复制为纯文本</strong>
                        <small>复制预览中的纯文本</small>
                      </div>
                    </el-dropdown-item>
                  </el-dropdown-menu>
                </template>
              </el-dropdown>

              <el-button
                type="primary"
                :loading="pasteConverting"
                :disabled="pasteConverting || !pasteText.trim()"
                size="default"
                @click="convertPastedText"
              >
                {{ pasteConverting ? pasteProgress || '转换中…' : '生成文件' }}
              </el-button>
              <el-button
                v-if="pasteConverting"
                type="danger"
                plain
                size="default"
                :disabled="pasteCancelled"
                @click="cancelPasteConvert"
              >
                {{ pasteCancelled ? '正在取消…' : '取消' }}
              </el-button>
            </div>

            <div class="clipboard-explanation">
              <span class="clip-tag">双模复制</span>
              <span>同时复制富文本与纯文本，粘贴格式由目标软件决定</span>
            </div>

            <el-alert v-if="pasteWarning" :title="pasteWarning" type="warning" :closable="false" show-icon />

            <div v-if="pasteOutputPath" class="paste-output-card">
              <span class="output-path" :title="pasteOutputPath">已生成：{{ pasteOutputPath }}</span>
              <div class="paste-output-actions">
                <FileContinueMenu
                  :paths="[pasteOutputPath]"
                  source="MD 文本转换"
                  exclude="markdown"
                  size="small"
                  :disabled="pasteConverting"
                />
                <el-button link type="primary" size="small" @click="openPasteOutput">打开文件</el-button>
                <el-button link type="primary" size="small" @click="openPasteOutputDir">打开文件夹</el-button>
              </div>
            </div>
          </div>
        </section>
      </div>
    </ToolWorkspaceShell>
  </div>
</template>

<script setup>
import HelpTooltip from '../../../shared/components/HelpTooltip.vue'
import FileContinueMenu from '../../../shared/components/FileContinueMenu.vue'
import IncomingFilesNotice from '../../../shared/components/IncomingFilesNotice.vue'
import { useIncomingFiles } from '../../../core/composables/useIncomingFiles.js'
import {
  DEFAULT_DOCX_STYLE,
  DOCX_STYLE_PRESETS,
  MARKDOWN_OUTPUT_FORMATS,
  MARKDOWN_EXTENSIONS as markdownExtensions,
  OFFICE_EXTENSIONS as officeExtensions,
  HTML_EXTENSIONS as htmlExtensions,
  MARKDOWN_CONVERSION_DESCRIPTION,
  PDF_CONVERSION_LIMIT,
  OFFICE_EXTRACTION_LIMIT,
  docxStyleHintText,
  markdownMediaHint,
  migrateMarkdownPreferences,
} from '../composables/conversionCapabilities.js'
import { computed, onBeforeUnmount, onDeactivated, onMounted, ref, watch } from 'vue'
import { ArrowDown, Compass, CopyDocument } from '@element-plus/icons-vue'
import { useQueueCancellation } from '../../../core/composables/useQueueCancellation.js'
import { open } from '@tauri-apps/plugin-dialog'
import { ElMessage, ElNotification } from 'element-plus'
import { convertWithMedia } from '../composables/convertWithMedia.js'
import { copyMarkdownContent, markdownToClipboardPayload } from '../composables/markdownClipboard.js'
import ToolWorkspaceShell from '../../../shared/components/ToolWorkspaceShell.vue'
import FileQueuePanel from '../../../shared/components/FileQueuePanel.vue'
import MdConvertScene from '../components/MdConvertScene.vue'
import DocletSprite from '../../../shared/components/DocletSprite.vue'
import { withMinimumDuration, createCelebrationTrigger } from '../../../shared/animation.js'
import { useWindowFileDrop } from '../../../core/composables/useWindowFileDrop.js'
import { fileName, parentDir } from '../../../core/filePath.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import { tauriCallQuiet, tauriCallSafe, userFacingError } from '../../../core/tauriBridge.js'
import { useWorkspacePreferences } from '../../../core/composables/useWorkspacePreferences.js'

const files = ref([])
const converting = ref(false)
const queueCelebrating = ref(false)
const summary = ref('')
const dragging = ref(false)
const pasteText = ref('')
const pasteViewMode = ref('edit')
const pasteFormat = ref('docx')
const pasteOutputDir = ref('')
const pasteFileName = ref('')
const pasteConverting = ref(false)
const pasteCancelled = ref(false)
const pasteOutputPath = ref('')
const pasteWarning = ref('')
const pasteProgress = ref('')
const copyingId = ref(null)
const copyingPaste = ref(false)
const fileOfficeFormat = ref('docx')
const inputEncoding = ref('auto')
const docxStyle = ref(DEFAULT_DOCX_STYLE)
const docxStyleV2 = ref(true)
const isResizing = ref(false)
const triggerQueueCelebration = createCelebrationTrigger(queueCelebrating, 2400)
let nextQueueItemId = 1
let nextOperationSeq = 1
let unmounted = false

const docxStyleHint = computed(() => docxStyleHintText(docxStyle.value))

async function handlePastePreviewClick(event) {
  const anchor = event.target?.closest?.('a[href]')
  if (!anchor) return
  event.preventDefault()
  const href = String(anchor.getAttribute('href') || '').trim()
  if (/^(https?:\/\/|mailto:)/i.test(href)) {
    const res = await tauriCallSafe('open_document_link', { url: href })
    if (!res.ok) {
      ElMessage.warning(userFacingError(res.error, '无法打开链接'))
    }
  }
}

const pdfStartPage = ref(null)
const pdfEndPage = ref(null)
const activeQueueOperationId = ref('')
const activePasteOperationId = ref('')
const pastePanelRatio = ref(0.48)
const convertWorkspaceRef = ref(null)
let stopConvertResize = null

const queueCancellation = useQueueCancellation()
function nextOperationId(prefix) {
  return `${prefix}:${Date.now()}:${nextOperationSeq++}`
}

const preference = useWorkspacePreferences(
  'markdown-convert.workspace',
  {
    inputEncoding,
    fileOfficeFormat,
    docxStyle,
    docxStyleV2,
    pasteFormat,
    pasteOutputDir,
    pastePanelRatio,
  },
  { migrate: migrateMarkdownPreferences },
)

const pastePreviewHtml = computed(() =>
  pasteText.value.trim() ? markdownToClipboardPayload(pasteText.value).html : '',
)

async function pasteFromClipboard() {
  if (pasteConverting.value) return
  try {
    const text = await navigator.clipboard.readText()
    if (!text) {
      ElMessage.warning('剪贴板中没有文本内容')
      return
    }
    pasteText.value = text
    pasteViewMode.value = 'edit'
    ElMessage.success('已从剪贴板粘贴 Markdown 文本')
  } catch {
    ElMessage.warning('无法读取系统剪贴板，请直接使用 Ctrl/Cmd + V 粘贴')
  }
}

function clearPasteText() {
  pasteText.value = ''
  pasteViewMode.value = 'edit'
}

async function selectPasteOutputDir() {
  if (pasteConverting.value) return
  const selected = await open({
    title: '选择转换结果输出文件夹（仅选择文件夹）',
    directory: true,
    multiple: false,
  })
  const dir = Array.isArray(selected) ? selected[0] : selected
  if (dir && !pasteConverting.value) pasteOutputDir.value = dir
}

function resetPasteOutputDir() {
  if (!pasteConverting.value) pasteOutputDir.value = ''
}

const hasPdfInQueue = computed(() => files.value.some((item) => extensionOf(item.path) === 'pdf'))
const hasPendingFiles = computed(() =>
  files.value.some((item) => ['pending', 'failed', 'cancelled'].includes(item.status)),
)

const activeConvertingStatus = computed(() => {
  const current = files.value.find((f) => f.status === 'processing')
  return current ? current.statusText : 'Doclet 正在排版生成文档…'
})

const convertGridStyle = computed(() => {
  const paste = Math.round(clampPastePanelRatio(pastePanelRatio.value) * 100)
  return { gridTemplateColumns: `minmax(320px, ${100 - paste}fr) 14px minmax(320px, ${paste}fr)` }
})

function clampPastePanelRatio(value) {
  return Math.min(0.65, Math.max(0.3, Number(value) || 0.48))
}

function setPastePanelRatio(value) {
  pastePanelRatio.value = clampPastePanelRatio(value)
}

function startConvertResize(event) {
  if (event.button !== 0 || !convertWorkspaceRef.value) return
  event.preventDefault()
  stopConvertResize?.()
  isResizing.value = true

  const resizerEl = event.currentTarget
  if (resizerEl?.setPointerCapture && event.pointerId != null) {
    try {
      resizerEl.setPointerCapture(event.pointerId)
    } catch {
      // ignore
    }
  }

  const update = (pointerEvent) => {
    if (!convertWorkspaceRef.value) return
    const rect = convertWorkspaceRef.value.getBoundingClientRect()
    if (rect.width <= 0) return
    setPastePanelRatio((rect.right - pointerEvent.clientX) / rect.width)
  }

  const finish = (pointerEvent) => {
    isResizing.value = false
    if (resizerEl?.releasePointerCapture && pointerEvent?.pointerId != null) {
      try {
        resizerEl.releasePointerCapture(pointerEvent.pointerId)
      } catch {
        // ignore
      }
    }
    window.removeEventListener('pointermove', update)
    window.removeEventListener('pointerup', finish)
    window.removeEventListener('pointercancel', finish)
    stopConvertResize = null
    void preference.save()
  }

  stopConvertResize = () => finish(event)
  window.addEventListener('pointermove', update)
  window.addEventListener('pointerup', finish, { once: true })
  window.addEventListener('pointercancel', finish, { once: true })
}

const pdfExtensions = ['pdf']

function extensionOf(path) {
  const base = String(path || '').split(/[\\/]/).pop() || ''
  const dot = base.lastIndexOf('.')
  if (dot <= 0 || dot === base.length - 1) return ''
  return base.slice(dot + 1).toLowerCase()
}

function isMarkdownPath(path) {
  return markdownExtensions.includes(extensionOf(path))
}

function isConvertiblePath(path) {
  const extension = extensionOf(path)
  return (
    markdownExtensions.includes(extension) ||
    officeExtensions.includes(extension) ||
    htmlExtensions.includes(extension) ||
    pdfExtensions.includes(extension)
  )
}

function directionTag(path, outputFormat = fileOfficeFormat.value) {
  if (isMarkdownPath(path)) {
    return `MD→${{ docx: 'Word', xlsx: 'Excel', pptx: 'PowerPoint', html: 'HTML' }[outputFormat] || 'Office'}`
  }
  const extension = extensionOf(path)
  if (extension === 'pdf') return 'PDF 文本层→MD'
  if (htmlExtensions.includes(extension)) return 'HTML→MD'
  if (extension === 'epub') return 'EPUB→MD'
  if (['xls', 'xlsx', 'xlsm', 'xlsb'].includes(extension)) return 'Excel→MD'
  if (['ppt', 'pptx', 'pptm', 'pps', 'ppsx', 'ppsm', 'pot', 'potx', 'potm'].includes(extension)) return 'PowerPoint→MD'
  if (['odt', 'ods', 'odp'].includes(extension)) return 'OpenDocument→MD'
  return 'Office→MD'
}

async function selectFiles() {
  const selected = await open({
    multiple: true,
    filters: [
      {
        name: 'Markdown / Office / HTML / PDF',
        extensions: [...markdownExtensions, ...officeExtensions, ...htmlExtensions, ...pdfExtensions],
      },
    ],
  })
  if (!selected) return
  await loadFiles(Array.isArray(selected) ? selected : [selected])
}

async function loadFiles(paths) {
  if (converting.value) return
  const busy = new Set(
    files.value.filter((item) => ['pending', 'processing'].includes(item.status)).map((item) => item.path),
  )
  const candidates = [...new Set(paths)].filter((path) => isConvertiblePath(path) && !busy.has(path))
  let changed = 0
  const items = []
  for (const path of candidates) {
    const existingRetryable = files.value.find(
      (item) => item.path === path && ['failed', 'cancelled'].includes(item.status),
    )
    if (existingRetryable) {
      existingRetryable.status = 'pending'
      existingRetryable.statusText = '等待中'
      existingRetryable.statusType = 'info'
      existingRetryable.warning = ''
      existingRetryable.outputFormat = isMarkdownPath(path) ? fileOfficeFormat.value : null
      existingRetryable.docxStyle = isMarkdownPath(path) ? docxStyle.value : null
      existingRetryable.directionTag = directionTag(path, fileOfficeFormat.value)
      changed += 1
      continue
    }
    items.push({
      id: nextQueueItemId++,
      path,
      name: fileName(path),
      directionTag: directionTag(path, fileOfficeFormat.value),
      docEngine: null,
      outputFormat: isMarkdownPath(path) ? fileOfficeFormat.value : null,
      docxStyle: isMarkdownPath(path) ? docxStyle.value : null,
      status: 'pending',
      statusText: '等待中',
      statusType: 'info',
      warning: '',
      inputSize: 0,
      outputSize: 0,
    })
  }
  if (!items.length && !changed) return
  if (items.length) files.value.push(...items)
  summary.value = ''
  ElMessage.info('已加入转换列表。确认转换设置后，点击“开始转换”。')
}

function clearFiles() {
  if (converting.value) return
  files.value = []
  summary.value = ''
}

function removeFile(index) {
  if (converting.value) return
  if (files.value[index]?.status !== 'processing') files.value.splice(index, 1)
}

function syncQueuedOptions() {
  if (converting.value) return
  for (const item of files.value) {
    if (item.status === 'done' || !isMarkdownPath(item.path)) continue
    item.outputFormat = fileOfficeFormat.value
    item.docxStyle = docxStyle.value
    item.directionTag = directionTag(item.path, fileOfficeFormat.value)
  }
}

watch([fileOfficeFormat, docxStyle], syncQueuedOptions)

function stopQueue() {
  if (!converting.value) return
  queueCancellation.cancel()
  if (activeQueueOperationId.value) {
    void tauriCallQuiet('cancel_operation', { operationId: activeQueueOperationId.value })
  }
}

async function runQueue() {
  if (converting.value) return
  const startPage =
    pdfStartPage.value != null && Number(pdfStartPage.value) > 0 ? Math.trunc(Number(pdfStartPage.value)) : null
  const endPage = pdfEndPage.value != null && Number(pdfEndPage.value) > 0 ? Math.trunc(Number(pdfEndPage.value)) : null
  if (hasPdfInQueue.value && startPage && endPage && endPage < startPage) {
    ElMessage.error('PDF 结束页不能早于起始页')
    return
  }
  for (const item of files.value) {
    if (['failed', 'cancelled'].includes(item.status)) {
      item.status = 'pending'
      item.statusText = '等待中'
      item.statusType = 'info'
      item.warning = ''
    }
  }
  syncQueuedOptions()
  const plannedCount = files.value.filter((item) => item.status === 'pending').length
  if (!plannedCount) return
  converting.value = true
  queueCancellation.reset()
  const processed = []
  try {
    while (!queueCancellation.cancelled.value) {
      const item = files.value.find((candidate) => candidate.status === 'pending')
      if (!item) break
      item.status = 'processing'
      item.statusText = '转换中'
      item.statusType = 'warning'
      item.warning = ''
      const isPdf = extensionOf(item.path) === 'pdf'
      const operationId = nextOperationId(isPdf ? 'convert_pdf_text_layer' : 'convert_markdown')
      activeQueueOperationId.value = operationId
      let result
      try {
        result = await withMinimumDuration(async () => {
          return isPdf
            ? await tauriCallSafe('convert_pdf_text_layer', {
                input: item.path,
                outputDir: null,
                startPage: startPage || null,
                endPage: endPage || null,
                operationId,
              })
            : await (isMarkdownPath(item.path) ? convertWithMedia : tauriCallSafe)(
                'convert_markdown',
                {
                  input: item.path,
                  inputEncoding: inputEncoding.value,
                  outputDir: null,
                  docEngine: item.docEngine || null,
                  outputFormat: item.outputFormat,
                  docxStyle: item.docxStyle,
                  operationId,
                },
                (current, total, done) => {
                  if (queueCancellation.cancelled.value) throw new Error('操作已取消')
                  item.statusText = !done && total > 0 && current > 0 ? `正在渲染公式与图表 ${current}/${total}` : '转换中'
                },
              )
        }, 550)
      } finally {
        activeQueueOperationId.value = ''
      }
      if (result.ok) {
        item.status = 'done'
        item.outputPath = String(result.data?.output_path || '')
        item.warning = String(result.data?.warning || '')
        item.statusText = item.warning ? '完成（有提示）' : '完成'
        if (isPdf && result.data?.pages_with_text != null) {
          const emptyPages = Array.isArray(result.data?.empty_pages) ? result.data.empty_pages.length : 0
          item.statusText = `完成（${result.data.pages_with_text} 页有文本${emptyPages ? `，${emptyPages} 页为空` : ''}）`
        }
        item.statusType = 'success'
        item.inputSize = Number(result.data?.input_size) || 0
        item.outputSize = Number(result.data?.output_size) || 0
      } else {
        const message = userFacingError(result.error, '转换失败')
        const cancelled = /操作已取消/.test(message)
        if (cancelled) queueCancellation.cancel()
        item.status = cancelled ? 'cancelled' : 'failed'
        item.statusText = cancelled ? '已取消' : message
        item.statusType = cancelled ? 'info' : 'danger'
      }
      processed.push(item)
      if (item.status === 'cancelled') break
    }
  } finally {
    converting.value = false
  }
  if (!processed.length || unmounted) return
  const done = processed.filter((item) => item.status === 'done')
  const failed = processed.filter((item) => item.status === 'failed')
  const cancelled = queueCancellation.cancelled.value || processed.some((item) => item.status === 'cancelled')
  summary.value = `${cancelled ? '转换已停止，已完成' : '转换完成'} ${done.length}/${plannedCount}`
  if (failed.length) summary.value += `；失败：${failed.map((item) => item.name).join('、')}`

  if (done.length > 0) {
    triggerQueueCelebration()
  }

  ElNotification({
    type: failed.length ? 'warning' : cancelled ? 'info' : 'success',
    title: summary.value,
    duration: 6000,
  })
}

async function copyPastedMarkdown(mode) {
  const text = pasteText.value.trim()
  if (!text || pasteConverting.value || copyingPaste.value) return
  copyingPaste.value = true
  try {
    await copyMarkdownContent(text, mode)
    if (!unmounted) {
      ElMessage.success(mode === 'plain' ? '已复制纯文本' : '已复制富文本，粘贴效果取决于目标软件')
    }
  } catch (err) {
    if (!unmounted) ElMessage.error(userFacingError(err, '复制失败，请检查剪贴板权限'))
  } finally {
    copyingPaste.value = false
  }
}

async function copyMarkdownFile(item) {
  if (!item?.path || copyingId.value != null) return
  copyingId.value = item.id
  try {
    const res = await tauriCallSafe('read_markdown_for_copy', {
      input: item.path,
      inputEncoding: inputEncoding.value,
    })
    if (!res.ok) {
      if (!unmounted) ElMessage.error(userFacingError(res.error, '读取 Markdown 文件失败，请检查文件编码'))
      return
    }
    const text = String(res.data || '')
    if (!text.trim()) {
      if (!unmounted) ElMessage.warning('这个 Markdown 文件没有可复制的内容')
      return
    }
    await copyMarkdownContent(text, 'rich')
    if (!unmounted) {
      ElMessage.success('已复制富文本与纯文本，粘贴格式由目标软件决定')
    }
  } catch (err) {
    if (!unmounted) ElMessage.error(userFacingError(err, '复制失败，请检查文件编码或剪贴板权限'))
  } finally {
    copyingId.value = null
  }
}

function cancelPasteConvert() {
  if (!pasteConverting.value) return
  pasteCancelled.value = true
  if (activePasteOperationId.value) {
    void tauriCallQuiet('cancel_operation', { operationId: activePasteOperationId.value })
  }
}

async function convertPastedText() {
  if (pasteConverting.value || !pasteText.value.trim()) return
  pasteConverting.value = true
  pasteCancelled.value = false
  pasteOutputPath.value = ''
  pasteWarning.value = ''
  pasteProgress.value = '正在转换'
  const operationId = nextOperationId('convert_markdown_text')
  activePasteOperationId.value = operationId
  try {
    const result = await withMinimumDuration(async () => {
      return await convertWithMedia(
        'convert_markdown_text',
        {
          text: pasteText.value,
          format: pasteFormat.value,
          outputDir: pasteOutputDir.value || null,
          fileStem: pasteFileName.value.trim() || null,
          docxStyle: pasteFormat.value === 'docx' ? docxStyle.value : null,
          operationId,
        },
        (current, total, done) => {
          if (pasteCancelled.value) throw new Error('操作已取消')
          pasteProgress.value =
            !done && total > 0 && current > 0 ? `正在渲染公式与图表 ${current}/${total}` : '正在排版生成…'
        },
      )
    }, 700)
    if (unmounted) return
    if (result.ok) {
      pasteOutputPath.value = String(result.data?.output_path || '')
      pasteWarning.value = String(result.data?.warning || '')
      if (pasteCancelled.value) {
        ElMessage.warning(`文件在取消前已生成：${pasteOutputPath.value}`)
      } else {
        ElMessage.success(`转换完成：${pasteOutputPath.value}`)
      }
    } else if (pasteCancelled.value || /操作已取消/.test(userFacingError(result.error, ''))) {
      ElMessage.info('已取消文本转换')
    } else {
      ElMessage.error(userFacingError(result.error, '转换失败'))
    }
  } finally {
    activePasteOperationId.value = ''
    pasteConverting.value = false
    pasteCancelled.value = false
  }
}

async function openPasteOutput() {
  if (pasteOutputPath.value) await openPathWithFeedback(pasteOutputPath.value, '无法打开输出文件')
}

async function openPasteOutputDir() {
  if (pasteOutputPath.value) await openPathWithFeedback(parentDir(pasteOutputPath.value), '无法打开目标文件夹')
}

async function openOutput(item) {
  if (item?.outputPath) await openPathWithFeedback(item.outputPath, '无法打开输出文件')
}

async function openOutputDir(item) {
  if (item?.outputPath) await openPathWithFeedback(parentDir(item.outputPath), '无法打开目标文件夹')
}

async function handleDroppedPaths(paths) {
  const accepted = [...new Set((paths || []).filter(isConvertiblePath))]
  if (!accepted.length) {
    ElMessage.warning('请拖入 Markdown、Office、HTML 或 PDF 文件；PDF 仅提取已有文本层。')
    return
  }
  if (accepted.length < (paths || []).length) ElMessage.warning('已忽略不支持的文件')
  await loadFiles(accepted)
}

useWindowFileDrop({
  onEnter: () => {
    dragging.value = true
  },
  onLeave: () => {
    dragging.value = false
  },
  onDrop: handleDroppedPaths,
})

const incomingReady = ref(false)
const incoming = useIncomingFiles(
  'markdown-convert',
  async ({ paths }) => {
    await loadFiles(paths)
    return paths.every((path) => files.value.some((file) => file.path === path))
  },
  { ready: () => incomingReady.value, busy: () => converting.value || pasteConverting.value },
)
function handleGlobalCancelRequest() {
  cancelPasteConvert()
}

onMounted(() => {
  if (typeof window !== 'undefined') {
    window.addEventListener('docsy-cancel-requested', handleGlobalCancelRequest)
  }
  void preference.start().finally(() => {
    incomingReady.value = true
  })
})
onDeactivated(() => {
  stopConvertResize?.()
  triggerQueueCelebration.cancel?.()
})
onBeforeUnmount(() => {
  unmounted = true
  if (typeof window !== 'undefined') {
    window.removeEventListener('docsy-cancel-requested', handleGlobalCancelRequest)
  }
  stopQueue()
  cancelPasteConvert()
  stopConvertResize?.()
  triggerQueueCelebration.cancel?.()
  void preference.stop()
})

defineExpose({
  files,
  converting,
  queueCelebrating,
  summary,
  hasPendingFiles,
  fileOfficeFormat,
  docxStyle,
  pdfStartPage,
  pdfEndPage,
  pasteText,
  pasteViewMode,
  pastePreviewHtml,
  pasteOutputDir,
  pasteOutputPath,
  pasteConverting,
  loadFiles,
  runQueue,
  stopQueue,
  clearFiles,
  removeFile,
  openOutputDir,
  openPasteOutput,
  convertPastedText,
  cancelPasteConvert,
  copyMarkdownFile,
  copyPastedMarkdown,
  handlePastePreviewClick,
})
</script>

<style scoped>
.markdown-convert-view {
  position: relative;
  height: 100%;
  min-height: 0;
}

/* ── Main Two-Column Workspace ── */
.convert-workspace {
  display: grid;
  grid-template-columns: minmax(320px, 1.08fr) 14px minmax(320px, 0.92fr);
  gap: 0;
  flex: 1 1 0;
  min-height: 0;
  height: 100%;
}
.file-panel {
  min-height: 0;
}

.convert-workspace.is-resizing {
  cursor: col-resize !important;
  user-select: none !important;
}

.convert-workspace.is-resizing * {
  pointer-events: none !important;
  user-select: none !important;
}

.convert-workspace.is-resizing .convert-resizer {
  pointer-events: auto !important;
}

/* ── Conversion Panel Shell ── */
.conversion-panel {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  padding: clamp(14px, 2.5dvh, 18px);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
  box-shadow: var(--docsy-shadow-panel);
  overflow: auto;
}

/* ── Panel Header Row ── */
.panel-header-row {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 8px;
}

.title-group {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.title-with-badge {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.title-with-badge h3 {
  margin: 0;
  color: var(--docsy-text-strong);
  font-size: 15px;
  font-weight: 700;
  letter-spacing: -0.2px;
}

.direction-badge {
  display: inline-flex;
  align-items: center;
  padding: 1.5px 7px;
  border-radius: var(--docsy-radius);
  font-size: 11px;
  font-weight: 600;
  background: color-mix(in srgb, var(--docsy-primary) 10%, transparent);
  color: var(--docsy-primary);
  border: 1px solid color-mix(in srgb, var(--docsy-primary) 20%, transparent);
}

.char-count-badge {
  padding: 1px 6px;
  border-radius: var(--docsy-radius);
  font-size: 11px;
  font-family: var(--docsy-font-mono, monospace);
  color: var(--docsy-text-muted);
  background: var(--docsy-surface-muted);
}

.panel-desc {
  margin: 0;
  color: var(--docsy-text-muted);
  font-size: 12px;
  line-height: 1.45;
}

.paste-header-actions {
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
  gap: 8px;
}

.clear-text-btn {
  font-size: 12px;
  color: var(--docsy-text-muted);
  padding: 0;
}

.clear-text-btn:hover {
  color: var(--el-color-danger);
}

/* ── Format & Settings Toolbar ── */
.format-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 12px;
  padding: 6px 8px;
  margin-bottom: 10px;
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
}

.format-toolbar.compact {
  padding: 6px 8px;
  margin-bottom: 8px;
}

.format-group,
.style-group {
  display: flex;
  align-items: center;
  gap: 8px;
}

.field-label {
  font-size: 12px;
  font-weight: 500;
  color: var(--docsy-text-muted);
  white-space: nowrap;
}

.style-select {
  width: 196px;
}

.style-option {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.style-swatches {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex-shrink: 0;
}

.style-swatch {
  width: 8px;
  height: 8px;
  border-radius: 999px;
  border: 1px solid rgba(0, 0, 0, 0.14);
}

.style-option-label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.style-font-tag {
  flex-shrink: 0;
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--docsy-surface-muted);
  color: var(--docsy-text-muted);
  font-size: 11px;
  line-height: 1.4;
}

.feature-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px 8px;
  border-radius: var(--docsy-radius);
  font-size: 11.5px;
  color: var(--docsy-text-muted);
  background: var(--docsy-surface-elevated);
  border: 1px solid var(--docsy-border-subtle);
  cursor: help;
  line-height: 1.4;
  transition:
    color 0.2s ease,
    border-color 0.2s ease;
}

.feature-pill:hover {
  color: var(--docsy-primary);
  border-color: color-mix(in srgb, var(--docsy-primary) 30%, transparent);
}

/* ── PDF Convert Note ── */
.pdf-convert-note {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 12px;
  padding: 7px 10px;
  margin-bottom: 10px;
  border-radius: var(--docsy-radius);
  background: color-mix(in srgb, var(--docsy-primary) 6%, transparent);
  border-left: 3px solid var(--docsy-primary);
  font-size: 12px;
  color: var(--docsy-text-muted);
}

.pdf-note-title {
  font-weight: 600;
  color: var(--docsy-text-strong);
}

.pdf-page-range {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.pdf-page-range .el-input-number {
  width: 90px;
}

.option-sep {
  font-size: 12px;
  color: var(--docsy-text-muted);
}

/* ── File Queue Panel in Left Column ── */
.queue-scene-banner {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 12px;
  margin-bottom: 10px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: color-mix(in srgb, var(--docsy-primary-soft) 72%, var(--docsy-surface-elevated));
}

.queue-scene-banner.is-celebrating {
  border-color: color-mix(in srgb, var(--docsy-primary) 34%, var(--docsy-border-subtle));
  background: var(--docsy-primary-soft);
}

.queue-scene-copy {
  display: flex;
  min-width: 0;
  flex: 1;
  flex-direction: column;
  gap: 2px;
}

.queue-scene-copy strong {
  color: var(--docsy-primary);
  font-size: 12.5px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.queue-scene-copy span {
  color: var(--docsy-text-muted);
  font-size: 11px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.file-panel > :deep(.file-queue-panel) {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.file-panel > :deep(.file-queue-panel:has(.md-convert-scene)) {
  min-height: 260px;
}

/* ── Left Panel Bottom Footer Bar ── */
.panel-bottom-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-top: 10px;
  padding-top: 8px;
  border-top: 1px solid var(--docsy-border-subtle);
}

.encoding-compact-setting {
  display: flex;
  align-items: center;
  gap: 8px;
}

.compact-label {
  font-size: 11.5px;
  color: var(--docsy-text-muted);
  white-space: nowrap;
}

.encoding-compact-select {
  width: 175px;
}

.encoding-subtle-hint {
  font-size: 11px;
  color: var(--docsy-text-muted);
  opacity: 0.8;
}

.summary-badge {
  font-size: 12px;
  font-weight: 500;
  color: var(--docsy-primary);
  background: color-mix(in srgb, var(--docsy-primary) 8%, transparent);
  padding: 3px 8px;
  border-radius: var(--docsy-radius);
}

.queue-warning {
  flex-basis: 100%;
  color: var(--el-color-warning-dark-2);
  font-size: 11px;
  line-height: 1.45;
}

/* ── Center Resizer Divider ── */
.convert-resizer {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 14px;
  cursor: col-resize;
  user-select: none;
  touch-action: none;
  position: relative;
  z-index: 5;
  transition: background 0.2s ease;
}

.convert-resizer:hover,
.convert-resizer.is-resizing {
  background: color-mix(in srgb, var(--docsy-primary) 6%, transparent);
}

.resizer-thumb {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 3px;
  width: 6px;
  height: 38px;
  border-radius: 999px;
  background: var(--docsy-border-strong);
  transition: all 0.2s cubic-bezier(0.16, 1, 0.3, 1);
}

.grip-dot {
  width: 2px;
  height: 2px;
  border-radius: 50%;
  background: var(--docsy-surface-elevated);
}

.convert-resizer:hover .resizer-thumb,
.convert-resizer.is-resizing .resizer-thumb {
  width: 8px;
  height: 48px;
  background: var(--docsy-primary);
  box-shadow: 0 0 10px color-mix(in srgb, var(--docsy-primary) 40%, transparent);
}

/* ── Right Panel: Paste Markdown ── */
.paste-panel {
  display: flex;
  flex-direction: column;
}

.paste-editor-wrapper {
  position: relative;
  display: flex;
  flex: 1;
  min-height: 120px;
}

.paste-editor-wrapper :deep(.el-textarea) {
  display: flex;
  flex: 1;
  height: 100%;
}

.paste-editor-wrapper :deep(.el-textarea__inner) {
  flex: 1;
  height: 100% !important;
  min-height: 120px;
  resize: none;
  font-family: var(--docsy-font-mono, monospace), system-ui;
  font-size: 13px;
  line-height: 1.6;
  padding: 12px 14px;
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface);
  border-color: var(--docsy-border-subtle);
  transition:
    border-color 0.2s ease,
    box-shadow 0.2s ease;
}

.paste-editor-wrapper :deep(.el-textarea__inner:focus) {
  border-color: var(--docsy-primary);
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--docsy-primary) 16%, transparent);
}

.paste-preview-pane {
  flex: 1;
  min-height: 120px;
  padding: 12px 14px;
  overflow: auto;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface);
}

.paste-preview-empty {
  margin: 24px 0;
  color: var(--docsy-text-muted);
  font-size: 13px;
  text-align: center;
}

.paste-output-dir-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 4px 8px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface);
  font-size: 12px;
}

.paste-output-dir-path {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: var(--docsy-text);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.paste-footer-controls {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-top: 10px;
}

.paste-action-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.paste-action-row > :deep(.el-button + .el-button) {
  margin-left: 0;
}

.file-name-input {
  flex: 1 1 160px;
}

.dropdown-item-meta {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 2px 0;
}

.dropdown-item-meta strong {
  font-size: 13px;
  color: var(--docsy-text-strong);
}

.dropdown-item-meta small {
  font-size: 11px;
  color: var(--docsy-text-muted);
}

.clipboard-explanation {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 11px;
  color: var(--docsy-text-muted);
  line-height: 1.4;
}

.clip-tag {
  font-size: 10px;
  font-weight: 600;
  padding: 1px 5px;
  border-radius: 3px;
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
  color: var(--docsy-primary);
  white-space: nowrap;
}

.paste-output-card {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 12px;
  border-radius: var(--docsy-radius);
  background: color-mix(in srgb, var(--docsy-primary) 8%, transparent);
  border: 1px solid color-mix(in srgb, var(--docsy-primary) 20%, transparent);
  font-size: 12px;
}

.paste-output-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  flex: 0 0 auto;
}

.paste-output-actions > :deep(.el-button + .el-button) {
  margin-left: 0;
}

.output-path {
  flex: 1 1 180px;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--docsy-text-strong);
}

/* ── Full Window Drop Overlay ── */
.document-drop-overlay {
  position: absolute;
  z-index: 50;
  display: grid;
  inset: 12px;
  pointer-events: none;
  border: 2px dashed var(--docsy-primary);
  border-radius: var(--docsy-radius);
  background: color-mix(in srgb, var(--docsy-surface) 90%, transparent);
  place-items: center;
}

.document-drop-message {
  padding: 12px 24px;
  color: var(--docsy-primary);
  border-radius: var(--docsy-radius);
  background: var(--docsy-primary-soft);
  font-size: 14px;
  font-weight: 600;
  box-shadow: 0 4px 16px rgba(0, 0, 0, 0.08);
}

/* ── Responsive Stacking ── */
@media (max-width: 960px) {
  .convert-workspace {
    grid-template-columns: 1fr !important;
    gap: 14px;
    flex: 0 0 auto;
    height: auto;
  }
  .conversion-panel {
    min-height: 440px;
  }

  .convert-resizer {
    display: none;
  }
}
</style>
