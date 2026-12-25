<template>
  <el-container class="app-container">
    <el-aside
      :width="sidebarCollapsed ? '78px' : 'var(--docsy-sidebar-width)'"
      class="app-aside"
      :class="{ 'is-collapsed': sidebarCollapsed }"
    >
      <button type="button" class="brand" aria-label="返回首页" @click="router.push('/')">
        <img src="./assets/docsy-logo.png" alt="Docsy" class="brand-logo" />
        <span class="brand-copy">
          <span class="brand-name">Docsy</span>
          <span class="brand-caption">Local Toolkit</span>
        </span>
      </button>
      <div class="sidebar-section-label">工作空间</div>
      <el-menu
        v-motion-navigation="activeMenu"
        :default-active="activeMenu"
        @select="onMenuSelect"
        class="sidebar-menu"
      >
        <template v-for="(item, index) in menuItems" :key="item.route">
          <el-menu-item :index="item.route" :aria-label="item.label" :title="item.label">
            <span class="menu-index">{{ String(index + 1).padStart(2, '0') }}</span>
            <span
              class="menu-icon"
              :style="{ '--menu-icon-url': `url(&quot;${menuIconByRoute[item.route]}&quot;)` }"
              aria-hidden="true"
            ></span>
            <span class="menu-label">{{ item.label }}</span>
            <span class="menu-arrow">›</span>
          </el-menu-item>
        </template>
      </el-menu>
      <div v-motion-navigation:footer="route.name" class="sidebar-footer">
        <el-tooltip content="关于" placement="top" :enterable="false">
          <el-button
            class="footer-btn"
            aria-label="关于"
            :class="{ active: route.name === 'about' }"
            @click="router.push({ name: 'about' })"
          >
            <el-icon><InfoFilled /></el-icon>
            <span class="footer-label">关于</span>
          </el-button>
        </el-tooltip>
        <el-tooltip content="设置" placement="top" :enterable="false">
          <el-button
            class="footer-btn"
            aria-label="设置"
            :class="{ active: route.name === 'settings' }"
            @click="router.push({ name: 'settings' })"
          >
            <el-icon><Setting /></el-icon>
            <span class="footer-label">设置</span>
            <span v-if="updaterStore.hasUnreadUpdate" class="footer-update-dot" aria-hidden="true"></span>
          </el-button>
        </el-tooltip>
      </div>
    </el-aside>
    <el-container>
      <el-header class="app-header">
        <div class="header-leading">
          <button
            type="button"
            class="sidebar-toggle"
            :aria-expanded="!sidebarCollapsed"
            :aria-label="sidebarCollapsed ? '展开工作空间导航' : '收起工作空间导航'"
            :title="sidebarCollapsed ? '展开工作空间' : '收起工作空间'"
            @click="toggleSidebar"
          >
            {{ sidebarCollapsed ? '›' : '‹' }}
          </button>
          <div class="page-heading">
            <Transition name="docsy-label" mode="out-in">
              <span :key="currentPageTitle" class="page-title">{{ currentPageTitle }}</span>
            </Transition>
            <span class="page-context">本地文档处理工作台</span>
          </div>
        </div>
        <div class="header-runtime">
          <ToolFinder :cards="finderCards" />
          <span v-if="!hasDesktopRuntime()" class="browser-preview-note">浏览器预览 · 文件处理请使用桌面版</span>
          <button
            type="button"
            class="app-version"
            :class="{ 'has-update': updaterStore.hasUnreadUpdate }"
            :title="
              updaterStore.hasUnreadUpdate
                ? `发现新版本 v${updaterStore.status?.latestVersion}，点击查看更新`
                : `当前版本 v${version}，点击查看更新设置`
            "
            @click="router.push({ name: 'settings', query: { section: 'update' } })"
          >
            <span>v{{ version }}</span>
            <span v-if="updaterStore.hasUnreadUpdate" class="update-pill-dot" aria-hidden="true"></span>
            <span v-if="updaterStore.hasUnreadUpdate" class="update-pill-text">新版本</span>
          </button>
        </div>
      </el-header>
      <el-main ref="mainRef" class="app-main">
        <router-view v-slot="{ Component, route: currentRoute }">
          <keep-alive :max="8">
            <component :is="Component" v-if="currentRoute.meta.keepAlive" :key="currentRoute.name" />
          </keep-alive>
          <component :is="Component" v-if="!currentRoute.meta.keepAlive" :key="currentRoute.name" />
        </router-view>
      </el-main>
      <Transition name="doclet-operation">
        <div v-if="operationVisible" class="doclet-operation-panel">
          <DocletWorkingPet :message="operationMessage" :elapsed="operationElapsed">
            <template v-if="showCancel" #actions>
              <button
                type="button"
                class="doclet-cancel-btn"
                @click="cancelCurrentOperation"
                title="请求停止；支持中断的任务会取消，其他任务完成当前步骤后停止后续"
              >
                请求停止全部任务
              </button>
            </template>
          </DocletWorkingPet>
        </div>
      </Transition>
    </el-container>
    <DocletDiagnosticPanel v-if="diagnosticBuild" />
    <OnboardingModal v-if="!diagnosticBuild && hasDesktopRuntime()" ref="onboardingModalRef" />
  </el-container>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch, nextTick } from 'vue'
