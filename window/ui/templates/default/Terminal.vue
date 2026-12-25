<script setup lang="ts">
import { ref } from 'vue'
import type { Words } from '../../words'
import Icon from './Icon.vue'

/** Терминал окно не открывает: кладёт команду сессии в буфер. */
const { session, words, copy } = defineProps<{ session: string; words: Words; copy: (session: string) => Promise<boolean> }>()

const copied = ref(false)
async function take() {
  if (!(await copy(session))) return
  copied.value = true
  setTimeout(() => (copied.value = false), 2000)
}
</script>

<template>
  <button type="button" :aria-label="copied ? words.copied : words.terminal" @click="take">
    <Icon :name="copied ? 'done' : 'session'" />
  </button>
</template>

<style scoped>
button {
  display: grid;
  place-items: center;
  flex: none;
  width: 26px;
  height: 26px;
  margin-right: 5px;
  padding: 0;
  border: 0;
  border-radius: 7px;
  background: none;
  color: var(--text-dim);
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
  outline-offset: -2px;
}

svg {
  width: 15px;
  height: 15px;
}

.compact button {
  display: none;
}
</style>
