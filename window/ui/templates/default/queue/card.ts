/** Что карточка говорит о сроке и долю сделанного; `spoken` — она же одной строкой для VoiceOver. */
import { computed } from 'vue'
import { minutes, moment, type Row, type View } from '../../../core'
import type { Words } from '../../../words'
import { useNow } from '../now'

export function useCard(row: () => Row, view: () => View, words: Words) {
  const now = useNow()
  const ahead = computed(() => view().forecast?.places.flat().find((a) => 'task' in a.what && a.what.task === row().id))
  const left = computed(() => (row().mark === 'works' && ahead.value ? Math.max(1, Math.ceil((moment(ahead.value.to, now.value) - now.value) / 60_000)) : null))

  const time = computed(() => {
    if (row().mark === 'yours') {
      const since = view().asked.find((a) => a.task === row().id && a.to === null)?.from
      return since ? words.since(new Date(since).toLocaleTimeString(words.locale, { hour: '2-digit', minute: '2-digit' })) : ''
    }
    if (left.value === null) return ''
    return words.left(`${ahead.value!.rough ? '≈' : ''}${words.minutes(left.value)}`)
  })

  const parts = computed(() => {
    const { step: at, steps, program } = row()
    const step = at === null ? undefined : steps[at]
    if (left.value === null || !step) return null
    return [
      { tone: program ? ('done' as const) : ('agent' as const), size: minutes(step.time, now.value) },
      { tone: 'track' as const, size: left.value },
    ]
  })

  const spoken = computed(() => {
    const { number, title, words: said, complexity, risky, stops } = row()
    return [words.cardTask(number), title, said, time.value, complexity && words.levels[complexity], risky && words.risky, words.modes[stops.length ? 'stop' : 'auto']]
      .filter(Boolean)
      .join(', ')
  })

  return { time, parts, spoken }
}
