import { onBeforeUnmount, onDeactivated } from 'vue'
import { userFacingError } from '../../../core/tauriBridge.js'

/**
 * Shared bounded-concurrency queue inspector with timeout cleanup and generation invalidation.
 * Used by PDF Unlock and PDF Anti-Copy queues so clearing/unmounting cleanly cancels pending timers
 * and ignores stale responses.
 */
export function usePdfInspectionQueue({ concurrency = 4, timeoutMs = 10000 } = {}) {
  let generation = 0
  const activeTimers = new Set()

  function clearTimers() {
    for (const timer of activeTimers) clearTimeout(timer)
    activeTimers.clear()
  }

  function invalidate() {
    generation += 1
    clearTimers()
  }

  async function inspectPaths(paths, { getItem, run, onResult, onError }) {
    const token = generation
    const list = Array.isArray(paths) ? paths : []
    if (!list.length) return
    let nextIndex = 0
    const workerCount = Math.min(concurrency, list.length)
    const workers = Array.from({ length: workerCount }, async () => {
      while (nextIndex < list.length) {
        if (token !== generation) return
        const path = list[nextIndex]
        nextIndex += 1
        let timer
        try {
          const result = await Promise.race([
            run(path),
            new Promise((_, reject) => {
              timer = setTimeout(() => reject(new Error(`检测超时（${Math.round(timeoutMs / 1000)}秒）`)), timeoutMs)
              activeTimers.add(timer)
            }),
          ]).finally(() => {
            if (timer !== undefined) {
              clearTimeout(timer)
              activeTimers.delete(timer)
            }
          })
          if (token !== generation) return
          const item = getItem(path)
          if (!item) continue
          onResult(item, result)
        } catch (err) {
          if (token !== generation) return
          const item = getItem(path)
          if (!item) continue
          const message = userFacingError(err?.message || err, '检测异常')
          if (onError) onError(item, message, err)
          else {
            item.statusText = message
            item.statusType = 'danger'
          }
        } finally {
          if (token === generation) {
            const item = getItem(path)
            if (item) item.inspecting = false
          }
        }
      }
    })
    await Promise.all(workers)
  }

  onDeactivated(clearTimers)
  onBeforeUnmount(invalidate)

  return {
    inspectPaths,
    invalidate,
    clearTimers,
  }
}
