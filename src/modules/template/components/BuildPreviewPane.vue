<template>
  <aside class="build-preview-pane">
    <div class="preview-pane-header">
      <div class="preview-pane-title">
        <strong>文档对照预览</strong>
        <span>点击高亮可定位右侧字段；划选正文可新增标记</span>
      </div>
      <el-segmented v-model="viewMode" size="small" :options="viewModeOptions" />
    </div>

    <!-- Explicit floating/sticky action bar when user selects text in preview -->
    <div v-if="sourcePreviewSelectionPayload?.text" class="selection-action-bar">
      <div class="selection-snippet">
        <span class="selection-badge">已选中</span>
        <strong :title="sourcePreviewSelectionPayload.text">{{ truncatedSelection }}</strong>
      </div>
      <div class="selection-quick-actions">
        <el-button
          size="small"
          type="primary"
          @pointerdown.capture="$emit('remember-source-preview-selection')"
          @mousedown.capture.prevent="$emit('remember-source-preview-selection')"
          @click.prevent.stop="$emit('trigger-preview-selection-add', 'text')"
        >
          设为字段
        </el-button>
        <el-button
          size="small"
          @pointerdown.capture="$emit('remember-source-preview-selection')"
          @mousedown.capture.prevent="$emit('remember-source-preview-selection')"
          @click.prevent.stop="$emit('trigger-preview-selection-add', 'prefix')"
        >
          设为前缀
        </el-button>
        <el-button
          size="small"
          @pointerdown.capture="$emit('remember-source-preview-selection')"
          @mousedown.capture.prevent="$emit('remember-source-preview-selection')"
          @click.prevent.stop="$emit('trigger-preview-selection-add', 'suffix')"
        >
          设为后缀
        </el-button>
        <el-button
          size="small"
          type="danger"
          plain
          @pointerdown.capture="$emit('remember-source-preview-selection')"
          @mousedown.capture.prevent="$emit('remember-source-preview-selection')"
          @click.prevent.stop="$emit('trigger-preview-selection-add', 'delete_text')"
        >
          删除文字
        </el-button>
        <el-dropdown trigger="click" @command="(type) => $emit('trigger-preview-selection-add', type)">
          <el-button
            size="small"
            text
            @pointerdown.capture="$emit('remember-source-preview-selection')"
            @mousedown.capture.prevent="$emit('remember-source-preview-selection')"
          >
            更多 ▾
          </el-button>
          <template #dropdown>
            <el-dropdown-menu>
              <el-dropdown-item command="textarea">设为多行文本</el-dropdown-item>
              <el-dropdown-item command="date">设为日期</el-dropdown-item>
              <el-dropdown-item command="select">设为下拉选择</el-dropdown-item>
              <el-dropdown-item command="reference">设为引用</el-dropdown-item>
              <el-dropdown-item command="checkbox">设为单个勾选</el-dropdown-item>
              <el-dropdown-item command="radio_group">设为互斥勾选组</el-dropdown-item>
              <el-dropdown-item command="checkbox_group">设为多选勾选组</el-dropdown-item>
            </el-dropdown-menu>
          </template>
        </el-dropdown>
      </div>
    </div>

    <div class="preview-pane-body">
      <div
        v-show="viewMode === 'original'"
        ref="sourcePreviewRef"
        class="paper-surface source-preview-text"
        @mouseup="$emit('remember-source-preview-selection')"
        @keyup="$emit('remember-source-preview-selection')"
      >
        <template v-if="templatePreview.original.length">
          <template v-for="segment in templatePreview.original" :key="segment.id">
            <span
              v-if="segment.row"
              class="preview-token"
              :class="[
                previewTokenClass(segment.row),
                previewFormatClass(segment),
                { 'is-focused': segment.row.rowId === previewFocusedRowId },
              ]"
              :data-row-id="segment.row.rowId"
              :data-run-id="segment.runId"
              :data-start="segment.start"
              :data-end="segment.end"
              @click="$emit('focus-preview-row', segment.row)"
            >
              {{ segment.text }}
            </span>
            <span
              v-else
              class="source-run"
              :class="previewFormatClass(segment)"
              :data-run-id="segment.runId"
              :data-start="segment.start"
              :data-end="segment.end"
              >{{ segment.text }}</span
            >
          </template>
        </template>
        <p v-else class="preview-empty-hint">暂无可预览的正文内容</p>
      </div>

      <div v-if="viewMode === 'rendered'" class="rendered-pane">
        <div v-if="previewSampleFields.length" class="preview-sample-form">
          <el-input
            v-for="field in previewSampleFields.slice(0, 8)"
            :key="field.name"
            :model-value="previewSampleValues[field.name] || ''"
            size="small"
            clearable
            :placeholder="`试填 ${fillFieldLabel(field)}`"
            @input="(value) => $emit('set-preview-sample-value', field.name, value)"
            @clear="$emit('set-preview-sample-value', field.name, '')"
          >
            <template #prepend>{{ fillFieldLabel(field) }}</template>
          </el-input>
        </div>
        <div class="paper-surface">
          <template v-for="segment in templatePreview.rendered" :key="segment.id">
            <button
              v-if="segment.row"
              class="preview-token"
              :class="[
                previewTokenClass(segment.row, segment),
                previewFormatClass(segment),
                { 'is-focused': segment.row.rowId === previewFocusedRowId },
              ]"
              type="button"
              @click="$emit('focus-preview-row', segment.row)"
            >
              {{ segment.text }}
            </button>
            <span v-else :class="previewFormatClass(segment)">{{ segment.text }}</span>
          </template>
        </div>
      </div>

      <pre
        v-show="viewMode === 'plain'"
        ref="documentPreviewRef"
        class="paper-surface plain-text-surface"
        @mouseup="$emit('remember-source-preview-selection')"
        @keyup="$emit('remember-source-preview-selection')"
        >{{ documentText || '暂无全文内容' }}</pre
      >
    </div>

    <div class="preview-legend-footer">
      <span class="legend-dot preview-text">字段</span>
      <span class="legend-dot preview-date">日期</span>
      <span class="legend-dot preview-reference">引用</span>
      <span class="legend-dot preview-checkbox">勾选</span>
      <span class="legend-dot preview-prefix">前/后缀</span>
      <span class="legend-dot preview-delete-text">删除</span>
      <span class="legend-dot preview-ignore">保留原文</span>
    </div>
  </aside>
