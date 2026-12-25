<template>
  <div class="about-view">
    <div class="about-content">
      <div class="about-brand">
        <img src="../../../assets/docsy-logo.png" alt="Docsy" class="about-logo" />
        <h1 class="about-title">Docsy</h1>
        <span class="about-version">v{{ version }}</span>
      </div>

      <p class="about-desc">轻量本地文档处理工具箱</p>

      <div class="about-links">
        <button type="button" class="about-btn about-site" @click="openSite">
          <svg
            xmlns="http://www.w3.org/2000/svg"
            width="16"
            height="16"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.8"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path d="M12 6h-6a2 2 0 0 0 -2 2v10a2 2 0 0 0 2 2h10a2 2 0 0 0 2 -2v-6" />
            <path d="M11 13l9 -9" />
            <path d="M15 4h5v5" />
          </svg>
          访问官网 {{ siteHost }}
        </button>

        <button type="button" class="about-btn" :disabled="updateBusy" @click="checkUpdate">
          {{ checkingUpdate ? '正在检查更新…' : updater.installing ? '正在安装更新…' : '检查更新' }}
        </button>

        <button type="button" class="about-btn" @click="openChangelog">更新日志</button>

        <button type="button" class="about-btn" @click="openGitHub">
          <svg viewBox="0 0 16 16" width="16" height="16" fill="currentColor" aria-hidden="true">
            <path
              d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z"
            />
          </svg>
          github.com/muxiaoxiii/docsy
        </button>
      </div>

      <div v-if="updateInfo" class="about-update-banner" :class="{ 'has-update': updateInfo.hasUpdate }" role="status">
        <span v-if="updateInfo.hasUpdate">
          发现新版本 <strong>v{{ updateInfo.latestVersion }}</strong
          ><template v-if="updateInfo.publishedAt"> · {{ formatPublishedDate(updateInfo.publishedAt) }}</template>
        </span>
        <span v-else>当前已是最新版本（线上最新：v{{ updateInfo.latestVersion }}）</span>
        <div v-if="updateInfo.hasUpdate" class="about-update-actions">
          <el-button type="primary" size="small" @click="openUpdateSettings"> 前往设置一键更新 </el-button>
          <el-button size="small" @click="openReleaseDownload"> 前往下载 </el-button>
        </div>
      </div>

      <div class="about-qr">
        <span class="about-qr-label">小红书</span>
        <img src="../../../assets/docsy-qrcode.png" alt="小红书二维码" class="about-qr-img" />
        <span class="about-qr-label">扫码关注</span>
      </div>

      <el-divider />

      <div class="about-legal">
        <p class="about-license">License: MIT</p>
        <p class="about-copyright">© 2026 木小樨 (muxiaoxi). All rights reserved.</p>
        <p class="about-note">本软件为开源项目，欢迎贡献，但请勿移除版权声明</p>
        <div class="about-notices-row">
          <el-button link type="primary" size="small" @click="noticesVisible = true">查看第三方开源组件声明</el-button>
        </div>
      </div>
    </div>

    <el-dialog
      v-model="noticesVisible"
      title="第三方开源组件声明"
      width="min(720px, 92vw)"
      append-to-body
      destroy-on-close
    >
      <div class="notices-scroll">
        <pre class="notices-content">{{ thirdPartyNotices }}</pre>
      </div>
    </el-dialog>
  </div>
</template>

<script setup>
import { computed, getCurrentInstance, ref } from 'vue'
import { useRouter } from 'vue-router'
import { ElMessage } from 'element-plus'
import { openExternalUrl, userFacingError } from '../../../core/tauriBridge.js'
import { DOCSY_SITE_URL } from '../../../core/siteConfig.js'
import { useUpdaterStore } from '../../../stores/updater.js'
import thirdPartyNoticesRaw from '../../../../THIRD-PARTY-NOTICES.md?raw'

const version = import.meta.env.PACKAGE_VERSION || '开发版'
const siteHost = (() => {
  try {
    return new URL(DOCSY_SITE_URL).host
  } catch {
    return DOCSY_SITE_URL
  }
})()
const thirdPartyNotices = thirdPartyNoticesRaw
const updater = useUpdaterStore()
const checkingUpdate = computed(() => updater.checking)
const updateBusy = computed(() => updater.checking || updater.installing || updater.saving)
const updateInfo = computed(() => updater.status)
const noticesVisible = ref(false)
const router = getCurrentInstance() ? useRouter() : null

async function openExternalLink(url) {
  const res = await openExternalUrl(url)
  if (res && !res.ok) {
    ElMessage.error(userFacingError(res.error, '无法打开外部链接'))
  }
}

function openGitHub() {
  void openExternalLink('https://github.com/muxiaoxiii/docsy')
}

function openSite() {
  void openExternalLink(DOCSY_SITE_URL)
}

function openChangelog() {
  void openExternalLink(`${DOCSY_SITE_URL}/#changelog`)
}

function openReleaseDownload() {
  void openExternalLink(updateInfo.value?.releaseUrl || DOCSY_SITE_URL)
}

function openUpdateSettings() {
  router?.push({ name: 'settings', query: { section: 'update' } })
}

