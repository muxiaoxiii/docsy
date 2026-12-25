<template>
  <ToolWorkspaceShell title="视频抽帧" description="从视频中按频率或间隔提取帧图片">
    <template #header-actions>
      <el-button v-if="extracting" type="danger" plain @click="cancelExtraction">取消抽帧</el-button>
      <el-button
        v-if="videoPath || resultImages.length"
        :disabled="extracting || analyzingSelection"
        @click="selectFile"
        >{{ videoPath ? '更换视频' : '选择视频' }}</el-button
      >
      <el-button
        type="primary"
        :loading="extracting"
        :disabled="
          analyzingSelection ||
          !videoPath ||
          !ffmpegStatus.available ||
          (settings.timestamp.enabled && !ffmpegStatus.has_drawtext)
        "
        @click="extractFrames"
        >开始抽帧</el-button
      >
    </template>
    <div
      ref="extractLayoutRef"
      class="extract-layout"
      :class="{ 'settings-collapsed': settingsCollapsed }"
      :style="extractLayoutStyle"
    >
      <!-- Left: Settings -->
      <div class="extract-settings">
        <!-- FFmpeg Status -->
        <div class="section-block">
          <div class="section-title">FFmpeg 状态</div>
          <div v-if="!hasDesktopRuntime()" class="status-row">请在桌面版检测 FFmpeg</div>
          <div
            v-else-if="ffmpegLoading"
            v-loading="true"
            element-loading-text="检测中..."
            class="status-row status-loading"
          ></div>
          <div v-else-if="ffmpegStatus.available" class="status-row status-ok">
            <el-icon><CircleCheckFilled /></el-icon>
            <span>可用</span>
            <el-tag v-if="ffmpegStatus.version" size="small" type="info" :title="ffmpegStatus.version">
              FFmpeg {{ shortFfmpegVersion(ffmpegStatus.version) }}
            </el-tag>
            <el-tag size="small" :type="ffmpegStatus.has_drawtext ? 'success' : 'warning'">
              {{ ffmpegStatus.has_drawtext ? 'drawtext 可用' : 'drawtext 不可用' }}
            </el-tag>
            <el-button
              v-if="isMac && !ffmpegStatus.has_drawtext"
              size="small"
              :loading="installing"
              :disabled="installing || extracting || analyzingSelection"
              @click="installFfmpeg"
              >安装完整 FFmpeg</el-button
            >
          </div>
          <div v-else class="status-row status-warn">
            <el-icon><WarningFilled /></el-icon>
            <span>未找到 ffmpeg</span>
            <el-button
              size="small"
              type="primary"
              :loading="installing"
              :disabled="installing || extracting || analyzingSelection"
              @click="installFfmpeg"
            >
              {{ isMac ? '终端安装 (Homebrew)' : '下载安装到 Docsy' }}
            </el-button>
            <el-button size="small" @click="openFfmpegDownload"> 下载页 </el-button>
          </div>
          <el-button
            size="small"
            text
            :loading="ffmpegLoading"
            :disabled="extracting || analyzingSelection"
            @click="checkFfmpeg"
            >重新检测</el-button
          >
        </div>

        <!-- File Selection -->
        <div class="section-block">
          <div class="section-title">选择视频</div>
          <div
            class="drop-zone"
            :class="{ 'drop-zone-active': dragging }"
            role="button"
            :tabindex="extracting || analyzingSelection ? -1 : 0"
            :aria-disabled="extracting || analyzingSelection"
            aria-label="选择视频文件"
            @keydown.enter.self.prevent="selectFile"
            @keydown.space.self.prevent="selectFile"
            @click="selectFile"
          >
            <template v-if="videoPath">
              <div class="selected-file">
                <el-icon><VideoCamera /></el-icon>
                <span class="file-name">{{ fileName(videoPath) }}</span>
                <el-button
                  text
                  type="danger"
                  size="small"
                  :disabled="extracting || analyzingSelection"
                  @click.stop="clearVideo"
                  >移除</el-button
                >
              </div>
            </template>
            <template v-else>
              <el-icon class="drop-icon"><UploadFilled /></el-icon>
              <p>拖放视频或已有图片文件夹到此处，或点击选择视频</p>
            </template>
          </div>
        </div>

        <!-- Video Info -->
        <div v-if="videoInfo" class="section-block">
          <div class="section-title">视频信息</div>
          <div class="info-grid">
            <div class="info-item">
              <span class="info-label">时长</span>
              <span class="info-value">{{ formatDuration(videoInfo.duration) }}</span>
            </div>
            <div class="info-item">
              <span class="info-label">分辨率</span>
              <span class="info-value">{{ videoInfo.width }} × {{ videoInfo.height }}</span>
            </div>
            <div class="info-item">
              <span class="info-label">帧率</span>
              <span class="info-value">{{ videoInfo.fps?.toFixed(2) }} fps</span>
            </div>
            <div class="info-item">
              <span class="info-label">编码</span>
              <span class="info-value">{{ videoInfo.codec }}</span>
            </div>
            <div class="info-item">
              <span class="info-label">大小</span>
              <span class="info-value">{{ formatSize(videoInfo.size) }}</span>
            </div>
          </div>
        </div>

        <!-- Extraction Settings -->
        <div class="section-block">
          <div class="section-title">抽帧设置</div>
          <el-form
            class="compact-options"
            label-width="100px"
            size="small"
            :disabled="extracting || analyzingSelection"
          >
            <el-form-item>
              <template #label
                ><span class="form-label-help"
                  >输出文件夹<HelpTooltip content="未选择输出文件夹时，默认保存到视频所在文件夹。" /></span
              ></template>
              <div class="path-picker output-path-control">
                <el-input
                  :model-value="settings.outputDir"
                  readonly
                  placeholder="默认：视频所在文件夹"
                  :title="settings.outputDir || '视频所在文件夹'"
                  aria-label="输出文件夹路径"
                />
                <el-button @click="selectOutputDir">选择</el-button>
                <el-button v-if="settings.outputDir" text type="danger" @click="settings.outputDir = ''"
                  >清除</el-button
                >
              </div>
            </el-form-item>

            <el-form-item label="文件名前缀">
              <el-input
                v-model="settings.filenamePrefix"
                placeholder="留空则使用视频名，输出为 视频名_时间_frame_序号"
              />
            </el-form-item>

            <el-form-item label="抽帧模式">
              <el-radio-group v-model="settings.mode">
                <el-radio value="fps">按频率</el-radio>
                <el-radio value="interval">按间隔</el-radio>
              </el-radio-group>
            </el-form-item>

            <el-form-item v-if="settings.mode === 'fps'" label="帧/秒">
              <el-input-number v-model="settings.fps" :min="0.1" :max="60" :step="0.5" :precision="1" />
            </el-form-item>

            <el-form-item v-else label="间隔(秒)">
              <el-input-number v-model="settings.interval" :min="0.1" :max="3600" :step="1" :precision="1" />
            </el-form-item>

            <el-form-item>
              <template #label
                ><span class="form-label-help"
                  >时间范围<HelpTooltip content="留空则处理全片；可输入时:分:秒，也可直接输入秒数。" /></span
              ></template>
              <div class="time-range-inputs">
                <el-input v-model="settings.startTime" placeholder="开始，如 01:30:00" clearable />
                <span>至</span>
                <el-input v-model="settings.endTime" placeholder="结束，如 01:35:00" clearable />
                <el-button
                  v-if="videoInfo?.duration > 0"
                  link
                  type="primary"
                  size="small"
                  :disabled="extracting || analyzingSelection"
                  @click="fillVideoEndTime"
                  >填入片尾</el-button
                >
              </div>
              <div v-if="!extractionEstimate.valid" class="time-range-hint is-error">
                {{ extractionEstimate.error }}
              </div>
              <div
                v-else-if="extractionEstimate.estimatedFrames != null"
                class="time-range-hint"
                :class="{ 'is-warn': extractionEstimate.estimatedFrames > 500 }"
              >
                预计抽取约 {{ extractionEstimate.estimatedFrames }} 帧<template
                  v-if="extractionEstimate.estimatedFrames > 500"
                  >（帧数较多，建议调低抽帧频率或缩短时间段）</template
                >
              </div>
            </el-form-item>

            <el-form-item label="输出格式">
              <el-select v-model="settings.format">
                <el-option label="JPG" value="jpg" />
                <el-option label="PNG" value="png" />
              </el-select>
            </el-form-item>

            <el-form-item label="质量">
              <el-slider v-model="settings.quality" :min="1" :max="100" :step="1" show-input />
            </el-form-item>

            <el-form-item label="时间戳水印">
              <el-switch v-model="settings.timestamp.enabled" />
            </el-form-item>

            <template v-if="settings.timestamp.enabled">
              <el-alert
                v-if="!ffmpegStatus.has_drawtext"
                type="warning"
                :closable="false"
                show-icon
                title="当前 FFmpeg 不支持时间戳水印"
                description="请关闭水印，或安装支持 drawtext 的 FFmpeg 后重试。"
              />
              <el-form-item label="水印位置">
                <el-select v-model="settings.timestamp.position">
                  <el-option label="左上角" value="top-left" />
                  <el-option label="右上角" value="top-right" />
                  <el-option label="左下角" value="bottom-left" />
                  <el-option label="右下角" value="bottom-right" />
                </el-select>
              </el-form-item>

              <el-form-item label="水印颜色">
                <el-select v-model="settings.timestamp.color">
                  <el-option label="白色" value="white" />
                  <el-option label="红色" value="red" />
                  <el-option label="黄色" value="yellow" />
                  <el-option label="绿色" value="green" />
                  <el-option label="黑色" value="black" />
                </el-select>
              </el-form-item>
            </template>
          </el-form>
        </div>

        <div class="section-block">
          <div class="section-title">智能筛选</div>
          <el-form
            class="compact-options"
            label-width="100px"
            size="small"
            :disabled="extracting || analyzingSelection"
          >
            <el-form-item label="完成后分析">
              <el-switch v-model="analysisSettings.autoAnalyze" />
            </el-form-item>
            <el-form-item label="目标重合">
              <div class="overlap-targets">
                <el-input-number
                  v-model="analysisSettings.overlapMinPercent"
                  :min="2"
                  :max="30"
                  :step="1"
                  controls-position="right"
                />
                <span>至</span>
                <el-input-number
                  v-model="analysisSettings.overlapMaxPercent"
                  :min="2"
                  :max="30"
                  :step="1"
                  controls-position="right"
                />
                <span>%</span>
              </div>
            </el-form-item>
            <el-form-item label="重复判定">
              <el-slider v-model="analysisSettings.duplicatePercent" :min="90" :max="99" :step="1" show-input />
            </el-form-item>
          </el-form>
          <div class="engine-note">
            内置轻量引擎综合颜色、结构、位移、局部变化与清晰度，不依赖 OCR；原图片不会被删除。
          </div>
        </div>
      </div>

      <div
        v-if="!settingsCollapsed"
        class="extract-resizer"
        role="separator"
        aria-label="调整抽帧设置与结果区域宽度"
        aria-orientation="vertical"
        @pointerdown="startSettingsResize"
      />

      <!-- Right: Results -->
      <div class="extract-results">
        <div class="results-header">
          <span>抽帧结果</span>
          <span v-if="resultImages.length" class="results-count">
            共 {{ resultImages.length }} 帧
            <template v-if="extractResult"> · {{ formatDuration(extractResult.elapsed / 1000) }}</template>
          </span>
          <span class="results-header-spacer"></span>
          <el-tag v-if="algorithmVersion" size="small" type="info">
            {{ algorithmVersion.includes('opencv') ? '本地多信号 + OpenCV 增强' : '本地多信号引擎' }}
          </el-tag>
          <el-button v-if="sourceDirectory" size="small" text type="primary" @click="openResultDirectory">
            打开文件夹
          </el-button>
          <el-button
            v-if="resultImages.length || settingsCollapsed"
            size="small"
            text
            :aria-expanded="!settingsCollapsed"
            @click="settingsCollapsed = !settingsCollapsed"
          >
            {{ settingsCollapsed ? '显示抽帧设置' : '收起抽帧设置' }}
          </el-button>
          <el-button
            class="import-results-action"
            size="small"
            :type="resultImages.length ? undefined : 'primary'"
            :plain="!resultImages.length"
            :disabled="extracting || analyzingSelection"
            @click="selectExistingResultDirectory"
            >导入已有图片文件夹</el-button
          >
          <ClearFileListButton
            v-if="resultImages.length"
            :disabled="extracting || analyzingSelection"
            @clear="clearFrameResults"
          />
        </div>

        <WorkspaceEmptyState
          v-if="extracting"
          class="result-empty-state"
          scene="video-extract"
          state="loading"
          :icon-url="videoFramesIconUrl"
          title="正在抽帧"
          description="Doclet 正在扫描视频时间轴并截取高清快照，完成后会在这里集中展示。"
        />

        <FrameSelectionWorkbench
          v-else-if="resultImages.length > 0"
          class="results-preview"
          :items="resultImages"
          :analyzing="analyzingSelection"
          :analyzed="Boolean(algorithmVersion)"
          :analysis-progress="analysisProgressText"
          :can-undo="decisionHistory.length > 0"
          :can-redo="redoHistory.length > 0"
          @update-decision="updateFrameDecision"
          @reorder="reorderResultImages"
          @undo="undoLastAction"
          @redo="redoLastAction"
          @run-analysis="runFrameAnalysis"
          @accept-suggestions="acceptSuggestions"
          @reset-decisions="resetUserDecisions"
          @send-to-layout="sendToImageLayout"
        />

        <WorkspaceEmptyState
          v-else
          class="result-empty-state"
          :class="{ 'is-dragging-over': dragging }"
          scene="video-extract"
          :dragging="dragging"
          :icon-url="videoFramesIconUrl"
          :title="extracting ? '正在抽帧' : videoPath ? '已选择视频' : '等待选择视频'"
          :description="frameHint"
        >
          <template #actions>
            <el-button
              type="primary"
              plain
              size="default"
              :disabled="extracting || analyzingSelection"
              @click="selectFile"
            >
              {{ videoPath ? '更换视频' : '选择视频文件' }}
            </el-button>
            <el-button
              v-if="settingsCollapsed"
              size="default"
              :disabled="extracting || analyzingSelection"
              @click="settingsCollapsed = false"
            >
              显示抽帧设置
            </el-button>
          </template>
        </WorkspaceEmptyState>
      </div>
    </div>
  </ToolWorkspaceShell>
