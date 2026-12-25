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
            :disabled="evidenceListBusy || truePreviewLoading"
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
          <el-button size="small" :disabled="evidenceListBusy" @click="addManualEvidencePdf(failure)"
            >添加转换后的 PDF</el-button
          >
          <el-button
            size="small"
            text
            type="danger"
            :disabled="evidenceListBusy"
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
      <div v-if="showSplitResultBanner" class="split-result-actions">
        <div>
          <div class="block-title">拆分结果：{{ overlayFiles.length }} 个证据文件</div>
          <p class="hint">已按确认页段输出。点击下表任意文件可预览输出内容；如需重新合并，请使用“分项证据合并”。</p>
          <p v-if="overlayOutputDir" class="path-text">输出文件夹：{{ overlayOutputDir }}</p>
        </div>
        <div v-if="overlayOutputDir" class="plan-actions">
          <el-button size="small" @click="openWorkbenchPath(overlayOutputDir, '无法打开输出文件夹')"
            >打开输出文件夹</el-button
          >
        </div>
      </div>

      <EvidenceExistingHfBar
        v-show="stage === 1"
        v-if="showExistingHeaderFooterControls"
        :busy="evidenceListBusy"
        :quick-cleanup-running="quickCleanupRunning"
        :deep-detecting="deepDetecting"
        :has-detected="hasDetectedExistingHeaderFooter"
        :header-count="existingHeaderCount"
        :footer-count="existingFooterCount"
        :page-number-count="existingPageNumberCount"
        :removal-count="existingRemovalCount"
        :edit-count="existingEditCount"
        :compact="showPreviewPanel"
        @keep-all="keepAllExistingElements"
        @ignore-all="ignoreAllExistingElements"
        @mark-remove="markRemoveExistingHeaderFooter"
        @immediate-delete="immediateDeleteExistingHeaderFooter"
        @deep-detect="deepDetectAllHeaderFooter"
        @open-elements="openExistingElements"
      />

      <fieldset v-if="showProcessingControls" v-show="stage === 1" class="workbench-fieldset" :disabled="evidenceListBusy">
      <div class="rule-block">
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

      <div ref="insertRulesRef" class="rule-block">
        <div class="block-title-row">
          <div class="block-title">插入新页眉、页脚、页码</div>
          <el-switch v-model="insertHeaderFooterEnabled" :disabled="evidenceListBusy" active-text="启用" inactive-text="关闭" />
        </div>
        <div v-if="insertHeaderFooterEnabled" class="hf-control-bar">
          <div class="hf-control-left">
            <span class="hf-control-label">证据编号起始</span>
            <el-input-number
              :key="`evidence-start-${evidenceStartKey}`"
              v-model="evidenceStartModel"
              :disabled="evidenceListBusy"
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
            <el-button size="small" :disabled="evidenceListBusy || !insertHeaderFooterEnabled" @click="pageNumberRulesVisible = true">
              分段与例外{{ totalPageNumberExceptionCount ? `（${totalPageNumberExceptionCount}）` : '' }}
            </el-button>
            <el-button size="small" :disabled="evidenceListBusy || !editUndoStack.length" @click="undoEdit">撤销内容修改</el-button>
            <el-button size="small" :disabled="evidenceListBusy || !editRedoStack.length" @click="redoEdit">重做</el-button>
          </div>
          <div class="hf-control-right">
            <el-checkbox :key="`apply-${globalToggleKey}`" v-model="globalApplyModel" :disabled="evidenceListBusy" size="small"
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
      </fieldset>

      <fieldset v-show="stage === 2" v-if="showProcessingControls" class="workbench-fieldset" :disabled="evidenceListBusy">
      <div class="rule-block">
        <div class="block-title">输出</div>
        <p v-if="outputMode !== 'files_only'" class="hint">合并时会压平签章外观，合并件不保留原签名的验证功能。请保留原件。</p>
        <div class="rule-grid compact-options">
          <div class="rule-item">
            <label>输出模式</label>
            <el-select v-model="outputMode" :disabled="evidenceListBusy">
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
              :disabled="outputMode === 'files_only' || evidenceListBusy"
              fallback="合并证据.pdf"
            />
          </div>
          <div v-if="outputMode !== 'files_only'" class="rule-item duplex-item">
            <el-checkbox v-model="duplexSeparate" :disabled="evidenceListBusy">双面打印分隔模式</el-checkbox>
            <el-checkbox
              v-if="duplexSeparate"
              v-model="duplexCountBlankPages"
              :disabled="evidenceListBusy || !insertHeaderFooterEnabled || !footerEnabled"
              >空白分隔页计入页码和目录{{
                !insertHeaderFooterEnabled || !footerEnabled ? '（需先开启页码）' : ''
              }}</el-checkbox
            >
            <HelpTooltip
              label="双面打印分隔"
              content="奇数页证据末尾补一页用于双面打印。不计入时补页不写页眉页脚；计入时补页也应用页面规则，并写入目录。"
            />
          </div>
          <div v-if="outputMode === 'files_only'" class="rule-item suffix-item">
            <el-checkbox v-model="fileSuffixEnabled" :disabled="evidenceListBusy">添加后缀</el-checkbox>
            <el-input
              v-model="fileSuffixText"
              :disabled="evidenceListBusy || !fileSuffixEnabled"
              placeholder="后缀文字"
              style="width: 140px"
            />
          </div>
        </div>
      </div>

      <div v-if="outputMode !== 'files_only'" class="rule-block">
        <div class="block-title">PDF 书签</div>
        <div class="rule-grid bookmark-rule-grid">
          <div class="rule-item rule-item--control-only">
            <el-checkbox v-model="bookmarkEnabled" :disabled="evidenceListBusy">添加书签</el-checkbox>
          </div>
          <div class="rule-item rule-item--control-only">
            <el-checkbox v-model="bookmarkRemoveExisting" :disabled="evidenceListBusy">删除已有书签</el-checkbox>
          </div>
          <div v-if="bookmarkEnabled" class="rule-item">
            <label>书签文字</label>
            <el-radio-group v-model="bookmarkLabelSource" :disabled="evidenceListBusy">
              <el-radio value="header">用页眉文字</el-radio>
              <el-radio value="filename">用文件名</el-radio>
            </el-radio-group>
          </div>
        </div>
      </div>

      <div v-if="outputMode !== 'files_only'" class="rule-block">
        <div class="preset-bar">
          <div class="preset-label">
            <strong>处理预设</strong>
            <span>应用后立即用于本次处理</span>
          </div>
          <el-select v-model="selectedProcessingPresetId" :disabled="evidenceListBusy" placeholder="选择预设" class="preset-select">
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
          <el-button :disabled="evidenceListBusy || !selectedProcessingPresetId" @click="applySelectedProcessingPreset">应用</el-button>
          <el-button type="primary" plain :disabled="evidenceListBusy" @click="saveCurrentProcessingPreset">保存当前设置</el-button>
          <el-dropdown v-if="selectedUserPreset" :disabled="evidenceListBusy" trigger="click" @command="handlePresetCommand">
            <el-button :disabled="evidenceListBusy">管理</el-button>
            <template #dropdown>
              <el-dropdown-menu
                ><el-dropdown-item command="rename">重命名</el-dropdown-item
                ><el-dropdown-item command="delete" divided>删除</el-dropdown-item></el-dropdown-menu
              >
            </template>
          </el-dropdown>
        </div>
      </div>
      </fieldset>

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

      <EvidenceKeepConflictDialog
        :visible="keepConflictDialogVisible"
        :conflicts="keepConflictList"
        @batch-action="batchSetKeepConflictAction"
        @cancel="cancelKeepConflictConfirm"
        @confirm="confirmKeepConflictDecisions"
      />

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
        v-if="overlayFiles.length && !(workflowMode === 'split' && mergedImportPlan)"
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
              @keyup.enter="finishMainColumnContentEdit(row, { commitExisting: true })"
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
            <el-button
              link
              size="small"
              :title="row.outputPath ? '打开输出文件' : '打开原文件'"
              :aria-label="row.outputPath ? '打开输出文件' : '打开原文件'"
              @click.stop="openEvidenceFile(row)"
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
              :disabled="evidenceListBusy"
              @click="selectOverlayFiles"
            >
              {{ splitImportButtonText }}
            </el-button>
          </template>
        </WorkspaceEmptyState>
      </div>
    </section>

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
            <h3>{{ truePreview ? '真实预览' : mergedImportPlan || workflowMode === 'split' ? '原件预览' : '位置预览' }}</h3>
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
              v-if="workflowMode !== 'split'"
              size="small"
              type="primary"
              :loading="truePreviewLoading"
              :disabled="!selectedOverlayFile || evidenceListBusy"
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
            :reload-key="previewReloadKey"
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
import { computed, h, nextTick, onActivated, onDeactivated, onMounted, onUnmounted, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { ArrowRight, Delete, Bottom, Rank, RefreshLeft, Top, InfoFilled } from '@element-plus/icons-vue'
import SplitRangeBoundaryInput from '../../../shared/pdf-tools/components/SplitRangeBoundaryInput.vue'
import BatchSplitDialog from '../../../shared/pdf-tools/components/BatchSplitDialog.vue'
import MergeFileNameField from '../../../shared/pdf-tools/components/MergeFileNameField.vue'
import ImagePdfImportDialog from '../../../shared/pdf-tools/components/ImagePdfImportDialog.vue'
import HelpTooltip from '../../../shared/components/HelpTooltip.vue'
import FileContinueMenu from '../../../shared/components/FileContinueMenu.vue'
import ClearFileListButton from '../../../shared/components/ClearFileListButton.vue'
import PdfJsPreview from '../../../shared/pdf-tools/components/PdfJsPreview.vue'
import NextPageThumbnail from '../../../shared/pdf-tools/components/NextPageThumbnail.vue'
import HeaderFooterRuleFields from '../../../shared/pdf-tools/components/HeaderFooterRuleFields.vue'
import PageNumberRuleDialog from '../../../shared/pdf-tools/components/PageNumberRuleDialog.vue'
import ExistingPdfElementsDialog from '../../../shared/pdf-tools/components/ExistingPdfElementsDialog.vue'
import DocletSprite from '../../../shared/components/DocletSprite.vue'
import WorkspaceEmptyState from '../../../shared/components/WorkspaceEmptyState.vue'
import EvidenceKeepConflictDialog from './EvidenceKeepConflictDialog.vue'
import EvidenceExistingHfBar from './EvidenceExistingHfBar.vue'
import { pdfOutputFileName } from '../../../core/outputFiles.js'
import { useWorkspacePreferences } from '../../../core/composables/useWorkspacePreferences.js'
import { usePointerReorder } from '../../../core/composables/usePointerReorder.js'
import { useWindowFileDrop } from '../../../core/composables/useWindowFileDrop.js'
import { catalogRows, catalogNumberRange } from '../composables/evidenceCatalog.js'
import { useEvidenceBusyState } from '../composables/useEvidenceBusyState.js'
import { useEvidenceEditHistory } from '../composables/useEvidenceEditHistory.js'
import { useEvidenceInlineEditing } from '../composables/useEvidenceInlineEditing.js'
import { useEvidenceExecution } from '../composables/useEvidenceExecution.js'
import { filenameHeaderKey } from '../../../shared/pdf-tools/composables/filenameHeader.js'
import {
  buildHeaderFooterItems,
  buildFileContentRows,
  resolveHeaderFooterItems,
  contentRowDisplayText,
  buildMergeOutputPath,
  buildOutputDir,
  clearStaleKeepInsertFlags,
  createDefaultFooterTextGroup,
  createDefaultHeaderGroup,
  createDefaultNumberingDefaults,
  createDefaultPageNumberGroup,
  detectKeepInsertConflicts,
  effectivePageNumbering,
  existingContentRange,
  filenameHeaderErrors,
  fileName,
  groupsFor,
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
import { renderPageNumberTemplate } from '../../../shared/pdf-tools/composables/pdfPageNumberRules.js'
import { elementIdentity } from '../../../shared/pdf-tools/composables/existingPdfElements.js'

const imageImportDialog = ref(null)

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
const completedMergePath = ref(''),
  completedEvidencePaths = ref([])
const busyState = useEvidenceBusyState({
  getMergedBatchBusy: () => mergedBatchBusy.value,
})
const {
  importingEvidence,
  checkingOverlayPages,
  overlaying,
  deepDetecting,
  detectingAllHeaderFooter,
  clearingBookmarks,
  exportingCatalog,
  quickCleanupRunning,
  overlayProgressText,
  isWorkbenchBusy,
  evidenceListBusy,
  initProgressListener,
  observePanelResize: observeBusyPanelResize,
  disposeBusyState,
} = busyState
initProgressListener()

const evidenceDragging = ref(false)
const listReordering = ref(false)
const OPTIMIZE_SIZE_KEY = 'docsy.evidencePdf.optimizeSize'
const optimizeSizeEnabled = ref(window.localStorage.getItem(OPTIMIZE_SIZE_KEY) !== '0')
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

// Keep pageStart/pageEnd synchronized via an explicit sync watcher instead of
// mutating reactive objects inside a computed getter.
watch(
  () => overlayFiles.value.map((file) => `${file.path}|${Number(file.pages || 0)}`),
  () => {
    updatePageRanges(overlayFiles.value)
  },
  { flush: 'sync', immediate: true },
)
const overlayRows = computed(() => overlayFiles.value)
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
                `${file.name}：${group.fileHeaderOverrides?.[filenameHeaderKey(file)] ?? file.header}`,
              ),
            ),
          ),
        ]),
        '应用全局页眉设置',
        { confirmButtonText: '应用全局设置', cancelButtonText: '保留原设置', type: 'warning' },
      )
    } catch (err) {
      if (err !== 'cancel' && err !== 'close') throw err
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
                `${file.name}：${group[mapKey]?.[filenameHeaderKey(file)] ?? ''}`,
              ),
            ),
          ),
        ]),
        `应用全局${label}设置`,
        { confirmButtonText: '应用全局设置', cancelButtonText: '保留原设置', type: 'warning' },
      )
    } catch (err) {
      if (err !== 'cancel' && err !== 'close') throw err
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
  bookmarkLabelSource,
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

async function persistProcessingPresets() {
  const saved = await commonPreference.save()
  if (saved === false) {
    ElMessage.error('预设保存失败，请稍后重试')
    return false
  }
  return true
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
    const saved = await persistProcessingPresets()
    if (saved) ElMessage.success('预设已保存')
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
    await persistProcessingPresets()
  } catch (error) {
    if (error !== 'cancel' && error !== 'close') throw error
  }
}
const detectionProgressText = ref('')
const existingElementsVisible = ref(false)
const existingElementsFilter = ref('all')

