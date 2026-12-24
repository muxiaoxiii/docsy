<template>
  <div
    ref="workbenchRef"
    class="hf-workbench"
    :class="{
      'has-document': showPreviewPanel,
      'is-evidence-dragging': evidenceDragging,
      'is-list-reordering': listReordering,
    }"
  >
    <div v-if="evidenceDragging" class="evidence-drop-overlay">
      <div class="evidence-drop-message">
        {{ workflowMode === 'split' ? '松开以导入合并证据 PDF' : '松开以导入 PDF、Word 或图片' }}
      </div>
    </div>
    <section class="hf-panel" ref="hfPanelRef">
      <div class="section-head">
        <div>
          <h3>{{ workflowTitle }}</h3>
          <p v-if="!showPreviewPanel" class="hint">{{ workflowHint }}</p>
        </div>
        <div class="section-actions">
          <ClearFileListButton
            v-if="overlayFiles.length || mergedImportPlans.length || mergedImportPlan || failedDocumentImports.length"
            :disabled="evidenceListBusy || truePreviewLoading || quickCleanupRunning"
            @clear="clearEvidenceFiles"
          />
          <el-button
            v-if="workflowMode !== 'split'"
            :type="overlayFiles.length || mergedImportPlans.length || mergedImportPlan ? undefined : 'primary'"
            :plain="!(overlayFiles.length || mergedImportPlans.length || mergedImportPlan)"
            :loading="importingEvidence"
            :disabled="evidenceListBusy"
            @click="selectOverlayFiles"
            >{{ splitImportButtonText }}</el-button
          >
          <el-button
            v-if="
              workflowMode !== 'merge' &&
              (workflowMode !== 'split' || mergedImportPlans.length || mergedImportPlan || overlayFiles.length)
            "
            :type="overlayFiles.length || mergedImportPlans.length || mergedImportPlan ? undefined : 'primary'"
            :plain="!(overlayFiles.length || mergedImportPlans.length || mergedImportPlan)"
            :loading="importingMergedPdf"
            :disabled="evidenceListBusy"
            @click="() => importMergedPdfAsEvidence()"
            >{{ mergedImportButtonText }}</el-button
          >
        </div>
      </div>

      <div v-if="mergedOperationStatus" class="local-processing" role="status" aria-live="polite" aria-atomic="true">
        <strong>{{ mergedOperationStatus.title }}</strong>
        <p>{{ mergedOperationStatus.description }}</p>
      </div>
      <div v-if="overlaying" class="local-processing">
        <p>{{ overlayProgressText }}</p>
      </div>
      <div v-if="deepDetecting" class="local-processing">
        <p>{{ detectionProgressText || '正在检测页眉页脚...' }}</p>
      </div>

      <section v-if="failedDocumentImports.length && workflowMode !== 'split'" class="import-recovery" role="status">
        <strong>部分文件尚未加入证据队列</strong>
        <p>
          补充 PDF 或移除失败项后再执行，避免遗漏证据。Word 可在 Word／WPS 中另存为 PDF；图片可在“图片排版”中生成
          PDF。原文件和已添加文件都会保留。
        </p>
        <div v-for="failure in failedDocumentImports" :key="failure.path" class="import-recovery-item">
          <span
            ><strong>{{ fileName(failure.path) }}</strong
            >：{{ failure.error }}</span
          >
          <el-button size="small" :disabled="importingEvidence || overlaying" @click="addManualEvidencePdf(failure)"
            >添加转换后的 PDF</el-button
          >
          <el-button
            size="small"
            text
            type="danger"
            :disabled="importingEvidence || overlaying"
            @click="failedDocumentImports = failedDocumentImports.filter((item) => item.path !== failure.path)"
            >移除此文件</el-button
          >
        </div>
      </section>

      <nav v-if="showProcessingControls" class="evidence-steps" aria-label="证据处理步骤">
        <button
          v-for="(label, i) in ['文件顺序', '页面与页码', '输出设置']"
          :key="label"
          type="button"
          :aria-pressed="stage === i"
          @click="stage = i"
        >
          <span>{{ i + 1 }}</span>{{ label }}
        </button>
      </nav>
      <div v-if="showSessionSummary" class="session-summary">
        <div class="summary-item">
          <span>证据文件</span>
          <strong>{{ overlayFiles.length }}</strong>
        </div>
        <div class="summary-item">
          <span>总页数</span>
          <strong>{{ totalOverlayPages || '-' }}</strong>
        </div>
        <div class="summary-item">
          <span>页眉样例</span>
          <strong>{{ firstHeaderPreview || '不插入' }}</strong>
        </div>
        <div class="summary-item">
          <span>页码样例</span>
          <strong>{{ firstFooterPreview || '不插入' }}</strong>
        </div>
      </div>

      <div
        v-if="workflowMode === 'split' && !mergedImportPlans.length && !mergedImportPlan && !overlayFiles.length"
        class="split-empty-block"
      >
        <WorkspaceEmptyState
          scene="evidence"
          title="导入合并证据 PDF"
          description="导入 PDF → 检测页段 → 核对名称与页段 → 确认拆分。"
        >
          <template #actions>
            <el-button
              type="primary"
              plain
              :loading="importingMergedPdf"
              :disabled="evidenceListBusy"
              @click="() => importMergedPdfAsEvidence()"
              >选择文件</el-button
            >
          </template>
        </WorkspaceEmptyState>
      </div>
      <div v-if="showSplitResultActions" class="split-result-actions">
        <div>
          <div class="block-title">拆分结果：{{ overlayFiles.length }} 个证据文件</div>
          <p class="hint">已按确认页段输出。下表可核对每份证据的来源页段；如需重新合并，请使用“分项证据合并”。</p>
          <p class="path-text">输出文件夹：{{ overlayOutputDir }}</p>
        </div>
        <div v-if="workflowMode !== 'split'" class="plan-actions">
          <el-button size="small" @click="selectSplitReplacementOutputDir">输出文件夹</el-button>
          <el-button size="small" @click="openHeaderFooterSettings">设置页眉页脚</el-button>
          <el-button
            size="small"
            type="primary"
            :loading="overlaying"
            :disabled="!canApplySplitReplacement"
            @click="applySplitHeaderFooterReplacement"
          >
            生成处理后文件
          </el-button>
        </div>
      </div>

      <div v-show="stage === 1" v-if="showExistingHeaderFooterControls" class="rule-block existing-hf-block">
        <div class="block-title-row">
          <div class="block-title">原页眉页脚</div>
          <div class="block-actions">
            <el-button
              size="small"
              plain
              :disabled="evidenceListBusy || quickCleanupRunning"
              @click="keepAllExistingElements"
              >一键保留</el-button
            >
            <el-button
              size="small"
              plain
              :disabled="evidenceListBusy || quickCleanupRunning"
              @click="ignoreAllExistingElements"
              >一键忽略</el-button
            >
            <el-button
              size="small"
              plain
              :disabled="evidenceListBusy || quickCleanupRunning || !hasDetectedExistingHeaderFooter"
              @click="markRemoveExistingHeaderFooter"
              >标记删除</el-button
            >
            <el-button
              size="small"
              class="stable-action-button"
              type="danger"
              plain
              :disabled="evidenceListBusy || quickCleanupRunning"
              :aria-busy="quickCleanupRunning"
              @click="immediateDeleteExistingHeaderFooter"
            >
              <span class="stable-button-content" :class="{ 'is-loading': quickCleanupRunning }">
                <span>立即删除</span>
                <span v-if="quickCleanupRunning" class="internal-progress-spinner" aria-hidden="true"></span>
              </span>
            </el-button>
            <el-button
              size="small"
              type="primary"
              plain
              class="stable-action-button"
              :disabled="evidenceListBusy || quickCleanupRunning"
              :aria-busy="deepDetecting"
              @click="deepDetectAllHeaderFooter"
            >
              <span class="stable-button-content" :class="{ 'is-loading': deepDetecting }">
                <span>检测现有页眉页脚</span>
                <span v-if="deepDetecting" class="internal-progress-spinner" aria-hidden="true"></span>
              </span>
            </el-button>
          </div>
        </div>
        <p class="hint">
          需要识别原页眉页脚时，请手动点击“检测现有页眉页脚”。检测会扫描文件，大文件耗时较长，当前无法准确预估剩余时间。
        </p>
        <div class="existing-summary-grid">
          <button
            type="button"
            class="summary-pill"
            :disabled="evidenceListBusy || quickCleanupRunning || !existingHeaderCount"
            @click="openExistingElements('header')"
          >
            <span>原页眉</span>
            <strong>{{ existingHeaderCount }}</strong>
          </button>
          <button
            type="button"
            class="summary-pill"
            :disabled="evidenceListBusy || quickCleanupRunning || !existingFooterCount"
            @click="openExistingElements('footerText')"
          >
            <span>原页脚</span>
            <strong>{{ existingFooterCount }}</strong>
          </button>
          <button
            type="button"
            class="summary-pill"
            :disabled="evidenceListBusy || quickCleanupRunning || !existingPageNumberCount"
            @click="openExistingElements('pageNumber')"
          >
            <span>原页码</span>
            <strong>{{ existingPageNumberCount }}</strong>
          </button>
          <button
            v-if="existingRemovalCount"
            type="button"
            class="summary-pill warning active"
            :disabled="evidenceListBusy || quickCleanupRunning"
            @click="openExistingElements('delete')"
          >
            <span>待删除</span>
            <strong>{{ existingRemovalCount }}</strong>
          </button>
          <button
            v-if="existingEditCount"
            type="button"
            class="summary-pill active"
            :disabled="evidenceListBusy || quickCleanupRunning"
            @click="openExistingElements('edit')"
          >
            <span>待编辑</span>
            <strong>{{ existingEditCount }}</strong>
          </button>
        </div>
      </div>

      <div v-if="showProcessingControls" v-show="stage === 1" class="rule-block">
        <div class="block-title">页面处理</div>
        <div class="rule-grid compact-options">
          <div class="rule-item">
            <label
              >A4 规范化<HelpTooltip content="小页面居中补白到 A4，超过 A4 的页面才等比缩小；会尽量保留原 PDF 内容层。"
            /></label>
            <el-switch v-model="normalizeA4" active-text="启用" inactive-text="关闭" />
          </div>
          <div class="rule-item">
            <label>A4 纸张方向<HelpTooltip content="只决定 A4 纸张方向，不改变原内容朝向" /></label>
            <el-select v-model="a4Orientation" :disabled="!normalizeA4">
              <el-option label="保持原页方向" value="preserve" />
              <el-option label="纵向" value="portrait" />
              <el-option label="横向" value="landscape" />
            </el-select>
          </div>
          <div class="rule-item">
            <label
              >内容旋转<HelpTooltip
                content="默认不旋转；自动模式选择能保留更大内容的方向。仅按当前选择执行，纸张方向本身不会触发内容旋转。"
            /></label>
            <el-select v-model="a4ContentRotation" :disabled="!normalizeA4">
              <el-option label="不旋转" value="none" />
              <el-option label="自动适配纸张" value="auto" />
              <el-option label="顺时针 90°" value="clockwise" />
              <el-option label="逆时针 90°" value="counterclockwise" />
              <el-option label="旋转 180°" value="180" />
            </el-select>
          </div>
          <div class="rule-item">
            <label>安全边距（mm）<HelpTooltip content="mm，默认四周保留 10 mm；内容过大时等比缩小" /></label>
            <el-input-number
              v-model="a4ContentMarginMm"
              :disabled="!normalizeA4"
              :min="0"
              :max="30"
              :step="1"
              :precision="1"
            />
          </div>
          <div class="rule-item">
            <label
              >删除批注对象<HelpTooltip
                content="删除高亮、划线、手绘、图形、文字评论及关联弹窗；保留印章和签名控件，合并时压平其外观。已压平进正文的标记无法按批注对象删除。"
            /></label>
            <el-switch v-model="removeAnnotations" active-text="启用" inactive-text="关闭" />
          </div>
          <div class="rule-item">
            <label>优化体积<HelpTooltip content="无损重建：导入先优化加快处理，导出结果就地收尾；原件不动" /></label>
            <el-switch v-model="optimizeSizeEnabled" active-text="启用" inactive-text="关闭" />
          </div>
        </div>
      </div>

      <div v-if="showProcessingControls" v-show="stage === 1" ref="insertRulesRef" class="rule-block">
        <div class="block-title-row">
          <div class="block-title">插入新页眉、页脚、页码</div>
          <el-switch v-model="insertHeaderFooterEnabled" active-text="启用" inactive-text="关闭" />
        </div>
        <div v-if="insertHeaderFooterEnabled" class="hf-control-bar">
          <div class="hf-control-left">
            <span class="hf-control-label">证据编号起始</span>
            <el-input-number
              :key="`evidence-start-${evidenceStartKey}`"
              v-model="evidenceStartModel"
              :min="0"
              :max="9999"
              size="small"
              controls-position="right"
              style="width: 120px"
            />
            <el-tooltip
              content="各条页眉规则默认跟随；也可在规则内单独覆盖。页码起始在各页码规则内设置"
              placement="top"
            >
              <el-icon class="hf-control-info"><InfoFilled /></el-icon>
            </el-tooltip>
          </div>
          <div class="hf-control-center">
            <el-button size="small" :disabled="!insertHeaderFooterEnabled" @click="pageNumberRulesVisible = true">
              分段与例外{{ totalPageNumberExceptionCount ? `（${totalPageNumberExceptionCount}）` : '' }}
            </el-button>
            <el-button size="small" :disabled="!editUndoStack.length" @click="undoEdit">撤销内容修改</el-button>
            <el-button size="small" :disabled="!editRedoStack.length" @click="redoEdit">重做</el-button>
          </div>
          <div class="hf-control-right">
            <el-checkbox :key="`apply-${globalToggleKey}`" v-model="globalApplyModel" size="small"
              >应用到全部证据</el-checkbox
            >
          </div>
        </div>
        <HeaderFooterRuleFields
          :key="`inline-${headerRuleRenderKey}`"
          v-if="insertHeaderFooterEnabled"
          :files="globalApplyEnabled ? overlayRows : selectedOverlayFile ? [selectedOverlayFile] : []"
          :file-index-offset="globalApplyEnabled ? 0 : selectedOverlayIndex"
          :header-date-value="splitNameDateValue"
          :has-header-exceptions="insertExceptions.some((entry) => (entry.kinds || []).includes('header'))"
          ref="inlineHfFieldsRef"
          @header-group-edit="recordHeaderGroupEdit"
          @request-header-numbering="setHeaderNumbering"
          @request-header-rule-change="setHeaderRulePatch"
          :show-rule-editor="false"
          v-model:header-groups="headerGroupsModel"
          v-model:selected-header-group-id="selectedHeaderGroupId"
          v-model:header-mode="headerMode"
          v-model:header-insert-enabled="headerInsertEnabled"
          v-model:header-text="headerText"
          v-model:header-prefix="headerPrefix"
          v-model:header-suffix="headerSuffix"
          v-model:header-align="headerAlign"
          v-model:header-font-size="headerFontSize"
          v-model:header-font-family="headerFontFamily"
          v-model:header-margin-mm="headerMarginMm"
          v-model:header-offset-x-mm="headerOffsetXMm"
          v-model:header-color="headerColor"
          v-model:header-per-file-prefix="headerPerFilePrefix"
          v-model:header-per-file-seq-type="headerPerFileSeqType"
          v-model:header-per-file-seq-start="headerPerFileSeqStart"
          v-model:header-page-start="headerPageStart"
          v-model:header-page-end="headerPageEnd"
          :file-pages="selectedOverlayFile?.pages || 0"
          v-model:footer-text-groups="footerTextGroupsModel"
          v-model:selected-footer-text-group-id="selectedFooterTextGroupId"
          v-model:footer-insert-enabled="footerInsertEnabled"
          v-model:footer-text-content="footerTextContent"
          v-model:footer-text-align="footerTextAlign"
          v-model:footer-text-font-size="footerTextFontSize"
          v-model:footer-text-font-family="footerTextFontFamily"
          v-model:footer-text-margin-mm="footerTextMarginMm"
          v-model:footer-text-offset-x-mm="footerTextOffsetXMm"
          v-model:footer-text-color="footerTextColor"
          v-model:footer-text-page-start="footerTextPageStart"
          v-model:footer-text-page-end="footerTextPageEnd"
          v-model:page-number-groups="pageNumberGroupsModel"
          v-model:numbering-defaults="numberingDefaults"
          v-model:selected-page-number-group-id="selectedPageNumberGroupId"
          v-model:page-number-enabled="footerEnabled"
          v-model:page-number-sequence="pageNumberSequence"
          v-model:page-number-style="pageNumberStyle"
          v-model:page-number-template="pageNumberTemplate"
          v-model:page-number-region="pageNumberRegion"
          v-model:page-number-align="footerAlign"
          v-model:page-number-font-size="footerFontSize"
          v-model:page-number-font-family="footerFontFamily"
          v-model:page-number-margin-mm="footerMarginMm"
          v-model:page-number-offset-x-mm="footerOffsetXMm"
          v-model:page-number-color="footerColor"
          v-model:page-number-duplex-mode="pageNumberDuplexMode"
          :page-number-override-count="pageNumberKindExceptionCount"
          v-model:page-number-show-total="pageNumberShowTotal"
          :page-number-sample-page="previewSamplePage"
          :page-number-sample-total="previewSampleTotal"
          :page-height-mm="previewHeightMm"
          @edit-page-number-rules="pageNumberRulesVisible = true"
          :offset-limit-mm="HORIZONTAL_OFFSET_LIMIT_MM"
        />
        <el-alert
          v-if="insertHeaderFooterEnabled && headerFooterOverflowWarnings.length"
          type="warning"
          :closable="false"
          show-icon
          class="processing-notes"
        >
          <template #title>{{ headerFooterOverflowWarnings.join('；') }}</template>
        </el-alert>
      </div>

      <div v-show="stage === 2" v-if="showProcessingControls" class="rule-block">
        <div class="block-title">输出</div>
        <p v-if="outputMode !== 'files_only'" class="hint">合并时会压平签章外观，合并件不保留原签名的验证功能。请保留原件。</p>
        <div class="rule-grid compact-options">
          <div class="rule-item">
            <label>输出模式</label>
            <el-select v-model="outputMode">
              <el-option label="单文件并合并" value="files_and_merge" />
              <el-option label="仅输出单独证据文件" value="files_only" />
              <el-option label="只生成合并 PDF" value="merge_only" />
            </el-select>
          </div>
          <div class="rule-item merge-row">
            <label>合并文件名</label>
            <MergeFileNameField
              v-model="mergeFileName"
              :files="overlayFiles"
              :disabled="outputMode === 'files_only' || overlaying"
              fallback="合并证据.pdf"
            />
          </div>
          <div v-if="outputMode !== 'files_only'" class="rule-item duplex-item">
            <el-checkbox v-model="duplexSeparate">双面打印分隔模式</el-checkbox>
            <el-checkbox v-if="duplexSeparate" v-model="duplexCountBlankPages">空白分隔页计入页码和目录</el-checkbox>
            <HelpTooltip
              label="双面打印分隔"
              content="奇数页证据末尾补一页用于双面打印。不计入时补页不写页眉页脚；计入时补页也应用页面规则，并写入目录。"
            />
          </div>
          <div v-if="outputMode === 'files_only'" class="rule-item suffix-item">
            <el-checkbox v-model="fileSuffixEnabled">添加后缀</el-checkbox>
            <el-input
              v-model="fileSuffixText"
              :disabled="!fileSuffixEnabled"
              placeholder="后缀文字"
              style="width: 140px"
            />
          </div>
        </div>
      </div>

      <div v-show="stage === 2" v-if="showProcessingControls && outputMode !== 'files_only'" class="rule-block">
        <div class="block-title">PDF 书签</div>
        <div class="rule-grid bookmark-rule-grid">
          <div class="rule-item rule-item--control-only">
            <el-checkbox v-model="bookmarkEnabled">添加书签</el-checkbox>
          </div>
          <div class="rule-item rule-item--control-only">
            <el-checkbox v-model="bookmarkRemoveExisting">删除已有书签</el-checkbox>
          </div>
          <div v-if="bookmarkEnabled" class="rule-item">
            <label>书签文字</label>
            <el-radio-group v-model="bookmarkLabelSource">
              <el-radio value="header">用页眉文字</el-radio>
              <el-radio value="filename">用文件名</el-radio>
            </el-radio-group>
          </div>
        </div>
      </div>

      <div v-show="stage === 2" v-if="showProcessingControls && outputMode !== 'files_only'" class="rule-block">
        <div class="preset-bar">
          <div class="preset-label">
            <strong>处理预设</strong>
            <span>应用后立即用于本次处理</span>
          </div>
          <el-select v-model="selectedProcessingPresetId" placeholder="选择预设" class="preset-select">
            <el-option-group label="内置预设">
              <el-option
                v-for="preset in builtInProcessingPresets"
                :key="preset.id"
                :label="preset.name"
                :value="preset.id"
              />
            </el-option-group>
            <el-option-group v-if="userProcessingPresets.length" label="我的预设">
              <el-option
                v-for="preset in userProcessingPresets"
                :key="preset.id"
                :label="preset.name"
                :value="preset.id"
              />
            </el-option-group>
          </el-select>
          <el-button :disabled="!selectedProcessingPresetId" @click="applySelectedProcessingPreset">应用</el-button>
          <el-button type="primary" plain @click="saveCurrentProcessingPreset">保存当前设置</el-button>
          <el-dropdown v-if="selectedUserPreset" trigger="click" @command="handlePresetCommand">
            <el-button>管理</el-button>
            <template #dropdown>
              <el-dropdown-menu
                ><el-dropdown-item command="rename">重命名</el-dropdown-item
                ><el-dropdown-item command="delete" divided>删除</el-dropdown-item></el-dropdown-menu
              >
            </template>
          </el-dropdown>
        </div>
      </div>

      <div v-show="stage === 2" v-if="showProcessingControls" class="toolbar">
        <el-button :disabled="evidenceListBusy || !overlayFiles.length" @click="selectOverlayOutputDir"
          >更改输出文件夹</el-button
        >
        <el-button :disabled="evidenceListBusy || !overlayFiles.length" @click="openPlannedOutputDir"
          >打开文件夹</el-button
        >
        <el-button
          :disabled="evidenceListBusy || !overlayFiles.length"
          @click="refreshOverlayPageCounts"
          :loading="checkingOverlayPages"
          >刷新页数</el-button
        >
        <el-button
          v-if="workflowMode === 'merge'"
          :loading="exportingCatalog"
          :disabled="evidenceListBusy || exportingCatalog || !overlayFiles.length"
          @click="exportEvidenceCatalog"
          >按当前列表导出目录</el-button
        >
        <el-button type="primary" @click="applyHeaderFooter" :loading="overlaying" :disabled="!canApplyOverlay">
          {{ processButtonText }}
        </el-button>
        <FileContinueMenu
          v-if="completedMergePath"
          :paths="[completedMergePath]"
          source="证据合并"
          exclude="evidence-merge"
          :disabled="overlaying"
          label="继续处理合并文件"
        />
        <FileContinueMenu
          v-if="completedEvidencePaths.length"
          :paths="completedEvidencePaths"
          source="分项证据处理"
          exclude="evidence-merge"
          :disabled="overlaying"
          label="继续处理分项文件"
        />
      </div>
      <el-alert
        v-if="filenameExtractionErrors.length"
        type="warning"
        :closable="false"
        show-icon
        :title="`页眉有 ${filenameExtractionErrors.length} 项待修正，请打开逐文件编辑或原规则查看`"
        :description="filenameExtractionErrors.slice(0, 3).join('；')"
      />
      <div v-show="stage === 2" v-if="showProcessingControls && overlayOutputDir" class="path-text">
        {{ overlayOutputDir }}
      </div>
      <div v-show="stage === 2" v-if="showProcessingControls && overlayFiles.length" class="output-plan">
        <span>单文件输出：{{ plannedOutputDir }}</span>
        <span v-if="outputMode !== 'files_only'">合并输出：{{ plannedMergeOutputPath }}</span>
        <span v-if="outputMode === 'merge_only'">合并完成后会清理中间单文件副本</span>
      </div>
      <el-alert v-if="showRuleActionNotes" type="warning" :closable="false" show-icon class="processing-notes">
        <template #title>{{ processingNotes.join('；') }}</template>
      </el-alert>

      <div v-if="mergedImportPlans.length > 1" class="split-batch-toolbar">
        <span>{{ mergedImportPlans.length }} 份源文件</span>
        <el-button :disabled="mergedBatchBusy || !pendingDetectionCount" @click="detectAllMergedImports"
          >检测未完成文件</el-button
        >
        <el-button :disabled="mergedBatchBusy || !allSplitCleanupCount" @click="openSplitCleanup('all')"
          >清除标记</el-button
        >
        <el-button type="primary" :disabled="mergedBatchBusy || !reviewedPlanCount" @click="splitReviewedMergedImports"
          >拆分已核对（{{ reviewedPlanCount }}）</el-button
        >
        <el-button v-if="batchRunning" :disabled="batchStopRequested" @click="requestStopMergedBatch">{{
          batchStopRequested ? '当前文件完成后停止' : '停止后续任务'
        }}</el-button>
      </div>
      <section
        v-for="filePlan in mergedImportPlans"
        :key="filePlan.inputPath"
        class="split-source-group"
        :class="{ 'is-active': filePlan === mergedImportPlan }"
      >
        <div class="split-source-header">
          <button
            type="button"
            class="split-source-name"
            :disabled="mergedBatchBusy"
            @click="activateMergedImportPlan(filePlan)"
          >
            <strong>{{ fileName(filePlan.inputPath) }}</strong>
            <span :title="filePlan.inputPath">{{ filePlan.inputPath }}</span>
          </button>
          <el-tag
            size="small"
            :type="
              filePlan.splitError || filePlan.detectionError
                ? 'warning'
                : filePlan.splitStatus === 'complete'
                  ? 'success'
                  : 'info'
            "
            >{{ mergedPlanStatus(filePlan) }}</el-tag
          >
          <el-button
            text
            size="small"
            :disabled="mergedBatchBusy"
            :aria-label="'移除 ' + fileName(filePlan.inputPath)"
            title="仅移出列表，不删除文件"
            @click="removeMergedImportPlan(filePlan)"
            ><el-icon><Delete /></el-icon
          ></el-button>
        </div>
        <div class="split-source-summary">
          <span
            >{{ filePlan.totalPages || '—' }} 页 · {{ filePlan.totalPages ? filePlan.items.length : '—' }} 个页段</span
          >
          <el-checkbox
            v-if="
              mergedImportPlans.length > 1 &&
              filePlan.items.length &&
              filePlan.totalPages &&
              filePlan.splitStatus !== 'complete'
            "
            v-model="filePlan.reviewed"
            :disabled="mergedBatchBusy"
            >已核对本文件</el-checkbox
          >
          <el-button
            v-if="filePlan !== mergedImportPlan && !filePlan.splitRequest"
            size="small"
            :disabled="mergedBatchBusy"
            @click="activateMergedImportPlan(filePlan)"
            >展开核对</el-button
          >
        </div>
        <div v-if="mergedImportPlan === filePlan && !filePlan.splitRequest" class="merged-import-plan">
          <fieldset :disabled="mergedBatchBusy" style="border: 0; padding: 0; margin: 0; min-width: 0">
            <div class="plan-head split-plan-head">
              <div class="split-plan-title">
                <div class="block-title">
                  拆分方案 <el-tag size="small" type="info">{{ mergedPlanStatus(mergedImportPlan) }}</el-tag>
                </div>
                <div class="split-plan-utilities">
                  <el-popover trigger="click" title="拆分说明" :width="300">
                    <template #reference><el-button text aria-label="查看拆分帮助">帮助</el-button></template>
                    <p>可直接手动分段，也可先检测已有页眉。核对各段首尾后再确认拆分；清除标记只作用于输出副本。</p>
                  </el-popover>
                  <el-button text @click="cancelMergedImportPlan">取消</el-button>
                </div>
              </div>
              <div class="plan-actions split-plan-actions">
                <el-button
                  :type="mergedImportPlan.pagesAnalyzed ? undefined : 'primary'"
                  :plain="!mergedImportPlan.pagesAnalyzed"
                  :loading="detectingMergedImport"
                  @click="() => detectMergedImportPlan()"
                  >{{ mergedImportPlan.pagesAnalyzed ? '重新检测' : '检测页段' }}</el-button
                >
                <el-button @click="splitOptionsVisible = true">输出设置</el-button>
                <el-button
                  type="primary"
                  class="split-confirm"
                  :loading="splittingMergedImport"
                  :disabled="mergedBatchBusy || !mergedImportPlan.items.length || !mergedImportPlan.totalPages"
                  @click="() => executeMergedImportPlan()"
                >
                  确认拆分
                </el-button>
              </div>
            </div>
            <div v-if="mergedImportPlan.pagesAnalyzed" class="existing-summary-grid split-summary-grid">
              <button
                type="button"
                class="summary-pill is-actionable"
                :disabled="!mergedImportPlan.pagesAnalyzed || mergedBatchBusy"
                @click="openSplitCleanup()"
              >
                <span>可清除元素 · 选择</span
                ><strong
                  >{{ mergedImportPlan.pagesAnalyzed ? mergedImportPlan.cleanupCandidates?.length || 0 : '—'
                  }}<el-icon aria-hidden="true"><ArrowRight /></el-icon
                ></strong>
              </button>
              <button
                type="button"
                class="summary-pill is-actionable"
                :disabled="!mergedImportPlan.pagesAnalyzed || mergedBatchBusy"
                @click="openSplitCleanup()"
              >
                <span>已选清除 · 调整</span
                ><strong
                  >{{ mergedImportPlan.cleanupCandidates?.filter((candidate) => candidate.selected).length || 0
                  }}<el-icon aria-hidden="true"><ArrowRight /></el-icon
                ></strong>
              </button>
            </div>
            <el-dialog v-model="splitOptionsVisible" title="输出设置" width="640px" append-to-body>
              <div class="split-name-options">
                <div class="block-title">
                  输出文件夹 <el-button size="small" @click="selectMergedImportOutputDir">更改</el-button>
                </div>
                <p class="path-text">{{ mergedImportPlan.outputDir }}</p>
                <div class="block-title">文件命名</div>
                <div class="rule-grid compact-options">
                  <div class="rule-item">
                    <label>前缀</label>
                    <el-input v-model="splitNamePrefix" placeholder="可选" />
                  </div>
                  <div class="rule-item">
                    <label>后缀</label>
                    <el-input v-model="splitNameSuffix" placeholder="例如 [YYYYMMDD]、-[YYYYMMDD]、[##]" />
                  </div>
                  <div class="rule-item">
                    <label>日期值</label>
                    <el-input v-model="splitNameDateValue" placeholder="YYYYMMDD" />
                  </div>
                  <div class="rule-item">
                    <label>分隔符</label>
                    <el-select v-model="splitNameSeparator">
                      <el-option label="-" value="-" />
                      <el-option label="_" value="_" />
                      <el-option label="空格" value=" " />
                      <el-option label="无" value="" />
                      <el-option label="自定义" value="custom" />
                    </el-select>
                  </div>
                  <div class="rule-item" v-if="splitNameSeparator === 'custom'">
                    <label>自定义分隔符</label>
                    <el-input v-model="splitNameCustomSeparator" placeholder="输入分隔符" />
                  </div>
                </div>
              </div>
              <div class="split-options-row">
                <div class="block-title">拆分选项</div>
                <el-checkbox v-model="removeBlankPages">删除空白页</el-checkbox
                ><HelpTooltip
                  content="勾选后移除确认空白的页面。Docsy 分隔页带专属标记；其他页面保守检查，含批注、表单或无法解析内容的页会保留。默认不删除。"
                />
                <el-tooltip content="仅移除无可视内容的空白页，输出页数可能减少。"
                  ><span class="hint">说明</span></el-tooltip
                >
              </div>
              <template #footer
                ><el-button type="primary" @click="splitOptionsVisible = false">完成</el-button></template
              >
            </el-dialog>
            <div
              class="split-plan-feedback"
              :class="{ 'has-warning': splitActionableWarnings.length }"
              role="status"
              aria-live="polite"
            >
              <el-tooltip
                :content="splitActionableWarnings.join('；')"
                :disabled="!splitActionableWarnings.length"
                placement="top"
                :show-after="400"
              >
                <span>{{
                  splitActionableWarnings.length
                    ? `${splitActionableWarnings.length} 项待核对：${splitActionableWarnings[0]}`
                    : '表内单击编辑页码，双击页码跳转预览；右侧预览按钮点击即刻刷新。'
                }}</span>
              </el-tooltip>
            </div>
            <section v-if="mergedImportPlan.items.length" class="split-ranges-section" aria-label="证据页段">
              <div class="block-title-row">
                <div class="block-title">证据页段</div>
                <div class="merged-range-tools">
                  <el-button
                    size="small"
                    :disabled="mergedBatchBusy"
                    @click="insertMergedImportRangeAfter(selectedMergedImportIndex)"
                    >新增页段</el-button
                  >
                  <el-button size="small" :disabled="mergedBatchBusy" @click="openMergedRangeBatch()"
                    >批量分段…</el-button
                  >
                  <el-button
                    size="small"
                    :disabled="mergedBatchBusy || !mergedImportGaps.length"
                    @click="fillMergedImportGaps"
                    >补齐空缺</el-button
                  >
                </div>
              </div>
              <el-table
                class="range-table"
                :data="mergedImportPlan.items"
                :row-key="splitRangeRowKey"
                size="small"
                border
                :row-class-name="mergedReorderRowClass"
                @row-click="handleMergedImportRowClick"
                @sort-change="sortMergedImportItems"
              >
                <el-table-column width="42" align="center">
                  <template #default="{ $index }">
                    <button
                      type="button"
                      class="table-drag-handle"
                      :data-merged-reorder-index="$index"
                      title="拖动调整页段顺序"
                      @pointerdown.stop="startMergedReorder($index, $event)"
                      @pointermove.stop="moveMergedReorder"
                      @pointerup.stop="finishMergedReorder"
                      @pointercancel.stop="resetMergedReorder"
                    >
                      <el-icon><Rank /></el-icon>
                    </button>
                  </template>
                </el-table-column>
                <el-table-column label="文件名" prop="name" sortable="custom" min-width="110">
                  <template #default="{ row, $index }">
                    <div class="merged-name-cell" @click.stop="selectMergedImportRange(row, null)">
                      <el-input
                        v-model="row.name"
                        size="small"
                        :aria-label="'第 ' + ($index + 1) + ' 段文件名'"
                        @focus="selectMergedImportRange(row, null)"
                      />
                      <span class="merged-output-name" :title="splitOutputNamePreview(row, $index) + '.pdf'"
                        >{{
                          row.pageStart == null || row.pageEnd == null ? '待设置页码' : mergedImportSourceText(row)
                        }}
                        · {{ mergedImportRangePageCount(row) || '—' }} 页 ·
                        {{ splitOutputNamePreview(row, $index) }}.pdf</span
                      >
                    </div>
                  </template>
                </el-table-column>
                <el-table-column label="PDF 起止页" prop="pageStart" sortable="custom" width="176">
                  <template #default="{ row, $index }">
                    <div class="merged-page-range" @click.stop>
                      <SplitRangeBoundaryInput
                        :value="row.pageStart == null ? null : Number(row.pageStart)"
                        :max="mergedImportPlan.totalPages || 999999"
                        :label="'第 ' + ($index + 1) + ' 段起始页'"
                        navigable
                        @focus="selectMergedImportRange(row, null)"
                        @navigate="selectMergedImportRange(row, 'start')"
                        @commit="(value) => onMergedRangeStartChanged(row, value)"
                      />
                      <span>–</span>
                      <SplitRangeBoundaryInput
                        :value="row.pageEnd == null ? null : Number(row.pageEnd)"
                        :max="mergedImportPlan.totalPages || 999999"
                        :label="'第 ' + ($index + 1) + ' 段结束页'"
                        navigable
                        @focus="selectMergedImportRange(row, null)"
                        @navigate="selectMergedImportRange(row, 'end')"
                        @commit="(value) => onMergedRangeEndChanged(row, value)"
                      />
                    </div>
                    <div class="range-jumps">
                      <button type="button" @click.stop="selectMergedImportRange(row, 'start')">看首页</button>
                      <button type="button" @click.stop="selectMergedImportRange(row, 'end')">看末页</button>
                    </div>
                  </template>
                </el-table-column>
                <el-table-column v-if="widePanel" label="页数" prop="pageCount" sortable="custom" width="68">
                  <template #default="{ row }">{{ mergedImportRangePageCount(row) || '-' }}</template>
                </el-table-column>
                <el-table-column label="操作" width="68" fixed="right" align="center">
                  <template #default="{ row, $index }">
                    <div class="merged-range-actions" @click.stop>
                      <el-dropdown
                        trigger="click"
                        @command="(command) => handleMergedRangeCommand(command, row, $index)"
                      >
                        <el-button size="small" :aria-label="'第 ' + ($index + 1) + ' 段更多操作'">更多</el-button>
                        <template #dropdown>
                          <el-dropdown-menu>
                            <el-dropdown-item command="insert">在此段后新增</el-dropdown-item>
                            <el-dropdown-item command="batch" :disabled="mergedImportRangePageCount(row) < 2"
                              >分成多段…</el-dropdown-item
                            >
                            <el-dropdown-item command="remove" :disabled="mergedImportPlan.items.length <= 1" divided>{{
                              row.pageStart == null || row.pageEnd == null ? '删除待设置行' : '删除页段，页面并入相邻段'
                            }}</el-dropdown-item>
                          </el-dropdown-menu>
                        </template>
                      </el-dropdown>
                    </div>
                  </template>
                </el-table-column>
              </el-table>
            </section>
            <el-empty v-else description="读取 PDF 页数后即可手动分段，也可检测已有页眉" :image-size="96">
              <template #image
                ><DocletSprite :size="96" :motion="detectingMergedImport ? 'review' : 'waiting'"
              /></template>
            </el-empty>
          </fieldset>
        </div>
        <div v-if="filePlan.splitRequest" class="split-source-results">
          <div class="block-title-row">
            <DocletSprite v-if="filePlan.splitStatus === 'complete'" :size="48" motion="celebrate" />
            <strong>已输出 {{ filePlan.outputs?.length || 0 }} 个文件</strong>
            <el-button size="small" @click="openWorkbenchPath(filePlan.outputDir, '无法打开输出文件夹')"
              >打开文件夹</el-button
            >
            <FileContinueMenu
              :paths="(filePlan.outputs || []).map((item) => item.outputPath)"
              source="证据拆分"
              size="small"
              :disabled="mergedBatchBusy"
            />
            <el-button
              v-if="filePlan.splitStatus !== 'complete'"
              size="small"
              type="primary"
              :disabled="mergedBatchBusy"
              @click="retryMergedPlan(filePlan)"
              >重试未完成页段</el-button
            >
            <el-button
              v-if="filePlan.splitStatus !== 'complete' && !filePlan.outputs?.length"
              size="small"
              :disabled="mergedBatchBusy"
              @click="reopenMergedImportPlan(filePlan)"
              >重新核对</el-button
            >
          </div>
          <p class="path-text">{{ filePlan.outputDir }}</p>
          <el-table v-if="filePlan.outputs?.length" :data="filePlan.outputs" size="small" border>
            <el-table-column label="输出文件" min-width="180"
              ><template #default="{ row }"
                ><el-button link @click="openWorkbenchPath(row.outputPath, '无法打开输出文件')">{{
                  fileName(row.outputPath)
                }}</el-button></template
              ></el-table-column
            >
            <el-table-column label="来源页段" width="110"
              ><template #default="{ row }">{{ row.pageStart }}–{{ row.pageEnd }}</template></el-table-column
            >
          </el-table>
          <el-alert
            v-if="filePlan.splitWarnings?.length"
            :title="filePlan.splitWarnings.join('；')"
            type="warning"
            :closable="false"
          />
        </div>
        <el-alert v-if="filePlan.splitError" :title="filePlan.splitError" type="error" :closable="false" />
      </section>
      <ExistingPdfElementsDialog
        v-model:visible="splitCleanupVisible"
        :rows="splitCleanupRows"
        cleanup-only
        @change="changeSplitCleanupDecision"
        @preview="previewSplitCleanupElement"
      />

      <el-dialog
        v-model="keepConflictDialogVisible"
        title="原件保留与新内容重叠确认"
        width="820px"
        append-to-body
        :close-on-click-modal="false"
        :before-close="cancelKeepConflictConfirm"
      >
        <div class="keep-conflict-dialog-body">
          <el-alert type="warning" :closable="false" show-icon style="margin-bottom: 12px">
            <template #title>
              检测到以下
              {{ keepConflictList.length }}
              处在保留原件内容的同时配置了新插入。为避免同一区域文字叠放破损版面，请确认各文件的处理方式：
            </template>
          </el-alert>
          <div class="keep-conflict-toolbar">
            <el-button size="small" type="primary" plain @click="batchSetKeepConflictAction('suppress')">
              全部跳过新插入（推荐防叠字）
            </el-button>
            <el-button size="small" type="warning" plain @click="batchSetKeepConflictAction('overlap')">
              全部继续重叠插入
            </el-button>
            <el-button size="small" type="danger" plain @click="batchSetKeepConflictAction('delete')">
              全部改为删除原件留新内容
            </el-button>
          </div>
          <el-table :data="keepConflictList" border size="small" max-height="360px">
            <el-table-column prop="fileName" label="文件" min-width="170" show-overflow-tooltip />
            <el-table-column prop="regionLabel" label="区域" width="76" align="center">
              <template #default="{ row }">
                <el-tag size="small" :type="row.region === 'header' ? 'primary' : 'warning'">{{
                  row.regionLabel
                }}</el-tag>
              </template>
            </el-table-column>
            <el-table-column prop="existingText" label="原件保留文字" min-width="160" show-overflow-tooltip />
            <el-table-column prop="newText" label="计划新插入" min-width="160" show-overflow-tooltip />
            <el-table-column label="处理方式" width="210" align="center">
              <template #default="{ row }">
                <el-select v-model="row.action" size="small" style="width: 100%">
                  <el-option label="跳过新插入（防叠字）" value="suppress" />
                  <el-option label="继续重叠插入" value="overlap" />
                  <el-option label="删除原件留新内容" value="delete" />
                </el-select>
              </template>
            </el-table-column>
          </el-table>
        </div>
        <template #footer>
          <el-button @click="cancelKeepConflictConfirm">取消处理</el-button>
          <el-button type="primary" @click="confirmKeepConflictDecisions">确认并开始处理</el-button>
        </template>
      </el-dialog>

      <el-alert
        v-if="existingBookmarkCount > 0 && existingBookmarkAlertVisible"
        title="检测到已有书签"
        type="warning"
        show-icon
        closable
        @close="existingBookmarkAlertVisible = false"
        class="bookmark-alert"
      >
        <template #default>
          <span>{{ existingBookmarkCount }} 个文件包含已有书签，新书签会叠加在已有书签上。</span>
          <el-button
            size="small"
            type="warning"
            :loading="clearingBookmarks"
            :disabled="evidenceListBusy || clearingBookmarks"
            @click="clearExistingBookmarks"
            style="margin-left: 8px"
          >
            清除已有书签
          </el-button>
        </template>
      </el-alert>

      <div v-if="showProcessingControls && stage === 0" class="queue-intro">
        <span>选择文件预览，拖动序号调整顺序</span>
        <el-button size="small" text :aria-pressed="showDetails" @click="showDetails = !showDetails">
          {{ showDetails ? '精简列表' : '查看全部列' }}
        </el-button>
      </div>
      <el-table
        v-show="!showProcessingControls || stage === 0"
        v-if="overlayFiles.length && !(workflowMode === 'split' && mergedImportPlans.length)"
        :data="overlayRows"
        :row-key="(row) => row.path"
        size="small"
        border
        ref="overlayTableRef"
        class="overlay-table"
        :row-class-name="overlayReorderRowClass"
        @row-click="handlePreviewRowClick"
        @sort-change="sortOverlayFiles"
      >
        <el-table-column type="expand" width="36">
          <template #default="{ row, $index }">
            <div class="content-subrows">
              <template
                v-for="contentRows in [contentRowsForFile(row, $index)]"
                :key="`${row.path}:${contentRows.length}`"
              >
                <el-table :data="contentRows" size="small" border class="content-subtable" @click.stop>
                  <el-table-column label="类型" width="80">
                    <template #default="{ row: cr }">
                      <span class="content-kind-tag" :class="`source-${cr.source}`">{{
                        contentKindLabel(cr.kind)
                      }}</span>
                    </template>
                  </el-table-column>
                  <el-table-column label="文本" min-width="200">
                    <template #default="{ row: cr }">
                      <el-input
                        v-if="editingContentRowId === `${row.path}|${cr.id}`"
                        v-model="editingContentRowValue"
                        size="small"
                        @click.stop
                        @blur="cr.source === 'existing' ? cancelContentRowEdit() : finishContentRowEdit(row, cr)"
                        @keyup.enter="finishContentRowEdit(row, cr)"
                      />
                      <el-tooltip
                        v-else
                        :content="displayContentRowText(row, $index, cr) || '-'"
                        placement="top"
                        :show-after="300"
                        :disabled="!displayContentRowText(row, $index, cr)"
                      >
                        <span
                          class="editable-text"
                          :class="{ 'content-deleted': cr.status === 'pending-delete' }"
                          @dblclick.stop="startContentRowEdit(row, cr)"
                          >{{ displayContentRowText(row, $index, cr) || '-' }}</span
                        >
                      </el-tooltip>
                    </template>
                  </el-table-column>
                  <el-table-column label="状态" width="80">
                    <template #default="{ row: cr }">
                      <el-tag size="small" :type="contentStatusTagType(cr.status)">
                        {{ contentStatusLabel(cr.status) }}
                      </el-tag>
                    </template>
                  </el-table-column>
                  <el-table-column label="操作" width="84">
                    <template #default="{ row: cr }">
                      <el-button
                        v-if="cr.source === 'existing' && cr.status !== 'existing'"
                        link
                        size="small"
                        :disabled="evidenceListBusy"
                        @click.stop="cancelExistingDecision(row, cr)"
                      >
                        <el-icon><RefreshLeft /></el-icon>
                      </el-button>
                      <el-button
                        v-if="cr.source === 'new'"
                        :disabled="evidenceListBusy || contentGroupCount(row, cr.kind) <= 1"
                        :title="
                          contentGroupCount(row, cr.kind) <= 1
                            ? '至少保留一条规则，可在上方关闭此项'
                            : globalApplyEnabled
                              ? '删除全局规则，会影响全部证据'
                              : '删除此规则'
                        "
                        link
                        size="small"
                        type="danger"
                        @click.stop="removeContentRowNew(row, cr)"
                      >
                        <el-icon><Delete /></el-icon>
                      </el-button>
                      <el-button
                        v-if="cr.source === 'existing'"
                        link
                        size="small"
                        type="danger"
                        :disabled="evidenceListBusy"
                        @click.stop="removeContentRowExisting(row, cr)"
                      >
                        <el-icon><Delete /></el-icon>
                      </el-button>
                    </template>
                  </el-table-column>
                </el-table>
              </template>
            </div>
          </template>
        </el-table-column>
        <el-table-column width="44" align="center" class-name="index-drag-col">
          <template #default="{ $index }">
            <span class="index-drag-cell">
              <span class="index-number">{{ $index + 1 }}</span>
              <button
                type="button"
                class="table-drag-handle index-drag-overlay"
                :data-reorder-index="$index"
                title="拖动调整处理顺序"
                :disabled="evidenceListBusy"
                @pointerdown.stop="!evidenceListBusy && startOverlayReorder($index, $event)"
                @pointermove.stop="moveOverlayReorder"
                @pointerup.stop="finishOverlayReorder"
                @pointercancel.stop="resetOverlayReorder"
              >
                <el-icon><Rank /></el-icon>
              </button>
            </span>
          </template>
        </el-table-column>
        <el-table-column
          label="文件"
          prop="name"
          sortable="custom"
          min-width="120"
          show-overflow-tooltip
          :tooltip-props="{ placement: 'right' }"
        >
          <template #default="{ row, $index }">
            <button
              class="file-link"
              type="button"
              :data-reorder-index="$index"
              :title="row.path"
              @click.stop="handlePreviewRowClick(row)"
            >
              {{ row.name }}
            </button>
            <div v-if="!showDetails" class="file-facts">
              {{ row.pages || '—' }} 页 · {{ filePageRangeText(row, $index) }}
              <span v-if="workflowMode === 'split'"> · {{ sourceRangeText(row) }}</span>
            </div>
          </template>
        </el-table-column>
        <el-table-column v-if="showDetails" label="页眉 / 页脚" min-width="260">
          <template #default="{ row, $index }">
            <el-input
              v-if="editingContentRowId && editingContentRowId.startsWith(`${row.path}|`)"
              v-model="editingContentRowValue"
              size="small"
              @click.stop
              @blur="finishMainColumnContentEdit(row)"
              @keyup.enter="finishMainColumnContentEdit(row)"
            />
            <div v-else class="file-content-summary">
              <div v-for="line in fileContentSummary(row, $index)" :key="line.region" class="file-content-line">
                <span class="file-content-label">{{ line.label }}</span>
                <span v-if="!line.entries.length" class="file-content-empty">—</span>
                <span
                  v-for="entry in line.entries"
                  :key="entry.id"
                  class="file-content-entry"
                  :title="entry.title"
                  @dblclick.stop="startContentRowEdit(row, entry.row)"
                >
                  <template v-if="entry.row.source === 'existing'">
                    <span v-if="entry.row.status === 'pending-edit'">{{ entry.text }} </span>
                    <span class="file-content-old"
                      >（<span
                        :class="{ 'content-deleted': ['pending-delete', 'pending-edit'].includes(entry.row.status) }"
                        >{{ entry.oldText }}</span
                      >）</span
                    >
                  </template>
                  <template v-else>{{ entry.text }}</template>
                </span>
              </div>
            </div>
          </template>
        </el-table-column>
        <el-table-column v-if="showDetails" label="页数" prop="pages" sortable="custom" width="70">
          <template #default="{ row }">{{ row.pages || '-' }}</template>
        </el-table-column>
        <el-table-column label="状态" prop="statusText" sortable="custom" width="100">
          <template #default="{ row }">
            <el-tooltip v-if="row.statusDetail" :content="row.statusDetail" placement="right" :show-after="300">
              <el-tag :type="row.statusType || 'info'" size="small">
                {{ row.statusText || '待处理' }}
              </el-tag>
            </el-tooltip>
            <el-tag v-else :type="row.statusType || 'info'" size="small">
              {{ row.statusText || '待处理' }}
            </el-tag>
          </template>
        </el-table-column>
        <el-table-column v-if="showDetails" label="页码（页序）" prop="pageRange" sortable="custom" min-width="155">
          <template #default="{ row, $index }"
            ><span :title="'输出页码范围（合并文件中的页面顺序）'">{{ filePageRangeText(row, $index) }}</span></template
          >
        </el-table-column>
        <el-table-column
          v-if="showDetails && workflowMode === 'split'"
          label="来源页段"
          prop="sourceRange"
          sortable="custom"
          width="105"
        >
          <template #default="{ row }">{{ sourceRangeText(row) }}</template>
        </el-table-column>
        <el-table-column label="操作" width="110" fixed="right">
          <template #default="{ row, $index }">
            <el-button link size="small" title="打开原文件" aria-label="打开原文件" @click.stop="openEvidenceFile(row)"
              >↗</el-button
            >
            <el-button
              link
              size="small"
              :disabled="evidenceListBusy || $index === 0"
              title="上移"
              aria-label="上移"
              @click.stop="moveOverlayFile($index, -1)"
            >
              <el-icon><Top /></el-icon>
            </el-button>
            <el-button
              link
              size="small"
              :disabled="evidenceListBusy || $index === overlayRows.length - 1"
              title="下移"
              aria-label="下移"
              @click.stop="moveOverlayFile($index, 1)"
            >
              <el-icon><Bottom /></el-icon>
            </el-button>
            <el-button
              link
              type="danger"
              size="small"
              :disabled="evidenceListBusy"
              title="移除"
              aria-label="移除"
              @click.stop="removeOverlayFile($index)"
            >
              <el-icon><Delete /></el-icon>
            </el-button>
          </template>
        </el-table-column>
      </el-table>

      <div v-if="showProcessingControls && stage < 2" class="stage-next">
        <el-button v-if="stage" @click="stage = 0">返回文件顺序</el-button>
        <el-button type="primary" @click="stage++">{{ stage ? '下一步 · 输出设置' : '下一步 · 页面与页码' }}</el-button>
      </div>
      <div v-if="workflowMode !== 'split' && !overlayFiles.length" class="evidence-empty-block">
        <WorkspaceEmptyState
          scene="evidence"
          title="导入待编排证据文件"
          description="导入 PDF、Word 或静态图片；Word 自动转 PDF，图片经预览后排入 A4，可调整缩放、裁剪和排列，再配置页码与页眉页脚。"
        >
          <template #actions>
            <el-button
              type="primary"
              plain
              :loading="importingEvidence"
              :disabled="overlaying || batchRunning || importingEvidence"
              @click="selectOverlayFiles"
            >
              {{ splitImportButtonText }}
            </el-button>
          </template>
        </WorkspaceEmptyState>
      </div>
    </section>

    <el-dialog v-model="headerFooterSettingsVisible" width="760px" destroy-on-close>
      <template #header>
        <div class="dialog-title-row">
          <span>页眉页脚格式</span>
          <el-checkbox :key="`dialog-apply-${globalToggleKey}`" v-model="globalApplyModel" size="small"
            >全局应用</el-checkbox
          >
          <el-switch v-model="insertHeaderFooterEnabled" active-text="插入" inactive-text="不插入" />
        </div>
      </template>
      <HeaderFooterRuleFields
        :key="`dialog-${headerRuleRenderKey}`"
        :files="globalApplyEnabled ? overlayRows : selectedOverlayFile ? [selectedOverlayFile] : []"
        :file-index-offset="globalApplyEnabled ? 0 : selectedOverlayIndex"
        :header-date-value="splitNameDateValue"
        :has-header-exceptions="insertExceptions.some((entry) => (entry.kinds || []).includes('header'))"
        v-if="insertHeaderFooterEnabled"
        @header-group-edit="recordHeaderGroupEdit"
        @request-header-numbering="setHeaderNumbering"
        @request-header-rule-change="setHeaderRulePatch"
        v-model:header-groups="headerGroupsModel"
        v-model:selected-header-group-id="selectedHeaderGroupId"
        v-model:header-mode="headerMode"
        v-model:header-insert-enabled="headerInsertEnabled"
        v-model:header-text="headerText"
        v-model:header-prefix="headerPrefix"
        v-model:header-suffix="headerSuffix"
        v-model:header-align="headerAlign"
        v-model:header-font-size="headerFontSize"
        v-model:header-font-family="headerFontFamily"
        v-model:header-margin-mm="headerMarginMm"
        v-model:header-offset-x-mm="headerOffsetXMm"
        v-model:header-color="headerColor"
        v-model:header-per-file-prefix="headerPerFilePrefix"
        v-model:header-per-file-seq-type="headerPerFileSeqType"
        v-model:header-per-file-seq-start="headerPerFileSeqStart"
        v-model:header-page-start="headerPageStart"
        v-model:header-page-end="headerPageEnd"
        :file-pages="selectedOverlayFile?.pages || 0"
        v-model:footer-text-groups="footerTextGroupsModel"
        v-model:selected-footer-text-group-id="selectedFooterTextGroupId"
        v-model:footer-insert-enabled="footerInsertEnabled"
        v-model:footer-text-content="footerTextContent"
        v-model:footer-text-align="footerTextAlign"
        v-model:footer-text-font-size="footerTextFontSize"
        v-model:footer-text-font-family="footerTextFontFamily"
        v-model:footer-text-margin-mm="footerTextMarginMm"
        v-model:footer-text-offset-x-mm="footerTextOffsetXMm"
        v-model:footer-text-color="footerTextColor"
        v-model:footer-text-page-start="footerTextPageStart"
        v-model:footer-text-page-end="footerTextPageEnd"
        v-model:page-number-groups="pageNumberGroupsModel"
        v-model:numbering-defaults="numberingDefaults"
        v-model:selected-page-number-group-id="selectedPageNumberGroupId"
        v-model:page-number-enabled="footerEnabled"
        v-model:page-number-sequence="pageNumberSequence"
        v-model:page-number-style="pageNumberStyle"
        v-model:page-number-template="pageNumberTemplate"
        v-model:page-number-region="pageNumberRegion"
        v-model:page-number-align="footerAlign"
        v-model:page-number-font-size="footerFontSize"
        v-model:page-number-font-family="footerFontFamily"
        v-model:page-number-margin-mm="footerMarginMm"
        v-model:page-number-offset-x-mm="footerOffsetXMm"
        v-model:page-number-color="footerColor"
        v-model:page-number-duplex-mode="pageNumberDuplexMode"
        :page-number-override-count="pageNumberKindExceptionCount"
        v-model:page-number-show-total="pageNumberShowTotal"
        :page-number-sample-page="previewSamplePage"
        :page-number-sample-total="previewSampleTotal"
        :page-height-mm="previewHeightMm"
        @edit-page-number-rules="pageNumberRulesVisible = true"
        :offset-limit-mm="HORIZONTAL_OFFSET_LIMIT_MM"
      />
      <template #footer>
        <el-button @click="headerFooterSettingsVisible = false">关闭</el-button>
        <el-button type="primary" @click="applyHeaderFooterSettings">应用到预览</el-button>
      </template>
    </el-dialog>
    <PageNumberRuleDialog
      v-model:visible="pageNumberRulesVisible"
      v-model:exceptions="insertExceptions"
      v-model:groups="pageNumberGroupsModel"
      v-model:selected-group-id="selectedPageNumberGroupId"
      v-model:header-groups="headerGroupsModel"
      v-model:footer-groups="footerTextGroupsModel"
      v-model:selected-header-group-id="selectedHeaderGroupId"
      v-model:selected-footer-group-id="selectedFooterTextGroupId"
      :numbering-defaults="numberingDefaults"
      :files="overlayRows"
    />
    <ExistingPdfElementsDialog
      v-model:visible="existingElementsVisible"
      :rows="existingElementRows"
      :filter="existingElementsFilter"
      @change="handleExistingElementChange"
      @preview="previewExistingElement"
      @jump-to-settings="handleJumpToSettings"
    />

    <div
      v-if="showPreviewPanel"
      class="workbench-resizer"
      role="separator"
      aria-label="调整证据列表与预览宽度"
      aria-orientation="vertical"
      @pointerdown="startWorkbenchResize"
    />

    <BatchSplitDialog
      v-model="mergedRangeBatchVisible"
      :source="mergedRangeBatchSource"
      :initial-mode="mergedRangeBatchMode"
      :initial-page="Number(previewPage)"
      :input-path="mergedImportPlan?.inputPath || ''"
      @apply="applyMergedRangeBatchAndClose"
    />

    <section v-if="showPreviewPanel" class="preview-panel" :style="previewPanelStyle">
      <div class="preview-head">
        <div>
          <div class="preview-heading">
            <h3>{{ truePreview ? '真实预览' : mergedImportPlan ? '原件预览' : '位置预览' }}</h3>
            <div class="zoom-actions">
              <button type="button" :aria-pressed="fitPage" @click="fitPage = !fitPage">
                {{ fitPage ? '适宽' : '整页' }}
              </button>
              <button type="button" aria-label="缩小" :disabled="zoom <= 75" @click="adjustZoom(-25)">−</button>
              <button type="button" title="恢复适宽" @click="adjustZoom(0)">{{ fitPage ? '自动' : zoom + '%' }}</button>
              <button type="button" aria-label="放大" :disabled="zoom >= 250" @click="adjustZoom(25)">+</button>
            </div>
          </div>
          <div class="preview-filename" :title="activePreviewFilePath">
            {{ fileName(activePreviewFilePath) }} · {{ previewPage }} / {{ previewMaxPage }}
          </div>
          <p class="hint">
            {{
              listReordering
                ? '正在调整顺序，松手后更新预览'
                : activePreviewFilePath
                  ? previewHint
                  : '导入 PDF 后显示页面位置预览'
            }}
          </p>
        </div>
        <div v-if="activePreviewFilePath" class="preview-controls">
          <div v-if="mergedImportPlan" class="merged-preview-toolbar">
            <div class="preview-segment-bar" aria-label="当前页所属页段">
              <template v-if="previewPageRange">
                <el-tag size="small" :type="previewPagePositionTag.type" effect="light">
                  {{ previewPagePositionTag.label }}
                </el-tag>
                <span class="preview-segment-range">
                  {{ previewPageRange.pageStart }}–{{ previewPageRange.pageEnd }} 页
                </span>
                <el-input
                  v-model="previewPageRange.name"
                  size="small"
                  class="preview-segment-name-input"
                  placeholder="输入当前段文件名"
                  aria-label="当前预览页所属文件名称"
                  :disabled="mergedImportPlan.splitRequest || mergedBatchBusy"
                  @focus="selectMergedImportRange(previewPageRange, null)"
                />
              </template>
              <template v-else>
                <el-tag size="small" type="warning" effect="light">未分配页</el-tag>
                <span class="preview-segment-range">第 {{ previewPage }} 页不在任何页段中</span>
              </template>
            </div>
            <div class="merged-preview-primary-row action-row">
              <div class="control-cluster" role="group" aria-label="预览翻页">
                <span class="toolbar-caption">浏览</span
                ><el-button-group>
                  <el-button
                    size="small"
                    :disabled="previewPage <= 1"
                    title="往前跳 5 页（Shift + ←）"
                    @click="movePreviewPage(-5)"
                    >-5</el-button
                  ><el-button size="small" :disabled="previewPage <= 1" @click="movePreviewPage(-1)">上一页</el-button
                  ><el-button size="small" :disabled="previewPage >= previewMaxPage" @click="movePreviewPage(1)"
                    >下一页</el-button
                  ><el-button
                    size="small"
                    :disabled="previewPage >= previewMaxPage"
                    title="往后跳 5 页（Shift + →）"
                    @click="movePreviewPage(5)"
                    >+5</el-button
                  > </el-button-group
                ><SplitRangeBoundaryInput
                  :value="Number(previewPage)"
                  :max="previewMaxPage"
                  label="预览页码"
                  @commit="previewPage = $event"
                />
              </div>
              <div class="control-cluster" role="group" aria-label="撤销与重做">
                <el-button-group>
                  <el-button
                    size="small"
                    :disabled="mergedBatchBusy || mergedImportPlan.splitRequest || !canUndoMergedImport"
                    @click="undoMergedImportEdit"
                    >撤销</el-button
                  ><el-button
                    size="small"
                    :disabled="mergedBatchBusy || mergedImportPlan.splitRequest || !canRedoMergedImport"
                    @click="redoMergedImportEdit"
                    >重做</el-button
                  >
                </el-button-group>
              </div>
              <div class="control-cluster" role="group" aria-label="预览显示">
                <el-button size="small" :disabled="!activePreviewFilePath" @click="refreshPreview">重新渲染</el-button
                ><el-button
                  size="small"
                  :disabled="!activePreviewFilePath || (!showNextPagePreview && previewPage >= previewMaxPage)"
                  :aria-pressed="showNextPagePreview"
                  @click="showNextPagePreview = !showNextPagePreview"
                >
                  {{ showNextPagePreview ? '隐藏下一页' : '对照下一页' }}
                </el-button>
              </div>
            </div>
            <fieldset class="merged-preview-secondary-row" :disabled="mergedImportPlan.splitRequest || mergedBatchBusy">
              <legend class="toolbar-caption">拆分页段</legend>
              <div class="control-cluster" role="group" aria-label="拆分页段">
                <el-button
                  size="small"
                  type="primary"
                  :disabled="previewPage <= 1 || isPreviewPageAtRangeStart"
                  @click="splitMergedImportFromCurrentPage"
                  :title="
                    previewPage <= 1
                      ? '已是文档首页'
                      : isPreviewPageAtRangeStart
                        ? `第 ${previewPage} 页已是当前段首页`
                        : `以第 ${previewPage} 页作为新文件第 1 页，前段到第 ${previewPage - 1} 页（快捷键 [）`
                  "
                  >{{ isPreviewPageAtRangeStart && previewPage > 1 ? '已是段首' : '从本页起新文件' }}</el-button
                >
                <el-button
                  size="small"
                  :disabled="previewPage >= previewMaxPage || isNextPageAtRangeStart"
                  @click="splitMergedImportAfterCurrentPage"
                  :title="
                    previewPage >= previewMaxPage
                      ? '已是文档末页'
                      : isNextPageAtRangeStart
                        ? `第 ${previewPage + 1} 页已是下段首页`
                        : `保留第 ${previewPage} 页为当前段末页，新文件从第 ${previewPage + 1} 页开始（快捷键 ]）`
                  "
                  >{{ isNextPageAtRangeStart ? '下页已分段' : '从下页起新文件' }}</el-button
                >
              </div>
              <div class="control-cluster" role="group" aria-label="设置页段边界">
                <el-button-group>
                  <el-button size="small" :disabled="!selectedMergedImportRange" @click="setSelectedMergedRangeStart"
                    >设为起始页</el-button
                  ><el-button size="small" :disabled="!selectedMergedImportRange" @click="setSelectedMergedRangeEnd"
                    >设为结束页</el-button
                  >
                </el-button-group>
              </div>
              <div class="control-cluster" role="group" aria-label="合并所选页段">
                <el-button
                  size="small"
                  :disabled="!canMergeCurrentMergedImportRange"
                  @click="mergeCurrentMergedImportRangeIntoPrevious"
                  >合并所选段到前段</el-button
                >
              </div>
            </fieldset>
          </div>
          <div v-else class="preview-utility-actions">
            <el-input-number
              v-model="previewPage"
              :min="1"
              :max="previewMaxPage"
              :disabled="!activePreviewFilePath"
              size="small"
            />
            <el-button size="small" :disabled="!activePreviewFilePath" @click="refreshPreview">刷新</el-button>
            <el-button
              size="small"
              :disabled="!activePreviewFilePath || (!showNextPagePreview && previewPage >= previewMaxPage)"
              :aria-pressed="showNextPagePreview"
              @click="showNextPagePreview = !showNextPagePreview"
            >
              {{ showNextPagePreview ? '隐藏下一页预览' : '显示下一页预览' }}
            </el-button>
            <el-button
              size="small"
              type="primary"
              :loading="truePreviewLoading"
              :disabled="!selectedOverlayFile"
              @click="renderTruePreview"
            >
              生成真实预览
            </el-button>
          </div>
        </div>
      </div>

      <div
        class="preview-viewport"
        ref="previewViewport"
        :style="{ '--page-ratio': (previewData?.heightPx || 842) / (previewData?.widthPx || 595) }"
        :class="{ 'fit-page': fitPage }"
      >
        <div
          class="preview-pages"
          :style="{ width: fitPage ? '100%' : zoom + '%' }"
          :class="{ 'has-next-preview': showNextPagePreview }"
        >
          <div class="primary-preview-page">
            <div v-if="truePreview" class="true-preview-stage">
              <div class="true-preview-page" :style="truePreviewFrameStyle">
                <img :src="truePreview.imageDataUrl" alt="PDF 真实预览" />
              </div>
            </div>
            <PdfJsPreview
              v-else
              :file-path="activePreviewFilePath"
              :scale="fitPage ? 1.6 : Math.max(1.6, zoom / 80)"
              :page="previewPage"
              :reload-key="previewReloadKey"
              @loaded="handlePreviewLoaded"
              @error="handlePreviewError"
            >
              <template #default>
                <div
                  v-for="marker in deletionPreviewMarkers"
                  :key="marker.key"
                  class="delete-preview-marker"
                  :class="{ 'caption-below': marker.captionBelow, 'caption-right': marker.captionRight }"
                  :style="marker.style"
                >
                  <span>{{ marker.label }}</span>
                </div>

                <div
                  v-for="overlay in convertedExistingPreviewOverlays"
                  :key="overlay.key"
                  class="preview-text"
                  :class="overlay.region === 'header' ? 'preview-header-text' : 'preview-footer-text'"
                  :style="overlay.style"
                >
                  {{ overlay.text }}
                </div>
                <div
                  v-if="showRulePreviewOverlays && previewHeaderText"
                  class="preview-text preview-header-text"
                  :style="previewHeaderStyle"
                >
                  {{ previewHeaderText }}
                </div>
                <div
                  v-if="showRulePreviewOverlays && previewFooterText"
                  class="preview-text preview-footer-text"
                  :style="previewFooterStyle"
                >
                  {{ previewFooterText }}
                </div>
              </template>
            </PdfJsPreview>
          </div>
          <NextPageThumbnail
            v-if="showNextPagePreview && activePreviewFilePath"
            :file-path="activePreviewFilePath"
            :page="previewPage"
            :max-page="previewMaxPage"
            :scale="fitPage ? 1.6 : Math.max(1.6, zoom / 80)"
            :show-split-action="Boolean(mergedImportPlan && !mergedImportPlan.splitRequest && !mergedBatchBusy)"
            :split-disabled="isNextPageAtRangeStart"
            @select="(page) => (previewPage = page)"
            @split-next="splitMergedImportAfterCurrentPage"
            @error="handlePreviewError"
          />
        </div>
      </div>
    </section>
    <ImagePdfImportDialog ref="imageImportDialog" />
  </div>
