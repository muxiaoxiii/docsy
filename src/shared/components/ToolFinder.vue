<template>
  <button type="button" class="finder-trigger" aria-haspopup="dialog" @click="open">
    <el-icon><Search /></el-icon>查找工具<kbd>{{ shortcut }}</kbd>
  </button>
  <Teleport to="body">
    <dialog ref="dialog" aria-label="查找工具" @click.self="dialog.close()">
      <div class="finder-body">
        <div class="search-row">
          <el-icon><Search /></el-icon>
          <input
            ref="input"
            v-model="query"
            aria-label="搜索工具和设置"
            placeholder="搜索工具和设置，如页码、压缩、填写历史"
            @keydown="navigate"
          />
          <button type="button" aria-label="关闭搜索" @click="dialog.close()">Esc</button>
        </div>
        <div ref="list" class="results">
          <button
            v-for="(item, i) in results"
            :key="item.title"
            type="button"
            :class="{ selected: i === index }"
            @click="choose(item)"
            @focus="index = i"
          >
            {{ item.title }}<small>{{ item.group === item.title ? '工作空间' : item.group }}</small>
          </button>
          <p v-if="!results.length">未找到工具，请尝试其他关键词或在设置中检查主菜单。</p>
        </div>
        <footer aria-live="polite">{{ results.length }} 项 · ↑ ↓ 选择 · 回车打开 {{ results[index]?.title }}</footer>
      </div>
    </dialog>
  </Teleport>
</template>
<script setup>
import { computed, onMounted, onBeforeUnmount, ref, watch } from 'vue'
import { Search } from '@element-plus/icons-vue'
import { useRouter } from 'vue-router'
import { searchTools, settingsSections } from '../../core/toolCatalog.js'
const props = defineProps({ cards: { type: Array, required: true } })
const router = useRouter()
const shortcut = /Mac/.test(navigator.platform) ? '⌘ K' : 'Ctrl K'
const dialog = ref(),
  input = ref(),
  list = ref(),
  query = ref(''),
  index = ref(0)
const results = computed(() => searchTools(props.cards, query.value))
watch(results, () => {
  index.value = 0
  list.value?.scrollTo(0, 0)
})
function open() {
  if (document.querySelector('.el-overlay:not([style*="display: none"]),dialog[open]')) return
  query.value = ''
  index.value = 0
  dialog.value.showModal()
  list.value.scrollTop = 0
  input.value.focus()
}
function choose(item) {
  if (!item) return
  dialog.value.close()
  if (item.to.name === 'settings' && router.currentRoute.value.fullPath === router.resolve(item.to).fullPath) {
    const section = settingsSections.find((entry) => entry.key === item.to.query?.section)
    const target = section?.id ? document.getElementById(section.id) : null
    target?.scrollIntoView({ block: 'start' })
    target?.focus({ preventScroll: true })
    return
  }
  router.push(item.to)
}
function navigate(e) {
  if (e.isComposing || !results.value.length) return
  if (e.key === 'Enter') {
    // Closing the dialog restores focus to the opener before the native click.
    e.preventDefault()
    choose(results.value[index.value])
    return
  }
  if (!['ArrowDown', 'ArrowUp'].includes(e.key)) return
  e.preventDefault()
  const n = results.value.length
  index.value = (index.value + (e.key === 'ArrowDown' ? 1 : -1) + n) % n
  list.value.children[index.value].scrollIntoView({ block: 'nearest' })
}
function isEditableElement(target) {
  return (
    target instanceof globalThis.Element &&
    Boolean(target.closest('input, textarea, select, [contenteditable="true"], [contenteditable=""]'))
  )
}
function keydown(e) {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k' && !e.isComposing && !e.altKey && !e.shiftKey) {
    if (isEditableElement(e.target)) return
    e.preventDefault()
    open()
  }
}
onMounted(() => window.addEventListener('keydown', keydown))
onBeforeUnmount(() => window.removeEventListener('keydown', keydown))
</script>
<style scoped>
button {
  cursor: pointer;
  color: inherit;
  font: inherit;
  background: none;
  border: 0;
  border-radius: 7px;
  padding: 6px 10px;
}
.finder-trigger,
.search-row,
.results button {
  display: flex;
  align-items: center;
  gap: 9px;
}
.finder-trigger {
  font-size: 13px;
  color: var(--docsy-primary);
  border: 1px solid #264a3c35;
  background: var(--docsy-surface);
}
kbd,
small,
footer {
  font: 12px system-ui;
  color: var(--docsy-text-muted);
}
kbd {
  border-left: 1px solid #264a3c30;
  padding-left: 9px;
}
dialog {
  padding: 0;
  border: none;
  border-radius: 15px;
  width: min(540px, 90vw);
  margin: auto;
  background: var(--docsy-surface);
  color: var(--docsy-text);
  box-shadow: 0 18px 70px #10251e40;
}
dialog::backdrop {
  background: #11251f66;
}
.search-row,
footer {
  padding: 14px 20px;
  border-bottom: 1px solid #264a3c25;
}
input {
  flex: 1;
  min-width: 0;
  background: none;
  font: 15px system-ui;
  color: inherit;
  border: none;
  outline: none;
}
.search-row:focus-within {
  border-color: var(--docsy-primary);
}
.results {
  padding: 8px;
  max-height: 49vh;
  overflow: auto;
}
.results button {
  justify-content: space-between;
  width: 100%;
  padding: 11px 14px;
  font-size: 14px;
}
button:hover,
.selected {
  background: #e3eee8;
  color: var(--docsy-primary);
}
footer {
  border-top: 1px solid #264a3c25;
}
p {
  padding: 20px;
  font-size: 14px;
}
</style>
