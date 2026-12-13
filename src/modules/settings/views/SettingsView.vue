<template>
  <ToolWorkspaceShell class="settings-view" title="设置">
    <template #toolbar>
      <nav class="section-links" aria-label="设置分区">
        <button
          v-for="item in groups"
          :key="item.key"
          type="button"
          :aria-pressed="activeGroup === item.key"
          @click="chooseGroup(item)"
        >
          {{ item.title }}
        </button>
      </nav>
    </template>
    <!-- App Update -->
    <el-card id="app-update" v-show="activeGroup === 'general'" class="settings-section" shadow="never">
      <template #header>
        <div class="card-header">
          <div class="card-header-title">
            <span>应用更新</span>
            <el-tag size="small" type="info" class="update-version-chip">v{{ currentAppVersion }}</el-tag>
            <el-tag v-if="updaterStore.hasUnreadUpdate" size="small" type="warning">发现新版本</el-tag>
          </div>
          <div class="card-header-actions">
            <el-button
              size="small"
              type="primary"
              plain
              :loading="updaterStore.checking"
              :disabled="updaterStore.installing || updaterStore.saving"
              @click="checkUpdateNow"
            >
              <el-icon><Refresh /></el-icon>
              检查更新
            </el-button>
          </div>
        </div>
      </template>

      <el-alert v-if="updaterStore.error" type="error" :closable="false" show-icon class="update-error-alert">
        <template #title>检查或安装更新遇到问题</template>
        <div class="update-error-body">
          <span>{{ updaterStore.error }}</span>
          <el-button
            size="small"
            type="primary"
            plain
            :loading="updaterStore.checking || updaterStore.saving"
            :disabled="updaterStore.installing"
            @click="switchToAlternateSourceAndCheck"
          >
            {{ updaterStore.activeSource === 'mirror' ? '改用 GitHub 检查' : '改用自有发布源检查' }}
          </el-button>
        </div>
      </el-alert>

      <div v-if="updaterStore.status?.hasUpdate" class="update-available-panel">
        <div class="update-available-head">
          <div class="update-available-title-group">
            <strong class="update-available-title">发现新版本：v{{ updaterStore.status.latestVersion }}</strong>
            <el-tag size="small" :type="updaterStore.status.source === 'github' ? 'info' : 'success'">
              {{ updaterStore.status.source === 'github' ? 'GitHub' : '自有发布源' }}
            </el-tag>

            <el-tag v-if="isSkippedLatest" size="small" type="info">已忽略提醒</el-tag>
          </div>
          <span v-if="updaterStore.status.assetName" class="update-asset-meta update-mono">
            {{ updaterStore.status.assetName
            }}<template v-if="updaterStore.status.assetSize > 0">
              · {{ formatMegabytes(updaterStore.status.assetSize) }}</template
            >
          </span>
        </div>

        <pre v-if="updaterStore.status.releaseNotes" class="update-release-notes">{{
          updaterStore.status.releaseNotes
        }}</pre>

        <div v-if="updaterStore.installing && updaterStore.progress" class="update-progress-box">
          <div class="update-progress-meta">
            <span>{{ updaterStore.progress.message }}</span>
            <span class="update-mono">{{ updaterStore.progress.percent }}%</span>
          </div>
          <el-progress
            :percentage="Math.max(4, Math.min(100, updaterStore.progress.percent || 0))"
            :show-text="false"
          />
        </div>

        <div class="update-actions-row">
          <el-button
            v-if="updaterStore.status.canAutoInstall"
            type="primary"
            size="small"
            :loading="updaterStore.installing"
            :disabled="updaterStore.checking || updaterStore.saving"
            @click="installUpdateNow"
          >
            <el-icon><Download /></el-icon>
            {{ updaterStore.installing ? '正在下载与安装…' : '下载并重启' }}
          </el-button>
          <el-button size="small" :disabled="updateBusy" @click="openUpdateReleasePage">
            {{ updaterStore.status.canAutoInstall ? '前往发布页下载' : '打开下载页面' }}
          </el-button>
          <el-button
            v-if="!isSkippedLatest"
            size="small"
            text
            class="update-skip-btn"
            :disabled="updateBusy"
            @click="skipCurrentUpdate"
          >
            忽略此版本
          </el-button>
        </div>
      </div>

      <div v-else-if="!updaterStore.error" class="update-latest-banner" role="status">
        <span>{{
          updaterStore.checking ? '正在检查更新…' : updaterStore.status ? '已是最新版本' : '尚未获取最新版本信息'
        }}</span>
        <span class="last-check">上次检查 · {{ updateLastCheckedLabel }}</span>
      </div>
      <div class="auto-update-row">
        <div>
          <strong>自动检查更新</strong>
          <p>发现新版本时提醒，确认后才下载和重启。</p>
        </div>
        <el-switch
          :model-value="updaterStore.config.autoCheck"
          aria-label="自动检查更新"
          :disabled="updateBusy"
          @change="saveUpdateAutoCheck"
        />
      </div>
      <details class="settings-disclosure">
        <summary>更新来源与安装信息</summary>
        <div class="update-summary-grid">
          <div class="update-stat-cell">
            <span class="update-stat-label">当前版本</span>
            <strong class="update-stat-value update-mono">v{{ currentAppVersion }}</strong>
          </div>
          <div class="update-stat-cell">
            <span class="update-stat-label">更新途径</span>
            <strong class="update-stat-value">
              {{ updaterStore.activeSource === 'github' ? 'GitHub 官方源' : '自有发布源' }}
            </strong>
          </div>
          <div class="update-stat-cell">
            <span class="update-stat-label">安装位置</span>
            <span class="update-stat-value update-mono update-path" :title="updateTargetLabel">
              {{ updateTargetLabel }}
            </span>
          </div>
          <div class="update-stat-cell">
            <span class="update-stat-label">上次检查</span>
            <span class="update-stat-value update-mono">{{ updateLastCheckedLabel }}</span>
          </div>
        </div>

        <div class="update-source-config">
          <div class="update-source-row">
            <span class="update-source-label">首选更新途径：</span>
            <el-radio-group
              :model-value="updaterStore.activeSource"
              :disabled="updaterStore.installing || updaterStore.checking || updaterStore.saving"
              @change="switchUpdateSource"
            >
              <el-radio-button value="mirror">默认发布源</el-radio-button>
              <el-radio-button value="github">GitHub</el-radio-button>
            </el-radio-group>
          </div>

          <div v-if="updaterStore.activeSource === 'mirror'" class="update-mirror-box">
            <div class="update-mirror-head">
              <span class="update-mirror-label">自定义发布地址</span>
              <div class="update-mirror-presets">
                <el-button
                  v-for="preset in mirrorPresets"
                  :key="preset"
                  size="small"
                  text
                  class="update-mono"
                  :disabled="updaterStore.installing || updaterStore.checking"
                  @click="mirrorUrlDraft = preset"
                >
                  {{ preset.replace('https://', '') }}
                </el-button>
              </div>
            </div>
            <div class="update-mirror-input-row">
              <el-input
                v-model="mirrorUrlDraft"
                size="small"
                placeholder="https://dl.muxiaoxi.top/docsy 或测试子目录 https://dl.muxiaoxi.top/docsy-test"
                :disabled="updaterStore.installing"
                @keyup.enter="saveMirrorAndCheck"
              />
              <el-button
                size="small"
                :loading="updaterStore.saving || updaterStore.checking"
                :disabled="updaterStore.installing"
                @click="saveMirrorAndCheck"
              >
                保存并检查
              </el-button>
            </div>
            <div class="update-source-hint">
              发布站由 release-sync 自动同步 GitHub Release 并对清单设置 no-cache；也可以填入上传到 rel.muxiaoxi.top
              的测试子目录地址。
            </div>
          </div>

          <div v-else class="update-source-hint">
            通过 GitHub Releases 检测更新时，安装包下载会自动复用下方「GitHub
            镜像与下载加速」通道，并在失败时自动回退官方直连。
          </div>
        </div>
      </details>
    </el-card>

    <!-- External Tools Status -->
    <el-card id="settings-tools" v-show="activeGroup === 'components'" class="settings-section" shadow="never">
      <template #header>
        <div class="card-header">
          <div class="card-header-title">
            <span>功能组件</span>
          </div>
          <div class="card-header-actions">
            <el-button v-if="hasMissingTools" size="small" type="primary" @click="runOnboardingWizard">
              <el-icon><Compass /></el-icon>配置组件
            </el-button>
            <el-button size="small" :loading="checkingTools" @click="checkTools">
              <el-icon><Refresh /></el-icon>
              重新检测
            </el-button>
          </div>
        </div>
      </template>
      <p class="component-note">基础 PDF 合并和拆分已内置。按需添加以下功能，已安装的工具会自动识别。</p>
      <div class="capabilities">
        <div v-for="tool in primaryTools" :key="tool.name" class="capability">
          <div>
            <strong>{{ featureLabels[tool.name] }}</strong>
            <p>{{ tool.label }}</p>
          </div>
          <span v-if="tool.checking || tool.probeState === 'pending'">检测中…</span>
          <span v-else-if="tool.status.available" class="ready-label">已就绪</span>
          <el-button v-else-if="tool.probeState === 'error'" size="small" @click="checkTool(tool)">重试检测</el-button>
          <el-button
            v-else
            size="small"
            :loading="tool.installing"
            :disabled="tool.installingLocal || tool.removing"
            @click="installTool(tool.name)"
            >{{ isMac ? '通过终端安装' : '安装' }}</el-button
          >
        </div>
        <div class="capability">
          <div>
            <strong>Word 转 PDF</strong>
            <p>{{ officeSummary }}</p>
          </div>
          <span v-if="officeReady" class="ready-label">已就绪</span>
          <el-button v-else size="small" @click="toolDetails.open = true">查看工具</el-button>
        </div>
      </div>
      <details ref="toolDetails" class="settings-disclosure">
        <summary>管理工具与本地安装</summary>
        <div class="card-header-actions">
          <el-button size="small" @click="openToolsPage">官方下载页</el-button>
          <el-button size="small" @click="openManagedToolsDir">打开工具目录</el-button>
        </div>
        <p class="component-note">仅从官方渠道下载。手动安装前请核对 SHA-256 校验值。</p>
        <div v-if="managedToolsDir" class="managed-dir">{{ managedToolsDir }}</div>
        <div class="tool-list">
          <div v-for="tool in platformTools" :key="tool.name" class="tool-item">
            <div class="tool-info">
              <span class="tool-name">{{ tool.label }}</span>
              <el-tag v-if="tool.checking" type="info" size="small">检测中</el-tag>
              <el-tag v-else-if="tool.probeState === 'pending'" type="info" size="small">尚未检测</el-tag>
              <el-tag v-else-if="tool.status.available" type="success" size="small">可用</el-tag>
              <el-tag v-else-if="tool.probeState === 'error'" type="danger" size="small">检测失败</el-tag>
              <el-tag v-else type="info" size="small">未安装</el-tag>
              <el-tag v-if="tool.status.available" size="small" :type="tool.status.managed ? 'primary' : 'info'">
                {{ tool.status.managed ? 'Docsy 托管' : '系统工具' }}
              </el-tag>
            </div>
            <div class="tool-detail" v-if="tool.status.available">
              <span class="tool-path">{{ tool.status.path }}</span>
              <span class="tool-version" v-if="tool.status.version">{{ tool.status.version }}</span>
            </div>
            <div class="tool-desc">{{ tool.description }}</div>
            <div v-if="tool.probeState === 'error'" class="install-hint">{{ tool.probeError }}</div>
            <div class="tool-actions action-row">
              <el-button
                size="small"
                :loading="tool.checking"
                :disabled="tool.checking || tool.installing || tool.installingLocal || tool.removing"
                @click="checkTool(tool)"
                >检测此工具</el-button
              >
              <el-button
                v-if="tool.status.available && tool.status.managed && tool.autoInstall"
                size="small"
                type="danger"
                text
                class="remove-tool-action"
                :loading="tool.removing"
                :disabled="tool.installing || tool.installingLocal || tool.removing"
                @click="removeManagedTool(tool)"
              >
                清除此工具
              </el-button>
            </div>
            <div class="tool-actions action-row" v-if="!tool.status.available">
              <span class="install-hint">{{ tool.status.install_hint }}</span>
              <el-button
                v-if="tool.autoInstall"
                size="small"
                type="primary"
                :loading="tool.installing"
                :disabled="tool.installing || tool.installingLocal"
                @click="installTool(tool.name)"
              >
                {{ isMac ? '终端安装 (Homebrew)' : '下载安装到 Docsy' }}
              </el-button>
              <el-button
                v-if="tool.autoInstall"
                size="small"
                :loading="tool.installingLocal"
                :disabled="tool.installing || tool.installingLocal"
                @click="installToolFromPackage(tool.name)"
              >
                本地安装
              </el-button>
              <el-button size="small" @click="openToolDownload(tool)"> 下载页 </el-button>
              <el-button v-if="tool.runtimeUrl && !isMac" size="small" @click="openExternalUrl(tool.runtimeUrl)">
                VC++ 运行库
              </el-button>
            </div>
          </div>
        </div>
      </details>
    </el-card>

    <!-- Extensions & CLI Auto Installer -->
    <el-card id="extensions-install" v-show="activeGroup === 'components'" class="settings-section" shadow="never">
      <template #header>
        <div class="card-header">
          <div class="card-header-title">
            <span>可选扩展</span>
          </div>
          <div class="card-header-actions">
            <el-select v-model="extensionDownloadSource" size="small" style="width: 170px">
              <el-option label="自动选择下载源" value="mirror" />
              <el-option label="GitHub 官方源" value="github" />
            </el-select>
            <el-button size="small" :loading="loadingExtensions" @click="loadExtensionsStatus">
              <el-icon><Refresh /></el-icon>
              刷新状态
            </el-button>
            <el-button size="small" @click="openExtensionsDir">打开扩展目录</el-button>
          </div>
        </div>
      </template>
      <p class="section-desc">网页采集扩展下载后，请在浏览器扩展管理页开启开发者模式并加载解压后的目录。</p>
      <div class="tool-list">
        <div v-for="ext in extensionsList" :key="ext.id" class="tool-item">
          <div class="tool-info">
            <span class="tool-name">{{ ext.name }}</span>
            <el-tag v-if="ext.installed" type="success" size="small">
              已安装{{ ext.version ? ` v${ext.version}` : '' }}
            </el-tag>
            <el-tag v-else type="info" size="small">未安装</el-tag>
            <el-tag v-if="ext.installed && ext.source" size="small" type="primary">
              {{ ext.source === 'github' ? 'GitHub 源' : ext.source === 'local' ? '本地导入' : '私有发布源' }}
            </el-tag>
          </div>
          <div v-if="ext.installed" class="tool-detail">
            <span class="tool-path">{{ ext.installDir }}</span>
            <span v-if="ext.binaryPath" class="tool-version">CLI：{{ ext.binaryPath }}</span>
            <span v-if="ext.skillPath" class="tool-version">Skill：{{ ext.skillPath }}</span>
          </div>
          <div class="tool-desc">{{ ext.description }}</div>
          <div class="tool-actions action-row">
            <el-button
              size="small"
              type="primary"
              :loading="extLoadingMap[ext.id] === 'download'"
              :disabled="Boolean(extLoadingMap[ext.id])"
              @click="installDocsyExtension(ext.id)"
            >
              <el-icon><Download /></el-icon>
              {{ ext.installed ? '重新下载并更新' : '一键下载并解压' }}
            </el-button>
            <el-button
              size="small"
              :loading="extLoadingMap[ext.id] === 'local'"
              :disabled="Boolean(extLoadingMap[ext.id])"
              @click="installDocsyExtensionFromPackage(ext.id)"
            >
              本地导入压缩包
            </el-button>
            <el-button v-if="ext.binaryPath" size="small" @click="copyExtensionPath(ext.binaryPath, 'CLI 路径')">
              复制 CLI 路径
            </el-button>
            <el-button v-if="ext.skillPath" size="small" @click="copyExtensionPath(ext.skillPath, 'SKILL.md 路径')">
              复制 Skill 路径
            </el-button>
            <el-button
              v-if="ext.installed"
              size="small"
              type="danger"
              text
              class="remove-tool-action"
              :loading="extLoadingMap[ext.id] === 'remove'"
              :disabled="Boolean(extLoadingMap[ext.id])"
              @click="removeDocsyExtension(ext.id)"
            >
              清除
            </el-button>
          </div>
        </div>
      </div>
    </el-card>

    <el-card id="settings-menu" v-show="activeGroup === 'general'" class="settings-section" shadow="never">
      <template #header>
        <div class="card-header">
          <span>主菜单</span>
          <el-button size="small" @click="resetMenuOrder">恢复默认顺序</el-button>
        </div>
      </template>
      <div class="menu-order-list">
        <div v-for="(item, index) in menuSettingsItems" :key="item.id" class="menu-order-item">
          <el-checkbox :model-value="isMenuVisible(item.id)" @change="(value) => setMenuVisible(item.id, value)">
            {{ item.name }}
          </el-checkbox>
          <div class="menu-order-actions">
            <el-button size="small" :disabled="index === 0" @click="moveMenuItem(index, -1)">上移</el-button>
            <el-button size="small" :disabled="index === menuSettingsItems.length - 1" @click="moveMenuItem(index, 1)"
              >下移</el-button
            >
          </div>
        </div>
      </div>
    </el-card>

    <!-- App Settings -->
    <el-card id="settings-preferences" v-show="activeGroup === 'advanced'" class="settings-section" shadow="never">
      <template #header>
        <span>自定义工具路径</span>
      </template>
      <el-form class="compact-options" label-width="132px" size="small">
        <el-form-item>
          <template #label
            ><span class="form-label-help"
              >LibreOffice 路径<HelpTooltip content="用于 DOC/DOCX 转 PDF；留空时自动检测本机安装路径。" /></span
          ></template>
          <el-input v-model="settings.libreoffice_path" placeholder="留空则自动检测" />
        </el-form-item>
        <el-form-item>
          <template #label
            ><span class="form-label-help"
              >工具清单地址<HelpTooltip
                content="用于 qpdf、Poppler、FFmpeg 在线安装。留空使用默认清单，也可填写镜像或内网清单地址。" /></span
          ></template>
          <el-input
            v-model="settings.tool_manifest_url"
            placeholder="留空使用默认清单；国内环境可填写 Gitee、对象存储或内网清单地址"
          />
        </el-form-item>
        <el-form-item>
          <el-button type="primary" :loading="savingSettings" :disabled="savingSettings" @click="() => saveSettings()"
            >保存设置</el-button
          >
        </el-form-item>
      </el-form>
    </el-card>

    <!-- GitHub Proxy & Acceleration Settings -->
    <el-card id="settings-network" v-show="activeGroup === 'advanced'" class="settings-section" shadow="never">
      <template #header>
        <div class="card-header">
          <span>下载与网络</span>
          <el-button size="small" type="primary" plain :loading="testingProxies" @click="runProxySpeedTest">
            <el-icon><Refresh /></el-icon>
            测试各节点延迟
          </el-button>
        </div>
      </template>

      <div class="proxy-explanation">
        下载外部依赖工具（FFmpeg、qpdf、Poppler）时，若直连 GitHub 较慢或超时，Docsy 将按此处配置的加速镜像下载。
      </div>

      <div class="proxy-selection-row">
        <span class="label">首选下载通道：</span>
        <el-radio-group v-model="settings.selected_gh_proxy" @change="() => saveSettings()">
          <el-radio-button value="auto">自动选择最快 / 智能回退</el-radio-button>
          <el-radio-button value="direct">直连 GitHub (官方源)</el-radio-button>
        </el-radio-group>
      </div>
      <div class="proxy-note">
        公共加速镜像由第三方提供，速度和可用性会变化；建议先“测试各节点延迟”，下载失败时 Docsy 会自动回退官方源。
      </div>

      <!-- Proxy Latency Results -->
      <div v-if="proxyResults.length > 0" class="proxy-results-grid">
        <div
          v-for="p in proxyResults"
          :key="p.name + p.proxyUrl"
          class="proxy-result-card"
          :class="{ 'is-selected': isProxySelected(p) }"
        >
          <div class="proxy-card-top">
            <span class="proxy-card-title">{{ p.name }}</span>
            <el-tag
              v-if="p.isAvailable"
              size="small"
              :type="p.latencyMs < 400 ? 'success' : p.latencyMs < 900 ? 'warning' : 'info'"
            >
              {{ p.latencyMs }} ms
            </el-tag>
            <el-tag v-else size="small" type="danger">超时 / 不可用</el-tag>
          </div>
          <div class="proxy-card-url" :title="p.proxyUrl || 'https://github.com'">
            {{ p.proxyUrl || 'https://github.com (官方直连)' }}
          </div>
          <div class="proxy-card-footer">
            <el-button
              v-if="p.isAvailable && !isProxySelected(p)"
              size="small"
              text
              type="primary"
              @click="selectSpecificProxy(p)"
            >
              设为首选
            </el-button>
            <span v-else-if="isProxySelected(p)" class="selected-badge">✓ 当前首选</span>
            <el-button v-if="p.isCustom" size="small" text type="danger" @click="removeCustomProxy(p.proxyUrl)">
              删除
            </el-button>
          </div>
        </div>
      </div>

      <!-- Add Custom Proxy -->
      <div class="custom-proxy-box">
        <div class="custom-proxy-title">自定义 GitHub 代理 / 反代加速镜像：</div>
        <div class="custom-proxy-tip">
          💡 提示：自定义镜像由第三方服务器提供网络中转，请仅添加您了解并信任的 HTTPS 镜像地址。
        </div>
        <div class="custom-proxy-input-row">
          <el-input
            v-model="newCustomProxy"
            placeholder="例如 https://gh.example.com/ 或自建反代地址"
            clearable
            @keyup.enter="addCustomProxy"
          />
          <el-button type="primary" :disabled="!newCustomProxy.trim()" @click="addCustomProxy"> 添加镜像 </el-button>
        </div>
        <div v-if="settings.custom_gh_proxies?.length" class="custom-proxy-tags">
          <el-tag
            v-for="url in settings.custom_gh_proxies"
            :key="url"
            closable
            type="info"
            class="custom-tag"
            @close="removeCustomProxy(url)"
          >
            {{ url }}
          </el-tag>
        </div>
      </div>
    </el-card>

    <!-- Diagnostics -->
    <el-card id="settings-diagnostics" v-show="activeGroup === 'advanced'" class="settings-section" shadow="never">
      <template #header>
        <div class="card-header">
          <span>诊断与日志</span>
        </div>
      </template>
      <el-descriptions :column="2" border size="small">
        <el-descriptions-item label="版本">{{ diagnostic.version }}</el-descriptions-item>
        <el-descriptions-item label="系统">{{ diagnostic.os }} / {{ diagnostic.arch }}</el-descriptions-item>
        <el-descriptions-item label="qpdf">{{ diagnostic.qpdf?.version || '不可用' }}</el-descriptions-item>
        <el-descriptions-item label="poppler">{{ diagnostic.poppler?.version || '不可用' }}</el-descriptions-item>
        <el-descriptions-item label="ffmpeg">{{ diagnostic.ffmpeg?.version || '不可用' }}</el-descriptions-item>
      </el-descriptions>
      <div class="diag-actions">
        <el-button type="primary" size="small" :loading="composingLogEmail" @click="sendLogEmail">
          <el-icon><Message /></el-icon>
          创建反馈邮件草稿
        </el-button>
        <el-button size="small" @click="openLogDir">打开日志目录</el-button>
        <el-button size="small" @click="openLogFile">打开当前日志</el-button>
        <el-button size="small" @click="runOnboardingWizard">启动组件安装引导</el-button>
      </div>
      <p class="diagnostic-hint">
        将创建发往 oonlyxin@outlook.com 的邮件草稿，并仅附加已隐藏本地路径和文件名的脱敏日志。
      </p>
    </el-card>
  </ToolWorkspaceShell>
