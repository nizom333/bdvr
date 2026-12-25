/** Данные макета: проект shop, эпик «Оплата картой». Поля те же, что у настоящего снимка, и проверяет их тот же компилятор. */
import type { Card, Row, Step, View } from '../core'

export interface Screen {
  view: View
  /** Карточки задач, которые можно открыть. */
  cards: Record<string, Card>
  /** Под каким из трёх видов очереди снят образец. */
  start?: 'scheme' | 'board' | 'list'
}

const NAMES = ['code', 'check', 'accept', 'merge', 'review', 'run', 'base', 'release', 'live'] as const

/** `step` — как у `Row`: шаги до него пройдены, на нём задача стоит. */
const path = (step: number | null, mark: Row['mark']): Step[] =>
  NAMES.map((name, i) => ({
    name,
    state: step === null || i > step || (step === 4 && i === 4) ? 'ahead' : i < step ? 'done' : mark === 'yours' ? 'you' : 'now',
    from: null,
    to: null,
    time: { secs: 0, since: null },
  }))

const row = (
  n: number,
  title: string,
  mark: Row['mark'],
  words: string,
  complexity: Row['complexity'],
  step: Row['step'] = null,
  program = false,
  more: Partial<Row> = {},
): Row => ({ id: `shop-pay.${n}`, number: `${n}`, title, mark, words, complexity, depth: 0, program, step, steps: path(step, mark),
  waits_for: [], risky: false, session: null, retry: null, defer: false, stops: [], asks: false, paused: null, ...more })

const paid = [row(1, 'Подключить банк', 'done', 'готово', 'medium', 4), row(2, 'Форма оплаты', 'done', 'готово', 'hard', 4)]
const refund = row(3, 'Возврат денег', 'yours', 'ждёт вашего ответа', 'hard', 0, false, { risky: true, stops: ['merge'] })
const history = row(5, 'История платежей', 'works', 'идут тесты', 'medium', 1, true, { session: 'ef56' })
const receipt = row(4, 'Письмо с чеком', 'works', 'пишет код', 'medium', 0, false, { session: 'cd34' })
const retry = row(6, 'Повтор платежа', 'ready', 'ждёт свободного места', 'simple', null, false, { stops: ['merge'], risky: true })
const report = row(7, 'Отчёт бухгалтеру', 'waits', 'ждёт задачу 5', 'medium', null, false, { waits_for: [history.id], stops: ['merge'], risky: true })

const ahead = (time: string) => ({ at: `2026-12-24T${time}:00+05:00`, after: 0 })

const card: Card = {
  id: refund.id,
  number: refund.number,
  title: refund.title,
  mark: 'yours',
  program: false,
  complexity: 'hard',
  words: refund.words,
  step: 0,
  time_here: { secs: 840, since: null },
  ask: {
    kind: 'question',
    retry: false,
    since: '2026-12-24T14:07:00+05:00',
    title: 'Возвращать деньги сразу или после проверки менеджером?',
    details: 'Возврат уже работает, осталось решить, кто его подтверждает.',
    options: ['Сразу\nПокупатель доволен, но ошибочный возврат не остановить', 'После проверки\nБезопаснее, но ждать придётся до одного дня'],
    answers: true,
  },
  sent: false,
  session: 'ab12',
  model: null,
  planned: { model: 'opus', effort: 'medium' },
  started: true,
  stop: true,
  tokens: null,
  report: 'Возврат написан и покрыт тестами, осталось решить, кто его подтверждает.',
  changes: { branch: 'shop-pay.3', files: [{ path: 'app/Services/Refund.php', added: 46, removed: 2 }] },
  time: null,
  events: [
    { at: '2026-12-24T14:18:00+05:00', text: 'Задача 5 сдана, идёт проверка' },
    { at: '2026-12-24T14:09:00+05:00', text: 'Задача 4 началась: sonnet' },
    { at: '2026-12-24T14:07:00+05:00', text: 'Задача 3 спрашивает вас' },
  ],
}

