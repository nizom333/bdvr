<script setup lang="ts">
import { computed } from 'vue'
import { minutes, type Land } from '../../../core'
import type { Words } from '../../../words'
import { now } from '../now'
import Tile from '../parts/Tile.vue'

/** Строка в «Сейчас»: эпик или группа ждут «Влить». */
const props = defineProps<{ land: Land; words: Words; selected: boolean }>()
defineEmits<{ select: [] }>()
const said = computed(() => {
  const waits = props.land.since && props.words.minutes(minutes({ secs: 0, since: props.land.since }, now.value))
  return [props.words.read.landIn(props.land.base), waits].filter(Boolean).join(', ')
})
</script>

<template>
  <button type="button" :class="{ selected }" :aria-current="selected || undefined" :aria-label="`${land.title}, ${said}`" @click="$emit('select')">
    <Tile tone="you" name="stop" />
    <span class="text">
      <span class="title">{{ land.title }}</span>
      <span class="said">{{ said }}</span>
    </span>
  </button>
</template>

<style scoped>
button {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  min-height: 45px;
  padding: 4px 9px;
  border: 0;
  border-radius: 9px;
  background: none;
  color: inherit;
  font: inherit;
  text-align: left;
}

.selected {
  background: var(--select);
}

.text {
  display: grid;
  min-width: 0;
}

.title,
.said {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.title {
  font-weight: 500;
}

.said {
  color: var(--you-text);
  font-size: var(--small);
  font-weight: 500;
  line-height: 15px;
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
  outline-offset: -2px;
}

.compact button {
  justify-content: center;
  padding: 0;
}

.compact .text {
  display: none;
}
</style>
