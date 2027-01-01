<script setup lang="ts">
import { computed, nextTick, useTemplateRef, watch } from 'vue'
import { minutes, type Row, type View } from '../../../core'
import { move } from '../../../motion'
import type { Words } from '../../../words'
import type { IconName } from '../Icon.vue'
import { useNow } from '../now'
import { clock } from './clock'
import StepTile, { type Tile } from './StepTile.vue'
import { showsPlan } from '../inspector/modes'

/** Четыре шага задачи: пройденные — точки на линии, нынешний — плитка, от слияния линия идёт к эпику. */
const { row, view, words } = defineProps<{ row: Row; view: View; words: Words; first: boolean; last: boolean; spine: number }>()
const now = useNow()

const NAMES = ['code', 'check', 'accept', 'merge'] as const
const WORKS: IconName[] = ['code', 'test', 'accept', 'merge']

/** Номер шага с плиткой; `null` — никто над задачей не стоит. */
const current = computed(() => {
  if (row.step === 4 || !(row.mark === 'yours' || row.mark === 'works' || row.paused)) return null
  return row.step ?? 0
})

const tile = computed<Tile | undefined>(() => {
  const at = current.value
  if (at === null) return
  const time = view.now.find((t) => t.id === row.id)?.time
  if (row.paused) return { tone: 'paused', word: words.list.tile.pause, under: words.list.until(clock(row.paused, words)), icon: 'pause' as const }
  if (row.mark === 'yours') {
    const since = view.asked.findLast((a) => a.task === row.id && !a.to)?.from
    const under = since ? clock(since, words) : time ? words.minutes(minutes(time, now.value)) : ''
    if (at === 3) return { tone: 'you', word: words.list.tile.land, under, icon: null }
    if (row.held) return { tone: 'you', word: words.list.tile.held, under, icon: null }
    if (showsPlan(row)) return { tone: 'you', word: words.list.tile.plan, under, icon: 'pause' as const }
    return { tone: 'you', word: row.asks ? words.list.tile.ask : words.list.tile.stuck, under, icon: row.asks ? ('ask' as const) : ('fail' as const) }
  }
  const under = time ? words.minutes(minutes(time, now.value)) : ''
  return { tone: row.program || at > 0 ? 'program' : 'agent', word: words.list.tile[NAMES[at]!], under, icon: WORKS[at]! }
})

const passed = (i: number) => i < (row.step ?? 0)
const stops = (i: number) => row.stops.includes(NAMES[i]!)

// Шаг сменился: плитка едет из прежней колонки. Наблюдатель срабатывает до перерисовки.
const tiles = useTemplateRef<HTMLElement[]>('tiles')
watch(current, async (next, was) => {
  const from = tiles.value?.[0]?.getBoundingClientRect()
  if (next === null || was === null || !from) return
  await nextTick()
  const el = tiles.value?.[0]
  if (el) move(el, from)
})
</script>

<template>
  <div v-for="(name, i) in NAMES" :key="name" class="cell" :class="[name, { passed: passed(i), stopped: stops(i) }]">
    <template v-if="i === 3">
      <span v-if="first" class="line out" :class="{ solid: spine >= 0 }"></span>
      <span v-else class="line elbow" :class="{ solid: spine >= 0 }"></span>
      <span v-if="!last" class="line down" :class="{ solid: spine > 0 }"></span>
    </template>
    <template v-else-if="i !== current">
      <span class="line across" :class="{ solid: passed(i) }"></span>
      <span class="dot" :class="{ solid: passed(i) }"></span>
    </template>
    <span v-if="stops(i) && row.step !== 4" class="stop" role="img" :aria-label="words.stopBefore"></span>
    <div v-if="i === current && tile" ref="tiles" class="holder"><StepTile :tile="tile" /></div>
    <span v-else class="spoken">{{ words.steps[i] }}: {{ passed(i) ? words.stepState.done : words.stepState.ahead }}</span>
  </div>
</template>

<style scoped src="./cells.css">.spoken {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
}
</style>

<style scoped>
.cell {
  position: relative;
  border-radius: 4px;
  background: var(--panel);
}

.stop {
  position: absolute;
  top: 9px;
  left: -3px;
  z-index: 1;
  width: 4px;
  height: 32px;
  border-radius: 2px;
  background: var(--you);
}

.holder {
  height: 100%;
}
.spoken {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
}
</style>
