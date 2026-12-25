<script setup lang="ts">
import { computed, useTemplateRef } from 'vue'
import type { Core, Demand, Row, View } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { COLUMNS } from './columns'
import EpicStack from './EpicStack.vue'
import { useFly } from './fly'
import KanbanColumn from './KanbanColumn.vue'
import { useReorder } from './reorder'

const { view, words, system, tell, copy } = defineProps<{
  view: View
  words: Words
  selected: string
  system: Core['system']
  tell: (what: Demand) => Promise<void>
  copy: (session: string | null) => Promise<void>
}>()
defineEmits<{ select: [id: string] }>()

const board = useTemplateRef('board')
const { stand, trouble, attempt, step, drag } = useReorder(() => view, words, tell, useFly(board))
const session = (row: Row) => attempt(() => (system === 'mac' ? tell({ do: 'open', session: row.session! }) : copy(row.session)))
const empty = computed(() => (view.queue.length ? '' : view.reading ? words.reading : view.progress ? words.emptyQueue : words.noQueue))
</script>

<template>
  <div class="kanban">
    <p v-if="empty" class="none">{{ empty }}</p>
    <div v-else ref="board" class="board">
      <section class="tasks" :aria-label="words.branches.task">
        <h2>
          <Icon name="branch" />{{ words.branches.task }}
          <span v-if="trouble" class="refused" role="status">{{ trouble }}</span>
          <span v-else>{{ words.ownCopy }}</span>
        </h2>
        <p id="kanban-reorder" class="hidden">{{ words.reorder }}</p>
        <div class="columns">
          <KanbanColumn
            v-for="column in COLUMNS"
            :key="column"
            :column="column"
            :rows="stand[column]"
            :view="view"
            :words="words"
            :selected="selected"
            :mac="system === 'mac'"
            @select="$emit('select', $event)"
            @session="session"
            @drag="drag"
            @step="step"
            :add="column === 'wait' ? (title) => attempt(() => tell({ do: 'new', title })) : undefined"
          />
        </div>
      </section>
      <EpicStack :view="view" :words="words" />
    </div>
  </div>
</template>

<style scoped>
.kanban {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  overflow: auto;
  padding: 0 12px 5px 14px;
  container-type: inline-size;
}

.board {
  display: grid;
  flex: 1 0 auto;
  grid-template-columns: minmax(0, 1fr) 212px;
  gap: 9px;
}

.tasks {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}

h2 {
  display: flex;
  align-items: center;
  gap: 7px;
  min-height: 18px;
  margin: 0;
  padding-left: 4px;
  font-size: 13px;
  font-weight: 600;
}

h2 span {
  margin-left: 1px;
  font-weight: 400;
  color: var(--text-dim);
}

h2 .refused {
  color: var(--you-text);
}

svg {
  width: 14px;
  height: 14px;
}

.columns {
  display: grid;
  flex: 1;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 4px;
}

.none {
  margin: auto;
  color: var(--text-dim);
}

.hidden {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
}

/* Тесно — ветки уходят под колонки, а совсем тесно колонки встают по две. */
@container (max-width: 740px) {
  .board {
    grid-template-columns: minmax(0, 1fr);
    align-content: start;
  }
}

@container (max-width: 500px) {
  .columns {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .columns > * {
    border-radius: 9px;
  }
}
</style>
