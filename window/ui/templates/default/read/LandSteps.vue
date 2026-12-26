<script setup lang="ts">
import { computed } from 'vue'
import type { Road, Step } from '../../../core'
import type { Words } from '../../../words'
import type { IconName } from '../Icon.vue'
import Tile from '../parts/Tile.vue'

/** Что уже позади у эпика и что после «Влить». */
const props = defineProps<{ road: Road; words: Words }>()
const steps = computed(() => {
  const all: { name: Step['name']; icon: IconName; state: 'done' | 'you' | 'ahead' }[] = [
    { name: 'merge', icon: 'merge', state: 'done' },
    { name: 'run', icon: 'shield', state: 'done' },
    { name: 'base', icon: 'branch', state: 'you' },
  ]
  if (props.road.live) all.push({ name: 'release', icon: 'release', state: 'ahead' }, { name: 'live', icon: 'store', state: 'ahead' })
  return all
})
const TONES = { done: 'program', you: 'you', ahead: 'plain' } as const
const name = (step: Step['name']) => (step === 'base' ? props.road.base : props.words.stepNames[step])
</script>

<template>
  <ol>
    <li v-for="step in steps" :key="step.name" :aria-current="step.state === 'you' ? 'step' : undefined">
      <Tile size="small" :tone="TONES[step.state]" :name="step.icon" />
      <span>{{ name(step.name) }}</span>
    </li>
  </ol>
</template>

<style scoped>
ol {
  display: grid;
  gap: 6px;
  padding: 0 5px;
}

li {
  display: flex;
  align-items: center;
  gap: 9px;
}
</style>
