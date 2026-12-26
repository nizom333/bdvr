<script setup lang="ts">
import { computed, inject } from 'vue'
import { minutes, type Row, type View } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { useNow } from '../now'
import { OpenTask } from '../session/inject'
import { clock } from './clock'
import ModeCell from './ModeCell.vue'
import StepCells from './StepCells.vue'

/** `spine` — на сколько строк ниже этой кончается влитое: дальше линия к эпику пунктиром. */
const { row, words } = defineProps<{ row: Row; view: View; words: Words; selected: boolean; first: boolean; last: boolean; spine: number }>()
const now = useNow()
defineEmits<{ session: [] }>()
const windowed = inject(OpenTask, () => {}, true)

const merged = computed(() => {
  const at = row.step === 4 ? row.steps[3]?.to : null
  if (!at) return ''
  const took = row.steps.slice(0, 4).reduce((sum, s) => sum + minutes(s.time, now.value), 0)
  return words.list.merged(clock(at, words), words.minutes(took))
})
</script>

<template>
  <div :id="row.id" role="option" class="row columns" :aria-selected="selected" :class="{ first }" @dblclick="windowed(row.id, $event.currentTarget as Element)">
    <div class="name">
      <span class="number">{{ row.number }}</span>
      <span class="text">
        <span class="title">{{ row.title }}</span>
        <span class="said" :class="{ you: row.mark === 'yours' || row.warn }">{{ merged || row.words }}</span>
      </span>
      <button v-if="row.session" type="button" :aria-label="`${words.list.open}: ${row.title}`" @click.stop="$emit('session')" @dblclick.stop>
        <Icon name="session" />
      </button>
    </div>
    <ModeCell :row="row" :words="words" />
    <StepCells :row="row" :view="view" :words="words" :first="first" :last="last" :spine="spine" />
  </div>
</template>

<style scoped>
.row {
  display: grid;
  grid-template-columns: var(--columns);
  gap: 3px;
  height: 50px;
  margin: 0 9px 3px 0;
}

.name {
  display: flex;
  align-items: center;
  min-width: 0;
  border-radius: 4px;
  background: var(--panel);
}

.first .name {
  border-radius: 12px 4px 4px;
}

[aria-selected='true'] .name {
  background: var(--panel-strong);
}

[aria-selected='true'] .name {
  box-shadow: inset 3px 0 var(--text), var(--shadow-small);
}

.number {
  flex: none;
  width: 32px;
  padding-left: 12px;
  color: var(--text-dim);
}

.text {
  display: flex;
  flex-direction: column;
  flex: 1;
  gap: 2px;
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
  line-height: 16px;
}

.said {
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 15px;
}

.said.you {
  color: var(--you-text);
  font-weight: 500;
}

button {
  display: grid;
  place-items: center;
  flex: none;
  width: 28px;
  height: 28px;
  margin-right: 7px;
  border: 0;
  border-radius: 7px;
  background: none;
  color: var(--text-dim);
}

button:hover {
  background: var(--wash);
}

button svg {
  width: 14px;
  height: 14px;
}
</style>
