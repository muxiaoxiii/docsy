<template>
  <el-dialog
    :model-value="visible"
    title="原件保留与新内容重叠确认"
    width="820px"
    append-to-body
    :close-on-click-modal="false"
    :before-close="(done) => emit('cancel', done)"
    @update:model-value="(val) => !val && emit('cancel')"
  >
    <div class="keep-conflict-dialog-body">
      <el-alert type="warning" :closable="false" show-icon style="margin-bottom: 12px">
        <template #title>
          检测到以下
          {{ conflicts.length }}
          处在保留原件内容的同时配置了新插入。为避免同一区域文字叠放破损版面，请确认各文件的处理方式：
        </template>
      </el-alert>
      <div class="keep-conflict-toolbar">
        <el-button size="small" type="primary" plain @click="emit('batch-action', 'suppress')">
          全部跳过新插入（推荐防叠字）
        </el-button>
        <el-button size="small" type="warning" plain @click="emit('batch-action', 'overlap')">
          全部继续重叠插入
        </el-button>
        <el-button size="small" type="danger" plain @click="emit('batch-action', 'delete')">
          全部改为删除原件留新内容
        </el-button>
      </div>
      <el-table :data="conflicts" border size="small" max-height="360px">
        <el-table-column prop="fileName" label="文件" min-width="170" show-overflow-tooltip />
        <el-table-column prop="regionLabel" label="区域" width="76" align="center">
          <template #default="{ row }">
            <el-tag size="small" :type="row.region === 'header' ? 'primary' : 'warning'">{{ row.regionLabel }}</el-tag>
          </template>
        </el-table-column>
        <el-table-column prop="existingText" label="原件保留文字" min-width="160" show-overflow-tooltip />
        <el-table-column prop="newText" label="计划新插入" min-width="160" show-overflow-tooltip />
        <el-table-column label="处理方式" width="210" align="center">
          <template #default="{ row }">
            <el-select v-model="row.action" size="small" style="width: 100%">
              <el-option label="跳过新插入（防叠字）" value="suppress" />
              <el-option label="继续重叠插入" value="overlap" />
              <el-option label="删除原件留新内容" value="delete" />
            </el-select>
          </template>
        </el-table-column>
      </el-table>
    </div>
    <template #footer>
      <el-button @click="emit('cancel')">取消处理</el-button>
      <el-button type="primary" @click="emit('confirm')">确认并开始处理</el-button>
    </template>
  </el-dialog>
</template>

<script setup>
defineProps({
  visible: { type: Boolean, default: false },
  conflicts: { type: Array, default: () => [] },
})
const emit = defineEmits(['cancel', 'confirm', 'batch-action'])
</script>

<style scoped>
.keep-conflict-toolbar {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 10px;
}

.keep-conflict-toolbar :deep(.el-button + .el-button) {
  margin-left: 0;
}
</style>
