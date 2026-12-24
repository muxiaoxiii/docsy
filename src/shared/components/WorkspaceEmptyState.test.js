import { Comment, createSSRApp, h } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const mockRoute = { path: '/pdf-tools/split' }

vi.mock('vue', async (original) => ({
  ...(await original()),
  useSSRContext: () => ({ modules: new Set() }),
}))
vi.mock('vue-router', () => ({
  useRoute: () => mockRoute,
}))

import WorkspaceEmptyState from './WorkspaceEmptyState.vue'
import ModuleSceneStage from './ModuleSceneStage.vue'
import SceneIllustrations from './SceneIllustrations.vue'

describe('WorkspaceEmptyState 场景路由匹配与场景组件渲染', () => {
  beforeEach(() => {
    mockRoute.path = '/pdf-tools/split'
  })

  it('根据当前路由准确解析 pdf-split、pdf-extract 与 pdf-long-slice 场景', () => {
    const baseProps = {
      mascot: true,
      title: '等待添加文件',
      description: '',
      iconUrl: '',
      compact: false,
      state: 'empty',
      scene: '',
    }

    const splitState = WorkspaceEmptyState.setup(baseProps, { expose: vi.fn(), slots: {} })
    expect(splitState.effectiveScene.value).toBe('pdf-split')
    expect(splitState.shouldUseScene.value).toBe(true)

    mockRoute.path = '/pdf-tools/extract'
    const extractState = WorkspaceEmptyState.setup(baseProps, { expose: vi.fn(), slots: {} })
    expect(extractState.effectiveScene.value).toBe('pdf-extract')

    mockRoute.path = '/pdf-tools/long-slice'
    const longSliceState = WorkspaceEmptyState.setup(baseProps, { expose: vi.fn(), slots: {} })
    expect(longSliceState.effectiveScene.value).toBe('pdf-long-slice')

    const explicitState = WorkspaceEmptyState.setup(
      { ...baseProps, scene: 'template' },
      { expose: vi.fn(), slots: {} },
    )
    expect(explicitState.effectiveScene.value).toBe('template')

    const errorState = WorkspaceEmptyState.setup(
      { ...baseProps, state: 'error' },
      { expose: vi.fn(), slots: {} },
    )
    expect(errorState.shouldUseScene.value).toBe(false)
  })

  it('ModuleSceneStage 与 SceneIllustrations 真实支持并渲染 pdf-split、pdf-extract 与 pdf-long-slice', async () => {
    const validator = ModuleSceneStage.props.scene.validator
    expect(validator('pdf-split')).toBe(true)
    expect(validator('pdf-extract')).toBe(true)
    expect(validator('pdf-long-slice')).toBe(true)
    expect(validator('nonexistent-scene')).toBe(false)

    const genericStage = ModuleSceneStage.setup(
      { scene: 'generic', busy: false, processing: false, dragging: false, celebrating: false },
      { expose: vi.fn(), slots: {}, emit: vi.fn() },
    )
    const genericBadge = genericStage.sceneMeta.value.sourceBadge

    for (const scene of ['pdf-split', 'pdf-extract', 'pdf-long-slice']) {
      const stage = ModuleSceneStage.setup(
        { scene, busy: false, processing: false, dragging: false, celebrating: false },
        { expose: vi.fn(), slots: {}, emit: vi.fn() },
      )
      expect(stage.resolvedScene.value).toBe(scene)
      expect(stage.sceneMeta.value.sourceBadge).not.toBe(genericBadge)

      for (const type of ['source', 'target']) {
        const html = await renderToString(createSSRApp({ render: () => h(SceneIllustrations, { scene, type }) }))
        expect(html).toContain(`scene--${scene}`)
        expect(html).toContain('<svg')
        expect(html).not.toContain('scene--generic')
      }
    }
  })

  it('当 #actions 插槽因 v-if 为假而渲染为空注释节点时，不回退渲染未绑定的默认按钮', async () => {
    const htmlWithCommentOnlySlot = await renderToString(
      createSSRApp({
        render: () =>
          h(
            WorkspaceEmptyState,
            { scene: 'video-extract', title: '已选择视频', description: '等待抽帧' },
            { actions: () => [h(Comment, 'v-if')] },
          ),
      }),
    )
    expect(htmlWithCommentOnlySlot).not.toContain('stage-cta-btn')
    expect(htmlWithCommentOnlySlot).not.toContain('meta-actions')

    const htmlWithRealAction = await renderToString(
      createSSRApp({
        render: () =>
          h(
            WorkspaceEmptyState,
            { scene: 'video-extract', title: '已选择视频', description: '等待抽帧' },
            { actions: () => [h('button', { class: 'real-action-btn' }, '更换视频')] },
          ),
      }),
    )
    expect(htmlWithRealAction).toContain('real-action-btn')
    expect(htmlWithRealAction).toContain('更换视频')
  })
})
