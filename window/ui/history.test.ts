import { mount } from '@vue/test-utils'
import { expect, test } from 'vitest'
import { defineComponent, h } from 'vue'
import { useHistory } from './history'

function walk() {
  let place = { task: 'a' }
  let history!: ReturnType<typeof useHistory<typeof place>>
  const page = mount(
    defineComponent(() => {
      history = useHistory(
        () => place,
        (p) => (place = p),
      )
      return () => h('div')
    }),
  )
  const open = (task: string) => history.visit(() => (place = { task }))
  const press = (code: string) => window.dispatchEvent(new KeyboardEvent('keydown', { code, metaKey: true }))
  return { history, page, open, press, at: () => place.task }
}

test('назад и вперёд ходят по открытому, повтор места не плодит', () => {
  const { history, page, open, at } = walk()
  expect([history.canBack.value, history.canForward.value]).toEqual([false, false])
  history.back()
  open('b')
  open('b')
  open('c')
  history.back()
  history.back()
  expect(at()).toBe('a')
  expect(history.canBack.value).toBe(false)
  history.forward()
  expect(at()).toBe('b')
  page.unmount()
})

test('новый переход из середины забывает то, что было впереди', () => {
  const { history, page, open, at } = walk()
  open('b')
  history.back()
  open('c')
  expect(history.canForward.value).toBe(false)
  history.back()
  expect(at()).toBe('a')
  page.unmount()
})

test('⌘[ и ⌘] делают то же', () => {
  const { page, open, press, at } = walk()
  open('b')
  press('BracketLeft')
  expect(at()).toBe('a')
  press('BracketRight')
  expect(at()).toBe('b')
  page.unmount()
})
