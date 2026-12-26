<template>
  <div
    class="md-convert-scene"
    :class="{
      'is-converting': converting,
      'is-motion-paused': !motionActive,
      'is-dragging': dragging,
      'is-celebrating': celebrating,
    }"
  >
    <!-- Animation Stage -->
    <div ref="sceneStageRef" class="scene-stage" :class="{ 'is-nodding': nodActive }" @pointerdown="handlePointerDown">
      <!-- Ambient Glow Behind Stage -->
      <div class="stage-ambient-glow" />

      <!-- Click Ripple Effects -->
      <div v-for="r in ripples" :key="r.id" class="click-ripple" :style="{ left: `${r.x}px`, top: `${r.y}px` }">
        <span class="ripple-wave" />
        <span class="ripple-glyph">{{ r.glyph }}</span>
      </div>

      <!-- Left Floating Markdown Card -->
      <div class="doc-card doc-card-md" :class="{ 'card-flying': converting }">
        <div class="card-header">
          <span class="card-badge badge-md">.md</span>
          <div class="card-dots">
            <span class="dot dot-accent" />
            <span class="dot dot-warm" />
            <span class="dot dot-pine" />
          </div>
        </div>
        <div class="card-body">
          <div class="code-line line-h1" />
          <div class="code-line line-text" />
          <div class="code-line line-formula">
            <svg class="formula-svg" viewBox="0 0 12 12" fill="none" aria-hidden="true">
              <path
                d="M 9.5 2.5 H 3 L 6.8 6 L 3 9.5 H 9.5"
                stroke="currentColor"
                stroke-width="1.5"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
            <div class="line-sub" />
          </div>
          <div class="code-line line-code" />
          <div class="code-line line-table"><span class="tbl-cell" /><span class="tbl-cell" /></div>
        </div>
        <div class="card-corner-fold" />
      </div>

      <!-- Center Transformation Stream / Energy Rings -->
      <div class="transform-portal">
        <SceneFlow class="portal-svg" :active="converting && motionActive" :ambient="motionActive && !reduced" />

        <!-- Dynamic Vector Sparks during converting -->
        <svg v-if="converting" class="floating-glyphs-svg" viewBox="0 0 140 40" fill="none" aria-hidden="true">
          <path
            class="portal-spark s1"
            d="M 28 6 L 30 10 L 34 12 L 30 14 L 28 18 L 26 14 L 22 12 L 26 10 Z"
            fill="var(--docsy-primary)"
          />
          <path
            class="portal-spark s2"
            d="M 108 6 L 109.8 9.2 L 113 11 L 109.8 12.8 L 108 16 L 106.2 12.8 L 103 11 L 106.2 9.2 Z"
            fill="var(--docsy-accent)"
          />
          <circle class="portal-spark s3" cx="62" cy="34" r="2.2" fill="var(--docsy-accent)" />
          <circle class="portal-spark s4" cx="84" cy="30" r="1.8" fill="var(--docsy-primary)" />
        </svg>
      </div>

      <!-- Mascot Doclet with Dynamic Motion -->
      <div class="scene-mascot">
        <DocletSprite :interactive="false" :size="112" :motion="mascotMotion" :gaze-tracking="!nodActive" />
      </div>

      <!-- Right Floating Converted Document Card -->
      <div class="doc-card doc-card-office" :class="[`format-${targetFormat}`, { 'card-received': converting }]">
        <div class="card-header">
          <span class="card-badge" :class="`badge-${targetFormat}`">.{{ targetFormat }}</span>
          <svg class="format-svg" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <template v-if="targetFormat === 'xlsx'">
              <rect x="2" y="2.5" width="12" height="11" rx="1.8" stroke="currentColor" stroke-width="1.4" />
              <path d="M 2 6.5 H 14 M 7.5 6.5 V 13.5" stroke="currentColor" stroke-width="1.2" />
            </template>
            <template v-else-if="targetFormat === 'pptx'">
              <rect x="2" y="3" width="12" height="8.5" rx="1.5" stroke="currentColor" stroke-width="1.4" />
              <path d="M 8 11.5 V 14 M 5.5 14 H 10.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
            </template>
            <template v-else-if="targetFormat === 'html'">
              <path
                d="M 5.5 4.5 L 2.2 8 L 5.5 11.5 M 10.5 4.5 L 13.8 8 L 10.5 11.5 M 9 3.5 L 7 12.5"
                stroke="currentColor"
                stroke-width="1.4"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </template>
            <template v-else>
              <rect x="3" y="2" width="10" height="12" rx="1.6" stroke="currentColor" stroke-width="1.4" />
              <path
                d="M 5.5 5.8 H 10.5 M 5.5 8.5 H 10.5 M 5.5 11.2 H 8.5"
                stroke="currentColor"
                stroke-width="1.3"
                stroke-linecap="round"
              />
            </template>
          </svg>
        </div>
        <div class="card-body">
          <div class="doc-title-bar" />
          <div class="doc-text-row" />
          <div class="doc-text-row short" />
          <div class="doc-rich-preview">
            <div class="doc-styled-table">
              <div class="tbl-row th"><span /><span /></div>
              <div class="tbl-row td"><span /><span /></div>
            </div>
          </div>
        </div>
        <div class="card-corner-fold" />
      </div>
    </div>

    <!-- Context Text & Action CTA -->
    <div class="scene-meta">
      <template v-if="converting">
        <div class="converting-indicator">
          <span class="pulse-ring" />
          <strong class="converting-title">{{ progressText || 'Doclet 正在排版生成文档…' }}</strong>
        </div>
        <p class="converting-desc">根据输入类型提取文字，或按所选格式生成文件</p>
      </template>
      <template v-else>
        <strong class="scene-title">选择或拖入文档</strong>
        <p class="scene-desc">{{ MARKDOWN_SCENE_DESCRIPTION }}</p>
        <div class="scene-actions">
          <el-button type="primary" plain size="default" class="select-btn" @click="$emit('select-files')">
            添加文件
          </el-button>
        </div>
      </template>
    </div>
  </div>
