<template>
  <section class="build-workspace" :class="{ 'is-dragging': isDraggingFile }">
    <!-- Empty / Dropzone state when neither Word nor Library Template is active -->
    <div v-if="!hasActiveDocument" class="panel build-drop-panel">
      <WorkspaceEmptyState
        scene="template"
        class="template-empty-state"
        :icon-url="templateIconUrl"
        :title="isDraggingFile ? '松开以导入标黄 Word' : '导入标黄 Word 开始制作模板'"
        description="支持拖放或选择 .docx / .docm / .doc。在 Word 里将需要替换的文字或勾选符号标黄，Docsy 会自动识别为可填写字段。"
      >
        <template #actions>
          <el-button type="primary" :disabled="saving" :loading="scanning" @click="$emit('select-source-docx')">
            选择 Word 文档
          </el-button>
        </template>
      </WorkspaceEmptyState>
    </div>

    <!-- Active Build Workbench -->
    <template v-else>
      <!-- Compact top bar: Source or Library Edit Banner + Template Name + Actions -->
      <div class="build-topbar" :class="{ 'is-editing-library': Boolean(editingLibraryTemplatePath) }">
        <div class="topbar-left">
          <span v-if="editingLibraryTemplatePath" class="mode-pill is-library">编辑库模板</span>
          <span v-else class="mode-pill is-source">Word 源文件</span>

          <el-input
            :model-value="templateName"
            class="template-name-input"
            size="small"
            placeholder="输入模板名称"
            @update:model-value="$emit('update:templateName', $event)"
          />

          <span class="topbar-meta" :title="sourceDocx || editingLibraryTemplatePath">
            <template v-if="editingLibraryTemplatePath">
              共 {{ configuredFieldCount }} 个字段
            </template>
            <template v-else>
              {{ sourceFileName }} · {{ marks.length }} 处标黄<template v-if="checkboxLikeCount">（含 {{ checkboxLikeCount }} 处勾选）</template>
            </template>
          </span>
        </div>

        <div class="topbar-right">
          <el-button
            v-if="allReferenceSuggestions().length"
            size="small"
            type="warning"
            plain
            @click="$emit('apply-all-reference-suggestions')"
          >
            处理 {{ allReferenceSuggestions().length }} 处重复文本
          </el-button>
          <el-button size="small" :disabled="!undoStack.length" title="撤销 (⌘/Ctrl+Z)" @click="$emit('undo-last-action')">
            撤销<template v-if="undoStack.length"> ({{ undoStack.length }})</template>
          </el-button>
          <el-button
            v-if="!editingLibraryTemplatePath"
            size="small"
            :disabled="saving"
            :loading="scanning"
            @click="$emit('select-source-docx')"
          >
            更换 Word
          </el-button>
          <el-button
            v-else
            size="small"
            text
            :disabled="saving"
            @click="$emit('exit-library-edit')"
          >
            退出编辑
          </el-button>
          <el-button
            v-if="editingLibraryTemplatePath"
            size="small"
            :disabled="!fieldRows.length"
            :loading="saving"
            @click="$emit('save-template', false)"
          >
            另存为
          </el-button>
          <el-button
            size="small"
            type="primary"
            :disabled="!fieldRows.length"
            :loading="saving"
            @click="$emit('save-template', Boolean(editingLibraryTemplatePath))"
          >
            {{ editingLibraryTemplatePath ? '覆盖保存' : '保存模板' }}
          </el-button>
        </div>
      </div>

      <!-- Compact collapsible Output Filename strip -->
      <div class="filename-strip">
        <span class="filename-strip-label">
          输出文件名
          <el-tooltip content="点击色块删除，中间可直接输入 [[字段名]] 或 [日期]，右侧一键插入。" placement="right">
            <el-icon class="help-icon"><QuestionFilled /></el-icon>
          </el-tooltip>
        </span>
        <div class="filename-strip-control">
          <FilenameTokenInput
            :model-value="filenameTokens"
            :available-fields="filenameAvailableFields"
            :sample-values="filenameSampleValues"
            :template-name="templateName"
            @update:model-value="$emit('update:filenameTokens', $event)"
          />
        </div>
      </div>

      <!-- Main Side-by-Side Split Workbench -->
      <div class="build-split-workbench">
        <!-- Left: Live Document Preview with click-to-focus & floating selection bar -->
        <BuildPreviewPane
          ref="previewPaneRef"
          :document-text="documentText"
          :template-preview="templatePreview"
          :preview-sample-fields="previewSampleFields"
          :preview-sample-values="previewSampleValues"
          :source-preview-selection-payload="sourcePreviewSelectionPayload"
          :preview-focused-row-id="previewFocusedRowId"
          @remember-source-preview-selection="$emit('remember-source-preview-selection')"
          @focus-preview-row="handleFocusRow"
          @trigger-preview-selection-add="$emit('trigger-preview-selection-add', $event)"
          @set-preview-sample-value="(name, val) => $emit('set-preview-sample-value', name, val)"
        />

        <!-- Right: Streamlined Field Table -->
        <div class="build-table-pane">
          <div class="table-pane-header">
            <div class="table-pane-summary">
              <strong>{{ configuredFieldCount }} 个字段</strong>
              <span>{{ requiredBuildFieldCount }} 必填 · {{ specialFieldCount }} 特殊</span>
            </div>
            <div class="table-pane-tools">
              <el-input
                v-model="tableSearch"
                size="small"
                clearable
                placeholder="筛选原文或字段名"
                class="table-filter-input"
              />
              <el-popover placement="bottom-end" trigger="hover" width="380">
                <template #reference>
                  <el-button size="small" text>
                    <el-icon><QuestionFilled /></el-icon> 规则说明
                  </el-button>
                </template>
                <div class="field-rules">
                  <div v-for="item in typeHelpItems" :key="item.value" class="type-help-item">
                    <strong>{{ item.label }}</strong>
                    <span>{{ item.description }}</span>
                  </div>
                </div>
              </el-popover>
            </div>
          </div>

          <!-- Batch selection action bar -->
          <div v-if="selectedRows.length" class="selection-tools">
            <span class="selection-count">已选 {{ selectedRows.length }} 项</span>
            <el-input
              :model-value="groupName"
              class="group-input"
              size="small"
              placeholder="合并后字段名"
              @update:model-value="$emit('update:groupName', $event)"
            />
            <el-select
              :model-value="groupType"
              class="type-input"
              size="small"
              @update:model-value="$emit('update:groupType', $event)"
            >
              <el-option label="文本" value="text" />
              <el-option label="多行文本" value="textarea" />
              <el-option label="日期" value="date" />
              <el-option label="下拉选择" value="select" />
              <el-option label="引用" value="reference" />
              <el-option label="互斥勾选组" value="radio_group" />
              <el-option label="多选勾选组" value="checkbox_group" />
            </el-select>
            <el-button size="small" type="primary" @click="$emit('group-selected-rows')">合并</el-button>
            <el-button size="small" @click="$emit('set-selected-rows-usage', 'prefix')">前缀</el-button>
            <el-button size="small" @click="$emit('set-selected-rows-usage', 'suffix')">后缀</el-button>
            <el-button size="small" @click="$emit('set-selected-rows-usage', 'ignore')">保留原文</el-button>
            <el-button size="small" type="danger" plain @click="$emit('set-selected-rows-usage', 'delete_text')">
              删除文本
            </el-button>
            <el-button size="small" text @click="$emit('clear-selected-rows')">取消</el-button>
          </div>

          <div class="table-scroll-body">
            <el-table
              ref="fieldTableRef"
              :data="visibleTableRows"
              size="small"
              height="100%"
              highlight-current-row
              row-key="rowId"
              :row-class-name="buildFieldRowClassName"
              @row-click="handleRowClick"
              @selection-change="
                $emit(
                  'selection-change',
                  $event.filter((row) => !row.displayOnly),
                )
              "
            >
              <el-table-column type="selection" width="36" :selectable="(row) => !row.displayOnly" />

              <el-table-column label="标黄原文" min-width="150" show-overflow-tooltip>
                <template #default="{ row }">
                  <div class="mark-cell" :class="{ 'structure-mark': rowUsage(row) !== 'field' }">
                    <span v-if="isPartyChildRow(row)" class="party-item-arrow">→</span>
                    <span v-else-if="rowUsage(row) === 'prefix'" class="relation-arrow">↳</span>
                    <span v-else-if="rowUsage(row) === 'suffix'" class="relation-arrow">↰</span>
                    <span class="mark-text">{{ displayMarkText(row) }}</span>
                    <span v-if="row.optionLabel && isMarkerType(row.type)" class="option-preview">
                      {{ row.optionLabel }}
                    </span>
                  </div>
                </template>
              </el-table-column>

              <el-table-column label="字段名" min-width="160">
                <template #default="{ row }">
                  <div v-if="row.virtualPartyGroup" class="field-cell">
                    <strong>{{ row.name }}</strong>
                    <span class="field-sub">多项字段 · 共 {{ row.partyItemCount }} 项</span>
                  </div>
                  <div v-else-if="rowUsage(row) === 'ignore'" class="muted">保留原文（仅去黄）</div>
                  <div v-else-if="rowUsage(row) === 'delete_text'" class="deleted-label">保存时删除此文字</div>
                  <div v-else-if="rowUsage(row) === 'prefix' || rowUsage(row) === 'suffix'" class="field-cell">
                    <el-input
                      v-model="row.text"
                      size="small"
                      :placeholder="rowUsage(row) === 'prefix' ? '前缀文字' : '后缀文字'"
                      @click.stop
                    />
                    <span class="field-sub">{{ relationSummary(row) }}</span>
                  </div>
                  <div v-else class="field-cell">
                    <el-input
                      v-model="row.name"
                      size="small"
                      placeholder="字段名"
                      @click.stop
                      @input="onNameInput(row)"
                    />
                    <div class="field-badges">
                      <el-tag v-if="row.multiple" size="small" type="success" effect="plain">多项</el-tag>
                      <el-tag v-if="row.type === 'reference'" size="small" type="warning" effect="plain">
                        引用 {{ referenceSourceLabel(row) || '动态' }}
                      </el-tag>
                      <el-tag v-else-if="isGroupedField(row)" size="small" type="info" effect="plain">同步</el-tag>
                      <el-button
                        v-if="!row.displayOnly && row.type !== 'reference' && referenceSuggestion(row)"
                        size="small"
                        type="primary"
                        link
                        @click.stop="$emit('apply-reference-suggestion', row)"
                      >
                        改为引用
                      </el-button>
                    </div>
                  </div>
                </template>
              </el-table-column>

              <el-table-column label="类型" width="142">
                <template #default="{ row }">
                  <span v-if="row.virtualPartyGroup" class="muted">多项字段</span>
                  <span v-else-if="isConnectorRow(row)" class="muted">连接符</span>
                  <div v-else class="type-cell-stack" @click.stop>
                    <el-select
                      :model-value="typeGroupOf(row.type)"
                      size="small"
                      @update:model-value="(group) => onTypeGroupChange(row, group)"
                    >
                      <el-option v-for="item in typeGroupOptions" :key="item.value" :label="item.label" :value="item.value" />
                    </el-select>
                    <el-select
                      v-if="typeGroupSubOptions(row.type)"
                      :model-value="row.type"
                      size="small"
                      @update:model-value="(type) => $emit('row-type-change', row, type)"
                    >
                      <el-option
                        v-for="sub in typeGroupSubOptions(row.type)"
                        :key="sub.value"
                        :label="sub.label"
                        :value="sub.value"
                      />
                    </el-select>
                  </div>
                </template>
              </el-table-column>

              <el-table-column label="必填" width="48" align="center">
                <template #default="{ row }">
                  <el-checkbox
                    v-if="!row.displayOnly && rowUsage(row) === 'field' && !isMarkerType(row.type)"
                    v-model="row.required"
                    @click.stop
                  />
                  <span v-else class="muted">-</span>
                </template>
              </el-table-column>

              <el-table-column label="操作" width="128" align="right">
                <template #default="{ row }">
                  <div v-if="!row.displayOnly" class="row-quick-ops" @click.stop>
                    <el-button
                      v-if="rowUsage(row) === 'field' && !isMarkerType(row.type)"
                      size="small"
                      link
                      type="primary"
                      @click="$emit('open-split-dialog', row)"
                    >
                      拆分
                    </el-button>
                    <el-button
                      size="small"
                      link
                      :type="rowUsage(row) === 'ignore' ? 'success' : 'info'"
                      :title="rowUsage(row) === 'ignore' ? '恢复为文本字段' : '保留原文（仅清除标黄）'"
                      @click="$emit('row-type-change', row, rowUsage(row) === 'ignore' ? 'text' : 'ignore')"
                    >
                      {{ rowUsage(row) === 'ignore' ? '恢复' : '忽略' }}
                    </el-button>
                    <el-button size="small" link @click="openInspector(row)">详情</el-button>
                  </div>
                </template>
              </el-table-column>
            </el-table>
          </div>
        </div>
      </div>
    </template>

    <!-- Slide-over Field Inspector Drawer -->
    <BuildFieldInspectorDrawer
      :row="inspectedRow"
      :relation-summary="inspectedRow ? relationSummary(inspectedRow) : ''"
      :field-name-options="fieldNameOptions"
      :marker-row-options="markerRowOptions"
      :marker-group-members="inspectedRow ? markerGroupMembers(inspectedRow) : []"
      :reference-source-options="inspectedRow ? referenceSourceOptions(inspectedRow) : []"
      @close="inspectedRowId = ''"
      @update-row-prop="updateRowProp"
      @name-input="onNameInput"
      @structure-target-name-change="$emit('structure-target-name-change', $event)"
      @sync-reference-source-from-key="$emit('sync-reference-source-from-key', $event)"
      @sync-marker-symbols="$emit('sync-marker-symbols', $event)"
      @apply-marker-group-members="(row, members) => $emit('apply-marker-group-members', row, members)"
      @add-select-option="$emit('add-select-option', $event)"
      @sync-group-rules="syncGroupRules"
    />
  </section>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { QuestionFilled } from '@element-plus/icons-vue'
