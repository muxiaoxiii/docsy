import { describe, it, expect, vi } from 'vitest'
import { forwardRef, useHistory } from './useHistory.js'

describe('useHistory', () => {
  it('supports push, undo, redo, and invokes onChange', () => {
    let state = { align: 'left', fontSize: 12 }
    const onChange = vi.fn()
    const history = useHistory({
      ...forwardRef(
        () => state,
        (next) => {
          state = next
        },
      ),
      onChange,
    })

    expect(history.canUndo.value).toBe(false)
    expect(history.canRedo.value).toBe(false)
    expect(history.length.value).toBe(0)

    history.push()
    expect(history.length.value).toBe(1)
    expect(history.canUndo.value).toBe(false)

    state = { align: 'center', fontSize: 14 }
    history.push()
    expect(history.length.value).toBe(2)
    expect(history.canUndo.value).toBe(true)
    expect(history.canRedo.value).toBe(false)

    history.undo()
    expect(state).toEqual({ align: 'left', fontSize: 12 })
    expect(history.canUndo.value).toBe(false)
    expect(history.canRedo.value).toBe(true)
    expect(onChange).toHaveBeenCalledTimes(1)

    history.redo()
    expect(state).toEqual({ align: 'center', fontSize: 14 })
    expect(history.canUndo.value).toBe(true)
    expect(history.canRedo.value).toBe(false)
    expect(onChange).toHaveBeenCalledTimes(2)
  })

  it('truncates redo branch when pushing after undo', () => {
    let value = 'v1'
    const history = useHistory({
      snapshot: () => value,
      restore: (snap) => {
        value = snap
      },
    })

    history.push()
    value = 'v2'
    history.push()
    value = 'v3'
    history.push()

    history.undo()
    expect(value).toBe('v2')
    expect(history.canRedo.value).toBe(true)

    value = 'v2-branch'
    history.push()
    expect(history.canRedo.value).toBe(false)
    expect(history.length.value).toBe(3)

    history.undo()
    expect(value).toBe('v2')
    history.redo()
    expect(value).toBe('v2-branch')
  })

  it('enforces maxSteps limit and supports clear()', () => {
    let step = 0
    const history = useHistory({
      snapshot: () => step,
      restore: (snap) => {
        step = snap
      },
      maxSteps: 3,
    })

    for (let i = 1; i <= 5; i++) {
      step = i
      history.push()
    }
    expect(history.length.value).toBe(3)

    history.undo()
    expect(step).toBe(4)
    history.undo()
    expect(step).toBe(3)
    expect(history.canUndo.value).toBe(false)

    history.clear()
    expect(history.length.value).toBe(0)
    expect(history.canUndo.value).toBe(false)
    expect(history.canRedo.value).toBe(false)
  })

  it('forwardRef isolates recorded snapshots from subsequent mutations', () => {
    const state = { nested: { color: '#000' } }
    const history = useHistory(
      forwardRef(
        () => state,
        (next) => {
          state.nested = next.nested
        },
      ),
    )

    history.push()
    state.nested.color = '#fff'
    history.push()

    history.undo()
    expect(state.nested.color).toBe('#000')
  })
})
