<script setup lang="ts">
import { computed, ref, useTemplateRef } from 'vue'
import type { Demand, Mark, Row, View } from '../../../core'
import { refused, type Words } from '../../../words'
import { matching } from '../../../visible'
import NewTask from '../NewTask.vue'
import { useFly } from '../queue/fly'
import BoardCard from './BoardCard.vue'
import BoardColumn from './BoardColumn.vue'
import { BOARD, columns, dropped, NARROW } from './board'
import { drag } from './drag'
import { only, ranged, toggled } from './pick'

const { view, words, selected, query, mac, tell } = defineProps<{ view: View; words: Words; selected: string; query: string; mac: boolean; tell: (what: Demand) => Promise<void> }>()
const emit = defineEmits<{ select: [id: string]; open: [id: string] }>()
const picked = defineModel<string[]>('picked', { required: true })

const board = useTemplateRef('board')
const seen = useFly(board)
const stand = computed(() => columns(view))
const unfolded = ref(new Set<Mark>())
const narrow = (mark: Mark) => NARROW.has(mark) && !unfolded.value.has(mark) && !query.trim()
/** Открытую соседним разделом задачу доска не выделяет: только нажатую здесь. */
const last = ref('')
const marked = computed(() => new Set(picked.value.length ? picked.value : [last.value]))
const trouble = ref('')
let anchor = ''

function fold(mark: Mark) {
  const next = new Set(unfolded.value)
  if (!next.delete(mark)) next.add(mark)
  unfolded.value = next
}

/** ⇧ тянет выбор только внутри колонки. */
function click(rows: Row[], id: string, e: MouseEvent) {
  const chosen = picked.value.length ? picked.value : selected ? [selected] : []
  const now = { chosen, anchor: chosen.includes(anchor) ? anchor : selected, cursor: id }
  const next = e.metaKey || e.ctrlKey ? toggled(now, id) : e.shiftKey ? ranged(now, id, rows.map((r) => r.id)) : only(id)
  anchor = next.anchor
  picked.value = next.chosen.length > 1 ? next.chosen : []
  last.value = next.chosen.length === 1 ? next.chosen[0]! : ''
  if (last.value) emit('select', last.value)
}

/** `false` — отпущенное не принято. */
function drop(id: string, from: Mark, to: Mark, at: number) {
  const result = dropped(view, words, id, from, to, at)
  trouble.value = result?.trouble ?? ''
  if (!result?.tell) return false
  void tell(result.tell).catch((e) => (trouble.value = refused(words, e)))
  return true
}

const take = (e: PointerEvent, id: string, from: Mark) => drag(e, board.value!, seen, (to, at) => drop(id, from, to, at))
const step = (id: string, by: number) => drop(id, 'ready', 'ready', stand.value.ready.findIndex((r) => r.id === id) + by)
const add = (title: string) => tell({ do: 'new', title }).then(() => true, (e) => ((trouble.value = refused(words, e)), false))
</script>

<template>
  <div class="tasks" @keydown.esc="((picked = []), (last = ''))">
    <p v-if="trouble" class="refused" role="status">{{ trouble }}</p>
    <div ref="board" class="board">
      <BoardColumn
        v-for="mark in BOARD"
        :key="mark"
        :data-column="mark"
        :mark="mark"
        :words="words"
        :count="stand[mark].length ? matching(stand[mark], query).length : 0"
        :folds="NARROW.has(mark)"
        :narrow="narrow(mark)"
        @fold="fold(mark)"
      >
        <BoardCard
          v-for="row in matching(stand[mark], query)"
          :key="row.id"
          :row="row"
          :words="words"
          :marked="marked.has(row.id)"
          @click="click(stand[mark], row.id, $event)"
          @open="$emit('open', row.id)"
          @pointerdown="take($event, row.id, mark)"
          @keydown.alt.up.prevent="mark === 'ready' && step(row.id, -1)"
          @keydown.alt.down.prevent="mark === 'ready' && step(row.id, 1)"
        />
        <template v-if="mark === 'ready'" #foot>
          <NewTask quiet :words="words" :mac="mac" :add="add" />
        </template>
      </BoardColumn>
    </div>
  </div>
</template>

<style scoped>
.tasks {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  padding: 12px 6px 6px 14px;
}

.refused {
  padding: 0 4px 4px;
  color: var(--you-text);
}

.board {
  display: flex;
  flex: 1;
  gap: 4px;
  min-height: 0;
  overflow: auto;
}
</style>
