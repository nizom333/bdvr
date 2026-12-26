<script setup lang="ts">
import { computed } from 'vue'
import { moment, type Start } from '../../../core'
import type { Words } from '../../../words'
import { clock } from '../queue/clock'
import { levelOf, type Level } from './level'

/** «Звать меня»: у каждой карточки свой прогноз при выбранном числе задач сразу. */
const { words, start, now, parallel } = defineProps<{ words: Words; start: Start; now: number; parallel: number }>()
const level = defineModel<Level>('level', { required: true })

const cards = computed(() =>
  (['trouble', 'important', 'always'] as const).map((value) => {
    const found = start.variants.find((v) => v.parallel === parallel && levelOf(v) === value)?.forecast
    const t = words.start
    return {
      value,
      name: t.cards[value],
      said: !found ? '' : found.person.length ? t.calls(found.person.length) : t.never,
      end: found?.end ? clock(moment(found.end, now), words) : '—',
    }
  }),
)
</script>

<template>
  <div class="calls" role="radiogroup" :aria-label="words.callMe">
    <h2 aria-hidden="true">{{ words.callMe }}</h2>
    <button v-for="card in cards" :key="card.value" type="button" role="radio" :aria-checked="level === card.value" @click="level = card.value">
      <span class="name">{{ card.name }}<i :class="card.value" aria-hidden="true"></i></span>
      <b>{{ card.end }}</b>
      <span>{{ card.said }}</span>
      <span class="into">{{ words.start.into(start.view.road.base) }}</span>
    </button>
    <slot />
  </div>
</template>

<style scoped>
.calls {
  display: flex;
  align-items: center;
  gap: 3px;
}

h2 {
  flex: none;
  width: 88px;
  margin: 0;
  font-size: 13px;
  font-weight: 600;
}

button {
  display: grid;
  grid-template-columns: 1fr auto;
  align-content: center;
  gap: 3px 8px;
  width: 239px;
  min-width: 0;
  height: 75px;
  padding: 0 14px;
  border: 0;
  border-radius: 4px;
  background: var(--panel);
  color: var(--text);
  font: inherit;
  text-align: left;
}

button:first-of-type {
  border-radius: 12px 4px 4px 12px;
}

button:nth-of-type(3) {
  border-radius: 4px 12px 12px 4px;
}

button[aria-checked='true'] {
  background: var(--program);
  color: var(--program-on);
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
}

.name {
  font-weight: 600;
}

i {
  display: inline-block;
  width: 3px;
  height: 11px;
  margin-left: 7px;
  border-radius: 1.5px;
  background: var(--you);
}

i.always {
  margin-right: 10px;
  box-shadow: 5px 0 var(--you), 10px 0 var(--you);
}

i.trouble {
  width: 9px;
  height: 2px;
  margin-bottom: 4px;
  background: currentColor;
  opacity: 0.5;
}

b,
.into {
  text-align: right;
}
</style>
