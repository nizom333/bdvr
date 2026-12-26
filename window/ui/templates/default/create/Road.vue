<script setup lang="ts">
import { computed } from 'vue'
import type { View } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { icon, stepName } from '../walk'

/** Шаги, которыми пойдёт задача, — те же, что у задач идущей очереди; нет очереди — нечего и показать. */
const { view, words, stop } = defineProps<{ view: View; words: Words; stop: boolean }>()

const steps = computed(() => view.queue[0]?.steps.map((s) => s.name) ?? [])
const stops = computed(() => new Set([...view.road.stops, ...(stop ? ['merge'] : [])]))
</script>

<template>
  <div v-if="steps.length" class="road">
    <h2>{{ words.create.where }}</h2>
    <ol>
      <li v-for="(name, i) in steps" :key="name" :class="{ first: i === 0, last: i === steps.length - 1, stopped: stops.has(name) }">
        <span role="img" :aria-label="[stepName(words, view, name), stops.has(name) ? words.stopBefore : ''].filter(Boolean).join(', ')"><Icon :name="icon(name)" /></span>
      </li>
    </ol>
    <p>{{ words.create.goes(view.road.branch ?? view.road.base, !!view.road.live) }}</p>
  </div>
</template>

<style scoped>
h2 {
  margin-top: 10px;
  font-size: inherit;
  font-weight: 600;
}

ol {
  display: flex;
  margin: 8px 0 0;
  padding: 0 11px;
  list-style: none;
}

li {
  position: relative;
  display: flex;
  flex: 1;
  align-items: center;
  min-width: 0;
}

li.first {
  flex: none;
}

li:not(.first)::before {
  flex: 1;
  border-top: 2px dotted var(--track);
  content: '';
}

li.stopped::after {
  position: absolute;
  top: 0;
  right: 28px;
  width: 4px;
  height: 26px;
  border-radius: 2px;
  background: var(--you);
  content: '';
}

span {
  display: grid;
  flex: none;
  place-items: center;
  width: 26px;
  height: 26px;
  border-radius: 7px;
  background: var(--raised);
  box-shadow: var(--shadow-small);
}

li.first span {
  color: var(--agent);
}

li.last span {
  background: var(--program);
  color: var(--program-on);
}

svg {
  width: 14px;
  height: 14px;
}

p {
  margin-top: 6px;
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 15px;
}
</style>