</template>

<script setup>
import { computed, ref, onBeforeUnmount } from 'vue'
import { MARKDOWN_SCENE_DESCRIPTION } from '../composables/conversionCapabilities.js'
import { useMotionActivity } from '../../../shared/composables/useMotionActivity.js'
import SceneFlow from '../../../shared/components/SceneFlow.vue'
import DocletSprite from '../../../shared/components/DocletSprite.vue'
import { useDocletClickAction } from '../../../shared/composables/useDocletClickAction.js'

const props = defineProps({
  converting: { type: Boolean, default: false },
  dragging: { type: Boolean, default: false },
  celebrating: { type: Boolean, default: false },
  progressText: { type: String, default: '' },
  targetFormat: { type: String, default: 'docx' },
})

defineEmits(['select-files'])

const sceneStageRef = ref(null)
const { active: motionActive, reduced } = useMotionActivity(sceneStageRef)
const interactionTimers = new Set()
function later(callback, delay) {
  const timer = setTimeout(() => {
    interactionTimers.delete(timer)
    callback()
  }, delay)
  interactionTimers.add(timer)
}
onBeforeUnmount(() => interactionTimers.forEach(clearTimeout))
const { motion: clickMotion, play: playClickMotion } = useDocletClickAction()
const nodActive = computed(() => Boolean(clickMotion.value))
const ripples = ref([])

function handlePointerDown(e) {
  if (props.converting || props.celebrating || props.dragging) return
  if (reduced.value || !motionActive.value || e.button !== 0 || ripples.value.length >= 6) return
  if (!sceneStageRef.value) return
  const rect = sceneStageRef.value.getBoundingClientRect()
  const x = Math.round(e.clientX - rect.left)
  const y = Math.round(e.clientY - rect.top)
  const id = Date.now() + Math.random()
  const glyphs = ['✦', '❖', '◈', '∑']
  const randomGlyph = glyphs[Math.floor(Math.random() * glyphs.length)]
  ripples.value.push({ id, x, y, glyph: randomGlyph })
  later(() => {
    ripples.value = ripples.value.filter((r) => r.id !== id)
  }, 850)

  playClickMotion()
}

const mascotMotion = computed(() => {
  if (props.celebrating) return 'celebrate'
  if (props.converting) return 'working'
  if (props.dragging) return 'greet'
  if (nodActive.value) return clickMotion.value
  return 'look'
})
</script>

<style scoped>
.md-convert-scene {
  display: flex;
  flex: 1;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  width: 100%;
  max-width: 100%;
  min-width: 0;
  box-sizing: border-box;
  padding: clamp(16px, 3vh, 32px) 16px;
  user-select: none;
  min-height: 260px;
  overflow: hidden;
}

.scene-stage {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: clamp(8px, 1.4vw, 22px);
  width: 100%;
  max-width: 100%;
  min-width: 0;
  margin-bottom: 14px;
  perspective: 750px;
  cursor: pointer;
}