import { fileName } from '../../../core/filePath.js'
import { useWindowFileDrop } from '../../../core/composables/useWindowFileDrop.js'
import FilenameTokenInput from '../../../shared/components/FilenameTokenInput.vue'
import WorkspaceEmptyState from '../../../shared/components/WorkspaceEmptyState.vue'
import templateIconUrl from '../../../assets/icons/template.svg?url'
import BuildPreviewPane from './BuildPreviewPane.vue'
import BuildFieldInspectorDrawer from './BuildFieldInspectorDrawer.vue'
import {
  allReferenceSuggestions as allReferenceSuggestionsFn,
  buildFieldGroupMeta,
  buildFieldTableRows,
  buildPreviewSampleFields,
  displayMarkText,
  FIELD_TYPE_GROUPS,
  fieldNameOptions as fieldNameOptionsFn,
  fieldRowClassName as fieldRowClassNameFn,
  isConnectorRow,
  isGroupedField as isGroupedFieldFn,
  isMarkerType,
  markerGroupMembers as markerGroupMembersFn,
  markerRowOptions as markerRowOptionsFn,
  referenceSourceLabel,
  referenceSourceOptions as referenceSourceOptionsFn,
  referenceSuggestion as referenceSuggestionFn,
  relationSummary as relationSummaryFn,
  rowUsage,
  typeActualOf,
  typeGroupOf,
  typeGroupSubOptions,
  typeHelpItems,
} from '../composables/fieldRowUtils.js'

