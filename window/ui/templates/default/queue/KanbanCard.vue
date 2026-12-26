<script setup lang="ts">
import { computed, inject } from 'vue'
import type { Row, View } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import Bar from '../parts/Bar.vue'
import { sign } from '../sign'
import CardHead from './CardHead.vue'
import { useCard } from './card'
import { OpenTask } from '../session/inject'

const { row, view, words } = defineProps<{ row: Row; view: View; words: Words; selected: boolean }>()
defineEmits<{ select: []; session: [] }>()
const windowed = inject(OpenTask, () => {}, true)

const look = computed(() => sign(row))
/** Ждущая запуска: только номер и название, и её можно перетащить. */
const waiting = computed(() => row.step === null && row.mark !== 'yours')

const { time, parts, spoken } = useCard(() => row, () => view, words)
</script>

<template>
  <li :data-id="row.id" :class="[look.tone, { selected, waiting, session: row.session }]">
    <button type="button" class="open" :aria-label="spoken" :aria-current="selected || undefined" @click="$emit('select')" @dblclick="windowed(row.id, $event.currentTarget as Element)">
      <CardHead :row="row" />
      <span class="title">{{ row.title }}</span>
      <template v-if="!waiting">
        <span class="said">{{ row.words }}</span>
        <span v-if="time" class="time"><Icon name="clock" />{{ time }}</span>
      </template>
    </button>
    <button v-if="row.session" type="button" class="terminal" :aria-label="`${words.openSession}: ${row.number}`" @click="$emit('session')">
      <Icon name="session" />
    </button>
    <Bar v-if="parts" class="progress" :parts="parts" />
    <span v-if="row.stops.length && look.tone !== 'you'" class="tick" />
  </li>
</template>

<style scoped>
/* Положение — чтобы едущая карточка шла поверх колонок. */
li {
  position: relative;
  flex: none;
  border: 1px solid var(--line);
  border-radius: 9px;
  background: var(--raised);
  box-shadow: var(--shadow-small);
}

li.you {
  border-color: var(--you);
  background: var(--you);
  color: var(--you-on);
}

li.mine {
  border-color: var(--you);
  background: var(--you-soft);
}

li.selected {
  border-color: var(--text);
  outline: 1px solid var(--text);
}

button {
  border: 0;
  font: inherit;
  color: inherit;
  cursor: default;
}

.open {
  display: flex;
  flex-direction: column;
  gap: 3px;
  width: 100%;
  padding: 8px 9px;
  border-radius: 8px;
  background: none;
  text-align: left;
}

/* Только ждущие можно тащить: касание не должно прокручивать доску. */
.waiting .open {
  touch-action: none;
}

.you :deep(.marks),
.you .said,
.you .time {
  color: var(--you-on);
}

.title {
  font-weight: 500;
  line-height: 17px;
}

.said,
.time {
  font-size: var(--small);
  line-height: 15px;
  color: var(--text-dim);
}

.time {
  display: flex;
  align-items: center;
  gap: 4px;
  min-height: 16px;
}

/* Кнопка терминала стоит в углу: слова не должны под неё заезжать. */
.session .said,
.session .time {
  padding-right: 28px;
}

.terminal {
  position: absolute;
  right: 6px;
  bottom: 9px;
  display: grid;
  place-items: center;
  width: 26px;
  height: 24px;
  border-radius: 7px;
  background: var(--panel-strong);
  color: var(--text);
}

.terminal svg {
  width: 14px;
  height: 14px;
}

.progress {
  height: 3px;
  margin: 0 5px;
  width: calc(100% - 10px);
}

.tick {
  position: absolute;
  top: 8px;
  right: -3px;
  width: 4px;
  height: 22px;
  border-radius: 2px;
  background: var(--you);
}
</style>