</template>

<script setup>
import HelpTooltip from '../../../shared/components/HelpTooltip.vue'
import ToolWorkspaceShell from '../../../shared/components/ToolWorkspaceShell.vue'
import { computed, getCurrentInstance, nextTick, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { settingsSections } from '../../../core/toolCatalog.js'
import { useRoute, useRouter } from 'vue-router'
import { openExternalUrl, tauriCallSafe, userFacingError } from '../../../core/tauriBridge.js'
import { DOCSY_TOOLS_URL } from '../../../core/siteConfig.js'
import { defaultMenuOrder, getMenuModules } from '../../../core/moduleRegistry.js'
import { useAppStore } from '../../../stores/app.js'
import { DEFAULT_MIRROR_URL, useUpdaterStore } from '../../../stores/updater.js'
import { ElMessage, ElMessageBox } from 'element-plus'
import { Message, Compass, Refresh, Download } from '@element-plus/icons-vue'
import { open } from '@tauri-apps/plugin-dialog'
import { isMac, installToolViaTerminal, openToolDownloadWithGuide } from '../../../core/terminalInstall.js'

const route = getCurrentInstance() ? useRoute() : null
const router = getCurrentInstance() ? useRouter() : null
const groups = [
  { key: 'general', title: '常规', sections: ['update', 'menu'] },
  { key: 'components', title: '组件与扩展', sections: ['tools', 'extensions'] },
  { key: 'advanced', title: '高级', sections: ['preferences', 'network', 'diagnostics'] },
]
const activeGroup = computed(
  () => groups.find((group) => group.sections.includes(route?.query?.section))?.key || 'general',
)
const toolDetails = ref(null)
const featureLabels = { qpdf: '复杂 PDF 兼容处理', poppler: 'PDF 预览与页眉页脚检测', ffmpeg: '视频抽帧' }
function chooseGroup(group) {
  const section = group.sections[0]
  if (route?.query?.section === section) return scrollToRequestedSection(section)
  router?.replace({ name: 'settings', query: { section } })
}
const appStore = useAppStore()
const updaterStore = useUpdaterStore()
const packageVersion = import.meta.env.PACKAGE_VERSION || ''
const mirrorPresets = ['https://dl.muxiaoxi.top/docsy', 'https://dl4.muxiaoxi.top:44/docsy']
const mirrorUrlDraft = ref(updaterStore.config.mirrorUrl || DEFAULT_MIRROR_URL)
const settings = ref({
  menu_visibility: {},
  menu_order: [],
  libreoffice_path: '',
  tool_manifest_url: '',
  custom_gh_proxies: [],
  selected_gh_proxy: 'auto',
})
const managedToolsDir = ref('')
const checkingTools = ref(false)
const savingSettings = ref(false)
const composingLogEmail = ref(false)
const testingProxies = ref(false)
const proxyResults = ref([])
const newCustomProxy = ref('')
const loadingExtensions = ref(false)
const extensionDownloadSource = ref('mirror')
const extensionsList = ref([
  {
    id: 'cli',
    name: 'Docsy CLI & AI 扩展包',
    description: '无界面全功能命令行工具与 AI Agent SKILL.md 技能包，支持 --json 结构化输出。',
    installed: false,
  },
  {
    id: 'web-capture',
    name: 'Chrome / Vivaldi 网页采集扩展',
    description:
      '纯本地 Manifest V3 矢量长图/PDF 采集插件，支持双 PPI 与可视化标注，解压后即可在浏览器开发者模式加载。',
    installed: false,
  },
])
const extLoadingMap = reactive({})
const activeInstallTimers = new Set()
const menuModules = getMenuModules()
const platformTools = computed(() => tools.filter((tool) => !isMac || tool.name !== 'wps'))
const primaryTools = computed(() => platformTools.value.filter((tool) => tool.autoInstall))
const officeTools = computed(() => platformTools.value.filter((tool) => !tool.autoInstall))
const officeReady = computed(() => officeTools.value.some((tool) => tool.status.available))
const officeSummary = computed(() => {
  if (officeReady.value)
    return officeTools.value
      .filter((tool) => tool.status.available)
      .map((tool) => tool.label)
      .join('、')
  if (officeTools.value.some((tool) => tool.checking || tool.probeState === 'pending')) return '正在检测转换工具…'
  if (officeTools.value.some((tool) => tool.probeState === 'error')) return '未能完成检测，请重新检测'
  return officeTools.value.map((tool) => tool.label).join('、') + '，安装任一即可'
})
const hasMissingTools = computed(() => primaryTools.value.some((tool) => tool.probeState === 'unavailable'))
const updateBusy = computed(() => updaterStore.installing || updaterStore.checking || updaterStore.saving)
const currentAppVersion = computed(
  () => updaterStore.status?.currentVersion || diagnostic.value.version || packageVersion || '开发版',
)
const updateTargetLabel = computed(() => updaterStore.status?.targetPath || '检查更新后显示')
const updateLastCheckedLabel = computed(
  () => updaterStore.status?.lastCheckedAt || updaterStore.config.lastCheckedAt || '尚未检查',
)
const isSkippedLatest = computed(() => {
  const latest = updaterStore.status?.latestVersion || ''
  const skipped = updaterStore.status?.skippedVersion || updaterStore.config.skippedVersion || ''
  return Boolean(latest && skipped && latest === skipped)
})

watch(
  () => updaterStore.config.mirrorUrl,
  (val) => {
    if (val) mirrorUrlDraft.value = val
  },
)

function formatMegabytes(bytes) {
  return `${(Number(bytes || 0) / 1_048_576).toFixed(1)} MB`
}

async function checkUpdateNow() {
  const res = await updaterStore.checkForUpdate()
  if (!res.ok) {
    ElMessage.error(res.error || '检查更新失败，请稍后重试')
    return
  }
  if (res.data?.hasUpdate) {
    ElMessage.success(`发现新版本 v${res.data.latestVersion}`)
  } else {
    ElMessage.success(`当前已是最新版本 (v${res.data?.currentVersion || currentAppVersion.value})`)
  }
}

async function switchUpdateSource(nextSource) {
  const saved = await updaterStore.saveConfig({ source: nextSource })
  if (!saved.ok) {
    ElMessage.error(saved.error || '切换更新途径失败')
    return
  }
  await checkUpdateNow()
}

async function switchToAlternateSourceAndCheck() {
  const nextSource = updaterStore.activeSource === 'mirror' ? 'github' : 'mirror'
  await switchUpdateSource(nextSource)
}

async function saveMirrorAndCheck() {
  const clean = (mirrorUrlDraft.value || '').trim()
  if (clean && !clean.startsWith('https://')) {
    ElMessage.warning('自有发布源地址必须以 https:// 开头')
    return
  }
  const saved = await updaterStore.saveConfig({
    source: 'mirror',
    mirrorUrl: clean || DEFAULT_MIRROR_URL,
  })
  if (!saved.ok) {
    ElMessage.error(saved.error || '保存发布源地址失败')
    return
  }
  mirrorUrlDraft.value = saved.data?.mirrorUrl || DEFAULT_MIRROR_URL
  await checkUpdateNow()
}

async function saveUpdateAutoCheck(value) {
  const saved = await updaterStore.saveConfig({ autoCheck: Boolean(value) })
  if (!saved.ok) {
    ElMessage.error(saved.error || '保存自动检查设置失败')
  }
}

async function installUpdateNow() {
  const res = await updaterStore.installUpdate(true)
  if (!res.ok) {
    ElMessage.error(res.error || '更新安装失败')
    return
  }
  if (!res.data?.willRelaunch) {
    ElMessage.success(res.data?.message || `已更新至 v${res.data?.installedVersion || ''}`)
  }
}

async function skipCurrentUpdate() {
  const ver = updaterStore.status?.latestVersion
  if (!ver) return
  const res = await updaterStore.skipVersion(ver)
  if (res.ok) {
    ElMessage.info(`已忽略 v${ver} 的徽标提醒`)
  }
}

function openUpdateReleasePage() {
  const fallbackUrl =
    updaterStore.activeSource === 'github'
      ? 'https://github.com/muxiaoxiii/docsy/releases'
      : `${(mirrorUrlDraft.value || DEFAULT_MIRROR_URL).replace(/\/+$/, '')}/latest.json`
  openExternalUrl(updaterStore.status?.releaseUrl || updaterStore.status?.assetUrl || fallbackUrl)
}

async function scrollToRequestedSection(section = route?.query?.section) {
  const item = settingsSections.find((entry) => entry.key === section)
  if (!item) return
  await nextTick()
  const target = document.getElementById(item.id)
  if (!target) return
  target.scrollIntoView({ block: 'start' })
  target.tabIndex = -1
  target.focus({ preventScroll: true })
}

watch(
  () => route?.query?.section,
  () => {
    void scrollToRequestedSection()
  },
)
const menuSettingsItems = computed(() =>
  normalizedMenuOrder()
    .map((id) => menuModules.find((item) => item.id === id))
    .filter(Boolean),
)

const tools = reactive([
  {
    name: 'qpdf',
    label: 'qpdf',
    description: '复杂 PDF 的兼容回退、叠加和结构处理',
    status: defaultToolStatus(),
    probeState: 'pending',
    probeError: '',
    checking: false,
    installing: false,
    installingLocal: false,
    removing: false,
    autoInstall: true,
    downloadUrl: 'https://github.com/qpdf/qpdf/releases',
    downloadGuide: 'Windows：选择 qpdf-*-msvc64.zip；macOS：建议直接用 brew install qpdf',
  },
  {
    name: 'poppler',
    label: 'Poppler',
    description: 'PDF 预览渲染和页眉页脚文本检测',
    status: defaultToolStatus(),
    probeState: 'pending',
    probeError: '',
    checking: false,
    installing: false,
    installingLocal: false,
    removing: false,
    autoInstall: true,
    downloadUrl: 'https://github.com/oschwartz10612/poppler-windows/releases',
    downloadGuide: 'Windows：选择最新 Release-*.zip；macOS：建议直接用 brew install poppler',
    runtimeUrl: 'https://aka.ms/vc14/vc_redist.x64.exe',
  },
  {
    name: 'ffmpeg',
    label: 'FFmpeg',
    description: '视频信息读取、抽帧和时间戳水印',
    status: defaultToolStatus(),
    probeState: 'pending',
    probeError: '',
    checking: false,
    installing: false,
    installingLocal: false,
    removing: false,
    autoInstall: true,
    downloadUrl: 'https://github.com/BtbN/FFmpeg-Builds/releases',
    downloadGuide:
      'Windows：选择 ffmpeg-master-latest-win64-gpl.zip（GPL 版，含 drawtext）；macOS：需要时间戳水印时建议 brew install ffmpeg-full',
  },
  {
    name: 'word',
    label: 'Microsoft Word',
    description: 'Word 文件转 PDF 的首选引擎；Windows 使用 COM，macOS 使用 AppleScript',
    status: defaultToolStatus(),
    probeState: 'pending',
    probeError: '',
    checking: false,
    installing: false,
    installingLocal: false,
    removing: false,
    autoInstall: false,
    downloadUrl: 'https://www.microsoft.com/microsoft-365/word',
  },
  {
    name: 'wps',
    label: 'WPS Writer',
    description: 'Windows 下 Word 不可用时的第二转换引擎，使用 WPS COM 导出 PDF',
    status: defaultToolStatus(),
    probeState: 'pending',
    probeError: '',
    checking: false,
    installing: false,
    installingLocal: false,
    removing: false,
    autoInstall: false,
    downloadUrl: 'https://www.wps.cn/',
  },
  {
    name: 'libreoffice',
    label: 'LibreOffice',
    description: 'Word 文件转 PDF 的备用引擎；没有 Word 或 Word 转换失败时使用',
    status: defaultToolStatus(),
    probeState: 'pending',
    probeError: '',
    checking: false,
    installing: false,
    installingLocal: false,
    removing: false,
    autoInstall: false,
    downloadUrl: 'https://www.libreoffice.org/download/',
  },
])

const diagnostic = ref({
  version: '',
  os: '',
  arch: '',
  qpdf: null,
  poppler: null,
  ffmpeg: null,
})

function defaultToolStatus() {
  return {
    available: false,
    path: null,
    version: null,
    install_hint: '',
    managed: false,
    source: 'missing',
  }
}

async function loadSettings() {
  const data = await appStore.loadSettings({ force: true })
  if (data) {
    settings.value = { ...settings.value, ...data }
    settings.value.menu_visibility = settings.value.menu_visibility || {}
    settings.value.menu_order = Array.isArray(settings.value.menu_order) ? settings.value.menu_order : []
    settings.value.libreoffice_path = settings.value.libreoffice_path || ''
    settings.value.tool_manifest_url = settings.value.tool_manifest_url || ''
    settings.value.custom_gh_proxies = Array.isArray(settings.value.custom_gh_proxies)
      ? settings.value.custom_gh_proxies
      : []
    settings.value.selected_gh_proxy = settings.value.selected_gh_proxy || 'auto'
  }
}

let settingsSaveQueue = Promise.resolve()

function enqueueSettingsSave(task) {
  const run = settingsSaveQueue.then(task, task)
  settingsSaveQueue = run.catch(() => {})
  return run
}

function isValidManifestUrl(manifestUrl) {
  return !manifestUrl || manifestUrl.startsWith('https://')
}

function isValidLibreOfficePath(loPath) {
  return !loPath || loPath.startsWith('/') || /^[A-Za-z]:[\\/]/.test(loPath)
}

function buildPayload({ preserveInvalidTextInputs = false } = {}) {
  const manifestUrl = (settings.value.tool_manifest_url || '').trim()
  const loPath = (settings.value.libreoffice_path || '').trim()
  return {
    ...appStore.settings,
    ...settings.value,
    menu_visibility: { ...(settings.value.menu_visibility || {}) },
    menu_order: normalizedMenuOrder(),
    libreoffice_path:
      preserveInvalidTextInputs && !isValidLibreOfficePath(loPath)
        ? appStore.settings.libreoffice_path || null
        : loPath || null,
    tool_manifest_url:
      preserveInvalidTextInputs && !isValidManifestUrl(manifestUrl)
        ? appStore.settings.tool_manifest_url || null
        : manifestUrl || null,
    custom_gh_proxies: settings.value.custom_gh_proxies || [],
    selected_gh_proxy: settings.value.selected_gh_proxy || null,
  }
}

async function saveSettings(options = {}) {
  const silent = Boolean(options && typeof options === 'object' && !('target' in options) && options.silent)
  const manifestUrl = (settings.value.tool_manifest_url || '').trim()
  if (!isValidManifestUrl(manifestUrl)) {
    ElMessage.warning('工具清单地址必须使用以 https:// 开头的安全地址')
    return false
  }
  const loPath = (settings.value.libreoffice_path || '').trim()
  if (!isValidLibreOfficePath(loPath)) {
    ElMessage.warning('LibreOffice 路径格式不正确，应以 / 或盘符（如 C:\\ 或 C:/）开头')
    return false
  }

  savingSettings.value = true
  try {
    const payload = buildPayload()
    const result = await enqueueSettingsSave(() => tauriCallSafe('set_app_settings', { settings: payload }))
    if (result.ok) {
      settings.value = {
        ...settings.value,
        ...payload,
        libreoffice_path: payload.libreoffice_path || '',
        tool_manifest_url: payload.tool_manifest_url || '',
      }
      appStore.applySettingsPatch(payload)
      window.dispatchEvent(new CustomEvent('docsy-settings-updated', { detail: payload }))
      if (!silent) ElMessage.success('设置已保存')
      return true
    } else {
      ElMessage.error(userFacingError(result.error, '保存设置失败'))
      return false
    }
  } finally {
    savingSettings.value = false
  }
}

async function persistMenuSettings() {
  const payload = buildPayload({ preserveInvalidTextInputs: true })
  appStore.applySettingsPatch({
    menu_visibility: payload.menu_visibility,
    menu_order: payload.menu_order,
  })
  const result = await enqueueSettingsSave(() => tauriCallSafe('set_app_settings', { settings: payload }))
  if (result.ok) {
    appStore.applySettingsPatch(payload)
    window.dispatchEvent(new CustomEvent('docsy-settings-updated', { detail: payload }))
  } else {
    ElMessage.error(userFacingError(result.error, '保存菜单设置失败'))
  }
}

function normalizedMenuOrder() {
  const knownIds = new Set(menuModules.map((item) => item.id))
  const current = Array.isArray(settings.value.menu_order) ? settings.value.menu_order : []
  const ordered = current.filter((id) => knownIds.has(id))
  for (const id of defaultMenuOrder()) {
    if (!ordered.includes(id)) ordered.push(id)
  }
  return ordered
}

function moveMenuItem(index, delta) {
  const order = normalizedMenuOrder()
  const target = index + delta
  if (target < 0 || target >= order.length) return
  const next = [...order]
  ;[next[index], next[target]] = [next[target], next[index]]
  settings.value.menu_order = next
  void persistMenuSettings()
}

function resetMenuOrder() {
  settings.value.menu_order = defaultMenuOrder()
  void persistMenuSettings()
}

function isMenuVisible(id) {
  return (settings.value.menu_visibility || {})[id] !== false
}

function setMenuVisible(id, value) {
  settings.value.menu_visibility = {
    ...(settings.value.menu_visibility || {}),
    [id]: Boolean(value),
  }
  void persistMenuSettings()
}

async function checkTools() {
  if (checkingTools.value) return
  checkingTools.value = true
  try {
    await Promise.all(platformTools.value.map(checkTool))
    syncDiagnosticToolStatus()
  } finally {
    checkingTools.value = false
  }
}

async function checkTool(tool) {
  if (!tool || tool.checking) return
  tool.checking = true
  tool.probeState = 'checking'
  tool.probeError = ''
  try {
    const result = await tauriCallSafe('check_external_tool', { toolName: tool.name })
    if (result.ok && typeof result.data?.available === 'boolean') {
      tool.status = result.data
      tool.probeState = result.data?.available ? 'available' : 'unavailable'
    } else {
      tool.status = defaultToolStatus()
      tool.probeState = 'error'
      tool.probeError = result.error || '工具检测调用失败'
    }
  } finally {
    tool.checking = false
  }
}

async function loadManagedToolsDir() {
  const result = await tauriCallSafe('get_managed_tools_dir')
  if (result.ok) {
    managedToolsDir.value = result.data
  }
}

async function loadDiagnostic() {
  const result = await tauriCallSafe('get_diagnostic_info')
  if (result.ok) {
    diagnostic.value = { ...diagnostic.value, ...result.data }
  }
}

function syncDiagnosticToolStatus() {
  for (const name of ['qpdf', 'poppler', 'ffmpeg']) {
    const tool = tools.find((t) => t.name === name)
    if (tool) {
      diagnostic.value[name] = {
        available: tool.status.available,
        version: tool.status.version,
      }
    }
  }
}

async function installTool(name) {
  const tool = tools.find((t) => t.name === name)
  if (isMac) {
    if (tool) tool.installing = true
    const ok = await installToolViaTerminal(name, tool?.label || name)
    if (!ok) {
      if (tool) tool.installing = false
      return
    }
    let checks = 0
    const timer = setInterval(async () => {
      checks++
      if (tool) await checkTool(tool)
      let ready = Boolean(tool?.status?.available)
      if (ready && name === 'ffmpeg') {
        const capability = await tauriCallSafe('check_ffmpeg')
        ready = capability.ok && capability.data?.has_drawtext
      }
      if (ready || checks > 150) {
        clearInterval(timer)
        activeInstallTimers.delete(timer)
        if (tool) tool.installing = false
        await loadDiagnostic()
      }
    }, 2000)
    activeInstallTimers.add(timer)
    return
  }
  if (tool) tool.installing = true
  const result = await tauriCallSafe('install_external_tool', { toolName: name })
  if (result.ok) {
    ElMessage.success(result.data || '安装完成')
    await checkTools()
    await loadDiagnostic()
  } else {
    ElMessage.error(userFacingError(result.error, '安装失败'))
  }
  if (tool) tool.installing = false
}

async function installToolFromPackage(name) {
  const selected = await open({
    multiple: false,
    filters: [{ name: '工具包', extensions: ['zip', '7z'] }],
  })
  if (!selected) return

  const tool = tools.find((t) => t.name === name)
  if (tool) tool.installingLocal = true
  const result = await tauriCallSafe('install_external_tool_from_package', {
    toolName: name,
    packagePath: selected,
  })
  if (result.ok) {
    ElMessage.success(result.data || '安装完成')
    await checkTools()
    await loadDiagnostic()
  } else {
    ElMessage.error(userFacingError(result.error, '安装失败'))
  }
  if (tool) tool.installingLocal = false
}

async function openLogDir() {
  const result = await tauriCallSafe('open_log_dir')
  if (!result.ok) {
    ElMessage.error(userFacingError(result.error, '无法打开日志目录'))
  }
}

async function openLogFile() {
  const result = await tauriCallSafe('open_log_file')
  if (!result.ok) {
    ElMessage.error(userFacingError(result.error, '无法打开日志文件'))
  }
}

async function sendLogEmail() {
  if (composingLogEmail.value) return
  composingLogEmail.value = true
  try {
    const result = await tauriCallSafe('compose_log_email')
    if (result.ok) {
      if (result.data?.attached) ElMessage.success(result.data.message)
      else ElMessage.warning(result.data?.message || '已打开邮件草稿和日志位置')
    } else {
      ElMessage.error(userFacingError(result.error, '无法创建日志邮件'))
    }
  } finally {
    composingLogEmail.value = false
  }
}

async function openManagedToolsDir() {
  const result = await tauriCallSafe('open_managed_tools_dir')
  if (!result.ok) {
    ElMessage.error(userFacingError(result.error, '无法打开工具目录'))
  }
}

function openToolsPage() {
  openExternalUrl(DOCSY_TOOLS_URL)
}

function runOnboardingWizard() {
  window.dispatchEvent(new CustomEvent('open-onboarding-modal'))
}

async function removeManagedTool(tool) {
  try {
    await ElMessageBox.confirm(
      `清除 Docsy 托管的 ${tool.label}？清除后将使用系统已安装的版本（如有）。`,
      '清除托管工具',
      { confirmButtonText: '清除', cancelButtonText: '取消', type: 'warning' },
    )
  } catch {
    return
  }
  tool.removing = true
  try {
    const result = await tauriCallSafe('remove_managed_tool', { toolName: tool.name })
    if (result.ok) {
      ElMessage.success(result.data || '已清除')
      await checkTool(tool)
    } else {
      ElMessage.error(userFacingError(result.error, '清除失败'))
    }
  } finally {
    tool.removing = false
  }
}

async function openToolDownload(tool) {
  await openToolDownloadWithGuide(tool.name, tool.downloadUrl, tool.label)
}

async function runProxySpeedTest() {
  testingProxies.value = true
  try {
    const res = await tauriCallSafe('test_github_proxies')
    if (res.ok && Array.isArray(res.data)) {
      proxyResults.value = res.data
      ElMessage.success('测速完成')
    } else {
      ElMessage.warning('测速未完成或返回异常')
    }
  } catch (err) {
    ElMessage.error(userFacingError(err, '测速失败'))
  } finally {
    testingProxies.value = false
  }
}

function isProxySelected(p) {
  if (settings.value.selected_gh_proxy === 'direct' && p.isDirect) return true
  if (settings.value.selected_gh_proxy === p.proxyUrl && !p.isDirect) return true
  return false
}

async function selectSpecificProxy(p) {
  const prev = settings.value.selected_gh_proxy
  settings.value.selected_gh_proxy = p.isDirect ? 'direct' : p.proxyUrl
  const ok = await saveSettings({ silent: true })
  if (!ok) {
    settings.value.selected_gh_proxy = prev
    return
  }
  ElMessage.success(`已将 ${p.name} 设为首选下载通道`)
}

async function addCustomProxy() {
  const url = (newCustomProxy.value || '').trim()
  if (!url) return
  if (!url.startsWith('https://')) {
    ElMessage.warning('出于安全性考虑，自定义代理镜像必须使用以 https:// 开头的地址')
    return
  }
  const prev = Array.isArray(settings.value.custom_gh_proxies) ? [...settings.value.custom_gh_proxies] : []
  if (prev.includes(url)) {
    ElMessage.info('该代理地址已存在')
    return
  }
  settings.value.custom_gh_proxies = [...prev, url]
  const ok = await saveSettings({ silent: true })
  if (!ok) {
    settings.value.custom_gh_proxies = prev
    return
  }
  newCustomProxy.value = ''
  ElMessage.success('已添加自定义代理镜像')
  runProxySpeedTest()
}

async function removeCustomProxy(url) {
  const prevProxies = Array.isArray(settings.value.custom_gh_proxies) ? [...settings.value.custom_gh_proxies] : []
  const prevSelected = settings.value.selected_gh_proxy
  settings.value.custom_gh_proxies = prevProxies.filter((u) => u !== url)
  if (prevSelected === url) {
    settings.value.selected_gh_proxy = 'auto'
  }
  const ok = await saveSettings({ silent: true })
  if (!ok) {
    settings.value.custom_gh_proxies = prevProxies
    settings.value.selected_gh_proxy = prevSelected
    return
  }
  proxyResults.value = proxyResults.value.filter((p) => p.proxyUrl !== url)
  ElMessage.success('已移除自定义代理')
}

async function loadExtensionsStatus() {
  loadingExtensions.value = true
  try {
    const res = await tauriCallSafe('get_extensions_status')
    if (res.ok && Array.isArray(res.data)) {
      extensionsList.value = res.data
    }
  } finally {
    loadingExtensions.value = false
  }
}

async function installDocsyExtension(extensionId) {
  extLoadingMap[extensionId] = 'download'
  try {
    const res = await tauriCallSafe('install_docsy_extension', {
      extensionId,
      source: extensionDownloadSource.value,
    })
    if (res.ok && res.data) {
      ElMessage.success(`${res.data.name} 下载并解压完成`)
      await loadExtensionsStatus()
    } else {
      ElMessage.error(userFacingError(res.error, '扩展下载安装失败'))
    }
  } finally {
    extLoadingMap[extensionId] = ''
  }
}

async function installDocsyExtensionFromPackage(extensionId) {
  const filters =
    extensionId === 'cli'
      ? [{ name: 'CLI 扩展压缩包', extensions: ['tar.gz', 'tgz', 'gz', 'zip'] }]
      : [{ name: '浏览器扩展压缩包', extensions: ['zip'] }]
  const selected = await open({ multiple: false, filters })
  if (!selected) return

  extLoadingMap[extensionId] = 'local'
  try {
    const res = await tauriCallSafe('install_docsy_extension_from_package', {
      extensionId,
      packagePath: Array.isArray(selected) ? selected[0] : selected,
    })
    if (res.ok && res.data) {
      ElMessage.success(`${res.data.name} 导入解压成功`)
      await loadExtensionsStatus()
    } else {
      ElMessage.error(userFacingError(res.error, '本地导入扩展失败'))
    }
  } finally {
    extLoadingMap[extensionId] = ''
  }
}

async function removeDocsyExtension(extensionId) {
  extLoadingMap[extensionId] = 'remove'
  try {
    const res = await tauriCallSafe('remove_docsy_extension', { extensionId })
    if (res.ok) {
      ElMessage.success(res.data || '已清除扩展')
      await loadExtensionsStatus()
    } else {
      ElMessage.error(userFacingError(res.error, '清除扩展失败'))
    }
  } finally {
    extLoadingMap[extensionId] = ''
  }
}

async function openExtensionsDir() {
  const res = await tauriCallSafe('open_extensions_dir')
  if (!res.ok) {
    ElMessage.error(userFacingError(res.error, '无法打开扩展目录'))
  }
}

async function copyExtensionPath(value, label) {
  try {
    await navigator.clipboard.writeText(value)
    ElMessage.success(`已复制${label}：${value}`)
  } catch {
    ElMessage.info(`${label}：${value}`)
  }
}

let toolsLoaded = false
let extensionsLoaded = false
async function loadGroup(group) {
  if (group === 'general') return
  if (!toolsLoaded) {
    toolsLoaded = true
    void checkTools()
  }
  if (group === 'components' && !extensionsLoaded) {
    extensionsLoaded = true
    void loadManagedToolsDir()
    void loadExtensionsStatus()
  }
}
watch(activeGroup, loadGroup)
onMounted(() => {
  loadSettings()
  void updaterStore.ensureProgressListener()
  void updaterStore.loadConfig()
  loadDiagnostic()
  void loadGroup(activeGroup.value)
  void scrollToRequestedSection()
})

onUnmounted(() => {
  activeInstallTimers.forEach((timer) => clearInterval(timer))
  activeInstallTimers.clear()
})
</script>

<style scoped>
.section-links button[aria-pressed='true'] {
  background: var(--docsy-primary);
  color: white;
}
.auto-update-row,
.capability {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 13px 2px;
  font-size: 14px;
}
.capability + .capability,
.settings-disclosure {
  border-top: 1px solid var(--docsy-border-subtle);
}
.capability p,
.auto-update-row p,
.component-note,
.last-check {
  margin: 4px 0 0;
  font-size: 12px;
  line-height: 1.6;
  color: var(--docsy-text-muted);
}
.ready-label {
  color: var(--docsy-primary);
  font-size: 13px;
}
.settings-disclosure summary {
  cursor: pointer;
  padding: 12px 0 4px;
  color: var(--docsy-primary);
  font-size: 13px;
}
.settings-disclosure[open] summary {
  margin-bottom: 12px;
}
.section-links {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}
.section-links button {
  background: transparent;
  border: 0;
  border-radius: 6px;
  color: var(--docsy-primary);
  padding: 7px 10px;
  font: inherit;
  font-size: 13px;
  cursor: pointer;
}
.section-links button[aria-pressed='false']:hover,
.section-links button[aria-pressed='false']:focus-visible {
  background: #e3eee8;
}
.settings-section:focus-visible {
  outline: 2px solid var(--docsy-primary);
  outline-offset: -2px;
}
.settings-section {
  scroll-margin-top: 8px;
  margin-bottom: 10px;
  border-color: var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
  box-shadow: var(--docsy-shadow-panel);
}

.proxy-explanation {
  font-size: 13px;
  color: var(--docsy-text-muted);
  margin-bottom: 14px;
  line-height: 1.5;
}

.proxy-selection-row {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-bottom: 16px;
  font-size: 13px;
}

.proxy-selection-row .label {
  color: var(--docsy-text);
  font-weight: 500;
}

.proxy-note {
  margin: -6px 0 14px;
  color: var(--docsy-text-muted);
  font-size: 12px;
  line-height: 1.5;
}

.proxy-results-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
  gap: 12px;
  margin-bottom: 18px;
}