const props = defineProps({
  sourceDocx: { type: String, default: '' },
  scanning: { type: Boolean, default: false },
  marks: { type: Array, default: () => [] },
  documentText: { type: String, default: '' },
  templateName: { type: String, default: '' },
  fieldRows: { type: Array, default: () => [] },
  selectedRows: { type: Array, default: () => [] },
  saving: { type: Boolean, default: false },
  showDocumentText: { type: Boolean, default: false },
  showTemplatePreview: { type: Boolean, default: false },
  groupName: { type: String, default: '' },
  groupLabel: { type: String, default: '' },
  groupType: { type: String, default: 'text' },
  undoStack: { type: Array, default: () => [] },
  previewSampleValues: { type: Object, default: () => ({}) },
  sourcePreviewSelectionPayload: { type: Object, default: null },
  previewFocusedRowId: { type: String, default: '' },
  templatePreview: { type: Object, default: () => ({ original: [], rendered: [] }) },
  editingLibraryTemplatePath: { type: String, default: '' },
  filenameTokens: { type: Array, default: () => [] },
  filenameSampleValues: { type: Object, default: () => ({}) },
})

const emit = defineEmits([
  'select-source-docx',
  'exit-library-edit',
  'update:templateName',
  'update:groupName',
  'update:groupLabel',
  'update:groupType',
  'update:showDocumentText',
  'update:showTemplatePreview',
  'group-selected-rows',
  'set-selected-rows-usage',
  'clear-selected-rows',
  'selection-change',
  'field-table-wheel',
  'open-split-dialog',
  'row-type-change',
  'field-name-input',
  'structure-target-name-change',
  'apply-reference-suggestion',
  'apply-all-reference-suggestions',
  'sync-reference-source-from-key',
  'sync-marker-symbols',
  'apply-marker-group-members',
  'add-select-option',
  'undo-last-action',
  'save-template',
  'update:filenameTokens',
  'remember-source-preview-selection',
  'focus-preview-row',
  'trigger-preview-selection-add',
  'set-preview-sample-value',
])

