<script setup lang="ts">
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { icon } from '../walk'

defineProps<{ words: Words }>()

const NAMES = ['code', 'check', 'accept', 'merge'] as const
</script>

<template>
  <div class="names columns">
    <span>{{ words.task }}</span>
    <span class="mode">{{ words.list.mode }}</span>
    <span v-for="(name, i) in NAMES" :key="name" class="step" :class="name">
      <Icon :name="icon(name)" /><span>{{ words.steps[i] }}</span>
    </span>
  </div>
</template>

<style scoped>
.names {
  color: var(--text-dim);
  font-size: var(--small);
  font-weight: 500;
}

.names > span {
  overflow: hidden;
  white-space: nowrap;
}

.names > span:first-child {
  padding-left: 12px;
}

.mode {
  padding-left: 12px;
}

.step {
  display: flex;
  align-items: center;
  gap: 5px;
}

.step svg {
  width: 12px;
  height: 12px;
  color: var(--text);
}

.step.code svg {
  color: var(--agent);
}

@container (max-width: 760px) {
  /* В названиях остаются значки. */
  .step span,
  .mode {
    visibility: hidden;
  }

  .step {
    justify-content: center;
    gap: 0;
  }

  .step span {
    width: 0;
  }
}
</style>
