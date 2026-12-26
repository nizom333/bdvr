<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from 'vue'
import type { Check, Demand } from '../../../core'
import type { Words } from '../../../words'
import { useTell } from '../inspector/tell'
import Icon from '../Icon.vue'

/** Строка «Записать задачу»: похожая или уже сделанная показывается до записи. */
const props = defineProps<{ words: Words; check: (title: string) => Promise<Check>; tell: (what: Demand) => Promise<void> }>()
const emit = defineEmits<{ open: [id: string] }>()

const title = ref('')
const alike = ref<Check['alike']>(null)
const { busy, trouble, tell: run } = useTell(props.words)
/** Для какого названия уже спрошено и какое с ним сходство уже показано. */
let checked = ''
let warned = ''
let wait: ReturnType<typeof setTimeout> | undefined

async function look() {
  const asked = title.value.trim()
  if (!asked || asked === checked) return
  const found = await props.check(asked).catch(() => null)
  if (asked !== title.value.trim()) return
  checked = asked
  alike.value = found?.alike ?? null
}

watch(title, () => {
  alike.value = null
  checked = ''
  clearTimeout(wait)
  wait = setTimeout(look, 250)
})
onBeforeUnmount(() => clearTimeout(wait))

async function write() {
  const asked = title.value.trim()
  if (!asked || busy.value) return
  await look()
  // Первый Enter показывает похожую, второй записывает всё равно.
  if (alike.value && warned !== asked) return void (warned = asked)
  await run(() => props.tell({ do: 'new', title: asked }))
  if (!trouble.value) title.value = warned = ''
}
</script>

<template>
  <form class="write" @submit.prevent="write">
    <Icon name="plus" />
    <input v-model="title" type="text" :placeholder="words.table.write" :aria-label="words.table.writeLabel" @keydown.esc="title = ''" />
    <span class="hint">{{ words.table.enter }}</span>
  </form>
  <p v-if="alike" class="alike" role="status">
    {{ words.create.alike(alike.title, alike.done) }}
    <button type="button" @click="emit('open', alike.id)">{{ words.create.openAlike }}</button>
  </p>
  <p v-if="trouble" class="alike" role="alert">{{ trouble }}</p>
</template>

<style scoped>
.write {
  display: flex;
  flex: none;
  align-items: center;
  gap: 10px;
  height: 34px;
  margin: 8px 14px 0;
  padding: 0 12px 0 10px;
  border-radius: 9px;
  background: var(--panel);
  color: var(--text-dim);
}

.write:focus-within {
  outline: 2px solid var(--text-dim);
}

svg {
  flex: none;
  width: 14px;
  height: 14px;
}

input {
  flex: 1;
  min-width: 0;
  border: 0;
  outline: 0;
  background: none;
  color: var(--text);
  font: inherit;
  font-weight: 500;
}

input::placeholder {
  color: var(--text-dim);
}

.hint {
  font-size: var(--small);
  white-space: nowrap;
}

.alike {
  margin: 6px 16px 0;
  color: var(--you-text);
}

.alike button {
  border: 0;
  background: none;
  color: var(--text);
  font: inherit;
  font-weight: 600;
  text-decoration: underline;
}
</style>
