<script setup lang="ts">
import type { Core } from '../../core'
import type { Words } from '../../words'
import Icon from './Icon.vue'

/** Верх окна на Windows: системного заголовка нет, три кнопки свои. */
defineProps<{ words: Words; act: Core['window'] }>()
const BUTTONS = ['minimize', 'maximize', 'close'] as const
</script>

<template>
  <div class="caption" data-tauri-drag-region>
    <button v-for="what in BUTTONS" :key="what" type="button" :class="what" :aria-label="words[what]" @click="act(what)">
      <Icon :name="what" />
    </button>
  </div>
</template>

<style scoped>
.caption {
  display: flex;
  flex: none;
  justify-content: flex-end;
  height: 32px;
}

button {
  display: grid;
  place-items: center;
  width: 46px;
  border: 0;
  background: none;
  color: var(--text);
}

button:hover {
  background: var(--wash);
}

/* Красное наведение на «Закрыть» — привычка системы, а не цвет состояния. */
.close:hover {
  background: #c42b1c;
  color: #ffffff;
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
  outline-offset: -2px;
}

svg {
  width: 14px;
  height: 14px;
}
</style>
