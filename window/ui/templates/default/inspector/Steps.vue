<script setup lang="ts">
import { computed } from 'vue'
import { minutes, type Step } from '../../../core'
import { vRing } from '../../../motion'
import type { Words } from '../../../words'
import Icon, { type IconName } from '../Icon.vue'
import Tile from '../parts/Tile.vue'
import StopMark from './StopMark.vue'
import { now } from '../now'

/** `program` — нынешний шаг делает программа; `stop` — задача встаёт перед слиянием; `stops` — перед какими шагами встанет очередь. */
const { steps, program, stop, stops } = defineProps<{ steps: Step[]; program: boolean; stop: boolean; stops: Step['name'][]; words: Words; busy: boolean; short: boolean }>()
defineEmits<{ toggle: [] }>()

const ICONS: Record<Step['name'], IconName> = {
  code: 'code', check: 'test', accept: 'accept', merge: 'merge',
  review: 'review', run: 'shield', base: 'branch', release: 'release', live: 'store',
}
const TASK: Step['name'][] = ['code', 'check', 'accept', 'merge']

const own = computed(() => steps.filter((s) => TASK.includes(s.name)))
const later = computed(() => steps.filter((s) => !TASK.includes(s.name)))
const TONES = { done: 'program', you: 'you', ahead: 'plain' } as const
const tone = (step: Step) => (step.state === 'now' ? (program ? 'program' : 'agent') : TONES[step.state])
</script>

<template>
  <ol>
    <li v-for="step in own" :key="step.name" :class="step.state" :aria-current="step.state === 'now' || step.state === 'you' ? 'step' : undefined">
      <span class="mark">
        <Tile size="small" :tone="tone(step)" :name="ICONS[step.name]" />
        <i v-if="step.state === 'now'" v-ring class="ring" :class="tone(step)" aria-hidden="true"></i>
      </span>
      <span class="name">{{ words.stepNames[step.name] }}</span>
      <span v-if="step.state !== 'ahead'" class="time">{{ words.minutes(minutes(step.time, now)) }}</span>
      <StopMark v-if="step.name === 'merge' && step.state !== 'done'" :words="words" :pressed="stop" :disabled="busy" @toggle="$emit('toggle')" />
      <StopMark v-else-if="stops.includes(step.name) && step.state === 'ahead'" :words="words" />
    </li>
    <li v-if="later.length && !short" class="later">
      <span class="mark">⋮</span>
      <span class="name">{{ words.withEpic }}</span>
      <span v-for="step in later" :key="step.name" class="time" :class="{ held: stops.includes(step.name) }" role="img" :aria-label="stops.includes(step.name) ? `${words.stepNames[step.name]}: ${words.stopMark}` : words.stepNames[step.name]"><Icon :name="ICONS[step.name]" /></span>
    </li>
  </ol>
</template>

<style scoped>
ol {
  display: grid;
  gap: 0;
  margin: 0;
  padding: 0;
  list-style: none;
}

li {
  display: flex;
  align-items: center;
  gap: 9px;
  height: 31px;
}

.name {
  flex: 1;
}

.mark {
  position: relative;
  display: flex;
  justify-content: center;
  width: 22px;
}

li + li .mark::before {
  position: absolute;
  bottom: 100%;
  height: 9px;
  border-left: 1px solid var(--line);
  content: '';
}

/* Пройденный отрезок пути — сплошной и тёмный. */
li:not(.ahead) + li:not(.ahead) .mark::before {
  border-color: var(--text);
}

.ring {
  position: absolute;
  inset: 0;
  border-radius: 6.5px;
  pointer-events: none;
}

.ring.agent {
  box-shadow: 0 0 0 2.5px var(--agent);
}

.ring.program {
  box-shadow: 0 0 0 2.5px var(--program);
}

.ahead .name,
.time,
.later {
  color: var(--text-dim);
}

li[aria-current] .name {
  font-weight: 600;
}

.later .mark::before {
  display: none;
}

.later svg {
  width: 13px;
  height: 13px;
}

.later .held {
  border-left: 3px solid var(--you);
  padding-left: 3px;
}
</style>
