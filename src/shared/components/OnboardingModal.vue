<template>
  <el-dialog
    v-model="visible"
    :show-close="step === 'select'"
    :close-on-click-modal="false"
    :close-on-press-escape="step === 'select'"
    :before-close="handleSkip"
    width="680px"
    class="onboarding-dialog"
    destroy-on-close
    append-to-body
  >
    <!-- Header -->
    <template #header>
      <div class="onboarding-header">
        <div class="header-badge">首次配置向导</div>
        <h2 class="header-title">
          {{
            step === 'select'
              ? '欢迎使用 Docsy 文档工具箱'
              : isAllDone
                ? 'Docsy 已准备就绪！'
                : 'Doclet 正在为您准备组件'
          }}
        </h2>
        <p class="header-subtitle">
          {{
            step === 'select'
              ? '视频抽帧与 PDF 预览等功能需要外部组件；基础 PDF 合并、拆分已内置。您可以选择安装，也可跳过后在设置中配置。'
              : isAllDone
                ? '所选组件已配置完毕，现在可以开始畅享完整的文档处理体验了。'
                : '小狗 Doclet 正在后台加紧处理，请稍候…'
          }}
        </p>
      </div>
    </template>

    <!-- Step 1: Feature Selection -->
    <div v-if="step === 'select'" class="onboarding-step-select">
      <div class="selection-toolbar">
        <span class="selection-count">已勾选 {{ selectedCount }} / {{ featureList.length }} 项功能</span>
        <el-button link type="primary" size="small" @click="toggleSelectAll">
          {{ selectedCount === featureList.length ? '取消全选' : '全选全部功能' }}
        </el-button>
      </div>

      <div class="feature-cards">
        <div
          v-for="item in featureList"
          :key="item.tool"
          class="feature-card"
          :class="{ 'is-selected': selectedTools.includes(item.tool), 'is-ready': item.ready }"
          @click="toggleTool(item.tool)"
        >
          <div class="card-checkbox" @click.stop>
            <el-checkbox :model-value="selectedTools.includes(item.tool)" @change="() => toggleTool(item.tool)" />
          </div>
          <div class="card-icon" :style="{ backgroundColor: item.softColor, color: item.color }">
            <svg
              v-if="item.tool === 'ffmpeg'"
              class="cap-svg cap-svg--ffmpeg"
              viewBox="0 0 24 24"
              fill="none"
              aria-hidden="true"
            >
              <rect x="3" y="5" width="18" height="14" rx="2.5" stroke="currentColor" stroke-width="1.8" />
              <path
                d="M 7 5 V 8 M 12 5 V 8 M 17 5 V 8 M 7 16 V 19 M 12 16 V 19 M 17 16 V 19"
                stroke="currentColor"
                stroke-width="1.4"
              />
              <polygon class="cap-play" points="10.2,9.2 15.5,12 10.2,14.8" fill="currentColor" />
            </svg>
            <svg
              v-else-if="item.tool === 'poppler'"
              class="cap-svg cap-svg--poppler"
              viewBox="0 0 24 24"
              fill="none"
              aria-hidden="true"
            >
              <path
                d="M 6 3.5 H 14.5 L 18.5 7.5 V 20.5 H 6 Z"
                stroke="currentColor"
                stroke-width="1.8"
                stroke-linejoin="round"
              />
              <path d="M 9 11 H 15 M 9 15 H 13" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
              <line
                class="cap-scan"
                x1="5"
                y1="9"
                x2="19"
                y2="9"
                stroke="var(--docsy-accent)"
                stroke-width="1.6"
                stroke-linecap="round"
              />
            </svg>
            <svg v-else class="cap-svg cap-svg--qpdf" viewBox="0 0 24 24" fill="none" aria-hidden="true">
              <rect x="4" y="4" width="7" height="7" rx="1.5" stroke="currentColor" stroke-width="1.7" />
              <rect x="13" y="13" width="7" height="7" rx="1.5" stroke="currentColor" stroke-width="1.7" />
              <path
                class="cap-link"
                d="M 11 7.5 H 16.5 V 13"
                stroke="var(--docsy-accent)"
                stroke-width="1.7"
                stroke-linecap="round"
                stroke-linejoin="round"
                stroke-dasharray="2.5 2.5"
              />
            </svg>
          </div>
          <div class="card-content">
            <div class="card-title-row">
              <span class="card-title">{{ item.title }}</span>
              <el-tag v-if="item.ready" size="small" type="success" effect="plain">系统已具备</el-tag>
              <el-tag v-else size="small" type="info" effect="plain">{{ item.toolLabel }}</el-tag>
            </div>
            <p class="card-desc">{{ item.desc }}</p>
            <div class="card-detail">
              对应依赖：<code>{{ item.toolName }}</code
              >（{{ item.detail }}）
            </div>
          </div>
        </div>
      </div>

      <div class="onboarding-footer">
        <el-button size="large" class="skip-btn" @click="handleSkip"> 全部跳过，稍后自行安装 </el-button>
        <el-button
          size="large"
          type="primary"
          class="submit-btn"
          :loading="probing"
          :disabled="selectedCount === 0 || probing"
          @click="startSetup"
        >
          {{ probing ? '正在检测已有组件…' : `开始配置所选组件 (${selectedCount})` }}
        </el-button>
      </div>
    </div>

    <!-- Step 2: Doclet Working & Installation Progress -->
    <div v-else class="onboarding-step-progress">
      <div class="doclet-mascot-box">
        <DocletWorkingPet
          :message="currentStatusText"
          :motion="
            isAllDone
              ? 'celebrate'
              : activeSetupItems.some((item) => item.status === 'installing')
                ? 'working'
                : activeSetupItems.some((item) => item.status === 'error')
                  ? 'error'
                  : 'waiting'
          "
        />
      </div>

      <el-progress
        :percentage="overallPercentage"
        :status="isAllDone ? 'success' : ''"
        :stroke-width="8"
        class="progress-bar"
      />

      <div class="progress-task-list">
        <div v-for="item in activeSetupItems" :key="item.tool" class="progress-task-item">
          <div class="task-info">
            <span class="task-title">{{ item.title }}</span>
            <span class="task-tool">({{ item.toolLabel }})</span>
          </div>
          <div class="task-state">
            <el-tag v-if="item.status === 'ready'" size="small" type="success">✓ 已就绪</el-tag>
            <el-tag v-else-if="item.status === 'installing'" size="small" type="warning" effect="dark">
              正在安装…
            </el-tag>
            <el-tag v-else-if="item.status === 'error'" size="small" type="danger">需要手动安装</el-tag>
            <el-tag v-else size="small" type="info">等待中</el-tag>
          </div>
        </div>
      </div>

      <div v-if="!isAllDone && isMac" class="progress-notice">
        💡 系统终端正在合并安装所选组件。当组件安装完成，上方状态将自动点亮为「✓ 已就绪」。您可以随时点击下方按钮进入
        Docsy，后台将持续进行。
      </div>

      <div class="onboarding-footer progress-footer">
        <el-button v-if="!isAllDone" size="large" class="skip-btn" @click="handleSkip">
          进入 Docsy，后台继续
        </el-button>
        <el-button v-if="isAllDone" size="large" type="primary" class="finish-btn" @click="finishOnboarding">
          🚀 开启 Docsy 之旅
        </el-button>
      </div>
    </div>
  </el-dialog>
