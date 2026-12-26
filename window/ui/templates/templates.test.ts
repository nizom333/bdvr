import { flushPromises, mount } from '@vue/test-utils'
import { expect, test, vi } from 'vitest'
import type { Card, Core, View } from '../core'
import { ru } from '../words'
import { screens } from '../demo/shop'
import { templates } from '.'

const evil = '<img src=x onerror=alert(1)>'
const view: View = {
  project: evil,
  edited: 0,
  running: true,
  paused: false,
  resume: null,
  accept: false, always: false,
  road: { epic: true, base: 'develop', live: null, stops: [], branch: null },
  unreleased: [], version: null, land: null,
  card: null,
  reading: false,
  progress: { title: evil, parts: [2, 0, 1, 1, 3] },
  now: [{ id: 'a', title: evil, mark: 'yours', words: evil, program: false, time: { secs: 840, since: null }, session: null }],
  queue: [],
  sections: [],
  done: [],
  five_hours: { used: 42, resets: '2026-12-25T11:40:00Z' },
  week: null,
  troubles: [evil],
  places: [],
  asked: [],
  forecast: null,
  next: [],
  chain: false,
}
const core: Core = {
  compose: {} as Core['compose'],
  system: 'mac',
  window: async () => {},
  projects: async () => [{ path: `/work/${evil}`, running: true, chosen: true }],
  watch: async (_, on) => on(view),
  review: async () => ({ files: [], tip: '', editor: null }), diffLines: async () => ({ lines: [], cut: false }), openFile: async () => {}, neverHere: async () => ({ rule: 'label' }),
  fixes: async () => [],
  propose: async () => [],
  look: async () => {},
  act: async () => {},
  copy: async () => {},
  terminal: async () => ({ input: async () => {}, close: async () => {} }),
  start: () => Promise.reject(),
  say: async () => {},
  popout: async () => {},
  popin: async () => {},
  returned: async () => {},
}

const open = async (template: (typeof templates)[keyof typeof templates], program: Core) => {
  const page = mount(template, { props: { core: program, words: ru } })
  await flushPromises()
  return page
}

test.each(Object.entries(templates))('шаблон %s показывает чужой текст буквами', async (_, template) => {
  const page = await open(template, core)
  expect(page.text()).toContain(evil)
  expect(page.text()).toContain('сделано 2 из 7')
  expect(page.find('img').exists()).toBe(false)
})

test.each(Object.entries(templates))('шаблон %s без проектов называет команду', async (_, template) => {
  const page = await open(template, { ...core, projects: async () => [] })
  expect(page.text()).toBe(`${ru.noProjects}bdvr run`)
})

test.each(Object.entries(templates))('шаблон %s открывает прошлый проект', async (_, template) => {
  const asked: string[] = []
  const two = [
    { path: '/work/bank', running: true, chosen: false },
    { path: '/work/shop', running: false, chosen: true },
  ]
  await open(template, { ...core, projects: async () => two, watch: async (path) => void asked.push(path) })
  expect(asked).toEqual(['/work/shop'])
})

test.each(Object.entries(templates))('шаблон %s сам считает идущие минуты', async (_, template) => {
  const since = '2026-12-25T11:00:00Z'
  const clock = vi.spyOn(Date, 'now').mockReturnValue(Date.parse(since))
  const tick = async () => {
    document.dispatchEvent(new Event('visibilitychange'))
    await flushPromises()
  }
  await tick()
  const running = { ...view.now[0]!, time: { secs: 840, since } }
  const page = await open(template, { ...core, watch: async (_, on) => on({ ...view, now: [running] }) })
  expect(page.text()).toContain(ru.minutes(14))

  clock.mockReturnValue(Date.parse(since) + 5 * 60_000)
  await tick()

  expect(page.text()).toContain(ru.minutes(19))
  clock.mockRestore()
})

test('шаблоны не знают о Tauri и не вставляют разметку из данных', () => {
  const files = import.meta.glob<string>(['./**/*.{vue,ts}', '!./**/*.test.ts'], { query: '?raw', import: 'default', eager: true })
  expect(Object.keys(files)).toContain('./default/App.vue')
  for (const [name, text] of Object.entries(files)) expect(text, name).not.toMatch(/@tauri-apps|invoke|v-html|innerHTML/)
})

