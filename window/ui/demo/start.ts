/** «Начать»: эпик «Поиск по каталогу», который ещё не начат. */
import type { Ahead, Card, Forecast, Row, Start, Step, What } from '../core'
import type { Screen } from './shop'

const ahead = (time: string) => ({ at: `2026-12-24T${time}:00+05:00`, after: 0 })
const span = (what: What, kind: Ahead['kind'], from: string, to: string): Ahead => ({ kind, what, from: ahead(from), to: ahead(to), rough: false })

const NAMES = ['code', 'check', 'accept', 'merge', 'review', 'run', 'base'] as const
const steps: Step[] = NAMES.map((name) => ({ name, state: 'ahead', from: null, to: null, time: { secs: 0, since: null } }))

const row = (n: number, title: string, more: Partial<Row> = {}): Row => ({
  id: `shop-find.${n}`, number: `${n}`, title, mark: 'ready', words: '', complexity: 'medium', depth: 0, program: false, step: null, steps,
  waits_for: [], risky: false, bug: false, stop: false, mode: 'auto', own: false, epic: null, groups: [], session: null, retry: null, defer: false, stops: [], asks: false, paused: null, mine: null, take: false, ...more,
})

const rows = [
  row(1, 'Индекс товаров', { stop: true, mode: 'auto', own: false, risky: true, stops: ['merge'] }),
  row(2, 'Строка поиска в шапке'),
  row(3, 'Фильтр по цене и цвету', { waits_for: ['1'] }),
  row(4, 'Подсказки при вводе'),
  row(5, 'Страница результатов', { waits_for: ['1', '2'] }),
  row(6, 'Поиск с опечатками', { waits_for: ['1'] }),
]

/** Места при двух задачах сразу; `end` и остановки зависят от того, когда звать. */
function forecast(called: boolean): Forecast {
  const task = (n: number) => ({ task: `shop-find.${n}` })
  return {
    places: [
      [
        span(task(1), 'agent', '16:26', '16:50'), span(task(1), 'program', '16:50', '16:57'),
        span(task(3), 'agent', '16:59', '17:14'), span(task(3), 'program', '17:14', '17:19'),
        span(task(6), 'agent', '17:20', '17:38'), span(task(6), 'program', '17:38', '17:43'),
        span({ stage: 'review' }, 'agent', '17:43', '18:01'), span({ stage: 'review' }, 'agent', '18:01', '18:11'),
        span({ stage: 'run' }, 'program', '18:20', '18:55'),
      ],
      [
        span(task(2), 'agent', '16:26', '16:34'), span(task(2), 'program', '16:34', '16:38'),
        span(task(5), 'agent', '16:59', '17:28'), span(task(5), 'program', '17:28', '17:35'),
      ],
    ],
    person: called
      ? [
          { what: task(1), stop: 'read', from: ahead('16:47'), to: ahead('16:57') },
          { what: { stage: 'merge' }, stop: 'read', from: ahead('18:55'), to: ahead('19:06') },
        ]
      : [],
    end: ahead(called ? '19:06' : '18:46'),
    rough: false,
  }
}

const card: Card = {
  id: rows[3]!.id, number: '4', title: rows[3]!.title, mark: 'ready', program: false, complexity: 'medium', risky: false,
  after: [], before: [], words: 'нет критериев, пропустит', step: null, time_here: null, ask: null, sent: false, session: null,
  model: null, planned: { model: 'sonnet', effort: 'medium' }, started: false, stop: false, mode: 'auto', own: false, tokens: null, report: null, changes: null,
  time: null, criteria: [], events: [], doing: [],
}

export function starting(base: Screen): Screen {
  const view = base.view
  const start: Start = {
    view: {
      ...view, card: null, now: [], queue: rows, places: [], asked: [], forecast: null, next: [],
      road: { epic: true, base: 'develop', live: 'main', stops: ['base'], branch: 'shop-search-integration' },
      progress: { title: 'Поиск по каталогу', parts: [0, 0, 0, 0, 6] },
    },
    variants: [1, 2, 3].flatMap((parallel) => (['trouble', 'important', 'always'] as const).map((level) => ({ parallel, accept: level === 'trouble', always: level === 'always', forecast: forecast(level !== 'trouble') }))),
    after: ahead('16:25').at,
    unclear: [card.id],
    led: true,
    plan: null,
    command: null,
    parallel: 2,
    accept: false,
    always: false,
  }
  return { ...base, view, cards: { ...base.cards, [card.id]: card }, first: card.id, starts: { epic: 'shop-search' }, ahead: start }
}