</template>

<script setup>
import SplitRangeBoundaryInput from '../../../shared/pdf-tools/components/SplitRangeBoundaryInput.vue'
import BatchSplitDialog from '../../../shared/pdf-tools/components/BatchSplitDialog.vue'
import MergeFileNameField from '../../../shared/pdf-tools/components/MergeFileNameField.vue'
import { pdfOutputFileName } from '../../../core/outputFiles.js'
import ImagePdfImportDialog from '../../../shared/pdf-tools/components/ImagePdfImportDialog.vue'
const imageImportDialog = ref(null)
import HelpTooltip from '../../../shared/components/HelpTooltip.vue'
import {
  DOCUMENT_FILTERS,
  appendUniqueDocuments,
  convertImportDocument,
  documentKind,
  reviewImageImports,
} from '../../../shared/pdf-tools/documentImport.js'
import { computed, h, nextTick, onActivated, onDeactivated, onMounted, onUnmounted, ref, watch } from 'vue'
import FileContinueMenu from '../../../shared/components/FileContinueMenu.vue'
import ClearFileListButton from '../../../shared/components/ClearFileListButton.vue'
import { ElMessage, ElMessageBox, ElNotification } from 'element-plus'
import { ArrowRight, Delete, Bottom, Rank, RefreshLeft, Top, InfoFilled } from '@element-plus/icons-vue'
import { open, save } from '@tauri-apps/plugin-dialog'

