// @vitest-environment jsdom
import '../../../demo/freeze'
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, test, vi } from 'vitest'
import type { Demand, View } from '../../../core'
import { demo } from '../../../demo/core'
import { screens } from '../../../demo/shop'
import { move } from '../../../motion'
import { ru } from '../../../words'
import { templates } from '../..'
import EpicStack from './EpicStack.vue'
import Kanban from './Kanban.vue'

vi.mock('../../../motion', async (original) => ({ ...(await original<typeof import('../../../motion')>()), move: vi.fn() }))
afterEach(() => vi.restoreAllMocks())

const { view } = screens.Kanban!
const board = (tell = vi.fn<(what: Demand) => Promise<void>>().mockResolvedValue()) => ({
  tell,
  page: mount(Kanban, { props: { view, words: ru, selected: '', system: 'mac', tell, copy: demo('Kanban').copy.bind(null, '') }, attachTo: document.body }),
})
const column = (page: ReturnType<typeof board>['page'], name: string) => page.find(`section[aria-label="${name}"]`)
const numbers = (page: ReturnType<typeof board>['page'], name: string) => column(page, name).findAll('li .head b').map((b) => b.text())
/** Снимок, где у задач другие шаги. */
const stepped = (steps: Record<string, number>): View => ({ ...view, queue: view.queue.map((r) => (r.number in steps ? { ...r, step: steps[r.number]! } : r)) })

test('колонки по шагам, влитые — чёрные номера в блоке ветки, пустая говорит «Пусто»', () => {
  const { page } = board()

  expect(['Ждут', 'Код', 'Проверка', 'Приёмка'].map((name) => numbers(page, name))).toEqual([['6', '7'], ['3', '4'], ['5'], []])
  expect(column(page, 'Приёмка').text()).toContain('Пусто')
  expect(page.findAll('.landed').map((n) => n.text())).toEqual(['1', '2'])
  expect(page.text()).toContain('Дальше эпик целиком')
  expect(page.text()).toContain('shop-pay-integration')
  page.unmount()
})

test('две задачи перешли дальше — обе едут от своих прежних мест', async () => {
  // Место на экране — по колонке: в jsdom раскладки нет.
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
    const at = ['Ждут', 'Код', 'Проверка', 'Приёмка'].indexOf(this.closest('.column')?.getAttribute('aria-label') ?? '')
    return { left: at * 150, top: 0, width: 135, height: 100 } as DOMRect
  })
  const { page } = board()
  vi.mocked(move).mockClear()

  await page.setProps({ view: stepped({ 4: 1, 5: 2 }) })

  const moves = vi.mocked(move).mock.calls.map(([el, from]) => [(el as HTMLElement).dataset.id, from.left, el.getBoundingClientRect().left])
  expect(moves).toContainEqual(['shop-pay.4', 150, 300])
  expect(moves).toContainEqual(['shop-pay.5', 300, 450])
  page.unmount()
})

test('порядок меняют клавишами; раньше той, которую ждут, нельзя, и это сказано словами', async () => {
  const { page, tell } = board()
  const press = (number: string, key: string) => page.find(`[data-id="shop-pay.${number}"] .open`).trigger(`keydown.${key}`, { altKey: true })
  await page.setProps({ view: { ...view, queue: view.queue.map((r) => (r.number === '7' ? { ...r, waits_for: ['shop-pay.6'] } : r)) } })

  await press('7', 'up')

  expect(page.find('[role="status"]').text()).toBe('Задача 7 ждёт задачу 6: раньше неё не поставить')
  expect(tell).not.toHaveBeenCalled()
  expect(numbers(page, 'Ждут')).toEqual(['6', '7'])

  await page.setProps({ view: { ...view } })
  await press('7', 'up')

  expect(tell).toHaveBeenCalledWith({ do: 'order', issues: ['shop-pay.7', 'shop-pay.6'] })
  expect(numbers(page, 'Ждут')).toEqual(['7', '6'])
  page.unmount()
})