</template>

<script setup>
import { ref, computed, reactive, onMounted, onUnmounted } from 'vue'
import { ElMessage } from 'element-plus'
import { useAppStore } from '../../stores/app.js'
import { tauriCallQuiet, tauriCallSafe } from '../../core/tauriBridge.js'
import { isMac, installToolsBatchViaTerminal } from '../../core/terminalInstall.js'
import DocletWorkingPet from './DocletWorkingPet.vue'

const appStore = useAppStore()

const visible = ref(false)
const step = ref('select') // 'select' | 'progress'
const probing = ref(false)
const startingSetup = ref(false)
const installingInBackground = ref(false)
const isAllDone = ref(false)
const currentStatusText = ref('Doclet 正在准备…')
let pollTimer = null
let pollToken = 0

function clearPolling() {
  pollToken += 1
  if (pollTimer) {
    clearTimeout(pollTimer)
    pollTimer = null
  }
}

const featureList = reactive([
  {
    tool: 'ffmpeg',
    toolName: 'ffmpeg',
    toolLabel: 'FFmpeg 完整版',
    title: '视频智能抽帧与时间戳水印',
    desc: '按频率或时间间隔提取视频帧；时间戳水印需 FFmpeg 支持对应滤镜。',
    detail: '视频处理与文字滤镜',
    color: 'var(--docsy-primary)',
    softColor: 'var(--docsy-primary-soft)',
    ready: false,
    status: 'pending', // 'pending' | 'installing' | 'ready' | 'error'
  },
  {
    tool: 'poppler',
    toolName: 'poppler',
    toolLabel: 'Poppler 引擎',
    title: 'PDF 预览渲染与页眉页脚检测',
    desc: '提供 PDF 渲染预览和已有文本层提取，供页眉页脚检测使用；不提供扫描件 OCR。',
    detail: 'PDF 渲染与文本层提取',
    color: 'var(--docsy-success)',
    softColor: 'var(--docsy-success-soft)',
    ready: false,
    status: 'pending',
  },
  {
    tool: 'qpdf',
    toolName: 'qpdf',
    toolLabel: 'Qpdf 结构工具',
    title: 'PDF 复杂结构兼容与无损优化',
    desc: '基础 PDF 合并、拆分已内置；Qpdf 用于复杂结构兼容回退及部分无损优化。',
    detail: 'PDF 线性化与结构处理',
    color: 'var(--docsy-accent)',
    softColor: 'var(--docsy-accent-soft)',
    ready: false,
    status: 'pending',
  },
])