import { useRouter, useRoute } from 'vue-router'
import { Setting, InfoFilled } from '@element-plus/icons-vue'
import ToolFinder from './shared/components/ToolFinder.vue'
import { getHomeCards, getMenuItems } from './core/moduleRegistry.js'
import { confirmAppClose, listActiveOperations, registerCloseHandler, tauriCallSafe, userFacingError } from './core/tauriBridge.js'
import { flushAllWorkspacePreferences } from './core/composables/useWorkspacePreferences.js'
import { formatBackendNoticeMessage } from './core/pdfBackendNotice.js'
import { hasDesktopRuntime, listenDesktop as listen } from './core/desktopRuntime.js'
import { ElMessage, ElMessageBox, ElNotification } from 'element-plus'
import DocletWorkingPet from './shared/components/DocletWorkingPet.vue'
import { diagnosticBuild } from './shared/composables/docletGazeDiagnostics.js'
import DocletDiagnosticPanel from './shared/components/DocletDiagnosticPanel.vue'
import OnboardingModal from './shared/components/OnboardingModal.vue'
import { useAppStore } from './stores/app.js'
import { useUpdaterStore } from './stores/updater.js'
import { useWorkspaceStore } from './stores/workspace.js'
import evidenceIconUrl from './assets/icons/evidence.svg?url'
import documentsIconUrl from './assets/icons/documents.svg?url'
import markdownWordIconUrl from './assets/icons/markdown-word.svg?url'
import imageLayoutIconUrl from './assets/icons/image-layout.svg?url'
import videoFramesIconUrl from './assets/icons/video-frames.svg?url'
import templateIconUrl from './assets/icons/template.svg?url'

const router = useRouter()
const route = useRoute()
const mainRef = ref(null)
let pageEntrance
watch(
  () => route.name,
  async () => {
    await nextTick()
    pageEntrance?.cancel()
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches || document.hidden) return
    pageEntrance = mainRef.value?.$el?.animate?.(
      [
        { opacity: 0.45, transform: 'translateY(6px)' },
        { opacity: 1, transform: 'translateY(0)' },
      ],
      { duration: 240, easing: 'cubic-bezier(.2,.75,.25,1)' },
    )
  },
)
onBeforeUnmount(() => pageEntrance?.cancel())

const appStore = useAppStore()
const updaterStore = useUpdaterStore()
const workspaceStore = useWorkspaceStore()

const finderCards = computed(() => getHomeCards(appStore.settings))
const menuItems = computed(() => getMenuItems(appStore.settings))
const menuIconByRoute = {
  'evidence-pdf': evidenceIconUrl,
  'pdf-tools': documentsIconUrl,
  'markdown-convert': markdownWordIconUrl,
  'image-paddler': imageLayoutIconUrl,
  'video-extract': videoFramesIconUrl,
  template: templateIconUrl,
}