// --- Text edit undo/redo ---
const inlineHfFieldsRef = ref(null)
const {
  editUndoStack,
  editRedoStack,
  pushEditUndo,
  recordHeaderGroupEdit,
  undoEdit,
  redoEdit,
} = useEvidenceEditHistory({
  overlayFiles,
  selectedOverlayFile,
  globalApplyEnabled,
  globalHeaderGroups,
  globalFooterTextGroups,
  globalPageNumberGroups,
  numberingDefaults,
  isWorkbenchBusy,
  cloneData,
})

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
  if (mode === 'files_only') {
    bookmarkEnabled.value = false
    bookmarkRemoveExisting.value = false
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
const showSplitResultBanner = computed(
  () =>
    workflowMode.value === 'split' &&
    overlayFiles.value.length > 0 &&
    !mergedImportPlan.value &&
    hasSourceSplitRanges.value,
)
const showExistingHeaderFooterControls = computed(
  () => workflowMode.value !== 'split' && overlayFiles.value.length > 0 && !mergedImportPlan.value,
)
const showRuleActionNotes = computed(() => showProcessingControls.value && processingNotes.value.length > 0)
const processButtonText = computed(() => (workflowMode.value === 'merge' ? '执行分项证据处理' : '执行合并证据处理'))
const autoCleanupHeaderEnabled = computed(() => overlayFiles.value.some((file) => file.removeExistingHeader))
const autoCleanupFooterEnabled = computed(() =>
  overlayFiles.value.some((file) => file.removeExistingFooter || file.removeExistingPageNumber),
)
const hasDetectedExistingHeaderFooter = computed(() => overlayFiles.value.some((file) => hasExistingHeaderFooter(file)))
const existingElementRows = computed(() => {
  // Cross-file page number sequence validation for single-page files:
  // collect page number values from BOTH single-page and multi-page files so a single-page
  // file following a multi-page file forms a valid sequence; never downgrade PDF Artifacts.
  const allPnValues = new Set()
  for (const file of overlayFiles.value) {
    for (const el of file.existingElements || []) {
      if (el.kind !== 'pageNumber') continue
      const startVal = parsePageNumberValue(el.detectedText)
      if (startVal == null) continue
      const span = Math.max(1, Math.min(500, Number(el.pageEnd || el.pageStart || 1) - Number(el.pageStart || 1) + 1))
      allPnValues.add(startVal)
      if (span > 1) allPnValues.add(startVal + span - 1)
    }
  }
  return overlayFiles.value.flatMap((file) =>
    (file.existingElements || []).map((element) => {
      let lowConfidence = element.lowConfidence
      if (element.kind === 'pageNumber' && element.pageStart === element.pageEnd && element.source !== 'artifact') {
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
const existingEditCount = computed(
  () => existingElementRows.value.filter((row) => row.element.decision === 'edit').length,
)
const hasExistingEditRule = computed(
  () =>
    existingEditCount.value > 0 ||
    overlayFiles.value.some(
      (file) =>
        (file.existingHeaderArtifact && file.existingHeaderEdited && !file.removeExistingHeader) ||
        (file.existingFooterArtifact && file.existingFooterEdited && !file.removeExistingFooter) ||
        (file.existingPageNumberEdited && !file.removeExistingPageNumber),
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
const hasUnresolvedExistingOverlapRisk = computed(() => {
  const insertsHeader = insertHeaderFooterEnabled.value && headerInsertEnabled.value && headerMode.value !== 'none'
  const insertsFooter = insertHeaderFooterEnabled.value && (footerInsertEnabled.value || footerEnabled.value)
  if (!insertsHeader && !insertsFooter) return false
  return overlayFiles.value.some((file) => {
    const elements = file.existingElements || []
    if (elements.length) {
      return elements.some((el) => {
        if (['ignore', 'delete', 'edit'].includes(el.decision)) return false
        if (el.kind === 'header') return insertsHeader
        return insertsFooter
      })
    }
    return (
      (insertsHeader &&
        hasExistingHeader(file) &&
        !file.removeExistingHeader &&
        !file.convertPlainHeader &&
        !file.existingHeaderEdited) ||
      (insertsFooter &&
        hasExistingFooter(file) &&
        !file.removeExistingFooter &&
        !file.convertPlainFooter &&
        !file.existingFooterEdited) ||
      (insertsFooter &&
        hasExistingPageNumber(file) &&
        !file.removeExistingPageNumber &&
        !file.convertPlainPageNumber &&
        !file.existingPageNumberEdited)
    )
  })
})
const filenameExtractionErrors = computed(() => filenameHeaderErrors(overlayRows.value, currentRules.value))
const canApplyOverlay = computed(
  () =>
    !filenameExtractionErrors.value.length &&
    (outputMode.value === 'files_only' || !mergeNameError.value) &&
    !failedDocumentImports.value.length &&
    overlayFiles.value.length > 0 &&
    overlayFiles.value.every((file) => Number(file.pages) > 0) &&
    !isWorkbenchBusy.value &&
    hasApplicableProcessingRule.value,
)
const hasApplicableProcessingRule = computed(
  () =>
    outputMode.value !== 'files_only' ||
    optimizeSizeEnabled.value ||
    normalizeA4.value ||
    removeAnnotations.value ||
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
  headerFontSize,
  pageNumberStyle,
  removeAnnotations,
  annotationKinds,
  cleanupHeaderHeightMm,
  cleanupFooterHeightMm,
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
  removeBlankPages,
  previewMaxPage,
  cleanupHeaderHeightMm,
  cleanupFooterHeightMm,
  refreshPreview,
  safeRefreshPreview,
  applyWorkflowDefaults,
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

function hasExistingHeaderFooter(row) {
  return hasExistingHeader(row) || hasExistingFooter(row) || hasExistingPageNumber(row)
}

function openExistingElements(filter = 'all') {
  existingElementsFilter.value = filter
  existingElementsVisible.value = true
}

function handleJumpToSettings(kind) {
  existingElementsVisible.value = false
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
  const index = overlayFiles.value.findIndex((file) => file.path === row.file.path)
  if (index < 0) return
  selectedOverlayIndex.value = index
  await nextTick()
  if (selectedOverlayFile.value?.path !== row.file.path) return
  previewPage.value = Math.min(previewMaxPage.value, Math.max(1, Number(row.element.pageStart || 1)))
  truePreview.value = null
  refreshPreview()
}

function keepAllExistingElements() {
  if (isWorkbenchBusy.value) return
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
  if (isWorkbenchBusy.value) return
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

const {
  selectOverlayFiles,
  handleEvidenceDrop,
  addManualEvidencePdf,
  loadEvidenceFiles,
  checkExistingBookmarks,
  clearExistingBookmarks,
  selectOverlayOutputDir,
  openWorkbenchPath,
  openPlannedOutputDir,
  openEvidenceFile,
  refreshOverlayPageCounts,
  // eslint-disable-next-line no-unused-vars
  resolveSuffixConflicts,
  applyHeaderFooter,
  exportEvidenceCatalog,
  deepDetectAllHeaderFooter,
  markRemoveExistingHeaderFooter,
  immediateDeleteExistingHeaderFooter,
  // eslint-disable-next-line no-unused-vars
  executeImmediateDelete,
} = useEvidenceExecution({
  workflowMode,
  stage,
  overlayFiles,
  overlayRows,
  failedDocumentImports,
  overlayOutputDir,
  plannedOutputDir,
  selectedOverlayIndex,
  mergedImportPlan,
  mergedImportPlans,
  completedMergePath,
  completedEvidencePaths,
  existingBookmarkCount,
  existingBookmarkAlertVisible,
  optimizeSizeEnabled,
  outputMode,
  duplexSeparate,
  duplexCountBlankPages,
  fileSuffixEnabled,
  cleanupHeaderHeightMm,
  cleanupFooterHeightMm,
  existingElementsFilter,
  existingElementsVisible,
  truePreview,
  imageImportDialog,
  currentRules,
  numberedSeparatorMode,
  numberedSeparatorFiles,
  numberedSeparatorRules,
  resolvedHeaderFooter,
  canApplyOverlay,
  hasDetectedExistingHeaderFooter,
  busyState,
  detectAllHeaderFooter,
  fileExistingStatus,
  hasExistingHeader,
  hasExistingFooter,
  hasExistingPageNumber,
  hasExistingHeaderFooter,
  syncLegacyExistingElementState,
  checkAndConfirmKeepInsertConflicts,
  catalogFilesForCurrentRules,
  importMergedPdfAsEvidence,
  refreshPreview,
})

useWindowFileDrop({
  onEnter: () => {
    evidenceDragging.value = true
  },
  onLeave: () => {
    evidenceDragging.value = false
  },
  onDrop: handleEvidenceDrop,
})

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

function overlaySortValue(row, prop) {
  if (prop === 'header')
    return contentRowsForFile(row)
      .filter((item) => item.kind === 'header' && item.source === 'new')
      .map((item) => contentRowDisplayText(item, row))
      .join(' ')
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
  if (evidenceListBusy.value || truePreviewLoading.value) return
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
  existingBookmarkCount.value = 0
  existingBookmarkAlertVisible.value = true
  editUndoStack.value = []
  editRedoStack.value = []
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
  if (!overlayFiles.value.length) {
    existingBookmarkCount.value = 0
  } else if (existingBookmarkCount.value > 0) {
    void checkExistingBookmarks()
  }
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

const filePageRangeMap = computed(() => {
  const result = new Map()
  const files = overlayRows.value
  if (!files.length) return result
  const includeBlankPages =
    workflowMode.value === 'merge' &&
    outputMode.value !== 'files_only' &&
    duplexSeparate.value &&
    duplexCountBlankPages.value
  let catalogList = null
  if (workflowMode.value === 'merge' && outputMode.value !== 'files_only') {
    try {
      catalogList = catalogRows(files, includeBlankPages)
    } catch {
      catalogList = null
    }
  }
  files.forEach((file, index) => {
    if (!file.pages) {
      result.set(file.path, '—')
      return
    }
    const physical =
      workflowMode.value === 'merge' && outputMode.value !== 'files_only'
        ? catalogList?.[index]?.pageRange || '页数待确认'
        : `${file.pageStart || 1}–${file.pageEnd || Number(file.pageStart || 1) + file.pages - 1}`
    const records = resolvedHeaderFooter.value[index]?.records || []
    const pageStart = resolvedHeaderFooter.value[index]?.job.pageStart || file.pageStart || 1
    const ranges = [
      ...new Set(
        records
          .filter((record) => record.kind === 'pageNumber')
          .map((record) => catalogNumberRange(record.overlays, pageStart))
          .filter(Boolean),
      ),
    ]
    result.set(file.path, ranges.length ? `${ranges.join('；')}（${physical}）` : physical)
  })
  return result
})

function filePageRangeText(file) {
  return filePageRangeMap.value.get(file.path) || '—'
}

const {
  editingContentRowId,
  editingContentRowValue,
  clearContentRowEdit,
  cancelContentRowEdit,
  startContentRowEdit,
  finishMainColumnContentEdit,
  finishContentRowEdit,
  // eslint-disable-next-line no-unused-vars
  finishNewContentRowEdit,
  cancelExistingDecision,
  removeContentRowNew,
  removeContentRowExisting,
} = useEvidenceInlineEditing({
  overlayFiles,
  overlayRows,
  globalApplyEnabled,
  globalHeaderGroups,
  globalFooterTextGroups,
  globalPageNumberGroups,
  isWorkbenchBusy,
  contentRowsForFile,
  contentGroupCount,
  removeGroupFromFile,
  syncLegacyExistingElementState,
  fileExistingStatus,
  pushEditUndo,
  refreshPreview,
  cloneData,
})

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
    if (editing || evidenceListBusy.value) return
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

// 主列表的「操作」列是 fixed="right" 固定列：面板宽度变化（拉宽窗口）时
// 行高会因文本换行改变，Element Plus 固定层的绝对定位若不重算就会错位。
function observePanelResize() {
  observeBusyPanelResize(hfPanelRef.value, (panelEl) => {
    widePanel.value = panelEl.clientWidth >= 620
    overlayTableRef.value?.doLayout?.()
  })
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
  const importedCount = paths.filter((path) =>
    overlayFiles.value.some(
      (file) => file.path === path || file.sourcePath === path || file.sourcePaths?.includes(path),
    ),
  ).length
  if (importedCount === paths.length) return true
  const trackedFailures = new Set(failedDocumentImports.value.map((item) => item.path))
  return (
    importedCount > 0 &&
    paths.every(
      (path) =>
        trackedFailures.has(path) ||
        overlayFiles.value.some(
          (file) => file.path === path || file.sourcePath === path || file.sourcePaths?.includes(path),
        ),
    )
  )
}
defineExpose({
  receiveFiles,
  isBusy: () => isWorkbenchBusy.value,
})
onMounted(() => {
  window.addEventListener('keydown', handleGlobalKeydown)
  observePanelResize()
  startup = Promise.all([commonPreference.start(), workbenchPreference.start()])
})
onUnmounted(() => {
  window.removeEventListener('keydown', handleGlobalKeydown)
  stopWorkbenchResize?.()
  disposeBusyState()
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

.workbench-fieldset {
  display: flex;
  flex-direction: column;
  gap: 10px;
  border: 0;
  margin: 0;
  padding: 0;
  min-width: 0;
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
