/** Шкала времени макета: что было на двух местах до 14:21 и что будет дальше. Отсчитано по образцу `Kanban.png`. */
import type { Ahead, Forecast, Need, Segment, View, What } from '../core'

const iso = (time: string) => `2026-12-24T${time}+05:00`
const when = (time: string) => ({ at: iso(time.length === 5 ? `${time}:00` : time), after: 0 })
const task = (n: number) => ({ task: `shop-pay.${n}` })

const past = (kind: Segment['kind'], n: number | null, from: string, to: string | null = null): Segment => ({
  kind,
  task: n === null ? null : task(n).task,
  from: when(from).at,
  to: to === null ? null : when(to).at,
})
const ahead = (kind: Ahead['kind'], what: number | What, from: string, to: string): Ahead => ({
  kind,
  what: typeof what === 'number' ? task(what) : what,
  from: when(from),
  to: when(to),
  rough: false,
})
const need = (what: number | What, stop: Need['stop'], from: string, to: string): Need => ({
  what: typeof what === 'number' ? task(what) : what,
  stop,
  from: when(from),
  to: when(to),
})

const review = { stage: 'review' } as const
const run = { stage: 'run' } as const

const places: View['places'] = [
  [
    past('agent', 1, '13:00', '13:09'),
    past('program', 1, '13:10', '13:13'),
    past('program', 1, '13:13', '13:15'),
    past('agent', 2, '13:16', '13:40'),
    past('program', 2, '13:40', '13:45'),
    past('program', 2, '13:45', '13:47'),
    past('agent', 3, '13:48', '14:07'),
    past('agent', 4, '14:09'),
  ],
  [past('agent', 5, '13:50', '14:19'), past('program', 5, '14:19')],
]

const lanes: Forecast['places'] = [
  [
    ahead('agent', 4, '14:21', '14:23:50'),
    ahead('program', 4, '14:24', '14:26'),
    ahead('program', 4, '14:26', '14:28'),
    ahead('agent', 7, '14:29', '14:43'),
    ahead('program', 7, '14:43', '14:47'),
    ahead('program', 7, '14:47', '14:49'),
    ahead('agent', review, '14:55', '15:12'),
    ahead('agent', review, '15:12', '15:22'),
    ahead('program', run, '15:22', '15:25'),
    ahead('agent', review, '15:25', '15:31'),
    ahead('program', run, '15:31', '16:05'),
  ],
  [
    ahead('program', 5, '14:21', '14:23'),
    ahead('agent', 6, '14:25', '14:31'),
    ahead('program', 6, '14:32', '14:35'),
    ahead('agent', 3, '14:35', '14:44'),
    ahead('program', 3, '14:45', '14:49'),
    ahead('program', 3, '14:49', '14:51'),
  ],
]

const calls: Need[] = [
  need(3, 'answer', '14:07', '14:30'),
  need(6, 'read', '14:36', '14:45'),
  need(7, 'read', '14:48', '14:57'),
  need(3, 'read', '14:52', '15:02'),
  need({ stage: 'merge' }, 'land', '16:13', '16:23'),
]

/** Общий макет: ждут ответа по задаче 3 и позовут ещё четыре раза. */
export const busy: Pick<View, 'places' | 'asked' | 'forecast'> = {
  places,
  asked: [{ task: task(3).task, from: iso('14:07:00'), to: null }],
  forecast: { places: lanes, person: calls, end: when('16:25'), rough: false },
}

/** Человек не нужен: эпик доедет сам. */
export const quiet: typeof busy = {
  places,
  asked: [],
  forecast: { places: lanes, person: [], end: when('16:13'), rough: false },
}

/** Лимит кончился на задаче 4: место 1 ждёт до 16:40, и всё за ней позже. */
export const limited: typeof busy = {
  places: [[...places[0]!.slice(0, -1), past('agent', 4, '14:09', '14:19'), past('limit', null, '14:19')], places[1]!],
  asked: busy.asked,
  forecast: {
    places: [
      [
        ahead('agent', 4, '16:40', '16:55'),
        ahead('program', 4, '16:55', '17:00'),
        ahead('agent', review, '17:19', '17:46'),
        ahead('program', run, '17:55', '18:29'),
      ],
      [ahead('program', 5, '14:21', '14:23'), ahead('agent', 3, '16:41', '16:50'), ahead('agent', 7, '16:59', '17:13')],
    ],
    person: [calls[0]!, need(3, 'read', '17:00', '17:12'), need(6, 'read', '17:05', '17:14'), need(7, 'read', '17:16', '17:25'), need({ stage: 'merge' }, 'land', '18:37', '18:47')],
    end: when('18:49'),
    rough: false,
  },
}
