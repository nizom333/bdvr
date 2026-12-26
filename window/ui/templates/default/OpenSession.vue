<script setup lang="ts">
import { inject } from 'vue'
import type { Words } from '../../words'
import Icon from './Icon.vue'
import { OpenSession } from './session/inject'

defineProps<{ issue: string; words: Words }>()
const open = inject(OpenSession, () => {}, true)
</script>

<template>
  <button type="button" :aria-label="words.openSession" @click="open(issue)">
    <Icon name="session" />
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