const activeMenu = computed(() => route.name || 'home')
const compact = window.matchMedia('(max-width: 1120px)')
const sidebarCollapsed = ref(compact.matches || window.localStorage.getItem('docsy.sidebar.collapsed') === '1')
function syncSidebar() {
  sidebarCollapsed.value = compact.matches || window.localStorage.getItem('docsy.sidebar.collapsed') === '1'
}
compact.addEventListener('change', syncSidebar)
onBeforeUnmount(() => compact.removeEventListener('change', syncSidebar))
const operationVisible = ref(false)
const onboardingModalRef = ref(null)
const version = import.meta.env.PACKAGE_VERSION || ''
const operationMessage = ref('Doclet 正在处理…')
const operationElapsed = ref('')
const showCancel = ref(false)
let cancelTimer
let operationTimer
let elapsedTimer
const pendingOperations = new Map() // id -> { label, startTime }

const currentPageTitle = computed(() => {
  const item = menuItems.value.find((m) => m.route === route.name)
  return item?.label || route.meta?.title || 'Docsy'
})

function onMenuSelect(index) {
  router.push({ name: index })
}

function toggleSidebar() {
  sidebarCollapsed.value = !sidebarCollapsed.value
  if (compact.matches) return
  window.localStorage.setItem('docsy.sidebar.collapsed', sidebarCollapsed.value ? '1' : '0')
}

function applySettingsEvent(event) {
  appStore.applySettingsPatch(event.detail || {})
}

function formatElapsed(ms) {
  const seconds = Math.floor(ms / 1000)
  if (seconds < 60) return `${seconds}秒`
  const minutes = Math.floor(seconds / 60)
  const secs = seconds % 60
  return `${minutes}分${secs}秒`
}

function updateElapsedTime() {
  const oldest = Array.from(pendingOperations.values()).at(0)
  if (!oldest) {
    operationElapsed.value = ''
    return
  }
  const ms = Date.now() - oldest.startTime
  operationElapsed.value = ms > 3000 ? formatElapsed(ms) : ''
}

function startOperation(event) {
  if (event.detail?.command === 'cancel_all_operations') return
  const operationId = event.detail?.id
  if (!operationId) return
  pendingOperations.set(operationId, {
    label: event.detail?.label || 'Doclet 正在处理…',
    startTime: Date.now(),
  })
  const entry = pendingOperations.get(operationId)
  operationMessage.value = entry?.label || 'Doclet 正在处理…'
  if (pendingOperations.size > 1) return
  operationTimer = window.setTimeout(() => {
    operationVisible.value = true
    window.clearInterval(elapsedTimer)
    elapsedTimer = window.setInterval(updateElapsedTime, 1000)
    // Allow stopping long-running tasks without a lengthy wait.
    clearTimeout(cancelTimer)
    cancelTimer = window.setTimeout(() => {
      showCancel.value = true
    }, 1500)
  }, 350)
}

function finishOperation(event) {
  const operationId = event.detail?.id
  if (!pendingOperations.delete(operationId)) return
  if (pendingOperations.size) {
    const entry = Array.from(pendingOperations.values()).at(-1)
    operationMessage.value = entry?.label || 'Doclet 正在处理…'
    return
  }
  clearTimeout(operationTimer)
  window.clearInterval(elapsedTimer)
  clearTimeout(cancelTimer)
  operationVisible.value = false
  operationElapsed.value = ''
  showCancel.value = false
}

function updateOperation(event) {
  const label = event.detail?.label
  const entry = pendingOperations.get(event.detail?.id)
  if (entry && label) entry.label = label
  if (entry && label && entry === Array.from(pendingOperations.values()).at(-1)) {
    operationMessage.value = label
  }
}

