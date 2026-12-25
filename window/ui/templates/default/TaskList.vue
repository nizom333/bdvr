<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef } from 'vue'
import type { Mark, View } from '../../core'
import { lines, matching, reveal, visible, type Line } from '../../visible'
import type { Words } from '../../words'
import ColumnNames from './ColumnNames.vue'
import Icon from './Icon.vue'
import type { Tab } from './Nav.vue'
import SectionHead from './SectionHead.vue'
import TaskRow from './TaskRow.vue'

/** Высоты строк — как в стилях TaskRow и SectionHead. */
const HEIGHTS: Record<Tab, number> = { queue: 48, tasks: 32 }

const { view, words, tab, selected } = defineProps<{ view: View; words: Words; tab: Tab; selected: string }>()
const emit = defineEmits<{ select: [id: string] }>()
const query = ref('')
const folded = ref(new Set<Mark>(['later']))
const scroller = useTemplateRef('scroller')
const scrolled = ref(0)
const height = ref(window.innerHeight)
const field = useTemplateRef('field')
defineExpose({ find: () => field.value?.focus() })

const all = computed<Line[]>(() => {
  if (tab === 'tasks') return lines(view.sections, folded.value, query.value)
  return matching(view.queue, query.value).map((row) => ({ kind: 'row', row }))
})
const shown = computed(() => {
  const [from, to] = visible(all.value.length, scrolled.value, height.value, HEIGHTS[tab])
  // Пустое место вместо ненарисованных строк: высота атрибутом, без строчных стилей.
  return { part: all.value.slice(from, to), above: from * HEIGHTS[tab], below: (all.value.length - to) * HEIGHTS[tab] }
})
const empty = computed(() => {
  if (all.value.length) return ''
  if (view.reading) return words.reading
  if (query.value.trim()) return words.nothingFound
  if (tab === 'tasks') return words.noTasks
  return view.progress ? words.emptyQueue : words.noQueue
})

function fold(mark: Mark) {
  const next = new Set(folded.value)
  if (!next.delete(mark)) next.add(mark)
  folded.value = next
}

function move(step: 1 | -1) {
  const rows = all.value.flatMap((line, at) => (line.kind === 'row' ? [{ id: line.row.id, at }] : []))
  const now = rows.findIndex((r) => r.id === selected)
  const next = rows[now < 0 ? 0 : Math.min(Math.max(now + step, 0), rows.length - 1)]
  const box = scroller.value
  if (!next || !box) return
  emit('select', next.id)
  box.scrollTop = reveal(next.at, box.scrollTop, box.clientHeight || height.value, HEIGHTS[tab])
  scrolled.value = box.scrollTop
}

function key(e: KeyboardEvent) {
  if (e.key === 'Escape') query.value = ''
  // В своих словах ответа стрелки двигают курсор.
  if (e.target instanceof HTMLTextAreaElement || e.metaKey || e.altKey || e.ctrlKey) return
  if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return
  e.preventDefault()
  move(e.key === 'ArrowDown' ? 1 : -1)
}

const measure = () => (height.value = scroller.value?.clientHeight || window.innerHeight)

onMounted(() => {
  window.addEventListener('keydown', key)
  window.addEventListener('resize', measure)
  measure()
})
onBeforeUnmount(() => {
  window.removeEventListener('keydown', key)
  window.removeEventListener('resize', measure)
})
</script>

<template>
  <label class="search">
    <Icon name="search" />
    <input ref="field" v-model="query" type="search" :placeholder="words.search" :aria-label="words.search" />
  </label>
  <ColumnNames :words="words" :tab="tab" />
  <div ref="scroller" class="scroller" @scroll="scrolled = ($event.target as HTMLElement).scrollTop">
    <p v-if="empty" class="empty">{{ empty }}</p>
    <ul v-else role="listbox">
      <svg class="gap" :height="shown.above" aria-hidden="true" />
      <template v-for="line in shown.part" :key="line.kind === 'row' ? line.row.id : line.section.mark">
        <SectionHead v-if="line.kind === 'head'" :section="line.section" :open="!!query.trim() || !folded.has(line.section.mark)" @fold="fold(line.section.mark)" />
        <TaskRow v-else :row="line.row" :words="words" :tab="tab" :selected="line.row.id === selected" @click="$emit('select', line.row.id)" />
      </template>
      <svg class="gap" :height="shown.below" aria-hidden="true" />
    </ul>
  </div>
</template>

<style scoped>
.search {
  display: flex;
  flex: none;
  align-items: center;
  gap: 8px;
  max-width: 320px;
  height: 28px;
  margin: 0 16px 8px;
  padding: 0 8px;
  border-radius: var(--radius);
  background: var(--panel);
  color: var(--text-dim);
}

.search:focus-within {
  outline: 2px solid var(--text-dim);
}

input {
  flex: 1;
  min-width: 0;
  border: 0;
  outline: 0;
  background: none;
  color: var(--text);
  font: inherit;
}

.scroller {
  flex: 1;
  min-height: 0;
  overflow: hidden auto;
  /* Строки выше не должны двигать прокрутку дважды: пустое место уже считает их. */
  overflow-anchor: none;
}

.gap {
  display: block;
  width: 1px;
}

.empty {
  padding: 16px;
  color: var(--text-dim);
}
</style>