const selectedTools = ref(['ffmpeg', 'poppler', 'qpdf'])

const selectedCount = computed(() => selectedTools.value.length)

const activeSetupItems = computed(() => featureList.filter((f) => selectedTools.value.includes(f.tool)))

const overallPercentage = computed(() => {
  if (activeSetupItems.value.length === 0) return 100
  const completed = activeSetupItems.value.filter((item) => item.status === 'ready' || item.status === 'error').length
  return Math.round((completed / activeSetupItems.value.length) * 100)
})

function toggleTool(tool) {
  const index = selectedTools.value.indexOf(tool)
  if (index >= 0) {
    selectedTools.value.splice(index, 1)
  } else {
    selectedTools.value.push(tool)
  }
}

function toggleSelectAll() {
  if (selectedTools.value.length === featureList.length) {
    selectedTools.value = []
  } else {
    selectedTools.value = featureList.map((f) => f.tool)
  }
}

async function probeInitialTools() {
  probing.value = true
  try {
    for (const item of featureList) {
      const res = await tauriCallQuiet('check_external_tool', { toolName: item.tool })
      let ready = Boolean(res.ok && res.data?.available)
      if (ready && item.tool === 'ffmpeg') {
        const capability = await tauriCallQuiet('check_ffmpeg')
        ready = Boolean(capability.ok && capability.data?.has_drawtext)
      }
      if (ready) {
        item.ready = true
        item.status = 'ready'
      } else {
        item.ready = false
        item.status = 'pending'
      }
    }
  } finally {
    probing.value = false
  }
}

