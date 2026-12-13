<template>
  <div class="home-view">
    <div class="hero">
      <div class="hero-copy">
        <span class="eyebrow">Docsy Workspace</span>
        <h1>让文档处理，<br />安静地完成。</h1>
        <p class="subtitle">在本地整理证据、转换文档、排版图片和生成文书。文件不离开设备，常用工具始终触手可及。</p>
      </div>
      <div ref="heroArtRef" class="hero-art" :class="{ 'is-motion-paused': !heroMotionActive }">
        <svg class="hero-orbit-svg" viewBox="0 0 280 280" fill="none" aria-hidden="true">
          <circle
            cx="140"
            cy="140"
            r="116"
            stroke="color-mix(in srgb, var(--docsy-primary) 22%, transparent)"
            stroke-width="1"
          />
          <circle
            class="orbit-dash-ring"
            cx="140"
            cy="140"
            r="134"
            stroke="color-mix(in srgb, var(--docsy-primary) 24%, transparent)"
            stroke-width="1.2"
            stroke-dasharray="5 7"
          />
          <g class="orbit-satellite">
            <circle cx="140" cy="6" r="3.5" fill="var(--docsy-accent)" />
          </g>
        </svg>
        <button class="doclet-stage" type="button" aria-label="和 Doclet 打个招呼" @click="greetDoclet">
          <DocletSprite :size="208" :motion="petMotion" :gaze-tracking="!greetingVisible" />
          <span class="doclet-greeting" :class="{ 'is-visible': greetingVisible }" aria-live="polite">{{
            greetingVisible ? petGreeting : ''
          }}</span>
        </button>
      </div>
    </div>

    <div class="section">
      <div class="section-heading">
        <h2>开始处理</h2>
        <span v-if="homeCards.length">选择一个工作空间</span>
      </div>
      <el-empty v-if="!homeCards.length" description="所有工作空间已隐藏" :image-size="64">
        <el-button type="primary" @click="router.push({ name: 'settings', query: { section: 'menu' } })">
          管理主菜单
        </el-button>
      </el-empty>
      <div v-else class="cards">
        <button
          v-for="card in homeCards"
          :key="card.route"
          class="home-card"
          type="button"
          @click="router.push({ name: card.route })"
        >
          <span class="card-topline">
            <span
              class="home-card-icon"
              :style="{ '--home-icon-url': `url(&quot;${homeIconByRoute[card.route]}&quot;)` }"
              aria-hidden="true"
            ></span>
          </span>
          <span class="card-copy">
            <strong>{{ card.title }}</strong>
            <svg class="card-arrow" viewBox="0 0 20 14" fill="none" aria-hidden="true">
              <path
                class="arrow-shaft"
                d="M 2 7 H 16"
                stroke="currentColor"
                stroke-width="1.6"
                stroke-linecap="round"
              />
              <path
                d="M 11.5 2.5 L 16.5 7 L 11.5 11.5"
                stroke="currentColor"
                stroke-width="1.6"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
          </span>
          <span class="card-description">{{ card.description }}</span>
        </button>
      </div>
    </div>
  </div>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import DocletSprite from '../../shared/components/DocletSprite.vue'
import { docletMotionDuration } from '../../shared/docletVideoAssets.js'
import { randomDocletMotion } from '../../shared/docletInteractions.js'
import { getHomeCards } from '../../core/moduleRegistry.js'
import { useAppStore } from '../../stores/app.js'
import { useMotionActivity } from '../../shared/composables/useMotionActivity.js'
import evidenceIconUrl from '../../assets/icons/evidence.svg?url'
import documentsIconUrl from '../../assets/icons/documents.svg?url'
import markdownWordIconUrl from '../../assets/icons/markdown-word.svg?url'
import imageLayoutIconUrl from '../../assets/icons/image-layout.svg?url'
import videoFramesIconUrl from '../../assets/icons/video-frames.svg?url'
import templateIconUrl from '../../assets/icons/template.svg?url'

