<script setup lang="ts">
import type { Words } from '../../../words'
import Icon from '../Icon.vue'

defineProps<{ words: Words }>()
defineEmits<{ turn: [by: number] }>()
</script>

<template>
  <p class="legend">
    <span><i class="agent"></i>{{ words.scheme.legend.agent }}</span>
    <span><i class="program"></i>{{ words.scheme.legend.program }}</span>
    <span><i class="you"></i>{{ words.scheme.legend.you }}</span>
  </p>
  <div class="controls">
    <span class="pair">
      <button type="button" :aria-label="words.scheme.left" @click="$emit('turn', -10)"><Icon name="left" /></button>
      <button type="button" :aria-label="words.scheme.right" @click="$emit('turn', 10)"><Icon name="right" /></button>
    </span>
    <p>{{ words.scheme.hint }}<br />{{ words.scheme.lower }}</p>
  </div>
</template>

<style scoped>
.legend,
.controls {
  position: absolute;
  z-index: 4001;
  display: flex;
  align-items: center;
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 15px;
}

.legend {
  top: 10px;
  right: 12px;
  gap: 13px;
}

.legend span {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

i {
  width: 8px;
  height: 8px;
  border-radius: 2.5px;
}

.agent {
  background: var(--agent);
}

.program {
  background: var(--program);
}

.you {
  background: var(--you);
}

.controls {
  bottom: 10px;
  left: 10px;
  gap: 8px;
  pointer-events: none;
}

.pair {
  display: flex;
  border-radius: var(--radius);
  background: var(--menu);
  box-shadow: var(--shadow-small);
  pointer-events: auto;
}

button {
  display: grid;
  place-items: center;
  width: 29px;
  height: 28px;
  border: 0;
  border-radius: var(--radius);
  background: none;
  color: var(--text-dim);
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
}

@media (max-width: 1100px) {
  .legend {
    display: none;
  }
}
</style>
