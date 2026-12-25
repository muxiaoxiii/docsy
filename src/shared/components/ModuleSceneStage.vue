<template>
  <div
    class="module-scene-stage"
    :class="[
      `scene--${resolvedScene}`,
      {
        'is-processing': busy || processing,
        'is-motion-paused': !motionActive,
        'is-dragging': dragging,
        'is-celebrating': celebrating,
      },
    ]"
    role="region"
    :aria-label="title || '工作区空态场景'"
  >
    <!-- Animation Canvas Stage -->
    <div
      ref="stageCanvasRef"
      class="stage-canvas"
      :class="{ 'is-nodding': nodActive }"
      aria-hidden="true"
      @pointerdown="handlePointerDown"
    >
      <!-- Ambient Glow Behind Stage -->
      <div class="stage-glow" />

      <!-- Click Ripple Effects -->
      <div v-for="r in ripples" :key="r.id" class="click-ripple" :style="{ left: `${r.x}px`, top: `${r.y}px` }">
        <span class="ripple-wave" />
        <span class="ripple-glyph">{{ r.glyph }}</span>
      </div>

      <!-- Left Source Card -->
      <div class="scene-card source-card" :class="{ 'card-flying': busy || processing }">
        <div class="card-badge-row">
          <span class="card-badge">{{ sceneMeta.sourceBadge }}</span>
          <span class="card-sub-dot" />
        </div>
        <div class="card-content-preview">
          <SceneIllustrations
            :scene="resolvedScene"
            type="source"
            :active="busy || processing || dragging || celebrating"
            :ambient="motionActive && !reduced"
          />
        </div>
        <div class="card-dogear" />
      </div>

      <!-- Center Transformation Stream & Portal -->
      <div class="stage-portal">
        <SceneFlow
          class="stream-svg"
          :active="(busy || processing || dragging) && motionActive"
          :ambient="motionActive && !reduced"
        />

        <svg v-if="busy || processing" class="portal-sparks" viewBox="0 0 140 50" fill="none">
          <path
            class="spark-star s-1"
            d="M 32 10 L 33.8 14.2 L 38 16 L 33.8 17.8 L 32 22 L 30.2 17.8 L 26 16 L 30.2 14.2 Z"
            fill="var(--docsy-primary)"
          />
          <path
            class="spark-star s-2"
            d="M 106 8 L 107.6 11.4 L 111 13 L 107.6 14.6 L 106 18 L 104.4 14.6 L 101 13 L 104.4 11.4 Z"
            fill="var(--docsy-accent)"
          />
          <circle class="spark-star s-3" cx="56" cy="36" r="2.2" fill="var(--docsy-accent)" />
          <circle class="spark-star s-4" cx="88" cy="34" r="1.8" fill="var(--docsy-primary)" />
        </svg>
      </div>

      <!-- Doclet Mascot in Center -->
      <div class="stage-mascot">
        <DocletSprite :interactive="false" :size="112" :motion="mascotMotion" :gaze-tracking="!nodActive" />
      </div>

      <!-- Right Target Result Card -->
      <div class="scene-card target-card" :class="{ 'card-received': busy || processing }">
        <div class="card-badge-row">
          <span class="card-badge badge-target">{{ sceneMeta.targetBadge }}</span>
          <span class="card-sub-dot is-target" />
        </div>
        <div class="card-content-preview">
          <SceneIllustrations
            :scene="resolvedScene"
            type="target"
            :active="busy || processing || dragging || celebrating"
            :ambient="motionActive && !reduced"
          />
        </div>
        <div class="card-dogear" />
      </div>
    </div>

    <!-- Descriptive Text & Main Action CTA -->
    <div class="stage-meta">
      <template v-if="busy || processing">
        <div class="meta-busy-row">
          <span class="pulse-spark" />
          <strong class="meta-busy-title">{{ progressText || sceneMeta.busyTitle }}</strong>
        </div>
        <p class="meta-desc">{{ sceneMeta.busyDesc }}</p>
      </template>
      <template v-else>
        <strong class="meta-title">{{ title || sceneMeta.defaultTitle }}</strong>
        <p class="meta-desc">{{ description || sceneMeta.defaultDesc }}</p>
        <div v-if="showAction || $slots.actions" class="meta-actions">
          <slot name="actions">
            <el-button
              v-if="actionLabel || sceneMeta.actionLabel"
              type="primary"
              plain
              size="default"
              class="stage-cta-btn"
              @click="$emit('action')"
            >
              {{ actionLabel || sceneMeta.actionLabel }}
            </el-button>
          </slot>
        </div>
      </template>
    </div>
  </div>
