import { expect, test } from 'vitest'
import type { Row } from '../../../core'
import { columns, moved } from './columns'

const row = (number: string, step: number | null, mark: Row['mark'] = 'works', waits_for: string[] = []) =>
  ({ id: number, number, step, mark, waits_for }) as Row
const ids = (rows: Row[]) => rows.map((r) => r.id)

test('задача стоит в колонке своего шага, слияние — в приёмке, влитой карточки нет', () => {
  const got = columns([row('1', 4, 'done'), row('2', null, 'waits'), row('3', 0), row('4', 1), row('5', 2), row('6', 3, 'yours'), row('7', null, 'yours')])

  expect(Object.fromEntries(Object.entries(got).map(([name, rows]) => [name, ids(rows)]))).toEqual({
    wait: ['2', '7'],
    code: ['3'],
    check: ['4'],
    accept: ['5', '6'],
  })
})

test('порядок, о котором уже попросили, виден сразу', () => {
  const got = columns([row('6', null, 'waits'), row('7', null, 'waits')], ['7', '6'])

  expect(ids(got.wait)).toEqual(['7', '6'])
  // Задача, появившаяся после просьбы, вперёд не выскакивает.
  expect(ids(columns([row('6', null), row('7', null), row('8', null)], ['7', '6']).wait)).toEqual(['7', '6', '8'])
})

test('перестановка даёт новый порядок, а раньше той, которую ждут, не пускает', () => {
  const waiting = [row('5', null, 'waits'), row('6', null, 'waits'), row('7', null, 'waits', ['5'])]

  expect(moved(waiting, '6', 0)).toEqual({ order: ['6', '5', '7'] })
  expect(moved(waiting, '7', 0)).toMatchObject({ task: { id: '7' }, blocker: { id: '5' } })
  expect(moved(waiting, '5', 2)).toMatchObject({ task: { id: '7' }, blocker: { id: '5' } })
  // Некуда и на то же место — нечего и просить.
  expect(moved(waiting, '5', -1)).toBeNull()
  expect(moved(waiting, '7', 5)).toBeNull()
})
