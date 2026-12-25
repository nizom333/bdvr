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
    { tab: 'queue', icon: 'route', label: words.queue, count: 0 },
    { tab: 'tasks', icon: 'list', label: words.tasks, count: open },
  ] as const
})
</script>

<template>
  <nav>
    <button v-for="item in items" :key="item.tab" type="button" :title="item.label" :aria-current="item.tab === tab" @click="$emit('show', item.tab)">
      <Icon :name="item.icon" />
      <span class="label">{{ item.label }}</span>
      <span v-if="item.count" class="count">{{ item.count }}</span>
    </button>
  </nav>
</template>

<style scoped>
nav {
  display: grid;
  gap: 4px;
  margin-bottom: 12px;
}

button {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 28px;
  padding: 0 8px;
  border: 0;
  border-radius: var(--radius);
  background: none;
  color: inherit;
  font: inherit;
  text-align: left;
}

button:hover {
  background: var(--hover);
}

button[aria-current='true'] {
  background: var(--panel-strong);
}

.label {
  flex: 1;
}

.count {
  color: var(--text-dim);
  font-size: var(--small);
}

@media (max-width: 900px) {
  button {
    justify-content: center;
    padding: 0;
  }

  .label,
  .count {
    display: none;
  }
}
</style>