.proxy-result-card {
  padding: 12px 14px;
  border-radius: 8px;
  border: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface);
  display: flex;
  flex-direction: column;
  gap: 6px;
  transition: all 0.2s ease;
}

.proxy-result-card.is-selected {
  border-color: var(--el-color-primary);
  background: color-mix(in srgb, var(--el-color-primary) 8%, var(--docsy-surface));
}

.proxy-card-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.proxy-card-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--docsy-text-strong);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.proxy-card-url {
  font-size: 11px;
  color: var(--docsy-text-muted);
  font-family: ui-monospace, monospace;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.proxy-card-footer {
  margin-top: 4px;
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.selected-badge {
  font-size: 12px;
  font-weight: 600;
  color: var(--el-color-primary);
}

.custom-proxy-box {
  margin-top: 14px;
  padding-top: 14px;
  border-top: 1px dashed var(--docsy-border-subtle);
}

.custom-proxy-title {
  font-size: 13px;
  color: var(--docsy-text);
  margin-bottom: 6px;
  font-weight: 500;
}

.custom-proxy-tip {
  font-size: 12px;
  color: var(--docsy-text-muted);
  margin-bottom: 10px;
  line-height: 1.4;
}

.custom-proxy-input-row {
  display: flex;
  gap: 8px;
}

.custom-proxy-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 10px;
}

.custom-tag {
  font-family: ui-monospace, monospace;
}

.settings-section :deep(.el-card__header) {
  padding-block: 10px;
  padding-inline: 18px;
  background: color-mix(in srgb, var(--docsy-surface-muted) 72%, transparent);
}

.settings-section :deep(.el-card__body) {
  padding-block: 12px;
  padding-inline: 18px;
  overflow: visible;
}

.card-header-title {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.update-mono {
  font-family: var(--docsy-font-mono);
}

.update-summary-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
  gap: 10px;
  margin-bottom: 12px;
}

.update-stat-cell {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 10px 12px;
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
  min-width: 0;
}

.update-stat-label {
  font-size: 11px;
  color: var(--docsy-text-muted);
}

.update-stat-value {
  font-size: 12.5px;
  color: var(--docsy-text-strong);
}

.update-path {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.update-error-alert {
  margin-bottom: 12px;
  border-radius: var(--docsy-radius);
}

.update-error-body {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px 12px;
  font-size: 12.5px;
}

.update-available-panel {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px;
  margin-bottom: 12px;
  border-radius: var(--docsy-radius);
  border: 1px solid color-mix(in srgb, var(--docsy-primary) 42%, var(--docsy-border-subtle));
  background: color-mix(in srgb, var(--docsy-primary-soft) 55%, var(--docsy-surface-elevated));
}

.update-available-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
}

.update-available-title-group {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.update-available-title {
  font-size: 14px;
  color: var(--docsy-primary);
}

.update-asset-meta {
  font-size: 11.5px;
  color: var(--docsy-text-muted);
}

.update-release-notes {
  margin: 0;
  padding: 10px 12px;
  max-height: 150px;
  overflow-y: auto;
  white-space: pre-wrap;
  word-break: break-word;
  font-family: inherit;
  font-size: 12px;
  line-height: 1.55;
  color: var(--docsy-text);
  background: var(--docsy-surface);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
}

.update-progress-box {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.update-progress-meta {
  display: flex;
  justify-content: space-between;
  font-size: 12px;
  color: var(--docsy-text);
}

.update-actions-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.update-skip-btn {
  margin-left: auto;
}

.update-latest-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px 12px;
  padding: 10px 12px;
  margin-bottom: 12px;
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
  font-size: 12.5px;
  color: var(--docsy-text);
}

.update-source-config {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding-top: 12px;
  border-top: 1px dashed var(--docsy-border-subtle);
}

.update-source-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px;
}

.update-source-label {
  font-size: 13px;
  font-weight: 500;
  color: var(--docsy-text);
}

.update-mirror-box {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px 12px;
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
}

.update-mirror-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px;
}

