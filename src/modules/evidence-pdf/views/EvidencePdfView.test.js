import { describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'

let capturedIncomingOptions = null
vi.mock('vue', async (original) => ({
  ...(await original()),
  onMounted: vi.fn(),
  onBeforeUnmount: vi.fn(),
  useSSRContext: () => ({ modules: new Set() }),
}))
vi.mock('../../../core/composables/useToolSection.js', () => ({ useToolSection: vi.fn() }))
vi.mock('../../../core/composables/useIncomingFiles.js', () => ({
  useIncomingFiles: (_id, _handler, options) => {
    capturedIncomingOptions = options
    return { pending: ref(null), error: ref(''), receiving: ref(false), blocked: ref(false), retry: vi.fn(), discard: vi.fn() }
  },
}))
vi.mock('../../../shared/composables/useResponsiveTabs.js', () => ({ useResponsiveTabs: () => ref('top') }))
vi.mock('../../../core/composables/useWorkspacePreferences.js', () => ({
  useWorkspacePreferences: () => ({ start: vi.fn(async () => {}), stop: vi.fn() }),
}))
vi.mock('../../../shared/pdf-tools/composables/useEvidenceFolder.js', () => ({
  useEvidenceFolder: () => ({
    outputMode: ref('per_folder'),
    duplexFiles: ref(false),
    duplexGroups: ref(false),
    evidenceFolder: ref(''),
    customOutputDir: ref(''),
    evidenceGroups: ref([]),
    scanning: ref(false),
    building: ref(false),
    conversionFailures: ref([]),
    groupFailures: ref([]),
    evidenceOutputDir: ref('/old/out'),
    outputPaths: ref(['/old/out/a.pdf']),
    selectEvidenceFolder: vi.fn(),
    selectEvidenceOutputDir: vi.fn(),
    resetEvidenceOutputDir: vi.fn(),
    scanEvidence: vi.fn(),
    buildEvidence: vi.fn(),
    replaceFailedConversion: vi.fn(),
    clearEvidenceFiles: vi.fn(),
    clearEvidenceGroup: vi.fn(),
    removeGroupFile: vi.fn(),
  }),
}))

import EvidencePdfView from './EvidencePdfView.vue'

describe('EvidencePdfView', () => {
  it('clears stale scan outputs on reorder and checks merge, split, scan busy states for incoming files', () => {
    const state = EvidencePdfView.setup({}, { expose: vi.fn() })
    const group = { name: '组1', files: [{ path: '/a.pdf' }, { path: '/b.pdf' }] }

    state.reorderGroupFiles(group, { from: 0, to: 1 })
    expect(group.files.map((f) => f.path)).toEqual(['/b.pdf', '/a.pdf'])
    expect(state.evidenceOutputDir.value).toBe('')
    expect(state.outputPaths.value).toEqual([])

    expect(capturedIncomingOptions.busy()).toBe(false)
    state.scanning.value = true
    expect(capturedIncomingOptions.busy()).toBe(true)
    state.scanning.value = false
    state.building.value = true
    expect(capturedIncomingOptions.busy()).toBe(true)
    state.building.value = false
    state.splitWorkbench.value = { isBusy: () => true }
    expect(capturedIncomingOptions.busy()).toBe(true)
  })
})