const router = useRouter()
const heroArtRef = ref(null)
const { active: heroMotionActive } = useMotionActivity(heroArtRef)
const petMotion = ref('greet')
const greetingVisible = ref(false)
const petGreeting = ref('')
let greetingTimer
let previousGreeting = 'greet'
const greetings = [
  { motion: 'greet', text: '我在呢，慢慢来。' },
  { motion: 'celebrate', text: '收到，给你打气！' },
  { motion: 'review', text: '我再仔细看看。' },
  { motion: 'working', text: '认真记下来。' },
  { motion: 'error', text: '咦？再检查一下。' },
  { motion: 'waiting', text: '我想一想。' },
  { motion: 'wink', text: '交给我吧。' },
  { motion: 'stretch', text: '抬抬头，放松一下。' },
  { motion: 'yawn', text: '忙久了，也记得休息。' },
]
function settleDoclet() {
  petMotion.value = 'idle'
  greetingVisible.value = false
}
function greetDoclet() {
  clearTimeout(greetingTimer)
  previousGreeting = randomDocletMotion(previousGreeting)
  const greeting = greetings.find((item) => item.motion === previousGreeting)
  petMotion.value = greeting.motion
  petGreeting.value = greeting.text
  greetingVisible.value = true
  greetingTimer = window.setTimeout(settleDoclet, docletMotionDuration(greeting.motion) + 180)
}
const appStore = useAppStore()
const homeCards = computed(() => getHomeCards(appStore.settings))
const homeIconByRoute = {
  'evidence-pdf': evidenceIconUrl,
  'pdf-tools': documentsIconUrl,
  'markdown-convert': markdownWordIconUrl,
  'image-paddler': imageLayoutIconUrl,
  'video-extract': videoFramesIconUrl,
  template: templateIconUrl,
}

onMounted(() => {
  greetingTimer = window.setTimeout(settleDoclet, 2800)
  void appStore.loadSettings()
})

onBeforeUnmount(() => {
  clearTimeout(greetingTimer)
})
</script>

<style scoped>
.home-view {
  width: min(1120px, calc(100% - 64px));
  margin: 0 auto;
  padding-block: clamp(24px, 5.1dvh, 46px) clamp(30px, 6dvh, 54px);
}

.hero {
  display: grid;
  grid-template-columns: minmax(0, 1.35fr) minmax(280px, 0.65fr);
  min-height: clamp(232px, 34dvh, 300px);
  overflow: hidden;
  background: var(--docsy-surface);
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  box-shadow: var(--docsy-shadow);
}

.hero-copy {
  display: flex;
  flex-direction: column;
  justify-content: center;
  min-width: 0;
  padding-block: clamp(26px, 4.7dvh, 48px);
  padding-inline: clamp(38px, 4.2vw, 54px);
}

.eyebrow {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: clamp(16px, 2.5dvh, 22px);
  color: var(--docsy-accent);
  font-size: 10px;
  font-weight: 760;
  letter-spacing: 0.17em;
  text-transform: uppercase;
}

.eyebrow::before {
  width: 28px;
  height: 1px;
  content: '';
  background: currentColor;
}

.hero h1 {
  margin: 0;
  color: var(--docsy-text-strong);
  font-family: var(--docsy-font-sans);
  font-size: clamp(32px, min(4vw, 6dvh), 54px);
  font-weight: 760;
  letter-spacing: -0.04em;
  line-height: 1.08;
  text-wrap: balance;
}

.subtitle {
  max-width: 520px;
  color: var(--docsy-text-muted);
  font-size: 14px;
  line-height: 1.75;
  margin: clamp(14px, 2.2dvh, 18px) 0 0;
}

.hero-art {
  position: relative;
  display: grid;
  place-items: center;
  min-height: clamp(232px, 34dvh, 300px);
  background: var(--docsy-primary-soft);
  border-left: 1px solid var(--docsy-border-subtle);
  overflow: hidden;
}

.hero-orbit-svg {
  position: absolute;
  width: 280px;
  height: 280px;
  pointer-events: none;
}

.orbit-dash-ring {
  transform-box: fill-box;
  transform-origin: center;
  animation: hero-orbit-spin 28s linear infinite;
}

.orbit-satellite {
  transform-origin: 140px 140px;
  animation: hero-orbit-spin 14s linear infinite reverse;
}

.doclet-stage {
  z-index: 1;
  position: relative;
  display: grid;
  place-items: center;
  padding: 0;
  border: 0;
  border-radius: 20px;
  background: transparent;
  cursor: pointer;
  transition: filter 220ms var(--ease-out);
}
.doclet-stage:focus-visible {
  outline: 2px solid var(--docsy-primary);
  outline-offset: 6px;
}
.doclet-greeting {
  position: absolute;
  top: 4px;
  white-space: nowrap;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  padding: 8px 12px;
  font-size: 12px;
  color: var(--docsy-text-strong);
  background: var(--docsy-surface-elevated);
  box-shadow: var(--docsy-shadow-soft);
  opacity: 0;
  transition: opacity 160ms ease;
  pointer-events: none;
}
.doclet-greeting.is-visible {
  opacity: 1;
}

.hero-art:hover .doclet-stage {
  filter: drop-shadow(0 6px 8px rgba(32, 65, 59, 0.08));
}

.section {
  margin-top: clamp(22px, 4dvh, 34px);
}

.section-heading {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  margin-bottom: 14px;
}

.section-heading h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 700;
  color: var(--docsy-text-strong);
}

.section-heading span {
  color: var(--docsy-text-muted);
  font-size: 11px;
}

