<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef } from 'vue'
import type { Core, Demand, View } from '../../../core'
import { matching, visible } from '../../../visible'
import type { Words } from '../../../words'
import Menu from '../parts/Menu.vue'
import ColumnHeads from './ColumnHeads.vue'
import EpicColumn from './EpicColumn.vue'
import { useListKeys } from './keys'
import ListRow from './ListRow.vue'
import ListSearch from './ListSearch.vue'
import { useRowMenu } from './menu'

/** Высота строки с промежутком — как в стилях ListRow. */
const PITCH = 53

const { view, words, selected, system } = defineProps<{ view: View; words: Words; selected: string; system: Core['system'] }>()
const emit = defineEmits<{ select: [id: string]; open: [id: string]; act: [what: Demand]; copy: [session: string] }>()

const scroller = useTemplateRef('scroller')
const field = useTemplateRef('field')
const scrolled = ref(0)
const height = ref(window.innerHeight)
const query = ref('')
const searching = ref(false)

const rows = computed(() => matching(view.queue, query.value))
const lastDone = computed(() => rows.value.findLastIndex((r) => r.step === 4))
const shown = computed(() => {
  const [from, to] = visible(rows.value.length, scrolled.value, height.value, PITCH)
  // Пустое место вместо ненарисованных строк: высота атрибутом, без строчных стилей.
  return { from, part: rows.value.slice(from, to), above: from * PITCH, below: (rows.value.length - to) * PITCH }
})
const empty = computed(() => {
  if (rows.value.length) return ''
  if (view.reading) return words.reading
  if (query.value.trim()) return words.nothingFound
  return view.progress ? words.emptyQueue : words.noQueue
})

const { target, items, pick, session } = useRowMenu(
  () => words,
  () => system,
  (what) => emit('act', what),
  (id) => emit('copy', id),
)

useListKeys(
  () => ({ rows: rows.value, selected, scroller: scroller.value, height: height.value, pitch: PITCH }),
  (id, top) => {
    emit('select', id)
    scrolled.value = top
  },
  (id) => emit('open', id),
  () => ([query.value, searching.value] = ['', false]),
)

async function find() {
  searching.value = true
  await nextTick()
  field.value?.focus()
}
defineExpose({ find })
const measure = () => (height.value = scroller.value?.clientHeight || window.innerHeight)
onMounted(() => {
  window.addEventListener('resize', measure)
  measure()
})
onBeforeUnmount(() => window.removeEventListener('resize', measure))
</script>

<template>
  <div class="list">
    <ListSearch v-if="searching" ref="field" v-model="query" :words="words" />
    <div class="table">
      <div class="tasks">
        <ColumnHeads :words="words" />
        <div ref="scroller" class="scroller" @scroll="scrolled = ($event.target as HTMLElement).scrollTop">
          <p v-if="empty" class="empty">{{ empty }}</p>
          <Menu v-else :items="items" :label="target?.title ?? ''" @pick="pick">
            <div role="listbox" tabindex="0" :aria-label="words.list.label" :aria-activedescendant="selected" @contextmenu.capture="target = rows.find((r) => r.id === selected)">
              <svg class="gap" :height="shown.above" aria-hidden="true" />
              <ListRow
                v-for="(row, i) in shown.part"
                :key="row.id"
                :row="row"
                :view="view"
                :words="words"
                :selected="row.id === selected"
                :first="shown.from + i === 0"
                :last="shown.from + i === rows.length - 1"
                :spine="lastDone - shown.from - i"
                @click="$emit('select', row.id)"
                @contextmenu="target = row"
                @session="session(row)"
              />
              <svg class="gap" :height="shown.below" aria-hidden="true" />
            </div>
          </Menu>
        </div>
      </div>
      <EpicColumn :view="view" :words="words" />
    </div>
  </div>
</template>

<style scoped src="./columns.css"></style>

<style scoped>
.list {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  padding: 0 19px 8px 9px;
  container-type: inline-size;
}

.tasks {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
}

.columns {
  display: grid;
  grid-template-columns: var(--columns);
  gap: 3px;
  margin: 7px 9px 0 0;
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
  padding: 16px 12px;
  color: var(--text-dim);
}
</style>
