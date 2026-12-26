<script setup lang="ts">
import type { View } from '../../../core'
import type { Words } from '../../../words'
import ColumnHeads from '../queue/ColumnHeads.vue'
import EpicColumn from '../queue/EpicColumn.vue'
import ListRow from '../queue/ListRow.vue'

/** Задачи будущей очереди — теми же строками, что и список идущей. */
defineProps<{ view: View; words: Words; selected: string }>()
defineEmits<{ select: [id: string] }>()
</script>

<template>
  <div class="table">
    <div class="tasks">
      <ColumnHeads :words="words" />
      <div role="listbox" :aria-label="words.list.label">
        <ListRow
          v-for="(row, i) in view.queue"
          :key="row.id"
          :row="row"
          :view="view"
          :words="words"
          :selected="row.id === selected"
          :first="i === 0"
          :last="i === view.queue.length - 1"
          :spine="-1 - i"
          tabindex="0"
          @click="$emit('select', row.id)"
          @keydown.enter="$emit('select', row.id)"
        />
      </div>
    </div>
    <EpicColumn :view="view" :words="words" />
  </div>
</template>

<style scoped src="../queue/columns.css"></style>

<style scoped>
.tasks {
  flex: 1;
  min-width: 0;
}

/* Только названия: правило про `.columns` раздвинуло бы и строки. */
.tasks > .names {
  display: grid;
  grid-template-columns: var(--columns);
  gap: 3px;
  margin: 9px 9px 0 0;
}
</style>
