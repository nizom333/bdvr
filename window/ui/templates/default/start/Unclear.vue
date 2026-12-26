<script setup lang="ts">
import { computed } from 'vue'
import type { Core, Demand, Row } from '../../../core'
import type { Words } from '../../../words'
import Button from '../parts/Button.vue'
import { useTell } from '../inspector/tell'

/** Задачи без критериев очередь не возьмёт: первую из них можно починить прямо отсюда. */
const { core, words, path, rows, tell } = defineProps<{ core: Core; words: Words; path: string; rows: Row[]; tell: (what: Demand) => Promise<void> }>()
defineEmits<{ show: [id: string] }>()

const first = computed(() => rows[0]!)
const { busy, trouble, tell: run } = useTell(words)
const take = () =>
  run(async () => {
    const issue = first.value.id
    const criteria = await core.propose(path, issue)
    await tell({ do: 'criteria', issue, criteria })
  })
</script>

<template>
  <div class="unclear">
    <p>
      <b>{{ words.start.noCriteria(first.title) }}</b>
      {{ words.start.skipped }}<template v-if="rows.length > 1">.{{ words.start.more(rows.length - 1) }}</template>
      <span v-if="trouble" role="alert">{{ trouble }}</span>
    </p>
    <Button small @click="$emit('show', first.id)">{{ words.start.show }}</Button>
    <Button small kind="black" :disabled="busy" @click="take">{{ words.start.take }}</Button>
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
</style>
