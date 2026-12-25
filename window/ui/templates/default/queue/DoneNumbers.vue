<script setup lang="ts">
import { computed } from 'vue'
import type { View } from '../../../core'
import type { Words } from '../../../words'
import { landed } from './columns'

/** Все задачи очереди номерами: влитая становится чёрным, и карточка летит в него. */
const { view, words } = defineProps<{ view: View; words: Words }>()

// По номерам, а не в порядке запуска: ряд не перемешивается на ходу.
const numbers = computed(() => [...view.queue].sort((a, b) => a.id.localeCompare(b.id, undefined, { numeric: true })))
const done = computed(() => view.queue.filter(landed).length)
</script>

<template>
  <div class="all">
    <p class="name">
      <b>{{ view.progress?.title ?? words.wholeQueue }}</b>
      <span>{{ words.of(done, view.queue.length) }}</span>
    </p>
    <ul>
      <li v-for="row in numbers" :key="row.id" :data-id="landed(row) ? row.id : undefined" :class="{ landed: landed(row) }" :aria-label="`${words.cardTask(row.number)}: ${landed(row) ? words.stepState.done : words.stepState.ahead}`">
        {{ row.number }}
      </li>
    </ul>
  </div>
</template>

<style scoped>
.all {
  margin: 8px -6px 6px;
  padding: 8px 9px 9px;
  border: 1px solid var(--line);
  border-radius: 9px;
  background: var(--raised);
}

.name {
  display: flex;
  justify-content: space-between;
  gap: 6px;
  margin-bottom: 7px;
}

.name span {
  flex: none;
  font-size: var(--small);
}

/* Семь номеров в ряд, как в макете. */
ul {
  display: flex;
  flex-wrap: wrap;
  gap: 2px;
}

li {
  display: grid;
  place-items: center;
  min-width: 24px;
  height: 22px;
  padding: 0 3px;
  border: 1px solid var(--track);
  border-radius: 5px;
  font-size: 12px;
  color: var(--text-dim);
}

.landed {
  position: relative;
  border-color: var(--program);
  background: var(--program);
  color: var(--program-on);
  font-weight: 600;
}
</style>
