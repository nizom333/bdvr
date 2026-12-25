<script setup lang="ts">
import { computed } from 'vue'

export interface Part {
  tone: 'done' | 'you' | 'agent' | 'program' | 'track'
  size: number
}

const { parts } = defineProps<{ parts: Part[]; split?: boolean }>()

// Доли в процентах вместо строчных стилей: их понимают атрибуты SVG.
const segments = computed(() => {
  const total = parts.reduce((sum, p) => sum + p.size, 0) || 1
  let before = 0
  return parts.map((p) => {
    const segment = { tone: p.tone, x: (before / total) * 100, width: (p.size / total) * 100 }
    before += p.size
    return segment
  })
})
</script>

<template>
  <svg aria-hidden="true">
    <rect v-for="(s, i) in segments" :key="i" :class="s.tone" :x="`${s.x}%`" :width="`${s.width}%`" height="100%" />
    <template v-if="split">
      <line v-for="(s, i) in segments.slice(1)" :key="i" :x1="`${s.x}%`" :x2="`${s.x}%`" y2="100%" />
    </template>
  </svg>
</template>

<style scoped>
svg {
  display: block;
  width: 100%;
  height: 4px;
  border-radius: 2px;
}

.done {
  fill: var(--program);
}

.you {
  fill: var(--you);
}

.agent {
  fill: var(--agent);
}

/* Занята программа: серее сделанного, чтобы не путать. */
.program {
  fill: color-mix(in srgb, var(--program) 70%, var(--panel));
}

.track {
  fill: var(--track);
}

line {
  stroke: var(--panel);
  stroke-width: 2px;
}
</style>
