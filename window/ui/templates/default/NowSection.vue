<script setup lang="ts">
import { computed } from 'vue'
import type { Ahead, Row, View } from '../../core'
import type { Words } from '../../words'
import Bar, { type Part } from './parts/Bar.vue'
import LandRow from './read/LandRow.vue'
import TaskItem from './TaskItem.vue'

/** Пока задач не больше, у каждой своя доля полоски; дальше доли слились бы в рябь. */
const APART = 24
const TONES: Part['tone'][] = ['done', 'you', 'you', 'agent', 'track']

const { view, words } = defineProps<{
  view: View
  words: Words
  selected: string
}>()
defineEmits<{ select: [id: string] }>()

const tone = ({ mark, program }: Row): Part['tone'] =>
  mark === 'done' ? 'done' : mark === 'yours' ? 'you' : mark !== 'works' ? 'track' : program ? 'program' : 'agent'

const number = (id: string) => [...view.queue, ...view.sections.flatMap((s) => s.rows)].find((r) => r.id === id)?.number ?? id
const ahead = (id: string, program: boolean): Ahead | undefined =>
  view.forecast?.places.flat().find((a) => 'task' in a.what && a.what.task === id && a.kind === (program ? 'program' : 'agent'))

const count = computed(() => {
  const parts = view.progress?.parts
  if (!parts) return
  const total = parts.reduce((sum, n) => sum + n, 0)
  // По отрезку на задачу в порядке очереди; большую очередь — долями по состояниям.
  const bar: Part[] =
    total <= APART && view.queue.length === total
      ? view.queue.map((row) => ({ tone: tone(row), size: 1 }))
      : TONES.map((tone, i) => ({ tone, size: parts[i] ?? 0 })).filter((p) => p.size)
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
          <span class="title">{{ view.progress.title ?? words.wholeQueue }}</span>
          <span class="count">{{ words.of(count.done, count.total) }}</span>
        </p>
        <Bar :parts="count.bar" split />
      </div>
      <LandRow v-if="view.land" :land="view.land" :words="words" :selected="selected === view.land.id" @select="$emit('select', view.land.id)" />
      <ul v-if="view.now.length">
        <TaskItem
          v-for="task in view.now"
          :key="task.id"
          :task="task"
          :mine="view.queue.find((r) => r.id === task.id)?.mine"
          :words="words"
          :number="number(task.id)"
          :ahead="ahead(task.id, task.program)"
          :selected="task.id === selected"
          @select="$emit('select', task.id)"
        />
      </ul>
      <p v-else-if="!view.land" class="none">{{ words.idle }}</p>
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
  padding: 7px 8px 10px;
}

.epic svg {
  height: 5px;
}

.name {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 5px;
  font-weight: 600;
}

.title {
  display: -webkit-box;
  overflow: hidden;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  overflow-wrap: anywhere;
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

ul {
  display: grid;
  gap: 1px;
}

.compact section {
  margin-top: 8px;
  padding-top: 8px;
  border-top: 1px solid var(--line);
}

.compact h2,
.compact .epic,
.compact .none {
  display: none;
}
</style>
