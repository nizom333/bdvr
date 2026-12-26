<script setup lang="ts">
import { computed } from 'vue'
import type { Card, Mode } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import Choice from '../parts/Choice.vue'
import { ICONS } from './modes'

/** Режим задачи и по какому правилу он такой; `trouble` — почему сменить не вышло. */
const { card, words } = defineProps<{ card: Card; rule: keyof Words['rules']; words: Words; trouble: string }>()
defineEmits<{ pick: [mode: Mode | 'rule'] }>()

const modes = computed(() => (['rule', 'auto', 'stop', 'step', 'mine'] as const).map((value) => ({ value, label: words.modes[value] })))
</script>

<template>
  <div>
    <p class="mode">
      <Icon :name="ICONS[card.mode]" />
      <strong>{{ words.mode }}</strong>
      <!-- В строке — как задача пойдёт, в списке отмечено, что выбрано у неё самой. -->
      <Choice :value="card.own ? card.mode : 'rule'" :options="modes" :label="words.mode" @pick="(value) => $emit('pick', value as Mode | 'rule')">
        {{ words.modes[card.mode] }}
        <Icon class="chevrons" name="chevrons" />
      </Choice>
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

.chevrons {
  width: 11px;
  height: 11px;
}

.rule {
  margin-top: 4px;
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 15px;
}
</style>