async function localFileExists(path) {
  const res = await tauriCallQuiet('stat_local_file', { path })
  return Boolean(res.ok && res.data?.exists)
}
import { catalogFromMerge, catalogRows, catalogNumberRange, separatorPageJobs } from '../composables/evidenceCatalog.js'
import { listenDesktop as listen } from '../../../core/desktopRuntime.js'
import { log as diagLog } from '../../../shared/diagnostics.js'
import PdfJsPreview from '../../../shared/pdf-tools/components/PdfJsPreview.vue'
import NextPageThumbnail from '../../../shared/pdf-tools/components/NextPageThumbnail.vue'
import HeaderFooterRuleFields from '../../../shared/pdf-tools/components/HeaderFooterRuleFields.vue'
import { filenameHeaderKey } from '../../../shared/pdf-tools/composables/filenameHeader.js'
import PageNumberRuleDialog from '../../../shared/pdf-tools/components/PageNumberRuleDialog.vue'
import ExistingPdfElementsDialog from '../../../shared/pdf-tools/components/ExistingPdfElementsDialog.vue'
import DocletSprite from '../../../shared/components/DocletSprite.vue'
import WorkspaceEmptyState from '../../../shared/components/WorkspaceEmptyState.vue'
import { useWorkspacePreferences } from '../../../core/composables/useWorkspacePreferences.js'
import {
  buildEvidencePdfRulePayload,
  buildHeaderFooterItems,
  buildFileContentRows,
  resolveHeaderFooterItems,
  contentRowDisplayText,
  contentRowNumberRange,
  buildMergeOutputPath,
  buildOutputDir,
  clearStaleKeepInsertFlags,
  createDefaultFooterTextGroup,
  createDefaultHeaderGroup,
  createDefaultNumberingDefaults,
  createDefaultPageNumberGroup,
  createEvidenceFile,
  detectKeepInsertConflicts,
  effectivePageNumbering,
  existingContentRange,
  filenameHeaderErrors,
  fileName,
  groupsFor,
  parentDir,
  selectedGroupFor,
  setSelectedGroup,
  sortByNatural,
  totalPages,
  updatePageRanges,
} from '../../../shared/pdf-tools/composables/useEvidencePdfSession.js'
import { todayCompact } from '../../../shared/pdf-tools/composables/splitFileName.js'
import { useEvidencePdfDetection } from '../../../shared/pdf-tools/composables/useEvidencePdfDetection.js'
import { useEvidencePdfPreview } from '../../../shared/pdf-tools/composables/useEvidencePdfPreview.js'
import { useEvidencePdfMergedImport } from '../../../shared/pdf-tools/composables/useEvidencePdfMergedImport.js'
import { useEvidencePdfExistingEditing } from '../../../shared/pdf-tools/composables/useEvidencePdfExistingEditing.js'
import { renderPageNumberTemplate } from '../../../shared/pdf-tools/composables/pdfPageNumberRules.js'
import {
  formatFileSize,
  sizeSavingText,
  optimizeImportsLossless,
  summarizeOptimizedImports,
} from '../../../shared/pdf-tools/composables/pdfLosslessOptimize.js'
import {
  annotationRemovalSummary,
  formatProcessingWarningSummary,
} from '../../../shared/pdf-tools/processingWarnings.js'
import { elementIdentity } from '../../../shared/pdf-tools/composables/existingPdfElements.js'
import { usePointerReorder } from '../../../core/composables/usePointerReorder.js'
import { openPathWithFeedback } from '../../../core/openPathWithFeedback.js'
import {
  tauriCallSafe,
  tauriCallQuiet,
  userFacingError,
  showLoading,
  hideLoading,
  emitOperationUpdate,
} from '../../../core/tauriBridge.js'
import { useWindowFileDrop } from '../../../core/composables/useWindowFileDrop.js'

/** Parse a page number value from detected text (e.g. "1/10 页" → 1, "第3页" → 3). */
function parsePageNumberValue(text) {
  if (!text) return null
  const trimmed = String(text).trim()
  // Fraction: "1/10 页" or "1/10"
  const slashMatch = trimmed.match(/^(\d+)\s*[/／∕]\s*\d+/)
  if (slashMatch) return parseInt(slashMatch[1], 10)
  // Chinese: "第3页"
  const cnMatch = trimmed.match(/第\s*(\d+)\s*页/)
  if (cnMatch) return parseInt(cnMatch[1], 10)
  // English: "Page 5 of 20"
  const enMatch = trimmed.match(/(?:page|p)\s*(\d+)\s*(?:of|\/)/i)
  if (enMatch) return parseInt(enMatch[1], 10)
  // Standalone number (1-4 digits)
  const numMatch = trimmed.match(/^(\d{1,4})$/)
  if (numMatch) return parseInt(numMatch[1], 10)
  // Roman numerals
  const upper = trimmed.toUpperCase()
  if (/^[IVXLCDM]+$/.test(upper) && upper.length <= 8) {
    const vals = { I: 1, V: 5, X: 10, L: 50, C: 100, D: 500, M: 1000 }
    let result = 0
    for (let i = 0; i < upper.length; i++) {
      const cur = vals[upper[i]] || 0
      const nxt = vals[upper[i + 1]] || 0
      result += nxt > cur ? -cur : cur
    }
    if (result > 0) return result
  }
  // 匹配 "- 1 -" 格式
  const dashMatch = trimmed.match(/^-\s*(\d{1,4})\s*-$/)
  if (dashMatch) return parseInt(dashMatch[1], 10)

  // 宽容匹配 "第 x/y 页" 等变体
  const cnSlashMatch = trimmed.match(/第\s*(\d+)\s*[/／∕]\s*\d+\s*页/)
  if (cnSlashMatch) return parseInt(cnSlashMatch[1], 10)

  return null
}

const props = defineProps({
  workflow: {
    type: String,
    default: 'all',
  },
})

const workflowMode = computed(() => (['merge', 'split'].includes(props.workflow) ? props.workflow : 'all'))
const mergedOperationStatus = computed(() => {
  if (batchRunning.value)
    return {
      title: batchProgress.value || '正在准备文件队列',
      description: batchStopRequested.value
        ? '当前文件完成后停止后续任务。'
        : '按文件顺序处理，结果分别保存在各自分组。',
    }
  if (splittingMergedImport.value)
    return {
      title: '正在拆分 PDF',
      description: '正在按确认页段输出文件，原件保持不变。右下角显示任务状态与已用时间。',
    }
  if (detectingMergedImport.value)
    return {
      title: '正在检测证据页段',
      description: '正在分析页眉、页脚和证据边界，大文件可能耗时较长。完成后请核对页段，不会自动拆分。',
    }
  if (importingMergedPdf.value)
    return {
      title: '正在导入合并 PDF',
      description: '正在读取页数；导入后由你手动启动检测，不会自动扫描全文。',
    }
  return null
})
const workflowTitle = computed(() => {
  if (workflowMode.value === 'merge') return '分项证据合并'
  if (workflowMode.value === 'split') return '合并证据拆分'
  return '证据处理'
})
const workflowHint = computed(() => {
  if (workflowMode.value === 'merge')
    return '处理分项证据 PDF 的页眉、连续页码、A4、批注，并按需合并输出；合并时压平签章外观以便打印'
  if (workflowMode.value === 'split') return '识别证据页段，核对后拆分为独立 PDF'
  return '按法律证据包流程处理页眉、页码、A4、批注、合并与反向拆分'
})
const splitImportButtonText = computed(() => '导入分项证据')
const mergedImportButtonText = computed(() => '导入合并证据 PDF')

const overlayFiles = ref([])
const failedDocumentImports = ref([])
const overlayOutputDir = ref('')
const importingEvidence = ref(false)
const checkingOverlayPages = ref(false)
const overlaying = ref(false)
const completedMergePath = ref(''),
  completedEvidencePaths = ref([])
const overlayProgressText = ref('')
// 后端逐文件上报的真实进度文案（docsy-operation-progress 事件），替换旧的假进度
const overlayProgressLabel = ref('')
let overlayProgressTimer = null
let unlistenEvidenceProgress = null
listen('docsy-operation-progress', (event) => {
  // 仅在本组件的证据处理进行中接收 apply_evidence_pdf_rules 的进度
  if (!overlaying.value) return
  if (event.payload?.operationId !== 'apply_evidence_pdf_rules:auto') return
  const label = event.payload?.label
  if (!label) return
  overlayProgressLabel.value = label
  // 没有计时器的入口（快捷清理等）直接展示后端文案；主入口由计时器拼接耗时
  if (!overlayProgressTimer) overlayProgressText.value = label
}).then((unlisten) => {
  unlistenEvidenceProgress = unlisten
})
// 处理结束后清空进度显示，避免残留上一次的文案
watch(overlaying, (active) => {
  if (active) return
  overlayProgressLabel.value = ''
  overlayProgressText.value = ''
  if (overlayProgressTimer) {
    window.clearInterval(overlayProgressTimer)
    overlayProgressTimer = null
  }
})
const quickCleanupRunning = ref(false)
const evidenceDragging = ref(false)
const listReordering = ref(false)
const OPTIMIZE_SIZE_KEY = 'docsy.evidencePdf.optimizeSize'
const optimizeSizeEnabled = ref(window.localStorage.getItem(OPTIMIZE_SIZE_KEY) !== '0')
let quickCleanupPipeline = false
const importingMergedPdf = ref(false)
const detectingMergedImport = ref(false)
const splittingMergedImport = ref(false)
const selectedOverlayIndex = ref(0)
const selectedMergedImportIndex = ref(0)
const mergedImportPlan = ref(null)
const mergedImportPlans = ref([])
const splitCleanupVisible = ref(false)
const splitCleanupScope = ref('current')
const splitOptionsVisible = ref(false)
const allSplitCleanupCount = computed(() =>
  mergedImportPlans.value
    .filter((plan) => !plan.splitRequest)
    .reduce((total, plan) => total + (plan.cleanupCandidates?.length || 0), 0),
)
const splitCleanupRows = computed(() =>
  (splitCleanupScope.value === 'all' ? mergedImportPlans.value : [mergedImportPlan.value])
    .filter((plan) => plan && !plan.splitRequest)
    .flatMap((plan) =>
      (plan.cleanupCandidates || []).map((candidate, index) => ({
        key: `${plan.inputPath}|split-cleanup-${index}`,
        plan,
        candidate,
        filePath: plan.inputPath,
        fileName: fileName(plan.inputPath),
        element: {
          kind: candidate.labels?.includes('page-number')
            ? 'pageNumber'
            : candidate.region === 'header'
              ? 'header'
              : 'footerText',
          detectedText: candidate.text,
          normalizedText: candidate.normalizedText,
          pageStart: candidate.pageRange.start,
          pageEnd: candidate.pageRange.end,
          count: candidate.count,
          decision: candidate.selected ? 'delete' : 'keep',
          source: candidate.source,
        },
      })),
    ),
)
function openSplitCleanup(scope = 'current') {
  splitCleanupScope.value = scope
  splitCleanupVisible.value = true
}
function changeSplitCleanupDecision(row) {
  if (mergedBatchBusy.value || row.plan.splitRequest) return
  row.candidate.selected = row.element.decision === 'delete'
  row.plan.reviewed = false
}
function previewSplitCleanupElement(row) {
  activateMergedImportPlan(row.plan)
  previewPage.value = row.element.pageStart
  truePreview.value = null
  safeRefreshPreview()
}
const splitActionableWarnings = computed(() =>
  mergedImportWarnings.value.filter((message) => !message.startsWith('拆分识别概况：')),
)
watch([mergedImportPlan, detectingMergedImport, splittingMergedImport], () => {
  splitCleanupVisible.value = false
  splitOptionsVisible.value = false
})
const splitNamePrefix = ref('')
const splitNameSuffix = ref('[YYYYMMDD]')
const splitNameDateValue = ref(todayCompact())
const splitNameSeparator = ref('-')
const splitNameCustomSeparator = ref('')
const headerFooterSettingsVisible = ref(false)
const splitReplacementOutputDir = ref('')
const removeBlankPages = ref(false)
const previewPanelRatio = ref(0.42)
const showNextPagePreview = ref(false)
const workbenchRef = ref(null)
const stage = ref(0)
const zoom = ref(100)
const fitPage = ref(false)
function adjustZoom(delta) {
  fitPage.value = false
  zoom.value = delta ? Math.min(250, Math.max(75, zoom.value + delta)) : 100
}
const previewViewport = ref(null)
const showDetails = ref(false)
const insertRulesRef = ref(null)
watch(stage, async () => {
  await nextTick()
  hfPanelRef.value?.scrollTo?.(0, 0)
  overlayTableRef.value?.doLayout?.()
})
let stopWorkbenchResize = null

const existingBookmarkCount = ref(0)
const existingBookmarkAlertVisible = ref(true)

// Per-file overlay rows (must be declared before group computeds that reference selectedOverlayFile)
const overlayRows = computed(() => {
  return updatePageRanges(overlayFiles.value)
})
const selectedOverlayFile = computed(() => overlayRows.value[selectedOverlayIndex.value] || null)

const headerGroups = computed(() =>
  globalApplyEnabled.value ? globalHeaderGroups.value : groupsFor(selectedOverlayFile.value, 'header'),
)
const footerTextGroups = computed(() =>
  globalApplyEnabled.value ? globalFooterTextGroups.value : groupsFor(selectedOverlayFile.value, 'footerText'),
)
const pageNumberGroups = computed(() =>
  globalApplyEnabled.value ? globalPageNumberGroups.value : groupsFor(selectedOverlayFile.value, 'pageNumber'),
)
// Writable models so HeaderFooterRuleFields can add/remove groups per file
const headerGroupsModel = computed({
  get: () => (globalApplyEnabled.value ? globalHeaderGroups.value : selectedOverlayFile.value?.headerGroups || []),
  set: (v) => {
    if (globalApplyEnabled.value) {
      globalHeaderGroups.value = v.length ? v : [createDefaultHeaderGroup()]
    } else if (selectedOverlayFile.value) {
      selectedOverlayFile.value.headerGroups = v
    }
  },
})
const footerTextGroupsModel = computed({
  get: () =>
    globalApplyEnabled.value ? globalFooterTextGroups.value : selectedOverlayFile.value?.footerTextGroups || [],
  set: (v) => {
    if (globalApplyEnabled.value) {
      globalFooterTextGroups.value = v.length ? v : [createDefaultFooterTextGroup()]
    } else if (selectedOverlayFile.value) {
      selectedOverlayFile.value.footerTextGroups = v
    }
  },
})
const pageNumberGroupsModel = computed({
  get: () =>
    globalApplyEnabled.value ? globalPageNumberGroups.value : selectedOverlayFile.value?.pageNumberGroups || [],
  set: (v) => {
    if (globalApplyEnabled.value) {
      globalPageNumberGroups.value = v.length ? v : [createDefaultPageNumberGroup()]
    } else if (selectedOverlayFile.value) {
      selectedOverlayFile.value.pageNumberGroups = v
    }
  },
})
const pageNumberTemplate = computed({
  get: () => selectedPageNumberGroup.value.template || '{page}/{total}',
  set: (v) => {
    void setOtherTextRulePatch('pageNumber', { template: v })
  },
})
const selectedHeaderGroup = computed(() =>
  globalApplyEnabled.value
    ? globalHeaderGroups.value.find((group) => group.id === globalSelectedHeaderGroupId.value) ||
      globalHeaderGroups.value[0]
    : selectedGroupFor(selectedOverlayFile.value, 'header') || createDefaultHeaderGroup(),
)
const headerRuleRenderKey = ref(0)
const globalToggleKey = ref(0)
const evidenceStartKey = ref(0)
let headerRuleChangePending = false

const evidenceStartModel = computed({
  get: () => numberingDefaults.value.evidenceStart,
  set: (value) => {
    void setEvidenceStart(value)
  },
})

async function setEvidenceStart(value) {
  if (value === null || value === undefined || value === '') return
  const next = Number(value),
    before = Number(numberingDefaults.value.evidenceStart)
  if (!Number.isFinite(next) || next === before) return
  if (headerRuleChangePending) {
    evidenceStartKey.value++
    return
  }
  const groups = new Map(),
    affected = new Map()
  for (const [index, entry] of resolvedHeaderFooter.value.entries()) {
    const file = overlayRows.value[index]
    for (const record of entry.records) {
      const group = record.group
      if (
        record.kind !== 'header' ||
        group.mode !== 'per_file' ||
        group.numbering?.source === 'custom' ||
        Number(group.perFileSeqStart || 1) > 1
      )
        continue
      const key = filenameHeaderKey(file)
      const hasOverride = Object.hasOwn(group.fileHeaderOverrides || {}, key)
      if (!hasOverride && file.header == null) continue
      affected.set(key, { file, text: hasOverride ? group.fileHeaderOverrides[key] : file.header })
      if (!groups.has(group))
        groups.set(group, {
          filePath: file.path,
          global: globalApplyEnabled.value,
          kind: 'header',
          groupId: group.id,
          oldGroup: cloneData(group),
          ids: [],
        })
      if (hasOverride) groups.get(group).ids.push(key)
    }
  }
  if (affected.size) {
    const beforeFiles = JSON.stringify(overlayRows.value.map((file) => [filenameHeaderKey(file), file.header]))
    const wasGlobal = globalApplyEnabled.value
    headerRuleChangePending = true
    try {
      await ElMessageBox.confirm(
        h('div', [
          h('p', `以下 ${affected.size} 个文件有单独设置的页眉。更改全局起始编号将覆盖它们，可以撤销。`),
          h(
            'div',
            { style: 'max-height: 320px; overflow: auto;' },
            [...affected.values()].map(({ file, text }) =>
              h('div', { style: 'padding: 6px 0; overflow-wrap: anywhere;' }, `${file.name}：${text}`),
            ),
          ),
        ]),
        '应用全局编号',
        { confirmButtonText: '应用全局编号', cancelButtonText: '保留原设置', type: 'warning' },
      )
    } catch {
      evidenceStartKey.value++
      return
    } finally {
      headerRuleChangePending = false
    }
    if (
      Number(numberingDefaults.value.evidenceStart) !== before ||
      globalApplyEnabled.value !== wasGlobal ||
      JSON.stringify(overlayRows.value.map((file) => [filenameHeaderKey(file), file.header])) !== beforeFiles ||
      [...groups].some(([group, item]) => JSON.stringify(group) !== JSON.stringify(item.oldGroup))
    ) {
      ElMessage.warning('页眉设置已变化，请重新操作')
      evidenceStartKey.value++
      return
    }
  }
  const changes = [...groups].map(([group, item]) => {
    const overrides = { ...(group.fileHeaderOverrides || {}) }
    item.ids.forEach((id) => delete overrides[id])
    const newGroup = { ...item.oldGroup, fileHeaderOverrides: overrides }
    Object.assign(group, newGroup)
    return { ...item, newGroup }
  })
  const headerChanges = [...affected.values()]
    .filter(({ file }) => file.header != null)
    .map(({ file }) => ({ path: file.path, before: file.header, after: undefined }))
  headerChanges.forEach((change) => {
    const file = overlayFiles.value.find((item) => item.path === change.path)
    if (file) file.header = undefined
  })
  pushEditUndo({ type: 'evidence-start', oldValue: before, newValue: next, changes, headerChanges })
  numberingDefaults.value.evidenceStart = next
}

const globalApplyModel = computed({
  get: () => globalApplyEnabled.value,
  set: (value) => {
    void changeGlobalApply(value)
  },
})

async function changeGlobalApply(value) {
  const next = Boolean(value),
    before = globalApplyEnabled.value
  if (next === before) return
  if (headerRuleChangePending) {
    globalToggleKey.value++
    return
  }
  if (next && overlayRows.value.length) {
    const files = overlayRows.value
    const existing = buildHeaderFooterItems(files, currentRules.value)
    const proposedRules = {
      ...currentRules.value,
      _globalApply: true,
      headerGroups: globalHeaderGroups.value,
      footerTextGroups: globalFooterTextGroups.value,
      pageNumberGroups: globalPageNumberGroups.value,
      _globalHeaderGroup:
        globalHeaderGroups.value.find((group) => group.id === globalSelectedHeaderGroupId.value) ||
        globalHeaderGroups.value[0],
      _globalFooterTextGroup:
        globalFooterTextGroups.value.find((group) => group.id === globalSelectedFooterTextGroupId.value) ||
        globalFooterTextGroups.value[0],
      _globalPageNumberGroup:
        globalPageNumberGroups.value.find((group) => group.id === globalSelectedPageNumberGroupId.value) ||
        globalPageNumberGroups.value[0],
    }
    const nextJobs = buildHeaderFooterItems(files, proposedRules)
    const content = (job) => JSON.stringify([job.header, job.footer, job.extraOverlays])
    const changed = files
      .map((file, index) => ({ file, before: existing[index], after: nextJobs[index] }))
      .filter((item) => content(item.before) !== content(item.after))
    if (changed.length) {
      headerRuleChangePending = true
      try {
        await ElMessageBox.confirm(
          h('div', [
            h('p', `以下 ${changed.length} 个文件的页眉、页脚或页码将改为全局设置；原单文件设置会保留，可以撤销。`),
            h(
              'div',
              { style: 'max-height: 320px; overflow: auto;' },
              changed.map(({ file, before: oldJob, after: newJob }) => {
                const summary = (job) =>
                  [job.header, job.footer, ...job.extraOverlays]
                    .filter(Boolean)
                    .map((item) => item.text)
                    .filter(Boolean)
                    .join('；') || '无'
                return h('div', { style: 'padding: 6px 0; overflow-wrap: anywhere;' }, [
                  h('strong', file.name),
                  h('div', `当前：${summary(oldJob)}`),
                  h('div', `全局：${summary(newJob)}`),
                ])
              }),
            ),
          ]),
          '应用全局设置',
          { confirmButtonText: '应用全局设置', cancelButtonText: '保留当前设置', type: 'warning' },
        )
      } catch {
        globalToggleKey.value++
        return
      } finally {
        headerRuleChangePending = false
      }
      if (
        globalApplyEnabled.value !== before ||
        JSON.stringify(buildHeaderFooterItems(overlayRows.value, currentRules.value)) !== JSON.stringify(existing) ||
        JSON.stringify(buildHeaderFooterItems(overlayRows.value, proposedRules)) !== JSON.stringify(nextJobs)
      ) {
        ElMessage.warning('文件或设置已变化，请重新操作')
        globalToggleKey.value++
        return
      }
    }
  }
  pushEditUndo({ type: 'global-apply', oldValue: before, newValue: next })
  globalApplyEnabled.value = next
}

async function setHeaderRulePatch(patch) {
  const group = selectedHeaderGroup.value
  if (!group || Object.entries(patch).every(([key, value]) => JSON.stringify(group[key]) === JSON.stringify(value)))
    return
  if (headerRuleChangePending) {
    headerRuleRenderKey.value++
    return
  }
  const original = cloneData(group)
  const scopedFiles = globalApplyEnabled.value
    ? overlayRows.value
    : selectedOverlayFile.value
      ? [selectedOverlayFile.value]
      : []
  const nextMode = patch.mode ?? group.mode
  const affected = scopedFiles.filter(
    (file) =>
      (!group.fileIds?.length || group.fileIds.includes(filenameHeaderKey(file))) &&
      (Object.hasOwn(group.fileHeaderOverrides || {}, filenameHeaderKey(file)) ||
        (nextMode === 'per_file' && file.header != null)),
  )
  const beforeFiles = JSON.stringify(scopedFiles.map((file) => [filenameHeaderKey(file), file.header]))
  if (globalApplyEnabled.value && affected.length) {
    headerRuleChangePending = true
    try {
      await ElMessageBox.confirm(
        h('div', [
          h('p', `以下 ${affected.length} 个文件有单独设置的页眉。应用全局设置将覆盖这些页眉，可以撤销。`),
          h(
            'div',
            { style: 'max-height: 320px; overflow: auto; padding: 4px 0;' },
            affected.map((file) =>
              h(
                'div',
                { style: 'padding: 6px 0; overflow-wrap: anywhere;' },
                `${file.name}：${group.fileHeaderOverrides[filenameHeaderKey(file)] ?? file.header}`,
              ),
            ),
          ),
        ]),
        '应用全局页眉设置',
        { confirmButtonText: '应用全局设置', cancelButtonText: '保留原设置', type: 'warning' },
      )
    } catch {
      headerRuleRenderKey.value++
      return
    } finally {
      headerRuleChangePending = false
    }
    const currentFiles = globalApplyEnabled.value
      ? overlayRows.value
      : selectedOverlayFile.value
        ? [selectedOverlayFile.value]
        : []
    if (
      selectedHeaderGroup.value !== group ||
      JSON.stringify(group) !== JSON.stringify(original) ||
      JSON.stringify(currentFiles.map((file) => [filenameHeaderKey(file), file.header])) !== beforeFiles
    ) {
      ElMessage.warning('页眉设置已变化，请重新操作')
      headerRuleRenderKey.value++
      return
    }
  }
  if (affected.length) {
    const remaining = { ...(group.fileHeaderOverrides || {}) }
    affected.forEach((file) => delete remaining[filenameHeaderKey(file)])
    const after = { ...original, ...patch, fileHeaderOverrides: remaining }
    const headerChanges = affected
      .filter((file) => nextMode === 'per_file' && file.header != null)
      .map((file) => ({ path: file.path, before: file.header, after: undefined }))
    recordHeaderGroupEdit({ before: original, after, headerChanges })
    headerChanges.forEach((change) => {
      const file = overlayFiles.value.find((item) => item.path === change.path)
      if (file) file.header = undefined
    })
    Object.assign(group, after)
  } else Object.assign(group, patch)
}

function setHeaderNumbering(patch) {
  const group = selectedHeaderGroup.value
  return setHeaderRulePatch({ numbering: { source: 'default', ...(group.numbering || {}), ...patch } })
}

