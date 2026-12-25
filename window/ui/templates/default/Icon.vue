<script setup lang="ts">
const paths = {
  chevrons: 'M5 6l3-3 3 3M5 10l3 3 3-3',
  question: 'M6 6a2 2 0 1 1 2.8 1.8C8.3 8.1 8 8.5 8 9.5M8 12.5v.01',
  code: 'M5 4.5L1.5 8 5 11.5M11 4.5L14.5 8 11 11.5M9.5 3l-3 10',
  checks: 'M2 4.5l1.5 1.5L6 3M2 11.5L3.5 13 6 10M8.5 4.5H14M8.5 11.5H14',
  check: 'M3 8.5L6.5 12 13 4.5',
  hourglass: 'M4 2h8M4 14h8M5 2v2l3 4 3-4V2M5 14v-2l3-4 3 4v2',
  link: 'M6.5 9.5l3-3M7.5 4.5L9 3a2.8 2.8 0 0 1 4 4l-1.5 1.5M8.5 11.5L7 13a2.8 2.8 0 0 1-4-4l1.5-1.5',
  person: 'M8 8a3 3 0 1 0 0-6 3 3 0 0 0 0 6M2.5 14a5.5 4.5 0 0 1 11 0',
  clock: 'M8 14.5a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13M8 4.5V8l2.5 1.5',
  test: 'M6 2v5L3 13.5h10L10 7V2M5 2h6',
  accept: 'M5 3H3.5v11h9V3H11M6 2h4v2H6zM5.5 9.5l2 2 3-4',
  merge: 'M4 3v10M4 5c0 3 3 4 8 4M10 7l2 2-2 2',
  route: 'M4 13a1.5 1.5 0 1 0 0-.01M12 3a1.5 1.5 0 1 0 0-.01M5.5 13H11a2.5 2.5 0 0 0 0-5H5a2.5 2.5 0 0 1 0-5h5.5',
  list: 'M6 4h8M6 8h8M6 12h8M2 4h.5M2 8h.5M2 12h.5',
  simple: 'M4 13v-3',
  medium: 'M4 13v-3M8 13V7',
  hard: 'M4 13v-3M8 13V7M12 13V3',
  copy: 'M5.5 5.5h8v8h-8zM10.5 5.5v-3h-8v8h3',
  search: 'M7 12a5 5 0 1 0 0-10 5 5 0 0 0 0 10M10.5 10.5L14 14',
  chevron: 'M6 4l4 4-4 4',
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