const fieldTableRef = ref(null)
const previewPaneRef = ref(null)
const tableSearch = ref('')
const inspectedRowId = ref('')
const isDraggingFile = ref(false)

const sourcePreviewRef = computed(() => previewPaneRef.value?.sourcePreviewRef || null)
const documentPreviewRef = computed(() => previewPaneRef.value?.documentPreviewRef || null)

const hasActiveDocument = computed(
  () => Boolean(props.sourceDocx || props.editingLibraryTemplatePath || props.fieldRows.length || props.documentText),
)
const sourceFileName = computed(() => fileName(props.sourceDocx))

const typeGroupOptions = FIELD_TYPE_GROUPS
const checkboxLikeCount = computed(() => props.marks.filter((mark) => mark.checkboxLike).length)
const configuredBuildRows = computed(() =>
  props.fieldRows.filter((row) => rowUsage(row) === 'field' && !row.displayOnly),
)
const configuredFieldCount = computed(() => new Set(configuredBuildRows.value.map((row) => row.name || row.rowId)).size)
const requiredBuildFieldCount = computed(() => configuredBuildRows.value.filter((row) => row.required).length)
const specialFieldCount = computed(
  () => configuredBuildRows.value.filter((row) => !['text', 'textarea'].includes(row.type)).length,
)

