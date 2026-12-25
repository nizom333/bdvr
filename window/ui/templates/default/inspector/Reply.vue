<script setup lang="ts">
import { computed, ref } from 'vue'
import type { Ask } from '../../../core'
import { press } from '../../../motion'
import type { Words } from '../../../words'

/** Готовые варианты и поле своими словами. */
const props = defineProps<{ ask: Ask; words: Words; busy: boolean; answer: (text: string) => Promise<void> }>()
const own = ref('')
// Первая строка варианта — сам выбор, остальное — чем он обернётся.
const options = computed(() =>
  props.ask.options.map((text) => {
    const [name = '', ...rest] = text.split('\n')
    return { text, name, about: rest.join(' ') }
  }),
)

function send() {
  if (own.value.trim()) props.answer(own.value.trim())
}

function enter(e: KeyboardEvent) {
  // Enter, что заканчивает набор иероглифа, не отправляет; с Shift — новая строка.
  if (e.isComposing || e.shiftKey) return
  e.preventDefault()
  send()
}
</script>

<template>
  <ul v-if="options.length">
    <li v-for="(option, i) in options" :key="option.text">
      <button type="button" class="option" :disabled="busy || !ask.answers" @pointerdown="press" @click="answer(option.text)">
        <span class="name">{{ option.name }}</span>
        <span class="number" aria-hidden="true">{{ i + 1 }}</span>
        <span v-if="option.about" class="about">{{ option.about }}</span>
      </button>
    </li>
  </ul>
  <form v-if="ask.answers" @submit.prevent="send">
    <textarea
      v-model="own"
      rows="1"
      :placeholder="ask.kind === 'held' ? words.remark : words.ownWords"
      :aria-label="ask.kind === 'held' ? words.remark : words.ownWords"
      @keydown.enter="enter"
    ></textarea>
    <button type="submit" class="send" :disabled="busy || !own.trim()" @pointerdown="press">{{ busy ? words.sending : words.send }}</button>
  </form>
</template>

<style scoped>
ul {
  display: grid;
  gap: 4px;
}

.option {
  display: grid;
  grid-template-columns: 1fr auto;
  column-gap: 8px;
  width: 100%;
  padding: 10px 12px;
  border: 0;
  border-radius: 10px;
  background: var(--page);
  color: var(--text);
  font: inherit;
  text-align: left;
}

.name {
  font-weight: 600;
}

.number {
  color: var(--text-dim);
  font-size: var(--small);
}

.about {
  grid-column: 1 / -1;
  color: var(--text-dim);
  line-height: 17px;
}

form {
  display: flex;
  align-items: flex-end;
  gap: 4px;
  padding: 6px 6px 6px 12px;
  border-radius: 10px;
  background: var(--page);
}

textarea {
  flex: 1;
  min-width: 0;
  max-height: 96px;
  padding: 3px 0;
  border: 0;
  background: none;
  color: var(--text);
  font: inherit;
  resize: none;
  field-sizing: content;
}

.send {
  flex: none;
  height: 24px;
  padding: 0 10px;
  border: 0;
  border-radius: 7px;
  background: var(--program);
  color: var(--program-on);
  font: inherit;
  font-size: 12px;
  font-weight: 500;
}

button:disabled {
  opacity: 0.42;
}

button:focus-visible,
form:focus-within {
  outline: 2px solid var(--you-on);
}
</style>
