/** Данные макета: проект shop, эпик «Оплата картой». Поля те же, что у настоящего снимка, и проверяет их тот же компилятор. */
import type { Card, Row, Step, View } from '../core'

export interface Screen {
  view: View
  /** Карточки задач, которые можно открыть. */
  cards: Record<string, Card>
  /** Под каким из трёх видов очереди снят образец. */
  start?: 'list' | 'board'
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
): Row => ({ id: `shop-pay.${n}`, number: `${n}`, title, mark, words, complexity, depth: 0, program, step, steps: path(step, mark),
  session: null, retry: false, defer: false, stops: [], asks: false, paused: null })

const paid = [row(1, 'Подключить банк', 'done', 'готово', 'medium', 4), row(2, 'Форма оплаты', 'done', 'готово', 'hard', 4)]
const refund = row(3, 'Возврат денег', 'yours', 'ждёт вашего ответа', 'hard', 0)
const history = row(5, 'История платежей', 'works', 'идут тесты', 'medium', 1, true)
const receipt = row(4, 'Письмо с чеком', 'works', 'пишет код', 'medium', 0)
const retry = row(6, 'Повтор платежа', 'waits', 'ждёт свободного места', 'simple')
const report = row(7, 'Отчёт бухгалтеру', 'waits', 'ждёт задачу 5', 'medium')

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
    since: '2026-12-24T14:07:00+05:00',
    title: 'Возвращать деньги сразу или после проверки менеджером?',
    details: 'Возврат уже работает, осталось решить, кто его подтверждает.',
    options: ['Сразу', 'После проверки'],
    answers: true,
  },
  sent: false,
  session: 'ab12',
  model: null,
  tokens: null,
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
  road: { epic: true, base: 'develop', live: 'main', stops: ['merge', 'base', 'live'] },
  card: null,
  reading: false,
  progress: { title: 'Оплата картой', parts: [2, 0, 1, 2, 2] },
  now: [
    { id: refund.id, title: refund.title, mark: 'yours', words: 'спрашивает', program: false, time: { secs: 840, since: null } },
    { id: receipt.id, title: receipt.title, mark: 'works', words: 'пишет код', program: false, time: { secs: 180, since: null } },
    { id: history.id, title: history.title, mark: 'works', words: 'идут тесты', program: true, time: { secs: 120, since: null } },
  ],
  queue: [...paid, refund, history, receipt, retry, report],
  sections: [
    { mark: 'yours', name: 'Ждут вас', count: 1, rows: [refund] },
    { mark: 'works', name: 'Идут', count: 2, rows: [receipt, history] },
    { mark: 'waits', name: 'Ждут других', count: 2, rows: [retry, report] },
  ],
  five_hours: { used: 42, resets: '2026-12-24T16:40:00+05:00' },
  week: { used: 61, resets: '2026-12-28T09:00:00+05:00' },
  troubles: [],
  places: [],
  asked: [],
  forecast: null,
  next: [],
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
  Kanban: { view, cards: { [card.id]: card } },
  Line: { view: list, cards: { [card.id]: card }, start: 'list' },
}
