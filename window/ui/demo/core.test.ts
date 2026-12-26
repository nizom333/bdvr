import { flushPromises, mount } from '@vue/test-utils'
import { expect, test, vi } from 'vitest'
import type { View } from '../core'
import { unfold } from '../motion'
import { templates } from '../templates'
import { ru } from '../words'
import { demo } from './core'
import { screens } from './shop'

vi.mock('../motion', async (original) => ({ ...(await original<typeof import('../motion')>()), unfold: vi.fn() }))

test('страница на данных макета открывает эпик и карточку ждущей задачи', async () => {
  const page = mount(templates.default, { props: { core: demo('Kanban'), words: ru } })
  await flushPromises()
  expect(page.text()).toContain('Оплата картой')
  expect(page.text()).toContain('сделано 2 из 7')
  expect(page.find('aside.card').text()).toContain('Возвращать деньги сразу или после проверки менеджером?')
  page.unmount()
})

test('цифра выбирает вариант, пока человек не пишет, и ответ уходит поручением', async () => {
  const core = demo('Main')
  const act = vi.spyOn(core, 'act')
  const page = mount(templates.default, { props: { core, words: ru }, attachTo: document.body })
  await flushPromises()
  await page.find('aside.card textarea').trigger('keydown', { key: '1' })
  expect(act).not.toHaveBeenCalled()
  window.dispatchEvent(new KeyboardEvent('keydown', { key: '2' }))
  await flushPromises()
  expect(act).toHaveBeenCalledWith('/work/shop', { do: 'answer', issue: 'shop-pay.3', text: expect.stringMatching(/^После проверки/) })
  expect(page.find('aside.card').text()).toContain(ru.sent)
  page.unmount()
})

test('пока поручение идёт, кнопка это показывает, а отказ виден словами', async () => {
  const core = demo('Stopped')
  let fail: (why: unknown) => void = () => {}
  core.act = () => new Promise((_, no) => (fail = no))
  const page = mount(templates.default, { props: { core, words: ru } })
  await flushPromises()
  const again = page.findAll('aside.card button').find((b) => b.text() === ru.again)!
  await again.trigger('click')
  expect(again.text()).toBe(ru.sending)
  expect(again.attributes('disabled')).toBeDefined()
  fail({ why: 'already_told', issue: 'shop-pay.3' })
  await flushPromises()
  expect(page.find('aside.card').text()).toContain('ответ уже передан')
  page.unmount()
})

test('режим, «пусть решит сама» и переключатель на слиянии меняют одну задачу', async () => {
  const core = demo('Main')
  const act = vi.spyOn(core, 'act')
  const page = mount(templates.default, { props: { core, words: ru } })
  await flushPromises()
  await page.find('aside.card button[aria-pressed="true"]').trigger('click')
  await flushPromises()
  expect(act).toHaveBeenLastCalledWith('/work/shop', { do: 'mode', issues: ['shop-pay.3'], mode: 'rule' })
  await page.findAll('aside.card button').find((b) => b.text() === ru.decide)!.trigger('click')
  await flushPromises()
  expect(act).toHaveBeenLastCalledWith('/work/shop', { do: 'answer', issue: 'shop-pay.3', text: ru.decideText })
  page.unmount()
})

test('начатой задаче модель не выбирают, а «+46 −2» раскрывает файлы', async () => {
  const page = mount(templates.default, { props: { core: demo('Calm'), words: ru, first: screens.Calm!.first } })
  await flushPromises()
  const card = page.find('aside.card')
  expect(card.find(`button[aria-label^="${ru.model}:"]`).exists()).toBe(false)
  expect(card.text()).toContain('4,2 из 20 млн')
  expect(card.find('ul li code').exists()).toBe(false)
  await card.findAll('button').find((b) => b.text() === '+46 −2')!.trigger('click')
  expect(card.find('ul li code').text()).toBe('app/Services/Refund.php')
  page.unmount()
})

test('инспектор прячется кнопкой и ⌥⌘I', async () => {
  localStorage.clear()
  const page = mount(templates.default, { props: { core: demo('Main'), words: ru }, attachTo: document.body })
  await flushPromises()
  await page.find(`button[aria-label="${ru.hide}"]`).trigger('click')
  expect(page.find('aside.card').exists()).toBe(false)
  window.dispatchEvent(new KeyboardEvent('keydown', { code: 'KeyI', altKey: true, metaKey: true }))
  await flushPromises()
  expect(page.find('aside.card').exists()).toBe(true)
  page.unmount()
  localStorage.clear()
})

test('карточка раскрывается только у вопроса, что появился при открытом окне', async () => {
  const core = demo('Main')
  const card = screens.Main!.cards['shop-pay.3']!
  let send: (view: View) => void = () => {}
  core.watch = async (_, on) => {
    send = on
    on(screens.Main!.view)
  }
  core.look = async () => send({ ...screens.Main!.view, card })
  vi.mocked(unfold).mockClear()
  const page = mount(templates.default, { props: { core, words: ru } })
  await flushPromises()
  expect(unfold).not.toHaveBeenCalled()
  send({ ...screens.Main!.view, card: { ...card, ask: { ...card.ask!, since: '2026-12-24T15:00:00+05:00' } } })
  await flushPromises()
  expect(unfold).toHaveBeenCalledOnce()
  page.unmount()
})

