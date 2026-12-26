import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { afterEach, expect, test, vi } from 'vitest'
import { templates } from '.'
import type { Core, View } from '../core'
import { demo } from '../demo/core'
import { ru } from '../words'

let pages: VueWrapper[] = []
afterEach(() => {
  for (const page of pages) page.unmount()
  pages = []
})

const issue = 'shop-pay.4'
const path = '/work/shop'

async function opened(props: Record<string, unknown>, core: Core = demo('Task')) {
  const say = vi.spyOn(core, 'say')
  const popout = vi.spyOn(core, 'popout')
  const page = mount(templates.default, { props: { core, words: ru, ...props }, attachTo: document.body })
  pages.push(page)
  await flushPromises()
  return { page, say, popout }
}

/** Окно задачи; `change` правит её карточку в каждом снимке. */
async function window_(change: Partial<NonNullable<View['card']>> = {}) {
  const core = demo('Task')
  const watch = core.watch
  core.watch = (at, on) => watch(at, (view) => on({ ...view, card: view.card && { ...view.card, ...change } }))
  return opened({ popped: { path, issue, task: true } }, core)
}

test('окно задачи: критерии, что делает агент новое сверху и строка ему', async () => {
  const { page, say } = await window_()
  const task = page.find('.task')

  expect(task.text()).toContain(ru.taskWindow.ready)
  expect(task.text()).toContain('Почта недоступна: повтор через 5 минут')
  const did = task.findAll('.doing li').map((li) => li.text())
  expect(did[0]).toContain('Пишет тест: почта недоступна')
  expect(did.at(-1)).toContain('Прочитал 6 файлов')

  const field = task.find(`input[aria-label="${ru.taskWindow.write}"]`)
  await field.setValue('  проверь и пустое письмо ')
  await field.element.closest('form')!.dispatchEvent(new Event('submit', { cancelable: true }))
  await flushPromises()
  expect(say.mock.calls).toEqual([[path, '7c41e09b', 'проверь и пустое письмо']])
  expect((field.element as HTMLInputElement).value).toBe('')
})

test('не дошедшая строка остаётся в поле, и сказано почему', async () => {
  const { page, say } = await window_()
  say.mockRejectedValue({ why: 'unsent' })

  const field = page.find('.task input')
  await field.setValue('привет')
  await page.find('.task form').trigger('submit')
  await flushPromises()

  expect(page.find('.task [role="alert"]').text()).toContain('не доставлено')
  expect((field.element as HTMLInputElement).value).toBe('привет')
})

test('влитой задаче писать некуда', async () => {
  const { page } = await window_({ mark: 'done' })

  expect(page.find('.task').exists()).toBe(true)
  expect(page.find('.task input').exists()).toBe(false)
})

test('из окна задачи сессия открывается своим окном', async () => {
  const { page, popout } = await window_()

  await page.findAll('.task button').find((b) => b.text() === ru.openSession)!.trigger('click')

  expect(popout.mock.calls[0]![0]).toEqual({ path, issue })
})

test.each([
  ['список', { start: 'list' }, `[id="${issue}"]`],
  ['канбан', { start: 'board' }, `li[data-id="${issue}"] button.open`],
  ['задачи', {}, `[role="option"]`],
  ['задачи досками', { cards: true }, `li[data-id="${issue}"] button`],
])('двойной щелчок открывает окно задачи: %s', async (name, props, at) => {
  const { page, popout } = await opened(props)
  if (name.startsWith('задачи') && !('cards' in props)) {
    await page.findAll('button').find((b) => b.text().startsWith(ru.tasks))!.trigger('click')
    await flushPromises()
  }
  const all = page.findAll(at)
  const target = name === 'задачи' ? all.find((one) => one.text().includes('Письмо с чеком'))! : all[0]!

  await target.trigger('dblclick')

  expect(popout).toHaveBeenCalledTimes(1)
  expect(popout.mock.calls[0]![0]).toMatchObject({ path, issue, task: true })
  expect(popout.mock.calls[0]![1]).toBe('Задача 4, «Письмо с чеком»')
})

test('кнопка в инспекторе открывает окно задачи', async () => {
  const { page, popout } = await opened({ start: 'list', first: issue })

  await page.find(`aside.card button[aria-label="${ru.session.popout}"]`).trigger('click')

  expect(popout.mock.calls[0]![0]).toMatchObject({ path, issue, task: true })
})
