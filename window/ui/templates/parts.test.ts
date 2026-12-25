import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, test } from 'vitest'
import { defineComponent, h, ref } from 'vue'
import Icon, { type IconName } from './default/Icon.vue'
import Choice from './default/parts/Choice.vue'
import Menu from './default/parts/Menu.vue'
import { place } from './default/parts/place'
import Segments from './default/parts/Segments.vue'
import Switch from './default/parts/Switch.vue'

const options = ['bank', 'blog', 'shop', 'shot'].map((name) => ({ value: name, label: name }))

afterEach(() => (document.body.innerHTML = ''))

/** Список выбора на странице, открытый щелчком, и то, что он выбрал. */
async function opened(value = 'blog') {
  const picked: string[] = []
  const page = mount(Choice, { attachTo: document.body, props: { value, options, label: 'Проект', onPick: (v: string) => picked.push(v) } })
  const trigger = page.find('button').element
  trigger.click()
  await flushPromises()
  const list = () => document.querySelector<HTMLElement>('[role="listbox"]')
  const press = async (key: string) => {
    document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }))
    await flushPromises()
  }
  const active = () => document.getElementById(list()!.getAttribute('aria-activedescendant')!)!.textContent
  return { page, picked, trigger, list, press, active }
}

test('список открывается на выбранном, и у него одного галочка', async () => {
  const { list, active, trigger } = await opened()
  expect(document.activeElement).toBe(list())
  expect(trigger.getAttribute('aria-expanded')).toBe('true')
  expect(active()).toBe('blog')
  const marked = [...list()!.querySelectorAll('[role="option"]')].filter((o) => o.querySelector('svg'))
  expect(marked.map((o) => [o.textContent, o.getAttribute('aria-selected')])).toEqual([['blog', 'true']])
})

test('стрелки и Enter выбирают, список закрывается, фокус возвращается', async () => {
  const { picked, list, press, trigger } = await opened()
  await press('ArrowDown')
  await press('ArrowDown')
  await press('ArrowDown')
  await press('ArrowDown')
  await press('ArrowUp')
  await press('Enter')
  expect(picked).toEqual(['shop'])
  expect(list()).toBeNull()
  expect(document.activeElement).toBe(trigger)
})

test('набор букв переходит к пункту, повтор буквы перебирает такие же', async () => {
  const { active, press } = await opened('bank')
  for (const letter of 'shot') await press(letter)
  expect(active()).toBe('shot')

  document.body.innerHTML = ''
  const again = await opened('bank')
  await again.press('s')
  expect(again.active()).toBe('shop')
  await again.press('s')
  expect(again.active()).toBe('shot')
})

test('Esc и щелчок мимо закрывают без выбора и возвращают фокус', async () => {
  const { picked, list, press, trigger } = await opened()
  await press('Escape')
  expect(list()).toBeNull()
  expect(document.activeElement).toBe(trigger)

  await press('ArrowDown')
  expect(list()).not.toBeNull()
  document.querySelector('.shade')!.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }))
  await flushPromises()
  expect(list()).toBeNull()
  expect(document.activeElement).toBe(trigger)
  expect(picked).toEqual([])
})

test('меню открывает правый щелчок, недоступный пункт пропускается', async () => {
  const picked: string[] = []
  const items = [
    { value: 'copy', label: 'Скопировать' },
    { value: 'redo', label: 'Начать заново', disabled: true },
    { value: 'drop', label: 'Убрать', line: true },
  ]
  const page = mount(Menu, { attachTo: document.body, props: { items, label: 'Задача', onPick: (v: string) => picked.push(v) }, slots: { default: '<p>задача</p>' } })
  await page.find('p').trigger('contextmenu', { clientX: 10, clientY: 10 })
  await flushPromises()
  const menu = document.querySelector<HTMLElement>('[role="menu"]')!
  expect(menu.querySelectorAll('[role="separator"]')).toHaveLength(1)
  for (const key of ['ArrowDown', 'ArrowDown', 'Enter']) menu.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }))
  await flushPromises()
  expect(picked).toEqual(['drop'])
  expect(document.querySelector('[role="menu"]')).toBeNull()
})

test('меню не выходит за край окна и прокручивается, когда не помещается', () => {
  const view = { width: 800, height: 600 }
  const at = (left: number, top: number) => ({ left, top, right: left, bottom: top })
  expect(place(at(100, 100), { width: 200, height: 100 }, view, 4)).toEqual({ left: 100, top: 104, maxHeight: 488 })
  // У правого нижнего угла: влево и вверх.
  expect(place(at(790, 590), { width: 200, height: 100 }, view, 4)).toEqual({ left: 592, top: 486, maxHeight: 578 })
  // Пунктов больше, чем места: высота ограничена окном.
  expect(place(at(100, 100), { width: 200, height: 2000 }, view, 4)).toEqual({ left: 100, top: 104, maxHeight: 488 })
  expect(place(at(100, 500), { width: 200, height: 2000 }, view, 4)).toEqual({ left: 100, top: 8, maxHeight: 488 })
})

test('переключатель и ряд вариантов называют своё состояние и отвечают на клавиши', async () => {
  const toggle = mount(Switch, { props: { on: false, label: 'сама' } })
  await toggle.trigger('click')
  expect([toggle.attributes('aria-checked'), toggle.emitted('change')]).toEqual(['false', [[true]]])

  const value = ref('bank')
  const host = defineComponent(() => () => h(Segments, { value: value.value, options, label: 'Вид', onPick: (v: string) => (value.value = v) }))
  const row = mount(host, { attachTo: document.body })
  const checked = () => row.findAll('[role="radio"]').filter((r) => r.attributes('aria-checked') === 'true').map((r) => r.text())
  await row.find('[role="radio"]').trigger('keydown', { key: 'ArrowLeft' })
  expect(checked()).toEqual(['shot'])
  expect(document.activeElement?.textContent?.trim()).toBe('shot')
})

test('значка с незнакомым именем не бывает', () => {
  // vue-tsc падает, если ошибки типов здесь не станет.
  // @ts-expect-error
  const unknown: IconName = 'no-such-icon'
  expect(mount(Icon, { props: { name: 'code' } }).find('path').attributes('d')).toBeTruthy()
  expect(unknown).toBeTruthy()
})
