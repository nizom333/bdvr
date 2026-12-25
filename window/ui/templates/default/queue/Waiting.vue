<script setup lang="ts">
import type { View } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { now } from '../now'

/** Что уже в основной ветке и ждёт выпуска: с какого времени. */
const { unreleased, words } = defineProps<{ unreleased: View['unreleased']; words: Words }>()

/** Сегодняшнее — временем, остальное — числом. */
function since(at: string) {
  const date = new Date(at)
  const today = date.toDateString() === new Date(now.value).toDateString()
  return words.since(date.toLocaleString(words.locale, today ? { hour: '2-digit', minute: '2-digit' } : { day: 'numeric', month: 'long' }))
}
</script>

<template>
  <ul>
    <li v-for="row in unreleased" :key="row.epic ?? ''">
      <Icon :name="row.epic === null ? 'bug' : 'epic'" />
      <span class="name">{{ row.epic ?? words.bugs(row.bugs) }}</span>
      <span class="since">{{ since(row.since) }}</span>
    </li>
  </ul>
</template>

<style scoped>
ul {
  display: flex;
  flex-direction: column;
  gap: 4px;
  margin: 5px -6px -3px;
}

li {
  display: flex;
  align-items: center;
  gap: 7px;
  height: 27px;
  padding: 0 7px;
  border-radius: 7px;
  background: var(--raised);
}

svg {
  flex: none;
  width: 13px;
  height: 13px;
}

.name {
  flex: 1;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.since {
  flex: none;
  color: var(--text-dim);
  font-size: var(--small);
}
</style>