.click-ripple {
  position: absolute;
  pointer-events: none;
  z-index: 20;
  transform: translate(-50%, -50%);
}

.ripple-wave {
  position: absolute;
  top: 50%;
  left: 50%;
  width: 10px;
  height: 10px;
  margin-top: -5px;
  margin-left: -5px;
  border-radius: 50%;
  border: 2px solid var(--docsy-primary);
  opacity: 0.85;
  animation: ripple-grow 0.75s cubic-bezier(0.1, 0.8, 0.3, 1) forwards;
}

@keyframes ripple-grow {
  to {
    width: 68px;
    height: 68px;
    margin-top: -34px;
    margin-left: -34px;
    opacity: 0;
    transform: scale(1.4);
  }
}

.ripple-glyph {
  position: absolute;
  top: -8px;
  left: 0;
  font-size: 14px;
  font-weight: 700;
  color: var(--docsy-accent);
  user-select: none;
  animation: ripple-float-up 0.8s cubic-bezier(0.2, 0.8, 0.3, 1) forwards;
}

@keyframes ripple-float-up {
  0% {
    transform: translate(-50%, 0) scale(0.6);
    opacity: 0;
  }
  25% {
    transform: translate(-50%, -10px) scale(1.2);
    opacity: 1;
  }
  100% {
    transform: translate(-50%, -32px) scale(0.8);
    opacity: 0;
  }
}

.stage-ambient-glow {
  position: absolute;
  top: 50%;
  left: 50%;
  width: 280px;
  height: 120px;
  transform: translate(-50%, -50%);
  border-radius: 50%;
  background: radial-gradient(
    ellipse at center,
    color-mix(in srgb, var(--docsy-primary) 12%, transparent) 0%,
    transparent 70%
  );
  pointer-events: none;
  filter: blur(16px);
  transition: all 0.4s ease;
}

.md-convert-scene.is-dragging .stage-ambient-glow {
  width: 360px;
  height: 160px;
  background: radial-gradient(
    ellipse at center,
    color-mix(in srgb, var(--docsy-primary) 22%, transparent) 0%,
    transparent 70%
  );
}

.scene-mascot {
  position: relative;
  z-index: 2;
  display: flex;
  flex-direction: column;
  align-items: center;
  transform: translate3d(calc(var(--look-x, 0) * 8px), calc(var(--look-y, 0) * 5px), 0)
    rotate(calc(var(--look-x, 0) * 6deg));
  transition: transform 0.25s cubic-bezier(0.2, 0.8, 0.4, 1);
}

.is-nodding .scene-mascot {
  animation: doclet-nod 0.38s cubic-bezier(0.34, 1.56, 0.64, 1);
}

@keyframes doclet-nod {
  0%,
  100% {
    transform: translate3d(calc(var(--look-x, 0) * 8px), calc(var(--look-y, 0) * 5px), 0) scale(1);
  }
  45% {
    transform: translate3d(calc(var(--look-x, 0) * 8px), calc(var(--look-y, 0) * 5px - 9px), 0) scale(1.08)
      rotate(calc(var(--look-x, 0) * 8deg));
  }
}

.doc-card {
  position: relative;
  z-index: 1;
  width: 84px;
  height: 106px;
  padding: 8px 9px;
  border-radius: var(--docsy-radius);
  border: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-elevated);
  box-shadow: var(--docsy-shadow-soft);
  display: flex;
  flex-direction: column;
  overflow: hidden;
  transition:
    transform 0.35s var(--ease-out),
    box-shadow 0.3s ease;
}

.doc-card-md {
  animation: card-float-left 4.8s ease-in-out infinite;
  background: linear-gradient(175deg, var(--docsy-surface-elevated) 60%, var(--docsy-surface-muted));
}

.doc-card-office {
  animation: card-float-right 5.2s ease-in-out infinite;
  background: linear-gradient(175deg, var(--docsy-surface-elevated) 60%, var(--docsy-surface-muted));
}

.md-convert-scene.is-dragging .doc-card-md {
  animation: none;
  transform: translateY(-8px) rotate(-6deg) scale(1.04);
}

.md-convert-scene.is-dragging .doc-card-office {
  animation: none;
  transform: translateY(-4px) rotate(5deg) scale(1.04);
}

.md-convert-scene.is-celebrating .doc-card-office {
  animation: docsy-result-arrive 460ms cubic-bezier(0.2, 0.9, 0.3, 1.2) 1;
}

