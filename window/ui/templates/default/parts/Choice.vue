<script setup lang="ts">
import { computed, ref, shallowRef } from 'vue'
import Icon from '../Icon.vue'
import Button from './Button.vue'
import type { Rect } from './place'
import Popup, { type Item } from './Popup.vue'

/** Свой список выбора. Слот заменяет вид строки, по которой он открывается. */
const { value, options, label } = defineProps<{ value: string; options: Item[]; label: string; kind?: 'gray' | 'clear' }>()
const emit = defineEmits<{ pick: [value: string] }>()

const at = shallowRef<Rect>()
const current = computed(() => options.find((o) => o.value === value)?.label ?? '')
const open = ref(false)

function show(e: Event) {
  const trigger = e.currentTarget as HTMLElement
  // WebKit не даёт кнопке фокус по щелчку, а вернуть его после списка надо ей.
  trigger.focus()
  at.value = trigger.getBoundingClientRect()
  open.value = true
}

function arrow(e: KeyboardEvent) {
  if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return
  e.preventDefault()
  e.stopPropagation()
  show(e)
}

function pick(next: string) {
  open.value = false
  if (next !== value) emit('pick', next)
}
</script>

<template>
  <span class="choice">
    <Button :kind="kind" small aria-haspopup="listbox" :aria-expanded="open" :aria-label="`${label}: ${current}`" @click="show" @keydown="arrow">
      <slot :current="current">
        {{ current }}
        <Icon class="chevrons" name="chevrons" />
      </slot>
    </Button>
    <Popup v-if="open && at" :items="options" :chosen="value" :anchor="at" :label="label" @pick="pick" @close="open = false" />
  </span>
</template>

<style scoped>
.choice {
  display: contents;
}

.chevrons {
  width: 11px;
  height: 11px;
}
</style>
