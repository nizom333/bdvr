<script setup lang="ts">
import { minutes, type Row } from '../../../core'
import type { Words } from '../../../words'
import { useNow } from '../now'
import Tile from '../parts/Tile.vue'
import { clock } from '../queue/clock'
import { sign } from '../sign'

/** Задачи очереди рядом с терминалом: нажатая показывает свою сессию. */
const { rows, words } = defineProps<{ rows: Row[]; words: Words; selected: string }>()
defineEmits<{ select: [id: string] }>()
const now = useNow()

function said(row: Row) {
  const at = row.step === 4 ? row.steps[3]?.to : null
  if (!at) return row.words
  return words.list.merged(clock(at, words), words.minutes(row.steps.slice(0, 4).reduce((sum, s) => sum + minutes(s.time, now.value), 0)))
}
</script>

<template>
  <ul>
    <li v-for="row in rows" :key="row.id">
      <button type="button" :class="row.mark" :aria-current="row.id === selected" @click="$emit('select', row.id)">
        <Tile :name="sign(row).icon" :tone="sign(row).tone" />
        <span>
          <strong>{{ row.number }} {{ row.title }}</strong>
          <small>{{ said(row) }}</small>
        </span>
      </button>
    </li>
  </ul>
</template>

<style scoped>
ul {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 1px;
  min-height: 60px;
  overflow: auto;
  padding-top: 2px;
}

button {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  min-height: 46px;
  padding: 4px 8px;
  border: 0;
  border-radius: 9px;
  background: none;
  color: inherit;
  font: inherit;
  text-align: left;
}

button:hover {
  background: var(--wash);
}

button[aria-current='true'] {
  background: var(--program);
  color: var(--program-on);
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
  outline-offset: -2px;
}

button > span:last-child {
  display: grid;
  min-width: 0;
}

strong,
small {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

strong {
  font-weight: 500;
  line-height: 17px;
}

small {
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 15px;
}

[aria-current='true'] small {
  color: inherit;
}

button :deep(.idle) {
  box-shadow: inset 0 0 0 1.5px currentcolor;
}

.waits,
.ready,
.own,
.later {
  color: var(--text-dim);
}
</style>