async function cancelCurrentOperation() {
  showCancel.value = false
  const targets = [...pendingOperations.keys()]
  window.dispatchEvent(new CustomEvent('docsy-cancel-requested'))
  operationMessage.value = '已请求停止，正在等待当前步骤结束…'
  const result = await tauriCallSafe('cancel_all_operations')
  if (!targets.some(id => pendingOperations.has(id))) return
  if (!result.ok) {
    operationMessage.value = '停止请求失败，请重试或等待任务结束'
    showCancel.value = true
  } else {
    operationMessage.value = '已请求停止，正在等待当前步骤结束…'
  }
}

let unlistenConversionTimeout = null
let unlistenDownloadProgress = null
let unlistenOperationProgress = null
let unlistenPdfBackendNotice = null
let unlistenCloseRequested = null
let unlistenWebCapture = null
let appUnmounted = false
let closeConfirmationOpen = false
let timeoutPromptOpen = false

async function handleCloseRequested(event) {
  if (closeConfirmationOpen) return
  closeConfirmationOpen = true
  try {
    let backendOperations = []
    try {
      backendOperations = await listActiveOperations()
    } catch {
      // The native event payload still covers registered subprocesses when the
      // operation list cannot be queried during shutdown.
    }
    const hasRunningWork =
      pendingOperations.size > 0 || backendOperations.length > 0 || Boolean(event.payload?.backendActive)

    if (hasRunningWork) {
      try {
        await ElMessageBox.confirm(
          '当前仍有文件正在处理。中止并关闭可能导致尚未完成的输出文件不可用，是否继续关闭？',
          '处理尚未完成',
          {
            confirmButtonText: '中止并关闭',
            cancelButtonText: '继续处理',
            type: 'warning',
            closeOnClickModal: false,
            closeOnPressEscape: false,
          },
        )
      } catch {
        // Cancelling the dialog intentionally keeps both the window and the
        // running operation alive.
        return
      }
    }

    await flushAllWorkspacePreferences()
    try {
      await confirmAppClose()
    } catch (err) {
      ElMessage.error(userFacingError(err, '关闭应用失败，请重试'))
    }
  } finally {
    closeConfirmationOpen = false
  }
}

