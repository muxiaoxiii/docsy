<template>
  <el-dialog
    :model-value="modelValue"
    title="批量配置各文件页眉与页脚"
    width="min(940px, 95vw)"
    append-to-body
    destroy-on-close
    @update:model-value="emit('update:modelValue', $event)"
  >
    <div class="batch-hf-toolbar">
      <el-button size="small" @click="fillWithFilename">全部填入文件名</el-button>
      <el-button size="small" @click="fillWithCaptureMeta">优先填入采集标题/网址</el-button>
      <el-button size="small" @click="showPasteBox = !showPasteBox">
        {{ showPasteBox ? '收起批量粘贴' : '按行批量粘贴页眉/日期/页脚' }}
      </el-button>
      <el-button size="small" text type="danger" @click="resetAllRows">全部恢复跟随全局</el-button>
    </div>
    <div v-if="showPasteBox" class="batch-hf-paste-box">
      <el-input
        v-model="pasteText"
        type="textarea"
        :rows="4"
        placeholder="每行对应下方一个文件，支持单列「页眉标题」或用 | / Tab 分隔多列「页眉标题 | 自定义日期 | 页脚备注」"
      />
      <div class="batch-hf-paste-actions">
        <el-button size="small" type="primary" plain @click="applyPasteLines">按行填充</el-button>
      </div>
    </div>
    <div class="batch-hf-list">
      <div v-for="(row, idx) in rows" :key="row.path" class="batch-hf-row">
        <div class="batch-hf-file">
          <span class="batch-hf-index">{{ idx + 1 }}.</span>
          <span class="batch-hf-name" :title="row.name">{{ row.name }}</span>
          <el-checkbox v-model="row.customized" size="small">独立设置</el-checkbox>
        </div>
        <div class="batch-hf-fields">
          <el-checkbox v-model="row.headerEnabled" size="small" @change="row.customized = true">页眉</el-checkbox>
          <el-input
            v-model="row.headerTitle"
            size="small"
            :disabled="!row.headerEnabled"
            placeholder="页眉标题（支持 {filename}/{title}/{url}）"
            @input="row.customized = true"
          />
          <el-checkbox v-model="row.headerDate" size="small" @change="row.customized = true">日期</el-checkbox>
          <el-checkbox
            v-model="row.headerDatePrefix"
            size="small"
            :disabled="!row.headerDate"
            @change="row.customized = true"
          >
            含前缀
          </el-checkbox>
          <el-input
            v-model="row.customDate"
            size="small"
            :disabled="!row.headerDate"
            placeholder="自定义日期 (如 2026-12-08)"
            style="width: 155px"
            @input="row.customized = true"
          />
        </div>
        <div class="batch-hf-fields batch-hf-footer-fields">
          <el-checkbox v-model="row.footerEnabled" size="small" @change="row.customized = true">页脚</el-checkbox>
          <el-input
            v-model="row.footerText"
            size="small"
            :disabled="!row.footerEnabled"
            placeholder="页脚左侧备注 (可选，填写后页码靠右)"
            @input="row.customized = true"
          />
          <el-select
            v-model="row.footerPageNumberStyle"
            size="small"
            :disabled="!row.footerEnabled"
            style="width: 175px"
            @change="row.customized = true"
          >
            <el-option
              v-for="preset in footerPresetOptions"
              :key="preset.value"
              :label="preset.label"
              :value="preset.value"
            />
          </el-select>
          <el-select
            v-model="row.footerDigitStyle"
            size="small"
            :disabled="!row.footerEnabled"
            style="width: 140px"
            @change="row.customized = true"
          >
            <el-option
              v-for="style in PAGE_NUMBER_STYLES"
              :key="style.value"
              :label="`${style.label}（${style.sample}）`"
              :value="style.value"
            />
          </el-select>
        </div>
      </div>
    </div>
    <template #footer>
      <el-button @click="emit('update:modelValue', false)">取消</el-button>
      <el-button type="primary" @click="emit('apply', rows)">保存并刷新预览</el-button>
    </template>
  </el-dialog>
</template>

<script setup>
import { ref, watch } from 'vue'
import { PAGE_NUMBER_STYLES } from '../../../shared/pdf-tools/composables/pdfPageNumberRules.js'
import { formatCaptureDateOnly } from '../composables/useLongSliceHeaderFooter.js'

