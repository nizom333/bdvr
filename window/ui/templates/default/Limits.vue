<script setup lang="ts">
import { computed } from 'vue'
import type { Limit } from '../../core'
import type { Words } from '../../words'
import LimitRow from './LimitRow.vue'
import { now } from './now'

const { fiveHours, week, words } = defineProps<{ fiveHours: Limit | null; week: Limit | null; words: Words }>()

const HOUR = 3_600_000
/** Сколько процентов окна длиной `hours` прошло к этой минуте. */
const elapsed = (limit: Limit, hours: number) =>
  Math.round(Math.min(Math.max(1 - (Date.parse(limit.resets) - now.value) / (hours * HOUR), 0), 1) * 100)

const resets = computed(() => {
  if (!fiveHours) return
  const time = new Date(fiveHours.resets).toLocaleTimeString(words.locale, { hour: '2-digit', minute: '2-digit' })
  return words.resets(time)
})
</script>

<template>
  <section>
    <h2>{{ words.limit }}</h2>
    <LimitRow v-if="fiveHours" :label="words.fiveHours" :limit="fiveHours" :elapsed="elapsed(fiveHours, 5)" />
    <LimitRow v-if="week" :label="words.week" :limit="week" :elapsed="elapsed(week, 7 * 24)" />
    <p v-if="resets" class="resets">{{ resets }}</p>
  </section>
</template>

<style scoped>
section {
  margin: 8px;
  padding: 9px 10px 5px;
  border-radius: var(--radius);
  background: var(--wash);
}

h2 {
  margin: 0 0 1px;
  font-size: var(--small);
  font-weight: 600;
}

.resets {
  margin-top: 5px;
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 16px;
}

.compact section {
  padding: 8px 6px;
}

.compact h2,
.compact .resets {
  display: none;
}
</style>