</template>

<script setup>
import ClearFileListButton from '../../../shared/components/ClearFileListButton.vue'
import HelpTooltip from '../../../shared/components/HelpTooltip.vue'
import { ref, reactive, computed, onBeforeUnmount, onDeactivated, onActivated, onMounted, watch } from 'vue'
import { useRouter } from 'vue-router'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import { tauriCallQuiet, tauriCallSafe, userFacingError } from '../../../core/tauriBridge.js'
import { commonSourceDirectory } from '../../../core/outputFiles.js'
import { open } from '@tauri-apps/plugin-dialog'
import { hasDesktopRuntime, listenDesktop as listen } from '../../../core/desktopRuntime.js'
import { CircleCheckFilled, WarningFilled, VideoCamera, UploadFilled } from '@element-plus/icons-vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import ToolWorkspaceShell from '../../../shared/components/ToolWorkspaceShell.vue'
import FrameSelectionWorkbench from '../components/FrameSelectionWorkbench.vue'
import WorkspaceEmptyState from '../../../shared/components/WorkspaceEmptyState.vue'
import videoFramesIconUrl from '../../../assets/icons/video-frames.svg?url'
import { moveItem } from '../../../shared/components/reorderableItems.js'
import { fileName, parentDir } from '../../../core/filePath.js'
import { useWindowFileDrop } from '../../../core/composables/useWindowFileDrop.js'
import { useWorkspacePreferences } from '../../../core/composables/useWorkspacePreferences.js'
import { useWorkspaceStore } from '../../../stores/workspace.js'
import { isMac, installToolViaTerminal, openToolDownloadWithGuide } from '../../../core/terminalInstall.js'

