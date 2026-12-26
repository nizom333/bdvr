import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { afterEach, expect, test, vi } from 'vitest'
import { templates } from '.'
import type { Core, Frame, Input } from '../core'
import { demo } from '../demo/core'
import { screens } from '../demo/shop'
import { ru } from '../words'

let pages: VueWrapper[] = []
afterEach(() => {
  for (const page of pages) page.unmount()
  pages = []
})

/** Страница на данных макета `SessionAsk` с терминалом, за которым можно следить. */
async function opened(screen = 'SessionAsk', frame?: Frame) {
  const core: Core = demo(screen)
  const sent: Input[] = []
  const terminals: { session: string; closed: boolean }[] = []
  core.terminal = async (_, session, size, on) => {
    const terminal = { session, closed: false }
    terminals.push(terminal)
    on(frame ?? { ...size, lines: [[0, [{ text: '<img src=x>', look: {} }]]], cursor: null, ended: null })
    return { input: async (what) => void sent.push(what), close: async () => void (terminal.closed = true) }
  }
  const act = vi.spyOn(core, 'act')
  const copy = vi.spyOn(core, 'copy')
  const popout = vi.spyOn(core, 'popout')
  const { start, first, session } = screens[screen]!
  const page = mount(templates.default, { props: { core, words: ru, start, first, session }, attachTo: document.body })
  pages.push(page)
  await flushPromises()
  const press = async (key: string, over: KeyboardEventInit = {}, at: EventTarget = window) => {
    at.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...over }))
    await flushPromises()
  }
  const panel = () => page.find('section.agent')
  const say = async (text: string) => {
    await panel().find('input').setValue(text)
    await panel().find('form').trigger('submit')
    await flushPromises()
  }
  const button = async (label: string) => {
    await panel().findAll('button').find((b) => b.text() === label || b.attributes('aria-label') === label)!.trigger('click')
    await flushPromises()
  }
  return { page, panel, press, say, button, sent, terminals, act, copy, popout }
}

const answered = (text: unknown) => ['/work/shop', { do: 'answer', issue: 'shop-pay.3', text }]

test('сессия открыта рядом со списком: чья она, её экран, критерии и изменения', async () => {
  const { page, panel, terminals } = await opened()

  expect(terminals).toEqual([{ session: 'd85dcc7a', closed: false }])
  expect(panel().text()).toContain('Задача 3, opus, ждёт вашего ответа')
  expect(panel().text()).toContain(ru.session.asks)
  expect(panel().text()).toContain('claude attach d85dcc7a')
  // Чужой вывод показан буквами.
  expect(panel().find('.tty').text()).toContain('<img src=x>')
  expect(panel().find('img').exists()).toBe(false)
  expect(page.text()).toContain('Задача 3 готова, когда')
  expect(page.text()).toContain('Больше оплаченного вернуть нельзя')
  expect(page.text()).toContain('+46 −2')
  expect(page.find('aside.card').exists()).toBe(false)
})

test('цифра отвечает вариантом один раз, и карточка это знает', async () => {
  const { page, press, say, button, act } = await opened()

  await press('2')
  await press('2')
  await say('Сразу')

  expect(act.mock.calls).toEqual([answered(expect.stringMatching(/^После проверки/))])
  await button(ru.session.close)
  expect(page.find('aside.card').exists()).toBe(true)
  await press('1')
  expect(act).toHaveBeenCalledOnce()
})

test('свой ответ и номер из строки уходят тем же поручением, что из карточки', async () => {
  const own = await opened()
  await own.say('  Сразу, но с лимитом  ')
  expect(own.act.mock.calls).toEqual([answered('Сразу, но с лимитом')])
  expect(own.sent).toEqual([])

  const number = await opened()
  await number.say('1')
  expect(number.act.mock.calls).toEqual([answered(expect.stringMatching(/^Сразу/))])
})

test('без вопроса строка уходит агенту вставкой и Enter', async () => {
  const { panel, say, sent, act } = await opened('SessionFull')
  expect(panel().text()).toContain(ru.session.goes)

  await say('допиши тест')
  await say('   ')

  expect(sent).toEqual([{ do: 'paste', text: 'допиши тест' }, { do: 'key', key: 'Enter', shift: false, ctrl: false, alt: false, meta: false }])
  expect(act).not.toHaveBeenCalled()
})

