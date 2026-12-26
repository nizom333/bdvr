import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, test } from 'vitest'
import type { Check, Core, Demand, Row, View } from '../core'
import { ru } from '../words'
import { templates } from '.'

const row = (n: string, title: string, more: Partial<Row> = {}): Row => ({
  id: `shop-${n}`, number: n, title, mark: 'ready', words: '', complexity: null, depth: 0, program: false, step: null, steps: [], waits_for: [],
  risky: false, bug: false, stop: false, mode: 'auto', own: false, epic: null, groups: [], session: null, retry: null, defer: false, stops: [], asks: false, paused: null, mine: null, take: false, ...more,
})
const view: View = {
  project: 'shop', running: false, paused: false, resume: null, accept: false, always: false, road: { epic: false, base: 'develop', live: null, stops: [], branch: null },
  edited: 0,
  unreleased: [], version: null, land: null, card: null, reading: false, progress: null, now: [], queue: [], five_hours: null, week: null, troubles: [], places: [],
  asked: [], forecast: null, next: [], chain: false,
  sections: [{ mark: 'ready', name: 'Можно начать', count: 3, rows: [row('41', 'Сбой', { epic: { id: 'shop-pay', title: 'Оплата' }, groups: ['rel'] }), row('52', 'Картинки'), row('53', 'Загрузка')] }],
  done: [row('1', 'Банк', { mark: 'done' })],
}

let page: ReturnType<typeof mount>
let asked: Demand[] = []
let refuses = false
let alike: Check['alike'] = null
const core: Core = {
  compose: { check: async () => ({ alike, soon: null }) } as unknown as Core['compose'],
  system: 'mac',
  window: async () => {},
  projects: async () => [{ path: '/work/shop', running: false, chosen: true }],
  watch: async (_, on) => on(view),
  review: async () => ({ files: [], tip: '', editor: null }), diffLines: async () => ({ lines: [], cut: false }), openFile: async () => {}, neverHere: async () => ({ rule: 'label' }),
  fixes: async () => [],
  propose: async () => [],
  look: async () => {},
  act: async (_, what) => {
    if (refuses) throw { why: 'other', text: 'задача 52: уже в работе' }
    asked.push(what)
  },
  copy: async () => {},
  start: () => Promise.reject(),
  say: async () => {},
  popout: async () => {},
  popin: async () => {},
  returned: async () => {},
  terminal: async () => ({ input: async () => {}, close: async () => {} }),
}

beforeEach(async () => {
  localStorage.clear()
  asked = []
  refuses = false
  alike = null
  page = mount(templates.default, { props: { core, words: ru } })
  await flushPromises()
})
afterEach(() => page.unmount())

const rows = () => page.findAll('[role="option"]')
const picked = () => rows().filter((r) => r.attributes('aria-selected') === 'true').map((r) => r.find('.number').text())
const press = async (key: string, more: KeyboardEventInit = {}) => {
  window.dispatchEvent(new KeyboardEvent('keydown', { key, ...more }))
  await flushPromises()
}
const click = async (at: number, more: object = {}) => {
  await rows()[at]!.trigger('click', more)
  await flushPromises()
}
const panel = () => page.find('aside.chosen')
const button = (text: string) => panel().findAll('button').find((b) => b.text() === text)!
const tap = async (text: string) => {
  await button(text).trigger('click')
  await flushPromises()
}

test('⌘ и ⇧ выбирают несколько, ⌘A все, а панель называет сколько', async () => {
  await click(0)
  expect(panel().exists()).toBe(false)
  await click(2, { metaKey: true })
  expect(picked()).toEqual(['41', '53'])
  expect(panel().text()).toContain('2\u00a0задачи')
  await click(0)
  await click(2, { shiftKey: true })
  expect(picked()).toEqual(['41', '52', '53'])
  await press('Escape')
  expect(panel().exists()).toBe(false)
  await press('a', { code: 'KeyA', metaKey: true })
  // Сделанное свёрнуто и в «всё» не входит.
  expect(panel().text()).toContain('3\u00a0задачи')
})