.update-mirror-label {
  font-size: 12px;
  font-weight: 500;
  color: var(--docsy-text);
}

.update-mirror-presets {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.update-mirror-input-row {
  display: flex;
  gap: 8px;
}

.update-source-hint {
  font-size: 12px;
  line-height: 1.5;
  color: var(--docsy-text-muted);
}

.card-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.card-header-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  justify-content: flex-end;
}

.managed-dir {
  margin-bottom: 12px;
  padding: 8px 10px;
  color: var(--docsy-text);
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  font-size: 12px;
  word-break: break-all;
}

.tool-list {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
}

.tool-item {
  min-width: 0;
  padding: 14px;
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
}

.tool-info {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 4px;
}

.tool-name {
  font-weight: 600;
  font-size: 14px;
}

.tool-detail {
  display: flex;
  flex-direction: column;
  gap: 12px;
  font-size: 12px;
  color: var(--docsy-text-muted);
  word-break: break-all;
}

.tool-desc {
  margin: 4px 0;
  font-size: 12px;
  color: var(--docsy-text);
}

.tool-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 12px;
}

.menu-order-list {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}

.menu-order-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 12px;
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
}

.menu-order-actions {
  display: flex;
  gap: 8px;
}

.install-hint {
  font-size: 12px;
  color: var(--docsy-text-muted);
}

