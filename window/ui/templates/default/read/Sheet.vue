<script setup lang="ts">
import { nextTick, onMounted, useTemplateRef } from 'vue'
import { grow, shrink } from '../../../motion'

/** Лист поверх окна: растёт из нажатого и уходит туда же. Из трёх кнопок окна работает одна. */
const props = defineProps<{ title: string; close: string; from: DOMRect }>()
const emit = defineEmits<{ close: [] }>()
const dialog = useTemplateRef('dialog')
const sheet = useTemplateRef('sheet')

function shut() {
  const after = shrink(sheet.value!, props.from, 'window')
  emit('close')
  nextTick(after)
}
defineExpose({ shut })

onMounted(() => {
  // В jsdom showModal нет.
  dialog.value!.showModal?.()
  grow(sheet.value!, props.from, 'window')
})
</script>

<template>
  <dialog ref="dialog" :aria-label="title" @cancel.prevent="shut" @keydown.esc.prevent="shut" @click.self="shut">
    <div ref="sheet" class="sheet" tabindex="-1" autofocus>
      <header>
        <span class="lights">
          <button type="button" class="shut" :aria-label="close" @click="shut"></button>
          <i aria-hidden="true"></i>
          <i aria-hidden="true"></i>
        </span>
        <h2>{{ title }}</h2>
        <slot name="action" />
      </header>
      <slot />
    </div>
  </dialog>
</template>

<style scoped>
dialog {
  width: 100vw;
  height: 100vh;
  max-width: none;
  max-height: none;
  margin: 0;
  padding: 0;
  border: 0;
  background: none;
  color: var(--text);
}

dialog[open] {
  display: grid;
  place-items: center;
}

/* Образец не затемняет окно: лист отделяет только тень. */
dialog::backdrop {
  background: none;
}

.sheet:focus-visible {
  outline: none;
}

.sheet {
  display: flex;
  flex-direction: column;
  width: min(960px, 100vw - 40px);
  height: min(660px, 100vh - 40px);
  overflow: hidden;
  border-radius: 13px;
  background: var(--page);
  box-shadow: var(--shadow);
}

header {
  display: flex;
  flex: none;
  align-items: center;
  gap: 14px;
  min-height: 44px;
  padding: 6px 10px 6px 14px;
  border-bottom: 1px solid var(--line);
}

.lights {
  display: flex;
  gap: 8px;
}

.lights > * {
  width: 12px;
  height: 12px;
  padding: 0;
  border: 0;
  border-radius: 50%;
  background: var(--track);
}

.lights .shut {
  background: #ff5f57;
}

h2 {
  flex: 1;
  overflow: hidden;
  margin: 0;
  font-size: 13px;
  line-height: 18px;
  white-space: nowrap;
  text-overflow: ellipsis;
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
  outline-offset: 1px;
}
</style>
