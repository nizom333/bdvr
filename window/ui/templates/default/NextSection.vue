<script setup lang="ts">
import { moment, type View } from '../../core'
import type { Words } from '../../words'
import Icon from './Icon.vue'
import { now } from './now'
import Switch from './parts/Switch.vue'

const { view, words } = defineProps<{ view: View; words: Words }>()
defineEmits<{ chain: [on: boolean] }>()

/** Когда начнётся — только пока очередь возьмёт его сама; иначе сколько там задач. */
function said(next: View['next'][number]) {
  if (!view.chain || !next.start) return words.tasksLeft(next.left)
  const at = new Date(moment(next.start, now.value))
  return words.at(at.toLocaleTimeString(words.locale, { hour: '2-digit', minute: '2-digit' }))
}
</script>

<template>
  <section v-if="view.next.length">
    <div class="head">
      <h2>{{ words.next }}</h2>
      <span aria-hidden="true">{{ words.chain }}</span>
      <Switch :on="view.chain" :label="words.chainLabel" @change="$emit('chain', $event)" />
    </div>
    <ul>
      <li v-for="next in view.next" :key="`${next.epic} ${next.id}`">
        <Icon :name="next.epic ? 'epic' : 'group'" />
        <span class="name">{{ next.title }}</span>
        <span class="when">{{ said(next) }}</span>
      </li>
    </ul>
  </section>
</template>

<style scoped>
section {
  margin-top: 13px;
}

.head {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 8px;
  color: var(--text-dim);
  font-size: var(--small);
  font-weight: 500;
  line-height: 24px;
}

h2 {
  flex: 1;
  margin: 0;
  font-size: var(--small);
  font-weight: 600;
}

li {
  display: flex;
  align-items: center;
  gap: 9px;
  height: 28px;
  padding: 0 9px;
}

svg {
  flex: none;
  width: 16px;
  height: 16px;
  color: var(--text-dim);
}

.name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  font-weight: 500;
}

.when {
  flex: none;
  color: var(--text-dim);
  font-size: var(--small);
}

.compact section {
  display: none;
}
</style>
