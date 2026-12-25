<script setup lang="ts">
const paths = {
  chevrons: 'M5 6l3-3 3 3M5 10l3 3 3-3',
  question: 'M6 6a2 2 0 1 1 2.8 1.8C8.3 8.1 8 8.5 8 9.5M8 12.5v.01',
  code: 'M5 4.5L1.5 8 5 11.5M11 4.5L14.5 8 11 11.5M9.5 3l-3 10',
  checks: 'M2 4.5l1.5 1.5L6 3M2 11.5L3.5 13 6 10M8.5 4.5H14M8.5 11.5H14',
}

defineProps<{ name: keyof typeof paths }>()
</script>

<template>
  <svg viewBox="0 0 16 16" aria-hidden="true"><path :d="paths[name]" /></svg>
</template>

<style scoped>
svg {
  flex: none;
  width: 16px;
  height: 16px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.5;
  stroke-linecap: round;
  stroke-linejoin: round;
}
</style>
