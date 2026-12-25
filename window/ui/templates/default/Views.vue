<script lang="ts">
export type Show = 'scheme' | 'board' | 'list'
</script>

<script setup lang="ts">
import { computed } from 'vue'
import type { Words } from '../../words'
import Segments from './parts/Segments.vue'

const { show, words } = defineProps<{ show: Show; words: Words }>()
defineEmits<{ pick: [show: Show] }>()

const options = computed(() => [
  { value: 'scheme', label: words.views.scheme, icon: 'scheme' as const },
  { value: 'board', label: words.views.board, icon: 'board' as const },
  { value: 'list', label: words.views.list, icon: 'rows' as const },
])
</script>

<template>
  <div class="views">
    <Segments :value="show" :options="options" :label="words.views.label" @pick="$emit('pick', $event as Show)" />
  </div>
</template>

<style scoped>
.views {
  display: flex;
  flex: none;
  margin: 12px 14px 0;
}
</style>