const router = useRouter()
const workspaceStore = useWorkspaceStore()
const EXTRACT_OPERATION_ID = 'extract_frames:video-view'
let analyzeOperationSeq = 0
let activeAnalyzeOperationId = ''

const ffmpegLoading = ref(false)
const ffmpegStatus = reactive({ available: false, path: null, version: null, has_drawtext: false })
const installing = ref(false)

const dragging = ref(false)
const videoPath = ref('')
const videoInfo = ref(null)

const settings = reactive({
  outputDir: '',
  filenamePrefix: '',
  mode: 'fps',
  fps: 1.0,
  interval: 1.0,
  startTime: '',
  endTime: '',
  format: 'jpg',
  quality: 90,
  timestamp: {
    enabled: false,
    position: 'top-left',
    color: 'white',
  },
})
const analysisSettings = reactive({
  autoAnalyze: true,
  duplicatePercent: 97,
  scenePercent: 55,
  overlapMinPercent: 5,
  overlapMaxPercent: 10,
})
const settingsCollapsed = ref(false)
const settingsPanelWidth = ref(382)
const extractLayoutRef = ref(null)
let stopSettingsResize = null
const extractLayoutStyle = computed(() =>
  settingsCollapsed.value
    ? {}
    : { gridTemplateColumns: `minmax(280px, ${settingsPanelWidth.value}px) 8px minmax(0, 1fr)` },
)
function stripPerVideoSettings(raw) {
  if (!raw || typeof raw !== 'object') return raw
  if (!raw.settings || typeof raw.settings !== 'object') return raw
  const { startTime: _st, endTime: _et, filenamePrefix: _fp, outputDir: _od, ...reusable } = raw.settings
  return { ...raw, settings: reusable }
}
const preference = useWorkspacePreferences(
  'video-extract.workspace',
  {
    settings,
    analysisSettings,
    settingsPanelWidth,
  },
  {
    migrate: stripPerVideoSettings,
    serialize: stripPerVideoSettings,
  },
)

function clampSettingsPanelWidth(value) {
  return Math.min(520, Math.max(280, Number(value) || 382))
}

function startSettingsResize(event) {
  if (event.button !== 0 || !extractLayoutRef.value) return
  event.preventDefault()
  const rect = extractLayoutRef.value.getBoundingClientRect()
  const update = (pointerEvent) => {
    settingsPanelWidth.value = clampSettingsPanelWidth(pointerEvent.clientX - rect.left)
  }
  const finish = () => {
    window.removeEventListener('pointermove', update)
    window.removeEventListener('pointerup', finish)
    window.removeEventListener('pointercancel', finish)
    stopSettingsResize = null
  }
  stopSettingsResize?.()
  stopSettingsResize = finish
  window.addEventListener('pointermove', update)
  window.addEventListener('pointerup', finish, { once: true })
  window.addEventListener('pointercancel', finish, { once: true })
  update(event)
}

const extracting = ref(false)
const analyzingSelection = ref(false)
const analysisProgressText = ref('')
const extractResult = ref(null)
const resultImages = ref([])
const algorithmVersion = ref('')
const sourceDirectory = ref('')
const mediaSessionId = ref(null)
const MAX_DECISION_HISTORY = 100
const decisionHistory = ref([])
const redoHistory = ref([])
let mediaSaveTimer = null
let dynamicAnalysisTimer = null
let analysisRerunRequested = false
let analysisRequestSequence = 0
let mediaReadyToSave = false
let mediaSourceRevision = 0
let mediaSaveInFlight = null
let mediaSaveQueued = false
let ffmpegInstallTimer = null
let unlistenAnalysisProgress = null
let unmounted = false
const VIDEO_EXTENSION_LIST = [
  'mp4',
  'mov',
  'm4v',
  'mkv',
  'avi',
  'wmv',
  'flv',
  'webm',
  'ts',
  'mts',
  'm2ts',
  'mpeg',
  'mpg',
  '3gp',
  'ogv',
  'rmvb',
]
const VIDEO_EXTENSIONS = new Set(VIDEO_EXTENSION_LIST)
const IMAGE_EXTENSIONS = new Set(['jpg', 'jpeg', 'png', 'webp', 'bmp'])

function shortFfmpegVersion(value) {
  const text = String(value || '').trim()
  const version = text.match(/ffmpeg\s+version\s+(\d+(?:\.\d+){1,3})/i)
  if (version) return version[1]
  return text.replace(/^ffmpeg\s+version\s+/i, '').split(/\s+/)[0] || '可用'
}

async function checkFfmpeg() {
  if (ffmpegLoading.value || extracting.value || analyzingSelection.value) return
  ffmpegLoading.value = true
  const res = await tauriCallSafe('check_ffmpeg')
  if (res.ok) {
    Object.assign(ffmpegStatus, res.data)
  }
  ffmpegLoading.value = false
}

async function installFfmpeg() {
  if (installing.value) return
  if (isMac) {
    installing.value = true
    const ok = await installToolViaTerminal('ffmpeg', 'FFmpeg')
    if (!ok || unmounted) {
      installing.value = false
      return
    }
    if (ffmpegInstallTimer) clearTimeout(ffmpegInstallTimer)
    let checks = 0
    const poll = async () => {
      if (unmounted) {
        ffmpegInstallTimer = null
        installing.value = false
        return
      }
      checks += 1
      const res = await tauriCallQuiet('check_ffmpeg')
      if (unmounted) {
        ffmpegInstallTimer = null
        installing.value = false
        return
      }
      if (res.ok) Object.assign(ffmpegStatus, res.data)
      if ((ffmpegStatus.available && ffmpegStatus.has_drawtext) || checks >= 150) {
        ffmpegInstallTimer = null
        installing.value = false
        return
      }
      ffmpegInstallTimer = setTimeout(poll, 2000)
    }
    ffmpegInstallTimer = setTimeout(poll, 2000)
    return
  }
  installing.value = true
  try {
    const res = await tauriCallSafe('install_external_tool', { toolName: 'ffmpeg' })
    if (res.ok) {
      ElMessage.success(res.data)
      await checkFfmpeg()
    } else {
      ElMessage.error(userFacingError(res.error, '安装失败'))
    }
  } finally {
    installing.value = false
  }
}

async function openFfmpegDownload() {
  await openToolDownloadWithGuide('ffmpeg')
}

async function selectFile() {
  if (extracting.value || analyzingSelection.value) return
  try {
    const file = await open({
      title: '选择视频文件',
      multiple: false,
      filters: [{ name: '视频文件', extensions: VIDEO_EXTENSION_LIST }],
    })
    const path = normalizeSelectedPath(file)
    if (path) await loadVideo(path)
  } catch (error) {
    ElMessage.error(userFacingError(error, '无法打开视频文件'))
  }
}

async function selectOutputDir() {
  try {
    const selected = await open({
      title: '选择抽帧图片输出文件夹（仅选择文件夹）',
      directory: true,
    })
    if (selected) {
      settings.outputDir = normalizeSelectedPath(selected)
    }
  } catch (error) {
    ElMessage.error(userFacingError(error, '无法打开输出文件夹选择器'))
  }
}

