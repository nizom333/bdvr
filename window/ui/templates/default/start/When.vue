<script setup lang="ts">
import { computed } from 'vue'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import Button from '../parts/Button.vue'
import Segments from '../parts/Segments.vue'
import { clock } from '../queue/clock'
import { night, tomorrow } from './times'

/** Когда начать и по сколько. `at: null` — следом за идущей очередью. */
const { words, now, after, planned } = defineProps<{ words: Words; now: number; after: string | null; planned: boolean; busy: boolean }>()
const at = defineModel<string | null>('at', { required: true })
const parallel = defineModel<number>('parallel', { required: true })
defineEmits<{ put: []; cancel: [] }>()

const t = computed(() => words.start)
const same = (a: string, b: string) => Date.parse(a) === Date.parse(b)
const chosen = computed(() => {
  if (!at.value) return 'next'
  if (same(at.value, night(now))) return 'night'
  return same(at.value, tomorrow(now)) ? 'tomorrow' : 'own'
})
const whens = computed(() => [
  { value: 'next', label: t.value.next, note: clock(after ?? now, words), icon: 'auto' as const },
  { value: 'night', label: t.value.night, note: clock(night(now), words), icon: 'moon' as const },
  { value: 'tomorrow', label: t.value.tomorrow, note: clock(tomorrow(now), words), icon: 'sun' as const },
])
const many = computed(() => t.value.parallel.map((label, i) => ({ value: `${i + 1}`, label })))
const pick = (value: string) => (at.value = value === 'night' ? night(now) : value === 'tomorrow' ? tomorrow(now) : null)
const label = computed(() => {
  if (planned) return t.value.cancel
  return at.value ? t.value.set(clock(at.value, words)) : t.value.put
})
</script>

<template>
  <div class="when">
    <h2>{{ t.row }}</h2>
    <Segments :value="chosen" :options="whens" :label="t.row" @pick="pick" />
    <Segments :value="`${parallel}`" :options="many" :label="t.row" @pick="parallel = Number($event)" />
    <Button class="put" kind="black" :disabled="busy" @click="planned ? $emit('cancel') : $emit('put')"><Icon name="play" />{{ label }}</Button>
  </div>
</template>

<style scoped>
.when {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
}

h2 {
  width: 76px;
  margin: 0;
  font-size: 13px;
  font-weight: 600;
}

/* «По три» вместе с кнопкой иначе не влезает в строку макета. */
.when :deep(.segments button) {
  gap: 4px;
  padding: 0 5px;
  font-size: 12.5px;
}

.put {
  margin-left: auto;
}

.put svg {
  width: 14px;
  height: 14px;
}
</style>
