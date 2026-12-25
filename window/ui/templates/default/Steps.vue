<script setup lang="ts">
import { vRing } from '../../motion'
import type { Words } from '../../words'
import Tile from './parts/Tile.vue'

/** `step` — как в `Path`; `tone` — цвет нынешнего шага. */
defineProps<{ step: number; minutes: number | null; tone: 'you' | 'agent' | 'program' | 'idle'; words: Words }>()

const ICONS = ['code', 'test', 'accept', 'merge'] as const
</script>

<template>
  <ol>
    <li v-for="(icon, i) in ICONS" :key="icon" :class="{ ahead: i > step }" :aria-current="i === step ? 'step' : undefined">
      <span class="mark">
        <Tile size="small" :tone="i === step ? tone : 'plain'" :name="i < step ? 'done' : icon" />
        <i v-if="i === step && (tone === 'agent' || tone === 'program')" v-ring class="ring" :class="tone" aria-hidden="true"></i>
      </span>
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

.name {
  flex: 1;
}

.mark {
  position: relative;
  display: flex;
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

.ahead,
.time {
  color: var(--text-dim);
}

li[aria-current] .name {
  font-weight: 600;
}
</style>
