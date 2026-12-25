<script setup lang="ts">
import { useTemplateRef } from 'vue'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'

/** Поле поиска: его нет, пока не нажали на лупу в шапке окна. */
defineProps<{ words: Words }>()
const query = defineModel<string>({ required: true })
const field = useTemplateRef('field')
defineExpose({ focus: () => field.value?.focus() })
</script>

<template>
  <label class="search">
    <Icon name="search" />
    <input ref="field" v-model="query" type="search" :placeholder="words.search" :aria-label="words.search" />
  </label>
</template>

<style scoped>
.search {
  display: flex;
  flex: none;
  align-items: center;
  gap: 8px;
  max-width: 320px;
  height: 28px;
  padding: 0 8px;
  border-radius: var(--radius);
  background: var(--panel);
  color: var(--text-dim);
}

input {
  flex: 1;
  min-width: 0;
  border: 0;
  outline: 0;
  background: none;
  color: var(--text);
  font: inherit;
}

.search:focus-within {
  outline: 2px solid var(--text-dim);
}
</style>
