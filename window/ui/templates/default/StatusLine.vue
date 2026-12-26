<script setup lang="ts">
import { computed } from 'vue'
import type { View } from '../../core'
import type { Words } from '../../words'
import Icon from './Icon.vue'
import { icon, stepName, walk } from './walk'
import { showsPlan } from './inspector/modes'

const { view, words, selected } = defineProps<{ view: View; words: Words; selected: string }>()

const path = computed(() => walk(view, selected))
const said = computed(() => {
  const row = path.value?.row
  if (!row) return ''
  const asks = view.card?.id === row.id && view.card.ask?.answers
  if (row.mine) return words.yoursLine
  if (showsPlan(row)) return words.planReady
  if (asks && view.running && row.mark === 'yours') return words.askedAndWaits
  return row.words && `${row.words[0]!.toLocaleUpperCase()}${row.words.slice(1)}.`
})
const next = computed(() => path.value?.steps[path.value.at + 1])
</script>

<template>
  <p v-if="path">
    <b>{{ words.taskStep(path.row.number, path.at + 1, path.steps.length) }}.</b>
    <span>{{ said }}</span>
    <span v-if="next" class="next">{{ words.next }} <Icon :name="icon(next.name)" /> {{ stepName(words, view, next.name) }}</span>
  </p>
</template>

<style scoped>
p {
  display: flex;
  flex: none;
  flex-wrap: wrap;
  column-gap: 8px;
  margin: 8px 14px;
  padding-left: 2px;
}

b {
  font-weight: 600;
}

.next {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  color: var(--text-dim);
}

svg {
  width: 13px;
  height: 13px;
}
</style>
