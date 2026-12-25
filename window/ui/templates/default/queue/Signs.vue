<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, onUpdated, useTemplateRef } from 'vue'
import { type Camera, type FloorKey, project } from '../../../scheme'
import CubeLabel from './CubeLabel.vue'
import FloorSign from './FloorSign.vue'
import { type Label, layout, type Point, type Sign, type Solid } from './marks'

const props = defineProps<{ camera: Camera; size: { width: number; height: number }; signs: Sign[]; labels: Label[]; cubes: Solid[] }>()
const emit = defineEmits<{ floor: [key: FloorKey]; select: [id: string] }>()

const root = useTemplateRef('root')
const move = ([x, y, z]: Point) => {
  const [left, top] = project(props.camera, x, y, z)
  return `translate(${left}px, ${top}px)`
}
const far = computed(() => ({ tight: props.camera.k < 0.56, snug: props.camera.k < 0.65 }))

const arrange = () => root.value && layout(root.value, props)
defineExpose({ arrange })
onMounted(() => {
  arrange()
  // Свой шрифт приходит позже и меняет ширину надписей.
  void document.fonts?.ready.then(arrange)
})
let queued = false
onUpdated(() => {
  if (queued) return
  queued = true
  void nextTick(() => ((queued = false), arrange()))
})
onBeforeUnmount(() => (queued = true))
</script>

<template>
  <div ref="root" class="signs" :class="far">
    <FloorSign v-for="s in signs" :key="s.id" :sign="s" :at="move(s.at)" @pick="emit('floor', s.floor)" />
    <CubeLabel v-for="l in labels" :key="l.id" :label="l" :at="move(l.at)" @pick="emit('select', l.id)" />
  </div>
</template>

<style scoped>
.signs {
  position: absolute;
  inset: 0;
  z-index: 4000;
  pointer-events: none;
}
</style>