async function handleDroppedPaths(paths) {
  const candidates = Array.isArray(paths) ? paths.filter(Boolean) : []
  if (!candidates.length) return
  if (extracting.value || analyzingSelection.value) {
    ElMessage.warning('请等待当前抽帧或分析结束后再导入')
    return
  }
  const videos = candidates.filter(isVideoPath)
  if (videos.length) {
    if (videos.length > 1) {
      ElMessage.info(`一次仅支持处理一个视频，已载入「${fileName(videos[0])}」并忽略其余 ${videos.length - 1} 个视频`)
    }
    await loadVideo(videos[0])
    return
  }
  const images = [...new Set(candidates.filter(isImagePath))]
  if (images.length) {
    extractResult.value = null
    await initializeResultImages(images, commonSourceDirectory(images) || parentDir(images[0]))
    return
  }
  for (const candidate of candidates) {
    const res = await tauriCallQuiet('list_output_frames', { dir: candidate })
    if (res?.ok && Array.isArray(res.data)) {
      if (!res.data.length) {
        ElMessage.warning(
          '该文件夹中没有找到可用的图片（支持 JPG / PNG / WebP / BMP）。如需处理视频，请直接拖入视频文件或点击「选择视频」。',
        )
        return
      }
      extractResult.value = null
      await initializeResultImages(res.data, candidate)
      return
    }
  }
  ElMessage.warning('拖入的内容中没有支持的视频、图片或图片文件夹')
}

async function loadVideo(path) {
  if (extracting.value || analyzingSelection.value) {
    ElMessage.warning('请等待当前抽帧或分析结束后再切换视频')
    return
  }
  const switchingVideo = Boolean(videoPath.value && videoPath.value !== path)
  settingsCollapsed.value = false
  if (switchingVideo) {
    settings.startTime = ''
    settings.endTime = ''
    settings.filenamePrefix = ''
  }
  videoPath.value = path
  if (mediaSaveTimer) window.clearTimeout(mediaSaveTimer)
  if (dynamicAnalysisTimer) window.clearTimeout(dynamicAnalysisTimer)
  mediaSaveTimer = null
  dynamicAnalysisTimer = null
  analysisRerunRequested = false
  mediaSaveQueued = false
  analysisRequestSequence += 1
  clearFrameDraftSafely()
  mediaSourceRevision += 1
  videoInfo.value = null
  extractResult.value = null
  resultImages.value = []
  algorithmVersion.value = ''
  analysisProgressText.value = ''
  decisionHistory.value = []
  redoHistory.value = []
  sourceDirectory.value = ''
  mediaSessionId.value = null
  mediaReadyToSave = false

  const res = await tauriCallSafe('probe_video', { path })
  if (unmounted || videoPath.value !== path) return
  if (res.ok) {
    videoInfo.value = res.data
  } else {
    ElMessage.error(userFacingError(res.error, '无法读取视频信息，请确认文件是有效的视频格式'))
  }
}

function clearFrameResults() {
  if (extracting.value || analyzingSelection.value) return
  settingsCollapsed.value = false
  mediaSourceRevision += 1
  analysisRequestSequence += 1
  if (mediaSaveTimer) window.clearTimeout(mediaSaveTimer)
  if (dynamicAnalysisTimer) window.clearTimeout(dynamicAnalysisTimer)
  mediaSaveTimer = null
  dynamicAnalysisTimer = null
  analysisRerunRequested = false
  mediaReadyToSave = false
  mediaSaveQueued = false
  clearFrameDraftSafely()
  resultImages.value = []
  extractResult.value = null
  algorithmVersion.value = ''
  analysisProgressText.value = ''
  decisionHistory.value = []
  redoHistory.value = []
  sourceDirectory.value = ''
  mediaSessionId.value = null
}

function clearVideo() {
  if (extracting.value || analyzingSelection.value) return
  settingsCollapsed.value = false
  settings.startTime = ''
  settings.endTime = ''
  settings.filenamePrefix = ''
  if (mediaSaveTimer) window.clearTimeout(mediaSaveTimer)
  if (dynamicAnalysisTimer) window.clearTimeout(dynamicAnalysisTimer)
  mediaSaveTimer = null
  dynamicAnalysisTimer = null
  analysisRerunRequested = false
  mediaSaveQueued = false
  analysisRequestSequence += 1
  clearFrameDraftSafely()
  videoPath.value = ''
  mediaSourceRevision += 1
  videoInfo.value = null
  extractResult.value = null
  resultImages.value = []
  algorithmVersion.value = ''
  analysisProgressText.value = ''
  decisionHistory.value = []
  redoHistory.value = []
  sourceDirectory.value = ''
  mediaSessionId.value = null
  mediaReadyToSave = false
}

async function extractFrames() {
  if (!videoPath.value || extracting.value || analyzingSelection.value) return
  if (!extractionEstimate.value.valid) {
    ElMessage.warning(extractionEstimate.value.error)
    return
  }
  if (settings.timestamp.enabled && !ffmpegStatus.has_drawtext) {
    ElMessage.error('当前 FFmpeg 不支持 drawtext。请关闭水印或安装支持 drawtext 的 FFmpeg。')
    return
  }

  extracting.value = true
  if (mediaSaveTimer) window.clearTimeout(mediaSaveTimer)
  if (dynamicAnalysisTimer) window.clearTimeout(dynamicAnalysisTimer)
  mediaSaveTimer = null
  dynamicAnalysisTimer = null
  analysisRerunRequested = false
  mediaSaveQueued = false
  mediaSourceRevision += 1
  clearFrameDraftSafely()
  extractResult.value = null
  resultImages.value = []
  sourceDirectory.value = ''
  mediaSessionId.value = null
  algorithmVersion.value = ''
  analysisProgressText.value = ''
  decisionHistory.value = []
  redoHistory.value = []
  mediaReadyToSave = false

  const args = {
    operation_id: EXTRACT_OPERATION_ID,
    input: videoPath.value,
    output_dir: settings.outputDir,
    filename_prefix: settings.filenamePrefix,
    fps: settings.mode === 'fps' ? settings.fps : 1.0 / settings.interval,
    startTime: settings.startTime,
    endTime: settings.endTime,
    format: settings.format,
    quality: settings.quality,
    timestamp: settings.timestamp.enabled
      ? {
          enabled: true,
          position: settings.timestamp.position,
          color: settings.timestamp.color,
        }
      : null,
  }

  const res = await tauriCallSafe('extract_frames', { args })
  extracting.value = false

  if (res.ok) {
    extractResult.value = res.data
    if (res.data?.cancelled) {
      ElMessage.warning('抽帧已取消')
      if (!Array.isArray(res.data.frames) || !res.data.frames.length) {
        extractResult.value = null
        return
      }
    } else {
      ElMessage.success(`抽帧完成，共 ${res.data.count} 帧`)
    }

    if (Array.isArray(res.data.frames)) {
      await initializeResultImages(res.data.frames, res.data.output_dir)
    } else if (res.data.output_dir) {
      await loadResultImages(res.data.output_dir)
    }
  } else {
    ElMessage.error(userFacingError(res.error, '视频抽帧失败，请确认 FFmpeg 可用且磁盘空间充足'))
  }
}

async function loadResultImages(dir) {
  const res = await tauriCallSafe('list_output_frames', { dir })
  if (res.ok && Array.isArray(res.data)) {
    if (!res.data.length) {
      ElMessage.warning('该文件夹中没有找到可用的图片（支持 JPG / PNG / WebP / BMP）')
      return
    }
    extractResult.value = null
    await initializeResultImages(res.data, dir)
  } else if (!res.ok) {
    ElMessage.error(userFacingError(res.error, '无法读取该图片目录'))
  }
}