.card-corner-fold {
  position: absolute;
  top: 0;
  right: 0;
  width: 0;
  height: 0;
  border-style: solid;
  border-width: 0 12px 12px 0;
  border-color: transparent var(--docsy-surface-muted) transparent transparent;
  box-shadow: -1px 1px 2px rgba(48, 41, 32, 0.06);
}

.card-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 6px;
}

.card-badge {
  font-size: 9.5px;
  font-weight: 700;
  font-family: var(--docsy-font-mono);
  padding: 1px 4px;
  border-radius: 4px;
  letter-spacing: -0.2px;
}

.badge-md {
  background: var(--docsy-primary-soft);
  color: var(--docsy-primary);
  border: 1px solid color-mix(in srgb, var(--docsy-primary) 26%, transparent);
}

.badge-docx {
  background: var(--docsy-primary-soft);
  color: var(--docsy-primary);
  border: 1px solid color-mix(in srgb, var(--docsy-primary) 28%, transparent);
}

.badge-xlsx {
  background: var(--docsy-success-soft);
  color: var(--docsy-success);
  border: 1px solid color-mix(in srgb, var(--docsy-success) 28%, transparent);
}

.badge-pptx {
  background: var(--docsy-accent-soft);
  color: var(--docsy-accent);
  border: 1px solid color-mix(in srgb, var(--docsy-accent) 28%, transparent);
}

.badge-html {
  background: var(--docsy-token-purple);
  color: var(--docsy-token-purple-text);
  border: 1px solid var(--docsy-token-purple-border);
}

.card-dots {
  display: flex;
  gap: 2.5px;
}

.card-dots .dot {
  width: 3.5px;
  height: 3.5px;
  border-radius: 50%;
}

.dot-accent {
  background: var(--docsy-accent);
}
.dot-warm {
  background: var(--docsy-warning);
}
.dot-pine {
  background: var(--docsy-primary);
}

.format-svg {
  width: 13px;
  height: 13px;
  color: var(--docsy-primary);
}

.format-xlsx .format-svg {
  color: var(--docsy-success);
}
.format-pptx .format-svg {
  color: var(--docsy-accent);
}
.format-html .format-svg {
  color: var(--docsy-token-purple-text);
}

.card-body {
  display: flex;
  flex-direction: column;
  gap: 4px;
  flex: 1;
}

.code-line {
  height: 3px;
  border-radius: 1.5px;
  background: var(--docsy-border-strong);
  opacity: 0.72;
}

.line-h1 {
  width: 58%;
  height: 4.5px;
  background: var(--docsy-primary);
  opacity: 0.9;
}

.line-text {
  width: 85%;
  transform-origin: left center;
  animation: ink-draw-x 3.4s ease-in-out infinite;
}

.line-code {
  width: 70%;
  background: var(--docsy-text-muted);
}

.line-formula {
  display: flex;
  align-items: center;
  gap: 3px;
  background: transparent;
  height: auto;
}

.formula-svg {
  width: 10px;
  height: 10px;
  color: var(--docsy-accent);
  flex: none;
}

.line-sub {
  height: 3px;
  width: 60%;
  border-radius: 1.5px;
  background: color-mix(in srgb, var(--docsy-accent) 45%, transparent);
}

.line-table {
  display: flex;
  gap: 2px;
  height: auto;
  background: transparent;
}

.tbl-cell {
  flex: 1;
  height: 4px;
  border-radius: 1px;
  background: var(--docsy-surface-muted);
  border: 0.5px solid var(--docsy-border-strong);
}

.doc-title-bar {
  width: 65%;
  height: 5px;
  border-radius: 2px;
  background: var(--docsy-primary);
  margin-bottom: 2px;
}

.format-xlsx .doc-title-bar {
  background: var(--docsy-success);
}
.format-pptx .doc-title-bar {
  background: var(--docsy-accent);
}
.format-html .doc-title-bar {
  background: var(--docsy-token-purple-text);
}

.doc-text-row {
  width: 90%;
  height: 3px;
  border-radius: 1.5px;
  background: var(--docsy-border-strong);
  opacity: 0.75;
  transform-origin: left center;
  animation: ink-draw-x 3.4s ease-in-out infinite 0.5s;
}

.doc-text-row.short {
  width: 60%;
}

.doc-rich-preview {
  margin-top: 3px;
  border-radius: 3px;
  padding: 2px;
  background: var(--docsy-surface-muted);
}

.doc-styled-table {
  display: flex;
  flex-direction: column;
  gap: 1.5px;
}