</template>

<script setup>
import { computed, ref, onBeforeUnmount } from 'vue'
import { useMotionActivity } from '../composables/useMotionActivity.js'
import SceneFlow from './SceneFlow.vue'
import DocletSprite from './DocletSprite.vue'
import { useDocletClickAction } from '../composables/useDocletClickAction.js'
import SceneIllustrations from './SceneIllustrations.vue'

const props = defineProps({
  scene: {
    type: String,
    default: 'generic',
    validator: (v) =>
      [
        'generic',
        'pdf-unlock',
        'pdf-merge',
        'pdf-split',
        'pdf-compress',
        'pdf-anticopy',
        'pdf-extract',
        'pdf-crop',
        'pdf-watermark',
        'pdf-long-slice',
        'evidence',
        'template',
        'image-paddler',
        'video-extract',
        'markdown',
      ].includes(v),
  },
  busy: { type: Boolean, default: false },
  processing: { type: Boolean, default: false },
  dragging: { type: Boolean, default: false },
  celebrating: { type: Boolean, default: false },
  progressText: { type: String, default: '' },
  title: { type: String, default: '' },
  description: { type: String, default: '' },
  actionLabel: { type: String, default: '' },
  showAction: { type: Boolean, default: true },
})

defineEmits(['action'])

const resolvedScene = computed(() => props.scene || 'generic')

const stageCanvasRef = ref(null)
const { active: motionActive, reduced } = useMotionActivity(stageCanvasRef)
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
  if (props.busy || props.processing || props.celebrating || props.dragging) return
  if (reduced.value || !motionActive.value || e.button !== 0 || ripples.value.length >= 6) return
  if (!stageCanvasRef.value) return
  const rect = stageCanvasRef.value.getBoundingClientRect()
  const x = Math.round(e.clientX - rect.left)
  const y = Math.round(e.clientY - rect.top)
  const id = Date.now() + Math.random()
  const glyphs = ['✦', '❖', '◈', '⊹']
  const randomGlyph = glyphs[Math.floor(Math.random() * glyphs.length)]
  ripples.value.push({ id, x, y, glyph: randomGlyph })
  later(() => {
    ripples.value = ripples.value.filter((r) => r.id !== id)
  }, 850)

  playClickMotion()
}

const mascotMotion = computed(() => {
  if (props.celebrating) return 'celebrate'
  if (props.busy || props.processing)
    return ['pdf-merge', 'pdf-compress', 'template', 'image-paddler'].includes(resolvedScene.value)
      ? 'working'
      : 'review'
  if (props.dragging) return 'greet'
  if (nodActive.value) return clickMotion.value
  return 'look'
})