async function selectExistingResultDirectory() {
  if (extracting.value || analyzingSelection.value) return
  try {
    const selected = await open({
      title: '选择已抽帧的图片文件夹（仅选择文件夹）',
      directory: true,
      multiple: false,
    })
    if (selected && !extracting.value && !analyzingSelection.value) {
      await loadResultImages(normalizeSelectedPath(selected))
    }
  } catch (error) {
    ElMessage.error(userFacingError(error, '无法打开图片文件夹选择器'))
  }
}

async function openResultDirectory() {
  if (!sourceDirectory.value) return
  await openPathWithFeedback(sourceDirectory.value, '无法打开图片目录')
}

function emptyFrame(path) {
  return {
    path,
    engine_decision: 'review',
    user_decision: null,
    relation: null,
    reason: '尚未运行智能分析',
    compared_to: null,
    confidence: 0,
    similarity: 0,
    overlap_ratio: null,
    shift_x: 0,
    shift_y: 0,
    blur_score: 0,
    change_ratio: 0,
    continuity_risk: false,
    enhanced_by: null,
    opencv_match_ratio: null,
    opencv_inlier_ratio: null,
  }
}

async function initializeResultImages(paths, dir) {
  const revision = ++mediaSourceRevision
  mediaReadyToSave = false
  if (mediaSaveTimer) window.clearTimeout(mediaSaveTimer)
  mediaSaveTimer = null
  clearFrameDraftSafely()
  resultImages.value = [...new Set(paths || [])].map(emptyFrame)
  algorithmVersion.value = ''
  analysisProgressText.value = ''
  decisionHistory.value = []
  redoHistory.value = []
  sourceDirectory.value = dir || parentDir(resultImages.value[0]?.path || '')
  mediaSessionId.value = null
  if (!resultImages.value.length) return
  settingsCollapsed.value = true
  if (mediaSaveInFlight) await mediaSaveInFlight
  if (revision !== mediaSourceRevision) return
  await offerSessionRestore(revision)
  if (revision !== mediaSourceRevision) return
  if (analysisSettings.autoAnalyze) await runFrameAnalysis({ saveAfter: false })
  if (revision !== mediaSourceRevision) return
  mediaReadyToSave = true
  syncFrameDraft()
  scheduleMediaSave()
}

async function runFrameAnalysis(options = {}) {
  if (!resultImages.value.length) return
  if (analyzingSelection.value) {
    analysisRerunRequested = true
    return
  }
  analyzingSelection.value = true
  const requestSequence = ++analysisRequestSequence
  const opId = `analyze_frame_selection:${Date.now()}:${++analyzeOperationSeq}`
  activeAnalyzeOperationId = opId
  const requestedPaths = resultImages.value.map((item) => item.path)
  analysisProgressText.value = options.background
    ? '正在根据人工选择更新后续建议…'
    : `正在准备分析 ${resultImages.value.length} 张图片…`
  const userDecisions = Object.fromEntries(
    resultImages.value
      .filter((item) => item.user_decision === 'keep' || item.user_decision === 'exclude')
      .map((item) => [item.path, item.user_decision]),
  )
  const caller = options.background ? tauriCallQuiet : tauriCallSafe
  let result
  try {
    result = await caller('analyze_frame_selection', {
      args: {
        paths: requestedPaths,
        duplicate_threshold: analysisSettings.duplicatePercent / 100,
        scene_threshold: analysisSettings.scenePercent / 100,
        overlap_min: Math.min(analysisSettings.overlapMinPercent, analysisSettings.overlapMaxPercent) / 100,
        overlap_max: Math.max(analysisSettings.overlapMinPercent, analysisSettings.overlapMaxPercent) / 100,
        user_decisions: userDecisions,
        operation_id: opId,
      },
    })
  } finally {
    if (activeAnalyzeOperationId === opId) activeAnalyzeOperationId = ''
    analyzingSelection.value = false
  }
  if (unmounted) return
  if (!result?.ok) {
    analysisProgressText.value = '智能分析未完成'
    if (!options.background) {
      ElMessage.error(userFacingError(result?.error, '智能筛选分析失败，仍可手动选择图片'))
    }
    rerunFrameAnalysisIfNeeded()
    return
  }
  const currentPathsBeforeApply = resultImages.value.map((item) => item.path)
  if (
    requestSequence !== analysisRequestSequence ||
    requestedPaths.length !== currentPathsBeforeApply.length ||
    requestedPaths.some((path, index) => path !== currentPathsBeforeApply[index])
  ) {
    analysisRerunRequested = true
    rerunFrameAnalysisIfNeeded()
    return
  }
  analysisProgressText.value = '智能分析已完成'
  algorithmVersion.value = result.data.algorithm_version || ''
  const analyzed = result.data.items || []
  const currentDecisions = new Map(resultImages.value.map((item) => [item.path, item.user_decision]))
  const comparedPaths = analyzed.map((item) =>
    Number.isInteger(item.compared_to) ? analyzed[item.compared_to]?.path || null : null,
  )
  const currentPaths = resultImages.value.map((item) => item.path)
  const indexByPath = new Map(currentPaths.map((path, index) => [path, index]))
  const analyzedByPath = new Map(
    analyzed.map((item, index) => [
      item.path,
      {
        ...item,
        compared_to: comparedPaths[index] ? (indexByPath.get(comparedPaths[index]) ?? null) : null,
        user_decision: currentDecisions.get(item.path) || null,
      },
    ]),
  )
  resultImages.value = currentPaths.map(
    (path) =>
      analyzedByPath.get(path) || {
        ...emptyFrame(path),
        reason: '图片无法解码，已按安全原则保留供人工核对',
        continuity_risk: true,
        user_decision: currentDecisions.get(path) || null,
      },
  )
  if (result.data.warnings?.length) {
    ElMessage.warning(`有 ${result.data.warnings.length} 张图片无法分析，已保留供人工核对`)
  }
  if (options.saveAfter !== false) scheduleMediaSave()
  rerunFrameAnalysisIfNeeded()
}

function scheduleDynamicAnalysis({ force = false } = {}) {
  if (!resultImages.value.length) return
  if (analyzingSelection.value) {
    analysisRerunRequested = true
    return
  }
  if (!force && !algorithmVersion.value) return
  if (dynamicAnalysisTimer) window.clearTimeout(dynamicAnalysisTimer)
  dynamicAnalysisTimer = window.setTimeout(() => {
    dynamicAnalysisTimer = null
    void runFrameAnalysis({ background: !force })
  }, 220)
}

function rerunFrameAnalysisIfNeeded() {
  if (!analysisRerunRequested) return
  analysisRerunRequested = false
  scheduleDynamicAnalysis({ force: true })
}

async function offerSessionRestore(revision = mediaSourceRevision) {
  const result = await tauriCallSafe('find_media_workspace_session', {
    args: {
      module_id: 'video-extract',
      source_path: sourceDirectory.value,
      paths: resultImages.value.map((item) => item.path),
    },
  })
  if (revision !== mediaSourceRevision || !result.ok || !result.data?.found) return
  const saved = result.data
  const exact = saved.match_kind === 'exact' || saved.match_kind === 'content_exact'
  const summary = exact
    ? `找到一份完整匹配的筛选结果，共 ${saved.matched + saved.moved_or_renamed} 张图片。`
    : `找到一份历史筛选结果：匹配 ${saved.matched} 张，移动或改名 ${saved.moved_or_renamed} 张，新增 ${saved.added} 张，内容变化 ${saved.changed} 张，缺少 ${saved.missing} 张。`
  try {
    await ElMessageBox.confirm(
      `${summary}\n仅恢复内容一致图片的人工决定；新增或已变化图片继续采用本次分析结果。`,
      '恢复上次筛选结果？',
      { confirmButtonText: '恢复结果', cancelButtonText: '使用本次结果', type: exact ? 'info' : 'warning' },
    )
  } catch {
    return
  }
  if (revision !== mediaSourceRevision) return
  const freshByPath = new Map(resultImages.value.map((item) => [item.path, item]))
  const restored = []
  for (const item of saved.items || []) {
    const fresh = freshByPath.get(item.path)
    if (!fresh) continue
    const canRestore = item.match_status === 'matched' || item.match_status === 'moved_or_renamed'
    restored.push({
      ...fresh,
      ...(!algorithmVersion.value && canRestore ? item.metrics || {} : {}),
      engine_decision:
        !algorithmVersion.value && canRestore ? item.engine_decision || fresh.engine_decision : fresh.engine_decision,
      reason: !algorithmVersion.value && canRestore ? item.reason || fresh.reason : fresh.reason,
      user_decision: canRestore ? item.user_decision : null,
    })
    freshByPath.delete(item.path)
  }
  restored.push(...freshByPath.values())
  resultImages.value = restored
  mediaSessionId.value = saved.session_id
  if (!algorithmVersion.value && saved.settings?.algorithm_version) {
    algorithmVersion.value = saved.settings.algorithm_version
  }
  ElMessage.success('已恢复上次人工筛选与图片顺序')
  scheduleDynamicAnalysis()
}