const tasks = Array.from({ length: 2000 }, (_, i) => ({
  id: `shop-${i + 1}`,
  number: `${i + 1}`,
  title: `задача ${i + 1}`,
  mark: 'ready' as const,
  words: '',
  complexity: 'hard' as const,
  depth: 0,
  program: false,
  step: null,
  steps: [], waits_for: [], risky: false, bug: false, stop: false, mode: 'auto' as const, own: false, epic: null, groups: [], session: null, retry: null, defer: false, stops: [], asks: false, paused: null, mine: null, take: false,
}))
const many: View = { ...view, progress: null, sections: [{ mark: 'ready', name: 'Можно начать', count: 2000, rows: tasks }] }

async function listed(template: (typeof templates)[keyof typeof templates]) {
  let send: (view: View) => void = () => {}
  const page = await open(template, {
    ...core,
    watch: async (_, on) => {
      send = on
      on(many)
    },
  })
  const press = async (key: string) => {
    window.dispatchEvent(new KeyboardEvent('keydown', { key }))
    await flushPromises()
  }
  const rows = () => page.findAll('[role="option"]')
  const selected = () => rows().filter((r) => r.attributes('aria-selected') === 'true').map((r) => r.text())
  return { page, send: (view: View) => send(view), press, rows, selected }
}

test.each(Object.entries(templates))('шаблон %s рисует часть длинного списка и ищет в нём', async (_, template) => {
  const { page, press, rows } = await listed(template)
  expect(rows().length).toBeGreaterThan(0)
  expect(rows().length).toBeLessThanOrEqual(100)

  await page.find('input[type="search"]').setValue('1999')
  expect(rows().map((r) => r.text())).toEqual(['1999задача 1999Сама'])
  await page.find('input[type="search"]').setValue('такой нет')
  expect(page.text()).toContain(ru.nothingFound)
  await press('Escape')
  expect(rows().length).toBeGreaterThan(1)
  page.unmount()
})

test.each(Object.entries(templates))('шаблон %s держит выбор и прокрутку при новом снимке', async (_, template) => {
  const { page, send, press, selected } = await listed(template)
  for (let i = 0; i < 30; i++) await press('ArrowDown')
  await press('ArrowUp')
  expect(selected()).toEqual(['29задача 29Сама'])
  const scroller = page.find('.scroller').element
  const scrolled = scroller.scrollTop

  send({ ...many, troubles: [] })
  await flushPromises()
  expect(selected()).toEqual(['29задача 29Сама'])
  expect(scroller.scrollTop).toBe(scrolled)
  page.unmount()
})

const card: Card = {
  id: 'a',
  number: '3',
  risky: false,
  after: [],
  before: [],
  title: 'Возврат денег',
  mark: 'yours',
  program: false,
  complexity: 'hard',
  words: 'ждёт вашего ответа',
  step: 0,
  time_here: { secs: 840, since: null },
  ask: { kind: 'question', retry: false, since: '2026-12-25T10:53:00Z', title: 'Сразу или после проверки?', details: '', options: ['Сразу', 'После проверки'], answers: true, stronger: null, criterion: null, auto: null },
  sent: false,
  session: 'ab12',
  model: 'opus-5-5',
  planned: { model: null, effort: null },
  started: true,
  stop: false, mode: 'auto' as const, own: false,
  tokens: null,
  report: null,
  changes: null,
  time: { secs: 1200, since: null },
  criteria: [],
  events: [{ at: '2026-12-25T11:07:00Z', text: 'спрашивает', by: 'you' }],
  doing: [],
}

/** Окно с карточкой ждущей задачи и тем, что оно попросило у программы. */
async function asked(template: (typeof templates)[keyof typeof templates], shown: Partial<View> = {}) {
  const asked: unknown[] = []
  let send: (view: View) => void = () => {}
  const page = await open(template, {
    ...core,
    watch: async (_, on) => {
      send = on
      on({ ...view, card, ...shown })
    },
    review: async () => ({ files: [], tip: '', editor: null }), diffLines: async () => ({ lines: [], cut: false }), openFile: async () => {}, neverHere: async () => ({ rule: 'label' }),
    fixes: async () => [],
    propose: async () => [],
    look: async (id) => void asked.push(['look', id]),
    act: async (_, what) => void asked.push(what),
    copy: async (_, session) => void asked.push(['copy', session]),
  })
  const button = (text: string) => page.findAll('button').find((b) => b.text().startsWith(text))
  const click = async (text: string) => {
    await button(text)!.trigger('click')
    await flushPromises()
  }
  return { page, asked, button, click, send: async (next: View) => (send(next), flushPromises()) }
}

