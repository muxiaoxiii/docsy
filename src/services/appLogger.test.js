import { describe, expect, it, vi } from 'vitest'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

import { sanitizeLogContext } from './appLogger.js'

describe('appLogger sanitization', () => {
  it('redacts sensitive secret keys and safely handles circular references', () => {
    const payload = {
      password: 'top-secret-password',
      token: 'ghp_12345',
      apiKey: 'sk-abcdef',
      safeFlag: true,
    }
    payload.self = payload
    const sanitized = sanitizeLogContext(payload)
    expect(sanitized.password).toBe('[string length=19]')
    expect(sanitized.token).toBe('[string length=9]')
    expect(sanitized.apiKey).toBe('[string length=9]')
    expect(sanitized.safeFlag).toBe(true)
    expect(sanitized.self).toBe('[Circular]')
    expect(() => JSON.stringify(sanitized)).not.toThrow()
  })
})
