<script setup lang="ts">
import type { Words } from '../../words'

/** `step` — номер нынешнего шага; 4 — пройдены все, `null` — очередь задачу не брала. */
defineProps<{ step: number | null; tone: 'you' | 'agent' | 'program' | 'idle'; words: Words }>()
</script>

<template>
  <span v-for="(name, i) in words.steps" :key="name" class="cell" :class="{ past: i < (step ?? 0), now: i === step }" :title="name">
    <span class="dot" :class="i === step ? tone : ''"></span>
  </span>
</template>

<style scoped>
.cell {
  position: relative;
  display: grid;
  place-items: center;
  align-self: stretch;
}

/* Линия пути: заходит в промежутки между столбцами. */
.cell::before {
  content: '';
  position: absolute;
  inset: 50% -4px auto;
  border-top: 2px dotted var(--text-dim);
  opacity: 0.4;
}

.past::before {
  border-top-style: solid;
  opacity: 1;
}

.dot {
  position: relative;
  width: 8px;
  height: 8px;
  border: 2px solid var(--text-dim);
  border-radius: 50%;
  background: var(--page);
}

.past .dot {
  border-color: var(--text);
  background: var(--text);
}

.now .dot {
  width: 16px;
  height: 16px;
  border: 0;
  border-radius: 4px;
}

.you {
  background: var(--you);
}

.agent {
  background: var(--agent);
}

.program {
  background: var(--program);
}

.idle {
  background: var(--text-dim);
}
</style>
