<script setup lang="ts">
import type { Mark } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { sign } from '../sign'

defineProps<{ mark: Mark; words: Words; count: number; folds: boolean; narrow: boolean }>()
defineEmits<{ fold: [] }>()
</script>

<template>
  <section :class="{ narrow }" :aria-label="words.board.columns[mark]">
    <component :is="folds ? 'button' : 'h3'" class="head" :type="folds ? 'button' : undefined" :aria-expanded="folds ? !narrow : undefined" @click="folds && $emit('fold')">
      <Icon :name="sign({ mark, program: false }).icon" />
      <span class="name">{{ words.board.columns[mark] }}</span>
      <span v-if="count || folds" class="count">{{ count }}</span>
    </component>
    <ul v-if="!narrow">
      <slot />
    </ul>
    <slot v-if="!narrow" name="foot" />
  </section>
</template>

<style scoped>
section {
  display: flex;
  flex: 1 0 120px;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
  padding: 0 5px 8px;
  border-radius: 5px;
  background: var(--panel);
}

section:first-child {
  border-radius: 12px 5px 5px 12px;
}

section:last-child {
  border-radius: 5px 12px 12px 5px;
}

section.narrow {
  flex: 0 0 38px;
  padding: 0;
}

.head {
  display: flex;
  flex: none;
  align-items: center;
  gap: 7px;
  height: 34px;
  margin: 0;
  padding: 0 3px;
  border: 0;
  background: none;
  color: var(--text);
  font: inherit;
  font-size: 12.5px;
  font-weight: 600;
  white-space: nowrap;
}

.count {
  margin-left: auto;
  font-weight: 500;
  color: var(--text-dim);
}

.narrow .head {
  flex-direction: column;
  height: auto;
  padding: 11px 0;
}

.narrow .name {
  writing-mode: vertical-rl;
}

.narrow .count {
  margin: 0;
}

svg {
  width: 14px;
  height: 14px;
}

ul {
  display: flex;
  flex-direction: column;
  gap: 5px;
}
</style>
