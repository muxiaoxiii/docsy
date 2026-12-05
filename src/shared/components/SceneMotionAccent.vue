<template>
  <svg
    class="scene-motion-accent"
    :class="{ 'is-active': active }"
    viewBox="0 0 100 120"
    fill="none"
    aria-hidden="true"
  >
    <g
      v-if="scene === 'pdf-unlock'"
      class="unlock-turn"
      stroke="currentColor"
      stroke-width="2.2"
      stroke-linecap="round"
    >
      <path d="M 66 87 V 79 A 7 7 0 0 1 80 79" />
      <rect x="62" y="87" width="22" height="17" rx="4" fill="var(--docsy-surface-elevated)" />
      <path d="M 73 93 V 98" />
    </g>
    <g
      v-else-if="scene === 'pdf-compress'"
      stroke="currentColor"
      stroke-width="2"
      stroke-linecap="round"
      stroke-linejoin="round"
    >
      <path class="press-left" d="M 4 50 H 18 M 13 45 L 18 50 L 13 55" />
      <path class="press-right" d="M 96 70 H 82 M 87 65 L 82 70 L 87 75" />
    </g>
    <g
      v-else-if="scene === 'pdf-split'"
      class="split-sweep"
      stroke="var(--docsy-accent)"
      stroke-width="2"
      stroke-linecap="round"
    >
      <path d="M 10 60 H 90" stroke-dasharray="4 4" />
      <circle cx="14" cy="60" r="2.2" fill="var(--docsy-accent)" stroke="none" />
    </g>
    <g
      v-else-if="scene === 'pdf-crop'"
      class="crop-pulse"
      stroke="currentColor"
      stroke-width="2"
      stroke-linecap="round"
    >
      <path d="M 20 38 V 28 H 30 M 70 28 H 80 V 38 M 20 79 V 89 H 30 M 70 89 H 80 V 79" />
    </g>
    <g
      v-else-if="scene === 'pdf-merge' || scene === 'evidence'"
      class="binding"
      stroke="currentColor"
      stroke-width="2.2"
      stroke-linecap="round"
    >
      <path d="M 22 30 H 30 M 22 47 H 30 M 22 64 H 30 M 22 81 H 30" />
    </g>
    <g
      v-else-if="scene === 'image-paddler'"
      class="align-guides"
      stroke="currentColor"
      stroke-width="1.2"
      stroke-dasharray="3 3"
    >
      <path d="M 8 18 H 92 M 8 100 H 92 M 20 8 V 112 M 80 8 V 112" />
    </g>
    <g
      v-else-if="scene === 'video-extract'"
      class="capture-frame"
      stroke="var(--docsy-accent)"
      stroke-width="2.2"
      stroke-linecap="round"
    >
      <path d="M 14 42 V 28 H 28 M 72 28 H 86 V 42 M 14 78 V 92 H 28 M 72 92 H 86 V 78" />
    </g>
    <g
      v-else-if="scene === 'pdf-anticopy'"
      class="shield-trace"
      stroke="currentColor"
      stroke-width="2.2"
      stroke-linecap="round"
      stroke-linejoin="round"
    >
      <path pathLength="1" d="M 50 40 L 69 47 V 64 Q 69 79 50 87 Q 31 79 31 64 V 47 Z M 40 62 L 48 70 L 61 55" />
    </g>
    <g v-else-if="scene === 'pdf-extract'" class="extract-sheet" stroke="currentColor" stroke-width="1.8">
      <rect x="48" y="40" width="34" height="48" rx="3" fill="var(--docsy-surface-elevated)" />
      <path d="M 55 52 H 75 M 55 61 H 72 M 55 70 H 68" stroke-linecap="round" />
    </g>
    <g
      v-else-if="scene === 'template' || scene === 'markdown'"
      class="writing-lines"
      stroke="currentColor"
      stroke-width="2.5"
      stroke-linecap="round"
    >
      <path pathLength="1" d="M 25 42 H 70 M 25 56 H 62 M 25 70 H 74" />
    </g>
    <g v-else class="scan-line" stroke="var(--docsy-accent)" stroke-width="1.8" stroke-linecap="round">
      <path d="M 18 40 H 82" />
      <path d="M 18 36 V 44 M 82 36 V 44" />
    </g>
  </svg>
</template>

<script setup>
defineProps({
  scene: { type: String, default: 'generic' },
  active: { type: Boolean, default: false },
})
</script>

