import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, test } from 'vitest'
import { demo } from '../demo/core'
import { ru } from '../words'
import { templates } from '.'

const pages: ReturnType<typeof mount>[] = []
afterEach(() => {
  for (const page of pages.splice(0)) page.unmount()
  localStorage.clear()
})

async function open() {
  const page = mount(templates.default, { props: { core: demo('Main'), words: ru }, attachTo: document.body })
  pages.push(page)
  await flushPromises()
  return page
}

const cube = (page: Awaited<ReturnType<typeof open>>, number: number) => page.get(`button.cube[aria-label^="${ru.cardTask(String(number))}:"]`)

test('очередь открывается схемой: этажи веток, кубики задач, подписи у идущих и ждущих', async () => {
  const page = await open()
  expect(page.findAll('.floor')).toHaveLength(5)
  expect(page.findAll('button.cube')).toHaveLength(7)
  expect(page.findAll('.sign.label').map((l) => l.get('b').text()).sort()).toEqual(['3', '4', '5'])
  expect(page.findAll('.sign.name strong').map((n) => n.text()).slice(1)).toEqual(['Ветка эпика', 'develop', 'release/1.9', 'main'])
  const steps = page.findAll('.sign.step').map((s) => s.text())
  expect(steps).toContain('Слияние 2 из 7')
  // На нижних этажах шаги не подписаны: там ветка и что на ней.
  expect(steps).toEqual(['Ждут 2', 'Код', 'Проверка', 'Приёмка', 'Слияние 2 из 7', 'Ревью', 'Прогон'])
  expect(page.findAll('.sign.name span').map((n) => n.text()).slice(2)).toEqual(['ждут выпуска: 1\u00a0эпик, 4\u00a0бага', 'выпускаете вы', 'v1.8.0, это видят покупатели'])
})

test('щелчок по кубику выбирает задачу', async () => {
  const page = await open()
  expect(cube(page, 3).attributes('aria-pressed')).toBe('true')
  await cube(page, 5).trigger('click')
  expect(cube(page, 5).attributes('aria-pressed')).toBe('true')
  expect(cube(page, 3).attributes('aria-pressed')).toBe('false')
})

test('щелчок по этажу показывает, что в нём лежит, а задача оттуда возвращает к карточке', async () => {
  const page = await open()
  await page.get('button[aria-label="Этаж: Ветка эпика"]').trigger('click')
  const panel = page.get(`aside[aria-label="${ru.scheme.floor}"]`)
  expect(panel.get('h2').text()).toBe('Ветка эпика')
  expect(panel.findAll('li b').map((b) => b.text())).toEqual(['1', '2'])
  await panel.get('li button').trigger('click')
  await flushPromises()
  expect(page.find(`aside[aria-label="${ru.scheme.floor}"]`).exists()).toBe(false)
  expect(cube(page, 1).attributes('aria-pressed')).toBe('true')
})

test('две кнопки поворачивают схему', async () => {
  const page = await open()
  const where = () => cube(page, 3).attributes('style')
  const before = where()
  await page.get(`button[aria-label="${ru.scheme.right}"]`).trigger('click')
  const right = where()
  expect(right).not.toBe(before)
  await page.get(`button[aria-label="${ru.scheme.left}"]`).trigger('click')
  expect(where()).toBe(before)
})

test('поиск со схемы ведёт в список', async () => {
  const page = await open()
  await page.get(`button[aria-label="${ru.find}"]`).trigger('click')
  await flushPromises()
  expect(page.find('input[type="search"]').exists()).toBe(true)
})
