<script setup lang="ts">
import type { Limit } from '../../core'
import Bar from './parts/Bar.vue'

/** `elapsed` — доля окна лимита, что уже прошла: черта темпа. */
defineProps<{ label: string; limit: Limit; elapsed?: number }>()
</script>

<template>
  <p>
    <span class="label">{{ label }}</span>
    <span class="meter">
      <Bar :parts="[{ tone: 'agent', size: Math.min(limit.used, 100) }, { tone: 'track', size: Math.max(100 - limit.used, 0) }]" />
      <svg v-if="elapsed !== undefined" class="pace" aria-hidden="true"><rect :x="`${elapsed}%`" width="2" height="100%" /></svg>
    </span>
    <b>{{ limit.used }}%</b>
  </p>
</template>

<style scoped>
p {
  display: grid;
  grid-template-columns: 52px minmax(0, 1fr) minmax(34px, max-content);
  align-items: center;
  gap: 8px;
}

b {
  text-align: right;
  font-weight: 600;
}
.meter {
  display: block;
  position: relative;
}

.pace {
  position: absolute;
  top: 50%;
  left: 0;
  width: 100%;
  height: 11px;
  overflow: visible;
  fill: var(--text);
  transform: translateY(-50%);
}

.compact p {
  display: block;
  padding: 2px 0;
}

.compact .label,
.compact b {
  display: none;
}
</style>
