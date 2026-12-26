import { flushPromises, mount } from '@vue/test-utils'
import { expect, test, vi } from 'vitest'
import type { Core, Demand, View } from '../core'
import { demo } from '../demo/core'
import { screens } from '../demo/shop'
import { ru } from '../words'
import App from './default/App.vue'
import { columns, dropped } from './default/tasks/board'

const screen = screens.TasksKanban!

async function open() {
  const core = demo('TasksKanban')
  let send: (view: View) => void = () => {}
  const act = vi.fn<Core['act']>(async () => {})
  const fixes = vi.fn(core.fixes)
  const watch: Core['watch'] = async (_, on) => void ((send = on), on(screen.view))
  const app = mount(App, { props: { core: { ...core, act, fixes, watch }, words: ru, cards: true } })
  await flushPromises()
  const press = async (text: string) => (await app.findAll('.fixes button').find((b) => b.text() === text)!.trigger('click'), flushPromises())
  return { app, act, fixes, press, send: async (view: View) => (send(view), flushPromises()) }
}

const sent = (act: { mock: { calls: [string, Demand][] } }) => act.mock.calls.map(([, what]) => what)

test('each hindrance is a card with one action, and there is one to fix all', async () => {
  const { app } = await open()
  const cards = app.findAll('.fixes li')
  expect(cards.map((c) => c.find('h3').text())).toEqual([
    'У «Подсказки при вводе» нет критериев',
    '«Сжать картинки каталога» и «Ленивая загрузка картинок» правят один файл',
    '«Страница результатов» называет удалённый файл',
  ])
  expect(cards.map((c) => c.findAll('button').map((b) => b.text()))).toEqual([['Взять'], ['Объединить'], ['Исправить']])
  expect(app.find('.fixes .all').text()).toBe('Исправить всё')
  app.unmount()
})

test('proposed criteria are shown first and written only on the second press', async () => {
  const { app, act, press } = await open()
  await press('Взять')
  expect(sent(act)).toEqual([])
  expect(app.find('.fixes .offered').text()).toContain('подсказки появляются после второй буквы')
  await press('Записать')
  expect(sent(act)).toEqual([{ do: 'criteria', issue: 'shop-find.4', criteria: ['подсказки появляются после второй буквы', 'стрелками можно выбрать подсказку'] }])
  app.unmount()
})

test('fix all applies what needs no reading and leaves criteria to be confirmed', async () => {
  const { app, act, press } = await open()
  await press('Исправить всё')
  expect(sent(act)).toEqual([
    { do: 'merge', issues: ['shop-52', 'shop-53'] },
    { do: 'path', issue: 'shop-find.5', from: 'resources/views/Search.blade.php' },
  ])
  expect(app.find('.fixes .offered').exists()).toBe(true)
  app.unmount()
})

test('tasks are checked when the section opens and when they change, not on every snapshot', async () => {
  const { app, fixes, send } = await open()
  expect(fixes).toHaveBeenCalledTimes(1)
  await send({ ...screen.view, now: [] })
  expect(fixes).toHaveBeenCalledTimes(1)
  await send({ ...screen.view, edited: screen.view.edited + 1 })
  expect(fixes).toHaveBeenCalledTimes(2)
  app.unmount()
})

test('a drop orders, defers or is refused with the reason', () => {
  const { view } = screen
  const queued = columns(view).ready.slice(0, 3)
  const led = { ...view, queue: queued }
  const [a, b, c] = queued.map((r) => r.id) as [string, string, string]

  expect(dropped(led, ru, c, 'ready', 'ready', 0)).toEqual({ tell: { do: 'order', issues: [c, a, b] } })
  expect(dropped(led, ru, a, 'ready', 'later', 0)).toEqual({ tell: { do: 'defer', issues: [a] } })
  expect(dropped(led, ru, a, 'ready', 'done', 0)).toEqual({ trouble: ru.board.refuse.done })
  expect(dropped(led, ru, 'shop-60', 'later', 'ready', 0)).toEqual({ trouble: ru.board.refuse.ready })
  expect(dropped(view, ru, a, 'ready', 'ready', 1)).toEqual({ trouble: ru.board.unqueued })
})

test('a card dragged over another column is told, over a refusing one stays and says why', async () => {
  const { app, act } = await open()
  // jsdom не раскладывает: колонки встают в ряд по сто точек.
  const columns = app.findAll('[data-column]')
  columns.forEach((c, i) => (c.element.getBoundingClientRect = () => ({ left: i * 100, right: i * 100 + 99, top: 0, height: 500 }) as DOMRect))
  const drag = async (to: string) => {
    const x = columns.findIndex((c) => c.attributes('data-column') === to) * 100 + 50
    await app.find('[data-column="ready"] [data-id="shop-pay.6"]').trigger('pointerdown', { button: 0, clientX: 350, clientY: 100 })
    for (const type of ['pointermove', 'pointerup']) window.dispatchEvent(new MouseEvent(type, { clientX: x, clientY: 100 }))
    await flushPromises()
  }

  await drag('done')
  expect(sent(act)).toEqual([])
  expect(app.find('.refused').text()).toBe(ru.board.refuse.done)
  await drag('later')
  expect(sent(act)).toEqual([{ do: 'defer', issues: ['shop-pay.6'] }])
  expect(app.find('.refused').exists()).toBe(false)
  app.unmount()
})