const filenameAvailableFields = computed(() => {
  const seen = new Set()
  return props.fieldRows
    .filter(
      (row) => row.name?.trim() && rowUsage(row) === 'field' && !seen.has(row.name.trim()) && seen.add(row.name.trim()),
    )
    .map((row) => ({ name: row.name.trim(), label: row.label || row.name.trim() }))
})

const fieldGroupMeta = computed(() => buildFieldGroupMeta(props.fieldRows))
const fieldTableRows = computed(() => buildFieldTableRows(props.fieldRows))
const visibleTableRows = computed(() => {
  const q = tableSearch.value.trim().toLowerCase()
  if (!q) return fieldTableRows.value
  return fieldTableRows.value.filter(
    (row) =>
      (row.text || '').toLowerCase().includes(q) ||
      (row.name || '').toLowerCase().includes(q) ||
      (row.label || '').toLowerCase().includes(q),
  )
})

const previewSampleFields = computed(() => buildPreviewSampleFields(props.fieldRows))
const fieldNameOptions = computed(() => fieldNameOptionsFn(props.fieldRows))
const markerRowOptions = computed(() => markerRowOptionsFn(props.fieldRows))

const inspectedRow = computed(() => {
  if (!inspectedRowId.value) return null
  return props.fieldRows.find((row) => row.rowId === inspectedRowId.value) || null
})