.form-hint {
  margin-left: 8px;
  font-size: 12px;
  color: var(--docsy-text-muted);
}

.diag-actions {
  margin-top: 12px;
  display: flex;
  gap: 8px;
}

.diagnostic-hint {
  margin: 8px 0 0;
  color: var(--docsy-text-muted);
  font-size: 12px;
}

.quick-setup-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 16px;
  margin-bottom: 12px;
  background: var(--docsy-primary-soft);
  border: 1px solid color-mix(in srgb, var(--docsy-primary) 26%, transparent);
  border-radius: var(--docsy-radius);
}

.quick-setup-text {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.quick-setup-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--docsy-text);
}

.quick-setup-desc {
  font-size: 12px;
  color: var(--docsy-text-muted);
}

.section-desc {
  font-size: 13px;
  color: var(--docsy-text-muted);
  margin: 0 0 12px;
}

.tools-risk-alert {
  margin-bottom: 12px;
  border-radius: var(--docsy-radius);
}

.tools-risk-alert :deep(.el-alert__title) {
  font-size: 13px;
}

.tools-risk-alert :deep(.el-alert__content) {
  font-size: 12.5px;
  line-height: 1.65;
  color: var(--docsy-text);
}

@media (max-width: 760px) {
  .settings-view {
    padding: 16px;
  }

  .card-header,
  .tool-item {
    align-items: flex-start;
    flex-direction: column;
  }

  .tool-list,
  .menu-order-list {
    grid-template-columns: 1fr;
  }

  .menu-order-item {
    align-items: flex-start;
    flex-direction: column;
  }

  .menu-order-actions {
    align-self: stretch;
  }

  .menu-order-actions .el-button {
    flex: 1;
  }

  .diag-actions {
    flex-wrap: wrap;
  }

  :deep(.el-form-item) {
    align-items: stretch;
    flex-direction: column;
  }

  :deep(.el-form-item__label) {
    justify-content: flex-start;
    width: auto !important;
  }
}

.tool-item {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 6px;
}
.tool-info {
  flex-wrap: wrap;
  min-height: 24px;
}
.tool-actions {
  gap: 8px;
}
.tool-actions > .install-hint {
  flex-basis: 100%;
}
.tool-actions + .tool-actions {
  margin-top: 0;
}
.tool-actions > .remove-tool-action {
  margin-left: auto;
}
.card-header-actions :deep(.el-button + .el-button),
.menu-order-actions :deep(.el-button + .el-button),
.diag-actions :deep(.el-button + .el-button) {
  margin-left: 0;
}
</style>
