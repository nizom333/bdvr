/** Разделы таблицы: по состояниям, эпикам или группам. */
import type { Mark, Row, Section, View } from '../../../core'
import type { Words } from '../../../words'
import { matching } from '../../../visible'

export type By = 'state' | 'epic' | 'group'

export interface Part {
  key: string
  mark: Mark | null
  name: string
  rows: Row[]
}

export type Line = { kind: 'head'; part: Part; open: boolean } | { kind: 'row'; key: string; row: Row }

function grouped(rows: Row[], keys: (row: Row) => [string, string][], rest: string): Part[] {
  const parts = new Map<string, Part>()
  const last: Part = { key: 'none', mark: null, name: rest, rows: [] }
  for (const row of rows) {
    const of = keys(row)
    if (!of.length) last.rows.push(row)
    for (const [key, name] of of) {
      const part = parts.get(key) ?? { key: `of ${key}`, mark: null, name, rows: [] }
      parts.set(key, part)
      part.rows.push(row)
    }
  }
  return [...[...parts.values()].sort((a, b) => a.name.localeCompare(b.name)), ...(last.rows.length ? [last] : [])]
}

/** Сделанное в любой раскладке стоит последним своим разделом. */
export function arrange(view: View, by: By, words: Words): Part[] {
  const state = (s: Section): Part => ({ key: s.mark, mark: s.mark, name: s.name, rows: s.rows })
  const done: Part = { key: 'done', mark: 'done', name: words.table.done, rows: view.done }
  const open = () => view.sections.flatMap((s) => s.rows)
  const parts =
    by === 'state'
      ? view.sections.map(state)
      : by === 'epic'
        ? grouped(open(), (r) => (r.epic ? [[r.epic.id, r.epic.title]] : []), words.create.noEpic)
        : grouped(open(), (r) => r.groups.map((g) => [g, g]), words.table.noGroup)
  return [...parts, done]
}

/** Отложенное и сделанное свёрнуты, пока их не раскрыли; поиск видит всё. */
export const FOLDED = ['later', 'done']

export function lines(parts: Part[], folded: ReadonlySet<string>, query: string): Line[] {
  const searching = !!query.trim()
  return parts.flatMap((part): Line[] => {
    const found = matching(part.rows, query)
    if (!found.length) return []
    const open = searching || !folded.has(part.key)
    const rows = open ? found.map((row): Line => ({ kind: 'row', key: `${part.key} ${row.id}`, row })) : []
    return [{ kind: 'head', part, open }, ...rows]
  })
}
