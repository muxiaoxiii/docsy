import { onBeforeUnmount, onMounted, ref } from 'vue'

export function useResponsiveTabs() {
  const tabPosition = ref('left')
  let media
  const sync = () => {
    tabPosition.value = media?.matches ? 'top' : 'left'
  }
  onMounted(() => {
    if (typeof window === 'undefined' || !window.matchMedia) return
    media = window.matchMedia('(max-width: 1200px)')
    sync()
    media.addEventListener('change', sync)
  })
  onBeforeUnmount(() => media?.removeEventListener('change', sync))
  return tabPosition
}
