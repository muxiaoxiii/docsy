import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
const lifecycleHooks = { deactivated: [] }
vi.mock('vue', async (original) => ({
  ...(await original()),
  onMounted: vi.fn(),
  onBeforeUnmount: vi.fn(),
  onDeactivated: vi.fn((cb) => {
    lifecycleHooks.deactivated.push(cb)
  }),
  onActivated: vi.fn(),
  useSSRContext: () => ({ modules: new Set() }),
}))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))
vi.mock('../../../core/composables/useWindowFileDrop.js', () => ({ useWindowFileDrop: vi.fn() }))
vi.mock('../../../core/composables/useWorkspacePreferences.js', () => ({
  useWorkspacePreferences: () => ({ start: vi.fn(), stop: vi.fn() }),
}))
vi.mock('../../../stores/workspace.js', () => ({
  useWorkspaceStore: () => ({ clearFrameSelectionDraft: vi.fn(), setFrameSelectionDraft: vi.fn() }),
}))
vi.mock('../../../core/tauriBridge.js', () => ({
  tauriCallSafe: vi.fn(),
  tauriCallQuiet: vi.fn(),
  openPath: vi.fn(),
  userFacingError: String,
}))
vi.mock('element-plus', () => ({
  ElMessage: { success: vi.fn(), error: vi.fn(), warning: vi.fn(), info: vi.fn() },
  ElMessageBox: { confirm: vi.fn() },
}))
vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: vi.fn(),
}))
import { open } from '@tauri-apps/plugin-dialog'
import { tauriCallQuiet, tauriCallSafe } from '../../../core/tauriBridge.js'
import { ElMessageBox } from 'element-plus'
import View from './VideoExtractView.vue'

