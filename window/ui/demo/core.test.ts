import { flushPromises, mount } from '@vue/test-utils'
import { expect, test } from 'vitest'
import { templates } from '../templates'
import { ru } from '../words'
import { demo } from './core'

test('страница на данных макета открывает эпик и карточку ждущей задачи', async () => {
  const page = mount(templates.default, { props: { core: demo('Kanban'), words: ru } })
  await flushPromises()
  expect(page.text()).toContain('Оплата картой')
  expect(page.text()).toContain('сделано 2 из 7')
  expect(page.find('aside.card').text()).toContain('Возвращать деньги сразу или после проверки менеджером?')
  page.unmount()
})

test('незнакомый экран не открывается пустым', () => {
  expect(() => demo('Nope')).toThrow('Nope')
})
