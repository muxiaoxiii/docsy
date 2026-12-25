import { isRef, watch } from 'vue'
import { tauriCallQuiet } from '../tauriBridge.js'

const activePreferenceInstances = new Set()

export async function flushAllWorkspacePreferences() {
  await Promise.allSettled([...activePreferenceInstances].map((entry) => entry.flush()))
}

function cloneValue(value) {
  if (value === undefined) return undefined
  return JSON.parse(JSON.stringify(value))
}

function mergeInto(target, source) {
  if (!source || typeof source !== 'object' || Array.isArray(source)) return
  for (const [key, value] of Object.entries(source)) {
    if (
      value &&
      typeof value === 'object' &&
      !Array.isArray(value) &&
      target[key] &&
      typeof target[key] === 'object' &&
      !Array.isArray(target[key])
    ) {
      mergeInto(target[key], value)
    } else {
      target[key] = cloneValue(value)
    }
  }
}

function readBindings(bindings) {
  return Object.fromEntries(
    Object.entries(bindings).map(([key, binding]) => [key, cloneValue(isRef(binding) ? binding.value : binding)]),
  )
}

function applyBindings(bindings, value) {
  if (!value || typeof value !== 'object') return
  for (const [key, saved] of Object.entries(value)) {
    const binding = bindings[key]
    if (!binding) continue
    if (isRef(binding)) {
      binding.value = cloneValue(saved)
    } else if (binding && typeof binding === 'object' && saved && typeof saved === 'object') {
      mergeInto(binding, saved)
    }
  }
}

export function useWorkspacePreferences(scope, bindings, options = {}) {
  const debounceMs = Math.max(100, Number(options.debounceMs || 500))
  let loaded = false
  let stopped = false
  let timer = null
  let stopWatch = null
  let inFlightStart = null
  let dirty = false

  async function save() {
    if (!loaded) return false
    if (timer) window.clearTimeout(timer)
    timer = null
    dirty = false
    const raw = readBindings(bindings)
    const value = options.serialize ? options.serialize(raw) : raw
    const result = await tauriCallQuiet('set_workspace_preference', {
      scope,
      value,
    })
    return result.ok
  }

  const registryEntry = {
    flush: () => (loaded && (timer !== null || dirty) ? save() : Promise.resolve(false)),
  }

  function scheduleSave() {
    if (!loaded) return
    dirty = true
    if (typeof window === 'undefined') return
    if (timer) window.clearTimeout(timer)
    timer = window.setTimeout(save, debounceMs)
  }

  async function start() {
    if (loaded) return
    if (inFlightStart) return inFlightStart
    stopped = false
    if (stopWatch) {
      stopWatch()
      stopWatch = null
    }
    const pending = (async () => {
      const result = await tauriCallQuiet('get_workspace_preference', { scope })
      if (stopped) return
      if (result.ok) {
        if (result.data) {
          applyBindings(bindings, options.migrate ? options.migrate(result.data) : result.data)
        }
        loaded = true
        dirty = false
        activePreferenceInstances.add(registryEntry)
        stopWatch = watch(
          () => {
            const raw = readBindings(bindings)
            return options.serialize ? options.serialize(raw) : raw
          },
          scheduleSave,
          { deep: true },
        )
      }
      // Failed load must not arm auto-save, or defaults would overwrite backend prefs.
    })()
    inFlightStart = pending
    try {
      await pending
    } finally {
      if (inFlightStart === pending) inFlightStart = null
    }
  }

  async function stop() {
    stopped = true
    activePreferenceInstances.delete(registryEntry)
    if (stopWatch) stopWatch()
    stopWatch = null
    if (timer) {
      window.clearTimeout(timer)
      timer = null
    }
    // Never persist when the initial load failed — that would clobber backend prefs.
    if (loaded) {
      await save()
      loaded = false
    }
  }

  return { start, save, stop }
}

export const workspacePreferenceInternals = { mergeInto, readBindings, applyBindings }
