<script setup lang="ts">
import { computed } from 'vue'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import Choice from '../parts/Choice.vue'

/** Режим задачи и по какому правилу он такой; `trouble` — почему сменить не вышло. */
const { stop, rule, words } = defineProps<{ stop: boolean; rule: keyof Words['rules']; words: Words; trouble: string }>()
defineEmits<{ pick: [stop: boolean] }>()

const modes = computed(() => (['auto', 'stop'] as const).map((value) => ({ value, label: words.modes[value] })))
</script>

<template>
  <div>
    <p class="mode">
      <Icon :name="stop ? 'stop' : 'auto'" />
      <strong>{{ words.mode }}</strong>
      <Choice :value="stop ? 'stop' : 'auto'" :options="modes" :label="words.mode" @pick="(value) => $emit('pick', value === 'stop')" />
    </p>
    <p class="rule">{{ words.rules[rule] }}</p>
    <p v-if="trouble" role="alert">{{ trouble }}</p>
  </div>
</template>

<style scoped>
.mode {
  display: flex;
  align-items: center;
  gap: 8px;
}

.mode strong {
  flex: 1;
}

.rule {
  margin-top: 4px;
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 15px;
}
</style>
