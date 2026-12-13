import { watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

// Consume each shortcut once so returning to a cached workspace preserves manual tab changes.
export function useToolSection(name, activeTab, allowed, ready) {
  const route = useRoute()
  const router = useRouter()
  watch(
    () => [route.name, route.query.section, ready?.value ?? true],
    ([current, section, loaded]) => {
      if (!loaded || current !== name || !allowed.includes(section)) return
      activeTab.value = section
      const query = { ...route.query }
      delete query.section
      router.replace({ name, query })
    },
    { immediate: true },
  )
}
