import { describe, expect, it, vi } from 'vitest'
import { reactive } from 'vue'
vi.mock('vue', async (original) => ({ ...(await original()), useSSRContext: () => ({ modules: new Set() }) }))
import Fields from './HeaderFooterRuleFields.vue'
import {
  createDefaultHeaderGroup,
  createDefaultFooterTextGroup,
  createDefaultPageNumberGroup,
} from '../composables/useEvidencePdfSession.js'

describe('header/footer settings', () => {
  it('updates and records the visible fallback group when its selected ID is stale', () => {
    const group = createDefaultHeaderGroup()
    const props = reactive({
      headerGroups: [group],
      selectedHeaderGroupId: 'missing',
      pageNumberGroups: [],
      numberingDefaults: {},
      files: [],
    })
    const emit = vi.fn()
    const state = Fields.setup(props, { emit, expose: vi.fn() })
    state.applyHeaderOverrides({ '/a.pdf': '单独页眉' })
    expect(emit).toHaveBeenCalledWith('update:headerGroups', [
      expect.objectContaining({ id: group.id, fileHeaderOverrides: { '/a.pdf': '单独页眉' } }),
    ])
    expect(emit).toHaveBeenCalledWith(
      'header-group-edit',
      expect.objectContaining({
        before: expect.objectContaining({ id: group.id }),
        after: expect.objectContaining({ fileHeaderOverrides: { '/a.pdf': '单独页眉' } }),
      }),
    )
  })
  it('only warns about overlapping sections that are actually enabled', () => {
    const props = reactive({
      headerGroups: [createDefaultHeaderGroup()],
      selectedHeaderGroupId: 'h1',
      headerInsertEnabled: true,
      footerTextGroups: [{ ...createDefaultFooterTextGroup(), text: '页脚文字' }],
      selectedFooterTextGroupId: 'ft1',
      footerInsertEnabled: false,
      pageNumberGroups: [createDefaultPageNumberGroup()],
      selectedPageNumberGroupId: 'pn1',
      pageNumberEnabled: false,
      numberingDefaults: {},
      headerMode: 'filename',
      files: [],
    })
    const state = Fields.setup(props, { emit: vi.fn(), expose: vi.fn() })
    expect(state.overlapWarnings.value).toEqual([])
    props.footerInsertEnabled = true
    props.pageNumberEnabled = true
    expect(state.overlapWarnings.value).toHaveLength(1)
    props.footerInsertEnabled = false
    expect(state.overlapWarnings.value).toEqual([])
  })

  it('captures initial history snapshot and preserves redo stack across undo restore', async () => {
    vi.useFakeTimers()
    try {
      const { nextTick } = await import('vue')
      const props = reactive({
        headerGroups: [createDefaultHeaderGroup()],
        selectedHeaderGroupId: 'h1',
        headerInsertEnabled: true,
        headerMode: 'filename',
        headerText: '',
        headerPrefix: '',
        headerSuffix: '',
        headerAlign: 'right',
        headerFontSize: 10,
        headerFontFamily: 'auto',
        headerMarginMm: 10,
        headerOffsetXMm: 0,
        headerColor: '#000000',
        footerTextGroups: [createDefaultFooterTextGroup()],
        selectedFooterTextGroupId: 'ft1',
        footerInsertEnabled: false,
        footerTextContent: '',
        footerTextAlign: 'left',
        footerTextFontSize: 9,
        footerTextFontFamily: 'auto',
        footerTextMarginMm: 10,
        footerTextOffsetXMm: 0,
        footerTextColor: '#000000',
        pageNumberGroups: [createDefaultPageNumberGroup()],
        selectedPageNumberGroupId: 'pn1',
        pageNumberEnabled: false,
        pageNumberSequence: 'continuous',
        pageNumberStyle: 'arabic',
        pageNumberTemplate: '{page}',
        pageNumberRegion: 'footer',
        pageNumberAlign: 'center',
        pageNumberFontSize: 9,
        pageNumberFontFamily: 'auto',
        pageNumberMarginMm: 10,
        pageNumberOffsetXMm: 0,
        pageNumberColor: '#000000',
        numberingDefaults: { evidenceStart: 1, pageStart: 5 },
        files: [],
      })
      const emit = vi.fn((event, val) => {
        if (event.startsWith('update:')) {
          const key = event.slice('update:'.length)
          props[key] = val
        }
      })
      const state = Fields.setup(props, { emit, expose: vi.fn() })
      await nextTick()
      // First edit should be undoable
      props.headerFontSize = 14
      await nextTick()
      vi.advanceTimersByTime(600)
      expect(state.headerHistory.canUndo.value).toBe(true)
      state.headerHistory.undo()
      await nextTick()
      expect(props.headerFontSize).toBe(10)
      // Redo stack must survive past the 500ms debounce window
      vi.advanceTimersByTime(600)
      expect(state.headerHistory.canRedo.value).toBe(true)

      // addPageNumberGroup initializes explicit pageStart=1 rather than inheriting stale legacy pageStart=5
      state.addPageNumberGroup()
      expect(props.pageNumberGroups[1].numbering.pageStart).toBe(1)
    } finally {
      vi.useRealTimers()
    }
  })
})