</template>

<script setup>
import { computed, nextTick, ref, watch } from 'vue'
import { fillFieldLabel, previewFormatClass, previewTokenClass } from '../composables/fieldRowUtils.js'

const props = defineProps({
  documentText: { type: String, default: '' },
  templatePreview: { type: Object, default: () => ({ original: [], rendered: [] }) },
  previewSampleFields: { type: Array, default: () => [] },
  previewSampleValues: { type: Object, default: () => ({}) },
  sourcePreviewSelectionPayload: { type: Object, default: null },
  previewFocusedRowId: { type: String, default: '' },
})

defineEmits([
  'remember-source-preview-selection',
  'focus-preview-row',
  'trigger-preview-selection-add',
  'set-preview-sample-value',
])

const viewMode = ref('original')
const viewModeOptions = [
  { label: '原文标记', value: 'original' },
  { label: '渲染示意', value: 'rendered' },
  { label: '纯文本', value: 'plain' },
]

const sourcePreviewRef = ref(null)
const documentPreviewRef = ref(null)

const truncatedSelection = computed(() => {
  const txt = String(props.sourcePreviewSelectionPayload?.text || '').trim()
  return txt.length > 26 ? `${txt.slice(0, 26)}…` : txt
})

// Scroll focused token into view whenever previewFocusedRowId changes
watch(
  () => props.previewFocusedRowId,
  async (rowId) => {
    if (!rowId || viewMode.value !== 'original') return
    await nextTick()
    const escaped = window.CSS?.escape ? window.CSS.escape(rowId) : String(rowId).replace(/"/g, '\\"')
    const el = sourcePreviewRef.value?.querySelector(`[data-row-id="${escaped}"]`)
    el?.scrollIntoView?.({ block: 'nearest', behavior: 'smooth' })
  },
)

defineExpose({
  sourcePreviewRef,
  documentPreviewRef,
})
</script>

<style scoped>
.build-preview-pane {
  display: flex;
  flex-direction: column;
  min-height: 0;
  height: 100%;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
  overflow: hidden;
}

.preview-pane-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 10px 14px;
  border-bottom: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-subtle);
}

