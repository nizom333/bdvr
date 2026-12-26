<script setup lang="ts">
import { moment, type Target, type View } from '../../core'
import type { Words } from '../../words'
import Icon from './Icon.vue'
import { now } from './now'
import Switch from './parts/Switch.vue'
import { clock } from './queue/clock'

/** `starting` — чей экран «Начать» открыт. */
const { view, words, starting } = defineProps<{ view: View; words: Words; starting?: Target }>()
defineEmits<{ chain: [on: boolean]; start: [target: Target] }>()

const target = (next: View['next'][number]): Target => (next.epic ? { epic: next.id } : { group: next.id })
const same = (a: Target | undefined, b: Target) => JSON.stringify(a) === JSON.stringify(b)

/** Когда начнётся — только пока очередь возьмёт его сама; иначе сколько там задач. */
function said(next: View['next'][number]) {
  const planned = same(view.planned?.target, target(next)) ? view.planned : null
  if (planned) return planned.at ? words.at(clock(planned.at, words)) : words.start.next.toLowerCase()
  if (!view.chain || !next.start) return words.tasksLeft(next.left)
  return words.at(clock(moment(next.start, now.value), words))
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
        <button type="button" :aria-current="same(starting, target(next))" @click="$emit('start', target(next))">
          <Icon :name="next.epic ? 'epic' : 'group'" />
          <span class="name">{{ next.title }}</span>
          <span class="when">{{ said(next) }}</span>
        </button>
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

li button {
  display: flex;
  align-items: center;
  gap: 9px;
  width: 100%;
  height: 28px;
  padding: 0 9px;
  border: 0;
  border-radius: 7px;
  background: none;
  color: var(--text);
  font: inherit;
  text-align: left;
}

li button[aria-current='true'] {
  background: var(--select);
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
