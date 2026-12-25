<script setup lang="ts">
import { computed } from 'vue'
import type { View } from '../../../core'
import { type FloorKey, place } from '../../../scheme'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { floorTitle } from '../queue/signs'
import Edge from './Edge.vue'

const props = defineProps<{ view: View; words: Words; selected: string; floor: FloorKey }>()
const width = defineModel<number>('width', { required: true })
const emit = defineEmits<{ select: [id: string]; hide: [] }>()

const names = computed(() => props.view.queue[0]?.steps.map((s) => s.name) ?? [])
const scene = computed(() => place(names.value, props.view.queue, !!props.view.road.branch))
const title = computed(() => floorTitle({ view: props.view, words: props.words, selected: '', names: names.value }, props.floor))
const tasks = computed(() => scene.value.cubes.filter((c) => c.floor === props.floor))
/** Пока идёт общий шаг, на этаже лежит одна коробка со всеми задачами. */
const packed = computed(() => (scene.value.box?.floor === props.floor ? props.view.progress?.title : undefined))
</script>

<template>
  <aside class="card floor-card" :aria-label="words.scheme.floor">
    <Edge v-model="width" :label="words.resize" />
    <header>
      <p class="number">{{ words.scheme.floor }}</p>
      <button type="button" class="hide" :aria-label="words.close" @click="emit('hide')"><Icon name="close" /></button>
      <h2>{{ title.text }}</h2>
    </header>
    <p class="note">{{ title.note }}</p>
    <ul v-if="tasks.length">
      <li v-for="t in tasks" :key="t.id">
        <button type="button" :aria-current="t.id === selected" @click="emit('select', t.id)">
          <b>{{ t.number }}</b>
          <span>{{ t.title }}</span>
        </button>
      </li>
    </ul>
    <p v-else class="note">{{ packed ?? words.scheme.bare }}</p>
  </aside>
</template>

<style scoped src="./panel.css"></style>

<style scoped>
.note {
  padding: 0 5px;
  color: var(--text-dim);
}

ul {
  margin: 0;
  padding: 0;
  list-style: none;
}

li button {
  display: flex;
  gap: 8px;
  width: 100%;
  padding: 7px 8px;
  border: 0;
  border-radius: var(--radius);
  background: none;
  color: var(--text);
  font: inherit;
  text-align: left;
}

li button:hover,
li button[aria-current='true'] {
  background: var(--panel-strong);
}

li button:focus-visible {
  outline: 2px solid var(--text-dim);
}
</style>