async function startSetup() {
  if (startingSetup.value || probing.value) return
  startingSetup.value = true
  try {
    step.value = 'progress'
    currentStatusText.value = 'Doclet 正在准备配置…'

    const toInstall = activeSetupItems.value.filter((item) => !item.ready)

    if (toInstall.length === 0) {
      isAllDone.value = true
      currentStatusText.value = '所有勾选功能已全部就绪！'
      return
    }

    for (const item of toInstall) {
      item.status = 'installing'
    }

    if (isMac) {
      currentStatusText.value = '已打开系统终端执行安装，Doclet 正在实时检测就绪状态…'
      const started = await installToolsBatchViaTerminal(toInstall.map((item) => item.tool))
      if (!started) {
        currentStatusText.value = '唤起终端安装遇到问题，您可进入 Docsy 在「设置」中重试'
        for (const item of toInstall) {
          if (item.status !== 'ready') item.status = 'error'
        }
        return
      }

      clearPolling()
      installingInBackground.value = true
      const activeToken = pollToken
      let checks = 0
      const runPoll = async () => {
        if (activeToken !== pollToken) return
        checks += 1
        let pendingCount = 0
        for (const item of toInstall) {
          if (activeToken !== pollToken) return
          if (item.status === 'ready') continue
          const res = await tauriCallQuiet('check_external_tool', { toolName: item.tool })
          let ready = Boolean(res.ok && res.data?.available)
          if (ready && item.tool === 'ffmpeg') {
            const capability = await tauriCallQuiet('check_ffmpeg')
            ready = Boolean(capability.ok && capability.data?.has_drawtext)
          }
          if (ready) {
            item.ready = true
            item.status = 'ready'
          } else {
            pendingCount += 1
          }
        }
        if (activeToken !== pollToken) return
        if (pendingCount === 0) {
          clearPolling()
          installingInBackground.value = false
          isAllDone.value = true
          currentStatusText.value = '🎉 所有组件已成功安装并验证就绪！'
          if (!visible.value) {
            ElMessage.success('🎉 外部依赖组件已在后台全部安装就绪！')
          }
        } else if (checks >= 150) {
          clearPolling()
          installingInBackground.value = false
          currentStatusText.value = '检测超时（终端可能已被关闭），您可随时在「设置」中查看并重试'
          for (const item of toInstall) {
            if (item.status !== 'ready') item.status = 'error'
          }
        } else {
          pollTimer = setTimeout(() => {
            void runPoll()
          }, 2000)
        }
      }
      pollTimer = setTimeout(() => {
        void runPoll()
      }, 2000)
    } else {
      // Windows / other: 走托管包下载或后台安装
      installingInBackground.value = true
      try {
        for (const item of toInstall) {
          currentStatusText.value = `Doclet 正在为您配置 ${item.title}…`
          const res = await tauriCallSafe('install_external_tool', { toolName: item.tool })
          if (res.ok) {
            // 复检工具可用性；FFmpeg 还必须具备 drawtext
            const checkRes = await tauriCallQuiet('check_external_tool', { toolName: item.tool })
            let ready = Boolean(checkRes.ok && checkRes.data?.available)
            if (ready && item.tool === 'ffmpeg') {
              const capability = await tauriCallQuiet('check_ffmpeg')
              ready = Boolean(capability.ok && capability.data?.has_drawtext)
            }
            if (ready) {
              item.ready = true
              item.status = 'ready'
            } else {
              item.ready = false
              item.status = 'error'
            }
          } else {
            item.status = 'error'
          }
        }
        const allReady = toInstall.every((i) => i.status === 'ready')
        if (allReady) {
          isAllDone.value = true
          currentStatusText.value = '🎉 外部组件配置流程已完成！'
          if (!visible.value) {
            ElMessage.success('🎉 外部依赖组件已在后台全部安装就绪！')
          }
        } else {
          currentStatusText.value = '部分组件安装遇到问题，可进入 Docsy 在设置中重试'
        }
      } finally {
        installingInBackground.value = false
      }
    }
  } finally {
    startingSetup.value = false
  }
}

async function handleSkip() {
  await appStore.completeOnboarding()
  visible.value = false
  if (step.value === 'progress' && installingInBackground.value) {
    ElMessage.info('已进入 Docsy，组件安装在后台持续进行中，全部就绪后将通知您')
  } else {
    clearPolling()
    ElMessage.info('已跳过引导，您稍后可随时在「设置」中安装所需组件')
  }
}

async function finishOnboarding() {
  clearPolling()
  await appStore.completeOnboarding()
  visible.value = false
  ElMessage.success('欢迎开启 Docsy，尽情探索吧！')
}

function showModal() {
  clearPolling()
  step.value = 'select'
  isAllDone.value = false
  currentStatusText.value = 'Doclet 正在准备安装环境…'
  featureList.forEach((c) => {
    c.status = 'pending'
  })
  visible.value = true
  probeInitialTools()
}

onUnmounted(() => {
  clearPolling()
})

defineExpose({
  show: showModal,
})

onMounted(async () => {
  await appStore.loadSettings()
  if (appStore.settingsLoaded && !appStore.settings.onboarding_completed) {
    showModal()
  }
})
</script>

<style scoped>
.onboarding-dialog :deep(.el-dialog__header) {
  padding: 24px 28px 12px;
  margin-right: 0;
  border-bottom: 1px solid var(--el-border-color-lighter);
}

.onboarding-dialog :deep(.el-dialog__body) {
  padding: 20px 28px 24px;
}