onMounted(() => {
  // Platform detection for OS-specific CSS (backdrop-filter on macOS only)
  document.documentElement.dataset.os = /mac/i.test(navigator.platform || navigator.userAgent) ? 'macos' : 'windows'

  appStore.loadSettings()
  void updaterStore.initAutoCheck()
  window.addEventListener('docsy-settings-updated', applySettingsEvent)
  window.addEventListener('docsy-operation-start', startOperation)
  window.addEventListener('docsy-operation-finish', finishOperation)
  window.addEventListener('docsy-operation-update', updateOperation)
  window.addEventListener('open-onboarding-modal', handleOpenOnboardingModal)

  // Listen for conversion timeout events from the backend
  listen('docsy-conversion-timeout', async () => {
    if (timeoutPromptOpen) return
    timeoutPromptOpen = true
    try {
      await ElMessageBox.confirm('文档转换耗时较长，可能是大文件或 Office 响应慢。是否继续等待？', '转换超时', {
        confirmButtonText: '继续等待',
        cancelButtonText: '取消转换',
        type: 'warning',
      })
      await tauriCallSafe('respond_conversion_timeout', { continueWaiting: true })
    } catch {
      await tauriCallSafe('respond_conversion_timeout', { continueWaiting: false })
    } finally {
      timeoutPromptOpen = false
    }
  })
    .then((unlisten) => {
      if (appUnmounted) unlisten()
      else unlistenConversionTimeout = unlisten
    })
    .catch(() => {})

  // Listen for tool download progress events
  listen('docsy-tool-download-progress', (event) => {
    const { phase, bytes, total_bytes: totalBytes, percent, elapsed_ms: elapsedMs } = event.payload || {}
    if (phase === 'verifying') {
      operationMessage.value = '正在校验工具包完整性 (SHA-256)…'
      return
    }
    if (phase === 'extracting') {
      operationMessage.value = '正在解压并安装工具…'
      return
    }
    if (!bytes && !totalBytes) {
      operationMessage.value = '正在连接高速通道下载工具…'
      return
    }
    const mb = (Number(bytes || 0) / (1024 * 1024)).toFixed(1)
    const totalPart = totalBytes ? ` / ${(Number(totalBytes) / (1024 * 1024)).toFixed(1)} MB` : ' MB'
    const pctPart = typeof percent === 'number' ? `${percent}% · ` : ''
    let speedPart = ''
    if (elapsedMs > 0 && bytes > 0) {
      const kbps = bytes / 1024 / (elapsedMs / 1000)
      speedPart = kbps >= 1024 ? ` (${(kbps / 1024).toFixed(1)} MB/s)` : ` (${kbps.toFixed(0)} KB/s)`
    }
    operationMessage.value = `正在下载工具… ${pctPart}${mb}${totalPart}${speedPart}`
  })
    .then((unlisten) => {
      if (appUnmounted) unlisten()
      else unlistenDownloadProgress = unlisten
    })
    .catch(() => {})

  // Long PDF compression reports phases from Rust without changing the
  // operation lifetime. Keep the global Doclet panel informative while a
  // large file is being analyzed or written.
  listen('docsy-operation-progress', (event) => {
    const label = event.payload?.label
    if (label) operationMessage.value = label
  })
    .then((unlisten) => {
      if (appUnmounted) unlisten()
      else unlistenOperationProgress = unlisten
    })
    .catch(() => {})

  // Surface PDF engine fallback, incomplete form appearance, or signature flattening notices from Rust
  listen('pdf-backend-notice', (event) => {
    const message = formatBackendNoticeMessage(event?.payload)
    if (!message) return
    ElNotification({
      title: 'PDF 处理提示',
      message,
      type: 'warning',
      duration: 6000,
    })
  })
    .then((unlisten) => {
      if (appUnmounted) unlisten()
      else unlistenPdfBackendNotice = unlisten
    })
    .catch(() => {})

  listen('docsy-close-requested', handleCloseRequested)
    .then((unlisten) => {
      if (appUnmounted) {
        unlisten()
      } else {
        unlistenCloseRequested = unlisten
        void registerCloseHandler()
      }
    })
    .catch(() => {})

  listen('docsy:web-capture-received', (event) => {
    const payload = event?.payload
    if (!payload?.path) return
    const tab = ['crop', 'merge'].includes(payload.action) ? payload.action : 'long-slice'
    const target = tab === 'long-slice' ? tab : `pdf-${tab}`
    workspaceStore.sendFiles([payload.path], target, '浏览器网页采集', { [payload.path]: payload })
    void router.push({ name: 'pdf-tools', params: { tab } })
    ElNotification({
      title: '已收到网页采集',
      message: payload.title || payload.name || '已加入处理队列',
      type: 'success',
    })
  })
    .then((unlisten) => {
      if (appUnmounted) unlisten()
      else unlistenWebCapture = unlisten
    })
    .catch(() => {})
})

function handleOpenOnboardingModal() {
  onboardingModalRef.value?.show()
}

onBeforeUnmount(() => {
  appUnmounted = true
  updaterStore.dispose()
  clearTimeout(operationTimer)
  window.clearInterval(elapsedTimer)
  clearTimeout(cancelTimer)
  window.removeEventListener('docsy-settings-updated', applySettingsEvent)
  window.removeEventListener('docsy-operation-start', startOperation)
  window.removeEventListener('docsy-operation-finish', finishOperation)
  window.removeEventListener('docsy-operation-update', updateOperation)
  window.removeEventListener('open-onboarding-modal', handleOpenOnboardingModal)
  if (unlistenConversionTimeout) unlistenConversionTimeout()
  if (unlistenDownloadProgress) unlistenDownloadProgress()
  if (unlistenOperationProgress) unlistenOperationProgress()
  if (unlistenPdfBackendNotice) unlistenPdfBackendNotice()
  if (unlistenCloseRequested) unlistenCloseRequested()
  if (unlistenWebCapture) unlistenWebCapture()
})
</script>

