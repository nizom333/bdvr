<script setup lang="ts">
import { computed, shallowRef } from 'vue'
import type { Core, Demand, Row } from '../../../core'
import type { Words } from '../../../words'
import Button from '../parts/Button.vue'
import { useTell } from '../inspector/tell'

/** Задачи без критериев очередь не возьмёт: первую из них можно починить прямо отсюда. */
const { core, words, path, rows } = defineProps<{ core: Core; words: Words; path: string; rows: Row[] }>()
defineEmits<{ show: [id: string] }>()

const first = computed(() => rows[0]!)
const { busy, trouble, tell: run } = useTell(words)
// Текст модели пишется в задачу только после того, как человек его увидел, и в тот проект, где спрошен.
const offered = shallowRef<{ path: string; issue: string; criteria: string[] }>()
const shown = computed(() => (offered.value?.issue === first.value.id ? offered.value : undefined))
const take = () =>
  run(async () => {
    const seen = shown.value
    if (seen) return core.act(seen.path, { do: 'criteria', issue: seen.issue, criteria: seen.criteria })
    const asked = { path, issue: first.value.id }
    offered.value = { ...asked, criteria: await core.propose(asked.path, asked.issue) }
  })
</script>

<template>
  <div class="unclear">
    <p>
      <b>{{ words.start.noCriteria(first.title) }}</b>
      {{ words.start.skipped }}<template v-if="rows.length > 1">.{{ words.start.more(rows.length - 1) }}</template>
      <span v-if="trouble" role="alert">{{ trouble }}</span>
      <span v-for="one in shown?.criteria" :key="one" class="offered">{{ one }}</span>
    </p>
    <Button small @click="$emit('show', first.id)">{{ words.start.show }}</Button>
    <Button small kind="black" :disabled="busy" @click="take">{{ shown ? words.start.keep : words.start.take }}</Button>
  </div>
</template>

<style scoped>
.unclear {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 7px 6px 7px 14px;
  border-radius: 10px;
  background: var(--you-soft);
}

p {
  flex: 1;
}

.offered {
  display: list-item;
  margin-left: 16px;
}
</style>
