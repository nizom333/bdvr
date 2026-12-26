<script setup lang="ts">
import Icon, { type IconName } from '../Icon.vue'

/** Одна находка: что не так, чем это грозит и одно действие. */
defineProps<{ icon: IconName; title: string; text: string; action: string; busy: boolean }>()
defineEmits<{ act: [] }>()
</script>

<template>
  <li>
    <Icon :name="icon" />
    <h3>{{ title }}</h3>
    <p>{{ text }}</p>
    <slot>
      <button type="button" :disabled="busy" :aria-label="`${action}: ${title}`" @click="$emit('act')">{{ action }}</button>
    </slot>
  </li>
</template>

<style scoped>
li {
  display: grid;
  flex: none;
  grid-template-columns: 15px minmax(0, 1fr);
  gap: 6px 8px;
  padding: 11px 12px;
  border-radius: 10px;
  background: var(--raised);
  box-shadow: var(--shadow-small);
  overflow-wrap: anywhere;
}

li > :not(svg) {
  grid-column: 2;
}

svg {
  grid-row: 1;
  width: 15px;
  height: 15px;
  margin-top: 1px;
}

h3 {
  margin: 0;
  font-size: 13px;
  font-weight: 500;
  line-height: 18px;
}

p {
  color: var(--text-dim);
  line-height: 18px;
}

button {
  justify-self: start;
  height: 24px;
  padding: 0 10px;
  border: 0;
  border-radius: 7px;
  background: var(--panel-strong);
  color: var(--text);
  font: inherit;
  font-size: 12px;
  font-weight: 500;
}

button:disabled {
  opacity: 0.5;
}
</style>
