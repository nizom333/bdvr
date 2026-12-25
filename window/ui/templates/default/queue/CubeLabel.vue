<script setup lang="ts">
import Icon from '../Icon.vue'
import type { Label } from './marks'

defineProps<{ label: Label; at: string }>()
defineEmits<{ pick: [] }>()
</script>

<template>
  <div class="sign label" :class="label.tone" :style="{ transform: at }" :data-sign="label.id" data-turn>
    <i></i>
    <!-- Задачу выбирает и кубик, поэтому с клавиатуры подпись пропускается. -->
    <button type="button" tabindex="-1" @click="$emit('pick')">
      <Icon v-if="label.icon" :name="label.icon" />
      <b v-if="label.number">{{ label.number }}</b>
      <span>{{ label.text }}</span>
    </button>
  </div>
</template>

<style scoped>
.sign {
  position: absolute;
  top: 0;
  left: 0;
}

button {
  position: absolute;
  padding: 0;
  border: 0;
  background: none;
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 15px;
  white-space: nowrap;
  pointer-events: auto;
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
}

button :deep(svg) {
  width: 12px;
  height: 12px;
}

.label button {
  bottom: 13px;
  left: 0;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  max-width: 236px;
  height: 23px;
  padding: 0 9px 0 7px;
  border-radius: 7px;
  background: var(--menu);
  box-shadow: var(--shadow-small);
  color: var(--text);
  font-size: 13px;
  font-weight: 500;
  transform: translateX(-50%);
}

.label span {
  overflow: hidden;
  text-overflow: ellipsis;
}

i {
  position: absolute;
  bottom: 0;
  left: 0;
  width: 1px;
  height: 1px;
  background: var(--text);
  opacity: 0.5;
  transform: scaleY(13);
  transform-origin: bottom;
}

.label.me button {
  background: var(--program);
  color: var(--program-on);
}

.label.you button {
  background: var(--you);
  color: var(--you-on);
}

.label.you i {
  left: -1px;
  width: 2px;
  background: var(--you);
  opacity: 1;
}

/* Чужая ножка проходит позади подписи, которая зовёт человека. */
.label.you {
  z-index: 1;
}
</style>
