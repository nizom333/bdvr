<script setup lang="ts">
import { computed } from 'vue'
import type { Card } from '../../core'
import type { Words } from '../../words'

const { events, words } = defineProps<{ events: Card['events']; words: Words }>()

const clock = computed(() => new Intl.DateTimeFormat(words.locale, { hour: '2-digit', minute: '2-digit' }))
</script>

<template>
  <section>
    <h3>{{ words.feed }}</h3>
    <ul>
      <li v-for="(event, i) in events" :key="events.length - i">
        <time :datetime="event.at">{{ clock.format(new Date(event.at)) }}</time>
        <span :title="event.text">{{ event.text }}</span>
      </li>
    </ul>
  </section>
</template>

<style scoped>
h3 {
  margin: 0 0 4px;
  color: var(--text-dim);
  font-size: var(--small);
}

li {
  display: flex;
  gap: 8px;
  font-size: var(--small);
}

time {
  flex: none;
  color: var(--text-dim);
}

span {
  display: -webkit-box;
  overflow: hidden;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  line-clamp: 2;
}
</style>
