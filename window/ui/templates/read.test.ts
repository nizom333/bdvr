import { flushPromises, mount } from '@vue/test-utils'
import { defineComponent, h } from 'vue'
import { expect, test } from 'vitest'
import type { Core, Demand, Review } from '../core'
import { ru } from '../words'
import Changes from './default/read/Changes.vue'
import { useReview } from './default/read/review'

const review = (read: boolean, editor: string | null): Review => ({
  tip: 'abc',
  editor,
  files: [{ path: 'pay.php', kind: 'new', added: 1, removed: 0, key: 'k', read, place: { rule: 'risky', why: null, lines: null } }],
})

async function open(editor: string | null) {
  const asked: Demand[] = []
  let done = false
  const core = {
    review: async () => review(done, editor),
    diffLines: async () => ({ lines: [{ old: null, new: 1, sign: '+', text: '<img src=x onerror=alert(1)>' }], cut: false }),
    act: async (_: string, what: Demand) => {
      asked.push(what)
      if (what.do === 'read') done = true
    },
  } as unknown as Core
  const host = defineComponent(() => {
    const shown = useReview(core, ru, () => '/p', () => 'shop-6', () => 1)
    return () => h(Changes, { core, words: ru, path: '/p', shown, title: 'Задача', land: { since: 's' }, from: new DOMRect() })
  })
  const page = mount(host, { attachTo: document.body })
  await flushPromises()
  const button = (text: string) => page.findAll('button').find((b) => b.text() === text)
  return { page, asked, button }
}

test('влить можно после прочтения отмеченного, и уходит тот код, что на листе', async () => {
  const { page, asked, button } = await open('PhpStorm')
  expect(button(ru.land)!.attributes('disabled')).toBeDefined()
  await button(ru.read.did)!.trigger('click')
  await flushPromises()
  await button(ru.land)!.trigger('click')
  await flushPromises()
  expect(asked).toEqual([
    { do: 'read', key: 'k' },
    { do: 'land', issue: 'shop-6', tip: 'abc', since: 's' },
  ])
  page.unmount()
})

test('код из файла показан текстом, а без редактора нет и кнопки', async () => {
  const { page, button } = await open(null)
  expect(page.find('img').exists()).toBe(false)
  expect(page.text()).toContain('<img src=x onerror=alert(1)>')
  expect(button(ru.read.open('PhpStorm'))).toBeUndefined()
  expect(page.findAll('button').some((b) => b.text().startsWith('Открыть'))).toBe(false)
  page.unmount()
})
