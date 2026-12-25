<template>
  <el-dialog
    :model-value="visible"
    title="拆分标黄片段"
    width="560px"
    append-to-body
    @update:model-value="$emit('update:visible', $event)"
  >
    <div class="split-dialog-body">
      <div class="split-mode-bar">
        <span class="split-hint">点击字符之间的间隙即可切分，或切换到文本编辑</span>
        <el-segmented v-model="mode" size="small" :options="modeOptions" />
      </div>

      <template v-if="mode === 'visual' && chars.length > 1 && chars.length <= 120">
        <div class="split-char-strip" role="group" aria-label="点击字符间隙拆分">
          <template v-for="(ch, idx) in chars" :key="idx">
            <span class="split-char">{{ ch === ' ' ? '␣' : ch }}</span>
            <button
              v-if="idx < chars.length - 1"
              type="button"
              class="split-gap"
              :class="{ active: breakPoints.has(idx + 1) }"
              :title="breakPoints.has(idx + 1) ? '点击取消此处拆分' : '点击在此处拆分'"
              @click="toggleBreak(idx + 1)"
            >
              <span class="split-gap-line"></span>
            </button>
          </template>
        </div>

        <div class="split-preview-chips">
          <span class="split-preview-label">拆分结果（{{ previewParts.length }} 段）：</span>
          <el-tag
            v-for="(part, i) in previewParts"
            :key="`${i}-${part}`"
            size="small"
            effect="plain"
            type="primary"
          >
            {{ i + 1 }}. {{ part }}
          </el-tag>
        </div>
      </template>

      <template v-else>
        <p class="dialog-tip">用竖线 <code>|</code> 或换行分隔片段，例如：<code>张三|律师</code>。</p>
        <el-input
          :model-value="partsText"
          type="textarea"
          :rows="4"
          placeholder="使用 | 或换行拆分"
          @update:model-value="$emit('update:partsText', $event)"
        />
      </template>
    </div>

    <template #footer>
      <el-button @click="$emit('update:visible', false)">取消</el-button>
      <el-button type="primary" :disabled="previewParts.length < 2" @click="$emit('apply')">
        应用拆分（{{ previewParts.length }} 段）
      </el-button>
    </template>
  </el-dialog>
</template>

<script setup>
import { computed, ref, watch } from 'vue'

const props = defineProps({
  visible: { type: Boolean, default: false },
  sourceText: { type: String, default: '' },
  partsText: { type: String, default: '' },
})

const emit = defineEmits(['update:visible', 'update:partsText', 'apply'])

const mode = ref('visual')
const modeOptions = [
  { label: '点选切分', value: 'visual' },
  { label: '文本编辑', value: 'text' },
]

const chars = computed(() => [...String(props.sourceText || '')])
const breakPoints = ref(new Set())

watch(
  () => [props.visible, props.sourceText],
  ([open]) => {
    if (!open) return
    breakPoints.value = new Set()
    mode.value = chars.value.length > 1 && chars.value.length <= 120 ? 'visual' : 'text'
  },
)

const previewParts = computed(() => {
  if (mode.value === 'text') {
    return String(props.partsText || '')
      .split(/[\n|]/)
      .map((item) => item.trim())
      .filter(Boolean)
  }
  const sorted = Array.from(breakPoints.value).sort((a, b) => a - b)
  const parts = []
  let start = 0
  for (const bp of sorted) {
    const seg = chars.value.slice(start, bp).join('').trim()
    if (seg) parts.push(seg)
    start = bp
  }
  const tail = chars.value.slice(start).join('').trim()
  if (tail) parts.push(tail)
  return parts
})

function toggleBreak(index) {
  const next = new Set(breakPoints.value)
  if (next.has(index)) next.delete(index)
  else next.add(index)
  breakPoints.value = next
  emit('update:partsText', previewParts.value.join('|'))
}
</script>

<style scoped>
.split-dialog-body {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.split-mode-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.split-hint,
.dialog-tip {
  margin: 0;
  font-size: 12px;
  color: var(--docsy-text-muted);
}

.split-char-strip {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  row-gap: 8px;
  padding: 14px 12px;
  border-radius: var(--docsy-radius);
  border: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-subtle);
}

.split-char {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 24px;
  height: 30px;
  padding: 0 4px;
  border-radius: 6px;
  background: var(--docsy-surface-elevated);
  border: 1px solid var(--docsy-border-subtle);
  font-size: 14px;
  color: var(--docsy-text-strong);
  user-select: none;
}

.split-gap {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 14px;
  height: 30px;
  padding: 0;
  border: none;
  background: transparent;
  cursor: pointer;
}

.split-gap-line {
  width: 2px;
  height: 18px;
  border-radius: 2px;
  background: transparent;
  transition: background-color 0.14s, height 0.14s, width 0.14s;
}

.split-gap:hover .split-gap-line {
  background: color-mix(in srgb, var(--docsy-primary) 45%, transparent);
  height: 24px;
}

.split-gap.active .split-gap-line {
  width: 3px;
  height: 28px;
  background: var(--docsy-primary);
}

.split-preview-chips {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.split-preview-label {
  font-size: 12px;
  color: var(--docsy-text-muted);
}
</style>
