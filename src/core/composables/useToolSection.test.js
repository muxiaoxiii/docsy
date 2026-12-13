import { expect, it, vi } from 'vitest'
import { effectScope, nextTick, reactive, ref } from 'vue'
import { useToolSection } from './useToolSection.js'

const replace = vi.fn()
const route = reactive({ name: 'evidence-pdf', query: { section: 'split', source: 'qa' } })
vi.mock('vue-router', () => ({
  useRoute: () => route,
  useRouter: () => ({ replace }),
}))

it('applies a shortcut after preference restoration without losing other query values', async () => {
  const scope = effectScope()
  const active = ref('merge')
  const ready = ref(false)
  scope.run(() => useToolSection('evidence-pdf', active, ['merge', 'split', 'scan'], ready))
  expect(replace).not.toHaveBeenCalled()
  active.value = 'scan'
  ready.value = true
  await nextTick()
  expect(active.value).toBe('split')
  expect(replace).toHaveBeenCalledWith({ name: 'evidence-pdf', query: { source: 'qa' } })
  route.name = 'settings'
  route.query.section = 'merge'
  await nextTick()
  expect(active.value).toBe('split')
  scope.stop()
})