<style scoped>
.header-runtime {
  display: flex;
  align-items: center;
  gap: 10px;
}
.browser-preview-note {
  font-size: 11px;
  color: var(--docsy-text-muted);
}
.app-container {
  --docsy-sidebar-width: clamp(212px, 18vw, 236px);
  --docsy-shell-header-height: clamp(62px, 8.4dvh, 76px);
  --docsy-brand-height: clamp(64px, 8.4dvh, 76px);
  --docsy-menu-item-height: clamp(42px, 5.1dvh, 46px);
  --docsy-menu-item-gap: clamp(2px, 0.35dvh, 3px);
  --docsy-footer-height: clamp(46px, 5.8dvh, 52px);
  height: 100vh;
  height: 100dvh;
  overflow: hidden;
  background: var(--docsy-canvas);
}

.app-container > .el-container {
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}

.app-aside {
  position: relative;
  display: flex;
  flex-direction: column;
  color: rgba(255, 255, 255, 0.72);
  background: var(--docsy-sidebar);
  border-right: 1px solid rgba(0, 0, 0, 0.2);
  overflow: hidden;
}

.app-aside.is-collapsed .brand {
  justify-content: center;
  padding-inline: 10px;
}

.app-aside.is-collapsed .brand-copy,
.app-aside.is-collapsed .sidebar-section-label,
.app-aside.is-collapsed .menu-label,
.app-aside.is-collapsed .menu-arrow,
.app-aside.is-collapsed .sidebar-footer .footer-label {
  display: none;
}

.app-aside.is-collapsed .sidebar-menu {
  padding-block: clamp(10px, 1.8dvh, 14px);
  padding-inline: 10px;
}

.app-aside.is-collapsed .sidebar-menu :deep(.el-menu-item) {
  grid-template-columns: 1fr;
  justify-items: center;
  padding: 0 !important;
}

.app-aside.is-collapsed .menu-index {
  display: none;
}

.app-aside.is-collapsed .menu-icon {
  display: block;
}

.app-aside.is-collapsed .sidebar-footer .footer-btn {
  gap: 0;
}
.app-aside.is-collapsed .sidebar-footer {
  flex-direction: column;
  padding: 8px 12px;
}

.app-aside::after {
  position: absolute;
  inset: 0;
  z-index: 0;
  pointer-events: none;
  content: '';
  opacity: 0.14;
  background-image: linear-gradient(rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 100% 32px;
  mask-image: linear-gradient(to bottom, black, transparent 72%);
}

.brand {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  min-height: var(--docsy-brand-height);
  width: 100%;
  padding-block: clamp(13px, 2.1dvh, 17px);
  padding-inline: 18px;
  color: inherit;
  cursor: pointer;
  gap: 12px;
  background: transparent;
  border: 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.13);
  text-align: left;
}

.brand {
  transition: background-color 150ms var(--ease-out);
}

.brand:focus-visible {
  outline-color: rgba(255, 255, 255, 0.72);
  outline-offset: -4px;
}

.brand-logo {
  width: 38px;
  height: 38px;
  object-fit: contain;
  flex: 0 0 38px;
  filter: drop-shadow(0 5px 12px rgba(0, 0, 0, 0.15));
  transition: transform 260ms var(--ease-out);
}

.brand-copy {
  display: grid;
  gap: 1px;
}

.brand-name {
  color: #fffdf8;
  font-family:
    ui-rounded,
    'SF Pro Rounded',
    -apple-system,
    'PingFang SC',
    sans-serif;
  font-size: 19px;
  font-weight: 760;
  letter-spacing: 0.01em;
}

.brand-caption {
  color: rgba(255, 255, 255, 0.44);
  font-size: 9px;
  font-weight: 600;
  letter-spacing: 0.13em;
  text-transform: uppercase;
}

