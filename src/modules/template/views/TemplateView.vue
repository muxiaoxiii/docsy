<template>
  <div class="template-view">
    <el-tabs v-model="activeTab" v-motion-tabs="activeTab" :tab-position="tabPosition" class="template-tabs">
      <el-tab-pane label="制作模板" name="build">
        <ToolWorkspaceShell title="制作模板" description="导入标黄 Word，确认字段后保存到模板库。">
          <TemplateBuildTab
            ref="buildTabRef"
            :source-docx="sourceDocx"
            :scanning="scanning"
            :marks="marks"
            :document-text="documentText"
            v-model:template-name="templateName"
            :field-rows="fieldRows"
            :selected-rows="selectedRows"
            :saving="saving"
            v-model:show-document-text="showDocumentText"
            v-model:show-template-preview="showTemplatePreview"
            v-model:group-name="groupName"
            v-model:group-label="groupLabel"
            v-model:group-type="groupType"
            :undo-stack="undoStack"
            :preview-sample-values="previewSampleValues"
            :source-preview-selection-payload="sourcePreviewSelectionPayload"
            :preview-focused-row-id="previewFocusedRowId"
            :template-preview="templatePreview"
            :editing-library-template-path="editingLibraryTemplatePath"
            v-model:filename-tokens="filenameTokens"
            :filename-sample-values="filenameSampleValues"
            @select-source-docx="selectSourceDocx"
            @exit-library-edit="exitLibraryEditMode"
            @group-selected-rows="groupSelectedRows"
            @set-selected-rows-usage="setSelectedRowsUsage"
            @clear-selected-rows="clearSelectedRows"
            @selection-change="handleSelectionChange"
            @field-table-wheel="handleFieldTableWheel"
            @open-split-dialog="openSplitDialog"
            @row-type-change="onRowTypeChange"
            @field-name-input="onFieldNameInput"
            @structure-target-name-change="onStructureTargetNameChange"
            @apply-reference-suggestion="applyReferenceSuggestion"
            @apply-all-reference-suggestions="applyAllReferenceSuggestions"
            @sync-reference-source-from-key="syncReferenceSourceFromKey"
            @sync-marker-symbols="syncMarkerSymbols"
            @apply-marker-group-members="applyMarkerGroupMembers"
            @add-select-option="addSelectOption"
            @undo-last-action="undoLastAction"
            @save-template="saveTemplate"
            @remember-source-preview-selection="rememberSourcePreviewSelection"
            @focus-preview-row="focusPreviewRow"
            @trigger-preview-selection-add="triggerPreviewSelectionAdd"
            @set-preview-sample-value="setPreviewSampleValue"
          />
        </ToolWorkspaceShell>
      </el-tab-pane>

      <el-tab-pane label="填写模板" name="render">
        <ToolWorkspaceShell title="填写模板" description="选择模板、填写字段并生成 Word 文档。">
          <TemplateRenderTab
            :template-path="templatePath"
            :template-manifest="templateManifest"
            :template-library="sortedTemplateLibrary"
            :template-library-loading="templateLibraryLoading"
            v-model:template-library-search="templateLibrarySearch"
            :form-values="formValues"
            :reference-selections="referenceSelections"
            :structure-overrides="structureOverrides"
            :type-overrides="typeOverrides"
            v-model:active-fill-field-key="activeFillFieldKey"
            :history-context="historyContext"
            :rendering="rendering"
            :rendered-output-path="renderedOutputPath"
            :batch-processing="batchProcessing"
            v-model:field-search="fieldSearch"
            v-model:only-unfilled-required="onlyUnfilledRequired"
            :unfilled-required-count="unfilledRequiredCount"
            :renderable-template-fields="renderableTemplateFields"
            :all-fill-position-entries="fillPositionEntries"
            :fill-position-entries="filteredFillPositionEntries"
            :filtered-renderable-fields="filteredRenderableFields"
            :fill-preview-visible="fillPreviewVisible"
            :fill-preview-loading="fillPreviewLoading"
            :fill-preview-error="fillPreviewError"
            :fill-preview-text="fillPreviewText"
            :fill-preview-overlays="fillPreviewOverlays"
            :fill-document-runs="fillDocumentRuns"
            :filename-tokens="filenameTokens"
            @load-template-library="loadTemplateLibrary"
            @select-template-package="selectTemplatePackage"
            @open-template-from-library="openTemplateFromLibrary"
            @edit-template="editTemplateFromLibrary"
            @delete-template="deleteTemplate"
            @toggle-pin-template="togglePinTemplate"
            @apply-all-associations="applyAllAssociationSuggestions"
            @render-template="renderTemplate"
            @reset-form="resetCurrentForm"
            @open-output="openPath(renderedOutputPath)"
            @open-output-dir="openRenderedOutputDir"
            @batch-command="handleBatchCommand"
            @schedule-history-refresh="scheduleHistoryRefresh"
            @complete-field="completeField"
            @move-party-item="movePartyItem"
            @remove-party-item="removePartyItem"
            @add-party-item="addPartyItem"
            @reference-selection-change="onReferenceSelectionChange"
            @apply-suggestion="applySuggestion"
            @set-field-type-override="setFieldTypeOverride"
            @update-form-value="handleUpdateFormValue"
            @update-structure-override="handleUpdateStructureOverride"
            @save-field-reference="onSaveFieldReference"
            @save-field-date-format="onSaveFieldDateFormat"
            @toggle-fill-preview="toggleFillPreview"
            @reload-fill-preview="reloadFillPreview"
          />
        </ToolWorkspaceShell>
      </el-tab-pane>

      <el-tab-pane label="填写历史" name="history">
        <ToolWorkspaceShell title="填写历史" description="查看生成记录，将历史内容带入模板继续填写。">
          <TemplateHistoryTab
            :history-runs-loading="historyRunsLoading"
            v-model:history-search="historySearch"
            :grouped-history-runs="filteredGroupedHistoryRuns"
            :expanded-history-groups="expandedHistoryGroups"
            @refresh-history="loadTemplateHistoryRuns"
            @apply-history-run="applyHistoryRun"
            @delete-history-run="deleteHistoryRun"
            @open-history-template="openHistoryTemplate"
            @open-path="openPath"
            @expand-history-group="expandHistoryGroup"
            @collapse-history-group="collapseHistoryGroup"
          />
        </ToolWorkspaceShell>
      </el-tab-pane>
      <el-tab-pane label="模板设置" name="settings">
        <ToolWorkspaceShell title="模板设置" description="管理模板导入导出、填写数据与回收站。">
          <TemplateSettingsTab
            v-model:item-separator-setting="itemSeparatorSetting"
            :history-settings="historySettings"
            :history-settings-saving="historySettingsSaving"
            :template-trash="templateTrash"
            :template-trash-loading="templateTrashLoading"
            :clearing-history="clearingHistory"
            :template-database="templateDatabase"
            :template-database-loading="templateDatabaseLoading"
            v-model:export-dialog-visible="exportDialogVisible"
            :export-template-list="exportTemplateList"
            v-model:export-selected-paths="exportSelectedPaths"
            :export-result="exportResult"
            @save-separator="saveItemSeparatorSetting"
            @save-history-settings="saveHistorySettings"
            @restore-template="restoreTemplate"
            @permanently-delete-template="permanentlyDeleteTemplate"
            @clear-all-history="clearAllHistory"
            @refresh-trash="loadTemplateTrash"
            @refresh-template-database="loadTemplateDatabase"
            @delete-template-database-entry="deleteTemplateDatabaseEntry"
            @import-template="importTemplateToLibrary"
            @open-export-dialog="openExportDialog"
            @execute-export="executeExportTemplates"
            @open-export-folder="openExportFolder"
          />
        </ToolWorkspaceShell>
      </el-tab-pane>
    </el-tabs>

    <BuildSplitDialog
      v-model:visible="splitDialog.visible"
      :source-text="splitDialog.sourceText"
      v-model:parts-text="splitDialog.partsText"
      @apply="applySplitDialog"
    />

    <BatchFillWizardDialog
      v-model:visible="batchWizardVisible"
      v-model:step="batchWizardStep"
      v-model:include-sample="batchIncludeSample"
      v-model:name-pattern="batchNamePattern"
      :xlsx-path="batchXlsxPath"
      :validating="batchValidating"
      :validation="batchValidation"
      :processing="batchProcessing"
      :progress="batchProgress"
      :complete-result="batchCompleteResult"
      :complete-data-saved="batchCompleteDataSaved"
      @export="exportBatchTemplate"
      @pick-and-validate="pickAndValidateBatchXlsx"
      @run-render="runBatchRenderFromWizard"
      @cancel-render="cancelBatchRender"
      @open-output-dir="openBatchOutputDir"
      @open-save-history="openBatchSaveFromCompletion"
    />

    <el-dialog
      v-model="batchCompleteVisible"
      title="批量填写完成"
      width="min(620px, 92vw)"
      append-to-body
      :close-on-click-modal="false"
    >
      <el-result
        :icon="batchCompleteResult.failed ? 'warning' : 'success'"
        :title="`已生成 ${batchCompleteResult.success} 份文件`"
        :sub-title="batchCompleteResult.failed ? `其中 ${batchCompleteResult.failed} 份生成失败` : '全部生成完成'"
      />
      <div v-if="batchCompleteResult.outputDir" class="batch-complete-path">
        <span>输出文件夹</span>
        <code>{{ batchCompleteResult.outputDir }}</code>
      </div>
      <p v-if="batchCompleteResult.rows.length" class="hint-text">
        本次有 {{ batchCompleteResult.rows.length }} 份填写记录可保存到模板历史。
      </p>
      <template #footer>
        <el-button @click="batchCompleteVisible = false">关闭</el-button>
        <el-button
          v-if="batchCompleteResult.rows.length"
          :disabled="batchCompleteDataSaved"
          @click="openBatchSaveFromCompletion"
        >
          {{ batchCompleteDataSaved ? '数据已保存' : '保存数据' }}
        </el-button>
        <el-button v-if="batchCompleteResult.outputDir" type="primary" @click="openBatchOutputDir">
          打开文件夹
        </el-button>
      </template>
    </el-dialog>

    <el-dialog
      v-model="batchSaveVisible"
      title="保存批量填写记录到模板历史"
      width="min(820px, 94vw)"
      append-to-body
      :close-on-click-modal="!batchSaving"
    >
      <div class="batch-save-toolbar">
        <el-button size="small" :disabled="batchSaving" @click="toggleBatchSaveAll(true)">全选</el-button>
        <el-button size="small" :disabled="batchSaving" @click="invertBatchSaveSelection">反选</el-button>
        <span class="batch-save-count">已选 {{ batchSaveSelected.length }} / {{ batchSaveRows.length }} 行</span>
      </div>
      <el-table
        :data="batchSaveRows"
        size="small"
        border
        max-height="52vh"
        row-key="key"
        @row-click="(row) => !batchSaving && toggleBatchSaveRow(row.key)"
      >
        <el-table-column width="44">
          <template #default="{ row }">
            <el-checkbox
              :model-value="batchSaveSelected.includes(row.key)"
              :disabled="batchSaving"
              @click.stop
              @change="() => toggleBatchSaveRow(row.key)"
            />
          </template>
        </el-table-column>
        <el-table-column type="index" label="#" width="44" />
        <el-table-column label="填写内容" min-width="240" show-overflow-tooltip>
          <template #default="{ row }">{{ batchSaveRowSummary(row) }}</template>
        </el-table-column>
        <el-table-column label="输出文件" prop="outputPath" min-width="200" show-overflow-tooltip />
      </el-table>
      <p class="hint-text">勾选需要保存到模板填写历史的行，点击"保存数据"录入；之后可在填写页看到这些历史建议。</p>
      <template #footer>
        <el-button :disabled="batchSaving" @click="batchSaveVisible = false">取消</el-button>
        <el-button
          type="primary"
          :loading="batchSaving"
          :disabled="!batchSaveSelected.length || batchSaving"
          @click="submitBatchSave"
        >
          保存数据
        </el-button>
      </template>
    </el-dialog>
  </div>
