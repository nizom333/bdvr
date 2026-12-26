<script setup lang="ts">
import type { ReviewFile } from '../../../core'
import { press } from '../../../motion'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { nameOf, rangeOf, reasonOf } from './review'

/** Места «прочитайте сами» на карточке остановки: по нажатию открывается лист на этом файле. */
defineProps<{ places: ReviewFile[]; words: Words }>()
const emit = defineEmits<{ open: [file: string, from: DOMRect] }>()
const open = (file: string, e: MouseEvent) => emit('open', file, (e.currentTarget as HTMLElement).getBoundingClientRect())
</script>

<template>
  <ul>
    <li v-for="file in places" :key="file.path">
      <button type="button" @pointerdown="press" @click="open(file.path, $event)">
        <Icon :name="file.read ? 'done' : 'eye'" />
        <span class="name">{{ nameOf(file.path) }}</span>
        <span class="range">{{ rangeOf(file) }}</span>
        <span class="why">{{ file.read ? words.read.done : reasonOf(words, file) }}</span>
      </button>
    </li>
  </ul>
</template>

<style scoped>
ul {
  max-height: 196px;
  overflow: auto;
  border-radius: 10px;
  background: var(--page);
  color: var(--text);
}

li + li {
  border-top: 1px solid var(--line);
}

button {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: center;
  column-gap: 8px;
  width: 100%;
  padding: 7px 10px;
  border: 0;
  background: none;
  color: inherit;
  font: inherit;
  text-align: left;
}

.name {
  overflow: hidden;
  font-family: var(--mono);
  font-size: 12px;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.range,
.why {
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 15px;
}

.why {
  grid-column: 2 / -1;
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
  outline-offset: -2px;
}
</style>