.sidebar-section-label {
  position: relative;
  z-index: 1;
  padding-block: clamp(14px, 2.5dvh, 23px) clamp(6px, 1dvh, 8px);
  padding-inline: 20px;
  color: rgba(255, 255, 255, 0.35);
  font-size: 10px;
  font-weight: 700;
  letter-spacing: 0.16em;
}

.sidebar-menu {
  position: relative;
  z-index: 1;
  flex: 1;
  border-right: none;
  overflow-y: auto;
  padding: 0 10px;
  background: transparent;
}

.sidebar-menu :deep(.el-menu-item) {
  display: grid;
  grid-template-columns: 30px 1fr auto;
  height: var(--docsy-menu-item-height);
  margin-block: var(--docsy-menu-item-gap);
  padding: 0 12px !important;
  border-radius: var(--docsy-radius);
  color: rgba(255, 255, 255, 0.66);
  line-height: var(--docsy-menu-item-height);
}

.sidebar-menu :deep(.el-menu-item:hover) {
  color: #fff;
  background: rgba(255, 255, 255, 0.07);
}

.sidebar-menu :deep(.el-menu-item.is-active) {
  color: #fff;
  background: rgba(255, 255, 255, 0.11);
  font-weight: 600;
}

.sidebar-menu :deep(.el-menu-item.is-active::before) {
  position: absolute;
  top: clamp(8px, 1.1dvh, 10px);
  bottom: clamp(8px, 1.1dvh, 10px);
  left: -10px;
  width: 3px;
  content: '';
  background: var(--docsy-accent-light);
  border-radius: 0 3px 3px 0;
}

.menu-index {
  color: rgba(255, 255, 255, 0.34);
  font-family: ui-monospace, 'SFMono-Regular', Menlo, monospace;
  font-size: 10px;
}

.menu-icon {
  display: none;
  width: 27px;
  height: 27px;
  background: currentColor;
  mask-image: var(--menu-icon-url);
  mask-position: center;
  mask-repeat: no-repeat;
  mask-size: contain;
  -webkit-mask-image: var(--menu-icon-url);
  -webkit-mask-position: center;
  -webkit-mask-repeat: no-repeat;
  -webkit-mask-size: contain;
}

.sidebar-menu :deep(.el-menu-item.is-active) .menu-index {
  color: var(--docsy-accent-light);
}

.menu-arrow {
  color: rgba(255, 255, 255, 0.3);
  font-size: 15px;
  opacity: 0;
  transform: translateX(-3px);
  transition:
    opacity 150ms,
    transform 150ms var(--ease-out);
}

.sidebar-menu :deep(.el-menu-item:hover) .menu-arrow,
.sidebar-menu :deep(.el-menu-item.is-active) .menu-arrow {
  opacity: 1;
  transform: translateX(0);
}

.sidebar-footer {
  position: relative;
  z-index: 1;
  display: flex;
  gap: 6px;
  padding: 8px 10px;
  flex-shrink: 0;
  border-top: 1px solid rgba(255, 255, 255, 0.13);
  background: transparent;
}

.sidebar-footer .footer-btn {
  position: relative;
  display: flex;
  flex: 1 0 32px;
  align-items: center;
  justify-content: center;
  height: 32px;
  min-height: 32px;
  min-width: 0;
  padding: 0 8px;
  margin: 0;
  gap: 7px;
  color: rgba(255, 255, 255, 0.48);
  background: transparent;
  border: 0;
  border-radius: var(--docsy-radius);
  font-size: 12px;
}

.sidebar-footer .footer-btn > :deep(span) {
  display: inline-flex;
  align-items: center;
  gap: 7px;
}

.sidebar-footer .footer-btn:hover {
  color: #fff;
  background: rgba(255, 255, 255, 0.06);
}

.sidebar-footer .footer-btn.active {
  color: #fff;
  background: rgba(255, 255, 255, 0.1);
}