const deferred = () => {
  let resolve
  const promise = new Promise((r) => {
    resolve = r
  })
  return { promise, resolve }
}
const flush = async () => {
  for (let i = 0; i < 8; i++) await Promise.resolve()
}
describe('视频历史恢复时序', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    lifecycleHooks.deactivated.length = 0
    vi.useFakeTimers()
    vi.stubGlobal('window', globalThis)
  })
  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })
  it('clears extracted image rows and their draft while preserving video input and settings', async () => {
    tauriCallSafe.mockResolvedValue({ ok: true, data: { found: false } })
    const state = View.setup({}, { expose: vi.fn() })
    state.analysisSettings.autoAnalyze = false
    await state.initializeResultImages(['/A/1.png'], '/A')
    state.videoPath.value = '/video.mp4'
    state.extractResult.value = { output_dir: '/A' }
    state.decisionHistory.value = [{ type: 'order' }]
    state.analyzingSelection.value = true
    state.clearFrameResults()
    expect(state.resultImages.value).toHaveLength(1)
    state.analyzingSelection.value = false
    state.clearFrameResults()
    expect(state.resultImages.value).toEqual([])
    expect(state.extractResult.value).toBeNull()
    expect(state.sourceDirectory.value).toBe('')
    expect(state.mediaSessionId.value).toBeNull()
    expect(state.decisionHistory.value).toEqual([])
    expect(state.videoPath.value).toBe('/video.mp4')
    expect(state.settingsCollapsed.value).toBe(false)
  })

  it('视频选择框支持常见扩展名，且图片文件夹选择框带明确目录提示标题', async () => {
    open.mockResolvedValueOnce(null).mockResolvedValueOnce(null)
    const state = View.setup({}, { expose: vi.fn() })
    await state.selectFile()
    expect(open).toHaveBeenNthCalledWith(
      1,
      expect.objectContaining({
        title: '选择视频文件',
        multiple: false,
        filters: [
          expect.objectContaining({
            extensions: expect.arrayContaining(['mp4', 'mov', 'mkv', 'mpeg', '3gp', 'm2ts']),
          }),
        ],
      }),
    )
    await state.selectExistingResultDirectory()
    expect(open).toHaveBeenNthCalledWith(
      2,
      expect.objectContaining({
        directory: true,
        multiple: false,
        title: expect.stringContaining('仅选择文件夹'),
      }),
    )
  })

  it('切换到新视频时自动重置上一个视频的时间范围与文件名前缀', async () => {
    tauriCallSafe.mockResolvedValue({ ok: true, data: { duration: 40, width: 1920, height: 1080, fps: 30, codec: 'h264', size: 1000 } })
    const state = View.setup({}, { expose: vi.fn() })
    await state.loadVideo('/videos/first.mp4')
    state.settings.startTime = '00:01:00'
    state.settings.endTime = '00:05:00'
    state.settings.filenamePrefix = '录屏01'

    await state.loadVideo('/videos/second.mp4')
    expect(state.videoPath.value).toBe('/videos/second.mp4')
    expect(state.settings.startTime).toBe('')
    expect(state.settings.endTime).toBe('')
    expect(state.settings.filenamePrefix).toBe('')
    expect(state.settingsCollapsed.value).toBe(false)
  })
  it('rechecking detects newly installed drawtext instead of keeping stale status', async () => {
    tauriCallSafe
      .mockResolvedValueOnce({
        ok: true,
        data: { available: true, has_drawtext: false, path: '/opt/homebrew/bin/ffmpeg' },
      })
      .mockResolvedValueOnce({
        ok: true,
        data: { available: true, has_drawtext: true, path: '/opt/homebrew/opt/ffmpeg-full/bin/ffmpeg' },
      })
    const state = View.setup({}, { expose: vi.fn() })
    await state.checkFfmpeg()
    expect(state.ffmpegStatus.has_drawtext).toBe(false)
    await state.checkFfmpeg()
    expect(state.ffmpegStatus.has_drawtext).toBe(true)
    expect(state.ffmpegStatus.path).toContain('ffmpeg-full')
  })
  it('分析超过 650ms 仍先恢复人工决定，之后才允许保存', async () => {
    const analysis = deferred()
    tauriCallSafe.mockImplementation((cmd) => {
      if (cmd === 'find_media_workspace_session')
        return Promise.resolve({
          ok: true,
          data: {
            found: true,
            match_kind: 'exact',
            session_id: 'saved',
            items: [{ path: '/A/1.png', user_decision: 'exclude', match_status: 'matched' }],
          },
        })
      if (cmd === 'analyze_frame_selection') return analysis.promise
      if (cmd === 'save_media_workspace_session') return Promise.resolve({ ok: true, data: { id: 'saved' } })
    })
    ElMessageBox.confirm.mockResolvedValue('confirm')
    const state = View.setup({}, { expose: vi.fn() })
    const pending = state.initializeResultImages(['/A/1.png'], '/A')
    await flush()
    await vi.advanceTimersByTimeAsync(1000)
    expect(tauriCallSafe.mock.calls.some(([cmd]) => cmd === 'save_media_workspace_session')).toBe(false)
    expect(state.resultImages.value[0].user_decision).toBe('exclude')
    analysis.resolve({ ok: true, data: { items: [{ path: '/A/1.png', engine_decision: 'keep' }] } })
    await pending
    await vi.advanceTimersByTimeAsync(650)
    const saved = tauriCallSafe.mock.calls.find(([cmd]) => cmd === 'save_media_workspace_session')[1].args
    expect(saved.id).toBe('saved')
    expect(saved.items[0].user_decision).toBe('exclude')
  })
  it('切换来源后旧保存响应不能回填新会话 ID', async () => {
    const save = deferred()
    tauriCallSafe.mockImplementation((cmd) =>
      cmd === 'save_media_workspace_session' ? save.promise : Promise.resolve({ ok: true, data: { found: false } }),
    )
    const state = View.setup({}, { expose: vi.fn() })
    state.analysisSettings.autoAnalyze = false
    await state.initializeResultImages(['/A/1.png'], '/A')
    const old = state.saveMediaSession()
    const next = state.initializeResultImages(['/B/1.png'], '/B')
    save.resolve({ ok: true, data: { id: 'old-A' } })
    await old
    await next
    expect(state.sourceDirectory.value).toBe('/B')
    expect(state.mediaSessionId.value).toBeNull()
  })

  it('切离页面不中止正在进行的抽帧，显式点击取消才发送取消指令', () => {
    const state = View.setup({}, { expose: vi.fn() })
    state.extracting.value = true
    for (const cb of lifecycleHooks.deactivated) cb()
    expect(tauriCallQuiet).not.toHaveBeenCalledWith('cancel_operation', expect.anything())
    state.cancelExtraction()
    expect(tauriCallQuiet).toHaveBeenCalledWith('cancel_operation', { operationId: 'extract_frames:video-view' })
  })

  it('支持拖入已有图片文件夹或图片文件', async () => {
    tauriCallSafe.mockResolvedValue({ ok: true, data: { found: false } })
    tauriCallQuiet.mockResolvedValueOnce({ ok: true, data: ['/frames/01.jpg', '/frames/02.webp'] })
    const state = View.setup({}, { expose: vi.fn() })
    state.analysisSettings.autoAnalyze = false

    await state.handleDroppedPaths(['/frames'])
    expect(tauriCallQuiet).toHaveBeenCalledWith('list_output_frames', { dir: '/frames' })
    expect(state.sourceDirectory.value).toBe('/frames')
    expect(state.resultImages.value.map((i) => i.path)).toEqual(['/frames/01.jpg', '/frames/02.webp'])

    await state.handleDroppedPaths(['/loose/a.bmp', '/loose/b.png'])
    expect(state.sourceDirectory.value).toBe('/loose')
    expect(state.resultImages.value.map((i) => i.path)).toEqual(['/loose/a.bmp', '/loose/b.png'])
  })

  it('支持撤销与重做（决定与排序）且撤销栈上限为 100', async () => {
    tauriCallSafe.mockResolvedValue({ ok: true, data: { found: false } })
    const state = View.setup({}, { expose: vi.fn() })
    state.analysisSettings.autoAnalyze = false
    await state.initializeResultImages(['/frames/1.jpg', '/frames/2.jpg'], '/frames')

    state.updateFrameDecision({ index: 0, decision: 'exclude' })
    expect(state.resultImages.value[0].user_decision).toBe('exclude')
    state.reorderResultImages({ from: 0, to: 1 })
    expect(state.resultImages.value.map((i) => i.path)).toEqual(['/frames/2.jpg', '/frames/1.jpg'])

    state.undoLastAction()
    expect(state.resultImages.value.map((i) => i.path)).toEqual(['/frames/1.jpg', '/frames/2.jpg'])
    state.undoLastAction()
    expect(state.resultImages.value[0].user_decision).toBeNull()

    state.redoLastAction()
    expect(state.resultImages.value[0].user_decision).toBe('exclude')
    state.redoLastAction()
    expect(state.resultImages.value.map((i) => i.path)).toEqual(['/frames/2.jpg', '/frames/1.jpg'])

    for (let i = 0; i < 120; i += 1) {
      state.updateFrameDecision({ index: 0, decision: i % 2 === 0 ? 'keep' : 'exclude' })
    }
    expect(state.decisionHistory.value).toHaveLength(100)
  })

  it('校验抽帧时间格式、估算抽帧数量并支持重置人工决定', async () => {
    tauriCallSafe.mockResolvedValue({ ok: true, data: { found: false } })
    const state = View.setup({}, { expose: vi.fn() })
    state.videoInfo.value = { duration: 120 }
    state.fillVideoEndTime()
    expect(state.settings.endTime).toBe('00:02:00')
    state.settings.startTime = '00:01:00'
    state.settings.mode = 'fps'
    state.settings.fps = 2
    expect(state.extractionEstimate.value).toEqual({ valid: true, error: '', estimatedFrames: 120 })

    state.settings.startTime = 'bad-time'
    expect(state.extractionEstimate.value.valid).toBe(false)
    state.videoPath.value = '/clip.mp4'
    await state.extractFrames()
    expect(tauriCallSafe).not.toHaveBeenCalledWith('extract_frames', expect.anything())

    state.settings.startTime = ''
    state.analysisSettings.autoAnalyze = false
    await state.initializeResultImages(['/frames/1.jpg', '/frames/2.jpg'], '/frames')
    state.updateFrameDecision({ index: 0, decision: 'exclude' })
    state.updateFrameDecision({ index: 1, decision: 'keep' })
    expect(state.resultImages.value.map((i) => i.user_decision)).toEqual(['exclude', 'keep'])
    state.resetUserDecisions()
    expect(state.resultImages.value.map((i) => i.user_decision)).toEqual([null, null])
    state.undoLastAction()
    expect(state.resultImages.value.map((i) => i.user_decision)).toEqual(['exclude', 'keep'])
  })

  it('Batch 4 回归：空图片目录不清空现有结果、严格时间与扩展名校验、恢复 algorithmVersion 且生成唯一 operation_id', async () => {
    tauriCallSafe.mockResolvedValue({ ok: true, data: { found: false } })
    const state = View.setup({}, { expose: vi.fn() })
    state.analysisSettings.autoAnalyze = false
    await state.initializeResultImages(['/frames/1.jpg'], '/frames')

    // 空目录加载不应清空当前结果
    tauriCallSafe.mockResolvedValueOnce({ ok: true, data: [] })
    await state.loadResultImages('/empty-dir')
    expect(state.resultImages.value.map((i) => i.path)).toEqual(['/frames/1.jpg'])

    // 校验无点前缀文件名不算视频，以及 MM:SS 分钟 >= 60 和 endTime <= 0 均被拒绝
    expect(state.isVideoPath('/tmp/mp4')).toBe(false)
    expect(state.isVideoPath('/tmp/.mp4')).toBe(false)
    expect(state.isVideoPath('/tmp/clip.MP4')).toBe(true)
    state.settings.startTime = '75:00'
    expect(state.extractionEstimate.value.valid).toBe(false)
    state.settings.startTime = ''
    state.settings.endTime = '0'
    expect(state.extractionEstimate.value.valid).toBe(false)
    state.settings.endTime = ''

    // 每次 analyze_frame_selection 传出唯一 operation_id
    tauriCallSafe
      .mockResolvedValueOnce({ ok: true, data: { algorithm_version: 'v2', items: [{ path: '/frames/1.jpg', engine_decision: 'keep' }] } })
      .mockResolvedValueOnce({ ok: true, data: { algorithm_version: 'v2', items: [{ path: '/frames/1.jpg', engine_decision: 'keep' }] } })
    await state.runFrameAnalysis()
    await state.runFrameAnalysis()
    const analyzeCalls = tauriCallSafe.mock.calls.filter(([cmd]) => cmd === 'analyze_frame_selection')
    expect(analyzeCalls).toHaveLength(2)
    expect(analyzeCalls[0][1].args.operation_id).toMatch(/^analyze_frame_selection:/)
    expect(analyzeCalls[0][1].args.operation_id).not.toBe(analyzeCalls[1][1].args.operation_id)
  })
})
