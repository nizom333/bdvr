<script setup lang="ts">
import { nextTick, useTemplateRef, watch } from 'vue'
import { enter, fade } from '../../motion'

/** Раздел окна. `at` — каким по счёту он стоит слева: оттуда и приходит следующий. */
const { at } = defineProps<{ at: number }>()
const page = useTemplateRef('page')

// Срабатывает до перерисовки: прежний раздел ещё на месте.
watch(
  () => at,
  async (next, was) => {
    const gone = page.value && fade(page.value)
    await nextTick()
    gone?.()
    if (page.value) enter(page.value, next > was ? 'below' : 'above')
  },
)
</script>

<template>
  <div :key="at" ref="page" class="page"><slot /></div>
</template>

<style scoped>
.page {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
}
</style>
