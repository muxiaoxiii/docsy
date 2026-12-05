import { readFileSync } from 'node:fs'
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

describe('WorkspaceEmptyState 场景路由匹配与 SVG 资源完整性', () => {
  beforeEach(() => {
    mockRoute.path = '/pdf-tools/split'
  })

  it('根据当前路由准确解析 pdf-split、pdf-extract 与长图处理场景', () => {
    const splitState = WorkspaceEmptyState.setup(
      { mascot: true, title: '等待添加文件', description: '', iconUrl: '', compact: false, state: 'empty', scene: '' },
      { expose: vi.fn(), slots: {} },
    )
    expect(splitState.effectiveScene.value).toBe('pdf-split')
    expect(splitState.shouldUseScene.value).toBe(true)

    mockRoute.path = '/pdf-tools/extract'
    const extractState = WorkspaceEmptyState.setup(
      { mascot: true, title: '等待添加文件', description: '', iconUrl: '', compact: false, state: 'empty', scene: '' },
      { expose: vi.fn(), slots: {} },
    )
    expect(extractState.effectiveScene.value).toBe('pdf-extract')

    const explicitState = WorkspaceEmptyState.setup(
      {
        mascot: true,
        title: '等待添加文件',
        description: '',
        iconUrl: '',
        compact: false,
        state: 'empty',
        scene: 'template',
      },
      { expose: vi.fn(), slots: {} },
    )
    expect(explicitState.effectiveScene.value).toBe('template')
  })

  it('ModuleSceneStage 与 SceneIllustrations 完整注册 pdf-split 与 pdf-extract', () => {
    const stageSrc = readFileSync(new URL('./ModuleSceneStage.vue', import.meta.url), 'utf8')
    const svgSrc = readFileSync(new URL('./SceneIllustrations.vue', import.meta.url), 'utf8')
    expect(stageSrc).toContain("'pdf-split'")
    expect(stageSrc).toContain("'pdf-extract'")
    expect(svgSrc).toContain("scene === 'pdf-split'")
    expect(svgSrc).toContain("scene === 'pdf-extract'")
  })
})
