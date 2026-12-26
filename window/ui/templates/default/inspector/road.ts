/** Путь задачи и её режим: общее карточке справа и окну задачи. */
import { computed } from 'vue'
import type { Card, View } from '../../../core'

export function useRoad(card: () => Card, view: () => View) {
  const row = computed(() => view().queue.find((r) => r.id === card().id))
  const steps = computed(() => row.value?.steps ?? [])
  /** Где задача и эпик после неё встанут: у каждого такого шага свой знак. */
  const stops = computed(() => [...(row.value?.stops ?? []), ...view().road.stops])
  const rule = computed(() => {
    const { own, mode, risky } = card()
    if (own) return mode === 'stop' ? 'chosen' : 'own'
    if (view().always) return 'always'
    return risky && view().road.stops.includes('base') ? 'risky' : 'auto'
  })
  const at = computed(() => steps.value.findIndex((s) => s.state === 'now' || s.state === 'you'))
  return { row, steps, stops, rule, at }
}