async function setOtherTextRulePatch(kind, patch) {
  const group = kind === 'footerText' ? selectedFooterTextGroup.value : selectedPageNumberGroup.value
  const mapKey = kind === 'footerText' ? 'fileFooterOverrides' : 'filePageNumberOverrides'
  const label = kind === 'footerText' ? '页脚' : '页码格式'
  if (!group || Object.entries(patch).every(([key, value]) => JSON.stringify(group[key]) === JSON.stringify(value)))
    return
  if (headerRuleChangePending) {
    headerRuleRenderKey.value++
    return
  }
  const before = cloneData(group)
  const files = globalApplyEnabled.value
    ? overlayRows.value
    : selectedOverlayFile.value
      ? [selectedOverlayFile.value]
      : []
  const affected = files.filter(
    (file) =>
      (!group.fileIds?.length || group.fileIds.includes(filenameHeaderKey(file))) &&
      Object.hasOwn(group[mapKey] || {}, filenameHeaderKey(file)),
  )
  const beforeFiles = JSON.stringify(files.map((file) => filenameHeaderKey(file)))
  if (globalApplyEnabled.value && affected.length) {
    headerRuleChangePending = true
    try {
      await ElMessageBox.confirm(
        h('div', [
          h('p', `以下 ${affected.length} 个文件有单独设置的${label}。应用全局设置将覆盖它们，可以撤销。`),
          h(
            'div',
            { style: 'max-height: 320px; overflow: auto;' },
            affected.map((file) =>
              h(
                'div',
                { style: 'padding: 6px 0; overflow-wrap: anywhere;' },
                `${file.name}：${group[mapKey][filenameHeaderKey(file)]}`,
              ),
            ),
          ),
        ]),
        `应用全局${label}设置`,
        { confirmButtonText: '应用全局设置', cancelButtonText: '保留原设置', type: 'warning' },
      )
    } catch {
      headerRuleRenderKey.value++
      return
    } finally {
      headerRuleChangePending = false
    }
    const current = kind === 'footerText' ? selectedFooterTextGroup.value : selectedPageNumberGroup.value
    const currentFiles = globalApplyEnabled.value
      ? overlayRows.value
      : selectedOverlayFile.value
        ? [selectedOverlayFile.value]
        : []
    if (
      current !== group ||
      JSON.stringify(group) !== JSON.stringify(before) ||
      JSON.stringify(currentFiles.map((file) => filenameHeaderKey(file))) !== beforeFiles
    ) {
      ElMessage.warning('规则已变化，请重新操作')
      headerRuleRenderKey.value++
      return
    }
  }
  if (affected.length) {
    const remaining = { ...(group[mapKey] || {}) }
    affected.forEach((file) => delete remaining[filenameHeaderKey(file)])
    const after = { ...before, ...patch, [mapKey]: remaining }
    const file = selectedOverlayFile.value || overlayFiles.value[0]
    if (file)
      pushEditUndo({
        type: 'group',
        filePath: file.path,
        kind,
        groupId: group.id,
        global: globalApplyEnabled.value,
        oldGroup: before,
        newGroup: cloneData(after),
      })
    Object.assign(group, after)
  } else Object.assign(group, patch)
}
const selectedFooterTextGroup = computed(() =>
  globalApplyEnabled.value
    ? globalFooterTextGroups.value.find((group) => group.id === globalSelectedFooterTextGroupId.value) ||
      globalFooterTextGroups.value[0]
    : selectedGroupFor(selectedOverlayFile.value, 'footerText') || createDefaultFooterTextGroup(),
)
const selectedPageNumberGroup = computed(() =>
  globalApplyEnabled.value
    ? globalPageNumberGroups.value.find((group) => group.id === globalSelectedPageNumberGroupId.value) ||
      globalPageNumberGroups.value[0]
    : selectedGroupFor(selectedOverlayFile.value, 'pageNumber') || createDefaultPageNumberGroup(),
)
// Per-file selected group ids (bind to HeaderFooterRuleFields v-model)
const selectedHeaderGroupId = computed({
  get: () =>
    globalApplyEnabled.value
      ? globalSelectedHeaderGroupId.value
      : selectedOverlayFile.value?.selectedHeaderGroupId || 'h1',
  set: (v) => {
    if (globalApplyEnabled.value) globalSelectedHeaderGroupId.value = v
    else setSelectedGroup(selectedOverlayFile.value, 'header', v)
  },
})
const selectedFooterTextGroupId = computed({
  get: () =>
    globalApplyEnabled.value
      ? globalSelectedFooterTextGroupId.value
      : selectedOverlayFile.value?.selectedFooterTextGroupId || 'ft1',
  set: (v) => {
    if (globalApplyEnabled.value) globalSelectedFooterTextGroupId.value = v
    else setSelectedGroup(selectedOverlayFile.value, 'footerText', v)
  },
})
const selectedPageNumberGroupId = computed({
  get: () =>
    globalApplyEnabled.value
      ? globalSelectedPageNumberGroupId.value
      : selectedOverlayFile.value?.selectedPageNumberGroupId || 'pn1',
  set: (v) => {
    if (globalApplyEnabled.value) globalSelectedPageNumberGroupId.value = v
    else setSelectedGroup(selectedOverlayFile.value, 'pageNumber', v)
  },
})
// Legacy compat refs pointing at selected file/group. Setters update the file's group.
const headerMode = computed({
  get: () => selectedHeaderGroup.value.mode,
  set: (v) => {
    void setHeaderRulePatch({ mode: v })
  },
})
const headerText = computed({
  get: () => selectedHeaderGroup.value.text,
  set: (v) => {
    void setHeaderRulePatch({ text: v })
  },
})
const headerPrefix = computed({
  get: () => selectedHeaderGroup.value.prefix,
  set: (v) => {
    void setHeaderRulePatch({ prefix: v })
  },
})
const headerSuffix = computed({
  get: () => selectedHeaderGroup.value.suffix,
  set: (v) => {
    void setHeaderRulePatch({ suffix: v })
  },
})
const headerAlign = computed({
  get: () => selectedHeaderGroup.value.align,
  set: (v) => {
    selectedHeaderGroup.value.align = v
  },
})
const headerFontSize = computed({
  get: () => selectedHeaderGroup.value.fontSize,
  set: (v) => {
    selectedHeaderGroup.value.fontSize = v
  },
})
const headerFontFamily = computed({
  get: () => selectedHeaderGroup.value.fontFamily,
  set: (v) => {
    selectedHeaderGroup.value.fontFamily = v
  },
})
const headerMarginMm = computed({
  get: () => selectedHeaderGroup.value.marginMm,
  set: (v) => {
    selectedHeaderGroup.value.marginMm = v
  },
})
const headerOffsetXMm = computed({
  get: () => selectedHeaderGroup.value.offsetXMm,
  set: (v) => {
    selectedHeaderGroup.value.offsetXMm = v
  },
})
const headerColor = computed({
  get: () => selectedHeaderGroup.value.color,
  set: (v) => {
    selectedHeaderGroup.value.color = v
  },
})
const headerPerFilePrefix = computed({
  get: () => selectedHeaderGroup.value.perFilePrefix ?? '证据',
  set: (v) => {
    void setHeaderRulePatch({ perFilePrefix: v })
  },
})
const headerPerFileSeqType = computed({
  get: () => selectedHeaderGroup.value.perFileSeqType || 'numeric',
  set: (v) => {
    void setHeaderRulePatch({ perFileSeqType: v })
  },
})
const headerPerFileSeqStart = computed({
  get: () => selectedHeaderGroup.value.perFileSeqStart ?? 1,
  set: (v) => {
    void setHeaderRulePatch({ perFileSeqStart: v })
  },
})
const headerPageStart = computed({
  get: () => selectedHeaderGroup.value.pageStart || 1,
  set: (v) => {
    selectedHeaderGroup.value.pageStart = v
  },
})
const headerPageEnd = computed({
  get: () => selectedHeaderGroup.value.pageEnd || 0,
  set: (v) => {
    selectedHeaderGroup.value.pageEnd = v
  },
})
const footerTextContent = computed({
  get: () => selectedFooterTextGroup.value.text,
  set: (v) => {
    void setOtherTextRulePatch('footerText', { text: v })
  },
})
const footerTextAlign = computed({
  get: () => selectedFooterTextGroup.value.align,
  set: (v) => {
    selectedFooterTextGroup.value.align = v
  },
})
const footerTextFontSize = computed({
  get: () => selectedFooterTextGroup.value.fontSize,
  set: (v) => {
    selectedFooterTextGroup.value.fontSize = v
  },
})
const footerTextFontFamily = computed({
  get: () => selectedFooterTextGroup.value.fontFamily,
  set: (v) => {
    selectedFooterTextGroup.value.fontFamily = v
  },
})
const footerTextMarginMm = computed({
  get: () => selectedFooterTextGroup.value.marginMm,
  set: (v) => {
    selectedFooterTextGroup.value.marginMm = v
  },
})
const footerTextOffsetXMm = computed({
  get: () => selectedFooterTextGroup.value.offsetXMm,
  set: (v) => {
    selectedFooterTextGroup.value.offsetXMm = v
  },
})
const footerTextColor = computed({
  get: () => selectedFooterTextGroup.value.color,
  set: (v) => {
    selectedFooterTextGroup.value.color = v
  },
})
const footerTextPageStart = computed({
  get: () => selectedFooterTextGroup.value.pageStart || 1,
  set: (v) => {
    selectedFooterTextGroup.value.pageStart = v
  },
})
const footerTextPageEnd = computed({
  get: () => selectedFooterTextGroup.value.pageEnd || 0,
  set: (v) => {
    selectedFooterTextGroup.value.pageEnd = v
  },
})
const pageNumberSequence = computed({
  get: () => selectedPageNumberGroup.value.sequence,
  set: (v) => {
    selectedPageNumberGroup.value.sequence = v
  },
})
const pageNumberStyle = computed({
  get: () => selectedPageNumberGroup.value.style,
  set: (v) => {
    selectedPageNumberGroup.value.style = v
  },
})
const pageNumberRegion = computed({
  get: () => selectedPageNumberGroup.value.region,
  set: (v) => {
    selectedPageNumberGroup.value.region = v
  },
})
const HORIZONTAL_OFFSET_LIMIT_MM = 120
const insertHeaderFooterEnabled = ref(true)
const cleanupHeaderHeightMm = ref(18)
const cleanupFooterHeightMm = ref(18)
const globalApplyEnabled = ref(true)
const globalHeaderGroups = ref([createDefaultHeaderGroup()])
const globalFooterTextGroups = ref([createDefaultFooterTextGroup()])
const globalPageNumberGroups = ref([createDefaultPageNumberGroup()])
const globalSelectedHeaderGroupId = ref('h1')
const globalSelectedFooterTextGroupId = ref('ft1')
const globalSelectedPageNumberGroupId = ref('pn1')
const numberingDefaults = ref(createDefaultNumberingDefaults())
const headerInsertEnabled = ref(false)
const footerInsertEnabled = ref(false)
const pageNumberShowTotal = ref(true)
const normalizeA4 = ref(false)
const a4Orientation = ref('preserve')
const a4ContentRotation = ref('none')
const a4ContentMarginMm = ref(10)
const rasterDpi = ref(200)
const removeAnnotations = ref(false)
const bookmarkEnabled = ref(false)
const bookmarkRemoveExisting = ref(false)
const bookmarkLabelSource = ref('header')
const annotationKinds = ref([])
const footerEnabled = ref(false)
const footerText = ref('{page}/{total}')
const footerContinuous = ref(true)
// pageNumberSequence, pageNumberStyle, pageNumberRegion are computed from selectedPageNumberGroup above
const pageNumberRulesVisible = ref(false)
// 统一插入例外：页眉/页脚文字/页码共用，kinds 勾选决定作用类型
const insertExceptions = ref([])
const selectedPageNumberExceptions = computed(() => selectedPageNumberGroup.value?.exceptions || [])
const totalPageNumberExceptionCount = computed(
  () =>
    insertExceptions.value.length +
    pageNumberGroupsModel.value.reduce((total, group) => total + Number(group.exceptions?.length || 0), 0),
)
// 页码区块"分段与例外"计数：共享列表中勾选页码的行 + 选中规则上未迁移的旧例外
const pageNumberKindExceptionCount = computed(
  () =>
    insertExceptions.value.filter((entry) => (entry.kinds || []).includes('pageNumber')).length +
    selectedPageNumberExceptions.value.length,
)
// footerAlign..footerColor are page number placement, backed by selectedPageNumberGroup
const footerAlign = computed({
  get: () => selectedPageNumberGroup.value.align,
  set: (v) => {
    selectedPageNumberGroup.value.align = v
  },
})
const footerFontSize = computed({
  get: () => selectedPageNumberGroup.value.fontSize,
  set: (v) => {
    selectedPageNumberGroup.value.fontSize = v
  },
})
const footerFontFamily = computed({
  get: () => selectedPageNumberGroup.value.fontFamily,
  set: (v) => {
    selectedPageNumberGroup.value.fontFamily = v
  },
})
const footerMarginMm = computed({
  get: () => selectedPageNumberGroup.value.marginMm,
  set: (v) => {
    selectedPageNumberGroup.value.marginMm = v
  },
})
const footerOffsetXMm = computed({
  get: () => selectedPageNumberGroup.value.offsetXMm,
  set: (v) => {
    selectedPageNumberGroup.value.offsetXMm = v
  },
})
const footerColor = computed({
  get: () => selectedPageNumberGroup.value.color,
  set: (v) => {
    selectedPageNumberGroup.value.color = v
  },
})
const pageNumberDuplexMode = computed({
  get: () => selectedPageNumberGroup.value?.duplexMode || 'none',
  set: (v) => {
    if (selectedPageNumberGroup.value) selectedPageNumberGroup.value.duplexMode = v
  },
})
const duplexSeparate = ref(false)
const duplexCountBlankPages = ref(false)
// footerTextContent..footerTextColor are computed from selectedFooterTextGroup above
const outputMode = ref('files_and_merge')
const mergeFileName = ref('合并证据.pdf')
const fileSuffixEnabled = ref(true)
const fileSuffixText = ref('processed')
const PROCESSING_PRESET_STORAGE_KEY = 'docsy.evidencePdf.processingPresets.v1'
const selectedProcessingPresetId = ref('builtin-new-evidence')
const userProcessingPresets = ref(loadProcessingPresets())
const commonPreference = useWorkspacePreferences('evidence-pdf.common', { userProcessingPresets })
const workbenchPreference = useWorkspacePreferences(`evidence-pdf.workbench.${workflowMode.value}`, {
  optimizeSizeEnabled,
  removeBlankPages,
  splitNamePrefix,
  splitNameSuffix,
  splitNameSeparator,
  splitNameCustomSeparator,
  previewPanelRatio,
  showNextPagePreview,
  normalizeA4,
  a4Orientation,
  a4ContentRotation,
  a4ContentMarginMm,
  rasterDpi,
  removeAnnotations,
  annotationKinds,
  bookmarkEnabled,
  bookmarkRemoveExisting,
  outputMode,
  mergeFileName,
  duplexSeparate,
  duplexCountBlankPages,
  fileSuffixEnabled,
  fileSuffixText,
})
const builtInProcessingPresets = [
  {
    id: 'builtin-new-evidence',
    name: '新证据',
    builtIn: true,
    settings: builtInProcessingSettings(1, 1),
  },
  {
    id: 'builtin-supplemental-evidence',
    name: '补充证据（接续示例）',
    builtIn: true,
    settings: builtInProcessingSettings(11, 101),
  },
]
const selectedUserPreset = computed(() =>
  userProcessingPresets.value.find((preset) => preset.id === selectedProcessingPresetId.value),
)
const previewPage = ref(1)
const previewReloadKey = ref(0)
const previewData = ref({})
const previewHeightMm = computed(() => {
  const heightPt = Number(previewData.value?.heightPt || 0)
  return heightPt > 0 ? +((heightPt * 25.4) / 72).toFixed(1) : 297
})
const truePreview = ref(null)
const truePreviewLoading = ref(false)

function cloneData(value) {
  return JSON.parse(JSON.stringify(value))
}

function builtInProcessingSettings(evidenceStart, pageStart) {
  const headerGroup = createDefaultHeaderGroup()
  headerGroup.mode = 'per_file'
  const pageNumberGroup = createDefaultPageNumberGroup()
  // 页码起始收归规则自含：预设的接续起始页直接写进默认页码规则
  pageNumberGroup.numbering.pageStart = Math.max(1, Number(pageStart) || 1)
  return {
    schemaVersion: 1,
    normalizeA4: false,
    a4Orientation: 'preserve',
    a4ContentRotation: 'none',
    a4ContentMarginMm: 10,
    rasterDpi: 200,
    removeAnnotations: false,
    annotationKinds: [],
    optimizeSizeEnabled: true,
    cleanupHeaderHeightMm: 18,
    cleanupFooterHeightMm: 18,
    insertHeaderFooterEnabled: true,
    globalApplyEnabled: true,
    headerInsertEnabled: true,
    footerInsertEnabled: false,
    pageNumberEnabled: true,
    pageNumberShowTotal: true,
    numberingDefaults: { ...createDefaultNumberingDefaults(), evidenceStart, pageStart },
    headerGroups: [headerGroup],
    footerTextGroups: [createDefaultFooterTextGroup()],
    pageNumberGroups: [pageNumberGroup],
    bookmarkEnabled: true,
    bookmarkRemoveExisting: false,
    bookmarkLabelSource: 'header',
    outputMode: 'files_and_merge',
    mergeFileName: '合并证据.pdf',
    fileSuffixEnabled: true,
    fileSuffixText: 'processed',
  }
}

function loadProcessingPresets() {
  try {
    const parsed = JSON.parse(window.localStorage.getItem(PROCESSING_PRESET_STORAGE_KEY) || '[]')
    return Array.isArray(parsed) ? parsed.filter((item) => item?.id && item?.name && item?.settings) : []
  } catch {
    return []
  }
}

function persistProcessingPresets() {
  void commonPreference.save()
}

function processingPresetSnapshot() {
  return cloneData({
    schemaVersion: 1,
    normalizeA4: normalizeA4.value,
    a4Orientation: a4Orientation.value,
    a4ContentRotation: a4ContentRotation.value,
    a4ContentMarginMm: a4ContentMarginMm.value,
    rasterDpi: rasterDpi.value,
    removeAnnotations: removeAnnotations.value,
    annotationKinds: annotationKinds.value,
    optimizeSizeEnabled: optimizeSizeEnabled.value,
    cleanupHeaderHeightMm: cleanupHeaderHeightMm.value,
    cleanupFooterHeightMm: cleanupFooterHeightMm.value,
    headerDateValue: splitNameDateValue.value,
    insertHeaderFooterEnabled: insertHeaderFooterEnabled.value,
    globalApplyEnabled: globalApplyEnabled.value,
    headerInsertEnabled: headerInsertEnabled.value,
    footerInsertEnabled: footerInsertEnabled.value,
    pageNumberEnabled: footerEnabled.value,
    pageNumberShowTotal: pageNumberShowTotal.value,
    numberingDefaults: numberingDefaults.value,
    insertExceptions: insertExceptions.value,
    headerGroups: headerGroupsModel.value,
    footerTextGroups: footerTextGroupsModel.value,
    pageNumberGroups: pageNumberGroupsModel.value,
    bookmarkEnabled: bookmarkEnabled.value,
    bookmarkRemoveExisting: bookmarkRemoveExisting.value,
    bookmarkLabelSource: bookmarkLabelSource.value,
    outputMode: outputMode.value,
    mergeFileName: mergeFileName.value,
    duplexSeparate: duplexSeparate.value,
    duplexCountBlankPages: duplexCountBlankPages.value,
    fileSuffixEnabled: fileSuffixEnabled.value,
    fileSuffixText: fileSuffixText.value,
  })
}

function applyProcessingPresetSettings(settings) {
  const value = cloneData(settings || {})
  if ('normalizeA4' in value) normalizeA4.value = Boolean(value.normalizeA4)
  if (value.a4Orientation) a4Orientation.value = value.a4Orientation
  if (value.a4ContentRotation) a4ContentRotation.value = value.a4ContentRotation
  if (value.a4ContentMarginMm != null) a4ContentMarginMm.value = Number(value.a4ContentMarginMm)
  if (value.rasterDpi != null) rasterDpi.value = Number(value.rasterDpi)
  if ('removeAnnotations' in value) removeAnnotations.value = Boolean(value.removeAnnotations)
  if (Array.isArray(value.annotationKinds)) annotationKinds.value = cloneData(value.annotationKinds)
  if ('optimizeSizeEnabled' in value) optimizeSizeEnabled.value = Boolean(value.optimizeSizeEnabled)
  if (value.cleanupHeaderHeightMm != null) cleanupHeaderHeightMm.value = Number(value.cleanupHeaderHeightMm)
  if (value.cleanupFooterHeightMm != null) cleanupFooterHeightMm.value = Number(value.cleanupFooterHeightMm)
  if (value.headerDateValue) splitNameDateValue.value = value.headerDateValue
  if ('insertHeaderFooterEnabled' in value) insertHeaderFooterEnabled.value = Boolean(value.insertHeaderFooterEnabled)
  if ('globalApplyEnabled' in value) globalApplyEnabled.value = Boolean(value.globalApplyEnabled)
  if ('headerInsertEnabled' in value) headerInsertEnabled.value = Boolean(value.headerInsertEnabled)
  if ('footerInsertEnabled' in value) footerInsertEnabled.value = Boolean(value.footerInsertEnabled)
  if ('pageNumberEnabled' in value) footerEnabled.value = Boolean(value.pageNumberEnabled)
  if ('pageNumberShowTotal' in value) pageNumberShowTotal.value = Boolean(value.pageNumberShowTotal)
  const presetNumbering = value.numberingDefaults || {}
  numberingDefaults.value = {
    evidenceStart: Number(presetNumbering.evidenceStart ?? 1),
    pageStart: Number(presetNumbering.pageStart ?? 1),
  }
  insertExceptions.value = Array.isArray(value.insertExceptions) ? cloneData(value.insertExceptions) : []
  const headerValues = value.headerGroups?.length ? value.headerGroups : [createDefaultHeaderGroup()]
  const footerValues = value.footerTextGroups?.length ? value.footerTextGroups : [createDefaultFooterTextGroup()]
  const pageValues = value.pageNumberGroups?.length ? value.pageNumberGroups : [createDefaultPageNumberGroup()]
  if (globalApplyEnabled.value) {
    globalHeaderGroups.value = cloneData(headerValues)
    globalFooterTextGroups.value = cloneData(footerValues)
    globalPageNumberGroups.value = cloneData(pageValues)
    globalSelectedHeaderGroupId.value = globalHeaderGroups.value[0]?.id || 'h1'
    globalSelectedFooterTextGroupId.value = globalFooterTextGroups.value[0]?.id || 'ft1'
    globalSelectedPageNumberGroupId.value = globalPageNumberGroups.value[0]?.id || 'pn1'
  } else {
    for (const file of overlayFiles.value) {
      file.headerGroups = cloneData(headerValues)
      file.footerTextGroups = cloneData(footerValues)
      file.pageNumberGroups = cloneData(pageValues)
      file.selectedHeaderGroupId = file.headerGroups[0]?.id || 'h1'
      file.selectedFooterTextGroupId = file.footerTextGroups[0]?.id || 'ft1'
      file.selectedPageNumberGroupId = file.pageNumberGroups[0]?.id || 'pn1'
    }
  }
  if ('bookmarkEnabled' in value) bookmarkEnabled.value = Boolean(value.bookmarkEnabled)
  if ('bookmarkRemoveExisting' in value) bookmarkRemoveExisting.value = Boolean(value.bookmarkRemoveExisting)
  if (value.bookmarkLabelSource) bookmarkLabelSource.value = value.bookmarkLabelSource
  if (value.outputMode) outputMode.value = value.outputMode
  if ('duplexSeparate' in value) duplexSeparate.value = Boolean(value.duplexSeparate)
  if ('duplexCountBlankPages' in value) duplexCountBlankPages.value = Boolean(value.duplexCountBlankPages)
  if (value.mergeFileName) mergeFileName.value = value.mergeFileName
  if ('fileSuffixEnabled' in value) fileSuffixEnabled.value = Boolean(value.fileSuffixEnabled)
  if (value.fileSuffixText != null) fileSuffixText.value = value.fileSuffixText
}

function selectedProcessingPreset() {
  return [...builtInProcessingPresets, ...userProcessingPresets.value].find(
    (preset) => preset.id === selectedProcessingPresetId.value,
  )
}

function applySelectedProcessingPreset() {
  const preset = selectedProcessingPreset()
  if (!preset) return
  const availableFileIds = new Set(overlayFiles.value.map((file) => String(file.id || file.path || '')))
  const referencedFileIds = [
    ...(preset.settings?.pageNumberGroups || []).flatMap((group) =>
      (group.exceptions || []).flatMap((entry) => entry.scope?.fileIds || []),
    ),
    ...(preset.settings?.insertExceptions || []).flatMap((entry) => entry.scope?.fileIds || []),
  ]
  const missingFileCount = referencedFileIds.filter((id) => !availableFileIds.has(String(id))).length
  applyProcessingPresetSettings(preset.settings)
  ElMessage.success(`已应用“${preset.name}”，设置会用于本次处理`)
  if (missingFileCount) ElMessage.warning(`预设中有 ${missingFileCount} 个文件范围与当前清单不匹配，相关例外不会执行`)
  if (preset.id === 'builtin-supplemental-evidence') {
    ElMessage.info('内置接续起点为示例值，请按本案修改证据序号和页码起始值')
  }
}

async function saveCurrentProcessingPreset() {
  try {
    const { value } = await ElMessageBox.prompt('输入预设名称', '保存处理预设', {
      inputValue: selectedUserPreset.value?.name || '',
      inputPattern: /\S+/,
      inputErrorMessage: '名称不能为空',
    })
    const name = String(value || '').trim()
    const existing = userProcessingPresets.value.find((preset) => preset.name === name)
    if (existing) {
      await ElMessageBox.confirm(`已存在“${name}”，是否覆盖？`, '覆盖预设', { type: 'warning' })
      existing.settings = processingPresetSnapshot()
      existing.updatedAt = new Date().toISOString()
      selectedProcessingPresetId.value = existing.id
    } else {
      const preset = {
        id: `preset-${Date.now()}`,
        name,
        settings: processingPresetSnapshot(),
        updatedAt: new Date().toISOString(),
      }
      userProcessingPresets.value.push(preset)
      selectedProcessingPresetId.value = preset.id
    }
    persistProcessingPresets()
    ElMessage.success('预设已保存')
  } catch (error) {
    if (error !== 'cancel' && error !== 'close') throw error
  }
}

async function handlePresetCommand(command) {
  const preset = selectedUserPreset.value
  if (!preset) return
  try {
    if (command === 'rename') {
      const { value } = await ElMessageBox.prompt('输入新名称', '重命名预设', {
        inputValue: preset.name,
        inputPattern: /\S+/,
        inputErrorMessage: '名称不能为空',
      })
      preset.name = String(value || '').trim()
    } else if (command === 'delete') {
      await ElMessageBox.confirm(`确认删除“${preset.name}”？`, '删除预设', { type: 'warning' })
      userProcessingPresets.value = userProcessingPresets.value.filter((item) => item.id !== preset.id)
      selectedProcessingPresetId.value = 'builtin-new-evidence'
    }
    persistProcessingPresets()
  } catch (error) {
    if (error !== 'cancel' && error !== 'close') throw error
  }
}
const detectingAllHeaderFooter = ref(false)
const deepDetecting = ref(false)
const detectionProgressText = ref('')
const editingHeaderPath = ref('')
const editingFooterPath = ref('')
const editingExistingHeaderPath = ref('')
const editingExistingFooterPath = ref('')
const editingExistingPageNumberPath = ref('')
const editingContentRowId = ref('')
const editingContentRowKind = ref('')
const editingContentRowValue = ref('')
const selectedFooterCandidateKey = ref('')
const existingElementsVisible = ref(false)
const existingElementsFilter = ref('all')

// --- Text edit undo/redo ---
const editUndoStack = ref([])
const editRedoStack = ref([])
const inlineHfFieldsRef = ref(null)

function pushEditUndo(snap) {
  editUndoStack.value.push(snap)
  if (editUndoStack.value.length > 30) editUndoStack.value.shift()
  editRedoStack.value = []
}

function recordHeaderGroupEdit({ before, after, headerChanges = [] }) {
  const file = selectedOverlayFile.value || overlayFiles.value[0]
  if (!file) return
  pushEditUndo({
    type: 'group',
    filePath: file.path,
    kind: 'header',
    groupId: before.id,
    global: globalApplyEnabled.value,
    oldGroup: cloneData(before),
    newGroup: cloneData(after),
    headerChanges,
  })
}

function undoEdit() {
  const snap = editUndoStack.value.pop()
  if (!snap) return false
  editRedoStack.value.push(snap)
  if (snap.type === 'evidence-start') {
    restoreEvidenceStartEdit(snap, false)
    return true
  }
  if (snap.type === 'global-apply') {
    if (globalApplyEnabled.value === snap.newValue) globalApplyEnabled.value = snap.oldValue
    return true
  }
  const file = overlayFiles.value.find((f) => f.path === snap.filePath)
  if (!file) return true
  if (snap.type === 'group') {
    restoreContentGroupEdit(file, snap, false)
  } else if (snap.type === 'element') {
    const el = (file.existingElements || []).find((e) => e.id === snap.elementId)
    if (el) {
      el.editedText = snap.oldValue
      el.decision = snap.oldDecision
      syncLegacyField(file, snap.kind, el)
    }
  }
  overlayFiles.value = [...overlayFiles.value]
  return true
}

function redoEdit() {
  const snap = editRedoStack.value.pop()
  if (!snap) return false
  editUndoStack.value.push(snap)
  if (snap.type === 'evidence-start') {
    restoreEvidenceStartEdit(snap, true)
    return true
  }
  if (snap.type === 'global-apply') {
    if (globalApplyEnabled.value === snap.oldValue) globalApplyEnabled.value = snap.newValue
    return true
  }
  const file = overlayFiles.value.find((f) => f.path === snap.filePath)
  if (!file) return true
  if (snap.type === 'group') {
    restoreContentGroupEdit(file, snap, true)
  } else if (snap.type === 'element') {
    const el = (file.existingElements || []).find((e) => e.id === snap.elementId)
    if (el) {
      el.editedText = snap.newValue
      el.decision = snap.newDecision
      syncLegacyField(file, snap.kind, el)
    }
  }
  overlayFiles.value = [...overlayFiles.value]
  return true
}

function restoreEvidenceStartEdit(snapshot, redo) {
  const expected = redo ? snapshot.oldValue : snapshot.newValue
  if (Number(numberingDefaults.value.evidenceStart) === expected)
    numberingDefaults.value.evidenceStart = redo ? snapshot.newValue : snapshot.oldValue
  for (const change of snapshot.changes) {
    const file = overlayFiles.value.find((item) => item.path === change.filePath)
    if (file) restoreContentGroupEdit(file, change, redo)
  }
  restoreHeaderValues(snapshot.headerChanges, redo)
}

function restoreHeaderValues(changes = [], redo) {
  for (const change of changes) {
    const file = overlayFiles.value.find((item) => item.path === change.path)
    const expected = redo ? change.before : change.after
    if (file && file.header === expected) file.header = redo ? change.after : change.before
  }
}

function restoreContentGroupEdit(file, snapshot, redo) {
  const groups = snapshot.global
    ? { header: globalHeaderGroups, footerText: globalFooterTextGroups, pageNumber: globalPageNumberGroups }[
        snapshot.kind
      ].value
    : groupsFor(file, snapshot.kind)
  const group = groups.find((item) => item.id === snapshot.groupId)
  if (!group) return
  const state = redo ? snapshot.newGroup : snapshot.oldGroup
  const expected = redo ? snapshot.oldGroup : snapshot.newGroup
  const equal = (a, b) => JSON.stringify(a) === JSON.stringify(b)
  if (state && expected) {
    for (const key of new Set([...Object.keys(state), ...Object.keys(expected)])) {
      if (['fileHeaderOverrides', 'fileFooterOverrides', 'filePageNumberOverrides'].includes(key)) {
        const oldMap = expected[key] || {},
          newMap = state[key] || {},
          current = { ...(group[key] || {}) }
        for (const id of new Set([...Object.keys(oldMap), ...Object.keys(newMap)])) {
          if (equal(oldMap[id], newMap[id]) || !equal(current[id], oldMap[id])) continue
          if (Object.hasOwn(newMap, id)) current[id] = newMap[id]
          else delete current[id]
        }
        if (Object.keys(current).length || Object.hasOwn(state, key)) group[key] = current
        else delete group[key]
      } else if (!equal(state[key], expected[key]) && equal(group[key], expected[key])) {
        if (Object.hasOwn(state, key)) group[key] = cloneData(state[key])
        else delete group[key]
      }
    }
  } else group[snapshot.kind === 'pageNumber' ? 'template' : 'text'] = redo ? snapshot.newValue : snapshot.oldValue
  if (snapshot.kind === 'header' && Object.hasOwn(snapshot, 'oldHeader')) {
    const expectedHeader = redo ? snapshot.oldHeader : snapshot.newHeader
    if (equal(file.header, expectedHeader)) file.header = redo ? snapshot.newHeader : snapshot.oldHeader
  }
  restoreHeaderValues(snapshot.headerChanges, redo)
}

