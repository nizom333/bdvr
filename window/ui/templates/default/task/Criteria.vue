<script setup lang="ts">
import type { Card } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'

/** По одному пункты приёмки никто не отмечает, поэтому галочки — только у влитой задачи. */
defineProps<{ card: Card; words: Words }>()
</script>

<template>
  <section>
    <h2>{{ words.taskWindow.ready }}</h2>
    <ul>
      <li v-for="(one, i) in card.criteria" :key="i">
        <Icon v-if="card.mark === 'done'" name="done" /><i v-else aria-hidden="true"></i>{{ one }}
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
  gap: 10px;
  min-height: 24px;
  line-height: 18px;
  user-select: text;
  -webkit-user-select: text;
}

li i,
li svg {
  flex: none;
  align-self: flex-start;
  width: 14px;
  height: 14px;
  margin-top: 2px;
}

li i {
  position: relative;
}

li i::before {
  content: '';
  position: absolute;
  inset: 3px;
  border-radius: 2.5px;
  box-shadow: inset 0 0 0 1.5px var(--text-dim);
}
</style>