.tbl-row {
  display: flex;
  gap: 2px;
}

.tbl-row.th span {
  flex: 1;
  height: 3px;
  border-radius: 1px;
  background: color-mix(in srgb, var(--docsy-primary) 42%, var(--docsy-surface-elevated));
}

.format-xlsx .tbl-row.th span {
  background: color-mix(in srgb, var(--docsy-success) 42%, var(--docsy-surface-elevated));
}
.format-pptx .tbl-row.th span {
  background: color-mix(in srgb, var(--docsy-accent) 42%, var(--docsy-surface-elevated));
}
.format-html .tbl-row.th span {
  background: var(--docsy-token-purple-border);
}

.tbl-row.td span {
  flex: 1;
  height: 3px;
  border-radius: 1px;
  background: var(--docsy-border-subtle);
}

.transform-portal {
  position: absolute;
  top: 50%;
  left: 50%;
  width: 140px;
  height: 40px;
  transform: translate(-50%, -50%);
  display: flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
  z-index: 1;
}

.portal-svg {
  width: 100%;
  height: 100%;
  color: color-mix(in srgb, var(--docsy-primary) 38%, transparent);
}

.is-converting .portal-svg {
  color: color-mix(in srgb, var(--docsy-primary) 75%, transparent);
}

.floating-glyphs-svg {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  overflow: visible;
  pointer-events: none;
}

.portal-spark {
  transform-box: fill-box;
  transform-origin: center;
  animation: glyph-pulse 1.6s ease-in-out infinite alternate;
}

.portal-spark.s2 {
  animation-delay: 0.4s;
}
.portal-spark.s3 {
  animation-delay: 0.8s;
}
.portal-spark.s4 {
  animation-delay: 1.2s;
}

.scene-meta {
  display: flex;
  flex-direction: column;
  align-items: center;
  text-align: center;
  width: 100%;
  max-width: min(380px, 100%);
  min-width: 0;
}

.scene-title {
  color: var(--docsy-text-strong);
  font-size: 15px;
  font-weight: 700;
  margin-bottom: 4px;
}

.scene-desc {
  color: var(--docsy-text-muted);
  font-size: 12.5px;
  line-height: 1.5;
  margin: 0 0 12px;
  max-width: 100%;
  overflow-wrap: anywhere;
}

.select-btn {
  font-weight: 600;
  padding: 8px 20px;
  border-radius: var(--docsy-radius);
}

.converting-indicator {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 4px;
}

.pulse-ring {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--docsy-primary);
  box-shadow: 0 0 0 0 var(--docsy-primary);
  animation: pulse-ring-anim 1.4s infinite;
}

.converting-title {
  color: var(--docsy-primary);
  font-size: 14.5px;
  font-weight: 700;
}

.converting-desc {
  color: var(--docsy-text-muted);
  font-size: 12px;
  margin: 0;
}

@keyframes card-float-left {
  0%,
  100% {
    transform: translateY(0) rotate(-4deg);
  }
  50% {
    transform: translateY(-5px) rotate(-2deg);
  }
}

@keyframes card-float-right {
  0%,
  100% {
    transform: translateY(0) rotate(4deg);
  }
  50% {
    transform: translateY(-6px) rotate(6deg);
  }
}

@keyframes ink-draw-x {
  0%,
  100% {
    transform: scaleX(0.92);
    opacity: 0.65;
  }
  50% {
    transform: scaleX(1);
    opacity: 0.9;
  }
}

@keyframes glyph-pulse {
  0% {
    transform: translateY(0) scale(0.85);
    opacity: 0.35;
  }
  100% {
    transform: translateY(-6px) scale(1.15);
    opacity: 1;
  }
}

@keyframes pulse-ring-anim {
  0% {
    transform: scale(0.95);
    box-shadow: 0 0 0 0 color-mix(in srgb, var(--docsy-primary) 70%, transparent);
  }
  70% {
    transform: scale(1);
    box-shadow: 0 0 0 8px transparent;
  }
  100% {
    transform: scale(0.95);
    box-shadow: 0 0 0 0 transparent;
  }
}

@keyframes docsy-result-arrive {
  from {
    opacity: 0.4;
    translate: -8px 4px;
    scale: 0.94;
  }
  to {
    opacity: 1;
    translate: 0 0;
    scale: 1;
  }
}

@media (prefers-reduced-motion: reduce) {
  *,
  *::before,
  *::after {
    animation: none !important;
    transition: none !important;
  }
}
</style>
