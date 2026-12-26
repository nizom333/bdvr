<script setup lang="ts">
import type { Words } from '../../words'

defineProps<{ words: Words; mac: boolean }>()
</script>

<template>
  <div class="access" data-tauri-drag-region>
    <p class="name">{{ words.reading }}</p>
    <template v-if="mac">
      <p>{{ words.access.ask }}</p>
      <p class="later">{{ words.access.later }}</p>
    </template>
  </div>
</template>

<style scoped>
/* Быстрое чтение объяснять незачем: текст появляется, только если ждём дольше полсекунды. */
.access {
  display: grid;
  place-content: center;
  justify-items: center;
  gap: 10px;
  flex: 1;
  padding: 24px;
  text-align: center;
  animation: appear 0s 500ms backwards;
}

@keyframes appear {
  from {
    opacity: 0;
  }
}

p {
  max-width: 420px;
}

.name {
  font-size: 15px;
  font-weight: 600;
}

.later {
  color: var(--text-dim);
}
</style>