.footer-update-dot {
  position: absolute;
  top: 5px;
  right: 7px;
  width: 6px;
  height: 6px;
  border-radius: 999px;
  background: var(--docsy-accent-light);
  box-shadow: 0 0 0 2px var(--docsy-sidebar);
}

.app-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: var(--docsy-shell-header-height);
  padding: 0 30px;
  border-bottom: 1px solid var(--docsy-border-subtle);
  background: rgba(251, 247, 239, 0.94);
}

.header-leading {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: 12px;
}

.sidebar-toggle {
  display: grid;
  flex: 0 0 30px;
  width: 30px;
  height: 30px;
  padding: 0;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: 8px;
  color: var(--docsy-text-muted);
  background: var(--docsy-surface-elevated);
  cursor: pointer;
  font-size: 22px;
  line-height: 1;
  place-items: center;
}

.sidebar-toggle:hover {
  color: var(--docsy-primary);
  border-color: color-mix(in srgb, var(--docsy-primary) 42%, var(--docsy-border-subtle));
}

.page-heading {
  display: flex;
  align-items: baseline;
  gap: 11px;
}

.page-title {
  font-family: var(--docsy-font-sans);
  font-size: 15px;
  font-weight: 700;
  color: var(--docsy-text-strong);
}

.page-context {
  color: var(--docsy-text-muted);
  font-size: 11px;
}

.app-version {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 5px 9px;
  color: var(--docsy-text-muted);
  background: transparent;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: 999px;
  font-family: ui-monospace, 'SFMono-Regular', Menlo, monospace;
  font-size: 10px;
  cursor: pointer;
  transition:
    color 0.15s,
    border-color 0.15s,
    background-color 0.15s;
}

.app-version:hover {
  color: var(--docsy-primary);
  border-color: color-mix(in srgb, var(--docsy-primary) 42%, var(--docsy-border-subtle));
  background: var(--docsy-surface-elevated);
}

.app-version.has-update {
  color: var(--docsy-primary);
  border-color: color-mix(in srgb, var(--docsy-accent) 55%, var(--docsy-border-subtle));
  background: var(--docsy-accent-soft);
}

.update-pill-dot {
  width: 6px;
  height: 6px;
  border-radius: 999px;
  background: var(--docsy-accent);
}

.update-pill-text {
  font-family: var(--docsy-font-sans);
  font-weight: 600;
  color: var(--docsy-accent-hover);
}

.app-main {
  padding: 0;
  background: var(--docsy-canvas);
  background-image:
    linear-gradient(rgba(79, 65, 48, 0.035) 1px, transparent 1px),
    linear-gradient(90deg, rgba(79, 65, 48, 0.035) 1px, transparent 1px);
  background-size: 28px 28px;
  min-height: 0;
  overflow-y: auto;
}

.doclet-operation-panel {
  position: fixed;
  right: 24px;
  bottom: 24px;
  z-index: 999;
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 8px;
}

.doclet-cancel-btn {
  padding: 4px 12px;
  font-size: 12px;
  color: var(--docsy-text-muted);
  background: var(--docsy-surface-elevated);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  cursor: pointer;
  transition:
    color 0.15s,
    border-color 0.15s;
}

.doclet-cancel-btn:hover {
  color: var(--docsy-danger);
  border-color: var(--docsy-danger);
}

.doclet-operation-enter-active,
.doclet-operation-leave-active {
  transition:
    opacity 0.18s ease,
    transform 0.18s ease;
}

.doclet-operation-enter-from,
.doclet-operation-leave-to {
  opacity: 0;
  transform: translateY(8px);
}

@media (max-width: 1120px) {
  .app-header {
    padding: 0 18px;
  }

  .page-context {
    display: none;
  }
}

@media (hover: hover) and (pointer: fine) {
  .brand:hover {
    background: rgba(255, 255, 255, 0.055);
  }

  .brand:hover .brand-logo {
    transform: translateY(-2px) rotate(-5deg);
  }
}
</style>
