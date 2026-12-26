<script setup lang="ts">
import { computed } from 'vue'
import type { Card } from '../../../core'
import type { Words } from '../../../words'

/** Неначатую задачу читают до работы: что должно получиться и с чем она связана. */
const { card, words } = defineProps<{ card: Card; words: Words }>()
const links = computed(() => [
  { name: words.table.after, numbers: card.after },
  { name: words.table.before, numbers: card.before },
])
</script>

<template>
  <section class="about">
    <h3>{{ words.table.criteria }}</h3>
    <ul v-if="card.criteria.length">
      <li v-for="(said, i) in card.criteria" :key="i">{{ said }}</li>
    </ul>
    <p v-else class="dim">{{ words.table.noCriteria }}</p>
    <template v-for="l in links" :key="l.name">
      <p v-if="l.numbers.length"><span class="dim">{{ l.name }}:</span> {{ l.numbers.join(', ') }}</p>
    </template>
  </section>
</template>

<style scoped>
.about {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

h3 {
  margin: 0;
  font-size: 13px;
}

ul {
  padding-left: 16px;
  list-style: disc;
}

.dim {
  color: var(--text-dim);
}
</style>
