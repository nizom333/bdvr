<script setup lang="ts">
import type { ReviewFile } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { nameOf, reasonOf } from './review'

/** Файлы листа: сначала те, что читать самому. */
defineProps<{ places: ReviewFile[]; others: ReviewFile[]; current?: string; words: Words }>()
const emit = defineEmits<{ pick: [path: string] }>()
</script>

<template>
  <nav>
    <template v-if="places.length">
      <h3 class="yours"><Icon name="eye" />{{ words.read.yourself }}</h3>
      <button v-for="f in places" :key="f.path" type="button" class="place" :aria-current="f.path === current || undefined" @click="emit('pick', f.path)">
        <span class="name">{{ nameOf(f.path) }}<Icon v-if="f.read" name="done" /></span>
        <span class="why">{{ reasonOf(words, f) }}</span>
      </button>
    </template>
    <template v-if="others.length">
      <h3><Icon name="shield" />{{ words.read.checked }}</h3>
      <button v-for="f in others" :key="f.path" type="button" class="other" :aria-current="f.path === current || undefined" @click="emit('pick', f.path)">
        <span class="name">{{ nameOf(f.path) }}</span>
        <span class="count">+{{ f.added }} −{{ f.removed }}</span>
      </button>
    </template>
  </nav>
</template>

<style scoped>
nav {
  display: flex;
  flex: none;
  flex-direction: column;
  gap: 1px;
  width: 236px;
  padding: 9px 8px;
  overflow: auto;
  background: var(--panel);
}

h3 {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  padding: 0 9px 3px;
  color: var(--text-dim);
  font-size: var(--small);
  font-weight: 600;
  line-height: 18px;
}

h3:not(:first-child) {
  margin-top: 14px;
}

h3.yours {
  color: var(--you-text);
}

h3 svg {
  width: 14px;
  height: 14px;
}

nav button {
  flex: none;
  border: 0;
  border-radius: 7px;
  background: none;
  color: inherit;
  font: inherit;
  text-align: left;
}

nav button[aria-current] {
  background: var(--program);
  color: var(--program-on);
}

.place {
  display: grid;
  gap: 1px;
  padding: 6px 9px 8px;
}

.place .name {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  font-weight: 500;
}

.why {
  font-size: var(--small);
  line-height: 15px;
  opacity: 0.8;
}

.other {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  min-height: 30px;
  align-items: center;
  padding: 0 9px;
}

.name {
  overflow-wrap: anywhere;
}

.count {
  flex: none;
  color: var(--text-dim);
}

.other[aria-current] .count {
  color: inherit;
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
  outline-offset: -2px;
}
</style>
