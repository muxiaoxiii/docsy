<template>
  <div class="rule-block existing-hf-block" :class="{ 'is-compact': compact }">
    <div class="block-title-row">
      <div class="block-title">原页眉页脚</div>
      <div class="block-actions">
        <el-button size="small" plain :disabled="busy" @click="emit('keep-all')">一键保留</el-button>
        <el-button size="small" plain :disabled="busy" @click="emit('ignore-all')">一键忽略</el-button>
        <el-button size="small" plain :disabled="busy || !hasDetected" @click="emit('mark-remove')">标记删除</el-button>
        <el-button
          size="small"
          class="stable-action-button"
          type="danger"
          plain
          :disabled="busy"
          :aria-busy="quickCleanupRunning"
          @click="emit('immediate-delete')"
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
          :disabled="busy"
          :aria-busy="deepDetecting"
          @click="emit('deep-detect')"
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
        :disabled="busy || !headerCount"
        @click="emit('open-elements', 'header')"
      >
        <span>原页眉</span>
        <strong>{{ headerCount }}</strong>
      </button>
      <button
        type="button"
        class="summary-pill"
        :disabled="busy || !footerCount"
        @click="emit('open-elements', 'footerText')"
      >
        <span>原页脚</span>
        <strong>{{ footerCount }}</strong>
      </button>
      <button
        type="button"
        class="summary-pill"
        :disabled="busy || !pageNumberCount"
        @click="emit('open-elements', 'pageNumber')"
      >
        <span>原页码</span>
        <strong>{{ pageNumberCount }}</strong>
      </button>
      <button
        v-if="removalCount"
        type="button"
        class="summary-pill warning active"
        :disabled="busy"
        @click="emit('open-elements', 'delete')"
      >
        <span>待删除</span>
        <strong>{{ removalCount }}</strong>
      </button>
      <button
        v-if="editCount"
        type="button"
        class="summary-pill active"
        :disabled="busy"
        @click="emit('open-elements', 'edit')"
      >
        <span>待编辑</span>
        <strong>{{ editCount }}</strong>
      </button>
    </div>
  </div>
</template>

<script setup>
defineProps({
  busy: { type: Boolean, default: false },
  quickCleanupRunning: { type: Boolean, default: false },
  deepDetecting: { type: Boolean, default: false },
  hasDetected: { type: Boolean, default: false },
  headerCount: { type: Number, default: 0 },
  footerCount: { type: Number, default: 0 },
  pageNumberCount: { type: Number, default: 0 },
  removalCount: { type: Number, default: 0 },
  editCount: { type: Number, default: 0 },
  compact: { type: Boolean, default: false },
})

const emit = defineEmits([
  'keep-all',
  'ignore-all',
  'mark-remove',
  'immediate-delete',
  'deep-detect',
  'open-elements',
])
</script>

<style scoped>
.existing-hf-block .block-title-row {
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr);
  align-items: center;
  gap: 14px;
}

.existing-hf-block.is-compact .block-title-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.existing-hf-block .block-title {
  white-space: nowrap;
  font-size: 13px;
  font-weight: 700;
  color: var(--docsy-text-strong);
}

.existing-hf-block .block-actions {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  gap: 7px;
  min-width: 0;
}

.existing-hf-block.is-compact .block-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.existing-hf-block .block-actions :deep(.el-button) {
  min-width: 0;
  margin-left: 0;
  padding-inline: 7px;
  white-space: nowrap;
}

.existing-hf-block.is-compact .block-actions :deep(.el-button) {
  padding-inline: 8px;
}

.hint {
  margin: 4px 0 0;
  color: var(--docsy-text-muted);
  font-size: 12px;
  line-height: 1.5;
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

.summary-pill.active {
  border-color: var(--el-color-warning-light-3);
  background: var(--docsy-accent-soft);
}

.summary-pill.warning.active strong {
  color: var(--el-color-danger);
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

@media (max-width: 1120px) {
  .existing-hf-block .block-title-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .existing-hf-block .block-actions {
    display: flex;
    flex-wrap: wrap;
  }
}
</style>
