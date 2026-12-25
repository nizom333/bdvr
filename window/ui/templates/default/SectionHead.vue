<script setup lang="ts">
import type { Section } from '../../core'
import Icon from './Icon.vue'
import { sign } from './sign'

defineProps<{ section: Section; open: boolean }>()
defineEmits<{ fold: [] }>()
</script>

<template>
  <li role="presentation">
    <button type="button" :aria-expanded="open" @click="$emit('fold')">
      <Icon class="turn" :class="{ open }" name="chevron" />
      <Icon :name="sign({ mark: section.mark, program: false }).icon" />
      <span>{{ section.name }}</span>
      <span class="count">{{ section.count }}</span>
    </button>
  </li>
</template>

<style scoped>
li {
  height: 32px;
}

button {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 100%;
  padding: 0 16px;
  border: 0;
  background: none;
  color: inherit;
  font: inherit;
  font-weight: 600;
  white-space: nowrap;
}

.turn {
  transition: transform 0.12s;
}

.open {
  transform: rotate(90deg);
}

.count {
  color: var(--text-dim);
  font-weight: 400;
}
</style>