function pushDecisionHistory(entry) {
  decisionHistory.value.push(entry)
  if (decisionHistory.value.length > MAX_DECISION_HISTORY) {
    decisionHistory.value.splice(0, decisionHistory.value.length - MAX_DECISION_HISTORY)
  }
  redoHistory.value = []
}

function reorderResultImages({ from, to }) {
  const beforePaths = resultImages.value.map((item) => item.path)
  const reordered = moveItem(resultImages.value, from, to)
  const afterPaths = reordered.map((item) => item.path)
  pushDecisionHistory({ type: 'order', paths: beforePaths, nextPaths: afterPaths })
  resultImages.value = reordered
  scheduleDynamicAnalysis()
}

function updateFrameDecision({ index, decision }) {
  const item = resultImages.value[index]
  if (!item) return
  pushDecisionHistory({
    type: 'decisions',
    values: [{ path: item.path, userDecision: item.user_decision || null, nextDecision: decision ?? null }],
  })
  resultImages.value[index] = { ...item, user_decision: decision }
  scheduleDynamicAnalysis()
}

function acceptSuggestions() {
  let count = 0
  const values = []
  resultImages.value = resultImages.value.map((item) => {
    if (!item.user_decision && item.engine_decision === 'exclude') {
      count += 1
      values.push({ path: item.path, userDecision: null, nextDecision: 'exclude' })
      return { ...item, user_decision: 'exclude' }
    }
    return item
  })
  if (values.length) pushDecisionHistory({ type: 'decisions', values })
  if (count) ElMessage.success(`已接受 ${count} 项排除建议`)
  if (values.length) scheduleDynamicAnalysis()
}

function resetUserDecisions() {
  if (extracting.value || analyzingSelection.value) return
  const values = resultImages.value
    .filter((item) => item.user_decision === 'keep' || item.user_decision === 'exclude')
    .map((item) => ({ path: item.path, userDecision: item.user_decision, nextDecision: null }))
  if (!values.length) return
  pushDecisionHistory({ type: 'decisions', values })
  resultImages.value = resultImages.value.map((item) =>
    item.user_decision != null ? { ...item, user_decision: null } : item,
  )
  ElMessage.success(`已重置 ${values.length} 项人工决定`)
  scheduleDynamicAnalysis()
}

function applyDecisionHistoryEntry(action, direction) {
  if (!action) return
  if (action.type === 'order') {
    const targetPaths = direction === 'undo' ? action.paths : action.nextPaths
    if (Array.isArray(targetPaths) && targetPaths.length) {
      const byPath = new Map(resultImages.value.map((item) => [item.path, item]))
      resultImages.value = targetPaths.map((path) => byPath.get(path)).filter(Boolean)
    }
    scheduleDynamicAnalysis()
    return
  }
  const updates = new Map(
    action.values.map((item) => [item.path, direction === 'undo' ? item.userDecision : (item.nextDecision ?? null)]),
  )
  resultImages.value = resultImages.value.map((item) =>
    updates.has(item.path) ? { ...item, user_decision: updates.get(item.path) } : item,
  )
  scheduleDynamicAnalysis()
}

function undoLastAction() {
  const action = decisionHistory.value.pop()
  if (!action) return
  redoHistory.value.push(action)
  if (redoHistory.value.length > MAX_DECISION_HISTORY) {
    redoHistory.value.splice(0, redoHistory.value.length - MAX_DECISION_HISTORY)
  }
  applyDecisionHistoryEntry(action, 'undo')
}

function redoLastAction() {
  const action = redoHistory.value.pop()
  if (!action) return
  decisionHistory.value.push(action)
  if (decisionHistory.value.length > MAX_DECISION_HISTORY) {
    decisionHistory.value.splice(0, decisionHistory.value.length - MAX_DECISION_HISTORY)
  }
  applyDecisionHistoryEntry(action, 'redo')
}

function effectiveDecision(item) {
  return item.user_decision || item.engine_decision || 'review'
}

async function sendToImageLayout() {
  const selection = resultImages.value.map((item) => ({
    path: item.path,
    decision: effectiveDecision(item),
    reason: item.reason || '',
  }))
  const paths = selection.map((item) => item.path)
  if (!selection.some((item) => item.decision !== 'exclude')) return
  await saveMediaSession()
  workspaceStore.sendImagesToLayout(paths, mediaSessionId.value, {
    sourceKind: 'video-frames',
    sourceLabel: '视频抽帧筛选结果',
    sourceStem: fileName(videoPath.value).replace(/\.[^.]+$/, ''),
    selection,
  })
  await router.push({ name: 'image-paddler' })
}

function frameMetrics(item) {
  return {
    relation: item.relation,
    compared_to: item.compared_to,
    confidence: item.confidence,
    similarity: item.similarity,
    overlap_ratio: item.overlap_ratio,
    shift_x: item.shift_x,
    shift_y: item.shift_y,
    blur_score: item.blur_score,
    change_ratio: item.change_ratio,
    continuity_risk: item.continuity_risk,
    enhanced_by: item.enhanced_by,
    opencv_match_ratio: item.opencv_match_ratio,
    opencv_inlier_ratio: item.opencv_inlier_ratio,
    algorithm_version: algorithmVersion.value,
  }
}

function scheduleMediaSave() {
  if (!mediaReadyToSave || !sourceDirectory.value || !resultImages.value.length) return
  if (mediaSaveTimer) window.clearTimeout(mediaSaveTimer)
  mediaSaveTimer = window.setTimeout(saveMediaSession, 650)
}

function syncFrameDraft() {
  if (!mediaReadyToSave || !resultImages.value.length) return
  workspaceStore.setFrameSelectionDraft?.({
    items: resultImages.value,
    sourceDirectory: sourceDirectory.value,
    sessionId: mediaSessionId.value,
    algorithmVersion: algorithmVersion.value,
    videoPath: videoPath.value,
    extractResult: extractResult.value,
    updatedAt: new Date().toISOString(),
  })
}

function clearFrameDraftSafely() {
  try {
    workspaceStore.clearFrameSelectionDraft?.()
  } catch {
    // A stale store instance during development hot reload must never block file selection.
  }
}

function restoreFrameDraft() {
  const draft = workspaceStore.frameSelectionDraft
  if (!Array.isArray(draft?.items) || !draft.items.length) return false
  mediaSourceRevision += 1
  resultImages.value = draft.items
  sourceDirectory.value = draft.sourceDirectory || parentDir(draft.items[0]?.path || '')
  mediaSessionId.value = draft.sessionId || null
  algorithmVersion.value = draft.algorithmVersion || ''
  videoPath.value = draft.videoPath || ''
  extractResult.value = draft.extractResult || null
  settingsCollapsed.value = true
  decisionHistory.value = []
  redoHistory.value = []
  mediaReadyToSave = true
  return true
}