.onboarding-header {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.header-badge {
  display: inline-block;
  align-self: flex-start;
  padding: 2px 10px;
  font-size: 11px;
  font-weight: 600;
  color: var(--docsy-primary);
  background: var(--docsy-primary-soft);
  border-radius: var(--docsy-radius);
  text-transform: uppercase;
  letter-spacing: 0.5px;
}

.header-title {
  margin: 0;
  font-size: 20px;
  font-weight: 700;
  color: var(--el-text-color-primary);
}

.header-subtitle {
  margin: 0;
  font-size: 13px;
  color: var(--el-text-color-secondary);
  line-height: 1.5;
}

.selection-toolbar {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 14px;
}

.selection-count {
  font-size: 13px;
  color: var(--el-text-color-regular);
  font-weight: 500;
}

.feature-cards {
  display: flex;
  flex-direction: column;
  gap: 12px;
  margin-bottom: 24px;
}

.feature-card {
  display: flex;
  align-items: flex-start;
  gap: 14px;
  padding: 14px 16px;
  border: 1.5px solid var(--el-border-color-light);
  border-radius: var(--docsy-radius);
  background: var(--el-fill-color-blank);
  cursor: pointer;
  transition: all 0.2s ease;
}

.feature-card:hover {
  border-color: color-mix(in srgb, var(--docsy-primary) 50%, var(--docsy-border-subtle));
  background: color-mix(in srgb, var(--docsy-primary-soft) 45%, var(--docsy-surface-elevated));
}

.feature-card.is-selected {
  border-color: var(--docsy-primary);
  background: var(--docsy-primary-soft);
}

.feature-card.is-ready {
  border-color: var(--docsy-conflict-green-border);
  background: var(--docsy-success-soft);
}

.card-checkbox {
  padding-top: 2px;
}

.card-icon {
  width: 44px;
  height: 44px;
  border-radius: var(--docsy-radius);
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}

.card-icon :deep(.el-icon) {
  display: flex;
  align-items: center;
  justify-content: center;
}

.card-icon :deep(svg),
.card-icon svg {
  width: 24px;
  height: 24px;
}

.cap-play {
  transform-box: fill-box;
  transform-origin: center;
  animation: cap-pulse 2.4s ease-in-out infinite;
}

.cap-scan {
  animation: cap-scan-slide 2.4s ease-in-out infinite;
}

.cap-link {
  animation: cap-dash 2s linear infinite;
}

@keyframes cap-pulse {
  0%,
  100% {
    transform: scale(0.95);
    opacity: 0.85;
  }
  50% {
    transform: scale(1.1);
    opacity: 1;
  }
}

@keyframes cap-scan-slide {
  0%,
  100% {
    transform: translateY(0);
    opacity: 0.5;
  }
  50% {
    transform: translateY(8px);
    opacity: 1;
  }
}

@keyframes cap-dash {
  to {
    stroke-dashoffset: -10;
  }
}

.card-content {
  flex: 1;
  min-width: 0;
}

.progress-notice {
  margin-top: 14px;
  padding: 10px 14px;
  border-radius: var(--docsy-radius);
  font-size: 13px;
  line-height: 1.5;
  color: var(--el-text-color-secondary);
  background: var(--el-fill-color-light);
}

.card-title-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 4px;
}

.card-title {
  font-size: 15px;
  font-weight: 600;
  color: var(--el-text-color-primary);
}

.card-desc {
  margin: 0 0 6px 0;
  font-size: 12.5px;
  color: var(--el-text-color-regular);
  line-height: 1.45;
}

.card-detail {
  font-size: 11.5px;
  color: var(--el-text-color-secondary);
}

.card-detail code {
  background: var(--el-fill-color-light);
  padding: 1px 4px;
  border-radius: var(--docsy-radius);
  font-family: ui-monospace, monospace;
}

.onboarding-footer {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 12px;
  padding-top: 12px;
  border-top: 1px solid var(--el-border-color-lighter);
}

.onboarding-footer :deep(.el-button + .el-button) {
  margin-left: 0;
}

.skip-btn {
  color: var(--el-text-color-secondary);
}

.submit-btn,
.finish-btn {
  padding: 10px 24px;
  font-weight: 600;
}

/* Step 2 styles */
.onboarding-step-progress {
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: 10px 0 0;
}

.doclet-mascot-box {
  display: flex;
  flex-direction: column;
  align-items: center;
  margin-bottom: 18px;
}

.progress-bar {
  width: 100%;
  margin-bottom: 20px;
}

.progress-task-list {
  width: 100%;
  background: var(--el-fill-color-light);
  border-radius: var(--docsy-radius);
  padding: 8px 16px;
  margin-bottom: 24px;
}

.progress-task-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 0;
  border-bottom: 1px solid var(--el-border-color-lighter);
}

.progress-task-item:last-child {
  border-bottom: none;
}

.task-info {
  display: flex;
  align-items: center;
  gap: 6px;
}

.task-title {
  font-size: 13.5px;
  font-weight: 500;
  color: var(--el-text-color-primary);
}

.task-tool {
  font-size: 12px;
  color: var(--el-text-color-secondary);
}

.progress-footer {
  width: 100%;
}
</style>
