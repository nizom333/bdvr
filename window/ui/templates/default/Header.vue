<script setup lang="ts">
import { computed, useTemplateRef } from 'vue'
import type { Demand, View } from '../../core'
import type { Words } from '../../words'
import type { Tab } from './Nav.vue'
import Icon from './Icon.vue'
import Buttons, { type Button } from './parts/Buttons.vue'
import Segments from './parts/Segments.vue'
import { clock } from './queue/clock'
import type { By } from './tasks/arrange'

/** `named` — название и подпись экрана «Начать» вместо своих. */
const { view, words, tab, back, forward, inspector, named } = defineProps<{ view: View; words: Words; tab: Tab; back: boolean; forward: boolean; inspector: boolean | null; named?: { title: string; state: string } }>()
const emit = defineEmits<{ act: [what: Demand]; back: []; forward: []; search: []; inspect: []; waiting: [] }>()
const query = defineModel<string>('query', { required: true })
const by = defineModel<By>('by', { required: true })
const kanban = defineModel<boolean>('kanban', { required: true })
const layouts = computed<Button[]>(() => [
  { label: words.board.table, icon: 'rows', pressed: !kanban.value, run: () => (kanban.value = false) },
  { label: words.board.kanban, icon: 'board', pressed: kanban.value, run: () => (kanban.value = true) },
])
const field = useTemplateRef('field')
defineExpose({ find: () => field.value?.focus() })
const arranged = computed(() => [
  { value: 'state', label: words.table.states },
  { value: 'epic', label: words.table.epics },
  { value: 'group', label: words.table.groups },
])

function arrangeBy(value: string) {
  by.value = value as By
  if (value !== 'state') kanban.value = false
}

const title = computed(() => {
  if (named) return named.title
  if (tab === 'tasks') return words.tasks
  return view.progress ? (view.progress.title ?? words.wholeQueue) : words.queue
})
const waits = computed(() => (!named && tab === 'queue' && view.begins?.at ? words.start.begins(clock(view.begins.at, words)) : ''))
const state = computed(() => {
  if (named) return named.state
  if (view.reading) return words.reading
  if (tab === 'tasks') return view.project
  const parts = view.progress?.parts
  if (!parts) return view.running ? '' : words.noQueue
  const done = words.done(parts[0], parts.reduce((sum, n) => sum + n, 0))
  return view.running ? done : `${done} · ${words.stopped}`
})

const calls = computed(() => [
  { value: 'trouble', label: words.calls.trouble, bars: 0 },
  { value: 'important', label: words.calls.important, bars: 1 },
  { value: 'always', label: words.calls.always, bars: 3 },
])
const called = computed(() => (view.always ? 'always' : view.accept ? 'trouble' : 'important'))
function call(value: string) {
  if (value !== called.value) emit('act', { do: 'call', accept: value === 'trouble', always: value === 'always' })
}

const trail = computed<Button[]>(() => [
  { label: words.back, icon: 'chevron', turned: true, disabled: !back, run: () => emit('back') },
  { label: words.forward, icon: 'chevron', disabled: !forward, run: () => emit('forward') },
])
const tools = computed(() => {
  const pause: Button = { label: view.paused ? words.resume : words.pause, icon: view.paused ? 'play' : 'pause', run: () => emit('act', { do: view.paused ? 'resume' : 'pause' }) }
  const rest: Button[] = [
    { label: words.find, icon: 'search', run: () => emit('search') },
    // Пока открыта сессия, инспектора нет и кнопки к нему тоже.
    ...(inspector === null ? [] : [{ label: words.inspector, icon: 'panel' as const, pressed: inspector, run: () => emit('inspect') }]),
  ]
  // Паузу ставят только идущей очереди. Готовое, что ждёт «Влить», продолжают только этой кнопкой.
  return view.running && !view.land ? [pause, ...rest] : rest
})
</script>

<template>
  <header data-tauri-drag-region="deep">
    <Buttons :items="trail" />
    <div class="named">
      <h1>{{ title }}</h1>
      <button v-if="waits" type="button" class="waits" @click="emit('waiting')">{{ waits }}</button>
      <p v-else>{{ state }}</p>
    </div>
    <div v-if="!named && tab === 'queue' && view.progress" class="call">
      <span aria-hidden="true">{{ words.callMe }}</span>
      <Segments :value="called" :options="calls" :label="words.callMe" @pick="call" />
    </div>
    <template v-if="tab === 'tasks'">
      <Buttons :items="layouts" :aria-label="words.board.layout" />
      <!-- Доска раскладывает только по состояниям: эпики и группы открывают таблицу. -->
      <Segments :value="kanban ? 'state' : by" :options="arranged" :label="words.table.by" @pick="arrangeBy" />
      <label class="find">
        <Icon name="search" />
        <input ref="field" v-model="query" type="search" :placeholder="words.table.find" :aria-label="words.table.findLabel" @keydown.esc="query = ''" />
      </label>
    </template>
    <Buttons class="tools" :items="tools" />
  </header>
</template>

<style scoped>
.waits {
  padding: 0;
  border: 0;
  background: none;
  color: var(--you-text);
  font: inherit;
  font-size: var(--small);
}

header {
  display: flex;
  flex: none;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 10px;
  margin: 12px 14px 0;
}

/* Название берёт то, что осталось от кнопок: по своей длине оно унесло бы их на вторую строку. */
.named {
  flex: 1 1 0;
  min-width: 80px;
  /* Две строки выше кнопок ряда: выступают на 2 и 4 точки, а ряд остаётся в 28. */
  height: 34px;
  margin-block: -2px -4px;
  display: flex;
  flex-direction: column;
  justify-content: center;
}

h1,
p {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

h1 {
  font-size: 15px;
  font-weight: 600;
  line-height: 19px;
}

p {
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 15px;
}

.call {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-left: auto;
  color: var(--text-dim);
}

.tools {
  margin-left: auto;
}

.find {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 150px;
  height: 28px;
  padding: 0 10px;
  border-radius: var(--radius);
  background: var(--panel);
  color: var(--text-dim);
}

.find:focus-within {
  outline: 2px solid var(--text-dim);
}

.find svg {
  flex: none;
  width: 14px;
  height: 14px;
}

.find input {
  flex: 1;
  min-width: 0;
  border: 0;
  outline: 0;
  background: none;
  color: var(--text);
  font: inherit;
}
</style>
