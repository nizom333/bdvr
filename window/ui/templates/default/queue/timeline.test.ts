// @vitest-environment jsdom
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { ru } from '../../../words'
import { told } from './TimelineTrack.vue'

const START = Date.parse('2026-12-24T14:21:00+05:00')

/** Часы поддельные и встают до того, как окно их прочтёт. */
async function open() {
  vi.resetModules()
  const [{ default: App }, { demo }, { ru }] = await Promise.all([import('../App.vue'), import('../../../demo/core'), import('../../../words')])
  const core = demo('Kanban')
  const act = vi.spyOn(core, 'act')
  const page = mount(App, { props: { core, words: ru, start: 'board' }, attachTo: document.body })
  await flushPromises()
  return { page, act }
}

beforeEach(() => void vi.useFakeTimers({ now: START }))
afterEach(() => {
  vi.useRealTimers()
  document.body.innerHTML = ''
})

type Page = Awaited<ReturnType<typeof open>>['page']
const timeline = (page: Page) => page.find('.timeline')
const play = async (page: Page) => {
  await page.findAll('.timeline header button')[0]!.trigger('click')
}

test('шкала по строке на место и строка человека, отрезок называет задачу, шаг и сроки', async () => {
  const { page } = await open()
  expect(page.findAll('.timeline .name').map((n) => n.text())).toEqual(['Место 1', 'Место 2', 'Вы'])
  const bar = timeline(page).find('button[aria-label^="Задача 3"]')
  expect(bar.attributes('aria-label')).toMatch(/^Задача 3 «Возврат денег»: код, \d\d:48–\d\d:07$/)
  await bar.trigger('pointerenter')
  expect(timeline(page).find('[role="tooltip"]').text()).toBe(bar.attributes('aria-label'))
  await bar.trigger('pointerleave')
  expect(timeline(page).find('[role="tooltip"]').exists()).toBe(false)
})

test('черта сама идёт не чаще раза в 15 секунд и стоит, пока окна не видно', async () => {
  const { page } = await open()
  const where = () => timeline(page).find('.slide').attributes('style')
  const first = where()
  await vi.advanceTimersByTimeAsync(10_000)
  expect(where()).toBe(first)
  await vi.advanceTimersByTimeAsync(10_000)
  expect(where()).not.toBe(first)

  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true)
  const still = where()
  await vi.advanceTimersByTimeAsync(600_000)
  expect(where()).toBe(still)
  hidden.mockRestore()
})

test('пущенное время двигает черту и вид над шкалой, а Esc возвращает настоящее', async () => {
  const { page } = await open()
  const column = () => page.find('.timeline').element.parentElement!.firstElementChild!.textContent
  const before = column()
  await play(page)
  expect(timeline(page).text()).toContain('Это прогноз')
  await vi.advanceTimersByTimeAsync(60_000)
  expect(timeline(page).find('.line b').text()).toMatch(/^прогноз на /)
  const forecast = column()
  expect(forecast).not.toBe(before)
  expect(forecast).not.toContain('ждёт вашего ответа')

  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await flushPromises()
  expect(timeline(page).find('.line b').text()).toContain('сейчас')
  // Настоящее — с прошедшей минутой: задача 3 снова ждёт, у задачи 4 осталось меньше.
  expect(column()).toContain('ждёт вашего ответа')
  expect(column()).toMatch(/ещё 2\sмин/)
})

test('нажатие под прогнозом только возвращает настоящее', async () => {
  const { page, act } = await open()
  await play(page)
  await vi.advanceTimersByTimeAsync(1000)
  const button = page.findAll('button').find((b) => b.text() === 'Передать' || b.attributes('aria-label') === 'Пауза')!
  await button.trigger('pointerdown')
  await button.trigger('click')
  expect(timeline(page).text()).not.toContain('Это прогноз')
  expect(act).not.toHaveBeenCalled()
})

test('прогноз доходит до конца и стоит там', async () => {
  const { page } = await open()
  await play(page)
  await vi.advanceTimersByTimeAsync(300_000)
  const end = timeline(page).find('.line b').text()
  await vi.advanceTimersByTimeAsync(60_000)
  expect(timeline(page).find('.line b').text()).toBe(end)
})

test('ожидание всего эпика подсказка задачей не называет, и без прогноза тоже', () => {
  const bar = { kind: 'you', task: null, stage: null, stop: null, from: START, to: START + 60_000, rough: false } as const
  expect(told(bar, undefined, START + 60_000, ru)).toMatch(/^Эпик: /)
  expect(told({ ...bar, task: 'shop-pay.3' }, undefined, START + 60_000, ru)).toMatch(/^Задача /)
})
