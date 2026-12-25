import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import type { Composer, Core, Draft, Keep, Part, View } from '../core'
import { demo } from '../demo/core'
import { screens } from '../demo/shop'
import { ru } from '../words'
import { templates } from '.'

const view: View = screens.Main!.view
const w = ru.create

function program(more: Partial<Composer> = {}) {
  const written: { draft: Draft; parts: Part[]; keep: Keep }[] = []
  let drop: (paths: string[]) => void = () => {}
  const compose: Composer = {
    form: async () => ({ log: null, epics: [{ id: 'e1', title: 'Оплата картой' }] }),
    check: async () => ({ alike: null, soon: null }),
    propose: async () => ({ criteria: ['Корзина видна с телефона'], files: ['app/Cart.php'], complexity: 'hard', risky: true }),
    slice: async (): Promise<Part[]> => [
      { title: 'Таблица', what: 'Завести таблицу', criteria: ['Есть миграция'], complexity: 'simple', risky: false, after: [] },
      { title: 'Экран', what: 'Показать', criteria: ['Виден список'], complexity: 'medium', risky: true, after: [0] },
    ],
    write: async (_, draft, parts, keep) => (written.push({ draft, parts, keep }), 'shop-9'),
    picture: async () => '/work/shop/shots/1.png',
    dropped: async (on) => ((drop = on), () => {}),
    ...more,
  }
  const core: Core = { ...demo('Main'), watch: async (_, on) => on(view), compose }
  return { core, written, drop: (paths: string[]) => drop(paths) }
}

async function open(core: Core) {
  const page = mount(templates.default, { props: { core, words: ru }, attachTo: document.body })
  await flushPromises()
  await page.get('aside.side .new button').trigger('click')
  await flushPromises()
  return page
}

type Page = Awaited<ReturnType<typeof open>>
const button = (page: Page, name: string) => page.findAll('.create button').find((b) => b.text() === name)!
const name = (page: Page) => page.get(`.create input[aria-label="${w.name}"]`)
const off = (page: Page, label: string) => (button(page, label).element as HTMLButtonElement).disabled

beforeEach(() => {
  localStorage.clear()
  document.body.innerHTML = ''
})
afterEach(() => vi.useRealTimers())

test('предложенное «Дописать» видно и правится, а записывается только нажатием', async () => {
  const { core, written } = program()
  const page = await open(core)
  expect(off(page, w.queue)).toBe(true)
  await name(page).setValue('Корзина одна')
  expect([off(page, w.queue), off(page, w.later)]).toEqual([true, false])

  await button(page, w.fill).trigger('click')
  await flushPromises()
  const first = page.get(`input[aria-label="${w.criterion} 1"]`)
  expect((first.element as HTMLInputElement).value).toBe('Корзина видна с телефона')
  expect(page.text()).toContain('app/Cart.php')
  expect(written).toEqual([])

  await first.setValue('Корзина видна на телефоне')
  await button(page, w.queue).trigger('click')
  await flushPromises()
  expect(written).toHaveLength(1)
  expect(written[0]!.keep).toBe('queue')
  expect(written[0]!.draft).toMatchObject({ title: 'Корзина одна', criteria: ['Корзина видна на телефоне'], files: ['app/Cart.php'], complexity: 'hard', risky: true, bug: false })
  expect(page.find('.create').exists()).toBe(false)
  page.unmount()
})

test('«Просто записать» держит задачу вне очереди, отказ оставляет набранное', async () => {
  const fine = program()
  const page = await open(fine.core)
  await name(page).setValue('Чек')
  const own = page.get(`input[aria-label="${w.ownCriterion}"]`)
  await own.setValue('Чек пришёл')
  await own.trigger('keydown.enter')
  await button(page, w.aside).trigger('click')
  await flushPromises()
  expect(fine.written[0]).toMatchObject({ keep: 'aside', draft: { criteria: ['Чек пришёл'] } })
  page.unmount()

  const refusing = program({ write: async () => Promise.reject({ why: 'no_board' }) })
  const again = await open(refusing.core)
  await name(again).setValue('Чек')
  await button(again, w.later).trigger('click')
  await flushPromises()
  expect((name(again).element as HTMLInputElement).value).toBe('Чек')
  expect(again.find('.create [role="alert"]').exists()).toBe(true)
  again.unmount()
})

test('«Начнётся» и «Готова» есть только с прогнозом', async () => {
  const without = await open(program().core)
  await name(without).setValue('Чек')
  await vi.waitFor(() => expect(without.find('.create .facts').text()).toContain(w.complexity))
  expect(without.text()).not.toContain(w.starts)
  without.unmount()

  const soon: [{ at: string; after: number }, { at: string; after: number }] = [{ at: '2030-01-01T16:26:00', after: 0 }, { at: '2030-01-01T16:44:00', after: 0 }]
  const page = await open(program({ check: async () => ({ alike: null, soon }) }).core)
  await name(page).setValue('Чек')
  await vi.waitFor(() => expect(page.get('.create .facts').text()).toContain('16:26'))
  expect(page.get('.create .facts').text()).toContain(w.around('16:44'))
  page.unmount()
})

