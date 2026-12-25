<script setup lang="ts">
import type { Limit } from '../../core'
import Bar from './parts/Bar.vue'

defineProps<{ label: string; limit: Limit }>()
</script>

<template>
  <p>
    <span>{{ label }}</span>
    <Bar :parts="[{ tone: 'agent', size: Math.min(limit.used, 100) }, { tone: 'track', size: Math.max(100 - limit.used, 0) }]" />
    <b>{{ limit.used }}%</b>
  </p>
</template>

<style scoped>
p {
  display: grid;
  grid-template-columns: 56px minmax(0, 1fr) 36px;
  align-items: center;
  gap: 8px;
}

b {
  text-align: right;
  font-weight: 600;
}
</style>
