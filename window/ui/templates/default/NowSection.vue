<script setup lang="ts">
import { computed } from 'vue'
import type { View } from '../../core'
import type { Words } from '../../words'
import Bar, { type Part } from './parts/Bar.vue'
import TaskItem from './TaskItem.vue'

/** Пока задач не больше, у каждой своя доля полоски; дальше доли слились бы в рябь. */
const APART = 24
const TONES: Part['tone'][] = ['done', 'you', 'you', 'agent', 'track']

const { view, words } = defineProps<{ view: View; words: Words }>()

const count = computed(() => {
  const parts = view.progress?.parts
  if (!parts) return
  const total = parts.reduce((sum, n) => sum + n, 0)
  const bar = TONES.flatMap((tone, i) => {
    const size = parts[i] ?? 0
    return total <= APART ? Array.from({ length: size }, () => ({ tone, size: 1 })) : [{ tone, size }]
  })
  return { done: parts[0], total, bar }
})
</script>

<template>
  <section>
    <h2>{{ words.now }}</h2>
    <p v-if="!view.progress" class="none">{{ view.reading ? words.reading : words.noQueue }}</p>
    <template v-else-if="count">
      <div class="epic">
        <p class="name">
          <span>{{ view.progress.title ?? words.wholeQueue }}</span>
          <span class="count">{{ words.of(count.done, count.total) }}</span>
        </p>
        <Bar :parts="count.bar" split />
      </div>
      <ul v-if="view.now.length">
        <TaskItem v-for="task in view.now" :key="task.id" :task="task" :words="words" />
      </ul>
      <p v-else class="none">{{ words.idle }}</p>
    </template>
  </section>
</template>

<style scoped>
h2 {
  margin: 0;
  padding: 0 8px;
  color: var(--text-dim);
  font-size: var(--small);
  font-weight: 600;
  line-height: 24px;
}

.epic {
  padding: 4px 8px 8px;
}

.name {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 8px;
  font-weight: 600;
}

.count {
  flex: none;
  color: var(--text-dim);
  font-weight: 400;
}

.none {
  padding: 4px 8px;
  color: var(--text-dim);
}

@media (max-width: 900px) {
  h2,
  .epic,
  .none {
    display: none;
  }
}
</style>