const view: View = {
  project: 'shop',
  running: true,
  paused: false,
  resume: null,
  accept: false,
  road: { epic: true, base: 'develop', live: 'main', stops: ['merge', 'base', 'live'], branch: 'shop-pay-integration' },
  card: null,
  reading: false,
  progress: { title: 'Оплата картой', parts: [2, 0, 1, 2, 2] },
  now: [
    { id: refund.id, title: refund.title, mark: 'yours', words: 'спрашивает', program: false, time: { secs: 840, since: null }, session: 'ab12' },
    { id: receipt.id, title: receipt.title, mark: 'works', words: 'пишет код', program: false, time: { secs: 180, since: null }, session: 'cd34' },
    { id: history.id, title: history.title, mark: 'works', words: 'идут тесты', program: true, time: { secs: 120, since: null }, session: 'ef56' },
  ],
  queue: [...paid, refund, receipt, history, retry, report],
  sections: [
    { mark: 'yours', name: 'Ждут вас', count: 1, rows: [refund] },
    { mark: 'works', name: 'Идут', count: 2, rows: [receipt, history] },
    { mark: 'waits', name: 'Ждут других', count: 2, rows: [retry, report] },
  ],
  five_hours: { used: 42, resets: '2026-12-24T16:40:00+05:00' },
  week: { used: 61, resets: '2026-12-25T15:20:00+05:00' },
  troubles: [],
  places: [],
  asked: [],
  forecast: {
    places: [
      [{ kind: 'agent', what: { task: receipt.id }, from: ahead('14:21'), to: ahead('14:24'), rough: false }],
      [{ kind: 'program', what: { task: history.id }, from: ahead('14:21'), to: ahead('14:23'), rough: false }],
    ],
    person: [],
    end: ahead('16:25'),
    rough: false,
  },
  next: [
    { epic: true, id: 'shop-search', title: 'Поиск по каталогу', left: 5, start: ahead('16:25') },
    { epic: false, id: 'rel', title: 'rel', left: 3, start: ahead('18:03') },
    { epic: false, id: 'tidy', title: 'tidy', left: 4, start: ahead('18:43') },
  ],
  chain: true,
}

const minutes = (count: number) => ({ secs: count * 60, since: null })
const step = (name: Step['name'], state: Step['state'], spent = 0): Step => ({ name, state, from: null, to: null, time: minutes(spent) })
const LATER: Step['name'][] = ['review', 'run', 'base', 'release', 'live']
const track = (now: Step['state'], name: 'code' | 'check' = 'code'): Step[] => [
  step('code', name === 'code' ? now : 'done', name === 'code' ? (now === 'now' ? 19 : 14) : 15),
  step('check', name === 'check' ? now : 'ahead', 3),
  step('accept', 'ahead'),
  step('merge', 'ahead'),
  ...LATER.map((later) => step(later, 'ahead')),
]

/** Тот же макет с задачей 3 в другом положении. */
function screen(steps: Step[], change: Partial<Card>): Screen {
  const shown = { ...card, ...change }
  const at = <T extends Row>(row: T): T => (row.id === shown.id ? { ...row, mark: shown.mark, words: shown.words, steps } : row)
  // Окно само открывает первую ждущую задачу: ею и должна быть показываемая.
  const own = { id: shown.id, title: shown.title, mark: 'yours' as const, words: view.now.find((n) => n.id === shown.id && n.mark === 'yours')?.words ?? shown.words, program: shown.program, time: shown.time_here!, session: view.now.find((n) => n.id === shown.id)?.session ?? null }
  const now = shown.mark === 'yours' ? [own, ...view.now.filter((n) => n.id !== shown.id && n.mark !== 'yours')] : view.now
  return {
    view: { ...view, now, queue: view.queue.map(at), sections: view.sections.map((s) => ({ ...s, rows: s.rows.map(at) })) },
    cards: { [shown.id]: shown },
  }
}

const calm: Partial<Card> = {
  mark: 'waits',
  program: true,
  words: 'ждёт свободного места',
  ask: null,
  stop: false,
  tokens: { spent: 4_200_000, cap: 20_000_000 },
  events: [{ at: '2026-12-24T14:21:00+05:00', text: 'Задача 3 решила сама: после проверки' }, ...card.events],
}

