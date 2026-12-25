<script setup lang="ts">
import { computed } from 'vue'
import { minutes, type Step } from '../../../core'
import { vRing } from '../../../motion'
import type { Words } from '../../../words'
import Icon, { type IconName } from '../Icon.vue'
import Tile from '../parts/Tile.vue'
import { now } from '../now'

/** `program` — нынешний шаг делает программа; `stop` — задача встаёт перед слиянием. */
const { steps, program, stop } = defineProps<{ steps: Step[]; program: boolean; stop: boolean; words: Words; busy: boolean; short: boolean }>()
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
      <button v-if="step.name === 'merge' && step.state !== 'done'" type="button" class="stop" :aria-pressed="stop" :disabled="busy" @click="$emit('toggle')">
        {{ words.stopMark }}<i aria-hidden="true"></i>
      </button>
    </li>
    <li v-if="later.length && !short" class="later">
      <span class="mark">⋮</span>
      <span class="name">{{ words.withEpic }}</span>
      <span v-for="step in later" :key="step.name" class="time" role="img" :aria-label="words.stepNames[step.name]"><Icon :name="ICONS[step.name]" /></span>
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
.later,
.stop {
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

.stop {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 2px 4px;
  border: 0;
  background: none;
  font: inherit;
  font-size: 12px;
}

.stop i {
  width: 4px;
  height: 14px;
  border-radius: 2px;
  background: var(--track);
}

.stop[aria-pressed='true'] {
  color: var(--text);
  font-weight: 600;
}

.stop[aria-pressed='true'] i {
  background: var(--you);
}

.stop:focus-visible {
  outline: 2px solid var(--text-dim);
}
</style>
