<template>
  <el-button
    :link="link"
    :plain="plain"
    :size="size"
    type="danger"
    :disabled="disabled"
    title="仅清空当前列表，不删除磁盘文件"
    @click="!disabled && $emit('clear')"
    >{{ label }}</el-button
  >
</template>
<script setup>
defineProps({
  disabled: Boolean,
  size: { type: String, default: 'small' },
  link: { type: Boolean, default: true },
  plain: { type: Boolean, default: false },
  label: { type: String, default: '清空列表' },
})
defineEmits(['clear'])
</script>
