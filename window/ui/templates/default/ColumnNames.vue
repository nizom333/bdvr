<script setup lang="ts">
import type { Words } from '../../words'
import Icon from './Icon.vue'

const STEPS = ['code', 'test', 'accept', 'merge'] as const

defineProps<{ words: Words; tab: 'queue' | 'tasks' }>()
</script>

<template>
  <div :class="`columns-${tab}`">
    <span></span>
    <span>{{ words.number }}</span>
    <span>{{ words.task }}</span>
    <template v-if="tab === 'queue'">
      <span v-for="(name, i) in words.steps" :key="name" class="step" :title="name">
        <Icon :name="STEPS[i]!" />
        <span class="label">{{ name }}</span>
      </span>
    </template>
    <template v-else>
      <span class="clip">{{ words.saidNow }}</span>
      <span class="clip level">{{ words.level }}</span>
    </template>
  </div>
</template>

<style scoped>
div {
  height: 24px;
  color: var(--text-dim);
  font-size: var(--small);
}

.clip,
.step {
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
}

.step {
  display: flex;
  flex-direction: column;
  align-items: center;
}

/* Значок шага — только когда на слово нет места. */
.step svg {
  display: none;
}

@media (max-width: 1100px) {
  .step svg {
    display: block;
  }

  .step .label {
    display: none;
  }
}

@media (max-width: 900px) {
  .label,
  .level {
    display: none;
  }
}
</style>
