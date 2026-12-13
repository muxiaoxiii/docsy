<template>
  <section class="tool-workspace">
    <header class="workspace-header">
      <div class="workspace-heading">
        <h2>{{ title }}</h2>
        <p v-if="description">{{ description }}</p>
      </div>
      <div v-if="$slots['header-actions']" class="workspace-header-actions">
        <slot name="header-actions" />
      </div>
    </header>

    <div v-if="$slots.toolbar && !hideToolbar" class="workspace-toolbar">
      <slot name="toolbar" />
    </div>

    <div class="workspace-content">
      <slot />
    </div>

    <footer v-if="$slots.actions" class="workspace-actions">
      <slot name="actions" />
    </footer>
  </section>
</template>

<script setup>
defineProps({
  title: {
    type: String,
    required: true,
  },
  description: {
    type: String,
    default: '',
  },
  hideToolbar: {
    type: Boolean,
    default: false,
  },
})
</script>

<style scoped>
.tool-workspace {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  overflow: hidden;
  padding-block: clamp(12px, 2.2dvh, 20px);
  padding-inline: 20px;
  background: var(--docsy-canvas);
}

.workspace-header {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 20px;
  min-height: 0;
  padding-block: clamp(14px, 2.1dvh, 18px);
  padding-inline: 20px;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-panel-radius);
  background: var(--docsy-surface-elevated);
  box-shadow: var(--docsy-shadow-soft);
}

.workspace-heading {
  min-width: 0;
  flex: 1 1 280px;
}

.workspace-heading h2 {
  margin: 0;
  color: var(--docsy-text-strong);
  font-family: var(--docsy-font-sans);
  font-size: 20px;
  font-weight: 700;
  letter-spacing: -0.015em;
  line-height: 1.35;
}

.workspace-heading p {
  max-width: 680px;
  margin: 7px 0 0;
  color: var(--docsy-text-muted);
  font-size: 13px;
  line-height: 1.5;
}

.workspace-header-actions,
.workspace-toolbar,
.workspace-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}

.workspace-header-actions {
  flex-shrink: 0;
  flex-wrap: wrap;
  justify-content: flex-end;
}

.workspace-toolbar {
  flex-wrap: wrap;
  min-height: 40px;
  margin-top: clamp(8px, 1.5dvh, 12px);
  padding: 0 2px;
  border: 0;
  border-radius: 0;
  background: transparent;
}

.workspace-content {
  display: flex;
  flex: 1;
  min-height: 0;
  flex-direction: column;
  margin-top: clamp(8px, 1.5dvh, 12px);
  overflow: auto;
}

.workspace-content > * {
  flex-shrink: 0;
}

.workspace-content > :deep(.file-queue-panel.is-fill) {
  flex: 1 1 0;
  min-height: 0;
}

.workspace-actions {
  flex-shrink: 0;
  flex-wrap: wrap;
  gap: 10px;
  min-height: clamp(50px, 6.5dvh, 58px);
  margin-top: clamp(8px, 1.5dvh, 12px);
  padding-block: clamp(10px, 1.5dvh, 12px);
  padding-inline: 2px;
  border: 0;
  border-top: 1px solid var(--docsy-border-subtle);
  border-radius: 0;
  background: transparent;
}

@media (max-width: 760px) {
  .tool-workspace {
    padding: 16px;
  }

  .workspace-header {
    flex-direction: column;
    gap: 12px;
  }

  .workspace-header-actions {
    width: 100%;
    justify-content: flex-start;
  }

  .workspace-heading {
    flex-basis: auto;
  }

  .workspace-toolbar,
  .workspace-actions {
    align-items: stretch;
  }
}

@media (max-height: 760px) {
  .tool-workspace {
    padding: 10px 14px;
  }
  .workspace-header {
    padding: 10px 14px;
    gap: 10px;
  }
  .workspace-heading h2 {
    font-size: 17px;
  }
  .workspace-heading p {
    margin-top: 3px;
    font-size: 12px;
  }
  .workspace-toolbar,
  .workspace-content,
  .workspace-actions {
    margin-top: 7px;
  }
}
.workspace-header,
.workspace-toolbar,
.workspace-actions {
  flex-shrink: 0;
}
.workspace-actions {
  flex-wrap: wrap;
}
</style>

<style scoped>
.workspace-toolbar :deep(.el-button + .el-button),
.workspace-header-actions :deep(.el-button + .el-button),
.workspace-actions :deep(.el-button + .el-button) {
  margin-left: 0;
}
.workspace-toolbar :deep(.el-button-group .el-button + .el-button),
.workspace-header-actions :deep(.el-button-group .el-button + .el-button),
.workspace-actions :deep(.el-button-group .el-button + .el-button) {
  margin-left: -1px;
}
</style>
