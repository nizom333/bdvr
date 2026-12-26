import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, expect, test } from 'vitest'
import type { Core, Demand, View } from '../core'
import { screens } from '../demo/shop'
import { ru } from '../words'
import { templates } from '.'
import StopMark from './default/inspector/StopMark.vue'

const view: View = {
  project: 'shop',
  edited: 0,
  running: true,
  paused: false,
  resume: null,
  card: null,
  reading: false,
  progress: { title: 'Оплата', parts: [0, 0, 1, 1, 0] },
  now: [
    { id: 'a', title: 'Возврат', mark: 'yours', words: 'спрашивает', program: false, time: { secs: 840, since: null }, session: null },
    { id: 'b', title: 'Чек', mark: 'works', words: 'пишет код', program: false, time: { secs: 180, since: null }, session: 'cd34' },
  ],
  queue: [],
  sections: [],
  done: [],
  five_hours: null,
  week: null,
  troubles: [],
  places: [],
  asked: [],
  forecast: null,
  next: [{ epic: true, id: 'e', title: 'Поиск', left: 5, start: { at: '2030-01-01T16:25:00', after: 0 } }],
  chain: false,
  accept: false, always: false,
  road: { epic: true, base: 'develop', live: null, branch: null, stops: [] },
  unreleased: [], version: null, land: null,
}

function program(shown: View = view) {
  const asked: Demand[] = []
  const copied: (string | null)[] = []
  const core: Core = {
    compose: {} as Core['compose'],
    system: 'mac',
    window: async () => {},
    projects: async () => [{ path: '/work/shop', running: true, chosen: true }],
    watch: async (_, on) => on(shown),
    review: async () => ({ files: [], tip: '', editor: null }), diffLines: async () => ({ lines: [], cut: false }), openFile: async () => {}, neverHere: async () => ({ rule: 'label' }),
    fixes: async () => [],
    propose: async () => [],
    look: async () => {},
    act: async (_, what) => void asked.push(what),
    copy: async (_, session) => void copied.push(session),
    terminal: async () => ({ input: async () => {}, close: async () => {} }),
    start: () => Promise.reject(),
    say: async () => {},
    popout: async () => {},
    popin: async () => {},
    returned: async () => {},
  }
  return { core, asked, copied }
}

async function open(core: Core) {
  const page = mount(templates.default, { props: { core, words: ru }, attachTo: document.body })
  await flushPromises()
  return page
}

const panel = (page: Awaited<ReturnType<typeof open>>) => page.get('aside.side')
const resize = (width: number) => {
  window.innerWidth = width
  window.dispatchEvent(new Event('resize'))
}
const press = (init: KeyboardEventInit) => window.dispatchEvent(new KeyboardEvent('keydown', init))

beforeEach(() => {
  localStorage.clear()
  window.innerWidth = 1440
  document.body.innerHTML = ''
})

test('панель сжимают кнопка и ⌃⌘S, и это переживает перезапуск', async () => {
  const page = await open(program().core)
  expect(panel(page).classes()).not.toContain('compact')

  await page.get(`button[aria-label="${ru.collapse}"]`).trigger('click')
  expect(panel(page).classes()).toContain('compact')
  page.unmount()

  const again = await open(program().core)
  expect(panel(again).classes()).toContain('compact')
  press({ ctrlKey: true, metaKey: true, code: 'KeyS' })
  await flushPromises()
  expect(panel(again).classes()).not.toContain('compact')
  again.unmount()
})

test('уже 1100 панель сжата сама, шире — снова полная', async () => {
  const page = await open(program().core)

  resize(1099)
  await flushPromises()
  expect(panel(page).classes()).toContain('compact')
  resize(1100)
  await flushPromises()
  expect(panel(page).classes()).not.toContain('compact')
  page.unmount()
})

test('двойной щелчок по краю возвращает ширину', async () => {
  localStorage.setItem('panel', JSON.stringify({ width: 320, folded: false }))
  const page = await open(program().core)
  expect(panel(page).attributes('style')).toContain('320px')

  await page.get('.edge').trigger('dblclick')

  expect(panel(page).attributes('style') ?? '').not.toContain('width')
  page.unmount()
})

test('«сама» просит включить, а без неё у следующих сколько задач, а не время', async () => {
  const off = program()
  const page = await open(off.core)
  expect(panel(page).text()).toContain(`Поиск${ru.tasksLeft(5)}`)

  await page.get('[role="switch"]').trigger('click')
  expect(off.asked).toEqual([{ do: 'chain', on: true }])
  page.unmount()

  const on = await open(program({ ...view, chain: true }).core)
  expect(panel(on).text()).toContain('Поискв 16:25')
  on.unmount()
})

const quiet = (page: Awaited<ReturnType<typeof open>>) => page.findAll('button').find((b) => b.text() === ru.addTask)!

test('строка в колонке доски записывает задачу, пустую не шлёт, при отказе не теряет', async () => {
  // Доска есть только у непустой очереди.
  const fine = program(screens.Main!.view)
  const page = mount(templates.default, { props: { core: fine.core, words: ru, start: 'board' }, attachTo: document.body })
  await flushPromises()
  await quiet(page).trigger('click')
  const field = page.get(`input[aria-label="${ru.newTask}"]`)

  await field.setValue('   ')
  await field.trigger('keydown.enter')
  await field.setValue('Чек на почту')
  await field.trigger('keydown.enter')
  await flushPromises()

  expect(fine.asked).toEqual([{ do: 'new', title: 'Чек на почту' }])
  expect(page.find('input[aria-label="Новая задача"]').exists()).toBe(false)
  page.unmount()

  const refusing = { ...program(screens.Main!.view).core, act: async () => Promise.reject({ why: 'no_board' }) }
  const again = mount(templates.default, { props: { core: refusing, words: ru, start: 'board' }, attachTo: document.body })
  await flushPromises()
  await quiet(again).trigger('click')
  const kept = again.get(`input[aria-label="${ru.newTask}"]`)
  await kept.setValue('Чек')
  await kept.trigger('keydown.enter')
  await flushPromises()
  expect((kept.element as HTMLInputElement).value).toBe('Чек')
  again.unmount()
})

test('кнопка у задачи с сессией открывает её сессию в окне', async () => {
  const one = program()
  const page = await open(one.core)
  const buttons = panel(page).findAll(`button[aria-label="${ru.openSession}"]`)
  expect(buttons).toHaveLength(1)

  await buttons[0]!.trigger('click')
  await flushPromises()

  expect(page.find('section.agent').exists()).toBe(true)
  expect(one.asked).toEqual([])
  page.unmount()
})

test('без данных о лимите его блока нет', async () => {
  const page = await open(program().core)
  expect(panel(page).text()).not.toContain(ru.limit)
  page.unmount()

  const known = await open(program({ ...view, week: { used: 61, resets: '2030-01-01T00:00:00Z' } }).core)
  expect(panel(known).text()).toContain(ru.week)
  expect(panel(known).text()).not.toContain(ru.fiveHours)
  known.unmount()
})

test('остановка без кнопки — только отметка, с кнопкой ставится и снимается', () => {
  expect(mount(StopMark, { props: { words: ru } }).element.tagName).toBe('SPAN')
  const button = mount(StopMark, { props: { words: ru, pressed: false } })
  expect(button.element.tagName).toBe('BUTTON')
  expect(button.attributes('aria-pressed')).toBe('false')
})
