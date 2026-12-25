<script setup lang="ts">
import type { Row, View } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import NewTask from '../NewTask.vue'
import type { Column } from './columns'
import KanbanCard from './KanbanCard.vue'

/** `add` — под колонкой кнопка новой задачи. */
defineProps<{ column: Column; rows: Row[]; view: View; words: Words; selected: string; mac: boolean; add?: (title: string) => Promise<boolean> }>()
defineEmits<{ select: [id: string]; session: [row: Row]; drag: [event: PointerEvent, id: string]; step: [event: KeyboardEvent, id: string, by: number] }>()

const ICONS = { wait: 'wait', code: 'code', check: 'test', accept: 'accept' } as const
/** Переставляют только ждущих запуска: спросившая уже начата. */
const draggable = (column: Column, row: Row) => column === 'wait' && row.mark !== 'yours'
</script>

<template>
  <section class="column" :aria-label="words.columns[column]">
    <h3>
      <Icon :name="ICONS[column]" />{{ words.columns[column] }}
      <span v-if="rows.length">{{ rows.length }}</span>
    </h3>
    <ul v-if="rows.length" :aria-describedby="column === 'wait' ? 'kanban-reorder' : undefined">
      <KanbanCard
        v-for="row in rows"
        :key="row.id"
        :row="row"
        :view="view"
        :words="words"
        :mac="mac"
        :selected="row.id === selected"
        @select="$emit('select', row.id)"
        @session="$emit('session', row)"
        @pointerdown="draggable(column, row) && $emit('drag', $event, row.id)"
        @keydown.alt.up.prevent="draggable(column, row) && $emit('step', $event, row.id, -1)"
        @keydown.alt.down.prevent="draggable(column, row) && $emit('step', $event, row.id, 1)"
      />
    </ul>
    <p v-else class="nothing">{{ words.nothing }}</p>
    <NewTask v-if="add" quiet :words="words" :mac="mac" :add="add" />
  </section>
</template>

<style scoped>
.column {
  display: flex;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
  padding: 0 5px 8px;
  border-radius: 5px;
  background: var(--panel);
}

.column:first-child {
  border-radius: 12px 5px 5px 12px;
}

.column:last-child {
  border-radius: 5px 12px 12px 5px;
}

ul {
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.dragged {
  z-index: 1;
  box-shadow: var(--shadow);
}

.nothing {
  margin: 0 3px;
  padding: 18px 0;
  border-block: 1px dashed var(--line);
  text-align: center;
  font-size: 12px;
  color: var(--text-dim);
}

h3 {
  display: flex;
  align-items: center;
  gap: 7px;
  height: 34px;
  margin: 0;
  padding: 0 5px;
  font-size: 13px;
  font-weight: 600;
}

h3 span {
  margin-left: auto;
  font-weight: 500;
  color: var(--text-dim);
}

svg {
  width: 14px;
  height: 14px;
}
</style>