function syncLegacyField(file, kind, el) {
  if (kind === 'header') {
    file.existingHeaderText = el.editedText
    file.existingHeaderEdited = el.decision === 'edit'
    if (el.source !== 'artifact') file.convertPlainHeader = el.decision === 'edit'
  } else if (kind === 'footerText') {
    file.existingFooterText = el.editedText
    file.existingFooterEdited = el.decision === 'edit'
    if (el.source !== 'artifact') file.convertPlainFooter = el.decision === 'edit'
  } else {
    file.existingPageNumberText = el.editedText
    file.existingPageNumberEdited = el.decision === 'edit'
    if (el.source !== 'artifact') file.convertPlainPageNumber = el.decision === 'edit'
  }
}

watch(
  () => selectedHeaderGroup.value.mode,
  (mode) => {
    const group = selectedHeaderGroup.value
    if (mode === 'template') {
      group.mode = 'custom'
    } else if (mode === 'seq') {
      group.text = '证据[序号]'
      group.mode = 'custom'
    } else if (mode === 'seq_cn') {
      group.text = '证据[中文序号]'
      group.mode = 'custom'
    } else if (mode === 'prefix_seq') {
      group.text = `${group.text || ''}证据[序号]`
      group.mode = 'custom'
    }
  },
  { immediate: true },
)

watch(pageNumberSequence, (value) => {
  footerContinuous.value = value !== 'per-file'
})

watch(outputMode, (mode) => {
  if (mode === 'files_only') bookmarkEnabled.value = false
})

// Pipeline: when dialog closes during quick cleanup, proceed with processing
watch(existingElementsVisible, (visible) => {
  if (!visible && quickCleanupPipeline) {
    quickCleanupPipeline = false
    finishQuickCleanupPipeline()
  }
})

applyWorkflowDefaults()
const {
  dragFrom: overlayDragFrom,
  dragOver: overlayDragOver,
  dragPlacement: overlayDragPlacement,
  start: startOverlayReorder,
  move: moveOverlayReorder,
  finish: finishOverlayReorder,
  reset: resetOverlayReorder,
} = usePointerReorder({
  itemCount: () => overlayFiles.value.length,
  onStart: () => beginListReorder(),
  onReorder: ({ from, to }) => reorderOverlayFiles(from, to),
  onEnd: ({ reordered }) => finishListReorder({ changed: reordered }),
  onCancel: () => finishListReorder(),
})
const {
  dragFrom: mergedDragFrom,
  dragOver: mergedDragOver,
  dragPlacement: mergedDragPlacement,
  start: startMergedReorder,
  move: moveMergedReorder,
  finish: finishMergedReorder,
  reset: resetMergedReorder,
} = usePointerReorder({
  itemCount: () => mergedImportPlan.value?.items?.length || 0,
  itemAttribute: 'data-merged-reorder-index',
  onStart: () => beginListReorder(),
  onReorder: ({ from, to }) => reorderMergedImportItems(from, to),
  onEnd: () => finishListReorder(),
  onCancel: () => finishListReorder(),
})
const hasSourceSplitRanges = computed(() => overlayFiles.value.some((file) => Number(file.sourcePageStart || 0) > 0))

const activePreviewFilePath = computed(() => mergedImportPlan.value?.inputPath || selectedOverlayFile.value?.path || '')
watch([activePreviewFilePath, previewPage], () => {
  previewViewport.value?.scrollTo?.(0, 0)
})
const showPreviewPanel = computed(() => Boolean(activePreviewFilePath.value))
const previewMaxPage = computed(() => {
  if (mergedImportPlan.value) return Math.max(1, Number(mergedImportPlan.value.totalPages || 1))
  return selectedOverlayFile.value?.pages || 1
})
const previewPanelStyle = computed(() => ({
  flexBasis: `${Math.round(clampPreviewPanelRatio(previewPanelRatio.value) * 100)}%`,
}))
const previewPagePositionTag = computed(() => {
  const seg = previewPageRange.value
  const page = Number(previewPage.value || 1)
  if (!seg) return { label: '未分配', type: 'warning' }
  if (seg.pageStart === seg.pageEnd) return { label: '单页段', type: 'success' }
  if (page === seg.pageStart) return { label: '段首', type: 'success' }
  if (page === seg.pageEnd) return { label: '段尾', type: 'warning' }
  return { label: '段中', type: 'info' }
})
const previewHint = computed(() =>
  mergedImportPlan.value
    ? `当前页归属：${previewPageRange.value?.name || '未分配'}（${previewPagePositionTag.value.label}） ｜ PDF 第 ${previewPage.value} 页 / ${previewMaxPage.value}`
    : truePreview.value
      ? '已应用当前规则'
      : '位置示意，生成真实预览可核对处理效果',
)
const totalOverlayPages = computed(() => totalPages(overlayFiles.value))
const previewSamplePage = computed(() => {
  const numbering = effectivePageNumbering(selectedPageNumberGroup.value, numberingDefaults.value)
  const preceding =
    numbering.sequence === 'continuous'
      ? Number(selectedOverlayFile.value?.pageStart || 1) + Number(previewPage.value || 1) - 2
      : Number(previewPage.value || 1) - 1
  const precedingBlanks =
    numbering.sequence === 'continuous' &&
    outputMode.value !== 'files_only' &&
    duplexSeparate.value &&
    duplexCountBlankPages.value
      ? overlayFiles.value.slice(0, selectedOverlayIndex.value).filter((file) => Number(file.pages) % 2 === 1).length
      : 0
  return numbering.pageStart + Math.max(0, preceding) + precedingBlanks
})
const previewSampleTotal = computed(() => {
  const numbering = effectivePageNumbering(selectedPageNumberGroup.value, numberingDefaults.value)
  const pages =
    numbering.totalMode === 'combined' ? totalOverlayPages.value : Number(selectedOverlayFile.value?.pages || 1)
  const blanks =
    numbering.sequence === 'continuous' &&
    numbering.totalMode === 'combined' &&
    outputMode.value !== 'files_only' &&
    duplexSeparate.value &&
    duplexCountBlankPages.value
      ? overlayFiles.value.filter((file) => Number(file.pages) % 2 === 1).length
      : 0
  return numbering.pageStart + Math.max(0, pages + blanks - 1)
})
const plannedOutputDir = computed(() => buildOutputDir(overlayRows.value, overlayOutputDir.value))
const mergeNameError = computed(() => {
  try {
    pdfOutputFileName(mergeFileName.value, '合并证据.pdf')
    return ''
  } catch (error) {
    return error.message
  }
})
const plannedMergeOutputPath = computed(() =>
  mergeNameError.value
    ? '请修正合并文件名'
    : buildMergeOutputPath(overlayRows.value, overlayOutputDir.value, mergeFileName.value),
)
const firstHeaderPreview = computed(() => {
  const first = overlayRows.value[0]
  if (!first) return ''
  const row = contentRowsForFile(first).find(
    (item) =>
      item.kind === 'header' &&
      item.source === 'new' &&
      (item.pageStart || 1) <= 1 &&
      (!item.textSegments || item.textSegments.some((segment) => segment.pageStart <= 1 && segment.pageEnd >= 1)),
  )
  return row?.textSegments?.find((segment) => segment.pageStart <= 1 && segment.pageEnd >= 1)?.text || row?.text || ''
})
const firstFooterPreview = computed(() => {
  const first = overlayRows.value[0]
  if (!first) return ''
  const overlay = contentRowsForFile(first)
    .filter((item) => item.kind === 'pageNumber' && item.source === 'new')
    .flatMap((item) => item.numberOverlays || [])
    .find((item) => item.pageStart <= 1 && item.pageEnd >= 1)
  if (!overlay) return ''
  return renderPageNumberTemplate(
    overlay.text,
    Number(first.pageStart || 1) + Number(overlay.numberOffset || 0),
    overlay.numberTotal,
    overlay.numberStyle,
  )
})
const processingNotes = computed(() => {
  const notes = []
  if (removeAnnotations.value) {
    notes.push('删除普通批注及关联弹窗；印章和签名保留，合并时压平外观；已压平到正文的标记不在删除范围内')
  }
  if (outputMode.value === 'merge_only') {
    notes.push('只生成合并 PDF 时，中间单文件副本会在合并成功后清理')
  }
  if (hasExistingRemovalRule.value) {
    notes.push('仅删除已确认的现有页眉、页脚和页码，不使用白色遮盖；无法可靠删除的内容会保留并提示')
  }
  if (hasExistingEditRule.value) {
    notes.push('编辑已确认的现有页眉、页脚和页码后，会在原位置生成可继续识别和编辑的内容')
  }
  if (hasExistingConvertRule.value) {
    notes.push('修改后的现有页眉、页脚和页码会按检测位置重新生成')
  }
  if (hasUnresolvedExistingOverlapRisk.value) {
    notes.push('存在未处理的原页眉页脚，新插入内容可能与旧内容重叠')
  }
  return notes
})
const showProcessingControls = computed(
  () => overlayFiles.value.length > 0 && !mergedImportPlan.value && workflowMode.value !== 'split',
)
const showSessionSummary = computed(
  () => overlayFiles.value.length > 0 && !mergedImportPlan.value && workflowMode.value !== 'split',
)
const showSplitResultActions = computed(
  () =>
    workflowMode.value === 'split' &&
    !mergedImportPlans.value.length &&
    overlayFiles.value.length > 0 &&
    !mergedImportPlan.value &&
    hasSourceSplitRanges.value,
)
const showExistingHeaderFooterControls = computed(
  () => workflowMode.value !== 'split' && overlayFiles.value.length > 0 && !mergedImportPlan.value,
)
const showRuleActionNotes = computed(
  () => (showProcessingControls.value || showSplitResultActions.value) && processingNotes.value.length > 0,
)
const splitReplacementOutputDirValue = computed(
  () => splitReplacementOutputDir.value || defaultSplitReplacementOutputDir(),
)
const processButtonText = computed(() => (workflowMode.value === 'merge' ? '执行分项证据处理' : '执行合并证据处理'))
const autoCleanupHeaderEnabled = computed(() => overlayFiles.value.some((file) => file.removeExistingHeader))
const autoCleanupFooterEnabled = computed(() =>
  overlayFiles.value.some((file) => file.removeExistingFooter || file.removeExistingPageNumber),
)
const hasDetectedExistingHeaderFooter = computed(() => overlayFiles.value.some((file) => hasExistingHeaderFooter(file)))
const existingElementRows = computed(() => {
  // Cross-file page number sequence validation for single-page files:
  // collect all page number values across files, then for each single-page
  // file's page-number candidate, check if it forms a continuous sequence
  // (±1) with another file's page number.  If not, mark as low confidence.
  const allPnValues = new Set()
  for (const file of overlayFiles.value) {
    for (const el of file.existingElements || []) {
      if (el.kind === 'pageNumber' && el.pageStart === el.pageEnd) {
        const value = parsePageNumberValue(el.detectedText)
        if (value != null) allPnValues.add(value)
      }
    }
  }
  return overlayFiles.value.flatMap((file) =>
    (file.existingElements || []).map((element) => {
      let lowConfidence = element.lowConfidence
      if (element.kind === 'pageNumber' && element.pageStart === element.pageEnd) {
        const value = parsePageNumberValue(element.detectedText)
        if (value != null) {
          const hasAdjacent = allPnValues.has(value - 1) || allPnValues.has(value + 1)
          lowConfidence = !hasAdjacent
        }
      }
      return {
        key: `${file.path}|${elementIdentity(element)}`,
        file,
        fileName: file.name,
        element,
        lowConfidence,
      }
    }),
  )
})
const existingHeaderCount = computed(
  () => existingElementRows.value.filter((row) => row.element.kind === 'header').length,
)
const existingFooterCount = computed(
  () => existingElementRows.value.filter((row) => row.element.kind === 'footerText').length,
)
const existingPageNumberCount = computed(
  () => existingElementRows.value.filter((row) => row.element.kind === 'pageNumber').length,
)
const hasExistingRemovalRule = computed(() =>
  existingElementRows.value.some((row) => row.element.decision === 'delete'),
)
const existingRemovalCount = computed(
  () => existingElementRows.value.filter((row) => row.element.decision === 'delete').length,
)
const hasExistingEditRule = computed(() =>
  overlayFiles.value.some(
    (file) =>
      (file.existingHeaderArtifact && file.existingHeaderEdited && !file.removeExistingHeader) ||
      (file.existingFooterArtifact && file.existingFooterEdited && !file.removeExistingFooter),
  ),
)
const hasExistingConvertRule = computed(() =>
  overlayFiles.value.some(
    (file) =>
      (file.convertPlainHeader && !file.removeExistingHeader) ||
      (file.convertPlainFooter && !file.removeExistingFooter) ||
      (file.convertPlainPageNumber && !file.removeExistingPageNumber),
  ),
)
const existingEditCount = computed(
  () => existingElementRows.value.filter((row) => row.element.decision === 'edit').length,
)
const hasUnresolvedExistingOverlapRisk = computed(() => {
  const insertsHeader = insertHeaderFooterEnabled.value && headerMode.value !== 'none'
  const insertsFooter = insertHeaderFooterEnabled.value && footerEnabled.value
  return overlayFiles.value.some(
    (file) =>
      (insertsHeader && hasExistingHeader(file) && !file.removeExistingHeader && !file.convertPlainHeader) ||
      (insertsFooter && hasExistingFooter(file) && !file.removeExistingFooter && !file.convertPlainFooter) ||
      (insertsFooter && hasExistingPageNumber(file) && !file.removeExistingPageNumber && !file.convertPlainPageNumber),
  )
})
const clearingBookmarks = ref(false)
const exportingCatalog = ref(false)
const evidenceListBusy = computed(
  () =>
    importingEvidence.value ||
    checkingOverlayPages.value ||
    overlaying.value ||
    deepDetecting.value ||
    clearingBookmarks.value ||
    exportingCatalog.value ||
    mergedBatchBusy.value,
)
const filenameExtractionErrors = computed(() => filenameHeaderErrors(overlayRows.value, currentRules.value))
const canApplyOverlay = computed(
  () =>
    !filenameExtractionErrors.value.length &&
    (outputMode.value === 'files_only' || !mergeNameError.value) &&
    !failedDocumentImports.value.length &&
    overlayFiles.value.length > 0 &&
    overlayFiles.value.every((file) => Number(file.pages) > 0) &&
    !importingEvidence.value &&
    !checkingOverlayPages.value &&
    !overlaying.value &&
    !deepDetecting.value &&
    hasApplicableProcessingRule.value,
)
const canApplySplitReplacement = computed(
  () =>
    showSplitResultActions.value &&
    !filenameExtractionErrors.value.length &&
    totalOverlayPages.value > 0 &&
    !overlaying.value &&
    hasApplicableProcessingRule.value,
)
const hasApplicableProcessingRule = computed(
  () =>
    outputMode.value !== 'files_only' ||
    optimizeSizeEnabled.value ||
    normalizeA4.value ||
    removeAnnotations.value ||
    bookmarkEnabled.value ||
    bookmarkRemoveExisting.value ||
    hasExistingEditRule.value ||
    hasExistingConvertRule.value ||
    hasExistingRemovalRule.value ||
    (insertHeaderFooterEnabled.value &&
      ((headerInsertEnabled.value && headerMode.value !== 'none') || footerInsertEnabled.value || footerEnabled.value)),
)

const currentRules = computed(() => ({
  normalizeA4: normalizeA4.value,
  a4Orientation: a4Orientation.value,
  a4ContentRotation: a4ContentRotation.value,
  a4ContentMarginMm: a4ContentMarginMm.value,
  rasterDpi: rasterDpi.value,
  removeAnnotations: removeAnnotations.value,
  bookmarkEnabled: bookmarkEnabled.value,
  bookmarkRemoveExisting: bookmarkRemoveExisting.value,
  bookmarkLabelSource: bookmarkLabelSource.value,
  annotationKinds: annotationKinds.value,
  cleanupHeaderEnabled: autoCleanupHeaderEnabled.value,
  cleanupFooterEnabled: autoCleanupFooterEnabled.value,
  cleanupHeaderHeightMm: cleanupHeaderHeightMm.value,
  cleanupFooterHeightMm: cleanupFooterHeightMm.value,
  headerMode: insertHeaderFooterEnabled.value ? headerMode.value : 'none',
  headerInsertEnabled: insertHeaderFooterEnabled.value && headerInsertEnabled.value,
  headerText: headerText.value,
  headerPrefix: headerPrefix.value,
  headerSuffix: headerSuffix.value,
  headerDateValue: splitNameDateValue.value,
  headerAlign: headerAlign.value,
  headerFontSize: headerFontSize.value,
  headerFontFamily: headerFontFamily.value,
  headerMarginMm: headerMarginMm.value,
  headerOffsetXMm: headerOffsetXMm.value,
  headerColor: headerColor.value,
  headerGroups: insertHeaderFooterEnabled.value ? headerGroups.value : [],
  footerTextGroups: insertHeaderFooterEnabled.value && footerInsertEnabled.value ? footerTextGroups.value : [],
  pageNumberGroups: insertHeaderFooterEnabled.value && footerEnabled.value ? pageNumberGroups.value : [],
  // Global group: shared group instances used by ALL files when enabled (gated by main switch)
  _globalApply: insertHeaderFooterEnabled.value && globalApplyEnabled.value,
  _globalHeaderGroup: insertHeaderFooterEnabled.value && globalApplyEnabled.value ? selectedHeaderGroup.value : null,
  _globalFooterTextGroup:
    insertHeaderFooterEnabled.value && globalApplyEnabled.value ? selectedFooterTextGroup.value : null,
  _globalPageNumberGroup:
    insertHeaderFooterEnabled.value && globalApplyEnabled.value ? selectedPageNumberGroup.value : null,
  footerEnabled: insertHeaderFooterEnabled.value && footerEnabled.value,
  footerText: footerText.value,
  footerContinuous: footerContinuous.value,
  footerAlign: footerAlign.value,
  footerFontSize: footerFontSize.value,
  footerFontFamily: footerFontFamily.value,
  footerMarginMm: footerMarginMm.value,
  footerOffsetXMm: footerOffsetXMm.value,
  footerColor: footerColor.value,
  footerInsertEnabled: insertHeaderFooterEnabled.value && footerInsertEnabled.value,
  footerTextContent: footerTextContent.value,
  footerTextAlign: footerTextAlign.value,
  footerTextFontSize: footerTextFontSize.value,
  footerTextFontFamily: footerTextFontFamily.value,
  footerTextMarginMm: footerTextMarginMm.value,
  footerTextOffsetXMm: footerTextOffsetXMm.value,
  footerTextColor: footerTextColor.value,
  pageNumberEnabled: insertHeaderFooterEnabled.value && footerEnabled.value,
  pageNumberSequence: pageNumberSequence.value,
  pageNumberStyle: pageNumberStyle.value,
  pageNumberTemplate: pageNumberTemplate.value,
  pageNumberRegion: pageNumberRegion.value,
  pageNumberAlign: footerAlign.value,
  pageNumberFontSize: footerFontSize.value,
  pageNumberFontFamily: footerFontFamily.value,
  pageNumberMarginMm: footerMarginMm.value,
  pageNumberOffsetXMm: footerOffsetXMm.value,
  pageNumberColor: footerColor.value,
  pageNumberDuplexMode: pageNumberDuplexMode.value,
  numberingDefaults: numberingDefaults.value,
  pageNumberShowTotal: pageNumberShowTotal.value,
  insertExceptions: insertHeaderFooterEnabled.value ? insertExceptions.value : [],
  selectedHeaderGroupId: selectedHeaderGroupId.value,
  selectedFooterTextGroupId: selectedFooterTextGroupId.value,
  selectedPageNumberGroupId: selectedPageNumberGroupId.value,
  outputMode: outputMode.value,
  duplexSeparate: duplexSeparate.value,
  duplexCountBlankPages: duplexCountBlankPages.value,
  mergeAfterProcessing: outputMode.value !== 'files_only',
  mergeFileName: mergeFileName.value,
  fileSuffixEnabled: fileSuffixEnabled.value,
  fileSuffixText: fileSuffixText.value,
}))

const numberedSeparatorMode = computed(
  () =>
    workflowMode.value === 'merge' &&
    outputMode.value !== 'files_only' &&
    duplexSeparate.value &&
    duplexCountBlankPages.value,
)
const numberedSeparatorFiles = computed(() =>
  numberedSeparatorMode.value
    ? overlayRows.value.map((file) => ({ ...file, pages: Number(file.pages) + (Number(file.pages) % 2) }))
    : overlayRows.value,
)
const numberedSeparatorRules = computed(() =>
  numberedSeparatorMode.value ? { ...currentRules.value, duplexCountBlankPages: false } : currentRules.value,
)
const resolvedHeaderFooter = computed(() =>
  resolveHeaderFooterItems(numberedSeparatorFiles.value, numberedSeparatorRules.value, overlayOutputDir.value),
)

const {
  detectAllHeaderFooter,
  candidateKey,
  fileExistingStatus,
  hasExistingHeader,
  hasExistingFooter,
  hasExistingPageNumber,
} = useEvidencePdfDetection({
  overlayRows,
  detectingAllHeaderFooter,
  detectionProgressText,
  cleanupHeaderHeightMm,
  cleanupFooterHeightMm,
})

const {
  showRulePreviewOverlays,
  previewHeaderText,
  previewFooterText,
  previewHeaderStyle,
  previewFooterStyle,
  truePreviewFrameStyle,
  deletionPreviewMarkers,
  convertedExistingPreviewOverlays,
  headerFooterOverflowWarnings,
  refreshPreview,
  safeRefreshPreview,
  movePreviewPage,
  selectPreviewRow: selectPreviewRowNow,
  renderTruePreview,
  handlePreviewLoaded,
  handlePreviewError,
} = useEvidencePdfPreview({
  selectedOverlayFile,
  selectedOverlayIndex,
  previewPage,
  previewReloadKey,
  previewData,
  truePreview,
  truePreviewLoading,
  previewMaxPage,
  mergedImportPlan,
  overlayRows,
  currentRules,
  resolvedHeaderFooter,
  overlayOutputDir,
  insertHeaderFooterEnabled,
  headerInsertEnabled,
  headerMode,
  footerInsertEnabled,
  footerEnabled,
  footerContinuous,
  totalOverlayPages,
  headerAlign,
  headerMarginMm,
  headerFontSize,
  headerFontFamily,
  headerOffsetXMm,
  headerColor,
  footerAlign,
  footerMarginMm,
  footerFontSize,
  footerFontFamily,
  footerOffsetXMm,
  footerColor,
  footerText,
  selectedFooterTextGroup,
  pageNumberStyle,
  removeAnnotations,
  annotationKinds,
  cleanupHeaderHeightMm,
  cleanupFooterHeightMm,
  selectedFooterCandidateKey,
})

const {
  batchRunning,
  batchStopRequested,
  batchProgress,
  reviewedPlanCount,
  pendingDetectionCount,
  removeMergedImportPlan,
  activateMergedImportPlan,
  requestStopMergedBatch,
  detectAllMergedImports,
  splitReviewedMergedImports,
  mergedPlanStatus,
  reopenMergedImportPlan,
  mergedImportWarnings,
  mergedImportGaps,
  fillMergedImportGaps,
  splitRangeRowKey,
  selectedMergedImportRange,
  previewPageRange,
  isPreviewPageAtRangeStart,
  isNextPageAtRangeStart,
  canUndoMergedImport,
  canRedoMergedImport,
  canMergeCurrentMergedImportRange,
  importMergedPdfAsEvidence,
  detectMergedImportPlan,
  executeMergedImportPlan,
  selectMergedImportOutputDir,
  cancelMergedImportPlan,
  splitOutputNamePreview,
  selectMergedImportRange,
  setSelectedMergedRangeStart,
  setSelectedMergedRangeEnd,
  splitMergedImportFromCurrentPage,
  splitMergedImportAfterCurrentPage,
  applyMergedRangeBatch,
  insertMergedImportRangeAfter,
  mergeCurrentMergedImportRangeIntoPrevious,
  undoMergedImportEdit,
  redoMergedImportEdit,
  onMergedRangeStartChanged,
  onMergedRangeEndChanged,
  removeMergedImportRange,
  sortMergedImportItems,
  reorderMergedImportRanges,
  mergedImportRangePageCount,
  mergedImportSourceText,
} = useEvidencePdfMergedImport({
  overlayFiles,
  overlayOutputDir,
  importingMergedPdf,
  detectingMergedImport,
  splittingMergedImport,
  mergedImportPlan,
  mergedImportPlans,
  selectedMergedImportIndex,
  selectedOverlayIndex,
  previewPage,
  truePreview,
  splitNamePrefix,
  splitNameSuffix,
  splitNameDateValue,
  splitNameSeparator,
  splitNameCustomSeparator,
  splitReplacementOutputDir,
  removeBlankPages,
  previewMaxPage,
  cleanupHeaderHeightMm,
  cleanupFooterHeightMm,
  detectAllHeaderFooter,
  refreshPreview,
  safeRefreshPreview,
  applyWorkflowDefaults,
  refreshOverlayPageCounts,
})

const mergedRangeBatchVisible = ref(false)
const mergedRangeBatchSource = ref(null)
const mergedRangeBatchMode = ref('count')
function openMergedRangeBatch(row = selectedMergedImportRange.value, mode = 'count') {
  if (mergedBatchBusy.value || mergedImportPlan.value?.splitRequest || !row) return
  if (mergedImportRangePageCount(row) < 2) {
    ElMessage.info('这个页段只有一页，请选择较长页段再批量分段')
    return
  }
  splitRangeRowKey(row)
  mergedRangeBatchMode.value = mode
  mergedRangeBatchSource.value = { ...row }
  mergedRangeBatchVisible.value = true
}
function handleMergedRangeCommand(command, row, index) {
  if (command === 'insert') insertMergedImportRangeAfter(row)
  else if (command === 'batch') openMergedRangeBatch(row)
  else if (command === 'remove') removeMergedImportRange(index)
}
function applyMergedRangeBatchAndClose(payload) {
  if (applyMergedRangeBatch(payload)) mergedRangeBatchVisible.value = false
}
watch(
  () => mergedImportPlan.value?.inputPath,
  () => {
    mergedRangeBatchVisible.value = false
  },
)

const mergedBatchBusy = computed(
  () => batchRunning.value || importingMergedPdf.value || detectingMergedImport.value || splittingMergedImport.value,
)
function retryMergedPlan(plan) {
  if (mergedBatchBusy.value) return
  activateMergedImportPlan(plan)
  void executeMergedImportPlan()
}
watch(
  () => ({
    plan: mergedImportPlan.value,
    contents: JSON.stringify([
      mergedImportPlan.value?.items?.map((row) => [row.name, row.pageStart, row.pageEnd, row.source]),
      mergedImportPlan.value?.outputDir,
      splitNamePrefix.value,
      splitNameSuffix.value,
      splitNameDateValue.value,
      splitNameSeparator.value,
      splitNameCustomSeparator.value,
      removeBlankPages.value,
    ]),
  }),
  (current, previous) => {
    if (current.plan && current.plan === previous?.plan && current.contents !== previous.contents)
      current.plan.reviewed = false
  },
)

watch(selectedOverlayFile, (newFile, oldFile) => {
  if (newFile?.path !== oldFile?.path) previewPage.value = 1
  truePreview.value = null
  selectedFooterCandidateKey.value = newFile?.footerCandidateChoices?.[0]
    ? candidateKey(newFile.footerCandidateChoices[0])
    : ''
  // Parameter following: when switching to a new file, sync its group params
  // from the first file (overlayFiles[0]) if the new file still has defaults.
  if (newFile && oldFile && newFile !== oldFile) {
    const source = overlayFiles.value[0]
    if (source && source !== newFile) {
      syncGroupParamsFromSource(source, newFile)
    }
  }
})

watch(
  [previewPage, currentRules],
  () => {
    truePreview.value = null
  },
  {
    deep: true,
  },
)

// Parameter following: copy style params from source file's group to target,
// only if target still has default values (never been explicitly set).
const STYLE_KEYS = ['align', 'fontSize', 'fontFamily', 'marginMm', 'offsetXMm', 'color']
const DEFAULTS = {
  header: { align: 'center', fontSize: 12, fontFamily: 'auto', marginMm: 15, offsetXMm: 0, color: '#000000' },
  footerText: { align: 'left', fontSize: 9, fontFamily: 'auto', marginMm: 10, offsetXMm: 0, color: '#000000' },
  pageNumber: { align: 'center', fontSize: 9, fontFamily: 'auto', marginMm: 10, offsetXMm: 0, color: '#000000' },
}

function syncGroupParamsFromSource(source, target) {
  for (const kind of ['header', 'footerText', 'pageNumber']) {
    const srcGroup = selectedGroupFor(source, kind)
    const tgtGroup = selectedGroupFor(target, kind)
    if (!srcGroup || !tgtGroup) continue
    const defaults = DEFAULTS[kind]
    // Only sync if target group still has all default values
    const isDefault = STYLE_KEYS.every((k) => tgtGroup[k] === defaults[k] || tgtGroup[k] == null)
    if (!isDefault) continue
    // Copy style params from source
    for (const k of STYLE_KEYS) {
      if (srcGroup[k] != null) tgtGroup[k] = srcGroup[k]
    }
  }
  // Trigger reactivity
  overlayFiles.value = [...overlayFiles.value]
}

function applyWorkflowDefaults() {
  if (workflowMode.value === 'split') {
    insertHeaderFooterEnabled.value = false
    headerMode.value = 'none'
    footerEnabled.value = false
    footerContinuous.value = true
    outputMode.value = 'files_only'
    mergeFileName.value = 'split_evidence.pdf'
    return
  }
  insertHeaderFooterEnabled.value = true
  headerMode.value = 'filename'
  footerEnabled.value = false
  footerContinuous.value = true
  outputMode.value = 'files_and_merge'
  mergeFileName.value = '合并证据.pdf'
}

async function selectOverlayFiles() {
  const selected = await open({ multiple: true, filters: DOCUMENT_FILTERS })
  if (selected) await loadEvidenceFiles(Array.isArray(selected) ? selected : [selected])
}

async function handleEvidenceDrop(paths) {
  if (workflowMode.value === 'split') {
    const pdfPaths = paths.filter((path) => documentKind(path) === 'pdf')
    if (pdfPaths.length) await importMergedPdfAsEvidence(pdfPaths)
    return
  }
  const supported = paths.filter((path) => documentKind(path))
  if (supported.length < paths.length) ElMessage.warning('已忽略不支持的格式；可添加 PDF、Word、JPG、PNG、WebP 或 BMP')
  if (supported.length) await loadEvidenceFiles(supported)
}

async function addManualEvidencePdf(failure) {
  const selected = await open({ multiple: false, filters: [{ name: '手动转换后的 PDF', extensions: ['pdf'] }] })
  const path = Array.isArray(selected) ? selected[0] : selected
  if (!path) return
  await loadEvidenceFiles([path])
  if (overlayFiles.value.some((file) => file.path === path)) {
    failedDocumentImports.value = failedDocumentImports.value.filter((item) => item.path !== failure.path)
    ElMessage.success('手动 PDF 已添加，可在文件列表中拖动调整顺序')
  }
}

async function loadEvidenceFiles(paths) {
  if (
    importingEvidence.value ||
    mergedBatchBusy.value ||
    checkingOverlayPages.value ||
    overlaying.value ||
    deepDetecting.value
  ) {
    ElMessage.warning('当前正在读取或处理证据，请完成后再导入')
    return
  }
  importingEvidence.value = true
  let loadingId = null
  try {
    const existing = new Set(overlayFiles.value.flatMap((file) => [file.path, file.sourcePath].filter(Boolean)))
    const imageSources = new Map()
    const candidates = await reviewImageImports(
      [...new Set(paths)].filter((path) => documentKind(path) && !existing.has(path)),
      async (group) => {
        const path = await imageImportDialog.value.open(group)
        if (path) imageSources.set(path, group)
        return path
      },
    )
    const converted = []
    for (const [index, path] of candidates.entries()) {
      try {
        if (documentKind(path) !== 'pdf') {
          loadingId ??= showLoading('正在将文档或图片转为 PDF…')
          emitOperationUpdate(loadingId, `准备 PDF (${index + 1}/${candidates.length})：${fileName(path)}`)
        }
        const resolved = await convertImportDocument(path, tauriCallQuiet)
        converted.push({ ...createEvidenceFile(resolved), sourcePath: path, sourcePaths: imageSources.get(path) })
        failedDocumentImports.value = failedDocumentImports.value.filter((item) => item.path !== path)
      } catch (error) {
        const failure = { path, error: userFacingError(error, '自动转换失败') }
        failedDocumentImports.value = [...failedDocumentImports.value.filter((item) => item.path !== path), failure]
      }
    }
    if (!converted.length) return
    stage.value = 0
    mergedImportPlan.value = null
    mergedImportPlans.value = []
    overlayFiles.value = appendUniqueDocuments(overlayFiles.value, converted)
    if (selectedOverlayIndex.value >= overlayFiles.value.length) selectedOverlayIndex.value = 0
    await refreshOverlayPageCounts()
    await checkExistingBookmarks()
  } finally {
    if (loadingId) hideLoading(loadingId)
    importingEvidence.value = false
  }
}

