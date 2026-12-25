<template>
  <aside class="library-sidebar" :class="{ collapsed, 'is-full': !hasActiveTemplate }">
    <div class="sidebar-header">
      <div v-if="!collapsed" class="sidebar-title">
        <strong>模板库</strong>
        <span class="sidebar-count">{{ templates.length }}</span>
      </div>
      <div class="sidebar-actions">
        <template v-if="!collapsed">
          <el-button size="small" text :disabled="disabled" @click="$emit('select-package')" title="打开本地 .docsytpl 文件">
            打开
          </el-button>
          <el-button size="small" text :loading="loading" @click="$emit('refresh')" title="刷新模板库">
            刷新
          </el-button>
        </template>
        <el-button
          v-if="hasActiveTemplate"
          size="small"
          text
          :title="collapsed ? '展开模板库' : '收起模板库'"
          @click="$emit('toggle-collapse')"
        >
          {{ collapsed ? '展开' : '收起' }}
        </el-button>
      </div>
    </div>

    <template v-if="!collapsed">
      <div v-if="templates.length || search" class="sidebar-search">
        <el-input
          :model-value="search"
          size="small"
          clearable
          placeholder="搜索模板名称…"
          @update:model-value="$emit('update:search', $event)"
        />
      </div>

      <div v-if="templates.length" class="sidebar-list" :class="{ 'grid-mode': !hasActiveTemplate }">
        <div
          v-for="item in templates"
          :key="item.path"
          class="library-item"
          :class="{ active: item.path === activePath, pinned: item.pinned }"
          role="button"
          tabindex="0"
          @click="$emit('select', item)"
          @keydown.enter.self.prevent="$emit('select', item)"
        >
          <div class="library-item-top">
            <strong class="library-item-name" :title="item.name">{{ item.name }}</strong>
            <button
              type="button"
              class="pin-btn"
              :class="{ active: item.pinned }"
              :title="item.pinned ? '取消置顶' : '置顶常用模板'"
              @click.stop="$emit('toggle-pin', item.path)"
            >
              {{ item.pinned ? '★' : '☆' }}
            </button>
          </div>
          <div class="library-item-meta">
            <span>{{ item.fieldCount }} 个字段</span>
            <span>{{ shortDateTime(item.updated) }}</span>
          </div>
          <div class="library-item-ops">
            <el-button size="small" link @click.stop="$emit('edit', item)">编辑</el-button>
            <el-button size="small" link type="danger" @click.stop="$emit('delete', item)">删除</el-button>
          </div>
        </div>
      </div>

      <WorkspaceEmptyState
        v-else
        compact
        :state="loading ? 'loading' : 'empty'"
        :title="search ? '未找到匹配模板' : loading ? '正在加载模板库' : '模板库为空'"
        :description="search ? '请尝试其他关键词' : '可先在「制作模板」中保存，或直接打开本地 .docsytpl 模板包。'"
      >
        <template #actions>
          <el-button v-if="!search" type="primary" plain size="small" @click="$emit('select-package')">
            打开模板包
          </el-button>
        </template>
      </WorkspaceEmptyState>
    </template>
  </aside>
</template>

<script setup>
import WorkspaceEmptyState from '../../../shared/components/WorkspaceEmptyState.vue'
import { shortDateTime } from '../composables/fieldRowUtils.js'

defineProps({
  templates: { type: Array, default: () => [] },
  activePath: { type: String, default: '' },
  loading: { type: Boolean, default: false },
  disabled: { type: Boolean, default: false },
  search: { type: String, default: '' },
  collapsed: { type: Boolean, default: false },
  hasActiveTemplate: { type: Boolean, default: false },
})

defineEmits(['update:search', 'select', 'edit', 'delete', 'toggle-pin', 'select-package', 'refresh', 'toggle-collapse'])
</script>

<style scoped>
.library-sidebar {
  display: flex;
  flex-direction: column;
  width: 248px;
  flex-shrink: 0;
  min-height: 0;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
  overflow: hidden;
  transition: width 0.16s ease;
}

.library-sidebar.collapsed {
  width: 56px;
}

.library-sidebar.is-full {
  width: 100%;
  flex: 1;
}

.sidebar-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 10px 12px;
  border-bottom: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-subtle);
}

.sidebar-title {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
  color: var(--docsy-text-strong);
}

.sidebar-count {
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--docsy-surface-elevated);
  border: 1px solid var(--docsy-border-subtle);
  font-size: 11px;
  color: var(--docsy-text-muted);
}

.sidebar-actions {
  display: inline-flex;
  align-items: center;
  gap: 2px;
}

.sidebar-actions :deep(.el-button + .el-button) {
  margin-left: 0;
}

.sidebar-search {
  padding: 8px 10px;
  border-bottom: 1px solid var(--docsy-border-subtle);
}

.sidebar-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 8px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.sidebar-list.grid-mode {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
  align-content: start;
  gap: 10px;
  padding: 14px;
}

.library-item {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 9px 10px;
  border-radius: var(--docsy-radius);
  border: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-elevated);
  cursor: pointer;
  transition: border-color 0.14s, background-color 0.14s, box-shadow 0.14s;
}

.library-item:hover {
  border-color: color-mix(in srgb, var(--docsy-primary) 45%, transparent);
  background: var(--docsy-surface-subtle);
}

.library-item.active {
  border-color: var(--docsy-primary);
  background: color-mix(in srgb, var(--docsy-primary) 8%, var(--docsy-surface-elevated));
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--docsy-primary) 14%, transparent);
}

.library-item-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}

.library-item-name {
  font-size: 13px;
  color: var(--docsy-text-strong);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.pin-btn {
  border: none;
  background: transparent;
  padding: 0 2px;
  font-size: 14px;
  color: var(--docsy-text-muted);
  cursor: pointer;
  line-height: 1;
}

.pin-btn.active {
  color: var(--docsy-warning);
}

.library-item-meta {
  display: flex;
  justify-content: space-between;
  font-size: 11px;
  color: var(--docsy-text-muted);
}

.library-item-ops {
  display: flex;
  justify-content: flex-end;
  gap: 6px;
  margin-top: 2px;
}

.library-item-ops :deep(.el-button + .el-button) {
  margin-left: 0;
}
</style>
