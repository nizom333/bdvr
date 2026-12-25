<script lang="ts">
import type { Row } from '../../../core'
import type { Bar, Timeline } from '../../../timeline'
import type { Words } from '../../../words'
import { clock } from './clock'

/** Доля шкалы до момента, в процентах. */
export const share = (at: number, { start, finish }: Pick<Timeline, 'start' | 'finish'>) => ((Math.min(Math.max(at, start), finish) - start) / (finish - start)) * 100

/** Отрезок словами: задача, шаг и сроки. */
export function told(bar: Bar, row: Row | undefined, seen: number, words: Words) {
  const t = words.timeline
  // Ждать человека может и вся работа, а в прошлом и без прогноза её этап не назван.
  const whom = bar.stage || (bar.kind === 'you' && !bar.task) ? t.whole : bar.task ? `${words.cardTask(row?.number ?? bar.task)}${row ? ` «${row.title}»` : ''}` : ''
  const step = bar.stop ? t.stops[bar.stop] : bar.stage ? t.stages[bar.stage] : t.what[bar.kind]
  const when = `${clock(bar.from, words)}–${clock(bar.to, words)}`
  return [whom ? `${whom}: ${step}` : step, when, bar.from >= seen && t.forecast, bar.rough && t.rough].filter(Boolean).join(', ')
}

/** Надпись внутри: только там, где ей хватает ширины (пороги макета, в процентах шкалы). */
function label(bar: Bar, number: string, wide: number, words: Words) {
  const t = words.timeline
  if (bar.kind === 'limit') return wide > 17 && bar.task ? t.until(number, clock(bar.to, words)) : bar.task && wide > 2 ? number : ''
  if (bar.stage === 'review') return wide > 5.8 ? t.stages.review : ''
  if (bar.stage === 'run') return wide > 11 ? t.stages.run : ''
  if (bar.stage) return ''
  return (bar.kind === 'agent' && wide > 2) || (bar.kind === 'you' && wide > 1.8) || bar.kind === 'mine' ? number : ''
}
</script>

<script setup lang="ts">
import { computed } from 'vue'

export interface Hover {
  text: string
  /** Середина отрезка, доля шкалы, и верх его дорожки. */
  at: number
  top: number
}

const { bars, scale, seen, rows, words, stacked } = defineProps<{
  bars: Bar[]
  scale: Timeline
  seen: number
  rows: Map<string, Row>
  words: Words
  /** Дела человека, что идут разом, встают друг под другом. */
  stacked?: boolean
}>()
const emit = defineEmits<{ pick: [id: string]; hover: [what: Hover | null] }>()

const drawn = computed(() => {
  const ends: number[] = []
  const placed = bars.map((bar) => {
    let line = stacked ? ends.findIndex((end) => end <= bar.from) : 0
    if (line < 0) line = ends.length
    ends[line] = bar.to
    return { bar, line }
  })
  const lines = Math.max(ends.length, 1)
  const height = lines === 1 ? 26 : lines === 2 ? 17 : 14
  const pitch = height + (lines > 1 ? 2 : 0)
  return {
    height: lines * pitch - (lines > 1 ? 2 : 0),
    bars: placed.map(({ bar, line }) => {
      const left = share(bar.from, scale)
      const wide = share(bar.to, scale) - left
      const past = share(seen, scale) - left
      // Левее черты ярко, правее бледно: это прогноз.
      const tense = bar.kind === 'limit' || past >= wide ? '' : past <= 0 ? 'ahead' : 'cut'
      const row = bar.task ? rows.get(bar.task) : undefined
      return {
        key: `${bar.kind} ${bar.task ?? bar.stage} ${bar.from}`,
        task: bar.task,
        kind: bar.kind,
        tense,
        // Яркой части мало для надписи — она встаёт в бледную.
        right: tense === 'cut' && past < 1.6,
        text: label(bar, row?.number ?? bar.task ?? '', wide, words),
        told: told(bar, row, seen, words),
        at: left + wide / 2,
        style: { left: `${left}%`, width: `calc(${wide}% - 1px)`, top: `${line * pitch}px`, height: `${height}px`, lineHeight: `${height}px`, '--cut': `${(past / wide) * 100}%` },
      }
    }),
  }
})

function over(e: Event, bar: { told: string; at: number }) {
  const track = (e.currentTarget as HTMLElement).parentElement!
  emit('hover', { text: bar.told, at: bar.at, top: track.offsetTop })
}
</script>

<template>
  <div class="track" :class="{ small: drawn.height > 26 || (stacked && drawn.bars.some((b) => b.style.height !== '26px')) }" :style="{ height: `${drawn.height}px` }">
    <button
      v-for="bar in drawn.bars"
      :key="bar.key"
      type="button"
      :class="[bar.kind, bar.tense, { right: bar.right }]"
      :style="bar.style"
      :aria-label="bar.told"
      @click="bar.task && $emit('pick', bar.task)"
      @pointerenter="over($event, bar)"
      @pointerleave="$emit('hover', null)"
      @focus="over($event, bar)"
      @blur="$emit('hover', null)"
    >
      <span><i>{{ bar.text }}</i></span>
    </button>
  </div>
</template>

<style scoped src="./timeline.css"></style>
