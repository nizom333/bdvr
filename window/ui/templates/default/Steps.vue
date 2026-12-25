<script setup lang="ts">
import type { Words } from '../../words'
import Icon from './Icon.vue'

/** `step` — как в `Path`; `tone` — цвет нынешнего шага. */
defineProps<{ step: number; minutes: number | null; tone: 'you' | 'agent' | 'program' | 'idle'; words: Words }>()

const ICONS = ['code', 'test', 'accept', 'merge'] as const
</script>

<template>
  <ol>
    <li v-for="(icon, i) in ICONS" :key="icon" :class="{ ahead: i > step }" :aria-current="i === step ? 'step' : undefined">
      <span class="chip" :class="i === step ? tone : ''"><Icon :name="i < step ? 'check' : icon" /></span>
      <span class="name">{{ words.steps[i] }}</span>
      <span v-if="i === step && minutes !== null" class="time">{{ words.minutes(minutes) }}</span>
    </li>
  </ol>
</template>

<style scoped>
ol {
  display: grid;
  gap: 4px;
  margin: 0;
  padding: 0;
  list-style: none;
}

li {
  display: flex;
  align-items: center;
  gap: 8px;
}

.chip {
  display: grid;
  place-items: center;
  flex: none;
  width: 24px;
  height: 24px;
  border-radius: var(--radius);
  background: var(--panel-strong);
}

.name {
  flex: 1;
}

.ahead,
.time {
  color: var(--text-dim);
}

li[aria-current] .name {
  font-weight: 600;
}

.you {
  background: var(--you);
  color: var(--you-on);
}

.agent {
  background: var(--agent);
  color: var(--agent-on);
}

.program {
  background: var(--program);
  color: var(--program-on);
}
</style>