const SCENE_CONFIGS = {
  'pdf-unlock': {
    sourceBadge: '加密 PDF',
    targetBadge: '已解锁',
    busyTitle: '正在分析解除安全限制…',
    busyDesc: '移除打印、复制或编辑限制，生成免密可用 PDF',
    defaultTitle: '选择或拖入加密 PDF',
    defaultDesc: '批量解除密码保护与打印限制，保持原文档版式与矢量清晰度',
    actionLabel: '选择加密文件',
  },
  'pdf-merge': {
    sourceBadge: '多份文档',
    targetBadge: '合订 PDF',
    busyTitle: 'Doclet 正在装订合并文档…',
    busyDesc: '按所选顺序合并文档，并应用已设置的合并选项',
    defaultTitle: '添加需要合并的文档',
    defaultDesc: '按顺序合并 PDF；Word 自动转换，图片经预览确认后加入',
    actionLabel: '添加文件',
  },
  'pdf-split': {
    sourceBadge: '合并 PDF',
    targetBadge: '多份章节',
    busyTitle: 'Doclet 正在按页段拆分…',
    busyDesc: '按设定的页码范围导出多个独立 PDF 文件',
    defaultTitle: '选择需要拆分的 PDF',
    defaultDesc: '按页码范围、章节边界或固定页数拆分为多个独立 PDF 文件',
    actionLabel: '选择 PDF 文件',
  },
  'pdf-compress': {
    sourceBadge: '原始 PDF',
    targetBadge: '瘦身 PDF',
    busyTitle: 'Doclet 正在智能压缩文档…',
    busyDesc: '按所选的无损优化或图片压缩设置处理文档',
    defaultTitle: '拖入大体积 PDF 文件',
    defaultDesc: '按所选参数压缩 PDF；体积变化和图片清晰度取决于原文件与压缩设置',
    actionLabel: '添加文件',
  },
  'pdf-anticopy': {
    sourceBadge: '普通 PDF',
    targetBadge: '防护 PDF',
    busyTitle: 'Doclet 正在注入防复制层…',
    busyDesc: '按所选模式处理文本，降低直接复制或提取文字的便利性',
    defaultTitle: '添加需保护的 PDF 文档',
    defaultDesc: '按所选模式限制直接复制；无法保证阻止截图或 OCR，处理后请核对阅读效果',
    actionLabel: '添加文件',
  },
  'pdf-watermark': {
    sourceBadge: '含水印 PDF',
    targetBadge: '洁净 PDF',
    busyTitle: 'Doclet 正在识别与清除水印…',
    busyDesc: '分析标准水印与内容流重复对象，按所选候选项移除水印',
    defaultTitle: '选择需要检测水印的 PDF',
    defaultDesc: '支持标准水印及直接嵌入页面内容流的非标准文字、图片和半透明水印',
    actionLabel: '选择 PDF 文件',
  },
  'pdf-long-slice': {
    sourceBadge: '长图 / PDF',
    targetBadge: 'A4 打印件',
    busyTitle: 'Doclet 正在智能切片分页…',
    busyDesc: '智能避让文字与缝隙，按 A4 纸张排版生成易打印文档',
    defaultTitle: '添加长截图或长图 PDF',
    defaultDesc: '支持长截图和单页、多页 PDF，寻找空白切线并按 A4 分页打印',
    actionLabel: '选择长图文件',
  },
  'pdf-crop': {
    sourceBadge: '原始页面',
    targetBadge: '裁剪页面',
    busyTitle: '正在裁剪页面…',
    busyDesc: '保留所选区域，生成新的 PDF 文件',
    defaultTitle: '选择需要裁剪的 PDF',
    defaultDesc: '拖动边框选择保留区域，可应用到当前页或指定页面',
    actionLabel: '选择 PDF 文件',
  },
  'pdf-extract': {
    sourceBadge: '源 PDF',
    targetBadge: '目标页面',
    busyTitle: 'Doclet 正在定向提取页面…',
    busyDesc: '按指定页码范围生成新的 PDF 文件',
    defaultTitle: '选择需要提取的 PDF',
    defaultDesc: '支持灵活输入单页或连续页码范围（如 3, 7, 12-15），独立快速导出',
    actionLabel: '选择 PDF 文件',
  },
  evidence: {
    sourceBadge: '证据材料',
    targetBadge: '证据册',
    busyTitle: 'Doclet 正在处理证据页段…',
    busyDesc: '按所选页段、纸张及页眉页脚规则处理证据材料',
    defaultTitle: '导入证据 PDF 或材料',
    defaultDesc: '导入材料后划分页段，设置纸张、页码和页眉页脚，再导出 PDF',
    actionLabel: '选择证据文件',
  },
  template: {
    sourceBadge: 'Word 蓝图',
    targetBadge: '生成文书',
    busyTitle: 'Doclet 正在装配文书模板…',
    busyDesc: '智能解析标黄占位符，匹配数据自动批量生成',
    defaultTitle: '导入 Word 模板文件',
    defaultDesc: '把需要替换的文字或勾选符号标黄后导入，Docsy 自动识别为模板字段',
    actionLabel: '选择 Word 模板',
  },
  'image-paddler': {
    sourceBadge: '原始照片',
    targetBadge: '画框排版',
    busyTitle: 'Doclet 正在调整白边与画框…',
    busyDesc: '计算对齐尺寸、应用精工留白与专业相框边距',
    defaultTitle: '添加待排版图片',
    defaultDesc: '批量添加图片，为相片增加考究白边与统一尺寸，提升视觉格调',
    actionLabel: '选择图片',
  },
  'video-extract': {
    sourceBadge: '源视频',
    targetBadge: '帧图片',
    busyTitle: 'Doclet 正在扫描视频时间轴…',
    busyDesc: '按设置的频率或时间间隔提取视频帧',
    defaultTitle: '选择或拖入视频文件',
    defaultDesc: '设置时间范围、抽帧频率或间隔，批量导出图片',
    actionLabel: '选择视频',
  },
  generic: {
    sourceBadge: '待处理',
    targetBadge: '输出件',
    busyTitle: 'Doclet 正在处理中…',
    busyDesc: '正在执行文档操作，请稍候',
    defaultTitle: '选择或拖入文件',
    defaultDesc: '将文件拖拽至此区域或点击下方按钮添加',
    actionLabel: '添加文件',
  },
}