.cards {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 300px), 1fr));
  background: var(--docsy-surface-elevated);
  border-top: 1px solid var(--docsy-border-subtle);
  border-left: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  box-shadow: 0 14px 36px rgba(48, 41, 32, 0.06);
  overflow: hidden;
}

.home-card {
  position: relative;
  display: flex;
  flex-direction: column;
  min-height: clamp(136px, 18.5dvh, 184px);
  padding-block: clamp(18px, 2.8dvh, 24px) clamp(17px, 2.5dvh, 22px);
  padding-inline: 24px;
  cursor: pointer;
  text-align: left;
  color: var(--docsy-text-strong);
  border: 0;
  border-right: 1px solid var(--docsy-border-subtle);
  border-bottom: 1px solid var(--docsy-border-subtle);
  border-radius: 0;
  background: var(--docsy-surface-elevated);
  transition:
    color 180ms var(--ease-out),
    background 180ms var(--ease-out),
    transform 140ms var(--ease-out),
    box-shadow 180ms var(--ease-out);
}

.home-card:active {
  transform: translateY(0) scale(0.98);
}

.home-card:focus-visible {
  z-index: 2;
  outline-offset: -4px;
}

.card-topline {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: auto;
}

.home-card-icon {
  display: block;
  width: 64px;
  height: 64px;
  color: var(--docsy-primary);
  background: currentColor;
  mask-image: var(--home-icon-url);
  mask-position: center;
  mask-repeat: no-repeat;
  mask-size: contain;
  -webkit-mask-image: var(--home-icon-url);
  -webkit-mask-position: center;
  -webkit-mask-repeat: no-repeat;
  -webkit-mask-size: contain;
  transition:
    color 180ms var(--ease-out),
    transform 180ms var(--ease-out);
}

.card-copy {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  margin-top: clamp(16px, 2.5dvh, 22px);
}

.card-copy strong {
  font-size: 15px;
  font-weight: 700;
}

.card-arrow {
  width: 20px;
  height: 14px;
  flex: none;
  color: var(--docsy-text-muted);
  transition:
    transform 180ms var(--ease-out),
    color 180ms var(--ease-out);
}

.card-description {
  color: var(--docsy-text-muted);
  font-size: 11px;
  line-height: 1.6;
  margin-top: 6px;
}

@keyframes hero-orbit-spin {
  to {
    transform: rotate(360deg);
  }
}

/* On desktop-sized windows the home view consumes the main viewport instead
   of adding a second page scroll. The cards share whatever height remains
   after the hero and heading; very small windows still fall back to normal
   document scrolling below the desktop breakpoint. */
@media (min-width: 681px) {
  .home-view {
    display: flex;
    height: 100%;
    min-height: 0;
    flex-direction: column;
    overflow: hidden;
  }

  .hero {
    flex: 0 1 clamp(232px, 34dvh, 300px);
    min-height: 0;
  }

  .hero-art {
    min-height: 0;
  }

  .section {
    display: flex;
    min-height: 0;
    flex: 1;
    flex-direction: column;
  }

  .cards {
    display: grid;
    min-height: 0;
    flex: 1;
    grid-auto-rows: minmax(0, 1fr);
  }

  .home-card {
    min-height: 0;
    padding-block: clamp(12px, 1.9dvh, 24px);
  }

  .home-card-icon {
    width: clamp(46px, 6dvh, 64px);
    height: clamp(46px, 6dvh, 64px);
  }

  .card-copy {
    margin-top: clamp(10px, 2dvh, 22px);
  }
}

@media (max-width: 900px) {
  .home-view {
    width: min(100% - 36px, 760px);
    padding-top: clamp(22px, 4dvh, 28px);
  }

  .hero {
    grid-template-columns: 1fr 230px;
  }

  .hero-copy {
    padding: clamp(26px, 4.5dvh, 34px);
  }
}

@media (max-width: 680px) {
  .home-view {
    width: min(100% - 28px, 560px);
    height: auto;
    overflow: visible;
  }

  .hero {
    grid-template-columns: 1fr;
  }

  .hero-art {
    min-height: clamp(180px, 28dvh, 210px);
    border-top: 1px solid var(--docsy-border-subtle);
    border-left: 0;
  }
}

@media (hover: hover) and (pointer: fine) {
  .home-card:hover {
    z-index: 1;
    color: var(--docsy-surface-elevated);
    background: var(--docsy-primary-hover);
    transform: translateY(-2px);
    box-shadow: 0 16px 30px rgba(30, 61, 55, 0.18);
  }

  .home-card:hover .home-card-icon {
    color: var(--docsy-accent-light);
    transform: translateY(-2px) scale(1.06);
  }

  .home-card:hover .card-arrow {
    color: var(--docsy-accent-light);
    transform: translateX(4px);
  }

  .home-card:hover .card-description {
    color: rgba(255, 255, 255, 0.76);
  }
}
</style>