// 点击处理后才做导入侧无损优化：payload 的 inputPath 换成本次生成的优化副本，
// 返回一个还原函数，把结果里的副本路径换回原件路径（列表匹配、输出命名都基于原件）。
async function optimizePayloadInputsLossless(payload) {
  const noop = (data) => data
  if (!optimizeSizeEnabled.value || !payload?.items?.length) return noop
  const originals = [...new Set(payload.items.map((item) => item.inputPath).filter(Boolean))]
  if (!originals.length) return noop
  const outputDir = payload.session?.outputRule?.outputDir || parentDir(payload.items[0]?.outputPath || '')
  // 整个优化阶段只显示一个统一的 Doclet 操作项，逐文件进度通过 update 上报；
  // 同时把真实进度写进上方进度栏（优化阶段后端不发 docsy-operation-progress 事件）
  const loadingId = showLoading('Doclet 正在无损优化 PDF…')
  const reportOptimizeProgress = (index, total, path) => {
    const label = `正在优化体积 ${index}/${total}: ${fileName(path)}`
    emitOperationUpdate(loadingId, label)
    overlayProgressLabel.value = label
    if (!overlayProgressTimer) overlayProgressText.value = label
  }
  let decisions
  try {
    decisions = await optimizeImportsLossless(originals, outputDir, reportOptimizeProgress)
  } finally {
    hideLoading(loadingId)
  }
  const originalToCopy = new Map()
  const copyToOriginal = new Map()
  decisions.forEach((decision, index) => {
    if (!decision.optimized) return
    originalToCopy.set(originals[index], decision.path)
    copyToOriginal.set(decision.path, originals[index])
  })
  const summary = summarizeOptimizedImports(decisions)
  if (summary.count > 0) {
    ElMessage.success(
      `处理前已优化 ${summary.count} 个文件(共 ${formatFileSize(summary.inputSize)} → ${formatFileSize(summary.outputSize)});原件未修改,优化副本保存在输出文件夹`,
    )
  }
  if (originalToCopy.size) {
    payload.items.forEach((item) => {
      const copy = originalToCopy.get(item.inputPath)
      if (copy) item.inputPath = copy
    })
  }
  return (data) => {
    if (!copyToOriginal.size || !data) return data
    ;(data.results || []).forEach((item) => {
      const original = copyToOriginal.get(item.inputPath)
      if (original) item.inputPath = original
    })
    ;(data.failed || []).forEach((item) => {
      const original = copyToOriginal.get(item.path)
      if (original) item.path = original
    })
    return data
  }
}

// 导出结果就地优化的体积收益汇报（后端返回的 optimize 汇总）
function notifyExportOptimizeSummary(data) {
  const opt = data?.optimize
  if (!opt || !opt.count) return
  ElMessage.success(`导出结果已就地优化 ${opt.count} 个文件：共 ${sizeSavingText(opt.inputSize, opt.outputSize)}`)
}

async function checkExistingBookmarks() {
  existingBookmarkCount.value = 0
  existingBookmarkAlertVisible.value = true
  const files = overlayFiles.value
  if (!files.length) return
  let count = 0
  for (const file of files) {
    try {
      const result = await tauriCallQuiet('has_pdf_bookmarks', { input: file.path })
      if (result.ok && result.data) count++
    } catch {
      // 忽略单个文件检查失败
    }
  }
  existingBookmarkCount.value = count
}

async function clearExistingBookmarks() {
  if (clearingBookmarks.value || evidenceListBusy.value) return
  try {
    await ElMessageBox.confirm(
      `确认清除这 ${existingBookmarkCount.value} 个 PDF 文件中的已有书签吗？此操作将直接更新原文件书签。`,
      '清除书签确认',
      {
        confirmButtonText: '清除书签',
        cancelButtonText: '取消',
        type: 'warning',
      },
    )
  } catch {
    return
  }
  clearingBookmarks.value = true
  let cleared = 0
  let failed = 0
  let firstError = ''
  try {
    const files = overlayFiles.value
    for (const file of files) {
      try {
        const result = await tauriCallSafe('has_pdf_bookmarks', { input: file.path })
        if (result.ok && result.data) {
          const rm = await tauriCallSafe('remove_pdf_bookmarks', { input: file.path })
          if (rm.ok) {
            cleared++
          } else {
            failed++
            if (!firstError) firstError = rm.error || '清除书签失败'
          }
        }
      } catch (err) {
        failed++
        if (!firstError) firstError = err?.message || '清除书签失败'
      }
    }
    if (failed === 0 && cleared > 0) {
      existingBookmarkCount.value = 0
      existingBookmarkAlertVisible.value = false
      ElMessage.success(`已清除 ${cleared} 个文件的书签`)
    } else if (failed > 0 && cleared > 0) {
      await checkExistingBookmarks()
      ElMessage.warning(`已清除 ${cleared} 个文件的书签，${failed} 个失败：${firstError}`)
    } else if (failed > 0) {
      ElMessage.error(`清除书签失败：${firstError}`)
    } else {
      existingBookmarkCount.value = 0
      existingBookmarkAlertVisible.value = false
      ElMessage.info('未发现需要清除的书签')
    }
  } finally {
    clearingBookmarks.value = false
  }
}

useWindowFileDrop({
  onEnter: () => {
    evidenceDragging.value = true
  },
  onLeave: () => {
    evidenceDragging.value = false
  },
  onDrop: handleEvidenceDrop,
})

async function selectOverlayOutputDir() {
  const selected = await open({
    title: '选择证据输出文件夹（仅选择文件夹）',
    directory: true,
  })
  if (selected) overlayOutputDir.value = selected
}

async function openWorkbenchPath(path, fallback = '无法打开目标路径') {
  if (path) await openPathWithFeedback(path, fallback)
}

async function openPlannedOutputDir() {
  if (!overlayFiles.value.length) return
  await openPathWithFeedback(plannedOutputDir.value, '无法打开文件夹')
}

async function openEvidenceFile(row) {
  const path = row?.outputPath || row?.path
  if (!path) return
  await openPathWithFeedback(path, '无法打开 PDF 文件')
}

async function selectSplitReplacementOutputDir() {
  const selected = await open({
    title: '选择拆分输出文件夹（仅选择文件夹）',
    directory: true,
  })
  if (selected) splitReplacementOutputDir.value = selected
}

function defaultSplitReplacementOutputDir() {
  const base = overlayOutputDir.value || parentDir(overlayFiles.value[0]?.path || '.')
  return `${base}/页眉页码替换`
}

async function refreshOverlayPageCounts() {
  if (checkingOverlayPages.value) return
  checkingOverlayPages.value = true
  try {
    for (const file of overlayFiles.value) {
      file.statusText = '读取页数'
      file.statusType = 'warning'
      const result = await tauriCallQuiet('get_pdf_page_count', { input: file.path })
      if (result.ok) {
        file.pages = result.data
        file.statusText = '就绪'
        file.statusType = 'success'
      } else {
        file.pages = 0
        file.statusText = '页数失败'
        file.statusType = 'danger'
      }
    }
  } finally {
    checkingOverlayPages.value = false
  }
}

function openHeaderFooterSettings() {
  ensureReplacementPreset()
  headerFooterSettingsVisible.value = true
}

function applyHeaderFooterSettings() {
  headerFooterSettingsVisible.value = false
  refreshPreview()
}

function applyReplacementPreset() {
  insertHeaderFooterEnabled.value = true
  headerInsertEnabled.value = true
  footerInsertEnabled.value = true
  pageNumberShowTotal.value = true
  normalizeA4.value = false
  a4Orientation.value = 'preserve'
  a4ContentRotation.value = 'none'
  a4ContentMarginMm.value = 10
  removeAnnotations.value = false
  cleanupHeaderHeightMm.value = 18
  cleanupFooterHeightMm.value = 18
  // Reset the selected file's groups to a single default each
  const file = selectedOverlayFile.value
  if (file) {
    const headerGroup = createDefaultHeaderGroup()
    headerGroup.mode = workflowMode.value === 'split' ? 'per_file' : 'filename'
    file.headerGroups = [headerGroup]
    file.footerTextGroups = [createDefaultFooterTextGroup()]
    file.pageNumberGroups = [createDefaultPageNumberGroup()]
    file.selectedHeaderGroupId = headerGroup.id
    file.selectedFooterTextGroupId = 'ft1'
    file.selectedPageNumberGroupId = 'pn1'
  }
  footerEnabled.value = true
  footerContinuous.value = true
  footerText.value = '{page}/{total}'
  outputMode.value = 'files_and_merge'
  refreshPreview()
}

function hasReplacementRule() {
  return (
    (insertHeaderFooterEnabled.value &&
      (headerMode.value !== 'none' || footerInsertEnabled.value || footerEnabled.value)) ||
    hasExistingEditRule.value ||
    hasExistingConvertRule.value ||
    hasExistingRemovalRule.value
  )
}

function ensureReplacementPreset() {
  if (!hasReplacementRule()) {
    applyReplacementPreset()
  }
}

/** When suffix is disabled, check if output files already exist and prompt user. */
async function resolveSuffixConflicts(payload) {
  if (fileSuffixEnabled.value) return payload
  const items = payload.items || []
  const conflicts = []
  for (const item of items) {
    try {
      if (await localFileExists(item.outputPath)) conflicts.push(item)
    } catch {
      /* ignore check errors */
    }
  }
  if (!conflicts.length) return payload

  let action
  try {
    await ElMessageBox.confirm(`${conflicts.length} 个输出文件已存在同名文件。`, '文件名冲突', {
      confirmButtonText: '覆盖已有文件',
      cancelButtonText: '共存（自动加序号）',
      distinguishCancelAndClose: true,
      type: 'warning',
    })
    action = 'overwrite'
  } catch (e) {
    action = e === 'cancel' ? 'coexist' : null
  }
  if (!action) return null // user closed dialog → abort

  if (action === 'coexist') {
    for (const item of items) {
      if (!conflicts.includes(item)) continue
      const dot = item.outputPath.lastIndexOf('.')
      const base = dot > 0 ? item.outputPath.slice(0, dot) : item.outputPath
      const ext = dot > 0 ? item.outputPath.slice(dot) : '.pdf'
      let seq = 1
      let candidate
      do {
        candidate = `${base}_${seq}${ext}`
        seq++
      } while (await localFileExists(candidate).catch(() => false))
      item.outputPath = candidate
    }
    // Also update session items
    for (const sessionItem of payload.session?.items || []) {
      const matched = items.find((it) => it.inputPath === sessionItem.sourcePath)
      if (matched) sessionItem.outputPath = matched.outputPath
    }
  }
  return payload
}

async function applySplitHeaderFooterReplacement() {
  if (!canApplySplitReplacement.value) return
  ensureReplacementPreset()
  headerFooterSettingsVisible.value = false
  overlaying.value = true
  try {
    const outputDir = splitReplacementOutputDirValue.value
    const rules = {
      ...currentRules.value,
      outputMode: 'files_only',
      mergeAfterProcessing: false,
    }
    overlayRows.value.forEach((file) => syncLegacyExistingElementState(file))
    const conflictConfirmed = await checkAndConfirmKeepInsertConflicts(overlayRows.value, rules)
    if (!conflictConfirmed) {
      overlaying.value = false
      return
    }
    let payload = buildEvidencePdfRulePayload(overlayRows.value, rules, outputDir)
    payload = await resolveSuffixConflicts(payload)
    if (!payload) {
      overlaying.value = false
      return
    }
    payload.optimizeOutput = optimizeSizeEnabled.value
    const restoreInputs = await optimizePayloadInputsLossless(payload)
    overlayRows.value.forEach((file) => {
      file.statusText = '替换中'
      file.statusType = 'warning'
      file.statusDetail = ''
    })

    const result = await tauriCallSafe('apply_evidence_pdf_rules', { args: payload })
    restoreInputs(result.ok ? result.data : null)
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '证据 PDF 处理失败'))
      overlayFiles.value.forEach((file) => {
        file.statusText = '失败'
        file.statusType = 'danger'
      })
      return
    }
    notifyExportOptimizeSummary(result.data)

    const successByInput = new Map((result.data.results || []).map((item) => [item.inputPath, item]))
    const failedByInput = new Map((result.data.failed || []).map((item) => [item.path, item]))
    overlayFiles.value.forEach((file) => {
      const success = successByInput.get(file.path)
      const failed = failedByInput.get(file.path)
      if (success) {
        file.path = success.outputPath
        file.outputPath = success.outputPath
        file.name = fileName(success.outputPath)
        const warnings = success.warnings || []
        file.statusDetail = [
          annotationRemovalSummary([success]),
          ...formatProcessingWarningSummary([{ inputPath: file.path, warnings }]),
        ]
          .filter(Boolean)
          .join('；')
        file.statusText = warnings.length ? '已替换，需注意' : '已替换'
        file.statusType = warnings.length ? 'warning' : 'success'
      } else if (failed) {
        file.statusText = '失败'
        file.statusType = 'danger'
        file.statusDetail = userFacingError(failed.message, '处理失败', 300)
      }
    })
    overlayOutputDir.value = outputDir
    splitReplacementOutputDir.value = outputDir
    selectedOverlayIndex.value = 0
    previewPage.value = 1
    refreshPreview()

    const failedCount = result.data.failed?.length || 0
    const successCount = result.data.results?.length || 0
    const warningCount = (result.data.results || []).filter((item) => item.warnings?.length).length
    if (result.data.cancelled) {
      ElMessage.warning(`处理已取消，已完成 ${successCount} 个 PDF；未处理文件保持原样`)
    } else if (failedCount) {
      ElMessage.warning(`已替换 ${successCount} 个，失败 ${failedCount} 个`)
    } else if (warningCount) {
      ElMessage.warning(`已替换 ${successCount} 个 PDF，其中 ${warningCount} 个有处理提示`)
    } else {
      ElMessage.success(`已替换 ${successCount} 个 PDF`)
    }
  } catch (err) {
    ElMessage.error(userFacingError(err?.message || err, '页眉页码替换失败'))
  } finally {
    overlaying.value = false
  }
}

async function applyHeaderFooter() {
  if (!canApplyOverlay.value) return
  completedMergePath.value = ''
  completedEvidencePaths.value = []
  overlaying.value = true
  try {
    // Sync existingElement decisions back to legacy file properties before building payload
    overlayRows.value.forEach((file) => syncLegacyExistingElementState(file))
    const conflictConfirmed = await checkAndConfirmKeepInsertConflicts(overlayRows.value, currentRules.value)
    if (!conflictConfirmed) {
      overlaying.value = false
      return
    }
    let payload = buildEvidencePdfRulePayload(
      numberedSeparatorFiles.value,
      numberedSeparatorRules.value,
      overlayOutputDir.value,
    )
    if (numberedSeparatorMode.value) payload.session.outputRule.duplexCountBlankPages = true
    const catalogFileSnapshot = catalogFilesForCurrentRules()
    if (payload.merge.enabled && payload.merge.duplexSeparate && currentRules.value.duplexCountBlankPages) {
      payload.merge.blankPageJobs = separatorPageJobs(overlayRows.value, resolvedHeaderFooter.value)
    }
    payload = await resolveSuffixConflicts(payload)
    if (!payload) {
      overlaying.value = false
      return
    }
    payload.optimizeOutput = optimizeSizeEnabled.value
    const restoreInputs = await optimizePayloadInputsLossless(payload)

    overlayFiles.value.forEach((file) => {
      file.statusText = '处理中…'
      file.statusType = 'info'
      file.statusDetail = ''
    })

    const overlayStartTime = Date.now()
    overlayProgressLabel.value = ''
    overlayProgressText.value = '正在准备…  0:00'
    // 计时器只负责拼接耗时，文件进度文案来自后端 docsy-operation-progress 事件
    overlayProgressTimer = window.setInterval(() => {
      const elapsed = Math.floor((Date.now() - overlayStartTime) / 1000)
      const m = Math.floor(elapsed / 60)
      const s = String(elapsed % 60).padStart(2, '0')
      overlayProgressText.value = `${overlayProgressLabel.value || '正在处理…'}  ${m}:${s}`
    }, 1000)

    const startTime = Date.now()
    const result = await tauriCallSafe('apply_evidence_pdf_rules', { args: payload })
    restoreInputs(result.ok ? result.data : null)
    const elapsedMs = Date.now() - startTime
    window.clearInterval(overlayProgressTimer)
    overlayProgressTimer = null
    overlayProgressText.value = ''
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, 'PDF 处理失败'))
      overlayFiles.value.forEach((file) => {
        file.statusText = '失败'
        file.statusType = 'danger'
      })
      return
    }
    notifyExportOptimizeSummary(result.data)

    const successByInput = new Map((result.data.results || []).map((item) => [item.inputPath, item]))
    const failedByInput = new Map((result.data.failed || []).map((item) => [item.path, item]))
    overlayFiles.value.forEach((file) => {
      const success = successByInput.get(file.path)
      const failed = failedByInput.get(file.path)
      if (success) {
        file.outputPath = success.outputPath
        const warnings = success.warnings || []
        file.statusDetail = [
          annotationRemovalSummary([success]),
          ...formatProcessingWarningSummary([{ inputPath: file.path, warnings }]),
        ]
          .filter(Boolean)
          .join('；')
        file.statusText = warnings.length ? '完成，需注意' : '完成'
        file.statusType = warnings.length ? 'warning' : 'success'
      } else if (failed) {
        file.statusText = '失败'
        file.statusType = 'danger'
        file.statusDetail = userFacingError(failed.message, '处理失败', 300)
      }
    })

    const failedCount = result.data.failed?.length || 0
    const successCount = result.data.results?.length || 0
    const warningCount = (result.data.results || []).filter((item) => item.warnings?.length).length
    const merge = result.data.merge
    completedMergePath.value = merge?.status === 'done' ? merge.outputPath || '' : ''
    if (workflowMode.value === 'merge' && completedMergePath.value) {
      try {
        const duplex = Boolean(payload.merge?.duplexSeparate)
        const count = await tauriCallQuiet('get_pdf_page_count', { input: completedMergePath.value })
        if (!count.ok) throw new Error('无法读取合并 PDF 的总页数')
        const rows = catalogFromMerge(
          result.data.results || [],
          catalogFileSnapshot,
          duplex,
          count.data,
          Boolean(payload.session?.outputRule?.duplexCountBlankPages),
        )
        const catalog = await tauriCallSafe('export_merged_evidence_catalog', {
          mergedPath: completedMergePath.value,
          rows,
        })
        if (!catalog.ok) throw new Error(userFacingError(catalog.error, '目录保存失败'))
        ElNotification({
          title: '证据目录已生成',
          message: `目录与合并 PDF 保存在同一文件夹：${catalog.data}`,
          type: 'success',
          duration: 0,
        })
      } catch (error) {
        ElNotification({
          title: '合并完成，但目录未生成',
          message: error.message || '无法核对页码',
          type: 'warning',
          duration: 0,
        })
      }
    }
    completedEvidencePaths.value =
      merge?.status === 'done' && merge.outputMode === 'merge_only'
        ? []
        : (result.data.results || []).map((item) => item.outputPath).filter(Boolean)

    // 诊断日志：记录处理结果
    diagLog.info(
      'processing.result',
      `处理完成 ${successCount}/${successCount + failedCount} (${(elapsedMs / 1000).toFixed(1)}s)`,
      {
        elapsedMs,
        successCount,
        failedCount,
        warningCount,
        results: (result.data.results || []).map((r) => ({
          file: r.inputPath?.split(/[/\\]/).pop(),
          warnings: r.warnings,
        })),
        failed: (result.data.failed || []).map((f) => ({
          file: f.path?.split(/[/\\]/).pop(),
          error: f.message?.slice(0, 100),
        })),
        rules: {
          cleanupHeaderEnabled: currentRules.value.cleanupHeaderEnabled,
          cleanupFooterEnabled: currentRules.value.cleanupFooterEnabled,
          headerMode: currentRules.value.headerMode,
          headerInsertEnabled: currentRules.value.headerInsertEnabled,
        },
      },
    )
    // 收集所有有 warning 的文件的具体提示
    const warningDetails = formatProcessingWarningSummary(result.data.results || [])
    const annotationSummary = annotationRemovalSummary(result.data.results || [])
    if (annotationSummary)
      ElNotification({ title: '批注清理结果', message: annotationSummary, type: 'info', duration: 0 })

    if (result.data.cancelled) {
      ElNotification({
        title: '处理已取消',
        message: `已完成 ${successCount} 个 PDF；未处理文件保持原样`,
        type: 'warning',
        duration: 0,
      })
      return
    }

    if (merge?.status === 'done') {
      const cleanupText =
        merge.outputMode === 'merge_only' ? `，已清理 ${merge.removedIntermediates || 0} 个中间副本` : ''
      const msg = `已完成 ${successCount} 个 PDF，并已合并${cleanupText}`
      ElNotification({ title: '处理完成', message: msg, type: 'success', duration: 0 })
      if (warningDetails.length) {
        ElNotification({
          title: '处理提示（已汇总）',
          message: warningDetails.join('\n'),
          type: 'warning',
          duration: 0,
        })
      }
    } else if (failedCount) {
      ElMessage.warning(`已完成 ${successCount} 个，失败 ${failedCount} 个`)
    } else if (warningDetails.length) {
      ElNotification({
        title: `已完成 ${successCount} 个 PDF（提示已汇总）`,
        message: warningDetails.join('\n'),
        type: 'warning',
        duration: 0,
      })
    } else if (merge?.status === 'skipped') {
      ElMessage.warning(`已完成 ${successCount} 个 PDF，${merge.message || '未合并'}`)
    } else {
      ElMessage.success(`已完成 ${successCount} 个 PDF`)
    }
  } catch (err) {
    window.clearInterval(overlayProgressTimer)
    overlayProgressTimer = null
    overlayProgressText.value = ''
    ElMessage.error(userFacingError(err?.message || err, 'PDF 处理失败'))
    overlayFiles.value.forEach((file) => {
      file.statusText = '失败'
      file.statusType = 'danger'
    })
  } finally {
    overlaying.value = false
  }
}

const { displayRowFooter } = useEvidencePdfExistingEditing({
  editingHeaderPath,
  editingFooterPath,
  editingExistingHeaderPath,
  editingExistingFooterPath,
  editingExistingPageNumberPath,
  insertHeaderFooterEnabled,
  headerInsertEnabled,
  headerMode,
  footerInsertEnabled,
  footerEnabled,
  footerContinuous,
  totalOverlayPages,
  currentRules,
  workflowMode,
  footerText,
  hasExistingHeader,
  hasExistingFooter,
  hasExistingPageNumber,
  fileExistingStatus,
  refreshPreview,
})
function hasExistingHeaderFooter(row) {
  return hasExistingHeader(row) || hasExistingFooter(row) || hasExistingPageNumber(row)
}

function openExistingElements(filter = 'all') {
  existingElementsFilter.value = filter
  existingElementsVisible.value = true
}

async function finishQuickCleanupPipeline() {
  // Check if anything was marked for deletion
  const deleteCount = overlayFiles.value.reduce(
    (sum, file) => sum + (file.existingElements || []).filter((e) => e.decision === 'delete').length,
    0,
  )
  if (!deleteCount) {
    ElMessage.info('未选择删除任何内容')
    return
  }

  // Step 3: Confirm
  try {
    await ElMessageBox.confirm(
      `将删除 ${deleteCount} 项已确认的页眉、页脚或页码。不会遮盖正文；无法可靠删除的内容会保留并提示。处理后的文件将放在源文件旁边的 _cleaned 文件夹中。`,
      '确认删除页眉页脚',
      { confirmButtonText: '执行删除', cancelButtonText: '取消', type: 'warning' },
    )
  } catch {
    return
  }

  // Step 4: Auto-set output to _cleaned subfolder next to source files
  const firstFile = overlayFiles.value[0]
  if (!firstFile?.path) return
  const sourceDir = parentDir(firstFile.path)
  const outputDir = `${sourceDir}/_cleaned`

  // Step 5: Sync element decisions to legacy flags the payload builder needs
  overlayFiles.value.forEach((file) => syncLegacyExistingElementState(file))

  // Step 6: Process with minimal settings (only delete, no new headers/footers)
  quickCleanupRunning.value = true
  overlaying.value = true
  try {
    const hasHeaderDelete = overlayFiles.value.some((f) =>
      (f.existingElements || []).some((e) => e.kind === 'header' && e.decision === 'delete'),
    )
    const hasFooterDelete = overlayFiles.value.some((f) =>
      (f.existingElements || []).some(
        (e) => (e.kind === 'footerText' || e.kind === 'pageNumber') && e.decision === 'delete',
      ),
    )
    const cleanupRules = {
      headerMode: 'none',
      headerInsertEnabled: false,
      footerInsertEnabled: false,
      pageNumberEnabled: false,
      footerEnabled: false,
      normalizeA4: false,
      removeAnnotations: false,
      outputMode: 'files_only',
      cleanupHeaderEnabled: hasHeaderDelete,
      cleanupFooterEnabled: hasFooterDelete,
      cleanupHeaderHeightMm: cleanupHeaderHeightMm.value,
      cleanupFooterHeightMm: cleanupFooterHeightMm.value,
    }
    const payload = buildEvidencePdfRulePayload(overlayRows.value, cleanupRules, outputDir)
    payload.optimizeOutput = optimizeSizeEnabled.value
    const restoreInputs = await optimizePayloadInputsLossless(payload)
    overlayRows.value.forEach((file) => {
      file.statusText = '处理中'
      file.statusType = 'warning'
      file.statusDetail = ''
    })

    const result = await tauriCallSafe('apply_evidence_pdf_rules', { args: payload })
    restoreInputs(result.ok ? result.data : null)
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '页眉页脚删除失败'))
      overlayFiles.value.forEach((file) => {
        file.statusText = '失败'
        file.statusType = 'danger'
      })
      return
    }
    notifyExportOptimizeSummary(result.data)

    const successByInput = new Map((result.data.results || []).map((item) => [item.inputPath, item]))
    const failedByInput = new Map((result.data.failed || []).map((item) => [item.path, item]))
    overlayFiles.value.forEach((file) => {
      const success = successByInput.get(file.path)
      const failed = failedByInput.get(file.path)
      if (success) {
        file.outputPath = success.outputPath
        file.statusText = '已完成'
        file.statusType = 'success'
        file.statusDetail = formatProcessingWarningSummary([
          { inputPath: file.path, warnings: success.warnings || [] },
        ]).join('；')
      } else if (failed) {
        file.statusText = '失败'
        file.statusType = 'danger'
        file.statusDetail = userFacingError(failed.message, '处理失败', 300)
      }
    })

    const successCount = result.data.results?.length || 0
    const failedCount = result.data.failed?.length || 0
    if (result.data.cancelled) {
      ElMessage.warning(`删除已取消，已完成 ${successCount} 个 PDF；未处理文件保持原样`)
    } else if (failedCount) {
      ElMessage.warning(`已完成 ${successCount} 个，失败 ${failedCount} 个。输出文件夹：${outputDir}`)
    } else {
      ElMessage.success(`已完成 ${successCount} 个 PDF，输出文件夹：${outputDir}`)
    }
  } catch (err) {
    ElMessage.error(userFacingError(err?.message || err, '页眉页脚删除失败'))
  } finally {
    quickCleanupRunning.value = false
    overlaying.value = false
  }
}

function handleJumpToSettings(kind) {
  existingElementsVisible.value = false
  // Ensure the target section toggle is on
  if (kind === 'header') headerInsertEnabled.value = true
  else if (kind === 'footerText') footerInsertEnabled.value = true
  else if (kind === 'pageNumber') footerEnabled.value = true
  stage.value = 1
  nextTick(() => {
    const el = insertRulesRef.value
    if (el) el.scrollIntoView({ behavior: 'smooth', block: 'start' })
  })
}

function handleExistingElementChange(row) {
  const { file } = row
  syncLegacyExistingElementState(file)
  file.statusText = fileExistingStatus(file).text
  file.statusType = fileExistingStatus(file).type
  truePreview.value = null
  refreshPreview()
}

function syncLegacyExistingElementState(file) {
  const elements = file.existingElements || []
  const applyKind = (kind, legacyName) => {
    const matches = elements.filter((element) => element.kind === kind)
    const edited = matches.find((element) => element.decision === 'edit')
    const representative = edited || matches.find((element) => element.decision !== 'ignore') || matches[0]
    file[`removeExisting${legacyName}`] = matches.some((element) => element.decision === 'delete')
    file[`existing${legacyName}Text`] = representative
      ? representative.decision === 'edit'
        ? representative.editedText
        : representative.detectedText
      : ''
    file[`existing${legacyName}Edited`] = matches.some(
      (element) => element.decision === 'edit' && element.source === 'artifact',
    )
    file[`convertPlain${legacyName}`] = matches.some(
      (element) => element.decision === 'edit' && element.source !== 'artifact',
    )
    file[`keepExisting${legacyName}`] = matches.some((element) => element.decision === 'keep')
  }
  applyKind('header', 'Header')
  applyKind('footerText', 'Footer')
  applyKind('pageNumber', 'PageNumber')
}

// --- 原件保留与新插入冲突确认 ---
const keepConflictDialogVisible = ref(false)
const keepConflictList = ref([])
let keepConflictResolver = null

function openKeepConflictConfirmDialog(conflicts) {
  keepConflictList.value = conflicts.map((c) => ({ ...c }))
  keepConflictDialogVisible.value = true
  return new Promise((resolve) => {
    keepConflictResolver = resolve
  })
}

function batchSetKeepConflictAction(action) {
  keepConflictList.value.forEach((c) => {
    c.action = action
  })
}

function cancelKeepConflictConfirm(done) {
  keepConflictDialogVisible.value = false
  if (keepConflictResolver) {
    keepConflictResolver(false)
    keepConflictResolver = null
  }
  if (typeof done === 'function') done()
}

function confirmKeepConflictDecisions() {
  keepConflictDialogVisible.value = false
  keepConflictList.value.forEach((item) => {
    const file = overlayRows.value.find((f) => f.path === item.filePath)
    if (!file) return

    const legacyKey = item.region === 'header' ? 'Header' : item.region === 'pageNumber' ? 'PageNumber' : 'Footer'
    if (item.action === 'suppress') {
      file[`suppressNew${legacyKey}`] = true
      file[`allowOverlap${legacyKey}`] = false
    } else if (item.action === 'overlap') {
      file[`suppressNew${legacyKey}`] = false
      file[`allowOverlap${legacyKey}`] = true
    } else if (item.action === 'delete') {
      file[`suppressNew${legacyKey}`] = false
      file[`allowOverlap${legacyKey}`] = false
      file[`removeExisting${legacyKey}`] = true
      const elements = file.existingElements || []
      const matchKind = item.region === 'header' ? 'header' : item.region === 'pageNumber' ? 'pageNumber' : 'footerText'
      elements.forEach((el) => {
        if (el.kind === matchKind) el.decision = 'delete'
      })
      syncLegacyExistingElementState(file)
    }
  })

  if (keepConflictResolver) {
    keepConflictResolver(true)
    keepConflictResolver = null
  }
}

async function checkAndConfirmKeepInsertConflicts(files, rules) {
  clearStaleKeepInsertFlags(files)
  const conflicts = detectKeepInsertConflicts(files, rules)
  if (!conflicts.length) return true
  return await openKeepConflictConfirmDialog(conflicts)
}

