/** Карточка выбранной задачи: выбор отвечает сразу, пока программа ещё не прислала её саму. */
import { computed, watch, type Ref } from 'vue'
import type { Card, Row, View } from '../../../core'

export function useCard(view: Readonly<Ref<View | undefined>>, selected: Readonly<Ref<string>>) {
  const seen = new Map<string, Card>()
  watch(
    view,
    (now) => {
      // Без снимка — другой проект, а номера задач в проектах повторяются.
      if (!now) seen.clear()
      else if (now.card) seen.set(now.card.id, now.card)
    },
    { flush: 'sync', immediate: true },
  )
  return computed(() => {
    const now = view.value
    const id = selected.value
    if (!now) return null
    if (now.card?.id === id) return now.card
    const row =
      now.queue.find((r) => r.id === id) ??
      now.sections.flatMap((s) => s.rows.map((r) => ({ ...r, words: r.words || s.name }))).find((r) => r.id === id) ??
      now.done.find((r) => r.id === id)
    if (!row) return null
    const old = seen.get(id)
    // Строка снимка свежее виденной карточки; вопрос задачи, что больше не ждёт или взята человеком, уже закрыт.
    return old ? { ...old, ...said(row, old), cached: true as const, ask: row.mark === 'yours' && !row.mine ? old.ask : null } : stub(row, now)
  })
}

const said = (row: Row, old?: Card) => ({
  number: row.number,
  title: row.title,
  mark: row.mark,
  program: row.program,
  complexity: row.complexity,
  risky: row.risky,
  stop: row.stop,
  mode: row.mode,
  own: row.own,
  step: row.step ?? old?.step ?? null,
  words: row.words || (old?.words ?? ''),
})

/** Только то, что есть в строке: остальное пустое, чтобы под названием не стояло чужое. */
const stub = (row: Row, view: View): Card => ({
  ...said(row),
  id: row.id,
  pending: true,
  after: [],
  before: [],
  time_here: view.now.find((n) => n.id === row.id)?.time ?? null,
  ask: null,
  sent: false,
  session: row.session,
  model: null,
  started: row.step !== null || row.mark === 'done',
  planned: { model: null, effort: null },
  tokens: null,
  report: null,
  changes: null,
  time: null,
  events: [],
  criteria: [],
  doing: [],
})
