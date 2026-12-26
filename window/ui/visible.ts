/** Что из длинного списка рисовать. */
import type { Row } from './core'

/** Больше строк в странице разом не бывает. */
const MOST = 100
/** Запас выше и ниже видимого, чтобы прокрутка не открывала пустоту. */
const SPARE = 10

/** Номера первой рисуемой строки и следующей за последней. */
export function visible(total: number, scrolled: number, height: number, row: number): [number, number] {
  const first = Math.min(Math.floor(scrolled / row), Math.max(total - Math.ceil(height / row), 0))
  const from = Math.max(first - SPARE, 0)
  const size = Math.min(Math.ceil(height / row) + 2 * SPARE, MOST)
  return [from, Math.min(from + size, total)]
}

/** Где должна стоять прокрутка, чтобы строка `index` была на глазах. */
export function reveal(index: number, scrolled: number, height: number, row: number): number {
  return Math.max(Math.min(scrolled, index * row), (index + 1) * row - height)
}

/** То же для строк разной высоты: что рисовать и сколько пустого места оставить вокруг. */
export function slice(heights: number[], scrolled: number, height: number): { from: number; to: number; above: number; below: number } {
  const tops = [0]
  for (const h of heights) tops.push(tops[tops.length - 1]! + h)
  const total = tops[heights.length]!
  const seen = Math.max(Math.min(scrolled, total - height), 0)
  let first = 0
  while (first < heights.length - 1 && tops[first + 1]! <= seen) first++
  let last = first
  while (last < heights.length && tops[last]! < seen + height) last++
  const from = Math.max(first - SPARE, 0)
  const to = Math.min(last + SPARE, from + MOST, heights.length)
  return { from, to, above: tops[from]!, below: total - tops[to]! }
}

export function matching(rows: Row[], query: string): Row[] {
  const find = query.trim().toLowerCase()
  if (!find) return rows
  return rows.filter((r) => r.number.toLowerCase().includes(find) || r.title.toLowerCase().includes(find))
}
