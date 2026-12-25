<script setup lang="ts">
import { computed } from 'vue'
import { minutes, type Now } from '../../core'
import type { Words } from '../../words'
import Icon from './Icon.vue'
import { now } from './now'
import { sign } from './sign'

const { task, words } = defineProps<{ task: Now; words: Words }>()

const look = computed(() => sign(task))
</script>

<template>
  <li :class="look.tone" :title="`${task.id} ${task.title}`">
    <span class="chip"><Icon :name="look.icon" /></span>
    <div>
      <p class="title">{{ task.title }}</p>
      <p class="said">{{ task.words }}, {{ words.minutes(minutes(task.time, now)) }}</p>
    </div>
  </li>
</template>

<style scoped>
li {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 44px;
  padding: 4px 8px;
}

.chip {
  display: grid;
  place-items: center;
  flex: none;
  width: 28px;
  height: 28px;
  border-radius: var(--radius);
}

.you .chip {
  background: var(--you);
  color: var(--you-on);
}

.agent .chip {
  background: var(--agent);
  color: var(--agent-on);
}

.program .chip {
  background: var(--program);
  color: var(--program-on);
}

div {
  min-width: 0;
}

.title,
.said {
  display: -webkit-box;
  overflow: hidden;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  line-clamp: 2;
}

.title {
  font-weight: 600;
}

.said {
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 16px;
}

.you .said {
  color: var(--you-text);
  font-weight: 500;
}

@media (max-width: 900px) {
  li {
    justify-content: center;
    padding: 4px 0;
  }

  div {
    display: none;
  }
}
</style>
