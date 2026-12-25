<script setup lang="ts">
import { computed } from 'vue'
import type { Demand, View } from '../../core'
import type { Words } from '../../words'
import Button from './parts/Button.vue'
import type { Tab } from './Nav.vue'

const { view, words, tab } = defineProps<{ view: View; words: Words; tab: Tab }>()
defineEmits<{ act: [what: Demand] }>()

const title = computed(() => {
  if (tab === 'tasks') return words.tasks
  return view.progress ? (view.progress.title ?? words.wholeQueue) : words.queue
})
const state = computed(() => {
  if (view.reading) return words.reading
  if (tab === 'tasks') return view.project
  const parts = view.progress?.parts
  if (!parts) return view.running ? '' : words.noQueue
  const done = words.done(parts[0], parts.reduce((sum, n) => sum + n, 0))
  return view.running ? done : `${done} · ${words.stopped}`
})
</script>

<template>
  <header data-tauri-drag-region="deep">
    <div class="named">
      <h1>{{ title }}</h1>
      <p>{{ state }}</p>
    </div>
    <template v-if="view.running">
      <Button v-if="view.paused" @click="$emit('act', { do: 'resume' })">{{ words.resume }}</Button>
      <Button v-else @click="$emit('act', { do: 'pause' })">{{ words.pause }}</Button>
    </template>
  </header>
</template>

<style scoped>
header {
  display: flex;
  align-items: center;
  gap: 16px;
  padding: 12px 16px;
}

.named {
  flex: 1;
  min-width: 0;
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