test.each(Object.entries(templates))('шаблон %s открывает ждущую задачу и шлёт ответ один раз', async (_, template) => {
  const { page, asked: told, button, click, send } = await asked(template)
  expect(told).toEqual([['look', 'a']])
  expect(page.text()).toContain('Сразу или после проверки?')

  await click('После проверки')
  expect(told.at(-1)).toEqual({ do: 'answer', issue: 'a', text: 'После проверки' })
  expect(page.text()).toContain(ru.sent)
  expect(button('Сразу')).toBeUndefined()

  // Очередь приняла ответ, и вопрос пропал; потом она спросила снова.
  await send({ ...view, card: { ...card, ask: null, mark: 'ready' } })
  expect(page.text()).toContain(ru.sent)
  await send({ ...view, card: { ...card, ask: { ...card.ask!, since: '2026-12-25T11:30:00Z' } } })
  expect(button('Сразу')).toBeDefined()
  page.unmount()
})

test.each(Object.entries(templates))('шаблон %s даёт ответить на тот же вопрос, спрошенный заново', async (_, template) => {
  const { page, button, click, send } = await asked(template)
  await click('После проверки')
  // Свёрнутое окно снимков не получает: вопроса, что пропал и появился снова, страница не видела.
  await send({ ...view, card: { ...card, ask: { ...card.ask!, since: '2026-12-25T11:30:00Z' } } })
  expect(button('Сразу')!.attributes('disabled')).toBeUndefined()
  expect(page.text()).not.toContain(ru.sent)
  page.unmount()
})

test('непройденная проверка предлагает выходы, и каждый шлёт своё поручение', async () => {
  const since = '2026-12-25T10:53:00Z'
  const ask = { ...card.ask!, kind: 'check' as const, retry: true, options: [], stronger: { model: 'opus', tokens: 2_000_000 }, criterion: 'Повтор через 5 минут', auto: false }
  const { page, asked: told, button, click } = await asked(templates.default, { card: { ...card, ask } })
  expect(button(ru.stronger('opus'))!.text()).toContain(ru.strongerAbout('2'))
  await click(ru.autoStronger)
  expect(told).toContainEqual({ do: 'auto', on: true })
  window.dispatchEvent(new KeyboardEvent('keydown', { key: '2' }))
  await flushPromises()
  expect(told).toContainEqual({ do: 'unmet', issue: 'a', since, what: 'Повтор через 5 минут' })
  page.unmount()

  const none = await asked(templates.default, { card: { ...card, ask: { ...ask, stronger: null, criterion: null } } })
  expect(none.button('Отдать модели')).toBeUndefined()
  expect(none.button(ru.unmet)).toBeUndefined()
  expect(none.button(ru.again)).toBeDefined()
  none.page.unmount()
})

test.each(Object.entries(templates))('шаблон %s не обещает, что прочитанный ответ ещё прочтут', async (_, template) => {
  const { page, click, send } = await asked(template)
  await click('После проверки')
  const resume = "bdvr -C '/work/shop' resume"
  await send({ ...view, running: false, resume, card: { ...card, ask: null, mark: 'ready' } })
  expect(page.text()).toContain(resume)
  expect(page.text()).not.toContain(ru.keptAnswer)
  page.unmount()
})

test.each(Object.entries(templates))('шаблон %s не шлёт пустой ответ, а свои слова шлёт', async (_, template) => {
  const { page, asked: told } = await asked(template)
  const field = page.find('textarea')
  await field.setValue('  \n')
  await field.trigger('keydown', { key: 'Enter' })
  await page.find('form').trigger('submit')
  expect(told).toHaveLength(1)

  await field.setValue(' после обеда ')
  await field.trigger('keydown', { key: 'Enter' })
  await field.trigger('keydown', { key: 'Enter' })
  await flushPromises()
  expect(told.slice(1)).toEqual([{ do: 'answer', issue: 'a', text: 'после обеда' }])
  page.unmount()
})

