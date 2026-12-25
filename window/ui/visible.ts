/** Что из длинного списка рисовать. Высота всех строк списка одна. */
import type { Mark, Row, Section } from './core'

/** Больше строк в странице разом не бывает. */
const MOST = 100
/** Запас выше и ниже видимого, чтобы прокрутка не открывала пустоту. */
const SPARE = 10

export type Line = { kind: 'head'; section: Section } | { kind: 'row'; row: Row }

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

export function matching(rows: Row[], query: string): Row[] {
  const find = query.trim().toLowerCase()
  if (!find) return rows
  return rows.filter((r) => r.number.toLowerCase().includes(find) || r.title.toLowerCase().includes(find))
}

/** Разделы строками: шапка и, если раздел открыт, его задачи. Поиск видит и свёрнутое. */
export function lines(sections: Section[], folded: ReadonlySet<Mark>, query: string): Line[] {
  return sections.flatMap((section): Line[] => {
    const found = matching(section.rows, query)
    if (!found.length) return []
    const open = !!query.trim() || !folded.has(section.mark)
    return [{ kind: 'head', section }, ...(open ? found.map((row): Line => ({ kind: 'row', row })) : [])]
  })
}