const props = defineProps({
  modelValue: { type: Boolean, default: false },
  rows: { type: Array, default: () => [] },
  footerPresetOptions: { type: Array, default: () => [] },
  globalDefaults: { type: Object, required: true },
})

const emit = defineEmits(['update:modelValue', 'apply'])
const showPasteBox = ref(false)
const pasteText = ref('')

watch(
  () => props.modelValue,
  (visible) => {
    if (visible) {
      showPasteBox.value = false
      pasteText.value = ''
    }
  },
)

function fillWithFilename() {
  for (const row of props.rows) {
    row.customized = true
    row.headerEnabled = true
    row.headerTitle = String(row.name || '').replace(/\.[^.]+$/, '')
  }
}

function fillWithCaptureMeta() {
  for (const row of props.rows) {
    const meta = row.captureMeta
    if (!meta) continue
    row.customized = true
    row.headerEnabled = true
    row.headerTitle = meta.title || meta.url || String(row.name || '').replace(/\.[^.]+$/, '')
    if (meta.url && meta.title) {
      row.footerEnabled = true
      row.footerText = meta.url
    }
    const d = formatCaptureDateOnly(meta.capturedAt || meta.captured_at)
    if (d) {
      row.headerDate = true
      row.customDate = d
    }
  }
}

function applyPasteLines(raw = pasteText.value) {
  const lines = String(raw || '').split(/\r?\n/)
  props.rows.forEach((row, index) => {
    if (index >= lines.length || !lines[index].trim()) return
    const sep = lines[index].includes('\t') ? '\t' : lines[index].includes('|') ? '|' : null
    if (!sep) {
      row.customized = true
      row.headerEnabled = true
      row.headerTitle = lines[index].trim()
      return
    }
    const cols = lines[index].split(sep).map((c) => c.trim())
    let changed = false
    if (cols[0]) {
      row.headerEnabled = true
      row.headerTitle = cols[0]
      changed = true
    }
    if (cols[1]) {
      row.headerDate = true
      row.customDate = cols[1]
      changed = true
    }
    if (cols[2]) {
      row.footerEnabled = true
      row.footerText = cols[2]
      changed = true
    }
    if (changed) row.customized = true
  })
  showPasteBox.value = false
}

function resetAllRows() {
  const globalSnap = props.globalDefaults
  for (const row of props.rows) {
    row.customized = false
    row.headerEnabled = globalSnap.headerEnabled
    row.headerTitle = globalSnap.headerTitle
    row.headerDate = globalSnap.headerDate
    row.headerDatePrefix = globalSnap.headerDatePrefix
    row.customDate = globalSnap.customDate
    row.footerEnabled = globalSnap.footerEnabled
    row.footerText = globalSnap.footerText
    row.footerPageNumberStyle = globalSnap.footerPageNumberStyle
    row.footerDigitStyle = globalSnap.footerDigitStyle
  }
}

defineExpose({
  pasteText,
  showPasteBox,
  fillWithFilename,
  fillWithCaptureMeta,
  applyPasteLines,
  resetAllRows,
})
</script>

<style scoped>
.batch-hf-toolbar {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 12px;
}
.batch-hf-paste-box {
  margin-bottom: 12px;
  padding: 10px;
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
}
.batch-hf-paste-actions {
  display: flex;
  justify-content: flex-end;
  margin-top: 8px;
}
.batch-hf-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
  max-height: min(56vh, 460px);
  overflow-y: auto;
}
.batch-hf-row {
  padding: 10px 12px;
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-muted);
  border: 1px solid var(--docsy-border-subtle);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.batch-hf-file {
  display: flex;
  align-items: center;
  gap: 8px;
}
.batch-hf-index {
  font-size: 11.5px;
  font-family: var(--docsy-font-mono);
  color: var(--docsy-text-muted);
}
.batch-hf-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--docsy-text-strong);
}
.batch-hf-fields {
  display: grid;
  grid-template-columns: auto minmax(180px, 1.4fr) auto auto auto;
  gap: 8px;
  align-items: center;
}
.batch-hf-footer-fields {
  grid-template-columns: auto minmax(180px, 1.2fr) auto auto;
}
</style>
