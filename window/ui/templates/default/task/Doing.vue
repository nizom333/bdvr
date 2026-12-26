<script setup lang="ts">
import type { Card } from '../../../core'
import type { Words } from '../../../words'
import { clock } from '../queue/clock'

/** Последние действия агента из журнала сессии, новые сверху. */
defineProps<{ doing: Card['doing']; words: Words }>()
</script>

<template>
  <section class="doing">
    <h2>{{ words.taskWindow.doing }}</h2>
    <ul>
      <li v-for="(one, i) in doing" :key="doing.length - i">
        <time :datetime="one.at">{{ clock(one.at, words) }}</time>
        <i aria-hidden="true"></i>
        <span>{{ one.text }}</span>
      </li>
    </ul>
  </section>
</template>

<style scoped>
h2 {
  margin: 0 0 8px;
  font-size: 15px;
  line-height: 20px;
}

li {
  display: flex;
  align-items: baseline;
  gap: 11px;
  min-height: 26px;
  line-height: 26px;
}

time {
  flex: none;
  width: 38px;
  color: var(--text-dim);
}

i {
  flex: none;
  width: 8px;
  height: 8px;
  border-radius: 2.5px;
  background: var(--agent);
}

span {
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  user-select: text;
  -webkit-user-select: text;
}
</style>
