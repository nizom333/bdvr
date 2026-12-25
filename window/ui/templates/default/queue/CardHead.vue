<script setup lang="ts">
import { computed } from 'vue'
import type { Row } from '../../../core'
import Icon from '../Icon.vue'
import { sign } from '../sign'

/** Значок состояния, номер и метки задачи. Слова к значкам — в имени кнопки карточки. */
const { row } = defineProps<{ row: Row }>()
const look = computed(() => sign(row))
</script>

<template>
  <span class="head" :class="look.tone">
    <Icon class="state" :name="look.icon" />
    <b>{{ row.number }}</b>
    <span class="marks">
      <Icon v-if="row.risky" name="money" />
      <Icon v-if="row.complexity" :name="row.complexity" />
      <Icon :name="row.stops.length ? 'stop' : 'auto'" />
    </span>
  </span>
</template>

<style scoped>
.head {
  display: flex;
  align-items: center;
  gap: 5px;
}

svg {
  width: 13px;
  height: 13px;
}

.agent .state {
  color: var(--agent);
}

.marks {
  display: flex;
  gap: 4px;
  margin-left: auto;
  color: var(--text-dim);
}
</style>