test('клавиши идут программе, а сочетания окна и Cmd — нет', async () => {
  const { panel, press, sent } = await opened()
  const screen = panel().find('.tty').element

  await press('a', {}, screen)
  await press('c', { ctrlKey: true }, screen)
  await press('Escape', {}, screen)
  await press('c', { metaKey: true, code: 'KeyC' }, screen)
  await press('Shift', { shiftKey: true }, screen)

  expect(sent.map((i) => i.do === 'key' && [i.key, i.ctrl])).toEqual([['a', false], ['c', true], ['Escape', false]])
  expect(panel().exists()).toBe(true)

  await panel().find('.tty').trigger('paste', { clipboardData: { getData: () => 'из буфера' } })
  expect(sent.at(-1)).toEqual({ do: 'paste', text: 'из буфера' })
})

test('на весь экран и обратно тем же терминалом, а Esc и ⌘T закрывают его', async () => {
  const { page, panel, press, button, terminals } = await opened()
  const side = () => page.find('nav').element.closest<HTMLElement>('[style]')?.style.display

  await button(ru.session.full)
  expect(panel().classes()).toContain('full')
  expect(side()).toBe('none')
  // Из всего окна Esc возвращает список, даже если человек печатает в терминале.
  await press('Escape', {}, panel().find('.tty').element)
  expect(panel().classes()).toContain('split')
  await press('Enter', { metaKey: true, shiftKey: true })
  await button(ru.session.list)
  expect(panel().classes()).toContain('split')
  expect(terminals).toHaveLength(1)

  await press('Escape')
  expect(panel().exists()).toBe(false)
  expect(terminals[0]!.closed).toBe(true)
  await press('t', { metaKey: true, code: 'KeyT' })
  expect(terminals).toHaveLength(2)
  await press('t', { metaKey: true, code: 'KeyT' })
  expect(terminals[1]!.closed).toBe(true)
})

test('другая задача слева — терминал прежней закрыт', async () => {
  const { page, panel, terminals } = await opened()

  await page.findAll('.column li button')[5]!.trigger('click')
  await flushPromises()

  expect(terminals.map((t) => t.closed)).toEqual([true])
  expect(panel().find('.tty').exists()).toBe(false)
})

test('команда копируется кнопкой, а отдельное окно забирает сессию из этого', async () => {
  const { panel, button, copy, popout, terminals } = await opened()

  await button(ru.copyCommand)
  expect(copy).toHaveBeenCalledWith('/work/shop', 'd85dcc7a')

  await button(ru.session.popout)
  expect(popout).toHaveBeenCalledWith({ path: '/work/shop', issue: 'shop-pay.3' }, ru.session.title('3', 'Возврат денег'))
  expect(panel().exists()).toBe(false)
  expect(terminals[0]!.closed).toBe(true)
})

test('отдельное окно показывает ту же сессию и говорит, что агент продолжит без него', async () => {
  const core = demo('SessionWin')
  const popin = vi.spyOn(core, 'popin')
  const popped = { path: '/work/shop', issue: 'shop-pay.4' }
  const page = mount(templates.default, { props: { core, words: ru, popped } })
  pages.push(page)
  await flushPromises()

  expect(page.text()).toContain(ru.session.title('4', 'Письмо с чеком'))
  expect(page.text()).toContain('sonnet, пишет тест без почты')
  expect(page.text()).toContain(ru.session.goes)
  expect(page.find('nav').exists()).toBe(false)

  await page.findAll('button').find((b) => b.text() === ru.session.popin)!.trigger('click')
  expect(popin).toHaveBeenCalledWith(popped)
})

test('конец программы и отказ открыть названы словами', async () => {
  const over = await opened('SessionAsk', { rows: 1, cols: 80, lines: [], cursor: null, ended: { code: 1, last: 'нет такой сессии' } })
  expect(over.panel().text()).toContain(`${ru.session.ended}: нет такой сессии`)

  const core = demo('SessionAsk')
  core.terminal = async () => Promise.reject({ why: 'foreign_session', session: 'd85dcc7a' })
  const { start, first, session } = screens.SessionAsk!
  const page = mount(templates.default, { props: { core, words: ru, start, first, session } })
  pages.push(page)
  await flushPromises()
  expect(page.find('.tty [role="alert"]').text()).toBe(ru.refusals.foreign_session('d85dcc7a'))
})

test('форма новой задачи закрывает сессию, а открытая сессия — форму', async () => {
  const { page, panel, press, terminals } = await opened()
  const mac = { code: 'KeyN', metaKey: true, ctrlKey: true }

  await press('n', mac)

  expect(page.find('.create').exists()).toBe(true)
  expect(panel().exists()).toBe(false)
  expect(terminals[0]!.closed).toBe(true)

  await press('t', { code: 'KeyT', metaKey: true })

  expect(panel().exists()).toBe(true)
  expect(page.find('.create').exists()).toBe(false)
})