const sceneMeta = computed(() => SCENE_CONFIGS[resolvedScene.value] || SCENE_CONFIGS.generic)
</script>

<style scoped>
.module-scene-stage {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  width: 100%;
  height: 100%;
  min-height: 280px;
  padding: 28px 20px;
  box-sizing: border-box;
  text-align: center;
  user-select: none;
  position: relative;
  overflow: hidden;
}

.stage-canvas {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 16px;
  width: 100%;
  max-width: 480px;
  margin-bottom: 20px;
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

.stage-glow {
  position: absolute;
  inset: -16px 20px;
  border-radius: 50%;
  background: radial-gradient(
    ellipse at center,
    color-mix(in srgb, var(--docsy-primary) 13%, transparent) 0%,
    transparent 72%
  );
  filter: blur(24px);
  pointer-events: none;
  z-index: 0;
  transition: background 0.4s ease;
}

.is-processing .stage-glow {
  background: radial-gradient(
    ellipse at center,
    color-mix(in srgb, var(--docsy-primary) 26%, transparent) 0%,
    transparent 72%
  );
}

.scene-card {
  position: relative;
  z-index: 2;
  width: 92px;
  height: 116px;
  padding: 8px 9px;
  box-sizing: border-box;
  background: var(--docsy-surface-elevated);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  box-shadow: var(--docsy-shadow-soft);
  display: flex;
  flex-direction: column;
  transition:
    transform 0.35s var(--ease-out),
    box-shadow 0.3s ease;
  flex-shrink: 0;
}

.source-card {
  animation: float-source 4.8s ease-in-out infinite;
}

.target-card {
  animation: float-target 5.2s ease-in-out infinite 0.5s;
}

.is-dragging .source-card {
  animation: none;
  transform: translateY(-8px) scale(1.04) rotate(-6deg);
  box-shadow: 0 12px 28px color-mix(in srgb, var(--docsy-primary) 18%, transparent);
}

.is-dragging .target-card {
  animation: none;
  transform: translateY(-6px) scale(1.03) rotate(5deg);
}

.card-flying {
  animation: fly-source 1.8s ease-in-out infinite alternate !important;
}

.card-received {
  animation: pulse-target 1.8s ease-in-out infinite alternate 0.9s !important;
}

.is-celebrating .target-card {
  animation: docsy-result-arrive 460ms cubic-bezier(0.2, 0.9, 0.3, 1.2) 1;
}

@keyframes float-source {
  0%,
  100% {
    transform: translateY(0) rotate(-3deg);
  }
  50% {
    transform: translateY(-5px) rotate(-1.5deg);
  }
}

@keyframes float-target {
  0%,
  100% {
    transform: translateY(0) rotate(3deg);
  }
  50% {
    transform: translateY(-5px) rotate(4.5deg);
  }
}

@keyframes fly-source {
  0% {
    transform: translateY(0) rotate(-3deg) scale(1);
  }
  100% {
    transform: translateY(-8px) rotate(1deg) scale(1.04);
  }
}

@keyframes pulse-target {
  0% {
    transform: translateY(0) rotate(3deg) scale(1);
  }
  100% {
    transform: translateY(-7px) rotate(-1deg) scale(1.05);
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

.card-badge-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 5px;
}

.card-badge {
  font-size: 9.5px;
  font-weight: 700;
  color: var(--docsy-text-muted);
  letter-spacing: -0.2px;
  white-space: nowrap;
}

.badge-target {
  color: var(--docsy-primary);
}

.card-sub-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--docsy-accent);
  opacity: 0.72;
}