function isPartyChildRow(row) {
  return Boolean(fieldGroupMeta.value.get(row.rowId)?.partyGroupChild)
}

function openInspector(row) {
  inspectedRowId.value = row.rowId
  emit('focus-preview-row', row)
}

function handleFocusRow(row) {
  emit('focus-preview-row', row)
}

function handleRowClick(row) {
  if (!row.displayOnly) emit('focus-preview-row', row)
}

function onTypeGroupChange(row, group) {
  emit('row-type-change', row, typeActualOf(group, null))
}

function onNameInput(row) {
  if (row) row._nameManuallySet = true
  emit('field-name-input', row)
}

function updateRowProp(row, key, value) {
  if (!row || !key) return
  row[key] = value
}

function syncGroupRules(source) {
  const group = String(source?.groupName || '').trim()
  if (!group) return
  for (const row of props.fieldRows) {
    if (row === source || rowUsage(row) !== 'field' || String(row.groupName || '').trim() !== group) continue
    row.multiple = Boolean(source.multiple)
    row.itemSeparator = source.itemSeparator || ''
    row.repeatPrefix = Boolean(source.repeatPrefix)
    row.repeatSuffix = Boolean(source.repeatSuffix)
  }
}

function relationSummary(row) {
  return relationSummaryFn(row, props.fieldRows)
}
function isGroupedField(row) {
  return isGroupedFieldFn(row, props.fieldRows)
}
function referenceSuggestion(row) {
  return referenceSuggestionFn(row, props.fieldRows)
}
function referenceSourceOptions(row) {
  return referenceSourceOptionsFn(row, props.fieldRows)
}
function markerGroupMembers(row) {
  return markerGroupMembersFn(row, props.fieldRows)
}
function allReferenceSuggestions() {
  return allReferenceSuggestionsFn(props.fieldRows)
}
function buildFieldRowClassName(params) {
  const base = fieldRowClassNameFn(params, props.fieldRows)
  const focused = params.row?.rowId === props.previewFocusedRowId ? ' is-preview-focused' : ''
  return `${base}${focused}`
}

// Native drag-and-drop for .docx / .docm / .doc
useWindowFileDrop({
  onEnter: () => {
    isDraggingFile.value = true
  },
  onLeave: () => {
    isDraggingFile.value = false
  },
  onDrop: (paths) => {
    isDraggingFile.value = false
    const wordFile = (paths || []).find((p) => /\.(docx|docm|doc)$/i.test(String(p || '')))
    if (wordFile) {
      emit('select-source-docx', wordFile)
    }
  },
})

// Keyboard shortcuts: Cmd/Ctrl+Z (undo) and Cmd/Ctrl+S (save)
function handleKeydown(event) {
  if (!(event.metaKey || event.ctrlKey)) return
  const tag = event.target?.tagName
  const isEditingInput = tag === 'INPUT' || tag === 'TEXTAREA' || event.target?.isContentEditable
  if (event.key.toLowerCase() === 's' && hasActiveDocument.value && props.fieldRows.length) {
    event.preventDefault()
    emit('save-template', Boolean(props.editingLibraryTemplatePath))
  } else if (event.key.toLowerCase() === 'z' && !event.shiftKey && !isEditingInput && props.undoStack.length) {
    event.preventDefault()
    emit('undo-last-action')
  }
}

onMounted(() => window.addEventListener('keydown', handleKeydown))
onBeforeUnmount(() => window.removeEventListener('keydown', handleKeydown))

defineExpose({
  fieldTableRef,
  sourcePreviewRef,
  documentPreviewRef,
})
</script>

<style scoped>
.build-workspace {
  display: flex;
  flex-direction: column;
  gap: 10px;
  height: 100%;
  min-height: 0;
  padding-top: 6px;
}

.build-workspace.is-dragging .build-drop-panel {
  border-color: var(--docsy-primary);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--docsy-primary) 16%, transparent);
}

.panel {
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
}

.build-drop-panel {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
}

