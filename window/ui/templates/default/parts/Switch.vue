<script setup lang="ts">
defineProps<{ on: boolean; label: string }>()
defineEmits<{ change: [on: boolean] }>()
</script>

<template>
  <button type="button" role="switch" :aria-checked="on" :aria-label="label" @click="$emit('change', !on)"><span></span></button>
</template>

<style scoped>
button {
  display: flex;
  flex: none;
  width: 26px;
  height: 15px;
  padding: 2px;
  border: 0;
  border-radius: 10px;
  background: var(--track);
}

span {
  width: 11px;
  height: 11px;
  border-radius: 50%;
  background: var(--page);
}

button[aria-checked='true'] {
  justify-content: flex-end;
  background: var(--program);
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
  outline-offset: 2px;
}
</style>
