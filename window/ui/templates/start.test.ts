// @vitest-environment jsdom
import { flushPromises, mount } from '@vue/test-utils'
import { expect, test, vi } from 'vitest'
import type { Demand, Plan } from '../core'
import { demo } from '../demo/core'
import { screens } from '../demo/shop'
import { ru } from '../words'
import Start from './default/start/Start.vue'
import Chosen from './default/tasks/Chosen.vue'

// Прогноз образца снят на эту минуту: по другим часам все его отрезки уже в прошлом.
vi.hoisted(() => vi.setSystemTime(new Date('2026-12-24T14:21:00+05:00')))
const screen = screens.Start!
/** Экран «Начать», и что он попросил сделать: поручение «назначить» программа запоминает. */
async function opened() {
  const acts: Demand[] = []
  let plan: Plan | null = null
  const act = vi.fn(async (_: string, what: Demand) => void acts.push(what))
  const core = { ...demo('Start'), start: async () => ({ ...screen.ahead!, plan }), propose: async () => ['есть подсказки'], act }
  const tell = vi.fn(async (what: Demand) => {
    acts.push(what)
    if (what.do === 'start') plan = { target: what.target, at: what.at, parallel: what.parallel, accept: what.accept, always: what.always }
    if (what.do === 'unstart') plan = null
  })
  const page = mount(Start, { props: { core, words: ru, path: '/work/shop', target: screen.starts!, view: screen.view, selected: '', tell } })
  await flushPromises()
  const press = async (text: string) => {
    await page.findAll('button').find((b) => b.text().startsWith(text))!.trigger('click')
    await flushPromises()
  }
  return { page, acts, press }
}

test('«Звать меня» сразу меняет срок и сколько раз позовёт', async () => {
  const { page, press } = await opened()
  expect(page.text()).toContain('Вы понадобитесь 2 раза')
  await press('Только в беде')
  expect(page.text()).not.toContain('Вы понадобитесь 2 раза')
})

test('выбранное назначается одним поручением и тут же отменяется', async () => {
  const { acts, press } = await opened()
  await press('По три')
  await press('Поставить следующим')
  expect(acts).toEqual([{ do: 'start', target: { epic: 'shop-search' }, at: null, parallel: 3, accept: false, always: false }])
  await press('Отменить запуск')
  expect(acts.at(-1)).toEqual({ do: 'unstart', target: { epic: 'shop-search' } })
})

test('задача без критериев названа, а предложенные записываются только после показа', async () => {
  const { page, acts, press } = await opened()
  expect(page.text()).toContain('У «Подсказки при вводе» нет критериев.')
  await press('Взять предложенные')
  expect(page.text()).toContain('есть подсказки')
  expect(acts).toEqual([])
  await press('Записать эти')
  expect(acts).toEqual([{ do: 'criteria', issue: 'shop-find.4', criteria: ['есть подсказки'] }])
})

test('выбранные задачи начинают группой с названным именем', async () => {
  const tell = vi.fn(async (_: Demand) => {})
  const rows = screen.ahead!.view.queue.slice(0, 2)
  const page = mount(Chosen, { props: { rows, words: ru, bar: false, tell, width: 280 } })
  await page.findAll('button').find((b) => b.text() === 'Начать')!.trigger('click')
  await page.find('input').setValue('поиск')
  await page.find('form').trigger('submit')
  await flushPromises()
  expect(tell.mock.calls).toEqual([[{ do: 'group', issues: ['shop-find.1', 'shop-find.2'], name: 'поиск' }]])
  expect(page.emitted('start')).toEqual([[{ group: 'поиск' }]])
})
