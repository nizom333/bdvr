<script setup lang="ts">
import { computed, inject } from 'vue'
import type { Row } from '../../../core'
import type { Words } from '../../../words'
import CardHead from '../queue/CardHead.vue'
import { OpenTask } from '../session/inject'

const { row, words } = defineProps<{ row: Row; words: Words; marked: boolean }>()
defineEmits<{ click: [event: MouseEvent]; open: [] }>()

const spoken = computed(() =>
  [words.cardTask(row.number), row.title, row.words, row.complexity && words.levels[row.complexity], row.risky && words.risky, words.modes[row.mode === 'auto' && row.stops.length ? 'stop' : row.mode]].filter(Boolean).join(', '),
)
const windowed = inject(OpenTask, () => {}, true)
</script>

<template>
  <li :data-id="row.id" :class="[row.mark, { marked }]">
    <button type="button" :aria-label="spoken" :aria-pressed="marked" @click="$emit('click', $event)" @dblclick="windowed(row.id, $event.currentTarget as Element)" @keydown.enter.prevent="$emit('open')">
      <CardHead :row="row" />
      <span class="title">{{ row.title }}</span>
      <span v-if="row.words" class="said">{{ row.words }}</span>
    </button>
  </li>
</template>

<style scoped>
/* Положение — чтобы едущая карточка шла поверх колонок. */
li {
  position: relative;
  flex: none;
  border: 1px solid var(--line);
  border-radius: 9px;
  background: var(--raised);
  box-shadow: var(--shadow-small);
}

li.yours {
  border-color: var(--you);
  background: var(--you);
  color: var(--you-on);
}

li.own {
  border-color: var(--you);
  background: var(--you-soft);
}

li.marked {
  border-color: var(--text);
  outline: 1px solid var(--text);
}

li.dragged {
  z-index: 2;
  box-shadow: var(--shadow);
}

button {
  display: flex;
  flex-direction: column;
  gap: 3px;
  width: 100%;
  padding: 8px 9px;
  border: 0;
  border-radius: 8px;
  background: none;
  color: inherit;
  font: inherit;
  text-align: left;
  cursor: default;
  touch-action: none;
}

.yours :deep(.marks),
.yours .said {
  color: var(--you-on);
}

.title {
  font-weight: 500;
  line-height: 17px;
  overflow-wrap: anywhere;
}

.said {
  font-size: var(--small);
  line-height: 15px;
  color: var(--text-dim);
}
</style>
