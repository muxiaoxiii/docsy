<template>
  <svg
    class="scene-flow"
    :class="{ 'is-active': active, 'is-ambient': ambient }"
    viewBox="0 0 120 40"
    fill="none"
    aria-hidden="true"
  >
    <path
      class="scene-flow-track"
      d="M 10 20 C 40 6, 80 34, 110 20"
      stroke="currentColor"
      stroke-width="1.8"
      stroke-dasharray="4 4"
      stroke-linecap="round"
    />
    <g v-if="active || ambient" class="scene-flow-motes">
      <circle class="mote mote-1" r="2.8" />
      <circle class="mote mote-2" r="2.2" />
      <circle v-if="active" class="mote mote-3" r="2" />
    </g>
  </svg>
</template>

<script setup>
defineProps({
  active: { type: Boolean, default: false },
  ambient: { type: Boolean, default: true },
})
</script>

<style scoped>
.scene-flow {
  width: 100%;
  height: 100%;
  overflow: visible;
}

.scene-flow-track {
  stroke-dashoffset: 0;
  opacity: 0.55;
  transition: opacity 0.3s ease;
}

.scene-flow.is-ambient .scene-flow-track {
  animation: scene-flow-dash 3.2s linear infinite;
}

.scene-flow.is-active .scene-flow-track {
  opacity: 0.92;
  animation: scene-flow-dash 1.3s linear infinite;
}

.mote {
  fill: var(--docsy-primary);
  opacity: 0;
}

.scene-flow.is-ambient .mote {
  animation: scene-flow-travel 3.6s linear infinite;
}

.scene-flow.is-active .mote {
  animation: scene-flow-travel 1.9s linear infinite;
}

.mote-2 {
  fill: var(--docsy-accent);
  animation-delay: -1.8s !important;
}

.scene-flow.is-active .mote-2 {
  animation-delay: -0.63s !important;
}

.mote-3 {
  fill: var(--docsy-primary);
  animation-delay: -1.26s !important;
}

@keyframes scene-flow-dash {
  to {
    stroke-dashoffset: -16;
  }
}

@keyframes scene-flow-travel {
  0% {
    transform: translate(10px, 20px) scale(0.75);
    opacity: 0;
  }
  15% {
    opacity: 0.85;
  }
  35% {
    transform: translate(42px, 15px) scale(1);
  }
  65% {
    transform: translate(78px, 25px) scale(1);
  }
  85% {
    opacity: 0.85;
  }
  100% {
    transform: translate(110px, 20px) scale(0.75);
    opacity: 0;
  }
}

@media (prefers-reduced-motion: reduce) {
  .scene-flow-track {
    animation: none !important;
  }
  .scene-flow-motes {
    display: none;
  }
}
</style>
