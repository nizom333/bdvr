import { expect, test } from 'vitest'
import type { Row } from './core'
import { lines, type Part } from './templates/default/tasks/arrange'
import { near, only, ranged, toggled } from './templates/default/tasks/pick'
import { reveal, slice, visible } from './visible'

const row = (number: string, title: string): Row => ({
  id: `shop-${number}`,
  number,
  title,
  mark: 'ready',
  session: null, retry: null, defer: false, stops: [], asks: false, paused: null, mine: null, take: false,
  words: '',
  complexity: null,
  depth: 0,
  program: false,
  step: null,
  steps: [], waits_for: [], risky: false, bug: false, stop: false, mode: 'auto', own: false, epic: null, groups: [],
})
const sections: Part[] = [
  { key: 'ready', mark: 'ready', name: 'Можно начать', rows: [row('41', 'Возврат денег'), row('52', 'Чек')] },
  { key: 'later', mark: 'later', name: 'Отложены', rows: [row('7', 'Возврат товара')] },
]
const said = (all: ReturnType<typeof lines>) => all.map((l) => (l.kind === 'row' ? l.row.number : l.part.name))

test('из 2000 задач рисуется не больше 100 строк, где бы ни стояла прокрутка', () => {
  for (const scrolled of [0, 1000, 31_999, 63_000, 64_000, 1_000_000]) {
    for (const height of [0, 800, 100_000]) {
      const [from, to] = visible(2000, scrolled, height, 32)
      expect(to - from).toBeLessThanOrEqual(100)
      expect(to - from).toBeGreaterThan(0)
      expect(to).toBeLessThanOrEqual(2000)
    }
  }
})

test('нарисованное покрывает то, что на экране', () => {
  const [from, to] = visible(2000, 3200, 800, 32)
  expect(from).toBeLessThanOrEqual(100)
  expect(to).toBeGreaterThanOrEqual(125)
  expect(visible(2000, 64_000 - 800, 800, 32)[1]).toBe(2000)
  expect(visible(0, 0, 800, 32)).toEqual([0, 0])
})

test('прокрутка двигается, только когда выбранной строки не видно', () => {
  expect(reveal(5, 0, 320, 32)).toBe(0)
  expect(reveal(10, 0, 320, 32)).toBe(32)
  expect(reveal(2, 320, 320, 32)).toBe(64)
})

test('у свёрнутого раздела остаётся шапка', () => {
  expect(said(lines(sections, new Set(['later']), ''))).toEqual(['Можно начать', '41', '52', 'Отложены'])
})

test('поиск по номеру и названию оставляет подходящие строки, свёрнутые тоже', () => {
  expect(said(lines(sections, new Set(['later']), ' возврат '))).toEqual(['Можно начать', '41', 'Отложены', '7'])
  expect(said(lines(sections, new Set<string>(), '52'))).toEqual(['Можно начать', '52'])
  expect(lines(sections, new Set<string>(), 'нет такой')).toEqual([])
  // Имя проекта в ID есть у всех: по нему не ищут.
  expect(lines(sections, new Set<string>(), 'shop')).toEqual([])
})

test('строки разной высоты: рисуется то, что видно, а пустое место добирает остальную высоту', () => {
  const heights = Array.from({ length: 1000 }, (_, i) => (i % 10 ? 28 : 38))
  const total = heights.reduce((a, b) => a + b, 0)
  for (const scrolled of [0, 5000, total - 800, total + 500]) {
    const { from, to, above, below } = slice(heights, scrolled, 800)
    const drawn = heights.slice(from, to).reduce((a, b) => a + b, 0)
    expect(above + drawn + below).toBe(total)
    expect(to - from).toBeLessThanOrEqual(100)
    expect(above).toBeLessThanOrEqual(Math.min(scrolled, total - 800))
    expect(above + drawn).toBeGreaterThanOrEqual(Math.min(scrolled, total - 800) + 800)
  }
  expect(slice([], 0, 800)).toEqual({ from: 0, to: 0, above: 0, below: 0 })
})

test('⇧ тянет выбор от якоря, ⌘ добавляет и убирает, стрелки не выходят за край', () => {
  const ids = ['a', 'b', 'c', 'd']
  expect(ranged(only('c'), 'a', ids)).toEqual({ chosen: ['c', 'b', 'a'], anchor: 'c', cursor: 'a' })
  expect(toggled(toggled(only('b'), 'd'), 'b').chosen).toEqual(['d'])
  expect([near(ids, '', 1), near(ids, 'd', 1), near(ids, 'b', -1)]).toEqual(['a', 'd', 'a'])
})
