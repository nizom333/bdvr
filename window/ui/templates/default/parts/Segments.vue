<script setup lang="ts">
import Icon, { type IconName } from '../Icon.vue'

/** Ряд вариантов, где выбран один. */
const { value, options } = defineProps<{ value: string; options: { value: string; label: string; note?: string; icon?: IconName; bars?: number }[]; label: string }>()
const emit = defineEmits<{ pick: [value: string] }>()

const STEPS: Record<string, number> = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }

function key(e: KeyboardEvent) {
  const step = STEPS[e.key]
  if (!step) return
  e.preventDefault()
  e.stopPropagation()
  const at = (options.findIndex((o) => o.value === value) + step + options.length) % options.length
  emit('pick', options[at]!.value)
  const buttons = (e.currentTarget as HTMLElement).querySelectorAll('button')
  buttons[at]?.focus()
}
</script>

<template>
  <div class="segments" role="radiogroup" :aria-label="label" @keydown="key">
    <button
      v-for="o in options"
      :key="o.value"
      type="button"
      role="radio"
      :aria-checked="o.value === value"
      :tabindex="o.value === value ? 0 : -1"
      @click="$emit('pick', o.value)"
    >
      <Icon v-if="o.icon" :name="o.icon" />
      {{ o.label }}
      <span v-if="o.note" class="note">{{ o.note }}</span>
      <!-- Сколько остановок: черта на каждую, без остановок — прочерк. -->
      <span v-if="o.bars !== undefined" class="bars" :class="{ none: !o.bars }" aria-hidden="true"><i v-for="n in Math.max(o.bars, 1)" :key="n"></i></span>
    </button>
  </div>
</template>

<style scoped>
.segments {
  display: inline-flex;
  flex: none;
  gap: 1px;
  padding: 2px;
  border-radius: 9px;
  background: var(--panel-strong);
}

button {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 24px;
  padding: 0 10px;
  border: 0;
  border-radius: 7px;
  background: none;
  color: var(--text-dim);
  font: inherit;
  font-weight: 500;
}

button[aria-checked='true'] {
  background: var(--raised);
  box-shadow: var(--shadow-small);
  color: var(--text);
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
}

.note {
  color: var(--text-dim);
  font-weight: 400;
}

.bars {
  display: flex;
  gap: 2px;
}

.bars i {
  width: 3px;
  height: 11px;
  border-radius: 1.5px;
  background: var(--you);
}

.bars.none i {
  width: 9px;
  height: 2px;
  background: var(--text-dim);
  opacity: 0.6;
}

svg {
  width: 14px;
  height: 14px;
}
</style>
