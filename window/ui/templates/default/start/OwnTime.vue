<script setup lang="ts">
import { computed } from 'vue'
import type { Words } from '../../../words'
import { night, own, tomorrow } from './times'

/** Срок, которого нет среди готовых. */
const { words, now } = defineProps<{ words: Words; now: number }>()
const at = defineModel<string | null>('at', { required: true })

const typed = computed(() => {
  if (!at.value || [night(now), tomorrow(now)].some((ready) => Date.parse(ready) === Date.parse(at.value!))) return ''
  return new Date(at.value).toTimeString().slice(0, 5)
})
function type(e: Event) {
  const value = (e.target as HTMLInputElement).value
  if (value) at.value = own(now, value)
}
</script>

<template>
  <label class="own" :class="{ on: typed }">
    <span>{{ words.start.own }}</span>
    <input type="time" :value="typed" @change="type" />
  </label>
</template>

<style scoped>
.own {
  display: flex;
  flex-direction: column;
  gap: 4px;
  margin-left: 12px;
  color: var(--text-dim);
  font-size: var(--small);
}

input {
  height: 28px;
  padding: 0 8px;
  border: 0;
  border-radius: 9px;
  background: var(--panel-strong);
  color: var(--text-dim);
  font: inherit;
  font-size: 13px;
}

.on input {
  background: var(--raised);
  box-shadow: var(--shadow-small);
  color: var(--text);
}
</style>