function formatPublishedDate(value) {
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return ''
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`
}

async function checkUpdate() {
  if (updateBusy.value) return
  const res = await updater.checkForUpdate()
  if (!res.ok) {
    ElMessage.error(userFacingError(res.error, '检查更新失败，请稍后重试或直接访问官网'))
    return
  }
  ElMessage.success(res.data.hasUpdate ? `发现新版本 v${res.data.latestVersion}` : `当前已是最新版本 (v${version})`)
}

defineExpose({
  version,
  thirdPartyNotices,
  checkingUpdate,
  updateInfo,
  noticesVisible,
  checkUpdate,
  openChangelog,
  openReleaseDownload,
  openUpdateSettings,
  openGitHub,
  openSite,
})
</script>

<style scoped>
.about-view {
  display: flex;
  justify-content: center;
  align-items: flex-start;
  padding-block: clamp(28px, 6.2dvh, 56px);
  padding-inline: 32px;
  min-height: 100%;
}

.about-content {
  display: grid;
  grid-template-columns: minmax(280px, 1fr) 210px;
  grid-template-areas:
    'brand qr'
    'desc qr'
    'links qr'
    'update qr'
    'divider divider'
    'legal legal';
  align-items: center;
  max-width: 760px;
  width: 100%;
  padding-block: clamp(30px, 4.7dvh, 42px) clamp(24px, 3.4dvh, 30px);
  padding-inline: 44px;
  column-gap: 48px;
  background: var(--docsy-surface-elevated);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  box-shadow: var(--docsy-shadow-panel);
}

.about-brand {
  grid-area: brand;
  display: flex;
  align-items: center;
  justify-self: start;
  gap: 14px;
  margin: 0 0 clamp(8px, 1.4dvh, 10px);
}

.about-logo {
  width: 72px;
  height: 72px;
  object-fit: contain;
}

.about-title {
  font-family: var(--docsy-font-sans, -apple-system, 'PingFang SC', sans-serif);
  font-size: 32px;
  font-weight: 700;
  letter-spacing: -0.02em;
  color: var(--docsy-text-strong);
  margin: 0;
}

.about-version {
  align-self: flex-end;
  margin-bottom: 6px;
  padding: 4px 7px;
  font-size: 13px;
  color: var(--docsy-text-muted);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: 999px;
}

.about-desc {
  grid-area: desc;
  font-size: 15px;
  color: var(--docsy-text);
  margin: 0 0 clamp(18px, 2.7dvh, 24px);
}

.about-links {
  grid-area: links;
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  justify-self: start;
}

.about-btn {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 8px 14px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
  color: var(--docsy-text-strong);
  font-size: 13px;
  font-family: inherit;
  cursor: pointer;
  transition:
    background 0.15s,
    border-color 0.15s,
    color 0.15s;
}

.about-btn:hover:not(:disabled) {
  background: var(--docsy-surface-muted);
  border-color: var(--docsy-primary);
}

.about-btn:disabled {
  opacity: 0.65;
  cursor: wait;
}

.about-site {
  border-color: var(--docsy-primary);
  background: var(--docsy-primary-soft);
  color: var(--docsy-primary-hover);
}

.about-site:hover:not(:disabled) {
  background: color-mix(in srgb, var(--docsy-primary-soft) 70%, var(--docsy-primary));
  color: var(--docsy-surface-elevated);
}

.about-btn svg {
  flex-shrink: 0;
}

.about-update-banner {
  grid-area: update;
  margin-top: 12px;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 12px;
  padding: 8px 12px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-muted);
  font-size: 12px;
  color: var(--docsy-text);
}

.about-update-banner.has-update {
  border-color: color-mix(in srgb, var(--docsy-primary) 42%, var(--docsy-border-subtle));
  background: var(--docsy-primary-soft);
  color: var(--docsy-text-strong);
}

.about-update-actions {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.about-notices-row {
  margin-top: 10px;
}

.notices-scroll {
  max-height: min(62vh, 520px);
  overflow: auto;
  padding: 12px 14px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-muted);
}

.notices-content {
  margin: 0;
  font-family: var(--docsy-font-mono, monospace);
  font-size: 12px;
  line-height: 1.6;
  color: var(--docsy-text);
  white-space: pre-wrap;
  word-break: break-word;
}

.about-qr {
  grid-area: qr;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  margin: 0;
}

.about-qr-img {
  width: 160px;
  height: 160px;
  object-fit: contain;
  border-radius: var(--docsy-radius);
  box-shadow: 0 2px 10px rgba(0, 0, 0, 0.06);
}

.about-qr-label {
  font-size: 12px;
  color: var(--docsy-text-muted);
}

.about-legal {
  grid-area: legal;
  text-align: center;
}

.about-content :deep(.el-divider) {
  grid-area: divider;
  margin-block: clamp(22px, 3.4dvh, 30px) clamp(16px, 2.5dvh, 22px);
}

.about-license {
  font-size: 13px;
  color: var(--docsy-text-muted);
  margin: 0 0 4px;
}

.about-copyright {
  font-size: 13px;
  color: var(--docsy-text-muted);
  margin: 0 0 12px;
}

.about-note {
  font-size: 12px;
  color: var(--docsy-text-muted);
  margin: 0;
  opacity: 0.8;
}

@media (max-width: 700px) {
  .about-content {
    grid-template-columns: 1fr;
    grid-template-areas:
      'brand'
      'desc'
      'links'
      'update'
      'qr'
      'divider'
      'legal';
    justify-items: center;
    padding: 34px 28px 26px;
  }

  .about-brand,
  .about-links {
    justify-self: center;
    justify-content: center;
  }

  .about-desc {
    text-align: center;
  }

  .about-qr {
    margin-top: 28px;
  }
}
</style>