.preview-pane-title {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.preview-pane-title strong {
  font-size: 13px;
  color: var(--docsy-text-strong);
}

.preview-pane-title span {
  font-size: 11px;
  color: var(--docsy-text-muted);
}

.selection-action-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 12px;
  background: color-mix(in srgb, var(--docsy-primary) 9%, var(--docsy-surface-elevated));
  border-bottom: 1px solid color-mix(in srgb, var(--docsy-primary) 26%, transparent);
}

.selection-snippet {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--docsy-text-strong);
  min-width: 0;
}

.selection-badge {
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--docsy-primary);
  color: #fff;
  font-size: 11px;
  font-weight: 600;
}

.selection-quick-actions {
  display: inline-flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.selection-quick-actions :deep(.el-button + .el-button) {
  margin-left: 0;
}

.preview-pane-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 12px;
  background: var(--docsy-canvas);
}

.rendered-pane {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.preview-sample-form {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
  gap: 6px;
}

.paper-surface {
  margin: 0;
  padding: 20px 22px;
  min-height: 360px;
  border-radius: var(--docsy-radius);
  border: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-preview-paper);
  font-family: 'SimSun', '宋体', 'Songti SC', serif;
  font-size: 13.5px;
  line-height: 1.85;
  color: var(--docsy-text-strong);
  white-space: pre-wrap;
  word-break: break-word;
  user-select: text;
}

.plain-text-surface {
  font-family: inherit;
}

.preview-empty-hint {
  margin: 0;
  color: var(--docsy-text-muted);
  text-align: center;
  padding: 40px 0;
}

.preview-token {
  display: inline;
  padding: 1px 4px;
  margin: 0 1px;
  border-radius: 4px;
  border: none;
  font: inherit;
  cursor: pointer;
  transition: box-shadow 0.14s, outline-color 0.14s;
}

.preview-token.is-focused {
  outline: 2px solid var(--docsy-primary);
  outline-offset: 1px;
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--docsy-primary) 18%, transparent);
}

.preview-text {
  background: color-mix(in srgb, var(--docsy-primary) 15%, transparent);
  color: var(--docsy-primary);
}

.preview-date {
  background: color-mix(in srgb, var(--docsy-success) 16%, transparent);
  color: var(--docsy-success);
}

.preview-reference {
  background: var(--docsy-info-soft);
  color: var(--docsy-info);
}

.preview-checkbox,
.preview-radio,
.preview-checkbox-group {
  background: color-mix(in srgb, var(--docsy-accent) 16%, transparent);
  color: var(--docsy-accent);
}

.preview-prefix,
.preview-suffix {
  background: color-mix(in srgb, var(--docsy-warning) 16%, transparent);
  color: var(--docsy-warning);
}

.preview-delete-text {
  background: color-mix(in srgb, var(--docsy-danger) 14%, transparent);
  color: var(--docsy-danger);
  text-decoration: line-through;
}

.preview-ignore {
  background: var(--docsy-surface-subtle);
  color: var(--docsy-text-muted);
}

.preview-deleted {
  opacity: 0.4;
  text-decoration: line-through;
}

.source-bold {
  font-weight: 700;
}
.source-italic {
  font-style: italic;
}
.source-underline {
  text-decoration: underline;
}

.preview-legend-footer {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding: 8px 14px;
  border-top: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-subtle);
  font-size: 11px;
}

.legend-dot {
  padding: 1px 7px;
  border-radius: 4px;
  font-weight: 500;
}
</style>
