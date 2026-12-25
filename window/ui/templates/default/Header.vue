<script setup lang="ts">
import { computed } from 'vue'
import type { View } from '../../core'
import type { Words } from '../../words'

const { view, words } = defineProps<{ view: View; words: Words }>()

const title = computed(() => (view.progress ? (view.progress.title ?? words.wholeQueue) : view.project))
const state = computed(() => {
  if (view.reading) return words.reading
  const parts = view.progress?.parts
  if (!parts) return view.running ? '' : words.noQueue
  const done = words.done(parts[0], parts.reduce((sum, n) => sum + n, 0))
  return view.running ? done : `${done} · ${words.stopped}`
})
</script>

<template>
  <header>
    <h1>{{ title }}</h1>
    <p>{{ state }}</p>
  </header>
</template>

<style scoped>
header {
  padding: 12px 16px;
}

h1 {
  font-size: 14px;
  font-weight: 600;
}

p {
  color: var(--text-dim);
  font-size: var(--small);
}
</style>
