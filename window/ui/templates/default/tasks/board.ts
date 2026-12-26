/** Кто в какой колонке доски задач и что значит перетащить карточку. */
import type { Mark, Row, View } from '../../../core'
import type { Words } from '../../../words'
import { moved } from '../queue/columns'

export const BOARD = ['yours', 'works', 'own', 'ready', 'waits', 'later', 'done'] as const
/** Стоят узкими полосами, пока их не раскрыли. */
export const NARROW: ReadonlySet<Mark> = new Set(['later', 'done'])

/** «Можно начать» — в порядке очереди; кого она не ведёт, стоит после. */
export function columns(view: View): Record<Mark, Row[]> {
  const out = Object.fromEntries(BOARD.map((mark) => [mark, [] as Row[]])) as Record<Mark, Row[]>
  for (const section of view.sections) out[section.mark] = section.rows
  out.done = view.done
  const at = new Map(view.queue.map((r, i) => [r.id, i]))
  out.ready = [...out.ready].sort((a, b) => (at.get(a.id) ?? at.size) - (at.get(b.id) ?? at.size))
  return out
}

/** Куда и на какое место отпустили карточку `id`: поручение, отказ словами или ничего. */
export function dropped(view: View, words: Words, id: string, from: Mark, to: Mark, at: number) {
  if (to === 'later' && from !== 'later') return { tell: { do: 'defer' as const, issues: [id] } }
  if (from !== to) return { trouble: words.board.refuse[to as keyof Words['board']['refuse']] }
  if (to !== 'ready') return null
  const queued = new Set(view.queue.filter((r) => r.step === null).map((r) => r.id))
  const led = columns(view).ready.filter((r) => queued.has(r.id))
  if (!queued.has(id) || at >= led.length) return { trouble: words.board.unqueued }
  const result = moved(led, id, at)
  if (!result) return null
  if ('blocker' in result) return { trouble: words.outrun(result.task.number, result.blocker.number) }
  return { tell: { do: 'order' as const, issues: result.order } }
}
