<script setup lang="ts">
import { press } from '../../../motion'

defineProps<{ kind?: 'black' | 'gray' | 'clear' | 'agent'; small?: boolean; disabled?: boolean }>()
</script>

<template>
  <button type="button" :class="[kind ?? 'gray', { small }]" :disabled="disabled" @pointerdown="press"><slot /></button>
</template>

<style scoped>
button {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 28px;
  padding: 4px 9px;
  border: 0;
  border-radius: var(--radius);
  color: var(--text);
  font: inherit;
  font-size: 12.5px;
  font-weight: 500;
}

.small {
  min-height: 24px;
  padding: 2px 10px;
  border-radius: 7px;
  font-size: 13px;
}

.gray {
  background: var(--panel-strong);
}

.black {
  background: var(--program);
  color: var(--program-on);
}

.agent {
  background: var(--agent);
  color: var(--agent-on);
}

.clear {
  background: none;
}

.clear:hover {
  background: var(--wash);
}

button:disabled {
  opacity: 0.42;
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
  outline-offset: 2px;
}
</style>