.card-sub-dot.is-target {
  background: var(--docsy-primary);
}

.card-dogear {
  position: absolute;
  top: 0;
  right: 0;
  width: 14px;
  height: 14px;
  background: linear-gradient(135deg, transparent 50%, color-mix(in srgb, var(--docsy-text) 10%, transparent) 50%);
  border-bottom-left-radius: 4px;
  pointer-events: none;
}

.card-content-preview {
  display: flex;
  flex-direction: column;
  gap: 5px;
  flex: 1;
  min-height: 0;
}

.stage-portal {
  position: absolute;
  top: 50%;
  left: 50%;
  transform: translate(-50%, -50%);
  width: 140px;
  height: 50px;
  pointer-events: none;
  z-index: 1;
}

.stream-svg {
  width: 100%;
  height: 100%;
  color: color-mix(in srgb, var(--docsy-primary) 36%, transparent);
}

.portal-sparks {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  overflow: visible;
}

.spark-star {
  transform-box: fill-box;
  transform-origin: center;
  animation: spark-fly 1.8s ease-in-out infinite;
  opacity: 0;
}

.spark-star.s-2 {
  animation-delay: 0.45s;
}
.spark-star.s-3 {
  animation-delay: 0.9s;
}
.spark-star.s-4 {
  animation-delay: 1.35s;
}

@keyframes spark-fly {
  0% {
    transform: translateY(4px) scale(0.6);
    opacity: 0;
  }
  40% {
    transform: translateY(-4px) scale(1.1);
    opacity: 0.95;
  }
  100% {
    transform: translateY(-10px) scale(0.75);
    opacity: 0;
  }
}

.stage-mascot {
  position: relative;
  z-index: 3;
  display: flex;
  flex-direction: column;
  align-items: center;
  transform: translate3d(calc(var(--look-x, 0) * 8px), calc(var(--look-y, 0) * 5px), 0)
    rotate(calc(var(--look-x, 0) * 6deg));
  transition: transform 0.25s cubic-bezier(0.2, 0.8, 0.4, 1);
}

.is-nodding .stage-mascot {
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

.stage-meta {
  display: flex;
  flex-direction: column;
  align-items: center;
  max-width: 440px;
  z-index: 2;
}

.meta-title {
  font-size: 15px;
  font-weight: 700;
  color: var(--docsy-text-strong);
  margin-bottom: 6px;
  letter-spacing: -0.2px;
}

.meta-desc {
  margin: 0;
  font-size: 13px;
  line-height: 1.55;
  color: var(--docsy-text-muted);
  max-width: 400px;
}

.meta-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: center;
  gap: 8px;
  margin-top: 14px;
}

.meta-actions :deep(.el-button + .el-button) {
  margin-left: 0;
}

.stage-cta-btn {
  padding: 8px 22px;
  font-weight: 600;
  border-radius: var(--docsy-radius);
}

.meta-busy-row {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}

.pulse-spark {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--docsy-primary);
  box-shadow: 0 0 0 0 color-mix(in srgb, var(--docsy-primary) 60%, transparent);
  animation: spark-pulse 1.4s infinite;
}

@keyframes spark-pulse {
  0% {
    transform: scale(0.95);
    box-shadow: 0 0 0 0 color-mix(in srgb, var(--docsy-primary) 70%, transparent);
  }
  70% {
    transform: scale(1.1);
    box-shadow: 0 0 0 8px color-mix(in srgb, var(--docsy-primary) 0%, transparent);
  }
  100% {
    transform: scale(0.95);
    box-shadow: 0 0 0 0 color-mix(in srgb, var(--docsy-primary) 0%, transparent);
  }
}

.meta-busy-title {
  font-size: 14.5px;
  font-weight: 700;
  color: var(--docsy-primary);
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
