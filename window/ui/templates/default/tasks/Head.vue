<script setup lang="ts">
import { vTurn } from '../../../motion'
import Icon from '../Icon.vue'
import { sign } from '../sign'
import type { Part } from './arrange'

defineProps<{ part: Part; open: boolean }>()
defineEmits<{ fold: [] }>()
</script>

<template>
  <li role="presentation">
    <button type="button" :aria-expanded="open" @click="$emit('fold')">
      <Icon v-turn="open" class="turn" :class="{ open }" name="chevron" />
      <Icon :name="part.mark ? sign({ mark: part.mark, program: false }).icon : 'group'" />
      <span class="name">{{ part.name }}</span>
      <span class="count">{{ part.rows.length }}</span>
    </button>
  </li>
</template>

<style scoped>
/* Высоту знает и Table: по ней он считает, что рисовать. */
li {
  height: 38px;
  padding-top: 10px;
}

button {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 28px;
  padding: 0 10px;
  border: 0;
  background: none;
  color: inherit;
  font: inherit;
  font-weight: 600;
  white-space: nowrap;
}

svg {
  width: 14px;
  height: 14px;
}

.turn {
  width: 13px;
  height: 13px;
}

.open {
  transform: rotate(90deg);
}

.name {
  overflow: hidden;
  text-overflow: ellipsis;
}

.count {
  color: var(--text-dim);
  font-weight: 400;
}
</style>