async function saveMediaSession() {
  if (mediaSaveInFlight) {
    mediaSaveQueued = true
    return mediaSaveInFlight
  }
  mediaSaveInFlight = saveMediaSnapshot()
  try {
    return await mediaSaveInFlight
  } finally {
    mediaSaveInFlight = null
    if (mediaSaveQueued) {
      mediaSaveQueued = false
      scheduleMediaSave()
    }
  }
}

async function saveMediaSnapshot() {
  if (mediaSaveTimer) window.clearTimeout(mediaSaveTimer)
  mediaSaveTimer = null
  if (!mediaReadyToSave || !sourceDirectory.value || !resultImages.value.length) return false
  const revision = mediaSourceRevision
  const source = sourceDirectory.value
  const result = await tauriCallSafe('save_media_workspace_session', {
    args: {
      id: mediaSessionId.value,
      module_id: 'video-extract',
      source_path: sourceDirectory.value,
      settings: {
        algorithm_version: algorithmVersion.value,
        analysis: analysisSettings,
        extraction: settings,
      },
      items: resultImages.value.map((item, orderIndex) => ({
        path: item.path,
        engine_decision: item.engine_decision,
        user_decision: item.user_decision,
        reason: item.reason,
        metrics: frameMetrics(item),
        order_index: orderIndex,
      })),
    },
  })
  if (result.ok && revision === mediaSourceRevision && source === sourceDirectory.value)
    mediaSessionId.value = result.data.id
  return result.ok
}

function normalizeSelectedPath(value) {
  return Array.isArray(value) ? value[0] : value
}

function isVideoPath(path) {
  const name = String(path || '')
    .split(/[\\/]/)
    .pop()
  const dot = name ? name.lastIndexOf('.') : -1
  if (dot <= 0) return false
  return VIDEO_EXTENSIONS.has(name.slice(dot + 1).toLowerCase())
}

function isImagePath(path) {
  const name = String(path || '')
    .split(/[\\/]/)
    .pop()
  const dot = name ? name.lastIndexOf('.') : -1
  if (dot <= 0) return false
  return IMAGE_EXTENSIONS.has(name.slice(dot + 1).toLowerCase())
}

function parseVideoTimestamp(raw) {
  const s = String(raw ?? '').trim()
  if (!s) return { empty: true, valid: true, seconds: null }
  if (/^\d+(\.\d+)?$/.test(s)) {
    return { empty: false, valid: true, seconds: Number(s) }
  }
  const mmss = s.match(/^([0-5]?\d):([0-5]\d(?:\.\d+)?)$/)
  if (mmss) {
    return { empty: false, valid: true, seconds: Number(mmss[1]) * 60 + Number(mmss[2]) }
  }
  const hhmmss = s.match(/^(\d{1,3}):([0-5]\d):([0-5]\d(?:\.\d+)?)$/)
  if (hhmmss) {
    return {
      empty: false,
      valid: true,
      seconds: Number(hhmmss[1]) * 3600 + Number(hhmmss[2]) * 60 + Number(hhmmss[3]),
    }
  }
  return { empty: false, valid: false, seconds: null }
}

