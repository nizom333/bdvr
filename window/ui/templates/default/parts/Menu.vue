<script setup lang="ts">
import { shallowRef } from 'vue'
import type { Rect } from './place'
import Popup, { type Item } from './Popup.vue'

/** Меню по правому щелчку на том, что в слоте. */
defineProps<{ items: Item[]; label: string }>()
const emit = defineEmits<{ pick: [value: string] }>()
const at = shallowRef<Rect>()

function show(e: MouseEvent) {
  const { clientX: x, clientY: y } = e
  // С клавиатуры (Shift+F10) точки щелчка нет.
  at.value = x || y ? { left: x, right: x, top: y, bottom: y } : (e.target as HTMLElement).getBoundingClientRect()
}

function pick(value: string) {
  at.value = undefined
  emit('pick', value)
}
</script>

<template>
  <div class="zone" @contextmenu.prevent="show">
    <slot />
    <Popup v-if="at" :items="items" :anchor="at" :label="label" @pick="pick" @close="at = undefined" />
  </div>
</template>

<style scoped>
.zone {
  display: contents;
}
</style>
