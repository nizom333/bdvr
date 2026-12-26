<script setup lang="ts">
import { computed } from 'vue'
import type { Ahead, Now } from '../../core'
import type { Words } from '../../words'
import { vRing } from '../../motion'
import { now } from './now'
import Bar from './parts/Bar.vue'
import Tile from './parts/Tile.vue'
import { progress } from './progress'
import { sign } from './sign'
import OpenSession from './OpenSession.vue'

const { task, words, number, ahead, mine } = defineProps<{
  task: Now
  words: Words
  number: string
  /** «Делаю сам»: есть только у задачи, код которой пишет человек. */
  mine?: object | null
  /** Шаг прогноза, в котором задача идёт сейчас. */
  ahead?: Ahead
  selected: boolean
}>()
defineEmits<{ select: [] }>()

const look = computed(() => sign({ ...task, mine }))
const busy = computed(() => task.mark === 'works')
const at = computed(() => progress(task, ahead, words, now.value))
</script>

<template>
  <li :class="[look.tone, { selected, withTerminal: task.session }]">
    <button type="button" class="row" :aria-current="selected || undefined" :aria-label="`${number} ${task.title}, ${at.said}`" @click="$emit('select')">
      <span class="tile">
        <Tile :tone="look.tone" :name="look.icon" :number="number" />
        <i v-if="busy" v-ring class="ring" aria-hidden="true"></i>
      </span>
      <span class="text">
        <span class="title"><b>{{ number }}</b> {{ task.title }}</span>
        <span class="said">{{ at.said }}</span>
        <Bar v-if="at.bar" :parts="at.bar" />
      </span>
    </button>
    <OpenSession v-if="task.session" :issue="task.id" :words="words" />
  </li>
</template>

<style scoped>
li {
  display: flex;
  align-items: center;
  border-radius: 9px;
}

.selected {
  background: var(--select);
}

button {
  border: 0;
  background: none;
  color: inherit;
  font: inherit;
  text-align: left;
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
  outline-offset: -2px;
}

.row {
  display: flex;
  flex: 1;
  align-items: center;
  gap: 10px;
  min-width: 0;
  min-height: 45px;
  padding: 4px 9px;
}

.tile {
  position: relative;
  display: flex;
  flex: none;
}

.ring {
  position: absolute;
  inset: 0;
  border-radius: 7px;
  box-shadow: 0 0 0 2px var(--agent);
  pointer-events: none;
}

.program .ring {
  box-shadow: 0 0 0 2px var(--program);
}

.text {
  display: grid;
  flex: 1;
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
b {
  font-weight: 700;
}

.said {
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 15px;
}

.you .said,
.mine .said {
  color: var(--you-text);
  font-weight: 500;
}

:deep(.text > svg) {
  height: 2px;
}

/* Полоска хода идёт и под кнопкой сессии. */
.withTerminal :deep(.text > svg) {
  width: calc(100% + 31px);
}

.compact .row {
  justify-content: center;
  min-height: 36px;
  padding: 0;
}

.compact .text {
  display: none;
}
</style>
