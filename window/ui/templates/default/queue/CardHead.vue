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
      <Icon v-if="row.bug" name="bug" />
      <Icon v-if="row.risky" name="money" />
      <Icon v-if="row.complexity" :name="row.complexity" />
      <!-- У задачи вне очереди остановок по шагам нет, только пометка. -->
      <Icon :name="row.mark === 'own' ? 'self' : row.stop || row.stops.length ? 'stop' : 'auto'" />
    </span>
  </span>
</template>

<style scoped>
/* В узкой карточке значки уходят на свою строку, а не ломают номер. */
.head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 2px 5px;
}

b {
  white-space: nowrap;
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
