<script setup lang="ts">
import { computed } from 'vue'
import type { Limit } from '../../core'
import type { Words } from '../../words'
import LimitRow from './LimitRow.vue'

const { fiveHours, week, words } = defineProps<{ fiveHours: Limit | null; week: Limit | null; words: Words }>()

const resets = computed(() => {
  if (!fiveHours) return
  const time = new Date(fiveHours.resets).toLocaleTimeString(words.locale, { hour: '2-digit', minute: '2-digit' })
  return words.resets(time)
})
</script>

<template>
  <section>
    <h2>{{ words.limit }}</h2>
    <LimitRow v-if="fiveHours" :label="words.fiveHours" :limit="fiveHours" />
    <LimitRow v-if="week" :label="words.week" :limit="week" />
    <p v-if="resets" class="resets">{{ resets }}</p>
  </section>
</template>

<style scoped>
section {
  margin: 8px;
  padding: 8px 12px;
  border-radius: var(--radius);
  background: var(--hover);
}

h2 {
  margin: 0 0 4px;
  font-size: var(--small);
  font-weight: 600;
}

.resets {
  margin-top: 4px;
  color: var(--text-dim);
  font-size: var(--small);
}

@media (max-width: 900px) {
  section {
    display: none;
  }
}
</style>
