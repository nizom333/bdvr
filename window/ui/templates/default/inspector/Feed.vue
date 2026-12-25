<script setup lang="ts">
import { computed } from 'vue'
import type { Card } from '../../../core'
import type { Words } from '../../../words'

const { events, words } = defineProps<{ events: Card['events']; words: Words }>()

const clock = computed(() => new Intl.DateTimeFormat(words.locale, { hour: '2-digit', minute: '2-digit' }))
</script>

<template>
  <section>
    <h3>{{ words.feed }}</h3>
    <ul>
      <li v-for="(event, i) in events" :key="events.length - i">
        <time :datetime="event.at">{{ clock.format(new Date(event.at)) }}</time>
        <i :class="event.by" aria-hidden="true"></i>
        <span>{{ event.text }}</span>
      </li>
    </ul>
  </section>
</template>

<style scoped>
section {
  margin-top: auto;
  padding-top: 8px;
  border-top: 1px solid var(--line);
}

h3 {
  margin: 0 0 4px;
  color: var(--text-dim);
  font-size: var(--small);
}

li {
  display: flex;
  align-items: baseline;
  gap: 9px;
  padding: 2.5px 0;
}

time {
  flex: none;
  color: var(--text-dim);
}

i {
  flex: none;
  width: 8px;
  height: 8px;
  border-radius: 2.5px;
  background: var(--program);
}

i.agent {
  background: var(--agent);
}

i.you {
  background: var(--you);
}

span {
  display: -webkit-box;
  overflow: hidden;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  line-clamp: 2;
}
</style>
