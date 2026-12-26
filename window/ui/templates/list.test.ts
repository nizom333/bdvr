import { DOMWrapper, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, test, vi } from 'vitest'
import type { Core, Row, View } from '../core'
import { screens } from '../demo/shop'
import { ru } from '../words'
import { templates } from '.'

const shot = screens.Line!.view
const by = (number: string) => shot.queue.find((r) => r.number === number)!

async function list(view: View = shot) {
  const asked: unknown[] = []
  const looked: string[] = []
  const copied: (string | null)[] = []
  let send: (view: View) => void = () => {}
  const core: Core = {
    compose: {} as Core['compose'],
    system: 'mac',
    window: async () => {},
    projects: async () => [{ path: '/work/shop', running: true, chosen: true }],
    watch: async (_, on) => {
      send = on
      on(view)
    },
    review: async () => ({ files: [], tip: '', editor: null }), diffLines: async () => ({ lines: [], cut: false }), openFile: async () => {}, neverHere: async () => ({ rule: 'label' }),
    fixes: async () => [],
    propose: async () => [],
    look: async (id) => void looked.push(id),
    act: async (_, what) => void asked.push(what),
    copy: async (_, session) => void copied.push(session),
    terminal: async () => ({ input: async () => {}, close: async () => {} }),
    start: () => Promise.reject(),
    say: async () => {},
    popout: async () => {},
    popin: async () => {},
    returned: async () => {},
  }
  const page = mount(templates.default, { props: { core, words: ru, start: 'list' }, attachTo: document.body })
  await flushPromises()
  const rows = () => page.findAll('[role="option"]')
  const row = (number: string) => rows().find((r) => r.find('.number').text() === number)!
  const selected = () => rows().filter((r) => r.attributes('aria-selected') === 'true').map((r) => r.find('.number').text())
  const press = async (key: string) => {
    window.dispatchEvent(new KeyboardEvent('keydown', { key }))
    await flushPromises()
  }
  const menu = async (number: string) => {
    await row(number).trigger('contextmenu')
    // Меню живёт в body: берём оттуда.
    return [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].map((el) => new DOMWrapper(el))
  }
  return { page, asked, looked, copied, rows, row, selected, press, menu, send: (view: View) => send(view) }
}

let pages: Awaited<ReturnType<typeof list>>['page'][] = []
const opened = async (view?: View) => {
  const it = await list(view)
  pages.push(it.page)
  return it
}
afterEach(() => {
  for (const page of pages) page.unmount()
  pages = []
})

test('ячейка нынешнего шага — плитка со словом и временем, пройденные и будущие — точки', async () => {
  const { row, page } = await opened()
  const tile = (number: string) => row(number).find('.tile')

  expect(tile('3').classes()).toContain('you')
  expect(tile('3').text()).toContain(ru.list.tile.ask)
  expect(tile('3').text()).toContain('14:07')
  expect(tile('4').classes()).toContain('agent')
  expect(tile('4').text()).toBe(`${ru.list.tile.code}${ru.minutes(12)}`)
  expect(tile('4').find('.run').exists()).toBe(true)
  expect(tile('5').classes()).toContain('program')
  expect(tile('5').text()).toContain(ru.list.tile.check)
  expect(row('5').findAll('.dot.solid')).toHaveLength(1)
  expect(tile('6').exists()).toBe(false)
  expect(row('6').findAll('.dot')).toHaveLength(3)
  expect(row('6').findAll('.stop')).toHaveLength(1)
  // Влитая уходит линией к эпику: у первой она доходит до колонки.
  expect(row('1').find('.line.out.solid').exists()).toBe(true)
  expect(row('2').find('.line.elbow.solid').exists()).toBe(true)
  expect(row('1').text()).toContain(ru.list.merged('13:14', ru.minutes(14)))
  expect(page.find('.whole').text()).toContain(ru.list.whole)
  expect(page.find('.whole').text()).toContain('develop')
})

test('ждущая лимита — плитка паузы со временем, до которого ждать', async () => {
  const paused: Row = { ...by('4'), mark: 'waits', paused: '2026-12-24T16:40:00+05:00' }
  const { row } = await opened({ ...shot, queue: [paused] })

  expect(row('4').find('.tile').classes()).toContain('paused')
  expect(row('4').find('.tile').text()).toBe(`${ru.list.tile.pause}${ru.list.until('16:40')}`)
})

