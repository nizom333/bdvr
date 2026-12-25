<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref, useTemplateRef } from 'vue'
import type { Words } from '../../words'
import Icon from './Icon.vue'

/** `quiet` — вторая такая кнопка, под колонкой доски: записывает строкой, а клавиша и форма — за первой. */
const { words, mac, add, quiet } = defineProps<{
  words: Words
  mac: boolean
  quiet?: boolean
  /** `false` — не записано: набранное остаётся. */
  add?: (title: string) => Promise<boolean>
}>()
/** `create` — открыть форму, из которой она растёт. */
const emit = defineEmits<{ open: []; create: [from: DOMRect] }>()
const button = useTemplateRef('button')
const writing = ref(false)
const title = ref('')
const busy = ref(false)
const field = useTemplateRef('field')

async function open() {
  emit('open')
  if (!quiet) return emit('create', button.value!.getBoundingClientRect())
  writing.value = true
  await nextTick()
  field.value?.focus()
}

async function save() {
  if (busy.value || !title.value.trim()) return
  busy.value = true
  const saved = await add!(title.value)
  busy.value = false
  if (!saved) return
  title.value = ''
  writing.value = false
}

function key(e: KeyboardEvent) {
  if (e.code !== 'KeyN' || !(mac ? e.metaKey : e.ctrlKey) || e.shiftKey || e.altKey) return
  e.preventDefault()
  open()
}

onMounted(() => quiet || window.addEventListener('keydown', key))
onUnmounted(() => window.removeEventListener('keydown', key))
</script>

<template>
  <div class="new" :class="{ quiet }">
    <input
      v-if="writing"
      ref="field"
      v-model="title"
      :placeholder="words.newTitle"
      :aria-label="words.newTask"
      @keydown.enter="save"
      @keydown.esc="writing = false"
      @blur="writing = !!title.trim()"
    />
    <button v-else ref="button" type="button" :aria-label="words.newTask" @click="open">
      <Icon name="plus" />
      <span>{{ quiet ? words.addTask : words.newTask }}</span>
      <kbd v-if="!quiet">{{ mac ? '⌘N' : 'Ctrl N' }}</kbd>
    </button>
  </div>
</template>

<style scoped>
.new {
  padding: 6px 8px 8px;
}

button,
input {
  width: 100%;
  height: 32px;
  border: 0;
  border-radius: 9px;
  font: inherit;
  font-weight: 600;
}

button {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 9px;
  background: var(--program);
  color: var(--program-on);
  transition: transform 120ms;
}

button:active {
  transform: scale(0.97);
}

button span {
  flex: 1;
  text-align: left;
}

button svg {
  width: 16px;
  height: 16px;
}

kbd {
  font: inherit;
  font-size: var(--small);
  font-weight: 400;
  opacity: 0.72;
}

input {
  padding: 0 10px;
  background: var(--raised);
  box-shadow: var(--shadow-small);
  color: var(--text);
  font-weight: 400;
}

.quiet {
  padding: 0;
}

.quiet button {
  justify-content: center;
  background: none;
  color: var(--text-dim);
  font-weight: 500;
}

.quiet button span {
  flex: none;
}

.quiet button svg {
  width: 14px;
  height: 14px;
}

.compact button {
  justify-content: center;
  padding: 0;
}

.compact span,
.compact kbd {
  display: none;
}
</style>
