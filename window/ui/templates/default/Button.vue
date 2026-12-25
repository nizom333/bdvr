<script setup lang="ts">
defineProps<{ strong?: boolean; disabled?: boolean }>()
</script>

<template>
  <button type="button" :class="{ strong }" :disabled="disabled"><slot /></button>
</template>

<style scoped>
button {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 28px;
  padding: 4px 12px;
  border: 0;
  border-radius: var(--radius);
  background: var(--panel-strong);
  color: var(--text);
  font: inherit;
  font-weight: 500;
}

.strong {
  background: var(--text);
  color: var(--page);
}

button:disabled {
  opacity: 0.45;
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
  outline-offset: 2px;
}
</style>
