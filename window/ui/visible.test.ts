import { expect, test } from 'vitest'
import type { Row, Section } from './core'
import { lines, reveal, visible } from './visible'

const row = (number: string, title: string): Row => ({
  id: `shop-${number}`,
  number,
  title,
  mark: 'ready',
  session: null, retry: null, defer: false, stops: [], asks: false, paused: null,
  words: '',
  complexity: null,
  depth: 0,
  program: false,
  step: null,
  steps: [], waits_for: [], risky: false,
})
const sections: Section[] = [
  { mark: 'ready', name: 'Можно начать', count: 2, rows: [row('41', 'Возврат денег'), row('52', 'Чек')] },
  { mark: 'later', name: 'Отложены', count: 1, rows: [row('7', 'Возврат товара')] },
]
const said = (all: ReturnType<typeof lines>) => all.map((l) => (l.kind === 'row' ? l.row.number : l.section.name))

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
  expect(said(lines(sections, new Set(), '52'))).toEqual(['Можно начать', '52'])
  expect(lines(sections, new Set(), 'нет такой')).toEqual([])
  // Имя проекта в ID есть у всех: по нему не ищут.
  expect(lines(sections, new Set(), 'shop')).toEqual([])
})
