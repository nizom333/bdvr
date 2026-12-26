<script setup lang="ts">
import { computed } from 'vue'
import type { Card } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import Button from '../parts/Button.vue'

const props = defineProps<{ card: Card; words: Words }>()
defineEmits<{ changes: [from: DOMRect] }>()

const sum = computed(() => {
  const files = props.card.changes?.files ?? []
  return files.length ? { added: files.reduce((n, f) => n + f.added, 0), removed: files.reduce((n, f) => n + f.removed, 0) } : null
})
</script>

<template>
  <section v-if="card.criteria.length || sum">
    <template v-if="card.criteria.length">
      <h2>{{ words.session.ready(card.number) }}</h2>
      <ul>
        <li v-for="(one, i) in card.criteria" :key="i">{{ one }}</li>
      </ul>
    </template>
    <Button v-if="sum" @click="$emit('changes', ($event.currentTarget as HTMLElement).getBoundingClientRect())">
      <Icon name="diff" />{{ words.session.changes }} <span>+{{ sum.added }} −{{ sum.removed }}</span>
    </Button>
  </section>
</template>

<style scoped>
section {
  display: flex;
  flex: 0 1 auto;
  flex-direction: column;
  gap: 8px;
  min-height: 0;
  margin-top: 12px;
  padding: 0 9px;
}

h2 {
  margin: 0;
  font-size: 13px;
  font-weight: 600;
}

ul {
  display: grid;
  gap: 5px;
  min-height: 0;
  overflow: auto;
}

li {
  position: relative;
  padding-left: 17px;
  user-select: text;
  -webkit-user-select: text;
}

li::before {
  content: '';
  position: absolute;
  top: 4px;
  left: 0;
  width: 8px;
  height: 8px;
  border-radius: 2px;
  box-shadow: inset 0 0 0 1.5px var(--text-dim);
}

button {
  margin-top: 4px;
  gap: 6px;
}

span {
  color: var(--text-dim);
}

svg {
  width: 14px;
  height: 14px;
}
</style>