test.each(Object.entries(templates))('шаблон %s без ведущего очередь называет команду и не теряет ответ', async (_, template) => {
  const resume = "bdvr -C '/work/shop' resume"
  const { page, asked: told, button, click } = await asked(template, { running: false, resume, card: { ...card, sent: true } })
  expect(page.text()).toContain(resume)
  expect(page.text()).toContain(ru.keptAnswer)
  expect(button('Сразу')).toBeUndefined()

  await page.find(`aside button[aria-label="${ru.copy}"]`).trigger('click')
  await click(ru.copyCommand)
  expect(told.slice(1)).toEqual([['copy', null], ['copy', 'ab12']])
  page.unmount()
})

test.each(Object.entries(templates))('шаблон %s ставит очередь на паузу и продолжает', async (_, template) => {
  const { page, asked: told, send } = await asked(template)
  const press = async (label: string) => {
    await page.find(`button[aria-label="${label}"]`).trigger('click')
    await flushPromises()
  }
  await press(ru.pause)
  await send({ ...view, paused: true, card })
  await press(ru.resume)
  expect(told.slice(1)).toEqual([{ do: 'pause' }, { do: 'resume' }])
  page.unmount()
})

test.each(Object.entries(templates))('шаблон %s не предлагает «Продолжить», пока готовое ждёт «Влить»', async (_, template) => {
  const { page, send } = await asked(template)
  const land = screens.Land!.view.land
  const resume = () => page.find(`button[aria-label="${ru.resume}"]`).exists()
  await send({ ...view, running: true, paused: true, land })
  expect(resume()).toBe(false)
  await page.get('aside.side .new button').trigger('click')
  await flushPromises()
  expect([page.find('.create').exists(), resume()]).toEqual([true, false])
  page.unmount()
})