<style scoped>
.scene-motion-accent {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  max-height: 108px;
  margin: auto;
  color: var(--docsy-primary);
  opacity: 0.45;
  pointer-events: none;
  transition: opacity 0.28s ease;
}

.scene-motion-accent.is-active {
  opacity: 0.92;
}

.unlock-turn {
  transform-box: fill-box;
  transform-origin: center;
  animation: unlock-turn 2.6s ease-in-out infinite;
}
.press-left {
  animation: press-left 2.2s ease-in-out infinite;
}
.press-right {
  animation: press-right 2.2s ease-in-out infinite;
}
.split-sweep path {
  animation: split-dash 2s linear infinite;
}
.crop-pulse {
  transform-box: fill-box;
  transform-origin: center;
  animation: crop-breathe 2.6s ease-in-out infinite;
}
.binding {
  animation: bind-pages 2.4s ease-in-out infinite;
}
.align-guides {
  animation: align-guides 2.6s ease-in-out infinite;
}
.capture-frame {
  transform-box: fill-box;
  transform-origin: center;
  animation: capture-frame 2.8s ease-in-out infinite;
}
.shield-trace path,
.writing-lines path {
  stroke-dasharray: 1;
  animation: draw-lines 3.2s ease-in-out infinite;
}
.extract-sheet {
  animation: extract-sheet 2.8s ease-in-out infinite;
}
.scan-line {
  animation: scan-line 2.8s ease-in-out infinite;
}

.scene-motion-accent.is-active .unlock-turn,
.scene-motion-accent.is-active .press-left,
.scene-motion-accent.is-active .press-right,
.scene-motion-accent.is-active .binding,
.scene-motion-accent.is-active .align-guides,
.scene-motion-accent.is-active .capture-frame,
.scene-motion-accent.is-active .shield-trace path,
.scene-motion-accent.is-active .writing-lines path,
.scene-motion-accent.is-active .extract-sheet,
.scene-motion-accent.is-active .scan-line {
  animation-duration: 1.5s;
}

@keyframes unlock-turn {
  0%,
  100% {
    rotate: 0deg;
  }
  45%,
  75% {
    rotate: -14deg;
  }
}
@keyframes press-left {
  0%,
  100% {
    translate: -3px 0;
    opacity: 0.35;
  }
  50% {
    translate: 2px 0;
    opacity: 1;
  }
}
@keyframes press-right {
  0%,
  100% {
    translate: 3px 0;
    opacity: 0.35;
  }
  50% {
    translate: -2px 0;
    opacity: 1;
  }
}
@keyframes split-dash {
  to {
    stroke-dashoffset: -16;
  }
}
@keyframes crop-breathe {
  0%,
  100% {
    scale: 1.04;
    opacity: 0.4;
  }
  50% {
    scale: 0.96;
    opacity: 0.95;
  }
}
@keyframes bind-pages {
  0%,
  100% {
    translate: -4px 0;
    opacity: 0.25;
  }
  45%,
  80% {
    translate: 0 0;
    opacity: 0.9;
  }
}
@keyframes align-guides {
  0%,
  100% {
    translate: 0 3px;
    opacity: 0.25;
  }
  50% {
    translate: 0 0;
    opacity: 0.8;
  }
}
@keyframes capture-frame {
  0%,
  100% {
    scale: 1.08;
    opacity: 0.3;
  }
  45%,
  60% {
    scale: 0.98;
    opacity: 0.95;
  }
}
@keyframes draw-lines {
  0% {
    stroke-dashoffset: 1;
    opacity: 0.2;
  }
  60%,
  88% {
    stroke-dashoffset: 0;
    opacity: 0.85;
  }
  100% {
    stroke-dashoffset: 0;
    opacity: 0.2;
  }
}
@keyframes extract-sheet {
  0% {
    translate: -8px 2px;
    opacity: 0.15;
  }
  40%,
  75% {
    translate: 2px -2px;
    opacity: 0.9;
  }
  100% {
    translate: 8px -6px;
    opacity: 0.15;
  }
}
@keyframes scan-line {
  0%,
  100% {
    translate: 0 0;
    opacity: 0.25;
  }
  50% {
    translate: 0 36px;
    opacity: 0.8;
  }
}
@media (prefers-reduced-motion: reduce) {
  .scene-motion-accent {
    display: none;
  }
}
</style>
