import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { templates } from '.'
import type { Card, Core, Row, View } from '../core'
import { demo } from '../demo/core'
import { ru } from '../words'

let pages: VueWrapper[] = []
beforeEach(() => void vi.useFakeTimers())
afterEach(() => {
  for (const page of pages) page.unmount()
  pages = []
  vi.useRealTimers()
  localStorage.clear()
})

const asked = 'shop-pay.3'
const other = 'shop-pay.4'
const question = 'Возвращать деньги сразу или после проверки менеджером?'
/** Всё, что есть только в карточке задачи 3: под названием другой этого быть не должно. */
const own = [question, 'app/Services/Refund.php']

/** Программа, что отвечает на выбор карточкой через 500 мс. */
function slow() {
  const core = demo('Main')
  let view: View
  let send: (view: View) => void
  const cards: Record<string, Card> = {}
  const { watch, look } = core
  core.look = async (id) => {
    if (!cards[asked]) {
      // Карточку макета отдаёт он сам; вторая задача получается из неё же.
      await look(asked)
    }
    setTimeout(() => send({ ...view, card: cards[id] ?? null }), 500)
  }
  core.watch = (at, on) =>
    watch(at, (first) => {
      if (first.card) {
        const card = { ...first.card, model: 'opus-999', tokens: { spent: 1_400_000, cap: 20_000_000 } }
        cards[asked] = card
        cards[other] = { ...card, id: other, number: '4', title: 'Письмо с чеком', ask: null, model: 'sonnet-4', tokens: { spent: 2_500_000, cap: 20_000_000 }, changes: null }
        return
      }
      ;[view, send] = [first, on]
      on(first)
    })
  const act = vi.spyOn(core, 'act')
  /** Человек взял задачу 3 себе: строка по-прежнему ждёт его, но вопроса в ней нет. */
  const take = () => {
    const mine = { since: '2026-12-24T14:20:00+05:00', folder: '/work/shop-3', passed: null, tail: '', flaw: null }
    const own = (rows: Row[]) => rows.map((r) => (r.id === asked ? { ...r, mine } : r))
    view = { ...view, queue: own(view.queue), sections: view.sections.map((x) => ({ ...x, rows: own(x.rows) })) }
    send({ ...view, card: cards[other]! })
  }
  return { core, act, cards, take, push: () => send({ ...view, card: cards[asked]! }) }
}

async function opened(core: Core, props: Record<string, unknown> = {}) {
  const page = mount(templates.default, { props: { core, words: ru, start: 'list', ...props }, attachTo: document.body })
  pages.push(page)
  await flushPromises()
  return page
}
const pick = async (page: VueWrapper, id: string) => {
  await page.find(`[id="${id}"]`).trigger('click')
  await flushPromises()
}
const later = async () => {
  await vi.advanceTimersByTimeAsync(500)
  await flushPromises()
}

test('выбор другой задачи: инспектор на месте и сразу про новую, чужого не видно', async () => {
  const { core, act } = slow()
  const page = await opened(core)
  await later()
  const panel = page.find('.window > aside.card').element
  expect(panel.textContent).toContain(question)

  // Ширину середины меняет только появление и уход соседей: их не должно быть.
  const moved: Node[] = []
  const watcher = new MutationObserver((all) => all.forEach((m) => moved.push(...m.addedNodes, ...m.removedNodes)))
  watcher.observe(page.find('.window').element, { childList: true })
  await pick(page, other)

  expect(page.find('.window > aside.card').element).toBe(panel)
  expect(panel.querySelector('h2')!.textContent).toBe('Письмо с чеком')
  expect(panel.textContent).toContain(ru.cardTask('4'))
  expect(panel.textContent).toContain('пишет код')
  expect(panel.textContent).toContain(ru.stepNames.code)
  for (const said of own) expect(panel.textContent).not.toContain(said)
  expect(panel.querySelector('textarea')).toBeNull()
  window.dispatchEvent(new KeyboardEvent('keydown', { key: '1' }))
  await flushPromises()
  expect(act).not.toHaveBeenCalled()

  await later()
  expect(panel.textContent).toContain('sonnet-4')
  expect(panel.textContent).toContain('2,5')
  // Задачу 5 ещё не открывали: модель и токены прежней под её названием стоять не должны.
  await pick(page, 'shop-pay.5')
  expect(panel.querySelector('h2')!.textContent).toBe('История платежей')
  expect(panel.textContent).not.toContain('sonnet-4')
  expect(panel.textContent).not.toContain('2,5')
  expect(moved.filter((n) => n instanceof Element)).toEqual([])
  watcher.disconnect()
})

