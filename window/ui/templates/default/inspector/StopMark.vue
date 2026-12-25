<script setup lang="ts">
import type { Words } from '../../../words'

/** Остановка перед шагом: `pressed` — кнопка, что её ставит и снимает; без него очередь встанет там сама. */
const { pressed = undefined, words } = defineProps<{ words: Words; pressed?: boolean; disabled?: boolean }>()
defineEmits<{ toggle: [] }>()
</script>

<template>
  <component :is="pressed === undefined ? 'span' : 'button'" class="stop" :class="{ held: pressed === undefined }" :type="pressed === undefined ? undefined : 'button'" :aria-pressed="pressed" :disabled="disabled" @click="pressed !== undefined && $emit('toggle')">
    {{ words.stopMark }}<i aria-hidden="true"></i>
  </component>
</template>

<style scoped>
.stop {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 2px 4px;
  border: 0;
  background: none;
  color: var(--text-dim);
  font: inherit;
  font-size: 12px;
}

i {
  width: 4px;
  height: 14px;
  border-radius: 2px;
  background: var(--track);
}

.stop[aria-pressed='true'] {
  color: var(--text);
  font-weight: 600;
}

.stop[aria-pressed='true'] i,
.held i {
  background: var(--you);
}

.stop:focus-visible {
  outline: 2px solid var(--text-dim);
}
</style>
