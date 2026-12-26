<template>
  <section class="file-queue-panel" :class="{ 'is-fill': fill, 'is-empty': !items.length }">
    <div v-if="items.length" class="queue-summary">
      <span>{{ items.length }} 个文件</span>
      <ClearFileListButton v-if="clearable" :disabled="busy" @clear="$emit('clear')" />
    </div>

    <el-scrollbar v-if="items.length" class="queue-scrollbar" :max-height="fill ? undefined : maxHeight">
      <TransitionGroup
        tag="div"
        name="queue-row"
        class="queue-list"
        :css="items.length <= 40"
        :move-class="items.length <= 40 ? 'queue-row-move' : 'queue-row-static'"
      >
        <article
          v-for="(item, index) in items"
          :key="itemKey(item, index)"
          class="queue-item"
          :data-reorder-index="index"
          :class="[itemClasses(index), { 'is-selected': selectable && selectedIndex === index }]"
        >
          <slot
            name="before-item"
            :item="item"
            :index="index"
            :dragging="dragFrom >= 0"
            :group-drop-target="groupDropTarget"
          />
          <button
            v-if="sortable"
            :disabled="busy"
            type="button"
            class="queue-drag-handle"
            title="拖动调整顺序"
            :aria-label="'拖动调整第 ' + (index + 1) + ' 个文件的顺序'"
            @pointerdown.stop="!busy && start(index, $event)"
            @pointermove.stop="handleMove"
            @pointerup.stop="handleFinish"
            @pointercancel.stop="handleCancel"
          >
            <el-icon><Rank /></el-icon>
          </button>
          <span class="queue-number" aria-hidden="true">{{ String(index + 1).padStart(2, '0') }}</span>
          <slot name="leading" :item="item" :index="index" />
          <div class="queue-item-main">
            <button
              v-if="selectable"
              type="button"
              class="queue-select-name"
              :aria-pressed="selectedIndex === index"
              :disabled="busy"
              :title="item.path || itemLabel(item)"
              @click="$emit('select', index)"
            >
              {{ itemLabel(item) }}
            </button>
            <div v-else class="queue-item-name" :title="item.path || itemLabel(item)">{{ itemLabel(item) }}</div>
            <div v-if="$slots.meta" class="queue-item-meta">
              <slot name="meta" :item="item" :index="index" />
            </div>
          </div>
          <div class="queue-item-actions">
            <slot name="item-actions" :item="item" :index="index">
              <el-button
                v-if="removable"
                :disabled="busy"
                link
                size="small"
                type="danger"
                :aria-label="'移除 ' + itemLabel(item)"
                @click="$emit('remove', index)"
              >
                移除
              </el-button>
            </slot>
          </div>
        </article>
      </TransitionGroup>
    </el-scrollbar>

    <div v-else class="queue-empty">
      <slot name="empty">
        <WorkspaceEmptyState
          :compact="!fill"
          :scene="scene"
          :celebrating="celebrating"
          :dragging="dragging"
          title="等待添加文件"
          :description="emptyText"
        >
          <template v-if="emptyActionLabel" #actions>
            <el-button type="primary" plain @click="$emit('empty-action')">{{ emptyActionLabel }}</el-button>
          </template>
        </WorkspaceEmptyState>
      </slot>
    </div>
  </section>
</template>

<script setup>
import { ref } from 'vue'
import { Rank } from '@element-plus/icons-vue'
import { usePointerReorder } from '../../core/composables/usePointerReorder.js'
import WorkspaceEmptyState from './WorkspaceEmptyState.vue'
import ClearFileListButton from './ClearFileListButton.vue'

const props = defineProps({
  groupDropAttribute: { type: String, default: '' },
  selectable: { type: Boolean, default: false },
  selectedIndex: { type: Number, default: -1 },
  busy: { type: Boolean, default: false },
  celebrating: { type: Boolean, default: false },
  dragging: { type: Boolean, default: false },
  scene: { type: String, default: '' },
  items: {
    type: Array,
    default: () => [],
  },
  emptyText: {
    type: String,
    default: '尚未添加文件',
  },
  maxHeight: {
    type: String,
    default: 'min(52vh, 460px)',
  },
  clearable: {
    type: Boolean,
    default: true,
  },
  removable: {
    type: Boolean,
    default: true,
  },
  sortable: {
    type: Boolean,
    default: false,
  },
  fill: {
    type: Boolean,
    default: false,
  },
  emptyActionLabel: {
    type: String,
    default: '',
  },
})

const emit = defineEmits(['clear', 'remove', 'reorder', 'empty-action', 'select', 'group-drop', 'group-hover'])
const groupDropTarget = ref('')
const { start, move, finish, reset, itemClasses, dragFrom } = usePointerReorder({
  itemCount: () => props.items.length,
  onReorder: (payload) => {
    if (!props.busy) emit('reorder', payload)
  },
})

