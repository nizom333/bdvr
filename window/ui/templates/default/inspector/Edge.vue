<script setup lang="ts">
import { onMounted, useTemplateRef, watchEffect } from 'vue'

/** Край, за который инспектор тянут; стрелками — то же с клавиатуры. */
const width = defineModel<number>({ required: true })
defineProps<{ label: string }>()
const MIN = 280
const MAX = 520
const edge = useTemplateRef('edge')
const set = (next: number) => (width.value = Math.round(Math.min(MAX, Math.max(MIN, next))))

function drag(e: PointerEvent) {
  const from = e.clientX + width.value
  const handle = e.currentTarget as HTMLElement
  handle.setPointerCapture(e.pointerId)
  const move = (m: PointerEvent) => set(from - m.clientX)
  handle.addEventListener('pointermove', move)
  handle.addEventListener('lostpointercapture', () => handle.removeEventListener('pointermove', move), { once: true })
}

onMounted(() =>
  // Свойством, а не атрибутом style: его запрещает CSP окна.
  watchEffect(() => (edge.value!.parentElement!.style.width = `${width.value}px`)),
)
</script>

<template>
  <div
    ref="edge"
    class="edge"
    role="separator"
    aria-orientation="vertical"
    tabindex="0"
    :aria-label="label"
    :aria-valuenow="width"
    :aria-valuemin="MIN"
    :aria-valuemax="MAX"
    @pointerdown.prevent="drag"
    @keydown.left.prevent.stop="set(width + 16)"
    @keydown.right.prevent.stop="set(width - 16)"
  ></div>
</template>

<style scoped>
.edge {
  position: absolute;
  top: 0;
  bottom: 0;
  left: 0;
  width: 6px;
  cursor: col-resize;
  touch-action: none;
}

.edge:focus-visible {
  outline: 2px solid var(--text-dim);
}
</style>