test.each(Object.entries(templates))('шаблон %s выбирает проект своим списком, системного на странице нет', async (_, template) => {
  const watched: string[] = []
  const two = [
    { path: '/work/bank', running: true, chosen: false },
    { path: '/work/shop', running: false, chosen: true },
  ]
  const page = await open(template, { ...core, projects: async () => two, watch: async (path) => void watched.push(path) })
  expect(page.find('select').exists()).toBe(false)
  await page.find('button[aria-haspopup="listbox"]').trigger('click')
  await flushPromises()
  const bank = [...document.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]')].find((o) => o.textContent?.trim() === 'bank')!
  bank.click()
  await flushPromises()
  expect(watched).toEqual(['/work/shop', '/work/bank'])
  page.unmount()

  const files = import.meta.glob<string>('./**/*.vue', { query: '?raw', import: 'default', eager: true })
  for (const [name, text] of Object.entries(files)) expect(text, name).not.toMatch(/<select[\s>]|\b(alert|confirm)\(/)
})

test.each(Object.entries(templates))('шаблон %s рисует свои кнопки окна только на Windows', async (_, template) => {
  const asked: string[] = []
  const windows = await open(template, { ...core, system: 'windows', window: async (what) => void asked.push(what) })
  for (const label of [ru.minimize, ru.maximize, ru.close]) await windows.find(`button[aria-label="${label}"]`).trigger('click')
  expect(asked).toEqual(['minimize', 'maximize', 'close'])
  windows.unmount()

  const mac = await open(template, core)
  expect(mac.find(`button[aria-label="${ru.close}"]`).exists()).toBe(false)
  mac.unmount()
})

const steps = (at: number, names: View['road']['stops']): View['queue'][number]['steps'] =>
  names.map((name, i) => ({ name, state: i < at ? 'done' : i === at ? 'you' : 'ahead', from: null, to: null, time: { secs: 0, since: null } }))
const stepping = (names: View['road']['stops'], road: View['road']): View => ({
  ...view,
  progress: { title: 'Оплата', parts: [1, 0, 0, 1, 0] },
  queue: [{ ...tasks[0]!, id: 'a', number: '3', mark: 'yours', words: 'нужен ответ', step: 0, steps: steps(1, names), session: null, retry: null, defer: false, stops: [], asks: false, paused: null, mine: null, take: false }],
  troubles: [],
  road,
})

async function driven(shot: View, act: Core['act'] = async () => {}) {
  let send: (view: View) => void = () => {}
  const page = await open(templates.default, {
    ...core,
    act,
    watch: async (_, on) => {
      send = on
      on(shot)
    },
  })
  const press = async (selector: string) => {
    await page.find(selector).trigger('click')
    await flushPromises()
  }
  const branches = () => page.findAll('.branch').map((b) => b.text())
  const stops = () => page.findAll('[role="listitem"]').filter((c) => c.find('.stop').exists()).map((c) => c.find('.full').text())
  return { page, press, branches, stops, send: (view: View) => send(view) }
}

test('путь строится из веток проекта: без выпусков нет блоков release и основной ветки', async () => {
  const road = { epic: true, base: 'develop', live: 'main', stops: ['base', 'live'] as const, branch: 'pay-integration' }
  const shot = stepping(['code', 'check', 'accept', 'merge', 'review', 'run', 'base', 'release', 'live'], { ...road, stops: [...road.stops] })
  // Остановка перед слиянием — у самой задачи, остальные — у всей очереди.
  const full = await driven({ ...shot, queue: shot.queue.map((r) => ({ ...r, stops: ['merge'] })) })
  expect(full.branches()).toEqual([ru.branches.task, ru.branches.epic, 'develop', 'release', 'main'])
  expect(full.stops()).toEqual([ru.pathSteps.merge, ru.pathSteps.base, ru.pathSteps.live])
  expect(full.page.find('[aria-current="step"] .full').text()).toBe(ru.pathSteps.check)
  expect(full.page.text()).toContain(`${ru.taskStep('3', 2, 9)}.`)
  expect(full.page.text()).toContain('Нужен ответ.')

  const short = await driven(stepping(['code', 'check', 'accept', 'merge', 'review', 'run', 'base'], { epic: true, base: 'develop', live: null, stops: [], branch: 'pay-integration' }))
  expect(short.branches()).toEqual([ru.branches.task, ru.branches.epic, 'develop'])
  expect(short.page.text()).toContain(ru.landed)
  expect(short.stops()).toEqual([])

  const four = ['code', 'check', 'accept', 'merge'] as const
  const group = await driven(stepping([...four], { epic: false, base: 'rel-integration', live: null, stops: [], branch: 'rel-integration' }))
  expect(group.branches()).toEqual([ru.branches.task, ru.branches.shared])
  const alone = await driven(stepping([...four], { epic: true, base: 'develop', live: null, stops: [], branch: null }))
  expect(alone.branches()).toEqual([ru.branches.task, 'develop'])
})

test('«Звать меня» уходит поручением, а отказ ядра виден словами', async () => {
  const asked: unknown[] = []
  const shot = stepping(['code', 'merge'], view.road)
  const { page, press } = await driven(shot, async (_, what) => {
    asked.push(what)
    throw { why: 'no_review' }
  })
  const choice = `[role="radiogroup"][aria-label="${ru.callMe}"] button`
  const [trouble, important] = page.findAll(choice)
  expect(important!.attributes('aria-checked')).toBe('true')
  await press(`${choice}:first-of-type`)

  expect(trouble!.text()).toBe(ru.calls.trouble)
  await press(`${choice}:last-of-type`)
  expect(asked).toEqual([{ do: 'call', accept: true, always: false }, { do: 'call', accept: false, always: true }])
  expect(page.text()).toContain(ru.refusals.no_review())
})

test('назад и вперёд возвращают раздел, а инспектор убирается кнопкой', async () => {
  const shot = stepping(['code', 'merge'], view.road)
  const card: View['card'] = { id: 'a', number: '3', title: 'x', mark: 'yours', program: false, complexity: null, risky: false, criteria: [], after: [], before: [], words: 'нужен ответ', step: 0, time_here: null, ask: null, sent: false, session: null, model: null, planned: { model: null, effort: null }, started: true, stop: false, mode: 'auto' as const, own: false, tokens: null, report: null, changes: null, time: null, events: [], doing: [] }
  const { page, press } = await driven({ ...shot, card })
  const title = () => page.find('h1').text()
  const nav = (label: string) => `button[aria-label="${label}"]`
  expect(title()).toBe('Оплата')
  expect(page.find(nav(ru.back)).attributes('disabled')).toBeDefined()

  await press(`nav button:nth-of-type(2)`)
  expect(title()).toBe(ru.tasks)
  await press(nav(ru.back))
  expect(title()).toBe('Оплата')
  await press(nav(ru.forward))
  expect(title()).toBe(ru.tasks)

  expect(page.find('aside.card').exists()).toBe(true)
  await press(nav(ru.inspector))
  expect(page.find('aside.card').exists()).toBe(false)
})