function dropTarget(event) {
  if (!props.groupDropAttribute || dragFrom.value < 0) return ''
  return (
    document
      .elementFromPoint(event.clientX, event.clientY)
      ?.closest?.(`[${props.groupDropAttribute}]`)
      ?.getAttribute(props.groupDropAttribute) || ''
  )
}
function handleMove(event) {
  groupDropTarget.value = dropTarget(event)
  emit('group-hover', groupDropTarget.value)
  if (!groupDropTarget.value) move(event)
  else event.preventDefault()
}
function handleFinish(event) {
  const target = dropTarget(event),
    from = dragFrom.value
  groupDropTarget.value = ''
  emit('group-hover', '')
  if (target && !props.busy) {
    reset()
    emit('group-drop', { from, target })
  } else finish(event)
}

function handleCancel() {
  groupDropTarget.value = ''
  emit('group-hover', '')
  reset()
}

function itemLabel(item) {
  return String(item?.name || item?.path || '未知文件')
}

function itemKey(item, index) {
  return String(item?.id || item?.path || index)
}
</script>

<style scoped>
.file-queue-panel {
  overflow: hidden;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
  box-shadow: var(--docsy-shadow-soft);
}

.file-queue-panel.is-fill {
  display: flex;
  flex: 1 1 0;
  min-height: 0;
  flex-direction: column;
}

.file-queue-panel.is-fill.is-empty {
  border-style: dashed;
  border-color: var(--docsy-border-strong);
  background: color-mix(in srgb, var(--docsy-surface-muted) 34%, var(--docsy-surface-elevated));
  box-shadow: none;
}

.file-queue-panel.is-fill .queue-scrollbar {
  flex: 1 1 0;
  min-height: 0;
}

.file-queue-panel.is-fill .queue-empty {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  flex: 1;
  min-width: 0;
  margin: 0;
  padding: 0;
  place-items: center;
}

.file-queue-panel.is-fill .queue-empty :deep(.workspace-empty-state) {
  width: 100%;
  min-height: 100%;
  padding: 28px;
  border: 0;
  background: transparent;
}

.queue-summary {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  justify-content: space-between;
  min-height: 42px;
  padding: 0 14px;
  color: var(--docsy-text-muted);
  font-size: 12px;
  border-bottom: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-muted);
}

.queue-list {
  display: grid;
  gap: 1px;
  background: var(--docsy-border-subtle);
}

.queue-item {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  padding: 11px 14px;
  background: var(--docsy-surface-elevated);
  transition: background 150ms var(--ease-out);
}

.queue-item.is-selected {
  background: var(--docsy-primary-soft);
}
.queue-select-name {
  display: block;
  width: 100%;
  padding: 0;
  border: 0;
  border-radius: var(--docsy-radius);
  background: transparent;
  color: inherit;
  font: inherit;
  font-size: 12px;
  text-align: left;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  cursor: pointer;
}
.queue-select-name:focus-visible {
  outline: 2px solid var(--docsy-primary);
  outline-offset: 3px;
}
.queue-item:hover {
  background: color-mix(in srgb, var(--docsy-primary-soft) 44%, var(--docsy-surface-elevated));
}

.queue-item.is-reorder-dragging {
  opacity: 0.55;
}

.queue-item.is-reorder-before {
  box-shadow: inset 0 2px 0 var(--docsy-primary);
}

.queue-item.is-reorder-after {
  box-shadow: inset 0 -2px 0 var(--docsy-primary);
}

.queue-drag-handle {
  display: inline-grid;
  flex: 0 0 28px;
  width: 28px;
  height: 28px;
  padding: 0;
  color: var(--docsy-text-muted);
  cursor: grab;
  touch-action: none;
  user-select: none;
  border: 0;
  background: transparent;
  place-items: center;
}

.queue-drag-handle:active {
  cursor: grabbing;
}

.queue-item-main {
  flex: 1;
  min-width: 0;
}

.queue-item-name {
  overflow: hidden;
  color: var(--docsy-text-strong);
  font-size: 13px;
  line-height: 1.4;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.queue-item-meta {
  flex-wrap: wrap;
  overflow-wrap: anywhere;
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 4px;
}

.queue-item-actions {
  display: flex;
  flex-wrap: wrap;
  flex: 0 0 auto;
  align-items: center;
  gap: 8px;
}
.queue-item-actions > :deep(.el-button + .el-button) {
  margin-left: 0;
}

.queue-empty {
  margin: 10px;
}

.queue-number {
  flex: none;
  color: var(--docsy-text-muted);
  font:
    500 12px ui-monospace,
    monospace;
  font-variant-numeric: tabular-nums;
}
.queue-item.is-selected {
  box-shadow: inset 3px 0 var(--docsy-primary);
}
.queue-item.is-selected .queue-number {
  color: var(--docsy-primary);
  font-weight: 700;
}
.queue-select-name,
.queue-item-name {
  font-size: 13px;
  font-weight: 550;
}
.queue-item-actions {
  max-width: 48%;
  justify-content: flex-end;
}
.queue-item-actions:empty {
  display: none;
}
.queue-list {
  grid-template-columns: minmax(0, 1fr);
}
</style>
