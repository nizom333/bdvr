<script setup lang="ts">
import { computed } from 'vue'
import type { Row } from '../../../core'

/** Путь задачи чертой: где стоит сейчас и будет ли остановка перед слиянием. */
const { row } = defineProps<{ row: Row }>()

const at = computed(() => (row.mark === 'own' ? 0 : row.step === null || row.mark === 'done' ? null : Math.min(row.step, 3) * 22))
const tone = computed(() => (row.mark === 'yours' || row.mark === 'own' ? 'you' : row.program ? 'program' : 'agent'))
const stop = computed(() => row.stop || row.stops.includes('merge'))
</script>

<template>
  <svg width="84" height="11" viewBox="0 0 84 11" aria-hidden="true">
    <path class="ahead" d="M0 5.5H84" />
    <path v-if="at" class="passed" :d="`M0 5.5H${at}`" />
    <rect v-if="stop" class="you" x="62" y="0" width="2" height="11" rx="1" />
    <rect v-if="at !== null" :class="tone" :x="at" y="2" width="19" height="7" rx="1.5" />
  </svg>
</template>

<style scoped>
svg {
  display: block;
}

.ahead {
  stroke: var(--text-dim);
  stroke-width: 1.5;
  stroke-dasharray: 1.5 3;
}

.passed {
  stroke: currentColor;
  stroke-width: 1.5;
}

.you {
  fill: var(--you);
}

.agent {
  fill: var(--agent);
}

.program {
  fill: var(--program);
}
</style>
