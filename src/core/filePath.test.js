import { describe, expect, it } from 'vitest'
import { parentDir } from './filePath.js'

describe('filePath helpers', () => {
  it('preserves POSIX root and Windows drive roots in parentDir', () => {
    expect(parentDir('/file.pdf')).toBe('/')
    expect(parentDir('/Users/only/file.pdf')).toBe('/Users/only')
    expect(parentDir('C:\\file.pdf')).toBe('C:\\')
    expect(parentDir('C:\\Users\\file.pdf')).toBe('C:\\Users')
    expect(parentDir('file.pdf')).toBe('.')
  })
})