</template>

<script setup>
import { useToolSection } from '../../../core/composables/useToolSection.js'
import { useResponsiveTabs } from '../../../shared/composables/useResponsiveTabs.js'
import ToolWorkspaceShell from '../../../shared/components/ToolWorkspaceShell.vue'
import TemplateBuildTab from '../components/TemplateBuildTab.vue'
import TemplateRenderTab from '../components/TemplateRenderTab.vue'
import TemplateHistoryTab from '../components/TemplateHistoryTab.vue'
import TemplateSettingsTab from '../components/TemplateSettingsTab.vue'
import BuildSplitDialog from '../components/BuildSplitDialog.vue'
import BatchFillWizardDialog from '../components/BatchFillWizardDialog.vue'
import { useTemplateState } from '../composables/useTemplateState.js'

const tabPosition = useResponsiveTabs()

const {
  // Core state
  activeTab,
  buildTabRef,

  // Build tab state
  sourceDocx,
  scanning,
  marks,
  documentText,
  templateName,
  fieldRows,
  selectedRows,
  saving,
  showDocumentText,
  showTemplatePreview,
  groupName,
  groupLabel,
  groupType,
  undoStack,
  previewSampleValues,
  sourcePreviewSelectionPayload,
  previewFocusedRowId,
  templatePreview,
  editingLibraryTemplatePath,
  filenameTokens,
  splitDialog,

  // Fill/Render tab state
  templatePath,
  templateManifest,
  sortedTemplateLibrary,
  templateLibraryLoading,
  templateLibrarySearch,
  togglePinTemplate,
  formValues,
  referenceSelections,
  structureOverrides,
  typeOverrides,
  activeFillFieldKey,
  applyAllAssociationSuggestions,
  historyContext,
  rendering,
  renderedOutputPath,
  fieldSearch,
  onlyUnfilledRequired,
  unfilledRequiredCount,
  renderableTemplateFields,
  fillPositionEntries,
  filteredFillPositionEntries,
  filteredRenderableFields,
  filenameSampleValues,
  fillPreviewVisible,
  fillPreviewLoading,
  fillPreviewError,
  reloadFillPreview,
  fillPreviewText,
  fillPreviewOverlays,
  fillDocumentRuns,

  // History tab state
  historyRunsLoading,
  historySearch,
  filteredGroupedHistoryRuns,
  expandedHistoryGroups,

  // Settings state
  itemSeparatorSetting,
  historySettings,
  historySettingsSaving,
  saveHistorySettings,
  templateTrash,
  templateTrashLoading,
  clearingHistory,
  templateDatabase,
  templateDatabaseLoading,
  exportDialogVisible,
  exportTemplateList,
  exportSelectedPaths,
  exportResult,

  // Batch state
  batchProcessing,
  batchSaving,
  batchSaveVisible,
  batchSaveRows,
  batchSaveSelected,
  batchCompleteVisible,
  batchCompleteResult,
  batchCompleteDataSaved,
  batchWizardVisible,
  batchWizardStep,
  batchIncludeSample,
  batchXlsxPath,
  batchValidating,
  batchValidation,
  batchNamePattern,
  batchProgress,
  exportBatchTemplate,
  pickAndValidateBatchXlsx,
  runBatchRenderFromWizard,
  cancelBatchRender,

  // Build tab events
  selectSourceDocx,
  exitLibraryEditMode,
  groupSelectedRows,
  setSelectedRowsUsage,
  clearSelectedRows,
  handleSelectionChange,
  handleFieldTableWheel,
  openSplitDialog,
  onRowTypeChange,
  onFieldNameInput,
  onStructureTargetNameChange,
  applyReferenceSuggestion,
  applyAllReferenceSuggestions,
  syncMarkerSymbols,
  applyMarkerGroupMembers,
  addSelectOption,
  undoLastAction,
  saveTemplate,
  rememberSourcePreviewSelection,
  focusPreviewRow,
  triggerPreviewSelectionAdd,
  setPreviewSampleValue,

  // Fill/Render tab events
  loadTemplateLibrary,
  selectTemplatePackage,
  openTemplateFromLibrary,
  editTemplateFromLibrary,
  deleteTemplate,
  renderTemplate,
  resetCurrentForm,
  handleBatchCommand,
  scheduleHistoryRefresh,
  completeField,
  movePartyItem,
  removePartyItem,
  addPartyItem,
  onReferenceSelectionChange,
  applySuggestion,
  setFieldTypeOverride,
  handleUpdateFormValue,
  handleUpdateStructureOverride,
  onSaveFieldReference,
  onSaveFieldDateFormat,
  toggleFillPreview,

  // History tab events
  loadTemplateHistoryRuns,
  applyHistoryRun,
  deleteHistoryRun,
  openHistoryTemplate,
  expandHistoryGroup,
  collapseHistoryGroup,

  // Settings tab events
  saveItemSeparatorSetting,
  restoreTemplate,
  permanentlyDeleteTemplate,
  clearAllHistory,
  loadTemplateTrash,
  loadTemplateDatabase,
  deleteTemplateDatabaseEntry,
  importTemplateToLibrary,
  openExportDialog,
  executeExportTemplates,
  openExportFolder,

  // Dialog events
  applySplitDialog,
  toggleBatchSaveAll,
  invertBatchSaveSelection,
  toggleBatchSaveRow,
  batchSaveRowSummary,
  submitBatchSave,
  openBatchOutputDir,
  openBatchSaveFromCompletion,

  // Re-exports
  openPath,
  openRenderedOutputDir,
  syncReferenceSourceFromKey,
} = useTemplateState()
useToolSection('template', activeTab, ['build', 'render', 'history', 'settings'])
</script>