test('открытая раньше карточка видна целиком сразу, свежая заменяет её на месте', async () => {
  const { core, act, cards, push } = slow()
  const page = await opened(core)
  await later()
  await pick(page, other)
  await later()
  await pick(page, asked)

  const panel = page.find('.window > aside.card').element
  for (const said of own) expect(panel.textContent).toContain(said)
  const heading = panel.querySelector('h2')
  const card = panel.querySelector('.you')
  // Вопрос мог смениться, пока задачу не смотрели: по виденному не отвечают.
  const press = async () => {
    window.dispatchEvent(new KeyboardEvent('keydown', { key: '1' }))
    await flushPromises()
  }
  await press()
  expect(act).not.toHaveBeenCalled()
  await later()

  cards[asked] = { ...cards[asked]!, events: [{ at: '2026-12-24T14:20:00+05:00', text: 'свежее событие', by: 'agent' }] }
  push()
  await flushPromises()
  expect(panel.textContent).toContain('свежее событие')
  expect(panel.querySelector('h2')).toBe(heading)
  expect(panel.querySelector('.you')).toBe(card)
  await press()
  expect(act).toHaveBeenCalledOnce()
})

test('задача, взятая себе, не показывает прежний вопрос по виденной карточке', async () => {
  const { core, take } = slow()
  const page = await opened(core)
  await later()
  await pick(page, other)
  await later()
  take()
  await pick(page, asked)

  const panel = page.find('.window > aside.card').element
  expect(panel.textContent).toContain(own[1])
  expect(panel.textContent).not.toContain(question)
})

test('вид «Сессия»: сразу про новую задачу, без чужого вопроса', async () => {
  const { core } = slow()
  const page = await opened(core, { session: 'split' })
  await later()
  const panel = page.find('section.agent').element

  await page.findAll('.column button').find((b) => b.text().includes('Письмо с чеком'))!.trigger('click')
  await flushPromises()

  expect(page.find('section.agent').element).toBe(panel)
  expect(panel.textContent).toContain('Письмо с чеком')
  expect(panel.textContent).not.toContain(ru.session.asks)
  expect(panel.textContent).not.toContain(ru.session.none)
})

test('окно задачи: название и состояние до ответа программы', async () => {
  const { core } = slow()
  const page = await opened(core, { popped: { path: '/work/shop', issue: other, task: true } })

  expect(page.find('.titlebar').text()).toBe(ru.taskWindow.title('4', 'Письмо с чеком'))
  expect(page.find('.task').text()).toContain('пишет код')
  expect(page.find('.task').text()).not.toContain('opus-999')
})

test('раздел «Задачи»: открытый инспектор остаётся на месте', async () => {
  const { core } = slow()
  const page = await opened(core, { start: 'scheme' })
  await page.findAll('button').find((b) => b.text().startsWith(ru.tasks))!.trigger('click')
  await later()
  const rows = () => page.findAll('[role="option"]')
  await rows().find((r) => r.text().includes('Возврат денег'))!.trigger('click')
  await later()
  const panel = page.find('.window > aside.card').element

  await rows().find((r) => r.text().includes('Письмо с чеком'))!.trigger('click')
  await flushPromises()

  expect(page.find('.window > aside.card').element).toBe(panel)
  expect(panel.querySelector('h2')!.textContent).toBe('Письмо с чеком')
  expect(panel.textContent).not.toContain(question)
})
