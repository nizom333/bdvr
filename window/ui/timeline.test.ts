import { expect, test } from 'vitest'
import type { Ahead, Need, Row, View } from './core'
import { foreseen, heading, timeline } from './timeline'
import { ru } from './words'

const at = (time: string) => `2026-12-24T${time}:00+05:00`
const t = (time: string) => Date.parse(at(time))
const soon = (time: string) => ({ at: at(time), after: 0 })
const ahead = (task: string, kind: Ahead['kind'], from: string, to: string): Ahead => ({ kind, what: { task }, from: soon(from), to: soon(to), rough: false })
const need = (task: string, from: string, to: string, stop: Need['stop'] = 'answer'): Need => ({ what: { task }, stop, from: soon(from), to: soon(to) })

const row = (id: string, more: Partial<Row> = {}): Row => ({
  id, number: id, title: `задача ${id}`, mark: 'ready', words: 'ждёт', complexity: null, depth: 0, program: false, step: null,
  steps: (['code', 'check', 'accept', 'merge', 'review', 'run'] as const).map((name) => ({ name, state: 'ahead', from: null, to: null, time: { secs: 0, since: null } })),
  waits_for: [], risky: false, bug: false, stop: false, mode: 'auto', own: false, epic: null, groups: [], session: null, retry: null, defer: false, stops: [], asks: false, paused: null, mine: null, take: false, ...more,
})

const view = (more: Partial<View> = {}): View => ({
  project: 'p', edited: 0, running: true, paused: false, resume: null, accept: false, always: false, chain: false,
  road: { epic: true, base: 'develop', live: null, stops: [], branch: null },
  unreleased: [], version: null, land: null,
  card: null, reading: false, progress: { title: null, parts: [0, 0, 0, 1, 2] }, now: [],
  queue: [row('1', { mark: 'works', words: 'пишет код', step: 0 }), row('2'), row('3', { mark: 'yours', step: 0 })],
  sections: [], done: [], five_hours: null, week: null, troubles: [],
  places: [[{ kind: 'agent', task: '1', from: at('14:00'), to: null }]],
  asked: [{ task: '3', from: at('14:07'), to: null }],
  forecast: {
    places: [[ahead('1', 'agent', '14:20', '14:40'), ahead('1', 'program', '14:40', '14:45'), ahead('2', 'agent', '14:45', '15:00'), ahead('2', 'program', '15:00', '15:00')]],
    person: [need('3', '14:07', '14:30'), need('2', '15:00', '15:10', 'start')],
    end: soon('16:25'), rough: false,
  },
  next: [],
  ...more,
})

const NOW = t('14:20')

test('прошлое и прогноз идущей задачи — одна полоса, нулевой отрезок не рисуется', () => {
  const [place] = timeline(view(), NOW).lanes
  expect(place!.map((b) => [b.kind, b.task, b.from, b.to])).toEqual([
    ['agent', '1', t('14:00'), t('14:40')],
    ['program', '1', t('14:40'), t('14:45')],
    ['agent', '2', t('14:45'), t('15:00')],
  ])
})

test('ожидание человека идёт от вопроса до конца ответа по прогнозу', () => {
  const { you } = timeline(view(), NOW)
  expect(you.map((b) => [b.task, b.from, b.to])).toEqual([
    ['3', t('14:07'), t('14:30')],
    ['2', t('15:00'), t('15:10')],
  ])
})

test('эпик ждёт человека целиком: ожидание и его прогноз — одна полоса этапа', () => {
  const merge: Need = { ...need('', '14:07', '14:30'), what: { stage: 'merge' } }
  const model = timeline(view({ asked: [{ task: null, from: at('14:07'), to: null }], forecast: { places: [], person: [merge], end: soon('14:30'), rough: false } }), NOW)
  expect(model.you.map((b) => [b.task, b.stage, b.from, b.to])).toEqual([[null, 'merge', t('14:07'), t('14:30')]])
  expect(model).toMatchObject({ asks: true, later: 0 })
})

test('заголовок считает, сколько раз человек ещё нужен; своё дело не в счёт', () => {
  expect(timeline(view(), NOW)).toMatchObject({ asks: true, later: 1, end: t('16:25') })
  const own = view({ asked: [], forecast: { places: [], person: [need('2', '15:00', '15:10', 'own')], end: null, rough: false } })
  expect(timeline(own, NOW)).toMatchObject({ asks: false, later: 0, end: null })
})

test('шкала начинается с получаса и видит конец прогноза, а долгий прошлый день обрезает', () => {
  const { start, finish } = timeline(view(), NOW)
  expect([start, finish]).toEqual([t('14:00'), t('17:30')])
  const long = timeline(view({ places: [[{ kind: 'agent', task: '1', from: at('01:00'), to: at('02:00') }]] }), NOW)
  expect(long.finish).toBe(t('17:00'))
  expect(long.start).toBe(t('12:30'))
})

test('лимит открытого отрезка тянется до конца паузы задачи', () => {
  const limited = view({
    queue: [row('4', { mark: 'works', paused: at('16:40') })],
    places: [[{ kind: 'agent', task: '4', from: at('14:00'), to: at('14:19') }, { kind: 'limit', task: null, from: at('14:19'), to: null }]],
    forecast: null,
  })
  const [place] = timeline(limited, NOW).lanes
  expect(place!.at(-1)).toMatchObject({ kind: 'limit', task: '4', to: t('16:40') })
})

test('в прогнозе задачи переходят по шагам, а без отрезка и нужды стоят как стояли', () => {
  const rows = (time: string) => foreseen(view(), NOW, t(time), ru.timeline.says).queue.map((r) => [r.mark, r.step])
  expect(rows('14:25')).toEqual([['works', 0], ['ready', null], ['yours', 0]])
  expect(rows('14:42')).toEqual([['works', 1], ['ready', null], ['ready', 0]])
  expect(rows('14:50')).toEqual([['done', 4], ['works', 0], ['ready', 0]])
  expect(rows('15:05')).toEqual([['done', 4], ['yours', 0], ['ready', 0]])
})

test('время на шаге и ожидание в прогнозе не зависят от часов страницы', () => {
  const seen = foreseen(view(), NOW, t('14:42'), ru.timeline.says)
  expect(seen.queue[0]!.steps[1]!.time).toEqual({ secs: 120, since: null })
  expect(seen.forecast!.places.flat().map((a) => 'task' in a.what && a.what.task)).toEqual(['1', '2'])
})

test('заголовок говорит, сколько раз человек ещё нужен и когда эпик будет влит', () => {
  const head = (v: View) => heading(v, timeline(v, NOW), null, ru)
  expect(head(view())).toEqual({ title: 'Вы нужны сейчас и ещё 1 раз', note: expect.stringMatching(/^В develop около \d\d:25\.$/) })
  const calm = view({ asked: [], forecast: { places: [], person: [], end: null, rough: false }, paused: true })
  expect(head(calm)).toEqual({ title: 'Вы не нужны', note: 'Очередь на паузе, поэтому срока нет.' })
})
