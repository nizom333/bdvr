import { expect, test, vi } from 'vitest'
import { moment } from './core'

vi.mock('@tauri-apps/api/core', () => ({ Channel: class {}, invoke: () => {} }))

test('прогноз стоит на месте, пока не опоздал, а потом идёт за часами', () => {
  const at = (time: string) => Date.parse(`2026-12-24T${time}:00Z`)
  const end = { at: '2026-12-24T09:40:00Z', after: 300 }
  expect(moment(end, at('09:30'))).toBe(at('09:40'))
  expect(moment(end, at('09:50'))).toBe(at('09:55'))
})
