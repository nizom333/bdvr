/** Кто в какой колонке стоит и можно ли переставить ждущие. */
import type { Row } from '../../../core'

export const COLUMNS = ['wait', 'code', 'check', 'accept'] as const
export type Column = (typeof COLUMNS)[number]

/** Колонки по шагу `Row`; слияние идёт из приёмки и колонки своей не имеет. */
const AT: Column[] = ['code', 'check', 'accept', 'accept']

export const landed = (row: Row) => row.mark === 'done' || row.step === 4

/** `order` — порядок ждущих, о котором уже попросили, а снимок его ещё не показывает. */
export function columns(queue: Row[], order: string[] = []): Record<Column, Row[]> {
  const out: Record<Column, Row[]> = { wait: [], code: [], check: [], accept: [] }
  for (const row of queue) if (!landed(row)) out[row.step === null ? 'wait' : AT[row.step]!].push(row)
  // Как и в программе: названные меняются местами между собой, остальные стоят где стояли.
  const named = out.wait.filter((r) => order.includes(r.id)).sort((a, b) => order.indexOf(a.id) - order.indexOf(b.id))
  let next = 0
  out.wait = out.wait.map((r) => (order.includes(r.id) ? named[next++]! : r))
  return out
}

/**
 * Ждущую `id` — на место `to`. `null` — ничего не меняется; `blocker` — кого `task` ждёт и обогнать не может.
 * Смотрим только на тех, кого `id` обгоняет: порядок остальных был таким и до неё, пусть и нарушенный.
 */
export function moved(waiting: Row[], id: string, to: number): { order: string[] } | { task: Row; blocker: Row } | null {
  const from = waiting.findIndex((r) => r.id === id)
  if (from < 0 || to < 0 || to >= waiting.length || to === from) return null
  const row = waiting[from]!
  const next = waiting.filter((r) => r.id !== id)
  next.splice(to, 0, row)
  if (to < from) {
    const blocker = waiting.slice(to, from).find((r) => row.waits_for.includes(r.id))
    if (blocker) return { task: row, blocker }
  } else {
    const task = waiting.slice(from + 1, to + 1).find((r) => r.waits_for.includes(id))
    if (task) return { task, blocker: row }
  }
  return { order: next.map((r) => r.id) }
}
