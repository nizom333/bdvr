<script setup lang="ts">
import type { Words } from '../../words'

defineProps<{ words: Words }>()
</script>

<template>
  <div class="empty">
    <div class="grip" data-tauri-drag-region></div>
    <p>{{ words.noProjects }}</p>
    <code>bdvr run</code>
  </div>
</template>

<style scoped>
.empty {
  display: grid;
  place-content: center;
  justify-items: center;
  gap: 12px;
  flex: 1;
  padding: 24px;
  text-align: center;
}

/* Без проектов шапки нет, а окно всё равно таскают за верх. */
.grip {
  position: fixed;
  inset: 0 0 auto;
  height: 40px;
}

code {
  padding: 4px 12px;
  border-radius: var(--radius);
  background: var(--panel-strong);
  font-family: ui-monospace, Menlo, Consolas, monospace;
  user-select: text;
  -webkit-user-select: text;
}
</style>
