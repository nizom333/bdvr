import { expect, test, vi } from 'vitest'
import { core, moment, type Frame } from './core'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ Channel: class {}, invoke }))

test('прогноз стоит на месте, пока не опоздал, а потом идёт за часами', () => {
  const at = (time: string) => Date.parse(`2026-12-24T${time}:00Z`)
  const end = { at: '2026-12-24T09:40:00Z', after: 300 }
  expect(moment(end, at('09:30'))).toBe(at('09:40'))
  expect(moment(end, at('09:50'))).toBe(at('09:55'))
})

test('терминал просит следующий кадр после нарисованного и шлёт клавиши по одной', async () => {
  const calls: string[] = []
  const waits: (() => void)[] = []
  let channel: { onmessage: (frame: Frame) => void } | undefined
  invoke.mockImplementation((name: string, args: { channel?: typeof channel; input?: { key: string } }) => {
    calls.push(args.input?.key ?? name)
    if (args.channel) channel = args.channel
    return args.input ? new Promise<void>((done) => waits.push(done)) : Promise.resolve(7)
  })
  let draw = () => {}
  vi.stubGlobal('requestAnimationFrame', (run: () => void) => (draw = run))
  const seen: Frame[] = []
  const terminal = await core.terminal('/shop', 'ab12', { rows: 2, cols: 9 }, (frame) => seen.push(frame))
  const frame: Frame = { rows: 2, cols: 9, lines: [], cursor: null, ended: null }

  channel?.onmessage(frame)
  expect([seen, calls]).toEqual([[frame], ['terminal_open']])
  draw()
  await vi.waitFor(() => expect(calls).toEqual(['terminal_open', 'terminal_drawn']))

  const key = (key: string) => void terminal.input({ do: 'key', key, shift: false, ctrl: false, alt: false, meta: false })
  key('a')
  key('b')
  await vi.waitFor(() => expect(calls.at(-1)).toBe('a'))
  waits[0]?.()
  await vi.waitFor(() => expect(calls.at(-1)).toBe('b'))
  waits[1]?.()
  await terminal.close()
  channel?.onmessage(frame)
  expect(seen).toHaveLength(1)
  expect(calls.at(-1)).toBe('terminal_close')
  vi.unstubAllGlobals()
})