async function previewExistingElement(row) {
  // Previewing closes the dialog; do not let that trigger the quick-cleanup pipeline
  quickCleanupPipeline = false
  const index = overlayFiles.value.findIndex((file) => file.path === row.file.path)
  if (index < 0) return
  selectedOverlayIndex.value = index
  await nextTick()
  if (selectedOverlayFile.value?.path !== row.file.path) return
  previewPage.value = Math.min(previewMaxPage.value, Math.max(1, Number(row.element.pageStart || 1)))
  selectedFooterCandidateKey.value = row.element.id
  truePreview.value = null
  refreshPreview()
}

function keepAllExistingElements() {
  let count = 0
  for (const file of overlayFiles.value) {
    for (const el of file.existingElements || []) {
      if (!el.decision) {
        el.decision = 'keep'
        count++
      }
    }
    const status = fileExistingStatus(file)
    file.statusText = status.text
    file.statusType = status.type
    syncLegacyExistingElementState(file)
  }
  if (count > 0) {
    ElMessage.success(`已保留 ${count} 个检测项`)
  } else {
    ElMessage.info('没有待确认的检测项')
  }
}

function ignoreAllExistingElements() {
  let count = 0
  for (const file of overlayFiles.value) {
    for (const el of file.existingElements || []) {
      if (!el.decision) {
        el.decision = 'ignore'
        count++
      }
    }
    const status = fileExistingStatus(file)
    file.statusText = status.text
    file.statusType = status.type
    syncLegacyExistingElementState(file)
  }
  if (count > 0) {
    ElMessage.success(`已忽略 ${count} 个检测项`)
  } else {
    ElMessage.info('没有待确认的检测项')
  }
}

async function immediateDeleteExistingHeaderFooter() {
  if (!overlayFiles.value.length) {
    ElMessage.info('请先导入 PDF 文件')
    return
  }
  // Ensure detection is done
  if (!hasDetectedExistingHeaderFooter.value) {
    await detectAllHeaderFooter({ silent: true })
  }
  if (!hasDetectedExistingHeaderFooter.value) {
    ElMessage.info('未检测到现有页眉页脚或页码')
    return
  }
  // Check if any elements have been decided
  const hasDecision = overlayFiles.value.some((file) => (file.existingElements || []).some((el) => el.decision))
  if (!hasDecision) {
    // No decisions yet — prompt user to decide first
    try {
      await ElMessageBox.confirm(
        '尚未确认任何页眉页脚内容。请先使用"一键保留"或"一键忽略"确认检测结果，然后再执行删除。',
        '需要先确认',
        { confirmButtonText: '打开确认面板', cancelButtonText: '取消', type: 'info' },
      )
      existingElementsFilter.value = 'all'
      existingElementsVisible.value = true
    } catch {
      // user cancelled
    }
    return
  }
  // Has decisions — ask user what to do
  let action
  try {
    action = await ElMessageBox.confirm('请选择操作方式：', '删除已确认的页眉页脚', {
      confirmButtonText: '立即删除',
      cancelButtonText: '标记删除',
      distinguishCancelAndClose: true,
      type: 'warning',
    })
    action = 'immediate'
  } catch (e) {
    action = e === 'cancel' ? 'mark' : null
  }
  if (!action) return
  if (action === 'mark') {
    await markRemoveExistingHeaderFooter()
    return
  }
  // Immediate delete — reuse quickCleanup logic
  await executeImmediateDelete()
}

async function executeImmediateDelete() {
  const deleteCount = overlayFiles.value.reduce(
    (sum, file) => sum + (file.existingElements || []).filter((e) => e.decision === 'delete').length,
    0,
  )
  if (!deleteCount) {
    ElMessage.info('没有标记为删除的内容')
    return
  }

  try {
    await ElMessageBox.confirm(
      `将立即删除 ${deleteCount} 项已确认的页眉页脚内容。处理后的文件将放在源文件旁边的 _cleaned 文件夹中。`,
      '确认立即删除',
      { confirmButtonText: '执行删除', cancelButtonText: '取消', type: 'warning' },
    )
  } catch {
    return
  }

  const firstFile = overlayFiles.value[0]
  if (!firstFile?.path) return
  const sourceDir = parentDir(firstFile.path)
  const outputDir = `${sourceDir}/_cleaned`

  overlayFiles.value.forEach((file) => syncLegacyExistingElementState(file))

  quickCleanupRunning.value = true
  overlaying.value = true
  try {
    const hasHeaderDelete = overlayFiles.value.some((f) =>
      (f.existingElements || []).some((e) => e.kind === 'header' && e.decision === 'delete'),
    )
    const hasFooterDelete = overlayFiles.value.some((f) =>
      (f.existingElements || []).some(
        (e) => (e.kind === 'footerText' || e.kind === 'pageNumber') && e.decision === 'delete',
      ),
    )
    const cleanupRules = {
      headerMode: 'none',
      headerInsertEnabled: false,
      footerInsertEnabled: false,
      pageNumberEnabled: false,
      footerEnabled: false,
      normalizeA4: false,
      removeAnnotations: false,
      outputMode: 'files_only',
      cleanupHeaderEnabled: hasHeaderDelete,
      cleanupFooterEnabled: hasFooterDelete,
      cleanupHeaderHeightMm: cleanupHeaderHeightMm.value,
      cleanupFooterHeightMm: cleanupFooterHeightMm.value,
    }
    const payload = buildEvidencePdfRulePayload(overlayRows.value, cleanupRules, outputDir)
    payload.optimizeOutput = optimizeSizeEnabled.value
    const restoreInputs = await optimizePayloadInputsLossless(payload)
    overlayRows.value.forEach((file) => {
      file.statusText = '处理中'
      file.statusType = 'warning'
      file.statusDetail = ''
    })

    const result = await tauriCallSafe('apply_evidence_pdf_rules', { args: payload })
    restoreInputs(result.ok ? result.data : null)
    if (!result.ok) {
      ElMessage.error(userFacingError(result.error, '页眉页脚删除失败'))
      overlayFiles.value.forEach((file) => {
        file.statusText = '失败'
        file.statusType = 'danger'
      })
      return
    }
    notifyExportOptimizeSummary(result.data)

    const successByInput = new Map((result.data.results || []).map((item) => [item.inputPath, item]))
    const failedByInput = new Map((result.data.failed || []).map((item) => [item.path, item]))
    overlayFiles.value.forEach((file) => {
      const success = successByInput.get(file.path)
      const failed = failedByInput.get(file.path)
      if (success) {
        file.outputPath = success.outputPath
        file.statusText = '已完成'
        file.statusType = 'success'
        file.statusDetail = formatProcessingWarningSummary([
          { inputPath: file.path, warnings: success.warnings || [] },
        ]).join('；')
      } else if (failed) {
        file.statusText = '失败'
        file.statusType = 'danger'
        file.statusDetail = userFacingError(failed.message, '处理失败', 300)
      }
    })

    const successCount = result.data.results?.length || 0
    const failedCount = result.data.failed?.length || 0
    if (result.data.cancelled) {
      ElMessage.warning(`删除已取消，已完成 ${successCount} 个 PDF；未处理文件保持原样`)
    } else if (failedCount) {
      ElMessage.warning(`已完成 ${successCount} 个，失败 ${failedCount} 个。输出文件夹：${outputDir}`)
    } else {
      ElMessage.success(`已完成 ${successCount} 个 PDF，输出文件夹：${outputDir}`)
    }
  } catch (err) {
    ElMessage.error(userFacingError(err?.message || err, '页眉页脚删除失败'))
  } finally {
    quickCleanupRunning.value = false
    overlaying.value = false
  }
}

async function deepDetectAllHeaderFooter() {
  if (!overlayFiles.value.length) {
    ElMessage.info('请先导入 PDF 文件')
    return
  }
  deepDetecting.value = true
  try {
    await detectAllHeaderFooter({ silent: false })
  } finally {
    deepDetecting.value = false
  }
}

async function markRemoveExistingHeaderFooter() {
  const targets = overlayFiles.value.filter(hasExistingHeaderFooter)
  if (!targets.length) {
    ElMessage.info('当前列表没有检测到现有页眉页脚')
    return
  }
  try {
    await ElMessageBox.confirm(
      '将标记删除已确认的现有页眉、页脚和页码。不会遮盖正文；无法可靠删除的内容会保留并提示。是否插入新内容由当前设置决定。',
      '删除现有页眉页脚',
      {
        confirmButtonText: '标记删除',
        cancelButtonText: '取消',
        type: 'warning',
      },
    )
  } catch {
    return
  }
  targets.forEach((file) => {
    ;(file.existingElements || []).forEach((element) => {
      element.decision = 'delete'
    })
    syncLegacyExistingElementState(file)
    if (hasExistingHeader(file)) {
      file.removeExistingHeader = true
      file.existingHeaderEdited = false
    }
    if (hasExistingFooter(file)) {
      file.removeExistingFooter = true
      file.existingFooterEdited = false
    }
    if (hasExistingPageNumber(file)) {
      file.removeExistingPageNumber = true
      file.existingPageNumberEdited = false
    }
    const status = fileExistingStatus(file)
    file.statusText = status.text
    file.statusType = status.type
  })
  truePreview.value = null
  refreshPreview()
}

function sourceRangeText(row) {
  if (!row.sourcePageStart || !row.sourcePageEnd) return '-'
  return `${row.sourcePageStart}-${row.sourcePageEnd}`
}

function sortOverlayFiles({ prop, order }) {
  if (evidenceListBusy.value) return
  if (!prop || !order) return
  const selectedPath = selectedOverlayFile.value?.path
  overlayFiles.value = sortByNatural(overlayFiles.value, (row, index) => overlaySortValue(row, prop, index), order)
  if (selectedPath) {
    selectedOverlayIndex.value = Math.max(
      0,
      overlayFiles.value.findIndex((file) => file.path === selectedPath),
    )
  } else {
    selectedOverlayIndex.value = 0
  }
  refreshPreview()
}

function overlaySortValue(row, prop, index) {
  if (prop === 'header')
    return contentRowsForFile(row)
      .filter((item) => item.kind === 'header' && item.source === 'new')
      .map((item) => contentRowDisplayText(item, row))
      .join(' ')
  if (prop === 'footer') return displayRowFooter(row, index)
  if (prop === 'pages') return Number(row?.pages || 0)
  if (prop === 'pageRange') return Number(row?.pageStart || 0)
  if (prop === 'sourceRange') return Number(row?.sourcePageStart || 0)
  return row?.[prop] ?? ''
}

function moveOverlayFile(index, direction) {
  if (evidenceListBusy.value) return
  const target = index + direction
  if (target < 0 || target >= overlayFiles.value.length) return
  reorderOverlayFiles(index, target)
}

function reorderOverlayFiles(from, to) {
  if (evidenceListBusy.value) return
  if (from === to || from < 0 || to < 0 || from >= overlayFiles.value.length || to >= overlayFiles.value.length) return
  const selectedPath = selectedOverlayFile.value?.path
  const items = [...overlayFiles.value]
  const [item] = items.splice(from, 1)
  items.splice(to, 0, item)
  overlayFiles.value = items
  truePreview.value = null
  selectedOverlayIndex.value = selectedPath
    ? Math.max(
        0,
        items.findIndex((file) => file.path === selectedPath),
      )
    : to
}

function reorderMergedImportItems(from, to) {
  reorderMergedImportRanges(from, to)
}

let suppressReorderClickUntil = 0

function beginListReorder() {
  listReordering.value = true
}

function finishListReorder({ changed = false } = {}) {
  listReordering.value = false
  // pointerup 后浏览器还会派发一次 click，这次 click 不应切换预览文件。
  suppressReorderClickUntil = Date.now() + 250
  // 排序不改变 PDF 底图：实时预览只更新叠加层，避免重新调用后端渲染。
  if (changed) truePreview.value = null
}

function handlePreviewRowClick(row) {
  if (listReordering.value || Date.now() < suppressReorderClickUntil) return
  selectPreviewRowNow(row)
}

function handleMergedImportRowClick(row) {
  if (listReordering.value || Date.now() < suppressReorderClickUntil) return
  selectMergedImportRange(row, null)
}

function reorderRowClass(rowIndex, from, over, placement) {
  if (rowIndex === from) return 'is-reorder-dragging'
  if (rowIndex !== over || from === over) return ''
  return placement === 'after' ? 'is-reorder-after' : 'is-reorder-before'
}

function overlayReorderRowClass({ rowIndex }) {
  return [
    rowIndex === selectedOverlayIndex.value ? 'is-previewing' : '',
    reorderRowClass(rowIndex, overlayDragFrom.value, overlayDragOver.value, overlayDragPlacement.value),
  ].join(' ')
}

function mergedReorderRowClass({ rowIndex }) {
  const row = mergedImportPlan.value?.items?.[rowIndex]
  return [
    rowIndex === selectedMergedImportIndex.value ? 'is-selected-range' : '',
    row && row === previewPageRange.value ? 'is-preview-page-range' : '',
    reorderRowClass(rowIndex, mergedDragFrom.value, mergedDragOver.value, mergedDragPlacement.value),
  ]
    .filter(Boolean)
    .join(' ')
}

function clearEvidenceFiles() {
  if (evidenceListBusy.value || truePreviewLoading.value || quickCleanupRunning.value) return
  overlayFiles.value = []
  failedDocumentImports.value = []
  mergedImportPlan.value = null
  mergedImportPlans.value = []
  completedMergePath.value = ''
  completedEvidencePaths.value = []
  selectedOverlayIndex.value = 0
  selectedMergedImportIndex.value = 0
  previewPage.value = 1
  previewData.value = {}
  overlayOutputDir.value = ''
  splitReplacementOutputDir.value = ''
  existingBookmarkCount.value = 0
  existingBookmarkAlertVisible.value = true
  editUndoStack.value = []
  editRedoStack.value = []
  headerFooterSettingsVisible.value = false
  existingElementsVisible.value = false
  splitCleanupVisible.value = false
  splitOptionsVisible.value = false
  clearContentRowEdit()
  resetOverlayReorder()
  resetMergedReorder()
  refreshPreview()
}

function removeOverlayFile(index) {
  if (evidenceListBusy.value) return
  if (index < 0 || index >= overlayFiles.value.length) return
  const selected = selectedOverlayIndex.value
  overlayFiles.value.splice(index, 1)
  selectedOverlayIndex.value = Math.min(
    index < selected ? selected - 1 : selected,
    Math.max(0, overlayFiles.value.length - 1),
  )
  refreshPreview()
}

function contentGroupCount(row, kind) {
  if (!globalApplyEnabled.value) return groupsFor(row, kind).length
  return { header: globalHeaderGroups, footerText: globalFooterTextGroups, pageNumber: globalPageNumberGroups }[kind]
    .value.length
}

function removeGroupFromFile(row, kind, groupId) {
  const globalGroups = {
    header: globalHeaderGroups,
    footerText: globalFooterTextGroups,
    pageNumber: globalPageNumberGroups,
  }[kind]
  const groups = globalApplyEnabled.value ? globalGroups.value : groupsFor(row, kind)
  if (groups.length <= 1) return
  const updated = groups.filter((g) => g.id !== groupId)
  if (globalApplyEnabled.value) {
    globalGroups.value = updated
    const selectedId = {
      header: globalSelectedHeaderGroupId,
      footerText: globalSelectedFooterTextGroupId,
      pageNumber: globalSelectedPageNumberGroupId,
    }[kind]
    if (selectedId.value === groupId) selectedId.value = updated[0]?.id || ''
    refreshPreview()
    return
  }
  if (kind === 'header') row.headerGroups = updated
  else if (kind === 'footerText') row.footerTextGroups = updated
  else row.pageNumberGroups = updated
  if (row.selectedHeaderGroupId === groupId) row.selectedHeaderGroupId = updated[0]?.id || ''
  if (row.selectedFooterTextGroupId === groupId) row.selectedFooterTextGroupId = updated[0]?.id || ''
  if (row.selectedPageNumberGroupId === groupId) row.selectedPageNumberGroupId = updated[0]?.id || ''
  refreshPreview()
}

function contentKindLabel(kind) {
  if (kind === 'header') return '页眉'
  if (kind === 'footerText') return '页脚文字'
  return '页码'
}

function contentStatusLabel(status) {
  if (status === 'pending-write') return '待写入'
  if (status === 'pending-add') return '待添加'
  if (status === 'existing') return '已有'
  if (status === 'confirmed') return '已确认'
  if (status === 'pending-edit') return '待编辑'
  if (status === 'pending-delete') return '待删除'
  return status
}

function contentStatusTagType(status) {
  if (status === 'pending-write' || status === 'pending-add') return 'primary'
  if (status === 'confirmed') return 'success'
  if (status === 'existing') return 'info'
  if (status === 'pending-edit') return 'warning'
  if (status === 'pending-delete') return 'danger'
  return 'info'
}

const fileContentRows = computed(
  () =>
    new Map(
      overlayRows.value.map((file, index) => [
        file.path,
        buildFileContentRows(file, index, currentRules.value, overlayRows.value, resolvedHeaderFooter.value[index]),
      ]),
    ),
)

function contentRowsForFile(file) {
  return fileContentRows.value.get(file.path) || []
}

function displayContentRowText(file, index, cr) {
  return cr.source === 'new'
    ? contentRowDisplayText(cr, {
        ...file,
        pageStart: resolvedHeaderFooter.value[index]?.job.pageStart || file.pageStart,
      }) || '—'
    : existingContentRange(cr)
}

function fileContentSummary(file, index) {
  const rows = contentRowsForFile(file)
  return ['header', 'footer'].map((region) => ({
    region,
    label: region === 'header' ? '页眉' : '页脚',
    entries: rows
      .filter((row) => row.region === region)
      .map((row) => ({
        id: row.id,
        row,
        text: displayContentRowText(file, index, row),
        oldText: existingContentRange(row, row.originalText),
        title: `${contentKindLabel(row.kind)} · ${contentStatusLabel(row.status)}`,
      })),
  }))
}

function catalogFilesForCurrentRules() {
  return overlayRows.value.map((file, index) => {
    const records = resolvedHeaderFooter.value[index]?.records || []
    const rangeFile = { ...file, pageStart: resolvedHeaderFooter.value[index]?.job.pageStart || file.pageStart }
    const ranges = [
      ...new Set(
        records
          .filter((record) => record.kind === 'pageNumber')
          .map((record) => {
            return catalogNumberRange(record.overlays, rangeFile.pageStart)
          })
          .filter(Boolean),
      ),
    ]
    return { ...file, catalogPageRange: ranges.join('；') }
  })
}

async function exportEvidenceCatalog() {
  if (exportingCatalog.value || evidenceListBusy.value) return
  exportingCatalog.value = true
  try {
    if (failedDocumentImports.value.length) throw new Error('有文件导入失败，请先处理或移除失败项')
    checkingOverlayPages.value = true
    try {
      for (const file of overlayFiles.value) {
        const result = await tauriCallQuiet('get_pdf_page_count', { input: file.path })
        if (!result.ok || !Number.isInteger(Number(result.data)) || Number(result.data) <= 0) {
          file.pages = 0
          throw new Error(`无法读取 ${file.name} 的页数，请检查文件后重试`)
        }
        file.pages = Number(result.data)
      }
    } finally {
      checkingOverlayPages.value = false
    }
    const rows = catalogRows(
      catalogFilesForCurrentRules(),
      outputMode.value !== 'files_only' && duplexSeparate.value && duplexCountBlankPages.value,
    )
    const sourcePaths = overlayFiles.value.flatMap((file) =>
      [file.path, file.sourcePath, ...(file.sourcePaths || [])].filter(Boolean),
    )
    const path = await save({ defaultPath: '证据目录.docx', filters: [{ name: 'Word 文档', extensions: ['docx'] }] })
    if (!path) return
    const result = await tauriCallSafe('export_evidence_catalog', { outputPath: path, rows, sourcePaths })
    if (!result.ok) throw new Error(userFacingError(result.error, '导出失败'))
    ElMessage.success('已按当前列表导出目录；合并设置或列表改变后请重新导出')
  } catch (error) {
    ElMessage.error(error.message || '证据目录导出失败')
  } finally {
    exportingCatalog.value = false
  }
}

function filePageRangeText(file) {
  if (!file.pages) return '—'
  let physical
  try {
    const index = overlayRows.value.indexOf(file)
    physical =
      workflowMode.value === 'merge' && outputMode.value !== 'files_only'
        ? catalogRows(overlayRows.value, duplexSeparate.value)[index]?.pageRange
        : `${file.pageStart || 1}–${file.pageEnd || Number(file.pageStart || 1) + file.pages - 1}`
  } catch {
    physical = '页数待确认'
  }
  const index = overlayRows.value.indexOf(file)
  const rangeFile = { ...file, pageStart: resolvedHeaderFooter.value[index]?.job.pageStart || file.pageStart }
  const ranges = [
    ...new Set(
      contentRowsForFile(file)
        .filter((row) => row.source === 'new' && row.kind === 'pageNumber')
        .map((row) => contentRowNumberRange(row, rangeFile))
        .filter(Boolean),
    ),
  ]
  return ranges.length ? `${ranges.join('；')}（${physical}）` : physical
}

function finishMainColumnContentEdit(row) {
  // Find the currently editing content row by id prefix
  const rowPrefix = `${row.path}|`
  if (!editingContentRowId.value.startsWith(rowPrefix)) return
  const crId = editingContentRowId.value.slice(rowPrefix.length)
  // Rebuild rows to find the matching content row
  const index = overlayRows.value.findIndex((item) => item.path === row.path)
  const rows = contentRowsForFile(row, index)
  const cr = rows.find((r) => r.id === crId)
  if (cr && cr.source === 'existing') {
    // Blur on an existing row discards the edit (恢复原文)
    clearContentRowEdit()
  } else if (cr) {
    finishContentRowEdit(row, cr)
  } else {
    clearContentRowEdit()
  }
}

/** Discard an in-progress edit (existing rows blur outside → 放弃编辑). */
function cancelContentRowEdit() {
  clearContentRowEdit()
}

function startContentRowEdit(row, cr) {
  // Cancel any existing edit first
  clearContentRowEdit()
  editingContentRowId.value = `${row.path}|${cr.id}`
  editingContentRowKind.value = cr.kind
  if (cr.source === 'existing') {
    editingContentRowValue.value = cr.element?.editedText || cr.element?.detectedText || ''
  } else if (cr.kind === 'pageNumber') {
    // Show template in edit mode
    editingContentRowValue.value =
      cr.group?.filePageNumberOverrides?.[filenameHeaderKey(row)] ?? cr.group?.template ?? '{page}/{total}'
  } else {
    editingContentRowValue.value = cr.text || ''
  }
}

function finishContentRowEdit(row, cr) {
  const value = String(editingContentRowValue.value ?? '').trim()
  if (cr.source === 'new') {
    finishNewContentRowEdit(row, cr, value)
  } else {
    finishExistingContentRowEdit(row, cr, value)
  }
  clearContentRowEdit()
  refreshPreview()
}

function finishNewContentRowEdit(row, cr, value) {
  if (cr.kind === 'header' && !String(value || '').trim()) {
    ElMessage.warning('页眉不能为空，请输入文字或关闭页眉')
    return
  }
  // Fallback: if group reference is stale (e.g. groups array was rebuilt),
  // resolve it from the file's current groups.
  const currentGroups = globalApplyEnabled.value
    ? { header: globalHeaderGroups, footerText: globalFooterTextGroups, pageNumber: globalPageNumberGroups }[cr.kind]
        .value
    : groupsFor(row, cr.kind)
  if (cr.group?.id && !currentGroups.some((item) => item.id === cr.group.id)) {
    ElMessage.warning('该规则已变化，请重新选择后编辑')
    return
  }
  let group =
    currentGroups.find((item) => item.id === cr.group?.id) || selectedGroupFor(row, cr.kind) || currentGroups[0]
  if (!group) {
    // No groups exist for this kind — auto-create a default one
    if (cr.kind === 'header') {
      group = createDefaultHeaderGroup()
      row.headerGroups = [group]
      row.selectedHeaderGroupId = group.id
    } else if (cr.kind === 'footerText') {
      group = createDefaultFooterTextGroup()
      row.footerTextGroups = [group]
      row.selectedFooterTextGroupId = group.id
    } else {
      group = createDefaultPageNumberGroup()
      row.pageNumberGroups = [group]
      row.selectedPageNumberGroupId = group.id
    }
  }
  // Record old value for undo
  const oldValue =
    cr.kind === 'header' ? cr.text : cr.kind === 'pageNumber' ? group.template || '{page}/{total}' : group.text || ''
  const oldGroup = cloneData(group)
  const oldHeader = row.header
  if (cr.kind === 'header') {
    group.fileHeaderOverrides = { ...(group.fileHeaderOverrides || {}), [filenameHeaderKey(row)]: value }
  } else if (cr.kind === 'footerText') {
    group.fileFooterOverrides = { ...(group.fileFooterOverrides || {}), [filenameHeaderKey(row)]: value }
  } else if (cr.kind === 'pageNumber') {
    if (!value.includes('{page}') && !value.includes('{range}')) {
      ElMessage.warning('页码模板必须包含 {page} 或 {range} 占位符')
      return
    }
    group.filePageNumberOverrides = { ...(group.filePageNumberOverrides || {}), [filenameHeaderKey(row)]: value }
  }
  pushEditUndo({
    type: 'group',
    filePath: row.path,
    kind: cr.kind,
    groupId: group.id,
    global: globalApplyEnabled.value,
    oldGroup,
    newGroup: cloneData(group),
    oldHeader,
    newHeader: row.header,
    oldValue,
    newValue: value,
  })
  // Force Vue reactivity: ref([]) doesn't track deep property mutations,
  // so we trigger a shallow update to make the table re-render.
  overlayFiles.value = [...overlayFiles.value]
}

function finishExistingContentRowEdit(row, cr, value) {
  const element = cr.element
  if (!element) return
  const original = element.detectedText || ''
  const oldDecision = element.decision
  const oldEditedText = element.editedText || element.detectedText || ''
  if (!value) {
    // Empty → mark delete
    element.decision = 'delete'
    element.editedText = ''
  } else if (value !== original) {
    // Changed → mark edit
    element.decision = 'edit'
    element.editedText = value
    // Also update legacy fields
    if (cr.kind === 'header') {
      row.existingHeaderText = value
      row.existingHeaderEdited = true
      if (element.source !== 'artifact') row.convertPlainHeader = true
    } else if (cr.kind === 'footerText') {
      row.existingFooterText = value
      row.existingFooterEdited = true
      if (element.source !== 'artifact') row.convertPlainFooter = true
    } else {
      row.existingPageNumberText = value
      row.existingPageNumberEdited = true
      if (element.source !== 'artifact') row.convertPlainPageNumber = true
    }
  }
  syncLegacyExistingElementState(row)
  const status = fileExistingStatus(row)
  row.statusText = status.text
  row.statusType = status.type
  // Record for undo
  const newDecision = element.decision
  const newEditedText = element.editedText || element.detectedText || ''
  if (newDecision !== oldDecision || newEditedText !== oldEditedText) {
    pushEditUndo({
      type: 'element',
      filePath: row.path,
      kind: cr.kind,
      elementId: element.id,
      oldDecision,
      oldValue: oldEditedText,
      newDecision,
      newValue: newEditedText,
    })
  }
  // Force Vue reactivity for deep property mutations
  overlayFiles.value = [...overlayFiles.value]
}

function cancelExistingDecision(row, cr) {
  if (evidenceListBusy.value) return
  const element = cr.element
  if (!element) return
  element.decision = 'keep'
  element.editedText = element.detectedText
  syncLegacyExistingElementState(row)
  const status = fileExistingStatus(row)
  row.statusText = status.text
  row.statusType = status.type
  refreshPreview()
  overlayFiles.value = [...overlayFiles.value]
}

async function removeContentRowNew(row, cr) {
  if (evidenceListBusy.value) return
  if (!cr.group || contentGroupCount(row, cr.kind) <= 1) return
  if (globalApplyEnabled.value) {
    try {
      await ElMessageBox.confirm('这是一条全局规则，删除后会影响全部证据。是否继续？', '删除全局规则', {
        confirmButtonText: '删除规则',
        cancelButtonText: '取消',
        type: 'warning',
      })
    } catch {
      return
    }
  }
  removeGroupFromFile(row, cr.kind, cr.group.id)
}

async function removeContentRowExisting(row, cr) {
  if (evidenceListBusy.value) return
  const element = cr.element
  if (!element) return
  try {
    await ElMessageBox.confirm('确认删除该条已检测到的内容？', '删除确认', {
      confirmButtonText: '删除',
      cancelButtonText: '取消',
      type: 'warning',
    })
  } catch {
    return
  }
  element.decision = 'delete'
  syncLegacyExistingElementState(row)
  const status = fileExistingStatus(row)
  row.statusText = status.text
  row.statusType = status.type
  refreshPreview()
}

function clearContentRowEdit() {
  editingContentRowId.value = ''
  editingContentRowKind.value = ''
  editingContentRowValue.value = ''
}

function clampPreviewPanelRatio(value) {
  return Math.min(0.65, Math.max(0.3, Number(value) || 0.42))
}

function setPreviewPanelRatio(value) {
  previewPanelRatio.value = clampPreviewPanelRatio(value)
}

function startWorkbenchResize(event) {
  if (event.button !== 0 || !workbenchRef.value) return
  event.preventDefault()
  const rect = workbenchRef.value.getBoundingClientRect()
  const update = (pointerEvent) => {
    setPreviewPanelRatio((rect.right - pointerEvent.clientX) / Math.max(1, rect.width))
  }
  const finish = () => {
    window.removeEventListener('pointermove', update)
    window.removeEventListener('pointerup', finish)
    window.removeEventListener('pointercancel', finish)
    stopWorkbenchResize = null
  }
  stopWorkbenchResize?.()
  stopWorkbenchResize = finish
  window.addEventListener('pointermove', update)
  window.addEventListener('pointerup', finish, { once: true })
  window.addEventListener('pointercancel', finish, { once: true })
  update(event)
}

// --- Global keyboard shortcuts: undo/redo and merged-PDF review ---
function handleGlobalKeydown(e) {
  if (e.isComposing || e.keyCode === 229) return
  if (!workbenchActive || !hfPanelRef.value?.getClientRects().length) return
  if (typeof document !== 'undefined' && document.querySelector('.el-overlay:not([style*="display: none"])')) return
  const tag = (e.target?.tagName || '').toLowerCase()
  const editing = tag === 'input' || tag === 'textarea' || tag === 'select' || e.target?.isContentEditable
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z') {
    if (editing) return
    e.preventDefault()
    if (e.shiftKey) {
      if (mergedImportPlan.value) redoMergedImportEdit()
      else if (!redoEdit() && inlineHfFieldsRef.value) inlineHfFieldsRef.value.redo()
    } else {
      if (mergedImportPlan.value) undoMergedImportEdit()
      else if (!undoEdit() && inlineHfFieldsRef.value) inlineHfFieldsRef.value.undo()
    }
    return
  }
  if (!mergedImportPlan.value || editing || e.ctrlKey || e.metaKey || e.altKey) return
  if (e.key === 'ArrowLeft') movePreviewPage(e.shiftKey ? -5 : -1)
  else if (e.key === 'ArrowRight') movePreviewPage(e.shiftKey ? 5 : 1)
  else if (e.key === '[') splitMergedImportFromCurrentPage()
  else if (e.key === ']') splitMergedImportAfterCurrentPage()
  else return
  e.preventDefault()
}

const hfPanelRef = ref(null)
const widePanel = ref(false)
const overlayTableRef = ref(null)
let panelResizeObserver = null

// 主列表的「操作」列是 fixed="right" 固定列：面板宽度变化（拉宽窗口）时
// 行高会因文本换行改变，Element Plus 固定层的绝对定位若不重算就会错位
// （按钮只出现在部分行）。监听面板尺寸变化并强制表格重算布局。
function observePanelResize() {
  const panelEl = hfPanelRef.value
  if (!panelEl || typeof window.ResizeObserver === 'undefined') return
  let raf = 0
  panelResizeObserver = new window.ResizeObserver(() => {
    window.cancelAnimationFrame(raf)
    raf = window.requestAnimationFrame(() => {
      widePanel.value = panelEl.clientWidth >= 620
      overlayTableRef.value?.doLayout?.()
    })
  })
  panelResizeObserver.observe(panelEl)
}