.build-topbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 10px 14px;
  border-radius: var(--docsy-radius);
  border: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-elevated);
}

.build-topbar.is-editing-library {
  border-color: color-mix(in srgb, var(--docsy-warning) 45%, transparent);
  background: color-mix(in srgb, var(--docsy-warning) 7%, var(--docsy-surface-elevated));
}

.topbar-left,
.topbar-right {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.topbar-right :deep(.el-button + .el-button) {
  margin-left: 0;
}

.mode-pill {
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
}

.mode-pill.is-source {
  background: color-mix(in srgb, var(--docsy-primary) 12%, transparent);
  color: var(--docsy-primary);
}

.mode-pill.is-library {
  background: color-mix(in srgb, var(--docsy-warning) 18%, transparent);
  color: var(--docsy-warning);
}

.template-name-input {
  width: 210px;
}

.topbar-meta {
  font-size: 12px;
  color: var(--docsy-text-muted);
  max-width: 300px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.filename-strip {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 4px 12px;
  border-radius: var(--docsy-radius);
  border: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-elevated);
}

.filename-strip-label {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 12px;
  font-weight: 600;
  color: var(--docsy-text-strong);
  white-space: nowrap;
}

.filename-strip-control {
  flex: 1;
  min-width: 0;
}

.help-icon {
  font-size: 13px;
  color: var(--docsy-text-muted);
  cursor: pointer;
}

.build-split-workbench {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(340px, 43%) minmax(460px, 57%);
  gap: 12px;
}

.build-table-pane {
  display: flex;
  flex-direction: column;
  min-height: 0;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
  overflow: hidden;
}

.table-pane-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 10px 14px;
  border-bottom: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-subtle);
}

.table-pane-summary {
  display: flex;
  align-items: baseline;
  gap: 8px;
}

.table-pane-summary strong {
  font-size: 13px;
  color: var(--docsy-text-strong);
}

.table-pane-summary span {
  font-size: 12px;
  color: var(--docsy-text-muted);
}

.table-pane-tools {
  display: flex;
  align-items: center;
  gap: 8px;
}

.table-filter-input {
  width: 170px;
}

.selection-tools {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  padding: 8px 12px;
  background: color-mix(in srgb, var(--docsy-primary) 7%, var(--docsy-surface-elevated));
  border-bottom: 1px solid var(--docsy-border-subtle);
}

.selection-tools :deep(.el-button + .el-button) {
  margin-left: 0;
}

.selection-count {
  font-size: 12px;
  font-weight: 600;
  color: var(--docsy-primary);
}

.group-input {
  width: 120px;
}

.type-input {
  width: 112px;
}

.table-scroll-body {
  flex: 1;
  min-height: 0;
}

.mark-cell {
  display: flex;
  align-items: center;
  gap: 4px;
  min-width: 0;
}

.mark-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.option-preview {
  font-size: 11px;
  color: var(--docsy-text-muted);
}

.party-item-arrow,
.relation-arrow {
  color: var(--docsy-primary);
  font-weight: 700;
}

.field-cell {
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.field-sub {
  font-size: 11px;
  color: var(--docsy-text-muted);
}

.field-badges {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
}

.type-cell-stack {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.row-quick-ops {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.row-quick-ops :deep(.el-button + .el-button) {
  margin-left: 0;
}

.muted {
  color: var(--docsy-text-muted);
  font-size: 12px;
}

.deleted-label {
  color: var(--docsy-danger);
  font-size: 12px;
  text-decoration: line-through;
}

.field-rules {
  display: flex;
  flex-direction: column;
  gap: 8px;
  font-size: 12px;
}

.type-help-item {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

:deep(.is-preview-focused td) {
  background: color-mix(in srgb, var(--docsy-primary) 9%, transparent) !important;
}

:deep(.ignored-field-row) {
  opacity: 0.62;
}

:deep(.delete-field-row td) {
  background: color-mix(in srgb, var(--docsy-danger) 5%, transparent);
}

@media (max-width: 1020px) {
  .build-split-workbench {
    grid-template-columns: 1fr;
    overflow-y: auto;
  }
}
</style>
