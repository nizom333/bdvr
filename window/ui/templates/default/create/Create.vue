<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, onUnmounted, useTemplateRef } from 'vue'
import type { Core, Demand, Keep, View } from '../../../core'
import { grow, shrink } from '../../../motion'
import type { Words } from '../../../words'
import Buttons, { type Button } from '../parts/Buttons.vue'
import Segments from '../parts/Segments.vue'
import Aside from './Aside.vue'
import { useDraft, type Kind } from './draft'
import Fields from './Fields.vue'

/** `from` — кнопка, из которой форма растёт и в которую уходит. */
const { core, words, view, path, from, start } = defineProps<{ core: Core; words: Words; view: View; path: string; from: DOMRect; start?: Kind }>()
const emit = defineEmits<{ close: []; open: [id: string]; act: [what: Demand]; search: [] }>()

const d = useDraft(core, path, () => words, start ?? 'task')
const page = useTemplateRef('page')

const kinds = computed(() => [
  { value: 'task', label: words.create.kinds.task, icon: 'todo' as const },
  { value: 'bug', label: words.create.kinds.bug, icon: 'bug' as const },
  { value: 'big', label: words.create.kinds.big, icon: 'big' as const },
])
const trail = computed<Button[]>(() => [
  { label: words.back, icon: 'chevron', turned: true, run: close },
  { label: words.forward, icon: 'chevron', disabled: true, run: () => {} },
])
const tools = computed<Button[]>(() => [
  ...(view.running && !view.land ? [{ label: view.paused ? words.resume : words.pause, icon: view.paused ? 'play' : 'pause', run: () => emit('act', { do: view.paused ? 'resume' : 'pause' }) } satisfies Button] : []),
  { label: words.find, icon: 'search', run: () => emit('search') },
])

const close = () => emit('close')
/** Уход: форму уже убирают из страницы, поэтому меряют до этого, а играют после. */
let away: (() => void) | undefined

async function write(keep: Keep) {
  if ((await d.write(keep)) !== undefined) close()
}

const key = (e: KeyboardEvent) => e.key === 'Escape' && !e.defaultPrevented && close()
onMounted(() => {
  // Без кнопки растить не из чего.
  if (from.width) grow(page.value!, from, 'window')
  page.value!.querySelector('input')?.focus()
  window.addEventListener('keydown', key)
})
onBeforeUnmount(() => {
  if (from.width) away = shrink(page.value!, from, 'window')
})
onUnmounted(() => {
  window.removeEventListener('keydown', key)
  away?.()
})
</script>

<template>
  <section ref="page" class="create" :aria-label="words.create.title">
    <header data-tauri-drag-region="deep">
      <Buttons :items="trail" />
      <div class="named">
        <h1>{{ words.create.title }}</h1>
        <p>{{ words.create.project(view.project) }}</p>
      </div>
      <Segments :value="d.kind" :options="kinds" :label="words.create.kind" @pick="(k) => (d.kind = k as Kind)" />
      <Buttons class="tools" :items="tools" />
    </header>
    <div class="body">
      <Fields :d="d" :words="words" @open="(id) => $emit('open', id)" />
      <Aside :d="d" :view="view" :words="words" @write="write" />
    </div>
  </section>
</template>

<style scoped>
.create {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
}

header {
  display: flex;
  flex: none;
  align-items: center;
  gap: 10px;
  height: 28px;
  margin: 12px 8px 0 14px;
}

.named {
  margin-right: 14px;
  white-space: nowrap;
}

h1 {
  font-size: 15px;
  font-weight: 600;
  line-height: 17px;
}

.named p {
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 14px;
}

.tools {
  margin-left: auto;
}

.body {
  display: flex;
  flex: 1;
  justify-content: space-between;
  align-items: flex-start;
  gap: 24px;
  min-height: 0;
  overflow-y: auto;
  padding: 16px 8px 16px 14px;
}
</style>