const stopped: Partial<Card> = {
  step: 1,
  id: receipt.id,
  number: receipt.number,
  title: receipt.title,
  complexity: 'medium',
  stop: false,
  report: 'Письмо отправляется, осталась задержка при недоступной почте.',
  changes: { branch: 'shop-pay.4', files: [{ path: 'app/Mail/Receipt.php', added: 82, removed: 0 }] },
  program: true,
  words: 'не проходит проверку',
  time_here: minutes(3),
  ask: {
    kind: 'check',
    retry: true,
    since: '2026-12-24T14:07:00+05:00',
    title: 'Тест «почта недоступна» не проходит. Как быть?',
    details: 'Агент чинил три раза: письмо всё равно уходит сразу, а не через 5 минут.',
    options: [],
    answers: true,
  },
}

/** У доски сверх общего макета есть прогноз и время вопроса. */
function kanban(): Screen {
  const base = screen(track('you'), {})
  // Сроки считаются от «сейчас»: макет не должен стареть.
  const soon = (task: string, kind: 'agent' | 'program', secs: number) => [
    { kind, what: { task }, from: { at: new Date().toISOString(), after: 0 }, to: { at: new Date().toISOString(), after: secs }, rough: false },
  ]
  const words: Record<string, string> = { [receipt.id]: 'пишет тест без почты' }
  const times: Record<string, number> = { [receipt.id]: 660, [history.id]: 120 }
  return {
    ...base,
    view: {
      ...base.view,
      queue: base.view.queue.map((r) => {
        const spent = times[r.id]
        const steps = spent ? r.steps.map((s, i) => (i === r.step ? { ...s, time: { secs: spent, since: null } } : s)) : r.steps
        return { ...r, words: words[r.id] ?? r.words, steps }
      }),
      asked: [{ task: refund.id, from: '2026-12-24T14:07:00+05:00', to: null }],
      forecast: { places: [soon(receipt.id, 'agent', 170), soon(history.id, 'program', 110)], person: [], end: null, rough: false },
    },
  }
}

// «Список»: те же задачи по номерам, со временем влитых, вопросом и остановками перед слиянием.
const at = (time: string) => `2026-12-24T${time}:00+05:00`
const merged = (r: Row, to: string, took: number): Row => ({
  ...r,
  words: 'сделана',
  steps: r.steps.map((s, i) => (i < 4 ? { ...s, to: i === 3 ? at(to) : null, time: { secs: i ? 0 : took * 60, since: null } } : s)),
})
const stops = (r: Row, over: Partial<Row> = {}): Row => ({ ...r, stops: ['merge'], defer: true, ...over })
// Срок впереди настоящих часов: на экране остаётся только время.
const soon = (time: string) => ({ at: `2099-12-24T${time}:00+05:00`, after: 0 })
const stage = (name: 'review' | 'run', to: string) => ({ kind: 'agent' as const, what: { stage: name }, from: soon(to), to: soon(to), rough: false })

const list: View = {
  ...view,
  now: view.now.map((t) => ({ ...t, time: { secs: t.id === receipt.id ? 720 : t.id === history.id ? 180 : t.time.secs, since: null } })),
  queue: [
    merged(paid[0]!, '13:14', 14),
    merged(paid[1]!, '13:47', 31),
    stops(refund, { session: 'ab12', asks: true, defer: false }),
    { ...receipt, words: 'пишет тест без почты', session: 'cd34' },
    { ...history, session: 'ef56' },
    stops(retry),
    stops(report, { words: 'после задачи 5' }),
  ],
  asked: [{ task: refund.id, from: at('14:07'), to: null }],
  forecast: { places: [[stage('review', '15:02'), stage('run', '15:39')]], person: [], end: soon('16:25'), rough: false },
}

/** Экраны макета, состояние которых описано; имя — как у образца в `shots/`. */
export const screens: Record<string, Screen> = {
  Kanban: { ...kanban(), start: 'board' },
  Main: screen(track('you'), {}),
  Compact: screen(track('you'), {}),
  Calm: screen(track('now'), calm),
  Stopped: screen(track('you', 'check'), stopped),
  Line: { view: list, cards: { [card.id]: card }, start: 'list' },
}
