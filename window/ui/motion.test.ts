import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { grow, mayMove, move, ring, shrink, slide, unfold } from './motion'

interface Played {
  el: Element
  frames: Keyframe[]
  options: KeyframeAnimationOptions
  cancelled: boolean
  finished: boolean
  ends: (() => void)[]
}
let played: Played[] = []
let focused = true
let clock = 0

beforeEach(() => {
  played = []
  focused = true
  vi.spyOn(document, 'hasFocus').mockImplementation(() => focused)
  Element.prototype.animate = function (this: Element, frames: unknown, options: unknown) {
    const one = { el: this, frames: frames as Keyframe[], options: options as KeyframeAnimationOptions, cancelled: false, finished: false, ends: [] as (() => void)[] }
    played.push(one)
    return {
      get playState() {
        return one.finished ? 'finished' : 'running'
      },
      cancel: () => (one.cancelled = true),
      finish: () => {
        one.finished = true
        for (const end of one.ends) end()
      },
      addEventListener: (event: string, end: () => void) => event === 'finish' && one.ends.push(end),
    } as unknown as Animation
  }
  // Клавиши прошлого теста уже не в счёт.
  clock += 10_000
  vi.spyOn(performance, 'now').mockImplementation(() => clock)
})
afterEach(() => vi.restoreAllMocks())

const block = () => document.body.appendChild(document.createElement('div'))
const at = (left: number, top: number) => ({ left, top, right: left + 100, bottom: top + 40, width: 100, height: 40 }) as DOMRect

test('движения нет 450 мс после клавиши, при «Меньше движения» и в неактивном окне', () => {
  const calm = { now: 1000, keyAt: 0, reduced: false, active: true }
  expect(mayMove(calm)).toBe(true)
  expect(mayMove({ ...calm, keyAt: 551 })).toBe(false)
  expect(mayMove({ ...calm, keyAt: 550 })).toBe(true)
  expect(mayMove({ ...calm, reduced: true })).toBe(false)
  expect(mayMove({ ...calm, active: false })).toBe(false)
})

test('после нажатия клавиши и без фокуса окна движение не запускается', () => {
  // Обработчик выше не пускает клавишу дальше, как в открытом списке.
  const list = block()
  list.addEventListener('keydown', (e) => e.stopPropagation())
  list.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', bubbles: true }))
  slide(block())
  expect(played).toEqual([])

  clock += 450
  focused = false
  slide(block())
  expect(played).toEqual([])
  focused = true
  slide(block())
  expect(played).toHaveLength(1)
})

test('сроки и кривые — из таблицы движения', () => {
  const E = 'cubic-bezier(.32,.72,0,1)'
  const O = 'cubic-bezier(.23,1,.32,1)'
  unfold(block())
  grow(block(), at(0, 0), 'window')
  grow(block(), at(0, 0), 'menu')
  slide(block())
  expect(played.map((p) => [p.options.duration, p.options.easing])).toEqual([
    [380, E],
    [340, E],
    [140, O],
    [280, E],
  ])
})

test('переезд длится по длине пути, от 300 до 600 мс, а на месте не запускается', () => {
  for (const left of [20, 400, 5000]) {
    const el = block()
    el.getBoundingClientRect = () => at(0, 0)
    move(el, at(left, 0))
  }
  expect(played.map((p) => p.options.duration)).toEqual([300, 480, 600])
  expect(played[1]!.frames[0]!.transform).toBe('translate(400px,0px)')

  const still = block()
  still.getBoundingClientRect = () => at(0, 0)
  move(still, at(1, 1))
  expect(played).toHaveLength(3)
})

test('новое движение начинается с места, где застало прежнее', () => {
  const el = block()
  slide(el)
  vi.spyOn(window, 'getComputedStyle').mockReturnValue({ transform: 'matrix(1, 0, 0, 1, 7, 0)', opacity: '0.6' } as CSSStyleDeclaration)
  unfold(el)
  expect(played[0]!.cancelled).toBe(true)
  expect(played[1]!.frames[0]).toMatchObject({ transform: 'matrix(1, 0, 0, 1, 7, 0)', opacity: '0.6' })
})

test('кольцо крутится долго, стоит в неактивном окне и оживает, когда окно вернулось', () => {
  const el = block()
  const stop = ring(el)
  expect(played[0]!.options).toMatchObject({ iterations: Infinity, duration: 1900 })

  focused = false
  window.dispatchEvent(new Event('blur'))
  expect(played[0]!.cancelled).toBe(true)
  expect(played).toHaveLength(1)

  focused = true
  window.dispatchEvent(new Event('focus'))
  expect(played).toHaveLength(2)

  stop()
  expect(played[1]!.cancelled).toBe(true)
  window.dispatchEvent(new Event('focus'))
  expect(played).toHaveLength(2)
})

test('начатое движение встаёт на место, когда окно ушло', () => {
  slide(block())
  focused = false
  window.dispatchEvent(new Event('blur'))
  expect(played[0]!.finished).toBe(true)
})

test('законченное движение начала следующему не задаёт', () => {
  const el = block()
  slide(el)
  window.dispatchEvent(new Event('focus'))
  focused = false
  window.dispatchEvent(new Event('blur'))
  focused = true
  slide(el)
  expect(played[1]!.frames[0]).toEqual({ opacity: 0, transform: 'translateX(26px)' })
})

test('закрытое уходит поверх страницы, нажатий не ловит и убирается', () => {
  const el = block()
  el.id = 'list'
  el.setAttribute('role', 'listbox')
  const away = shrink(el, at(0, 0), 'window')
  el.remove()
  away()
  expect(el.isConnected).toBe(true)
  expect([el.style.pointerEvents, el.getAttribute('role'), el.id]).toEqual(['none', null, ''])
  expect(played[0]!.options.duration).toBe(150)
  played[0]!.ends.forEach((end) => end())
  expect(el.isConnected).toBe(false)
})