test('где повтор значит согласие, кнопка так и называется', async () => {
  const core = demo('Stopped')
  const shown = screens.Stopped!.cards['shop-pay.4']!
  const card = { ...shown, ask: { ...shown.ask!, kind: 'consent' as const } }
  core.look = async () => {}
  core.watch = async (_, on) => on({ ...screens.Stopped!.view, card })
  const act = vi.spyOn(core, 'act')
  const page = mount(templates.default, { props: { core, words: ru } })
  await flushPromises()
  const buttons = page.findAll('aside.card button')
  expect(buttons.some((b) => b.text() === ru.again)).toBe(false)
  await buttons.find((b) => b.text() === ru.agree)!.trigger('click')
  expect(act).toHaveBeenCalledWith('/work/shop', { do: 'retry', issue: 'shop-pay.4', since: card.ask.since })
  page.unmount()
})

test('незнакомый экран не открывается пустым', () => {
  expect(() => demo('Nope')).toThrow('Nope')
})

test('пока проект читается, окно говорит, что ответить Mac, а после отказа — где разрешить', async () => {
  const waiting = demo('Main')
  waiting.watch = () => new Promise(() => {})
  const asked = mount(templates.default, { props: { core: waiting, words: ru } })
  await flushPromises()
  expect(asked.find('main').text()).toContain(ru.access.ask)
  expect(asked.find('main').text()).toContain(ru.access.later)
  asked.unmount()

  const refusing = demo('Main')
  refusing.watch = () => Promise.reject({ why: 'denied' })
  const denied = mount(templates.default, { props: { core: refusing, words: ru } })
  await flushPromises()
  expect(denied.find('main').text()).toContain('Системные настройки')
  expect(denied.find('main').text()).not.toContain(ru.access.ask)
  denied.unmount()
})

test('план до кода: пункты, замечание, согласие и отказ останавливать здесь', async () => {
  const core = demo('Steps')
  const act = vi.spyOn(core, 'act').mockResolvedValue()
  const page = mount(templates.default, { props: { core, words: ru } })
  await flushPromises()
  const card = () => page.find('aside.card')
  const press = async (label: string) => {
    await card().findAll('button').find((b) => b.text() === label)!.trigger('click')
    await flushPromises()
  }
  const said = () => act.mock.calls.at(-1)?.[1]
  expect(card().findAll('section.you ol li').map((li) => li.text().slice(1))).toEqual(['Три повтора: через 1, 10 и 60 минут', 'После третьего покупатель получает письмо', 'Один ключ на заказ: дважды деньги не спишутся'])
  await press(ru.plan.never)
  expect(said()).toEqual({ do: 'mode', issues: ['shop-pay.6'], mode: 'auto' })
  await press(ru.plan.go)
  expect(said()).toMatchObject({ do: 'retry', issue: 'shop-pay.6' })
  page.unmount()

  const again = mount(templates.default, { props: { core, words: ru } })
  await flushPromises()
  await again.find(`aside.card textarea[aria-label="${ru.plan.change}"]`).setValue('Два повтора')
  await again.find('aside.card form').trigger('submit')
  await flushPromises()
  expect(said()).toEqual({ do: 'answer', issue: 'shop-pay.6', text: 'Два повтора' })
  again.unmount()
})

test('«Код пишете вы»: копия задачи, проверка сохранённого и сдача', async () => {
  const core = demo('Mine')
  const act = vi.spyOn(core, 'act').mockResolvedValue()
  const written = vi.fn().mockResolvedValue(undefined)
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: written } })
  const page = mount(templates.default, { props: { core, words: ru } })
  await flushPromises()
  const card = () => page.find('aside.card')
  const press = async (label: string) => {
    await card().findAll('button').find((b) => b.text() === label)!.trigger('click')
    await flushPromises()
  }
  const said = () => act.mock.calls.at(-1)?.[1]
  expect(card().text()).toContain('.claude/worktrees/shop-pay-6')
  expect(card().text()).toContain(ru.mine.checks.failed)
  expect(card().text()).toContain('письмо после третьей попытки не ушло')
  await press(ru.mine.copy)
  expect(written).toHaveBeenCalledWith('/work/shop/.claude/worktrees/shop-pay-6')
  await press(ru.mine.open)
  expect(said()).toEqual({ do: 'folder', issue: 'shop-pay.6' })
  await press(ru.mine.submit)
  expect(said()).toEqual({ do: 'submit', issue: 'shop-pay.6' })
  await press(ru.mine.give)
  expect(said()).toEqual({ do: 'mode', issues: ['shop-pay.6'], mode: 'rule' })

  await card().find(`button[aria-label^="${ru.mode}:"]`).trigger('click')
  const offered = [...document.querySelectorAll('[role="option"]')].map((o) => o.textContent!.trim())
  expect(offered).toEqual(Object.values(ru.modes))
  page.unmount()
})