let workbenchActive = true
let startup = Promise.resolve()
onActivated(() => {
  workbenchActive = true
})
onDeactivated(() => {
  workbenchActive = false
  stopWorkbenchResize?.()
})
async function receiveFiles(paths) {
  await startup
  await loadEvidenceFiles(paths)
  return paths.every((path) =>
    overlayFiles.value.some(
      (file) => file.path === path || file.sourcePath === path || file.sourcePaths?.includes(path),
    ),
  )
}
defineExpose({
  receiveFiles,
  isBusy: () =>
    importingEvidence.value ||
    mergedBatchBusy.value ||
    checkingOverlayPages.value ||
    overlaying.value ||
    deepDetecting.value,
})
onMounted(() => {
  window.addEventListener('keydown', handleGlobalKeydown)
  observePanelResize()
  startup = Promise.all([commonPreference.start(), workbenchPreference.start()])
})
onUnmounted(() => {
  window.removeEventListener('keydown', handleGlobalKeydown)
  stopWorkbenchResize?.()
  if (panelResizeObserver) {
    panelResizeObserver.disconnect()
    panelResizeObserver = null
  }
  if (unlistenEvidenceProgress) {
    unlistenEvidenceProgress()
    unlistenEvidenceProgress = null
  }
  if (overlayProgressTimer) {
    window.clearInterval(overlayProgressTimer)
    overlayProgressTimer = null
  }
  void commonPreference.stop()
  void workbenchPreference.stop()
})
</script>

<style scoped>
.hf-workbench {
  display: flex;
  flex-direction: row;
  gap: 0;
  height: 100%;
  min-height: 0;
  padding: 20px;
  overflow: hidden;
  background: var(--docsy-canvas);
}

.group-subrows {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 6px 12px;
}

.group-subrow {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 4px 8px;
  border-radius: var(--docsy-radius);
  cursor: pointer;
  font-size: 13px;
  color: var(--docsy-text-muted);
}

.group-subrow:hover {
  background: var(--docsy-surface-hover);
}

.group-subrow.selected {
  background: var(--docsy-surface-active);
  color: var(--docsy-text-strong);
  font-weight: 500;
}

.group-subrow.muted {
  cursor: default;
}

.group-kind {
  display: inline-block;
  min-width: 52px;
  padding: 1px 6px;
  border-radius: var(--docsy-radius);
  font-size: 12px;
  text-align: center;
  background: var(--docsy-surface-muted);
  color: var(--docsy-text-muted);
}

.group-subrow.selected .group-kind {
  background: var(--docsy-primary-soft);
  color: var(--docsy-primary);
}

.group-label {
  min-width: 80px;
  font-weight: 500;
}

.group-summary {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.hf-panel {
  flex: 1 1 0;
  min-width: 400px;
  margin-right: 8px;
  overflow: auto;
  scrollbar-gutter: stable;
  padding: 18px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface);
  box-shadow: var(--docsy-shadow-panel);
}

.preview-panel {
  flex: 0 1 auto;
  width: auto;
  min-width: 320px;
  margin-left: 8px;
  overflow: auto;
  scrollbar-gutter: stable;
  padding: 18px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface);
  box-shadow: var(--docsy-shadow-panel);
}

.workbench-resizer {
  flex: 0 0 10px;
  align-self: stretch;
  min-height: 420px;
  border-radius: 999px;
  background: linear-gradient(
    90deg,
    transparent 3px,
    var(--docsy-border-subtle) 3px,
    var(--docsy-border-subtle) 7px,
    transparent 7px
  );
  cursor: col-resize;
  touch-action: none;
}

.workbench-resizer:hover {
  background: linear-gradient(
    90deg,
    transparent 3px,
    var(--docsy-primary) 3px,
    var(--docsy-primary) 7px,
    transparent 7px
  );
}

.preview-pages {
  display: flex;
  align-items: flex-start;
  gap: 12px;
}

.primary-preview-page {
  flex: 1 1 auto;
  min-width: 0;
}

.section-head,
.preview-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 14px;
  padding-bottom: 12px;
  border-bottom: 1px solid var(--docsy-border-subtle);
}

.preview-head {
  flex-direction: column;
}

.section-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  justify-content: flex-end;
}

.local-processing {
  display: flex;
  flex-direction: column;
  justify-content: center;
  margin-bottom: 12px;
  padding: 10px 14px;
  border: 1px solid color-mix(in srgb, var(--docsy-primary) 26%, var(--docsy-border-subtle));
  border-left: 3px solid var(--docsy-primary);
  border-radius: var(--docsy-radius);
  background: var(--docsy-primary-soft);
  color: var(--docsy-text-strong);
  min-height: 46px;
}

.local-processing p {
  margin: 2px 0 0;
  color: var(--docsy-text);
  font-size: 12px;
  line-height: 1.5;
}

.local-processing p:first-child {
  margin-top: 0;
}

.local-processing strong {
  display: block;
  font-size: 13px;
  line-height: 1.45;
}

h3 {
  margin: 0 0 6px;
  color: var(--docsy-text-strong);
  font-family:
    ui-rounded,
    'SF Pro Rounded',
    -apple-system,
    'PingFang SC',
    sans-serif;
  font-size: 18px;
  letter-spacing: -0.02em;
}

.hint {
  color: var(--docsy-text-muted);
  font-size: 13px;
  margin: 0;
}

.rule-block {
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  padding: 10px 12px;
  margin-bottom: 10px;
  background: color-mix(in srgb, var(--docsy-surface-muted) 58%, var(--docsy-surface-elevated));
}

.split-empty-block {
  display: grid;
  min-height: min(54vh, 460px);
  padding: 0;
  border: 1px dashed var(--docsy-border-strong);
  border-radius: var(--docsy-radius);
  background: color-mix(in srgb, var(--docsy-surface-muted) 34%, var(--docsy-surface-elevated));
  place-items: center;
}

.split-empty-block :deep(.workspace-empty-state) {
  width: 100%;
  min-height: 100%;
  padding: 28px;
  border: 0;
  background: transparent;
}

.session-summary {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
  margin-bottom: 14px;
}

.summary-item {
  min-width: 0;
  padding: 10px 13px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
}

.summary-item span {
  display: block;
  color: var(--docsy-text-muted);
  font-size: 11.5px;
  font-weight: 500;
  margin-bottom: 4px;
}

.summary-item strong {
  display: block;
  color: var(--docsy-text-strong);
  font-size: 15px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.preset-bar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.preset-bar :deep(.el-button + .el-button) {
  margin-left: 0;
}

.keep-conflict-toolbar {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 10px;
}

.keep-conflict-toolbar :deep(.el-button + .el-button) {
  margin-left: 0;
}

.preset-label {
  display: flex;
  flex-direction: column;
  min-width: 150px;
}

.preset-label strong {
  font-size: 13px;
  color: var(--docsy-text-strong);
}

.preset-label span {
  font-size: 12px;
  color: var(--docsy-text-muted);
}

.preset-select {
  width: min(280px, 100%);
}

.hf-control-bar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px 12px;
  padding: 8px 10px;
  border: 0;
  border-radius: var(--docsy-radius);
  background: color-mix(in srgb, var(--docsy-surface-muted) 42%, transparent);
}

.hf-control-left {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: 1 1 220px;
  min-width: 0;
}

.hf-control-center {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  min-width: 0;
}

.hf-control-center :deep(.el-button + .el-button) {
  margin-left: 0;
}

.hf-control-right {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-shrink: 0;
}

.hf-control-label {
  font-size: 12px;
  font-weight: 500;
  color: var(--docsy-text);
  white-space: nowrap;
}

.hf-control-info {
  font-size: 14px;
  color: var(--docsy-text-muted);
  cursor: pointer;
  transition: color 0.15s;
  flex-shrink: 0;
}

.hf-control-info:hover {
  color: var(--docsy-text-strong);
}

.block-title {
  font-size: 13.5px;
  font-weight: 600;
  margin-bottom: 10px;
  color: var(--docsy-text-strong);
}

.block-title-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 10px;
}

.block-title-row :deep(.el-button + .el-button) {
  margin-left: 0;
}

.block-title-row .block-title {
  margin-bottom: 0;
}

.block-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  justify-content: flex-end;
}

.existing-summary-grid {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 8px;
}

.summary-pill {
  display: inline-flex;
  flex: 0 1 auto;
  align-items: baseline;
  justify-content: space-between;
  gap: 18px;
  appearance: none;
  min-width: 96px;
  max-width: 100%;
  min-height: 42px;
  padding: 8px 12px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
  color: inherit;
  cursor: pointer;
  text-align: left;
  transition:
    border-color 0.15s,
    background-color 0.15s;
}

.summary-pill:hover {
  border-color: var(--docsy-primary);
}

.summary-pill:disabled {
  cursor: default;
  opacity: 0.58;
}

.summary-pill:disabled:hover {
  border-color: var(--docsy-border-subtle);
}

.summary-pill span {
  color: var(--docsy-text-muted);
  font-size: 12px;
  line-height: 1.2;
  white-space: nowrap;
}

.summary-pill strong {
  color: var(--docsy-text-strong);
  font-size: 16px;
  line-height: 1;
  font-variant-numeric: tabular-nums;
}

.existing-hf-block .block-title-row {
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr);
  align-items: center;
  gap: 14px;
}

.existing-hf-block .block-title {
  white-space: nowrap;
}

.existing-hf-block .block-actions {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  gap: 7px;
  min-width: 0;
}

.existing-hf-block .block-actions :deep(.el-button) {
  min-width: 0;
  margin-left: 0;
  padding-inline: 7px;
  white-space: nowrap;
}

.stable-action-button {
  position: relative;
}

.stable-button-content {
  position: relative;
  display: inline-grid;
  width: 100%;
  place-items: center;
}

.stable-button-content.is-loading > span:first-child {
  opacity: 0;
}

.internal-progress-spinner {
  position: absolute;
  width: 14px;
  height: 14px;
  border: 2px solid currentColor;
  border-right-color: transparent;
  border-radius: 50%;
  animation: internal-progress-spin 720ms linear infinite;
}

@keyframes internal-progress-spin {
  to {
    transform: rotate(360deg);
  }
}

.summary-pill.active {
  border-color: var(--el-color-warning-light-3);
  background: var(--docsy-accent-soft);
}

.summary-pill.warning.active strong {
  color: var(--el-color-danger);
}

.rule-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 230px), 1fr));
  gap: 6px 12px;
  align-items: start;
}

.rule-item {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-height: 58px;
  justify-content: center;
  min-width: 0;
}

.rule-grid > .merge-row {
  grid-column: 1 / -1;
}

.rule-item label {
  font-size: 12px;
  font-weight: 500;
  color: var(--docsy-text);
  line-height: 1.3;
}

/* Checkbox-only items: center vertically to align with controls in labeled items */
.rule-item--control-only {
  justify-content: center;
}

.field-hint {
  font-size: 11px;
  line-height: 1.4;
  color: var(--docsy-text-muted);
}

.toolbar {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin: 12px 0;
}

.path-text {
  color: var(--docsy-text);
  font-size: 12.5px;
  margin-bottom: 8px;
  overflow-wrap: anywhere;
}

.output-plan {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 2px 0;
  color: var(--docsy-text);
  font-size: 12px;
  line-height: 1.45;
  margin-bottom: 10px;
  overflow-wrap: anywhere;
}

.processing-notes {
  margin: 8px 0 12px;
}

.split-name-options {
  margin-bottom: 10px;
}

.split-options-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 14px;
  margin-bottom: 10px;
  padding: 8px 10px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-muted);
}

.split-option-note {
  color: var(--docsy-text-muted);
  font-size: 12px;
}

.detection-plan,
.merged-import-plan {
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
  margin: 12px 0;
  padding: 10px;
}

.import-plan-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 12px;
  margin-bottom: 10px;
  color: var(--docsy-text);
  font-size: 12px;
}

.import-plan-warning {
  margin-bottom: 10px;
}

.plan-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 10px;
}

.plan-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  justify-content: flex-end;
}

.split-plan-head {
  flex-direction: column;
  align-items: stretch;
  gap: 12px;
}

.split-batch-toolbar,
.split-source-header,
.split-source-summary {
  display: flex;
  align-items: center;
  gap: 8px;
}
.split-batch-toolbar {
  flex-wrap: wrap;
  margin: 12px 0;
}
.split-batch-toolbar :deep(.el-button) {
  margin-left: 0;
}
.split-source-group {
  padding: 12px;
  margin-top: 12px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
}
.split-source-group.is-active {
  border-color: var(--docsy-primary);
}
.split-source-name {
  display: flex;
  flex: 1;
  min-width: 0;
  flex-direction: column;
  align-items: flex-start;
  gap: 4px;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  text-align: left;
  font: inherit;
  cursor: pointer;
}
.split-source-name strong,
.split-source-name span {
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.split-source-name span,
.split-source-summary {
  color: var(--docsy-text-muted);
  font-size: 12px;
}
.split-source-summary {
  flex-wrap: wrap;
  justify-content: space-between;
  margin-top: 8px;
}
.split-source-group .merged-import-plan {
  padding: 0;
  margin-bottom: 0;
  border: 0;
}
.split-source-results {
  margin-top: 12px;
}

.split-plan-head .block-title {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
  white-space: nowrap;
}

.split-plan-actions {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  justify-content: stretch;
}

.split-plan-actions :deep(.el-button) {
  height: var(--docsy-control-height);
  margin: 0;
  padding: 0 12px;
}

.split-plan-title,
.split-plan-utilities {
  display: flex;
  align-items: center;
  gap: 8px;
}

.split-plan-title {
  justify-content: space-between;
}

.split-plan-utilities :deep(.el-button) {
  margin: 0;
  padding: 0 8px;
}

.split-plan-feedback {
  height: 32px;
  margin: 4px 0 8px;
  display: flex;
  align-items: center;
  padding: 0 10px;
  background: var(--el-fill-color-light);
  border-radius: var(--el-border-radius-base);
  font-size: 12px;
  color: var(--el-text-color-secondary);
}
.split-plan-feedback.has-warning {
  color: var(--el-color-warning-dark-2);
  background: var(--el-color-warning-light-9);
}
.split-plan-feedback > span {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.merged-range-tools {
  display: flex;
  gap: 6px;
  align-items: center;
}
.merged-range-tools :deep(.el-button + .el-button) {
  margin-left: 0;
}

.split-ranges-section {
  margin-top: 20px;
}

.split-ranges-section :deep(.el-table__row.is-selected-range > td.el-table__cell) {
  background: var(--docsy-primary-soft);
}

.split-ranges-section :deep(.el-table__row.is-preview-page-range > td.el-table__cell:first-child) {
  box-shadow: inset 3px 0 0 var(--docsy-primary);
}

.preview-segment-bar {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 10px;
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
  flex-wrap: wrap;
}

.preview-segment-range {
  font-size: 12px;
  color: var(--docsy-text-muted);
  white-space: nowrap;
}

.preview-segment-name-input {
  flex: 1 1 160px;
  min-width: 120px;
  max-width: 280px;
}

.merged-page-range {
  display: flex;
  align-items: center;
  gap: 5px;
}

.merged-range-actions {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  flex-wrap: nowrap;
}
.merged-range-actions :deep(.el-button) {
  height: 24px;
  margin-left: 0;
  padding: 0 7px;
}
.merged-range-actions :deep(.el-button-group) {
  display: inline-flex;
  flex-shrink: 0;
}
.merged-range-actions :deep(.el-dropdown) {
  display: inline-flex;
  align-items: center;
}

.split-summary-grid div.summary-pill {
  cursor: default;
  border-color: transparent;
  background: var(--docsy-surface-muted);
}

.split-summary-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}

.split-summary-grid .summary-pill {
  min-width: 0;
  width: 100%;
  min-height: 40px;
  align-items: center;
  gap: 8px;
  border-color: var(--docsy-border-subtle);
}

.split-summary-grid .summary-pill span {
  white-space: normal;
  line-height: 1.5;
}

.split-summary-grid .is-actionable strong {
  display: inline-flex;
  align-items: center;
  gap: 10px;
}

.split-summary-grid .is-actionable :deep(.el-icon) {
  font-size: 12px;
  color: var(--docsy-text-muted);
}

.split-summary-grid .is-actionable:not(:disabled):hover {
  border-color: var(--docsy-primary);
  background: var(--docsy-surface-muted-hover);
}

.split-summary-grid .is-actionable:focus-visible {
  outline: 2px solid var(--docsy-primary);
  outline-offset: 2px;
}

.file-link {
  appearance: none;
  border: 0;
  padding: 0;
  color: var(--docsy-primary);
  background: transparent;
  cursor: pointer;
  font: inherit;
  text-align: left;
}

.file-link:hover {
  color: var(--docsy-primary-hover);
  text-decoration: underline;
}

.merged-name-cell {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.merged-output-name {
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11px;
  color: var(--docsy-text-muted);
}

.table-drag-handle {
  display: inline-grid;
  width: 28px;
  height: 28px;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--docsy-text-muted);
  cursor: grab;
  touch-action: none;
  place-items: center;
}

.index-drag-cell {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 100%;
  height: 100%;
}

.index-number {
  font-size: 12px;
  color: var(--docsy-text-muted);
}

.index-drag-overlay {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  opacity: 0;
  transition: opacity 0.15s;
  display: inline-grid;
  place-items: center;
}

.index-drag-cell:hover .index-number {
  visibility: hidden;
}

.index-drag-cell:hover .index-drag-overlay {
  opacity: 1;
}

.table-drag-handle:active {
  cursor: grabbing;
  color: var(--docsy-primary);
}

.dialog-title-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding-right: 28px;
  font-size: 16px;
  font-weight: 600;
  color: var(--docsy-text-strong);
}

.table-text {
  display: inline-block;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  vertical-align: middle;
  white-space: nowrap;
}

.editable-text {
  cursor: text;
  display: inline-block;
  max-width: 300px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  vertical-align: middle;
}

.overlay-table {
  margin-top: 0;
  width: 100%;
}

.hf-workbench :deep(.el-table__row.is-reorder-dragging > td.el-table__cell) {
  opacity: 0.55;
  background: var(--docsy-primary-soft);
}

.hf-workbench :deep(.el-table__row.is-reorder-before > td.el-table__cell) {
  box-shadow: inset 0 3px 0 var(--docsy-primary);
}

.hf-workbench :deep(.el-table__row.is-reorder-after > td.el-table__cell) {
  box-shadow: inset 0 -3px 0 var(--docsy-primary);
}

.hf-workbench.is-list-reordering :deep(.el-table__row) {
  cursor: default;
}
/* Force auto-width columns to shrink when empty */
.overlay-table .el-table__body {
  table-layout: auto;
}
/* Ensure columns with min-width can shrink when content is short */
.overlay-table .el-table__header th .cell {
  overflow: hidden;
  text-overflow: ellipsis;
}

.bookmark-rule-grid {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 16px;
  align-items: center;
}

.bookmark-rule-grid .rule-item {
  min-height: 32px;
  justify-content: center;
}

.content-subrows {
  padding: 6px 12px;
}

.content-subtable {
  width: 100%;
}

.content-kind-tag {
  display: inline-block;
  min-width: 52px;
  padding: 1px 6px;
  border-radius: var(--docsy-radius);
  font-size: 12px;
  text-align: center;
  background: var(--docsy-surface-muted);
  color: var(--docsy-text-muted);
}

.content-kind-tag.source-new {
  background: var(--docsy-primary-soft);
  color: var(--docsy-primary);
}

.preview-controls {
  display: flex;
  width: 100%;
  flex-direction: column;
  flex-wrap: wrap;
  gap: 8px;
  align-items: stretch;
  justify-content: flex-start;
}

.merged-preview-toolbar {
  display: grid;
  width: 100%;
  gap: 8px;
}

.merged-preview-primary-row,
.merged-preview-secondary-row,
.preview-utility-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.merged-preview-primary-row,
.merged-preview-secondary-row {
  width: 100%;
  align-content: flex-start;
}

.merged-preview-primary-row :deep(.el-button + .el-button),
.merged-preview-secondary-row :deep(.el-button + .el-button) {
  margin-left: 0;
}

.merged-preview-secondary-row {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  border: 0;
  padding: 0;
  margin: 0;
  min-width: 0;
}

.merged-preview-secondary-row :deep(.el-button) {
  min-width: 0;
  padding: 0 6px;
}

.preview-utility-actions {
  width: 100%;
}

.preview-utility-actions :deep(.el-button + .el-button) {
  margin-left: 0;
}

.footer-candidate-panel {
  margin-bottom: 10px;
  padding: 10px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
}

.candidate-panel-head {
  margin-bottom: 8px;
}

.footer-candidate-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.footer-candidate-item {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto auto auto auto;
  gap: 8px;
  align-items: center;
  padding: 6px 8px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-muted);
}

.footer-candidate-item.active {
  border-color: var(--docsy-primary);
  background: var(--docsy-primary-soft);
}

.candidate-main {
  appearance: none;
  min-width: 0;
  border: 0;
  padding: 0;
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
}

.candidate-main strong {
  display: block;
  overflow: hidden;
  color: var(--docsy-text-strong);
  font-size: 13px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.candidate-main span {
  display: block;
  margin-top: 2px;
  color: var(--docsy-text-muted);
  font-size: 12px;
}

.preview-stage {
  display: flex;
  justify-content: center;
  padding: 18px;
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  min-height: 520px;
}

.true-preview-stage {
  display: flex;
  justify-content: center;
  align-items: flex-start;
  padding: 18px;
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  min-height: 520px;
}

.page-preview {
  position: relative;
  width: min(100%, 620px);
  background: #fff;
  box-shadow: 0 2px 14px rgba(0, 0, 0, 0.16);
}

.true-preview-page {
  position: relative;
  flex: 0 0 auto;
  width: min(100%, 620px);
  background: #fff;
  box-shadow: 0 2px 14px rgba(0, 0, 0, 0.16);
  overflow: hidden;
}

.page-preview img,
.true-preview-page img {
  display: block;
  width: 100%;
  height: auto;
  object-fit: contain;
}

.preview-text {
  position: absolute;
  z-index: 2;
  color: var(--el-text-color-primary);
  white-space: nowrap;
  max-width: 90%;
  overflow: hidden;
  text-overflow: ellipsis;
  font-family: Arial, 'PingFang SC', 'Microsoft YaHei', sans-serif;
}

.file-content-summary {
  display: grid;
  gap: 3px;
  padding: 3px 0;
}
.file-content-line {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  gap: 2px 8px;
  line-height: 1.5;
}
.file-content-label {
  color: var(--docsy-text-muted);
  font-size: 11px;
  flex: 0 0 28px;
}
.file-content-entry {
  overflow-wrap: anywhere;
  cursor: text;
}
.file-content-old,
.file-content-empty {
  color: var(--docsy-text-muted);
}
.content-deleted {
  text-decoration: line-through;
  text-decoration-color: var(--el-color-danger);
}

.delete-preview-marker {
  position: absolute;
  z-index: 1;
  box-sizing: border-box;
  border: 1px dashed var(--docsy-danger);
  background: rgba(255, 255, 255, 0.96);
  color: var(--el-color-danger);
  pointer-events: none;
}

.delete-preview-marker span {
  position: absolute;
  left: 0;
  bottom: calc(100% + 3px);
  padding: 1px 4px;
  border-radius: 3px;
  background: var(--docsy-surface);
  color: var(--el-color-danger);
  font-size: 10px;
  line-height: 1.4;
  white-space: nowrap;
}

.delete-preview-marker.caption-right span {
  left: auto;
  right: 0;
}

.delete-preview-marker.caption-below span {
  bottom: auto;
  top: calc(100% + 3px);
}

.footer-candidate-marker {
  position: absolute;
  z-index: 3;
  box-sizing: border-box;
  min-width: 56px;
  min-height: 16px;
  padding: 1px 4px;
  border: 2px solid var(--docsy-info);
  border-radius: var(--docsy-radius);
  background: color-mix(in srgb, var(--docsy-info) 16%, transparent);
  color: var(--docsy-info);
  font-size: 11px;
  line-height: 1.2;
  pointer-events: none;
}

.footer-candidate-marker span {
  display: inline-block;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.preview-error {
  padding: 12px;
  color: var(--el-color-danger);
  background: var(--docsy-danger-soft);
  border: 1px solid var(--docsy-danger-border);
  border-radius: var(--docsy-radius);
}

.evidence-drop-overlay {
  position: fixed;
  inset: 0;
  z-index: 9999;
  display: flex;
  align-items: center;
  justify-content: center;
  background: color-mix(in srgb, var(--docsy-primary) 10%, transparent);
  border: 2px dashed var(--docsy-primary);
  border-radius: var(--docsy-radius);
  pointer-events: none;
}

.evidence-drop-message {
  padding: 16px 32px;
  background: var(--docsy-surface-elevated);
  border-radius: var(--docsy-radius);
  font-size: 15px;
  font-weight: 500;
  color: var(--docsy-primary);
  box-shadow: 0 4px 16px rgba(48, 41, 32, 0.12);
}

@media (max-width: 900px) {
  .existing-hf-block .block-title-row {
    grid-template-columns: 1fr;
    gap: 8px;
  }

  .existing-hf-block .block-actions {
    grid-template-columns: repeat(auto-fit, minmax(96px, 1fr));
  }
}

@media (max-width: 960px) {
  .hf-workbench {
    display: block;
    height: auto;
    overflow: auto;
  }

  .hf-panel,
  .preview-panel {
    flex-basis: auto !important;
    width: 100%;
    max-width: none;
    min-width: 0;
    overflow: visible;
    resize: none;
  }

  .preview-panel {
    margin-top: 16px;
    margin-left: 0;
  }

  .hf-panel {
    margin-right: 0;
  }

  .workbench-resizer {
    display: none;
  }
}

.merged-preview-secondary-row {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 14px;
  padding-top: 8px;
  border-top: 1px solid var(--docsy-border-subtle);
}
.merged-preview-secondary-row legend {
  padding-right: 8px;
}
.merged-preview-primary-row {
  gap: 8px 14px;
}
.merged-preview-toolbar :deep(.el-button-group .el-button + .el-button) {
  margin-left: -1px;
}
.rule-item > label {
  display: inline-flex;
  align-items: center;
}
.duplex-item,
.suffix-item {
  display: flex;
  flex-direction: row;
  align-items: center;
  justify-content: flex-start;
  gap: 4px;
}
.suffix-item {
  flex-wrap: wrap;
}
.duplex-item > .el-checkbox,
.suffix-item > .el-checkbox {
  flex: 0 0 auto;
  margin-right: 0;
}

.hf-panel > .section-head {
  flex-wrap: wrap;
}
.hf-panel > .section-head > div:first-child {
  flex: 1 1 240px;
  min-width: 0;
}
.hf-panel > .section-head > .section-actions {
  flex: 0 1 auto;
  align-items: center;
}

.rule-grid > .rule-item:has(> label:not(.el-checkbox)) {
  display: grid;
  grid-template-columns: 96px minmax(0, 1fr);
  align-items: center;
  gap: 4px 8px;
  min-height: 28px;
}
.rule-grid > .rule-item:has(> label:not(.el-checkbox)) > :is(.el-input, .el-select, .el-input-number) {
  width: 100%;
  min-width: 0;
}
.rule-grid > .rule-item:not(:has(> label:not(.el-checkbox))) {
  min-height: 28px;
}

.import-recovery {
  margin: 10px 0;
  padding: 12px;
  border: 1px solid var(--docsy-danger-border);
  border-radius: var(--docsy-radius);
  background: var(--docsy-danger-soft);
  font-size: 12px;
  line-height: 1.6;
}
.import-recovery > p {
  margin: 4px 0 8px;
}
.import-recovery-item {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}
.import-recovery-item > span {
  flex: 1 1 240px;
  overflow-wrap: anywhere;
}
.import-recovery-item > .el-button + .el-button {
  margin-left: 0;
}

/* Populated workspaces keep the document and editing controls side by side. */
.hf-workbench.has-document {
  padding: 12px;
  background: var(--docsy-canvas);
}
.has-document .hf-panel,
.has-document .preview-panel {
  padding: 14px;
  margin-inline: 3px;
  border-radius: 12px;
}
.has-document .section-head,
.has-document .preview-head {
  margin-bottom: 10px;
  padding-bottom: 10px;
  gap: 8px;
}
.has-document .hf-panel > .section-head > div:first-child {
  flex: 1 1 125px;
}
.evidence-steps {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 4px;
  padding: 4px;
  background: var(--docsy-surface-muted);
  border-radius: 10px;
  margin-bottom: 10px;
}
.evidence-steps button,
.zoom-actions button,
.range-jumps button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  border: 0;
  background: transparent;
  color: var(--docsy-primary);
  font: 500 13px system-ui;
  cursor: pointer;
  border-radius: 7px;
  padding: 7px 4px;
}
.evidence-steps button:hover,
.zoom-actions button:hover,
.range-jumps button:hover {
  background: var(--docsy-surface-active);
}
.evidence-steps button[aria-pressed='true'] {
  background: var(--docsy-primary);
  color: white;
}
.evidence-steps span {
  font-variant-numeric: tabular-nums;
  opacity: 0.8;
}
.queue-intro,
.preview-heading,
.range-jumps,
.stage-next {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}
.queue-intro,
.file-facts,
.preview-filename {
  color: var(--docsy-text-muted);
  font-size: 12px;
  line-height: 1.6;
  font-variant-numeric: tabular-nums;
}
.queue-intro {
  margin: 5px 0;
}
.stage-next {
  justify-content: flex-end;
  margin-top: 12px;
}
.has-document .session-summary {
  gap: 6px;
  margin-bottom: 8px;
}
.has-document .summary-item {
  min-width: 0;
  padding: 8px 10px;
  background: var(--docsy-surface-muted);
  border: none;
}
.has-document .summary-item strong {
  font-size: 14px;
}
.has-document .existing-hf-block .block-title-row {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.has-document .existing-hf-block .block-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.has-document .existing-hf-block .block-actions :deep(.el-button) {
  flex: 0 0 auto;
}
.overlay-table :deep(.el-table__row) {
  cursor: pointer;
}
.overlay-table :deep(.el-table__row.is-previewing > td.el-table__cell) {
  background: var(--docsy-surface-active);
}
.overlay-table :deep(.is-previewing > td:first-child) {
  box-shadow: inset 3px 0 var(--docsy-primary);
}
.overlay-table :deep(.cell),
.range-table :deep(.cell) {
  padding-inline: 6px;
}
.overlay-table :deep(.el-button + .el-button) {
  margin-left: 4px;
}
.file-link {
  display: block;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 600;
}
.range-jumps {
  justify-content: space-around;
  margin-top: 3px;
}
.range-jumps button {
  font-size: 12px;
  padding: 2px 7px;
}
.preview-head > div {
  min-width: 0;
  width: 100%;
}
.preview-filename {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 600;
  margin-top: 4px;
  color: var(--docsy-primary);
}
.zoom-actions {
  display: flex;
  background: var(--docsy-surface-muted);
  border-radius: 7px;
}
.zoom-actions button {
  padding: 4px 8px;
  min-width: 28px;
}
.zoom-actions button:disabled {
  opacity: 0.45;
  cursor: default;
}
.preview-viewport {
  overflow: auto;
  min-height: 0;
  flex: 1;
  background: var(--docsy-surface-muted);
  border-radius: 8px;
}
.preview-pages {
  margin-inline: auto;
}
.preview-pages :deep(.preview-stage),
.preview-pages .true-preview-stage {
  min-height: 0;
}
@media (min-width: 961px) {
  .has-document .preview-panel {
    display: flex;
    flex-direction: column;
    min-width: 310px;
  }
  .has-document .preview-head {
    flex: 0 0 auto;
  }
  .has-document .preview-viewport {
    min-height: 170px;
  }
}

.preview-viewport.fit-page {
  container-type: size;
}
.fit-page .primary-preview-page :deep(.page-preview),
.fit-page .true-preview-page {
  width: auto;
  height: calc(100cqh - 28px);
  max-width: 100%;
  margin-inline: auto;
  max-height: calc((100cqw - 28px) * var(--page-ratio));
}
.preview-viewport.fit-page .primary-preview-page {
  flex: 1 1 0;
  min-width: 0;
}
.fit-page .primary-preview-page {
  container-type: inline-size;
}
.fit-page .primary-preview-page :deep(.preview-stage) {
  min-height: 0;
}
.has-document .split-source-name strong,
.has-document .split-source-name span {
  text-overflow: ellipsis;
  overflow: hidden;
  white-space: nowrap;
}
.has-document .split-source-name {
  min-width: 0;
}
.has-document .split-source-summary {
  margin-top: 4px;
}
.has-document .split-plan-head {
  gap: 6px;
}
.has-document .range-table :deep(.el-input__inner) {
  min-width: 0;
}
.has-document .preview-heading {
  flex-wrap: wrap;
}
.has-document .zoom-actions button[aria-pressed='true'] {
  background: var(--docsy-surface-active);
}
</style>