function formatTimestampHms(seconds) {
  const total = Math.max(0, Math.floor(Number(seconds) || 0))
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  const s = total % 60
  return `${String(h).padStart(2, '0')}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
}

function fillVideoEndTime() {
  const duration = Number(videoInfo.value?.duration) || 0
  if (duration > 0) settings.endTime = formatTimestampHms(duration)
}

const frameHint = computed(() => {
  if (!videoPath.value) return '选择视频，设置抽帧频率或时间间隔。'
  if (extracting.value) return '完成后可在这里筛选图片。'
  if (!ffmpegStatus.available) return '请先在左侧配置 FFmpeg，再开始抽帧。'
  if (settings.timestamp.enabled && !ffmpegStatus.has_drawtext) return '当前 FFmpeg 不支持时间戳，请关闭水印或安装完整版。'
  if (!extractionEstimate.value.valid) return extractionEstimate.value.error
  const count = extractionEstimate.value.estimatedFrames
  return (count ? '预计提取 ' + count + ' 张图片。' : '') + '确认设置后，点击右上角「开始抽帧」。'
})

const extractionEstimate = computed(() => {
  const start = parseVideoTimestamp(settings.startTime)
  const end = parseVideoTimestamp(settings.endTime)
  if (!start.valid || !end.valid) {
    return { valid: false, error: '时间格式请使用 HH:MM:SS、MM:SS 或秒数', estimatedFrames: null }
  }
  if (!end.empty && end.seconds <= 0) {
    return { valid: false, error: '结束时间必须大于 0', estimatedFrames: null }
  }
  if (!start.empty && !end.empty && end.seconds <= start.seconds) {
    return { valid: false, error: '结束时间必须大于开始时间', estimatedFrames: null }
  }
  const totalDur = Number(videoInfo.value?.duration) || 0
  if (totalDur > 0 && !start.empty && start.seconds >= totalDur) {
    return { valid: false, error: '开始时间超出视频总时长', estimatedFrames: null }
  }
  let effectiveDuration = null
  if (!start.empty && !end.empty) {
    const endCap = totalDur > 0 ? Math.min(end.seconds, totalDur) : end.seconds
    effectiveDuration = Math.max(0, endCap - start.seconds)
  } else if (totalDur > 0) {
    const startAt = start.empty ? 0 : start.seconds
    const endAt = end.empty ? totalDur : Math.min(end.seconds, totalDur)
    effectiveDuration = Math.max(0, endAt - startAt)
  }
  const rate = settings.mode === 'fps' ? Number(settings.fps) : 1 / Math.max(0.1, Number(settings.interval) || 1)
  const estimatedFrames =
    effectiveDuration != null && rate > 0 ? Math.max(1, Math.ceil(effectiveDuration * rate)) : null
  return { valid: true, error: '', estimatedFrames }
})

function formatDuration(seconds) {
  if (!seconds && seconds !== 0) return '-'
  const h = Math.floor(seconds / 3600)
  const m = Math.floor((seconds % 3600) / 60)
  const s = Math.floor(seconds % 60)
  if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
  if (m > 0) return `${m}:${String(s).padStart(2, '0')}`
  return `${s}s`
}

function formatSize(bytes) {
  if (!bytes) return '-'
  if (bytes < 1024) return bytes + ' B'
  if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + ' KB'
  if (bytes < 1024 * 1024 * 1024) return (bytes / (1024 * 1024)).toFixed(1) + ' MB'
  return (bytes / (1024 * 1024 * 1024)).toFixed(2) + ' GB'
}

watch(
  resultImages,
  () => {
    scheduleMediaSave()
    syncFrameDraft()
  },
  { deep: true },
)

onActivated(() => {
  if (!hasDesktopRuntime()) return
  window.addEventListener('focus', checkFfmpeg)
  void checkFfmpeg()
})

onMounted(async () => {
  if (!hasDesktopRuntime()) return
  await preference.start()
  if (unmounted) return
  restoreFrameDraft()
  const unlisten = await listen('docsy-operation-progress', (event) => {
    const operationId = event.payload?.operationId || ''
    if (
      analyzingSelection.value &&
      activeAnalyzeOperationId &&
      operationId === activeAnalyzeOperationId
    ) {
      analysisProgressText.value = event.payload?.label || analysisProgressText.value
    }
  })
  if (unmounted) {
    unlisten?.()
  } else {
    unlistenAnalysisProgress = unlisten
  }
})

onBeforeUnmount(() => {
  unmounted = true
  window.removeEventListener('focus', checkFfmpeg)
  if (ffmpegInstallTimer) {
    clearTimeout(ffmpegInstallTimer)
    ffmpegInstallTimer = null
  }
  stopSettingsResize?.()
  cancelViewOperations()
  if (mediaSaveTimer) window.clearTimeout(mediaSaveTimer)
  if (dynamicAnalysisTimer) window.clearTimeout(dynamicAnalysisTimer)
  unlistenAnalysisProgress?.()
  unlistenAnalysisProgress = null
  void saveMediaSession()
  void preference.stop()
})

onDeactivated(() => {
  window.removeEventListener?.('focus', checkFfmpeg)
  dragging.value = false
  stopSettingsResize?.()
})

function cancelExtraction() {
  if (!extracting.value) return
  void tauriCallQuiet('cancel_operation', { operationId: EXTRACT_OPERATION_ID })
}

function cancelViewOperations() {
  if (extracting.value) {
    void tauriCallQuiet('cancel_operation', { operationId: EXTRACT_OPERATION_ID })
  }
  if (analyzingSelection.value && activeAnalyzeOperationId) {
    void tauriCallQuiet('cancel_operation', { operationId: activeAnalyzeOperationId })
  }
}

useWindowFileDrop({
  onEnter: () => {
    dragging.value = true
  },
  onLeave: () => {
    dragging.value = false
  },
  onDrop: handleDroppedPaths,
  onError: () => {
    dragging.value = false
    ElMessage.error('视频拖拽监听启动失败；仍可点击选择视频。')
  },
})
</script>

<style scoped>
:deep(.workspace-content) {
  overflow: hidden;
}

.extract-layout {
  display: grid;
  grid-template-columns: minmax(340px, 382px) minmax(0, 1fr);
  height: 100%;
  min-height: 0;
  overflow: hidden;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-panel-radius);
  box-shadow: var(--docsy-shadow-panel);
}

.extract-layout.settings-collapsed {
  grid-template-columns: minmax(0, 1fr);
}

.extract-layout.settings-collapsed .extract-settings {
  display: none;
}

.extract-resizer {
  align-self: stretch;
  border-radius: 999px;
  background: linear-gradient(
    90deg,
    transparent 2px,
    var(--docsy-border-subtle) 2px,
    var(--docsy-border-subtle) 6px,
    transparent 6px
  );
  cursor: col-resize;
  touch-action: none;
}

.extract-resizer:hover {
  background: linear-gradient(
    90deg,
    transparent 2px,
    var(--docsy-primary) 2px,
    var(--docsy-primary) 6px,
    transparent 6px
  );
}

.extract-settings {
  min-width: 0;
  overflow-y: auto;
  padding-block: 12px 14px;
  padding-inline: 18px;
  border-right: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-elevated);
}

.extract-results {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: color-mix(in srgb, var(--docsy-surface-muted) 82%, var(--docsy-canvas));
}

.result-empty-state {
  min-height: 0;
  flex: 1;
  margin: 18px;
  transition:
    border-color 0.2s,
    box-shadow 0.2s;
}

.result-empty-state.is-dragging-over {
  border-color: var(--docsy-primary);
  box-shadow: inset 0 0 0 2px color-mix(in srgb, var(--docsy-primary) 28%, transparent);
}

.results-header {
  flex-wrap: wrap;
  padding-block: clamp(12px, 1.8dvh, 14px);
  padding-inline: 18px;
  min-height: clamp(48px, 6.2dvh, 56px);
  border-bottom: 1px solid var(--docsy-border-subtle);
  background: rgba(255, 253, 248, 0.9);
  font-weight: 600;
  font-size: 14px;
  color: var(--docsy-text-strong);
  display: flex;
  align-items: center;
  gap: 12px;
}

.results-count {
  font-weight: 400;
  font-size: 12px;
  color: var(--docsy-text-muted);
}

.results-header-spacer {
  flex: 1;
}

.results-preview {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: clamp(12px, 2.4dvh, 16px);
  overflow: hidden;
}

.results-preview :deep(.reorder-image-scroll) {
  flex: 1;
  min-height: 0;
  max-height: none;
}

.section-block {
  margin-bottom: 10px;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--docsy-border-subtle);
}

.section-block:last-child {
  border-bottom: 0;
}

.section-title {
  font-size: 14px;
  font-weight: 700;
  color: var(--docsy-text-strong);
  margin-bottom: 6px;
}

.status-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  min-width: 0;
  font-size: 13px;
  color: var(--docsy-text);
}
.status-row > .el-button + .el-button {
  margin-left: 0;
}

.status-ok {
  color: var(--el-color-success);
}

.status-warn {
  color: var(--el-color-warning);
}

.drop-zone {
  border: 1px dashed var(--docsy-border-strong);
  border-radius: var(--docsy-radius);
  padding-block: clamp(20px, 3.5dvh, 28px);
  padding-inline: 16px;
  background: var(--docsy-surface-muted);
  text-align: center;
  cursor: pointer;
  transition:
    border-color 0.2s,
    background 0.2s;
  color: var(--docsy-text-muted);
  font-size: 13px;
}

.drop-zone:hover,
.drop-zone-active {
  border-color: var(--docsy-primary);
  background: var(--docsy-primary-soft);
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--docsy-primary) 30%, transparent);
}

.drop-icon {
  font-size: 32px;
  margin-bottom: 8px;
  color: var(--docsy-text-muted);
}

.selected-file {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--docsy-text-strong);
}

.file-name {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  text-align: left;
}

.info-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}

.info-item {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 9px 10px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-muted);
}

.info-label {
  font-size: 11px;
  color: var(--docsy-text-muted);
}

.info-value {
  font-size: 13px;
  color: var(--docsy-text-strong);
  font-weight: 500;
}

.actions-block {
  padding-top: 8px;
}

.extract-action-buttons {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
}

.extract-action-buttons > :deep(.el-button + .el-button) {
  margin-left: 0;
}

.primary-workspace-action {
  flex: 1;
  width: 100%;
}

.path-picker {
  display: flex;
  gap: 8px;
  align-items: center;
}

.time-range-inputs {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr) auto;
  align-items: center;
  gap: 8px;
  width: 100%;
}

.time-range-hint {
  margin-top: 4px;
  font-size: 12px;
  color: var(--docsy-text-muted);
  line-height: 1.45;
}

.time-range-hint.is-error {
  color: var(--docsy-danger);
}

.time-range-hint.is-warn {
  color: var(--el-color-warning-dark-2);
}

.path-hint {
  width: 100%;
  margin-top: 4px;
  color: var(--docsy-text-muted);
  font-size: 12px;
  word-break: break-all;
}

.overlap-targets {
  display: grid;
  width: 100%;
  grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr) auto;
  align-items: center;
  gap: 7px;
}

.overlap-targets :deep(.el-input-number) {
  width: 100%;
}

.engine-note {
  padding: 9px 11px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  color: var(--docsy-text-muted);
  background: var(--docsy-surface-muted);
  font-size: 12px;
  line-height: 1.55;
}

@media (max-width: 960px) {
  :deep(.workspace-content) {
    overflow: auto;
  }

  .extract-layout {
    display: block;
    height: auto;
    overflow: visible;
  }

  .extract-settings {
    overflow: visible;
    border-right: 0;
    border-bottom: 1px solid var(--docsy-border-subtle);
  }

  .extract-results {
    min-height: clamp(440px, 62dvh, 560px);
  }

  .extract-resizer {
    display: none;
  }
}

.output-path-control {
  width: 100%;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 6px;
}
.output-path-control :deep(.el-input) {
  flex: 1;
  min-width: 100px;
}
.path-picker :deep(.el-button + .el-button),
.output-path-control :deep(.el-button + .el-button),
.results-header :deep(.el-button + .el-button) {
  margin-left: 0;
}
.import-results-action {
  flex: none;
}
.time-range-inputs {
  align-items: center;
}
</style>