test('действия уходят разом в порядке щелчков, а отказ ядра виден словами', async () => {
  await click(2)
  await click(0, { metaKey: true })
  await tap(ru.modes.stop)
  await tap(ru.table.group)
  await panel().find('input').setValue(' rel ')
  await panel().find('form').trigger('submit')
  await flushPromises()
  const issues = ['shop-53', 'shop-41']
  expect(asked).toEqual([{ do: 'mode', issues, mode: 'stop' }, { do: 'group', issues, name: 'rel' }])

  await click(0)
  await click(1, { metaKey: true })
  refuses = true
  await tap(ru.table.merge)
  expect(panel().find('[role="alert"]').text()).toContain('уже в работе')
  refuses = false
  for (const what of [ru.table.first, ru.table.defer]) {
    await tap(what)
    await click(0)
    await click(1, { metaKey: true })
  }
  expect(asked.slice(2).map((a) => a.do)).toEqual(['first', 'defer'])
})

test('по эпикам и группам разделы другие, а сделанное остаётся последним', async () => {
  const heads = () => page.findAll('li[role="presentation"] button').map((b) => b.text().replace(/\d+$/, ''))
  const by = async (label: string) => {
    await page.findAll('[role="radio"]').find((r) => r.text() === label)!.trigger('click')
    await flushPromises()
  }
  expect(heads()).toEqual(['Можно начать', ru.table.done])
  await by(ru.table.epics)
  expect(heads()).toEqual(['Оплата', ru.create.noEpic, ru.table.done])
  await by(ru.table.groups)
  expect(heads()).toEqual(['rel', ru.table.noGroup, ru.table.done])
})

test('похожая задача показывается до записи, и записывает только второй Enter', async () => {
  const field = page.find('form.write input')
  const enter = async () => {
    await page.find('form.write').trigger('submit')
    await flushPromises()
  }
  alike = { id: 'shop-1', title: 'Банк', done: true }
  await field.setValue('Подключить банк')
  await enter()
  expect(page.text()).toContain(ru.create.alike('Банк', true))
  expect(asked).toEqual([])
  await enter()
  expect(asked).toEqual([{ do: 'new', title: 'Подключить банк' }])
  expect((field.element as HTMLInputElement).value).toBe('')
})

test('щелчок открывает инспектор: у неначатой задачи критерии, связи и сложность', async () => {
  const card: View['card'] = {
    id: 'shop-52', number: '52', title: 'Картинки', mark: 'waits', program: false, complexity: 'medium', risky: false,
    criteria: ['Страница легче 1 МБ'], after: ['41'], before: ['53'], words: 'после задачи 41', step: null, time_here: null, ask: null,
    sent: false, session: null, model: null, planned: { model: null, effort: null }, started: false, stop: false, mode: 'auto', own: false, tokens: null,
    report: null, changes: null, time: null, events: [], doing: [],
  }
  page.unmount()
  page = mount(templates.default, { props: { core: { ...core, watch: async (_, on) => on({ ...view, card }) }, words: ru } })
  await flushPromises()
  await click(1)
  const shown = page.find('aside.card').text()
  for (const said of [ru.levels.medium, 'Страница легче 1 МБ', `${ru.table.after}: 41`, `${ru.table.before}: 53`]) expect(shown).toContain(said)
})

test('из 1000 задач рисуется только видимая часть, а поиск находит любую', async () => {
  const many = Array.from({ length: 1000 }, (_, i) => row(`${i + 1}`, `Задача номер ${i + 1}`))
  page.unmount()
  page = mount(templates.default, { props: { core: { ...core, watch: async (_, on) => on({ ...view, sections: [{ ...view.sections[0]!, count: 1000, rows: many }] }) }, words: ru } })
  await flushPromises()
  expect(rows().length).toBeLessThan(100)
  await page.find('input[type="search"]').setValue('номер 987')
  await flushPromises()
  expect(rows().map((r) => r.find('.number').text())).toEqual(['987'])
})
