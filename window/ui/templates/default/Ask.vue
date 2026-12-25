<script setup lang="ts">
import { ref } from 'vue'
import type { Ask } from '../../core'
import { refused, type Words } from '../../words'
import Button from './parts/Button.vue'

const props = defineProps<{ ask: Ask; words: Words; send: (text: string) => Promise<void> }>()
const own = ref('')
const busy = ref(false)
const trouble = ref('')

async function answer(text: string) {
  if (!text.trim() || busy.value) return
  busy.value = true
  trouble.value = ''
  try {
    await props.send(text.trim())
  } catch (e) {
    trouble.value = refused(props.words, e)
    busy.value = false
  }
}

function enter(e: KeyboardEvent) {
  // Enter, что заканчивает набор иероглифа, не отправляет; с Shift — новая строка.
  if (e.isComposing || e.shiftKey) return
  e.preventDefault()
  answer(own.value)
}
</script>

<template>
  <ul v-if="ask.options.length">
    <li v-for="(option, i) in ask.options" :key="option">
      <button type="button" :disabled="busy || !ask.answers" @click="answer(option)">
        <span>{{ option }}</span>
        <span class="number">{{ i + 1 }}</span>
      </button>
    </li>
  </ul>
  <form v-if="ask.answers" @submit.prevent="answer(own)">
    <textarea v-model="own" rows="2" :placeholder="words.ownWords" :aria-label="words.ownWords" @keydown.enter="enter"></textarea>
    <Button kind="black" type="submit" :disabled="busy || !own.trim()" @click.prevent="answer(own)">{{ words.send }}</Button>
  </form>
  <p v-if="trouble" role="alert">{{ trouble }}</p>
</template>

<style scoped>
ul {
  display: grid;
  gap: 4px;
}

li button {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  width: 100%;
  padding: 8px 12px;
  border: 0;
  border-radius: var(--radius);
  background: var(--page);
  color: var(--text);
  font: inherit;
  font-weight: 600;
  text-align: left;
}

li button:disabled {
  opacity: 0.6;
}

.number {
  flex: none;
  color: var(--text-dim);
  font-weight: 400;
}

form {
  display: grid;
  justify-items: end;
  gap: 4px;
}

textarea {
  width: 100%;
  padding: 8px 12px;
  border: 0;
  border-radius: var(--radius);
  background: var(--page);
  color: var(--text);
  font: inherit;
  resize: none;
}

button:focus-visible,
textarea:focus-visible {
  outline: 2px solid var(--you-on);
}
</style>
