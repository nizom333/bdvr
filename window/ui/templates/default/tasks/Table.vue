<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue'
import type { Check, Demand, View } from '../../../core'
import { slice } from '../../../visible'
import type { Words } from '../../../words'
import { arrange, FOLDED, lines, type By } from './arrange'
import Head from './Head.vue'
import { near, only, ranged, toggled, type Picked } from './pick'
import Row from './Row.vue'
import Write from './Write.vue'

const { view, words, by, selected, barred } = defineProps<{
  view: View
  words: Words
  by: By
  selected: string
  /** Снизу лежит полоса выбранных: последним строкам нужно место над ней. */
  barred?: boolean
  check: (title: string) => Promise<Check>
  tell: (what: Demand) => Promise<void>
}>()
const emit = defineEmits<{ select: [id: string]; open: [id: string] }>()
const query = defineModel<string>('query', { required: true })
/** Выбранные несколько; у одной задачи пусто, она — `selected`. */
const picked = defineModel<string[]>('picked', { required: true })

const folded = ref(new Set(FOLDED))
const scroller = useTemplateRef('scroller')
const scrolled = ref(0)
const height = ref(window.innerHeight)
let anchor = ''
let cursor = ''

const all = computed(() => lines(arrange(view, by, words), folded.value, query.value))
const ids = computed(() => [...new Set(all.value.flatMap((line) => (line.kind === 'row' ? [line.row.id] : [])))])
const marked = computed(() => new Set(picked.value.length ? picked.value : [selected]))
const heights = computed(() => all.value.map((line) => (line.kind === 'head' ? 38 : 28)))
const shown = computed(() => {
  const { from, to, above, below } = slice(heights.value, scrolled.value, height.value)
  // Пустое место вместо ненарисованных строк: высота атрибутом, без строчных стилей.
  return { above, below, part: all.value.slice(from, to).map((line, i) => ({ line, at: from + i })) }
})
/** Соседние выбранные строки сливаются в один блок. */
const joins = (at: number) => {
  const line = all.value[at]
  return line?.kind === 'row' && marked.value.has(line.row.id)
}
const empty = computed(() => (all.value.length ? '' : view.reading ? words.reading : query.value.trim() ? words.nothingFound : words.noTasks))

function fold(key: string) {
  const next = new Set(folded.value)
  if (!next.delete(key)) next.add(key)
  folded.value = next
}

/** Что сейчас выбрано: якорь и курсор помнят, пока выбор не сменили не отсюда. */
function now(): Picked {
  const chosen = picked.value.length ? picked.value : selected ? [selected] : []
  return { chosen, anchor: chosen.includes(anchor) ? anchor : selected, cursor: chosen.includes(cursor) ? cursor : selected }
}

function take(next: Picked) {
  ;({ anchor, cursor } = next)
  picked.value = next.chosen.length > 1 ? next.chosen : []
  if (next.chosen.length === 1) emit('select', next.chosen[0]!)
}

function click(id: string, e: MouseEvent) {
  if (e.metaKey || e.ctrlKey) return take(toggled(now(), id))
  take(e.shiftKey ? ranged(now(), id, ids.value) : only(id))
}

async function follow(id: string) {
  await nextTick()
  const at = all.value.findIndex((line) => line.kind === 'row' && line.row.id === id)
  const box = scroller.value
  if (at < 0 || !box) return
  const top = heights.value.slice(0, at).reduce((sum, h) => sum + h, 0)
  box.scrollTop = Math.max(Math.min(box.scrollTop, top), top + 28 - (box.clientHeight || height.value))
  scrolled.value = box.scrollTop
}

function key(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    query.value = ''
    if (picked.value.length) take(only(now().cursor))
    return
  }
  const target = e.target as HTMLElement
  // В полях стрелки и ⌘A — про текст.
  if (target instanceof HTMLTextAreaElement || target instanceof HTMLInputElement || e.altKey) return
  if ((e.metaKey || e.ctrlKey) && e.code === 'KeyA') {
    e.preventDefault()
    return take({ chosen: ids.value, anchor: ids.value[0] ?? '', cursor: ids.value[0] ?? '' })
  }
  if (e.metaKey || e.ctrlKey) return
  if (e.key === 'Enter' && !(target instanceof HTMLButtonElement) && now().cursor) return emit('open', now().cursor)
  if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return
  e.preventDefault()
  const next = near(ids.value, now().cursor, e.key === 'ArrowDown' ? 1 : -1)
  if (!next) return
  take(e.shiftKey ? ranged(now(), next, ids.value) : only(next))
  follow(next)
}

// Выбрали не из таблицы — прежний набор больше не показывают.
watch(
  () => selected,
  (id) => picked.value.length && !picked.value.includes(id) && (picked.value = []),
)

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
  <div class="cells names">
    <span></span>
    <span>{{ words.number }}</span>
    <span>{{ words.task }}</span>
    <span class="clip">{{ words.saidNow }}</span>
    <span>{{ words.table.path }}</span>
    <span class="clip">{{ words.mode }}</span>
    <span class="clip">{{ words.level }}</span>
  </div>
  <Write :words="words" :check="check" :tell="tell" @open="emit('open', $event)" />
  <div ref="scroller" class="scroller" :class="{ barred }" @scroll="scrolled = ($event.target as HTMLElement).scrollTop">
    <p v-if="empty" class="empty">{{ empty }}</p>
    <ul v-else role="listbox" aria-multiselectable="true" :aria-label="words.tasks">
      <svg class="gap" :height="shown.above" aria-hidden="true" />
      <template v-for="{ line, at } in shown.part" :key="line.kind === 'row' ? line.key : line.part.key">
        <Head v-if="line.kind === 'head'" :part="line.part" :open="line.open" @fold="fold(line.part.key)" />
        <Row
          v-else
          :row="line.row"
          :words="words"
          :selected="marked.has(line.row.id)"
          :class="{ under: joins(at - 1), over: joins(at + 1) }"
          @mousedown.shift.prevent
          @click="click(line.row.id, $event)"
        />
      </template>
      <svg class="gap" :height="shown.below" aria-hidden="true" />
    </ul>
  </div>
</template>

<style src="./columns.css"></style>

<style scoped>
.names {
  flex: none;
  height: 28px;
  margin-top: 12px;
  border-bottom: 1px solid var(--line);
  color: var(--text-dim);
  font-size: var(--small);
  font-weight: 500;
}

.clip {
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
}

.scroller {
  flex: 1;
  min-height: 0;
  padding: 0 14px;
  overflow: hidden auto;
  /* Строки выше не должны двигать прокрутку дважды: пустое место уже считает их. */
  overflow-anchor: none;
}

.scroller .cells {
  margin: 0;
}

.under[aria-selected='true'] {
  border-top-left-radius: 0;
  border-top-right-radius: 0;
}

.over[aria-selected='true'] {
  border-bottom-left-radius: 0;
  border-bottom-right-radius: 0;
}

.scroller.barred {
  padding-bottom: 72px;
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