<style scoped>
.template-view,
.template-tabs {
  height: 100%;
  min-height: 0;
}

.template-view {
  overflow: hidden;
  background: var(--docsy-canvas);
}

:deep(.template-tabs > .el-tabs__content),
:deep(.template-tabs > .el-tabs__content > .el-tab-pane) {
  height: 100%;
  min-height: 0;
  min-width: 0;
  overflow: hidden;
}

.template-view :deep(.workspace) {
  gap: 16px;
}

.template-view :deep(.panel) {
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
  box-shadow: var(--docsy-shadow-panel);
}

.template-view :deep(.panel-header) {
  padding-bottom: 14px;
  border-bottom-color: var(--docsy-border-subtle);
}

.dialog-tip {
  margin-bottom: 10px;
}

.batch-complete-path {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  align-items: start;
  gap: 10px;
  padding: 10px 12px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-muted);
  color: var(--docsy-text-muted);
  font-size: 12px;
}

.batch-complete-path code {
  min-width: 0;
  overflow-wrap: anywhere;
  color: var(--docsy-text-strong);
  white-space: normal;
}

.batch-save-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-bottom: 10px;
}

.batch-save-toolbar :deep(.el-button + .el-button) {
  margin-left: 0;
}

.batch-save-count {
  margin-left: auto;
  color: var(--docsy-text-muted);
  font-size: 12px;
}

.hint-text {
  margin-top: 10px;
  color: var(--docsy-text-muted);
  font-size: 12px;
}

@media (max-width: 760px) {
  .template-view {
    padding: 16px;
  }
}
</style>
