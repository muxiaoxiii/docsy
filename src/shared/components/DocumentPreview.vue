<template>
  <article class="document-preview" @mouseup="onMouseUp" @keyup="onKeyUp">
    <p v-for="paragraph in paragraphs" :key="paragraph.key" class="preview-paragraph">
      <span
        v-for="segment in paragraph.segments"
        :key="segment.id"
        :class="segmentClasses(segment)"
        :data-run-id="segment.runId"
        :data-field-key="segment.overlay?.fieldKey || ''"
        :data-start="segment.start"
        :data-end="segment.end"
        @click="onOverlayClick(segment.overlay)"
      >
        {{ segment.text }}
      </span>
    </p>
  </article>
</template>

<script setup>
import { computed } from 'vue'
import { buildPreviewParagraphs } from './documentPreviewModel.js'

const props = defineProps({
  runs: { type: Array, default: () => [] },
  overlays: { type: Array, default: () => [] },
  mode: { type: String, default: 'fields' }, // 'original' | 'fields' | 'fill'
})

const emit = defineEmits(['select', 'click-overlay'])

const paragraphs = computed(() => buildPreviewParagraphs(props.runs, props.overlays, props.mode))

function segmentClasses(segment) {
  const overlay = segment.overlay
  return [
    overlay ? 'preview-overlay' : 'preview-run',
    overlay ? `overlay-${overlay.type || 'text'}` : '',
    {
      filled: Boolean(overlay?.filled),
      'is-active': Boolean(overlay?.active),
      'fmt-bold': segment.bold,
      'fmt-italic': segment.italic,
      'fmt-underline': segment.underline,
    },
  ]
}

function onMouseUp() {
  const sel = window.getSelection()
  if (!sel || sel.rangeCount === 0 || sel.isCollapsed) return
  emit('select', {
    text: sel.toString(),
    range: sel.getRangeAt(0),
  })
}

function onKeyUp() {
  const sel = window.getSelection()
  if (!sel || sel.rangeCount === 0 || sel.isCollapsed) return
  emit('select', {
    text: sel.toString(),
    range: sel.getRangeAt(0),
  })
}

function onOverlayClick(overlay) {
  if (overlay && overlay.clickable !== false) {
    emit('click-overlay', overlay)
  }
}
</script>

<style scoped>
.document-preview {
  font-family: 'SimSun', '宋体', serif;
  font-size: 14px;
  line-height: 1.8;
  word-break: break-all;
  padding: 22px 26px;
  background: var(--docsy-preview-paper);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  box-shadow: 0 12px 32px rgba(48, 41, 32, 0.08);
  max-height: 500px;
  overflow-y: auto;
  user-select: text;
}

.preview-paragraph {
  min-height: 1.8em;
  margin: 0;
  white-space: pre-wrap;
}

.preview-run {
  /* Base run styling */
}

.preview-overlay {
  padding: 1px 4px;
  border-radius: var(--docsy-radius);
  cursor: pointer;
  transition: background-color 0.15s;
}

.overlay-text {
  background: color-mix(in srgb, var(--docsy-primary) 13%, transparent);
  color: var(--docsy-primary);
}

.overlay-date {
  background: color-mix(in srgb, var(--docsy-success) 15%, transparent);
  color: var(--docsy-success);
}

.overlay-list,
.overlay-party_list {
  background: color-mix(in srgb, var(--docsy-warning) 14%, transparent);
  color: var(--docsy-warning);
}

.overlay-reference {
  background: var(--docsy-info-soft);
  color: var(--docsy-info);
}

.overlay-checkbox {
  background: color-mix(in srgb, var(--docsy-accent) 15%, transparent);
  color: var(--docsy-accent);
}

.preview-overlay.filled {
  background: color-mix(in srgb, var(--docsy-success) 18%, transparent);
  color: var(--docsy-success);
}

.preview-overlay.is-active {
  outline: 2px solid var(--docsy-primary);
  outline-offset: 1px;
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--docsy-primary) 16%, transparent);
}

.fmt-bold {
  font-weight: bold;
}
.fmt-italic {
  font-style: italic;
}
.fmt-underline {
  text-decoration: underline;
}
</style>