test('похожую показывают до записи, даже если нажали раньше, чем её нашли', async () => {
  const { core, written } = program({ check: async (d) => ({ alike: d.title ? { id: 'shop-2', title: 'Чек на почту', done: true } : null, soon: null }) })
  const page = await open(core)
  await name(page).setValue('Чек на почту')
  await button(page, w.later).trigger('click')
  await flushPromises()
  expect(written).toEqual([])
  expect(page.get('.create [role="status"]').text()).toContain('shop-2')

  await button(page, w.later).trigger('click')
  await flushPromises()
  expect(written).toHaveLength(1)
  page.unmount()

  const other = await open(core)
  await name(other).setValue('Чек на почту')
  await vi.waitFor(() => expect(other.find('.create [role="status"]').exists()).toBe(true))
  await button(other, w.openAlike).trigger('click')
  expect(other.find('.create').exists()).toBe(false)
  other.unmount()
})

test('большую работу режут на задачи и показывают их до записи', async () => {
  const { core, written } = program()
  const page = await open(core)
  await page.findAll('.create [role="radio"], .create button').find((b) => b.text() === w.kinds.big)!.trigger('click')
  await name(page).setValue('Корзина')
  expect(off(page, w.queue)).toBe(true)
  await button(page, w.slice).trigger('click')
  await flushPromises()
  expect(page.findAll('.create section.part')).toHaveLength(2)
  expect(written).toEqual([])

  await page.get(`button[aria-label="${w.remove('Таблица')}"]`).trigger('click')
  await button(page, w.queue).trigger('click')
  await flushPromises()
  expect(written[0]!.parts).toMatchObject([{ title: 'Экран', after: [] }])
  page.unmount()
})

test('баг берёт ошибку из журнала, снимок из буфера и перетащенный файл', async () => {
  const log = { path: '/work/shop/logs/app.log', name: 'app.log', error: 'DivisionByZeroError', at: '2026-12-24T14:02:00+05:00' }
  const fine = program({ form: async () => ({ log, epics: [] }) })
  const page = await open(fine.core)
  await page.findAll('.create [role="radio"], .create button').find((b) => b.text() === w.kinds.bug)!.trigger('click')
  expect(page.text()).toContain('DivisionByZeroError')

  const paste = Object.assign(new Event('paste', { cancelable: true }), { clipboardData: { items: [{ type: 'image/png' }] } })
  window.dispatchEvent(paste)
  await flushPromises()
  expect(page.text()).toContain('1.png')
  await page.get(`input[aria-label="${w.broken}"]`).setValue('Падает оплата')
  await button(page, w.queue).trigger('click')
  await flushPromises()
  expect(fine.written[0]!.draft).toMatchObject({ bug: true, shot: '/work/shop/shots/1.png', log: log.path })
  page.unmount()

  const other = await open(fine.core)
  await other.findAll('.create [role="radio"], .create button').find((b) => b.text() === w.kinds.bug)!.trigger('click')
  fine.drop(['/tmp/экран.PNG', '/tmp/trace.txt'])
  await other.get(`input[aria-label="${w.broken}"]`).setValue('Падает')
  await button(other, w.queue).trigger('click')
  await flushPromises()
  expect(fine.written[1]!.draft).toMatchObject({ shot: '/tmp/экран.PNG', log: '/tmp/trace.txt' })
  other.unmount()
})

test('форма растёт из кнопки и уходит в неё, а с клавиатуры не движется', async () => {
  const played: { el: Element; frames: Keyframe[] }[] = []
  Element.prototype.animate = function (this: Element, frames: Keyframe[]) {
    played.push({ el: this, frames })
    return { playState: 'finished', cancel: () => {}, addEventListener: () => {} } as unknown as Animation
  } as typeof Element.prototype.animate
  vi.spyOn(document, 'hasFocus').mockReturnValue(true)
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, 10, 200, 30))
  const page = await open(program().core)
  const own = () => played.filter((p) => p.el.classList.contains('create'))
  expect(own()[0]!.frames[0]).toMatchObject({ transform: 'scale(0.4)' })
  await page.get(`button[aria-label="${ru.back}"]`).trigger('click')
  expect(own()).toHaveLength(2)

  played.length = 0
  window.dispatchEvent(new KeyboardEvent('keydown', { metaKey: true, code: 'KeyN' }))
  await flushPromises()
  expect(page.find('.create').exists()).toBe(true)
  expect(own()).toEqual([])
  page.unmount()
  vi.restoreAllMocks()
  delete (Element.prototype as { animate?: unknown }).animate
})
