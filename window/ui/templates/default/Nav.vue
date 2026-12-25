<script lang="ts">
export type Tab = 'queue' | 'tasks'
</script>

<script setup lang="ts">
import { computed } from 'vue'
import type { View } from '../../core'
import type { Words } from '../../words'
import Icon from './Icon.vue'

const { view, words, tab } = defineProps<{ view: View; words: Words; tab: Tab }>()
defineEmits<{ show: [tab: Tab] }>()

const items = computed(() => {
  const open = view.sections.reduce((sum, s) => sum + s.rows.length, 0)
  return [
    { tab: 'queue', icon: 'queue', label: words.queue, count: 0 },
    { tab: 'tasks', icon: 'todo', label: words.tasks, count: open },
  ] as const
})
</script>

<template>
  <nav>
    <button v-for="item in items" :key="item.tab" type="button" :aria-label="item.count ? `${item.label}, ${item.count}` : item.label" :aria-current="item.tab === tab" @click="$emit('show', item.tab)">
      <Icon :name="item.icon" />
      <span class="label">{{ item.label }}</span>
      <span v-if="item.count" class="count">{{ item.count }}</span>
    </button>
  </nav>
</template>

<style scoped>
nav {
  display: grid;
  margin-bottom: 12px;
}

button {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 28px;
  padding: 0 9px;
  border: 0;
  border-radius: var(--radius);
  background: none;
  color: inherit;
  font: inherit;
  font-weight: 500;
  text-align: left;
  transition: transform 120ms;
}

button:active {
  transform: scale(0.97);
}

button:hover {
  background: var(--wash);
}

button[aria-current='true'] {
  background: var(--select);
}

.label {
  flex: 1;
}

.count {
  color: var(--text-dim);
  font-size: var(--small);
}

.compact nav button {
  justify-content: center;
  padding: 0;
}

.compact nav .label,
.compact nav .count {
  display: none;
}
</style>