test('стрелки выбирают задачу, а Enter открывает её карточку и при спрятанном инспекторе', async () => {
  const { selected, press, looked, page } = await opened()
  expect(selected()).toEqual(['3'])

  await press('ArrowDown')
  expect(selected()).toEqual(['4'])
  await press('ArrowUp')
  await press('ArrowUp')
  expect(selected()).toEqual(['2'])
  expect(looked.at(-1)).toBe(by('2').id)

  await page.find(`button[aria-label="${ru.inspector}"]`).trigger('click')
  await flushPromises()
  const before = looked.length
  await press('Enter')
  expect(looked.length).toBeGreaterThan(before)
  expect(page.find(`button[aria-label="${ru.inspector}"]`).attributes('aria-pressed')).toBe('true')
})

test('правый щелчок даёт своё меню: сессия, команда, вернуть, отложить', async () => {
  const stopped: Row = { ...by('5'), retry: '2026-12-24T14:00:00+05:00', defer: true }
  const { page, menu, asked, copied } = await opened({ ...shot, queue: [stopped, by('6')] })
  const labels = [ru.list.open, ru.copyCommand, ru.list.retry, ru.list.defer]

  let items = await menu('5')
  expect(items.map((i) => i.text())).toEqual(labels)
  // «Открыть» занимает список сессией; Esc возвращает его.
  await items[0]!.trigger('click')
  await flushPromises()
  expect(page.find('section.agent').exists()).toBe(true)
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await flushPromises()
  expect(page.find('section.agent').exists()).toBe(false)
  items = await menu('5')
  for (const at of [1, 2, 3]) {
    await items[at]!.trigger('click')
    await flushPromises()
    items = await menu('5')
  }
  expect(asked).toEqual([{ do: 'retry', issue: stopped.id, since: stopped.retry }, { do: 'defer', issues: [stopped.id] }])
  expect(copied).toEqual(['ef56'])

  // Без сессии и не остановленная: открыть, скопировать и вернуть нечего.
  items = await menu('6')
  expect(items.map((i) => i.attributes('aria-disabled') === 'true' || i.attributes('disabled') !== undefined)).toEqual([true, true, true, false])
})

test('сорок задач: нарисована часть, а выбор стрелкой не теряется', async () => {
  const forty = Array.from({ length: 40 }, (_, i): Row => ({ ...by('6'), id: `shop-pay.${i + 1}`, number: `${i + 1}` }))
  const { rows, press, selected, page } = await opened({ ...shot, queue: forty, now: [] })

  expect(rows().length).toBeLessThan(40)
  for (let i = 0; i < 40; i++) await press('ArrowDown')
  expect(selected()).toEqual(['40'])
  // Шапка и колонка эпика — вне прокрутки.
  expect(page.find('.scroller .names').exists()).toBe(false)
  expect(page.find('.scroller .whole').exists()).toBe(false)
  expect(page.find('.whole').exists()).toBe(true)
})

test('шаг сменился — плитка едет из прежней колонки', async () => {
  const moved: string[] = []
  const animate = Element.prototype.animate
  Element.prototype.animate = vi.fn(function (this: Element, frames: Keyframe[]) {
    if (this.querySelector('.tile') && String(frames[0]?.transform).startsWith('translate')) moved.push(this.textContent ?? '')
    return { cancel: () => {}, addEventListener: () => {} } as unknown as Animation
  }) as unknown as typeof animate
  const focus = vi.spyOn(document, 'hasFocus').mockReturnValue(true)
  // После клавиш соседних тестов движение какое-то время не запускается.
  const clock = vi.spyOn(performance, 'now').mockReturnValue(1e9)
  // Без раскладки все прямоугольники нулевые: колонки разносим сами.
  const rect = vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
    const column = ['code', 'check'].findIndex((n) => this.closest(`.cell.${n}`))
    return new DOMRect(column < 0 ? 0 : column * 80, 0, 76, 50)
  })
  try {
    const { row, send } = await opened()
    const next: Row = { ...by('4'), step: 1 }
    send({ ...shot, queue: shot.queue.map((r) => (r.id === next.id ? next : r)) })
    await flushPromises()

    expect(row('4').find('.cell.check .tile').exists()).toBe(true)
    expect(moved).toHaveLength(1)
  } finally {
    Element.prototype.animate = animate
    focus.mockRestore()
    clock.mockRestore()
    rect.mockRestore()
  }
})
