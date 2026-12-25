/** Данные макета: проект shop, эпик «Оплата картой». Поля те же, что у настоящего снимка, и проверяет их тот же компилятор. */
import type { Card, Row, Step, View } from '../core'

export interface Screen {
  view: View
  /** Карточки задач, которые можно открыть. */
  cards: Record<string, Card>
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
): Row => ({ id: `shop-pay.${n}`, number: `${n}`, title, mark, words, complexity, depth: 0, program, step, steps: path(step, mark) })

const paid = [row(1, 'Подключить банк', 'done', 'готово', 'medium', 4), row(2, 'Форма оплаты', 'done', 'готово', 'hard', 4)]
const refund = row(3, 'Возврат денег', 'yours', 'ждёт вашего ответа', 'hard', 0)
const history = row(5, 'История платежей', 'works', 'идут тесты', 'medium', 1, true)
const receipt = row(4, 'Письмо с чеком', 'works', 'пишет код', 'medium', 0)
const retry = row(6, 'Повтор платежа', 'waits', 'ждёт свободного места', 'simple')
const report = row(7, 'Отчёт бухгалтеру', 'waits', 'ждёт задачу 5', 'medium')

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

/** Экраны макета, состояние которых описано; имя — как у образца в `shots/`. */
export const screens: Record<string, Screen> = {
  Main: { view, cards: { [card.id]: card } },
  Compact: { view, cards: { [card.id]: card } },
  Kanban: { view, cards: { [card.id]: card } },
}