test('отказ программы возвращает прежний порядок', async () => {
  const { page } = board(vi.fn().mockRejectedValue({ why: 'no_queue' }))

  await page.find('[data-id="shop-pay.6"] .open').trigger('keydown.down', { altKey: true })
  await new Promise((done) => setTimeout(done))

  expect(numbers(page, 'Ждут')).toEqual(['6', '7'])
  expect(page.find('[role="status"]').text()).toBe('очереди нет')
  page.unmount()
})

test('карточка говорит номер, риск, сложность, что происходит и с какого времени', () => {
  const { page } = board()

  const label = page.find('[data-id="shop-pay.3"] .open').attributes('aria-label')!
  expect(label).toContain('Задача 3, Возврат денег, ждёт вашего ответа, с ')
  expect(label).toContain('сложная, рискованная, С остановкой')
  expect(page.find('[data-id="shop-pay.4"]').text()).toMatch(/ещё 3\sмин/)
  expect(page.find('[data-id="shop-pay.4"] .terminal').attributes('aria-label')).toBe('Открыть сессию: 4')
  page.unmount()
})

test('ждущую карточку переносят указателем на место другой', async () => {
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
    const at = [...(this.parentElement?.children ?? [])].indexOf(this)
    return { left: 0, top: at * 60, width: 135, height: 55 } as DOMRect
  })
  const { page, tell } = board()
  const pointer = (target: EventTarget, type: string, clientY: number) => target.dispatchEvent(new MouseEvent(type, { clientY, button: 0, bubbles: true }))

  pointer(page.find('[data-id="shop-pay.7"]').element, 'pointerdown', 80)
  pointer(window, 'pointermove', 10)
  pointer(window, 'pointerup', 10)
  await page.vm.$nextTick()

  expect(tell).toHaveBeenCalledWith({ do: 'order', issues: ['shop-pay.7', 'shop-pay.6'] })
  expect(numbers(page, 'Ждут')).toEqual(['7', '6'])
  page.unmount()
})

test('поиск с доски открывает список', async () => {
  const page = mount(templates.default, { props: { core: demo('Kanban'), words: ru, start: 'board' }, attachTo: document.body })
  await flushPromises()
  expect(page.find('.kanban').exists()).toBe(true)

  await page.find(`button[aria-label="${ru.find}"]`).trigger('click')
  await flushPromises()

  expect(page.find('.kanban').exists()).toBe(false)
  expect(document.activeElement?.tagName).toBe('INPUT')
  page.unmount()
})

test('блоки после задач — только те шаги, что очередь сделает', () => {
  const stack = (names: string[], road: Partial<View['road']> = {}) => {
    const queue = view.queue.map((r) => ({ ...r, steps: r.steps.filter((s) => names.includes(s.name)) }))
    const page = mount(EpicStack, { props: { words: ru, view: { ...view, queue, road: { ...view.road, live: null, ...road } } } })
    return { stages: page.findAll('.stage').map((s) => s.text()), blocks: page.findAll('h3').map((h) => h.text()) }
  }
  const four = ['code', 'check', 'accept', 'merge']

  expect(stack([...four, 'review', 'run', 'base'])).toEqual({ stages: [ru.stepNames.review, ru.stepNames.run], blocks: [ru.branches.epic, 'develop'] })
  expect(stack([...four, 'run', 'base'])).toEqual({ stages: [ru.stepNames.run], blocks: [ru.branches.epic, 'develop'] })
  // Группу целиком не вливают: всё кончается в её общей ветке.
  expect(stack(four, { epic: false })).toEqual({ stages: [], blocks: [ru.branches.shared] })
  // Общей ветки нет: задачи сразу в основной.
  expect(stack(four, { branch: null })).toEqual({ stages: [], blocks: ['develop'] })
})
